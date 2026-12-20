//! Offline analysis of already filtered observations. None of these operations
//! can initiate a hardware read, submit a proposal or mark a test as passed.
use super::{Result, Task, custom, field_profile, reports};
use serde_json::{Value, json};

const CHANNEL: [&str; 7] = [
    "type",
    "vid",
    "pid",
    "usagePage",
    "usage",
    "reportId",
    "length",
];

fn same_report(a: &Value, b: &Value) -> bool {
    CHANNEL.iter().all(|k| a[*k] == b[*k])
}
fn same_position(a: &Value, b: &Value) -> bool {
    same_report(a, b) && a["offset"] == b["offset"]
}
fn channel(r: &Value) -> Value {
    let mut src = json!({"prefix":[]});
    for key in CHANNEL {
        src[key] = r[key].clone()
    }
    src
}
fn label(r: &Value) -> &str {
    r["component"].as_str().unwrap_or("")
}

// Retain the 7-bit interpretation if a flag changed in any sample. Reject
// duplicate/partial matches instead of guessing which byte is the battery.
fn survivors(refs: &[&Value]) -> Vec<Value> {
    let Some(first) = refs.first().and_then(|r| r["sources"].as_array()) else {
        return vec![];
    };
    first
        .iter()
        .filter_map(|src| {
            let mut out = src.clone();
            for r in refs {
                let matching = r["sources"]
                    .as_array()?
                    .iter()
                    .find(|s| same_position(s, src))?;
                if matching["mask"] == 127 {
                    out["mask"] = json!(127)
                }
            }
            Some(out)
        })
        .collect()
}

struct Evidence<'a> {
    name: &'a str,
    values: Vec<&'a Value>,
    sources: Vec<Value>,
    truncated: bool,
}
impl<'a> Evidence<'a> {
    fn group(name: &'a str, refs: &'a [Value]) -> Self {
        let subset: Vec<_> = refs.iter().filter(|r| label(r) == name).collect();
        Self {
            name,
            sources: survivors(&subset),
            truncated: subset.iter().any(|r| r["truncated"] == true),
            values: subset.into_iter().map(|r| &r["percent"]).collect(),
        }
    }
    fn state(&self) -> &'static str {
        if self.truncated {
            "incomplete"
        } else if self.values.is_empty() {
            "missing"
        } else if self.values.iter().all(|v| *v == self.values[0]) {
            "needsChange"
        } else if self.sources.is_empty() {
            "noMatch"
        } else if self.sources.len() > 1 {
            "ambiguous"
        } else {
            "unique"
        }
    }
    fn unique(&self) -> Option<Value> {
        (self.state() == "unique").then(|| self.sources[0].clone())
    }
}

#[cfg(test)]
pub(super) fn unique(refs: &[Value]) -> Option<Value> {
    Evidence::group("", refs).unique()
}

fn group_kind(names: &[String]) -> Option<&'static str> {
    match names.first().map(String::as_str) {
        Some("Left" | "Right" | "Case") => Some("headset"),
        Some("TX1" | "TX2") => Some("microphone"),
        _ => None,
    }
}

pub(super) fn selection(data: &Value) -> Result<(String, Vec<String>)> {
    if data.get("component").is_none() && data.get("components").is_none() {
        return Ok((String::new(), vec![]));
    }
    let names: Vec<String> =
        serde_json::from_value(data["components"].clone()).map_err(|_| "请选择设备部件")?;
    let name = data["component"].as_str().ok_or("请选择设备部件")?;
    if !(1..=8).contains(&names.len())
        || !names.iter().any(|n| n == name)
        || names.iter().enumerate().any(|(i, n)| {
            n.is_empty()
                || n.trim() != n
                || n.chars().count() > 24
                || n.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
                || names[..i]
                    .iter()
                    .any(|p| p.to_lowercase() == n.to_lowercase())
        })
    {
        return Err("请选择设备部件".into());
    }
    Ok((name.to_owned(), names))
}

impl Task {
    pub(super) fn add_reference(
        &mut self,
        percent: u64,
        component: &str,
        components: &[String],
        sample: &Value,
    ) -> Result<()> {
        let sources: Vec<_> = sample["fields"]
            .as_array()
            .ok_or("没有可比对的报告")?
            .iter()
            .filter(|f| f["percent"] == percent)
            .map(|f| &f["source"])
            .collect();
        if sources.is_empty() {
            return Err("未匹配到参考电量，暂时无法确定读取位置。".into());
        }
        let refs = &mut self.draft.references;
        if self.draft.components != components {
            self.draft.components = components.to_vec();
            refs.clear();
        }
        refs.retain(|r| label(r) != component || r["percent"] != percent);
        if refs.iter().filter(|r| label(r) == component).count() >= 4
            && let Some(pos) = refs.iter().position(|r| label(r) == component)
        {
            refs.remove(pos);
        }
        refs.push(json!({"component":component,"percent":percent,"sources":sources,"truncated":sample["truncated"]}));
        self.log(format!("已比对 {percent}% 的参考读数"));
        Ok(())
    }
    pub(super) fn component_references(&self) -> Vec<Value> {
        self.draft
            .references
            .iter()
            .filter(|r| !label(r).is_empty())
            .map(|r| json!({"name":label(r),"percent":r["percent"]}))
            .collect()
    }
    fn evidence_groups(&self) -> Vec<Evidence<'_>> {
        if self.draft.components.is_empty() {
            vec![Evidence::group("", &self.draft.references)]
        } else {
            self.draft
                .components
                .iter()
                .map(|name| Evidence::group(name, &self.draft.references))
                .collect()
        }
    }
    fn combine(&self, names: &[String], sources: &[Value]) -> Result<Value> {
        let Some(first) = sources.first() else {
            return Err("没有可比对的报告".into());
        };
        if sources.iter().any(|s| !same_report(s, first)) {
            return Err("各部件需要来自同一条报告".into());
        }
        let mut src = channel(first);
        if names.is_empty() {
            src = first.clone()
        } else {
            if names.len() != sources.len() {
                return Err("请选择设备部件".into());
            }
            src["batteries"] = json!(names.iter().zip(sources).map(|(name,s)|json!({
                "name":name,"offset":s["offset"],"mask":s["mask"],"min":s["min"],"max":s["max"]
            })).collect::<Vec<_>>());
        }
        let mut p = field_profile(&self.draft.target, &src);
        if let Some(k) = group_kind(names) {
            p["kind"] = json!(k)
        }
        self.validated(&json!({"profile":p}))
    }
    pub(super) fn matched(&self) -> Option<Value> {
        let sources = self
            .evidence_groups()
            .iter()
            .map(Evidence::unique)
            .collect::<Option<Vec<_>>>()?;
        self.combine(&self.draft.components, &sources).ok()
    }
    pub(super) fn candidates(&self) -> Value {
        let groups = self
            .evidence_groups()
            .into_iter()
            .map(|e| {
                let positions=e.sources.iter().map(|s|json!({
                "report":reports(&self.draft.target).iter().position(|r|same_report(r,s)),
                "offset":s["offset"],"mask":s["mask"]
            })).collect::<Vec<_>>();
                json!({"name":e.name,"references":e.values,"state":e.state(),"positions":positions})
            })
            .collect::<Vec<_>>();
        json!({"groups":groups,"combinable":self.matched().is_some()})
    }
    pub(super) fn diff(&self) -> Value {
        let old = self.previous["fields"].as_array();
        let changes = self.draft.sample["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(index, f)| {
                let p = old.and_then(|v| {
                    v.iter()
                        .find(|past| same_position(&past["source"], &f["source"]))
                });
                json!({"index":index,"before":p.map(|r|&r["percent"]),"now":f["percent"],
                "changed":p.map(|r|r["percent"]!=f["percent"])})
            })
            .collect::<Vec<_>>();
        json!({"hasPrevious":old.is_some(),"fields":changes,"truncated":self.previous["truncated"]==true || self.draft.sample["truncated"]==true})
    }
    pub(super) fn template(&self, args: &Value) -> Result<Value> {
        let r = reports(&self.draft.target)
            .get(position(&args["report"])?)
            .ok_or("候选字段不存在")?;
        let names: &[&str] = match args["layout"].as_str() {
            Some("single") => &[],
            Some("earbuds") => &["Left", "Right"],
            Some("earbudsCase") => &["Left", "Right", "Case"],
            Some("dualMic") => &["TX1", "TX2"],
            _ => return Err("请选择设备部件".into()),
        };
        let offsets = args["offsets"].as_array().ok_or("请选择设备部件")?;
        if names.len().max(1) != offsets.len() {
            return Err("请选择设备部件".into());
        }
        let sources = offsets
            .iter()
            .map(|at| {
                let mut source = channel(r);
                source["offset"] = at.clone();
                source["mask"] = json!(255);
                source["min"] = json!(0);
                source["max"] = json!(100);
                source
            })
            .collect::<Vec<_>>();
        let names = names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        Ok(json!({"verified":false,"profile":self.combine(&names,&sources)?}))
    }
    pub(super) fn compose(&self, args: &Value) -> Result<Value> {
        let components = args["components"]
            .as_array()
            .filter(|v| (1..=8).contains(&v.len()))
            .ok_or("请选择设备部件")?;
        let mut names = vec![];
        let mut sources = vec![];
        for c in components {
            if !c.as_object().is_some_and(|o| o.len() == 2) {
                return Err("工具参数超出范围".into());
            }
            names.push(c["name"].as_str().ok_or("请选择设备部件")?.to_string());
            let field = self.draft.sample["fields"]
                .get(position(&c["index"])?)
                .ok_or("候选字段不存在")?;
            sources.push(field["source"].clone());
        }
        Ok(json!({"verified":false,"profile":self.combine(&names,&sources)?}))
    }
    pub(super) fn audit(&self) -> Value {
        let profile = &self.draft.profile;
        let test = &self.test;
        let matching = self.matched();
        let source = &profile["source"];
        let reference_source = matching.as_ref().map(|p| &p["source"]);
        let consistent = reference_source.map(|r| {
            if !same_report(source, r) {
                return false;
            }
            let same_level = |a: &Value, b: &Value| {
                ["offset", "mask", "min", "max"]
                    .iter()
                    .all(|k| a[*k] == b[*k])
                    && a["inverted"] != true
                    && a.get("encoding").is_none_or(|v| v == "u8")
            };
            if let Some(keys) = r["batteries"].as_array() {
                source["batteries"].as_array().is_some_and(|v| {
                    v.len() == keys.len()
                        && keys
                            .iter()
                            .all(|k| v.iter().any(|c| c["name"] == k["name"] && same_level(c, k)))
                })
            } else {
                same_level(source, r)
            }
        });
        let parts=test["batteries"].as_array().into_iter().flatten().map(|c|json!({
            "name":c["name"],"online":c["online"],"hasReading":c["online"]==true && c["percent"].as_i64().is_some_and(|n|(0..=100).contains(&n))
        })).collect::<Vec<_>>();
        json!({"proposed":!profile.is_null(),"tested":!test.is_null(),"levelFieldsMatchReferences":consistent,"parts":parts,
            "requiresUserConfirmation":true,"flagsVerified":false})
    }
    pub(super) fn replay(&self, args: &Value) -> Result<Value> {
        let p = self.validated(args)?;
        let frames = args["frames"]
            .as_array()
            .filter(|v| (1..=8).contains(&v.len()))
            .ok_or("工具参数超出范围")?;
        let mut results = vec![];
        for f in frames {
            if !f
                .as_object()
                .is_some_and(|o| o.keys().all(|k| matches!(k.as_str(), "hex" | "expect")))
            {
                return Err("工具参数超出范围".into());
            }
            let hex = f["hex"].as_str().ok_or("工具参数超出范围")?;
            let decoded = custom::command("preview", json!({"profile":p,"packet":hex}));
            match decoded {
                Ok(d) => {
                    let matches = f
                        .get("expect")
                        .map(|e| compare_expected(&d, e))
                        .transpose()?;
                    results.push(json!({"decoded":true,"matches":matches,"percent":d["percent"],"charging":d["charging"],
                        "batteries":d.get("batteries").cloned().unwrap_or_else(||json!([]))}));
                }
                Err(error) => results.push(json!({"decoded":false,"error":error})),
            }
        }
        Ok(json!({"hardwareRead":false,"results":results}))
    }
}

fn position(v: &Value) -> Result<usize> {
    v.as_u64()
        .and_then(|i| usize::try_from(i).ok())
        .ok_or_else(|| "候选字段不存在".into())
}

fn compare_expected(reading: &Value, expected: &Value) -> Result<bool> {
    fn matches(actual: &Value, expected: &Value, cell: bool) -> Result<bool> {
        let mut matched = true;
        let o = expected
            .as_object()
            .filter(|v| v.len() > usize::from(cell))
            .ok_or("工具参数超出范围")?;
        for (k, v) in o {
            match k.as_str() {
                "batteries" if !cell => continue,
                "name" if cell && v.is_string() => continue,
                "online" | "full" | "muted" if cell && v.is_boolean() => (),
                "charging" if v.is_boolean() => (),
                "percent" if v.as_i64().is_some_and(|x| (-1..=100).contains(&x)) => (),
                _ => return Err("工具参数超出范围".into()),
            }
            matched &= actual[k] == *v;
        }
        Ok(matched)
    }
    let mut matched = matches(reading, expected, false)?;
    if let Some(raw) = expected.get("batteries") {
        let cells = raw
            .as_array()
            .filter(|v| (1..=8).contains(&v.len()))
            .ok_or("工具参数超出范围")?;
        let mut names = std::collections::HashSet::new();
        for e in cells {
            let name = e["name"].as_str().ok_or("请选择设备部件")?;
            if !names.insert(name) {
                return Err("请选择设备部件".into());
            }
            let actual = reading["batteries"]
                .as_array()
                .and_then(|v| v.iter().find(|c| c["name"] == name))
                .unwrap_or(&Value::Null);
            matched &= matches(actual, e, true)?;
        }
    }
    Ok(matched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assist::{Draft, tool_args};

    fn target() -> Task {
        let p: Value =
            serde_json::from_str(include_str!("../../docs/custom-device.earbuds.json")).unwrap();
        let s = channel(&p["source"]);
        let mut alt = s.clone();
        alt["reportId"] = json!(2);
        let fields = (2..5)
            .map(|i| {
                let mut source = s.clone();
                source["offset"] = json!(i);
                source["mask"] = json!(255);
                source["min"] = json!(0);
                source["max"] = json!(100);
                json!({"source":source,"percent":10*i})
            })
            .collect::<Vec<_>>();
        Task::new(Draft {
            target: json!({"name":"Example","vid":s["vid"],"pid":s["pid"],"reports":[s,alt]}),
            sample: json!({"fields":fields,"truncated":false}),
            ..Default::default()
        })
        .unwrap()
    }

    fn reference(t: &mut Task, names: &[String], role: usize, percent: u8, positions: &[usize]) {
        let samples = positions
            .iter()
            .map(|i| json!({"source":t.draft.sample["fields"][i]["source"],"percent":percent}))
            .collect::<Vec<_>>();
        t.add_reference(
            percent.into(),
            &names[role],
            names,
            &json!({"fields":samples,"truncated":false}),
        )
        .unwrap()
    }

    #[test]
    fn independent_references_cannot_mix_components_or_finish_early() {
        let mut t = target();
        let names = ["Left", "Right", "Case"].map(String::from);
        reference(&mut t, &names, 0, 70, &[0, 1]);
        reference(&mut t, &names, 1, 70, &[0, 1]);
        reference(&mut t, &names, 0, 68, &[0]);
        reference(&mut t, &names, 1, 67, &[1]);
        assert!(t.matched().is_none());
        assert!(t.validated(&json!({"index":0})).is_err());
        assert_eq!(t.view()["references"], json!([]));
        assert_eq!(t.view()["componentReferences"].as_array().unwrap().len(), 4);
        assert_eq!(t.candidates()["groups"][2]["state"], "missing");
        reference(&mut t, &names, 2, 99, &[2]);
        reference(&mut t, &names, 2, 99, &[2]);
        assert_eq!(t.candidates()["groups"][2]["state"], "needsChange");
        reference(&mut t, &names, 2, 91, &[2]);
        let combined = t.matched().unwrap();
        let cells = &combined["source"]["batteries"];
        assert_eq!(combined["kind"], "headset");
        assert_eq!(cells[0]["offset"], 2);
        assert_eq!(cells[1]["offset"], 3);
        assert_eq!(cells[2]["offset"], 4);
        assert!(t.validated(&json!({"profile":combined})).is_ok());
        t.propose(&json!({"profile":combined,"evidence":"separate readings"}))
            .unwrap();
        assert_eq!(t.audit()["levelFieldsMatchReferences"], true);
        assert_eq!(t.audit()["tested"], false);
        t.test = json!({"percent":20,"batteries":[{"name":"Left","percent":20},{"name":"Right","percent":50},{"name":"Case","percent":100}]});
        let mut confirmation =
            json!({"confirm":true,"profile":combined,"percent":20,"batteries":t.test["batteries"]});
        assert!(t.confirmed(&confirmation));
        confirmation["batteries"][2]["percent"] = json!(90);
        assert!(
            !t.confirmed(&confirmation),
            "the lowest value stayed unchanged but the case level changed"
        );
        confirmation["batteries"] = Value::Null;
        assert!(!t.confirmed(&confirmation));
        t.draft.profile["source"]["batteries"][0]["inverted"] = json!(true);
        assert_eq!(t.audit()["levelFieldsMatchReferences"], false);
        reference(&mut t, &["TX1".into(), "TX2".into()], 0, 82, &[0]);
        assert_eq!(
            t.view()["componentReferences"],
            json!([{"name":"TX1","percent":82}])
        );
        assert!(t.matched().is_none());
    }

    #[test]
    fn template_and_composition_reject_overlap_mixed_reports_and_unauthorized_inputs() {
        let mut t = target();
        let a = json!({"report":0,"layout":"dualMic","offsets":[2,3]});
        let b = json!({"components":[{"name":"TX1","index":0},{"name":"TX2","index":1}]});
        assert!(tool_args("template", &a) && tool_args("compose", &b));
        assert_eq!(t.template(&a).unwrap(), t.compose(&b).unwrap());
        let result = t.template(&a).unwrap();
        assert_eq!(result["verified"], false);
        assert_eq!(result["profile"]["kind"], "microphone");
        for offsets in [json!([2, 2]), json!([2, 8]), json!([2]), json!([0, 1])] {
            assert!(
                t.template(&json!({"report":0,"layout":"dualMic","offsets":offsets}))
                    .is_err()
            );
        }
        t.draft.sample["fields"][1]["source"]["reportId"] = json!(2);
        assert!(t.compose(&b).is_err());
        assert!(
            t.compose(&json!({"components":[{"index":0,"name":"TX1","write":true}]}))
                .is_err()
        );
        assert!(selection(&json!({"component":"Case","components":["Left","Right"]})).is_err());
        assert!(selection(&json!({"component":"Left","components":["Left","left"]})).is_err());
        assert!(!tool_args(
            "compose",
            &json!({"components":[],"confirm":true})
        ));
        assert!(!tool_args("validate", &json!({"index":0,"profile":{}})));
        assert!(!tool_args("audit", &json!({"percent":42})));
        assert!(t.test.is_null() && t.draft.profile.is_null());
    }

    #[test]
    fn replay_uses_live_decoder_without_disclosing_report_or_creating_test() {
        let t = target();
        let p: Value =
            serde_json::from_str(include_str!("../../docs/custom-device.earbuds.json")).unwrap();
        let input = json!({"profile":p,"frames":[
            {"hex":"01 AA 14 1E 28 07 01 00","expect":{"percent":20,"charging":true,"batteries":[{"name":"Left","percent":20,"charging":true},{"name":"Case","percent":40}]}},
            {"hex":"01 AA 14 1E 28 06 01 00","expect":{"percent":30,"batteries":[{"name":"Left","online":false}]}},
            {"hex":"01 AA 14 1E 28 07 01 00","expect":{"batteries":[{"name":"Case","percent":9}]}},
            {"hex":"02 AA 14 1E 28 07 01 00"}]});
        let report = t.replay(&input).unwrap();
        assert_eq!(report["hardwareRead"], false);
        let r = &report["results"];
        assert_eq!(r[0]["matches"], true, "{r}");
        assert_eq!(r[1]["matches"], true, "{r}");
        assert_eq!(r[2]["matches"], false);
        assert_eq!(r[3]["decoded"], false);
        assert!(!report.to_string().contains("01 AA"));
        assert!(t.test.is_null() && t.draft.profile.is_null());
        let mut invalid = input.clone();
        invalid["profile"]["source"]["pid"] = json!(55555);
        assert!(t.replay(&invalid).is_err());
        invalid = input.clone();
        invalid["frames"][0]["expect"]["batteries"][0]["write"] = json!(true);
        assert!(t.replay(&invalid).is_err());
        assert!(
            t.replay(&json!({"profile":p,"frames":vec![input["frames"][0].clone();9]}))
                .is_err()
        );
    }

    #[test]
    fn diff_uses_position_even_if_field_order_changes_and_partial_results_do_not_match() {
        let mut t = target();
        assert_eq!(t.diff()["hasPrevious"], false);
        t.previous = t.draft.sample.clone();
        t.previous["fields"].as_array_mut().unwrap().reverse();
        t.previous["fields"][2]["percent"] = json!(12);
        t.previous["fields"][1]["source"]["reportId"] = json!(2);
        let d = t.diff();
        assert_eq!(d["fields"][0]["before"], 12);
        assert_eq!(d["fields"][0]["changed"], true);
        assert!(d["fields"][1]["before"].is_null());
        assert_eq!(d["fields"][2]["changed"], false);
        let names = ["TX1".to_owned(), "TX2".to_owned()];
        for part in 0..2 {
            reference(&mut t, &names, part, 60, &[0]);
            reference(&mut t, &names, part, 52, &[0]);
        }
        assert!(
            t.matched().is_none(),
            "same byte cannot describe two different batteries"
        );
        t.draft.references[0]["truncated"] = json!(true);
        assert_eq!(t.candidates()["groups"][0]["state"], "incomplete");
    }
}
