//! Offline analysis of already filtered observations. None of these operations
//! can initiate a hardware read, submit a proposal or mark a test as passed.
use super::{Reference, Result, Task, custom, field_profile, reports};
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

fn check_names(names: &[String]) -> Result<()> {
    if !(1..=8).contains(&names.len())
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
    Ok(())
}

pub(super) fn selection(data: &Value) -> Result<(String, Vec<String>)> {
    if data.get("component").is_none() && data.get("components").is_none() {
        return Ok((String::new(), vec![]));
    }
    let names: Vec<String> =
        serde_json::from_value(data["components"].clone()).map_err(|_| "请选择设备部件")?;
    let name = data["component"].as_str().ok_or("请选择设备部件")?;
    check_names(&names)?;
    if !names.iter().any(|n| n == name) {
        return Err("请选择设备部件".into());
    }
    Ok((name.to_owned(), names))
}

impl Task {
    pub(super) fn add_reference(&mut self, reference: Reference<'_>, sample: &Value) -> Result<()> {
        let Reference {
            percent,
            component,
            components,
            kind,
        } = reference;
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
        if let Some(kind) = kind {
            self.draft.component_kind = Some(kind.to_owned());
        }
        let refs = &mut self.draft.references;
        if self.draft.components != components {
            self.draft.components = components.to_vec();
            // Reference evidence is keyed by the exact part name, not its slot.
            // A reorder or a new part must not erase the other parts.
            refs.retain(|r| components.iter().any(|name| name == label(r)));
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
    fn combine(
        &self,
        names: &[String],
        sources: &[Value],
        kind: Option<&str>,
        fields: Option<&[Value]>,
    ) -> Result<Value> {
        let Some(first) = sources.first() else {
            return Err("没有可比对的报告".into());
        };
        if sources.iter().any(|s| {
            ["vid", "pid", "usagePage", "usage"]
                .iter()
                .any(|k| s[k] != first[k])
        }) {
            return Err("各部件需要来自同一设备的同一接口".into());
        }
        let mut src = channel(first);
        if names.is_empty() {
            src = first.clone()
        } else {
            check_names(names)?;
            if names.len() != sources.len() {
                return Err("请选择设备部件".into());
            }
            // Profile slots are local and ordered by first use. They are not
            // descriptor indices. Reuse one slot for fields on the same report.
            let mut slots = vec![first];
            let mut cells = Vec::new();
            for (i, (name, source)) in names.iter().zip(sources).enumerate() {
                let index = slots
                    .iter()
                    .position(|r| same_report(source, r))
                    .unwrap_or_else(|| {
                        slots.push(source);
                        slots.len() - 1
                    });
                let mut cell = json!({"name":name,"offset":source["offset"],"mask":source["mask"],
                    "min":source["min"],"max":source["max"]});
                if index != 0 {
                    cell["report"] = json!(index);
                }
                if let Some(overrides) = fields {
                    let values = overrides
                        .get(i)
                        .and_then(Value::as_object)
                        .ok_or("请选择设备部件")?;
                    cell.as_object_mut().unwrap().extend(values.clone());
                }
                cells.push(cell);
            }
            src["batteries"] = json!(cells);
            if slots.len() > 1 {
                src["reports"] = json!(
                    slots[1..]
                        .iter()
                        .map(|r| json!({
                            "type":r["type"],"reportId":r["reportId"],"length":r["length"]
                        }))
                        .collect::<Vec<_>>()
                );
            }
        }
        let selected = kind.or(self.draft.component_kind.as_deref());
        // Component labels describe positions, not the device category.
        let p = field_profile(&self.draft.target, &src, selected);
        self.validated(&json!({"profile":p}))
    }
    pub(super) fn matched(&self) -> Option<Value> {
        let sources = self
            .evidence_groups()
            .iter()
            .map(Evidence::unique)
            .collect::<Option<Vec<_>>>()?;
        self.combine(&self.draft.components, &sources, None, None)
            .ok()
    }
    // Desktop progress never needs the report bytes or field positions.
    pub(super) fn reference_progress(&self) -> Vec<Value> {
        self.evidence_groups().into_iter().map(|group| {
            json!({"name":group.name,"state":group.state(),"matches":group.sources.len()})
        }).collect()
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
        if !super::tools::tool_args("template", args) {
            return Err("工具参数超出范围".into());
        }
        let r = reports(&self.draft.target)
            .get(position(&args["report"])?)
            .ok_or("候选字段不存在")?;
        let names = if let Some(value) = args.get("components") {
            let names: Vec<String> =
                serde_json::from_value(value.clone()).map_err(|_| "请选择设备部件")?;
            check_names(&names)?;
            names
        } else {
            vec![]
        };
        let fields = args["fields"].as_array().map(Vec::as_slice);
        let offsets = args["offsets"].as_array().ok_or("请选择设备部件")?;
        if names.len().max(1) != offsets.len() {
            return Err("请选择设备部件".into());
        }
        let indices = args
            .get("reportIndices")
            .map(|v| {
                v.as_array()
                    .filter(|slots| slots.len() == offsets.len() && slots[0] == args["report"])
                    .ok_or("报告列表需要按部件顺序填写，并以主报告开头")
            })
            .transpose()?;
        let sources = offsets
            .iter()
            .enumerate()
            .map(|(i, at)| {
                let selected = if let Some(slots) = indices {
                    reports(&self.draft.target)
                        .get(position(&slots[i])?)
                        .ok_or("候选字段不存在")?
                } else {
                    r
                };
                let mut source = channel(selected);
                source["offset"] = at.clone();
                source["mask"] = json!(255);
                source["min"] = json!(0);
                source["max"] = json!(100);
                Ok(source)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(
            json!({"verified":false,"profile":self.combine(&names,&sources,super::tools::part_kind(args)?,fields)?}),
        )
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
        Ok(
            json!({"verified":false,"profile":self.combine(&names,&sources,super::tools::part_kind(args)?,None)?}),
        )
    }
    pub(super) fn audit(&self) -> Value {
        let profile = &self.draft.profile;
        let test = &self.test;
        let matching = self.matched();
        let source = &profile["source"];
        let reference_source = matching.as_ref().map(|p| &p["source"]);
        let consistent = reference_source.map(|r| {
            // A field at the same byte in another report is not the
            // independently verified field. Do not attest query semantics.
            if !same_report(source, r)
                || source["reports"] != r["reports"]
                || source["query"] != r["query"]
                || source["prefix"] != r["prefix"]
                || source["prefixMask"] != r["prefixMask"]
                || source["batteries"].as_array().is_some_and(|cells| {
                    cells
                        .iter()
                        .any(|c| c.get("scale").is_some_and(|s| s != "percent"))
                })
            {
                return false;
            }
            let same_level = |a: &Value, b: &Value| {
                ["offset", "mask", "min", "max"]
                    .iter()
                    .all(|k| a[*k] == b[*k])
                    && a["report"].as_u64().unwrap_or(0) == b["report"].as_u64().unwrap_or(0)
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
        let parts = test["batteries"].as_array().into_iter().flatten().map(|c| {
            let scale = source["batteries"].as_array()
                .and_then(|v| v.iter().find(|b| b["name"] == c["name"]))
                .and_then(|b| b["scale"].as_str())
                .unwrap_or("percent");
            let valid = c["online"] == true && c["percent"].as_i64().is_some_and(|n| (0..=100).contains(&n));
            json!({"name": c["name"], "online": c["online"], "scale": scale, "status":c["status"],
                "hasReading": valid, "hasExactPercent": valid && scale == "percent" && !has_label(c)})
        }).collect::<Vec<_>>();
        json!({"proposed":!profile.is_null(),"tested":!test.is_null(),"levelFieldsMatchReferences":consistent,"parts":parts,
            "requiresUserConfirmation":true,"flagsVerified":false})
    }
    pub(super) fn replay(&self, args: &Value) -> Result<Value> {
        let p = self.validated(args)?;
        if let Some(source) = args["observed"].as_str() {
            return self.observed(&p, source);
        }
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
            let hex = &f["hex"];
            if !(hex.is_string()
                || hex.as_array().is_some_and(|items| {
                    (1..=8).contains(&items.len()) && items.iter().all(Value::is_string)
                }))
            {
                return Err("工具参数超出范围".into());
            }
            let decoded = custom::command("preview", json!({"profile":p,"packet":hex}));
            match decoded {
                Ok(mut d) => {
                    hide_ranking_values(&mut d);
                    let matches = f
                        .get("expect")
                        .map(|e| compare_expected(&d, e))
                        .transpose()?;
                    let mut row = json!({"decoded":true,"matches":matches,"charging":d["charging"],
                        "batteries":d.get("batteries").cloned().unwrap_or_else(||json!([]))});
                    if has_label(&d) {
                        row["level"] = d["level"].clone();
                    } else {
                        row["percent"] = d["percent"].clone();
                    }
                    results.push(row);
                }
                Err(error) => results.push(json!({"decoded":false,"error":error})),
            }
        }
        Ok(json!({"hardwareRead":false,"source":"supplied","results":results}))
    }
}

fn has_label(v: &Value) -> bool {
    v["level"].as_str().is_some_and(|s| !s.is_empty())
}

// A nonempty level is the device-facing unit. Keep internal ranking numbers
// out of model/CLI/MCP results, without changing the desktop confirmation.
pub(crate) fn hide_ranking_values(reading: &mut Value) {
    fn trim(v: &mut Value) {
        if has_label(v)
            && let Some(map) = v.as_object_mut()
        {
            map.remove("percent");
        }
    }
    trim(reading);
    if let Some(cells) = reading.get_mut("batteries").and_then(Value::as_array_mut) {
        cells.iter_mut().for_each(trim);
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
                "status" if cell && super::tools::valid_status(v) => (),
                "charging" if v.is_boolean() => (),
                "percent" if v.as_i64().is_some_and(|x| (-1..=100).contains(&x)) => (),
                "level" if v.as_str().is_some_and(|s| s.chars().count() <= 16) => {
                    matched &= actual.is_object()
                        && actual[k].as_str().unwrap_or_default() == v.as_str().unwrap();
                    continue;
                }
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

    #[test]
    fn unknown_receiver_routes_by_evidence_without_a_product_table() {
        let mut t = target();
        t.draft.target = json!({"name":"Unlisted","vid":41388,"pid":201,"reports":[{"type":"input","reportId":13,"length":24}]});
        t.draft.sample = json!({"fields":[],"reportsRead":0});
        assert_eq!(t.suggested_source(), "compareReports");
        t.draft.target["reports"][0]["outputIds"] = json!([13]);
        assert_eq!(t.inspect()["suggestedSource"], "observeVendor");
        assert!(!t.has_usb());
        t.draft.sample = json!({"fields":[{"percent":61}],"reportsRead":1});
        assert_eq!(t.suggested_source(), "compareReports");
        t.draft.sample["truncated"] = json!(true);
        assert_eq!(t.suggested_source(), "observeVendor");
        t.draft.target["reports"][0]["outputIds"] = json!([]);
        t.draft.target["reports"][0]["featureIds"] = json!([27]);
        assert_eq!(t.suggested_source(), "observeVendor");
        t.draft.profile = json!({"name":"Example"});
        assert_eq!(t.suggested_source(), "review");
    }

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

    #[test]
    fn observed_replay_is_session_scoped_and_optional() {
        for (passive, usb, expected) in [
            (false, false, json!(null)),
            (true, false, json!(["capture"])),
            (false, true, json!(["usb"])),
            (true, true, json!(["capture", "usb"])),
        ] {
            let mut tools = crate::assist::tools();
            crate::assist::scope_task_tools(tools.as_array_mut().unwrap(), false, passive, usb);
            let f = tools
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["function"]["name"] == "replay")
                .unwrap();
            assert_eq!(
                f["function"]["parameters"]["properties"]["observed"]["enum"],
                expected
            );
        }
    }
    #[test]
    fn arbitrary_parts_and_mixed_units_on_distinct_reports() {
        let mut t = target();
        t.draft.target = json!({"name":"Workshop pack","vid":4660,"pid":43981,"reports":[
            {"type":"feature","vid":4660,"pid":43981,"usagePage":65311,"usage":7,"reportId":32,"length":7},
            {"type":"input","vid":4660,"pid":43981,"usagePage":65311,"usage":7,"reportId":18,"length":6}
        ]});
        let args = json!({"report":0,"reportIndices":[0,1,1],"offsets":[1,2,3],
        "components":["Left","Right","Spare"],"kind":"other","fields":[
            {"scale":"bars","mask":7,"max":4,"charge":{"report":1,"offset":4,"mask":1}},
            {"scale":"state","mask":3,"max":3,"states":[{"raw":0,"label":"normal"},{"raw":3,"label":"low"}]},
            {"online":{"report":0,"offset":4,"mask":2}}
        ]});
        let built = t.template(&args).unwrap();
        assert_eq!(built["profile"]["kind"], "other");
        assert_eq!(built["verified"], false);
        let result = custom::command(
            "preview",
            json!({"profile":built["profile"],
            "packet":["20 03 00 00 02 00 00","12 00 03 4D 01 00"]}),
        )
        .unwrap();
        assert_eq!(result["batteries"][0]["level"], "3/4");
        assert_eq!(result["batteries"][0]["charging"], true);
        assert_eq!(result["batteries"][1]["level"], "Low");
        assert_eq!(result["batteries"][2]["percent"], 77);
        for k in ["report", "query", "name", "vid", "offset", "length"] {
            let mut bad = args.clone();
            bad["fields"][0][k] = json!(1);
            assert!(!tool_args("template", &bad));
            assert!(t.template(&bad).is_err());
        }
        let mut bad = args.clone();
        bad["fields"][0]["charge"]["report"] = json!(5);
        assert!(t.template(&bad).is_err());
        assert!(!tool_args(
            "template",
            &json!({"report":0,"layout":"dualMic","offsets":[1,2]})
        ));
    }

    fn reference(t: &mut Task, names: &[String], role: usize, percent: u8, positions: &[usize]) {
        let samples = positions
            .iter()
            .map(|i| json!({"source":t.draft.sample["fields"][i]["source"],"percent":percent}))
            .collect::<Vec<_>>();
        t.add_reference(
            Reference {
                percent: percent.into(),
                component: &names[role],
                components: names,
                kind: None,
            },
            &json!({"fields":samples,"truncated":false}),
        )
        .unwrap()
    }

    fn desktop(t: &mut Task, data: Value, index: usize) {
        let (component, components) = selection(&data).unwrap();
        let reading = Reference {
            percent: data["percent"].as_u64().unwrap(),
            component: &component,
            components: &components,
            kind: super::super::tools::part_kind(&data).unwrap(),
        };
        let sample = json!({"fields":[{"source":t.draft.sample["fields"][index]["source"],"percent":reading.percent}],"truncated":false});
        t.add_reference(reading, &sample).unwrap();
    }

    #[test]
    fn every_device_kind_survives_scalar_comparison_index_proposal_and_named_templates() {
        for k in super::super::tools::KINDS {
            let mut t = target();
            t.draft.target["name"] = json!("Wireless Headphones");
            desktop(&mut t, json!({"percent":80,"kind":k}), 1);
            desktop(&mut t, json!({"percent":73}), 1);
            let p = t.matched().unwrap();
            assert_eq!(p["kind"], k);
            assert_eq!(t.inspect()["ruleExample"]["kind"], k);
            assert_eq!(t.inspect()["componentKind"], k);
            assert_eq!(t.view()["componentKind"], k);
            assert_eq!(t.validated(&json!({"index":1})).unwrap(), p);
            assert_eq!(
                t.template(&json!({"report":0,"offsets":[3]})).unwrap()["profile"],
                p
            );
            assert_eq!(
                t.propose(&json!({"index":1,"evidence":"documented single level"}))
                    .unwrap(),
                p
            );
            let wrong = if k == "other" { "mouse" } else { "other" };
            let mut bad = p.clone();
            bad["kind"] = json!(wrong);
            assert!(t.validated(&json!({"profile":bad})).is_err());
            let one = json!({"report":0,"offsets":[3],"components":["Left"],"kind":k});
            let named = t.template(&one).unwrap();
            assert_eq!(named["profile"]["kind"], k);
            assert_eq!(
                named,
                t.compose(&json!({"components":[{"name":"Left","index":1}]}))
                    .unwrap()
            );
        }
    }

    #[test]
    fn keyboard_and_named_receiver_replay_keep_user_order_and_independent_levels() {
        let mut keyboard = target();
        desktop(&mut keyboard, json!({"percent":90,"kind":"keyboard"}), 0);
        desktop(&mut keyboard, json!({"percent":84,"kind":"keyboard"}), 0);
        let p = keyboard.compare()["profile"].clone();
        assert_eq!(p["kind"], "keyboard");
        let frame = "01 AA 54 26 47 07 02 00";
        let read = keyboard
            .replay(&json!({"profile":p,"frames":[{"hex":frame,"expect":{"percent":84}}]}))
            .unwrap();
        assert_eq!(read["results"][0]["matches"], true);
        let mut receiver = target();
        let names = ["茶室鼠标", "Travel Board"];
        for (i, level) in [(0, 45), (1, 90), (0, 38), (1, 84)] {
            let data =
                json!({"percent":level,"component":names[i],"components":names,"kind":"other"});
            desktop(&mut receiver, data, 1 - i);
        }
        let p = receiver.matched().unwrap();
        assert_eq!(p["kind"], "other");
        let template = json!({"report":0,"components":names,"offsets":[3,2],"kind":"other"});
        assert_eq!(receiver.template(&template).unwrap()["profile"], p);
        let compose =
            json!({"components":[{"name":names[0],"index":1},{"name":names[1],"index":0}]});
        assert_eq!(receiver.compose(&compose).unwrap()["profile"], p);
        let mut reversed = p.clone();
        reversed["source"]["batteries"]
            .as_array_mut()
            .unwrap()
            .reverse();
        assert!(receiver.validated(&json!({"profile":reversed})).is_err());
        let expect = json!({"percent":38,"batteries":[{"name":names[0],"percent":38},{"name":names[1],"percent":84}]});
        let read = receiver
            .replay(&json!({"profile":p,"frames":[{"hex":frame,"expect":expect}]}))
            .unwrap();
        assert_eq!(read["results"][0]["matches"], true);
        assert_eq!(
            receiver
                .propose(&json!({"profile":p,"evidence":"two independent pairs"}))
                .unwrap(),
            p
        );
        assert!(receiver.test.is_null());
    }

    #[test]
    fn names_and_explicit_offsets_work_for_any_subset_and_order() {
        let mut task = target();
        for (names, offsets) in [
            (json!(["Case"]), json!([4])),
            (json!(["Left"]), json!([2])),
            (json!(["Right"]), json!([3])),
            (json!(["Case", "Left"]), json!([4, 2])),
            (json!(["Right", "Case", "Left"]), json!([3, 4, 2])),
            (json!(["主麦"]), json!([4])),
            (
                json!(["Channel C", "Channel A", "Channel B"]),
                json!([4, 2, 3]),
            ),
        ] {
            let kind = if names[0] == "主麦" || names[0] == "Channel C" {
                "microphone"
            } else {
                "headset"
            };
            let args = json!({"components":names,"offsets":offsets,"kind":kind,"report":0});
            assert!(tool_args("template", &args));
            let built = task.template(&args).unwrap();
            let indices = names
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, n)| json!({"name":n,"index":offsets[i].as_u64().unwrap()-2}))
                .collect::<Vec<_>>();
            let args = json!({"components":indices,"kind":kind});
            assert!(tool_args("compose", &args));
            assert_eq!(task.compose(&args).unwrap(), built);
            assert_eq!(built["profile"]["kind"], kind);
            for (i, cell) in built["profile"]["source"]["batteries"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
            {
                assert_eq!(cell["name"], names[i]);
                assert_eq!(cell["offset"], offsets[i]);
            }
        }
        for req in [
            json!({"report":0,"offsets":[1,2],"components":["One"]}),
            json!({"report":0,"offsets":[1,2],"components":["Left","left"]}),
            json!({"report":0,"offsets":[1],"components":["   "]}),
            json!({"report":0,"offsets":[1],"components":["One"],"layout":"single"}),
            json!({"report":0,"offsets":[1],"components":["One"],"kind":"not-a-kind"}),
            json!({"report":0,"components":["One"]}),
            json!({"report":0,"offsets":[1,2]}),
            json!({"report":0,"components":vec!["a";9],"offsets":vec![1;9]}),
        ] {
            assert!(task.template(&req).is_err(), "{req}")
        }
        let original = ["Left".into(), "Case".into()];
        reference(&mut task, &original, 0, 81, &[0]);
        reference(&mut task, &original, 0, 75, &[0]);
        reference(&mut task, &original, 1, 36, &[2]);
        let reordered = ["Case".into(), "Left".into()];
        reference(&mut task, &reordered, 0, 31, &[2]);
        let p = task.matched().unwrap();
        assert_eq!(p["source"]["batteries"][0]["name"], "Case");
        assert_eq!(p["source"]["batteries"][1]["name"], "Left");
        let trimmed = ["Left".into()];
        reference(&mut task, &trimmed, 0, 72, &[0]);
        assert_eq!(task.component_references().len(), 3);
        let restored = ["Case".into(), "Left".into()];
        reference(&mut task, &restored, 0, 29, &[2]);
        assert!(
            task.matched().is_none(),
            "removed part must not inherit stale data"
        );
        assert_eq!(
            task.reference_progress(),
            vec![
                json!({"name":"Case","state":"needsChange","matches":1}),
                json!({"name":"Left","state":"unique","matches":1})
            ]
        );
        assert_eq!(task.candidates()["groups"][0]["state"], "needsChange");
        assert_eq!(task.candidates()["groups"][1]["state"], "unique");
    }

    #[test]
    fn eight_custom_mics_save_resume_and_replay_within_task_limits() {
        let mut t = target();
        let dir = std::env::temp_dir().join(format!("batteryhub-assist-{}", t.id));
        let offsets = [9u8, 3, 11, 8, 10, 6, 2, 5];
        let names = (0..8)
            .map(|i| format!("采访组第{}号", i + 1))
            .collect::<Vec<_>>();
        let base = &mut t.draft.target["reports"][0];
        base["length"] = json!(16);
        let fields = offsets
            .iter()
            .enumerate()
            .map(|(i, offset)| {
                let mut source = channel(base);
                source["offset"] = json!(offset);
                source["mask"] = json!(255);
                source["min"] = json!(0);
                source["max"] = json!(100);
                json!({"source":source,"percent":70+i})
            })
            .collect::<Vec<_>>();
        t.draft.sample = json!({"fields":fields,"truncated":false});
        for (pass, level) in [70, 64].into_iter().enumerate() {
            for i in 0..8 {
                let args = json!({"component":names[i],"components":names,"kind":"microphone"});
                let (part, parts) = selection(&args).unwrap();
                t.draft.component_kind = super::super::tools::part_kind(&args)
                    .unwrap()
                    .map(str::to_owned);
                let sources = if pass == 0 {
                    vec![i, (i + 3) % 8]
                } else {
                    vec![i]
                };
                assert_eq!(part, parts[i]);
                reference(&mut t, &parts, i, level + i as u8, &sources);
                if pass == 0 || i < 7 {
                    assert!(t.matched().is_none())
                }
            }
            t.save_to(&dir).unwrap();
            let restored = super::super::load_from(&dir).unwrap();
            assert_eq!(restored.references.len(), (pass + 1) * 8);
            assert_eq!(restored.components, names);
            t = Task::new(restored).unwrap();
            assert_eq!(t.remaining, 24);
            assert!(t.test.is_null());
        }
        std::fs::remove_file(dir.join("pending-device.json")).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let profile = t.matched().unwrap();
        assert_eq!(profile["kind"], "microphone");
        assert_eq!(t.view()["componentKind"], "microphone");
        assert_eq!(
            t.view()["componentReferences"].as_array().unwrap().len(),
            16
        );
        let a = json!({"report":0,"components":names,"offsets":offsets});
        assert_eq!(t.template(&a).unwrap()["profile"], profile);
        let b = json!({"components":names.iter().enumerate().map(|(i,n)|json!({"name":n,"index":i})).collect::<Vec<_>>()});
        assert_eq!(t.compose(&b).unwrap()["profile"], profile);
        let args = json!({"profile":profile,"evidence":"eight independent reference pairs"});
        assert!(super::super::tool_args("propose", &args));
        assert!(args.to_string().len() < 8192);
        assert_eq!(t.propose(&args).unwrap(), profile);
        let mut packet = [0u8; 16];
        packet[0] = 1;
        for (i, at) in offsets.iter().enumerate() {
            packet[usize::from(*at)] = 64 + i as u8;
        }
        let hex = packet
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let frame = json!({"hex":hex,"expect":{"percent":64}});
        let replay = json!({"profile":profile,"frames":vec![frame;8]});
        assert!(replay.to_string().len() < 8192);
        let simulated = t.replay(&replay).unwrap();
        for r in simulated["results"].as_array().unwrap() {
            assert_eq!(r["matches"], true);
            assert_eq!(r["batteries"].as_array().unwrap().len(), 8);
            for (i, n) in names.iter().enumerate() {
                assert_eq!(r["batteries"][i]["name"], *n);
                assert_eq!(r["batteries"][i]["percent"], 64 + i);
            }
        }
        assert!(t.test.is_null());
        assert_eq!(t.remaining, 24);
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
        assert_eq!(combined["kind"], "other");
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
    fn template_and_composition_reject_overlap_mixed_interfaces_and_unauthorized_inputs() {
        let mut t = target();
        let a = json!({"report":0,"components":["TX1","TX2"],"offsets":[2,3]});
        let b = json!({"components":[{"name":"TX1","index":0},{"name":"TX2","index":1}]});
        assert!(tool_args("template", &a) && tool_args("compose", &b));
        assert_eq!(t.template(&a).unwrap(), t.compose(&b).unwrap());
        let result = t.template(&a).unwrap();
        assert_eq!(result["verified"], false);
        assert_eq!(result["profile"]["kind"], "other");
        for offsets in [json!([2, 2]), json!([2, 8]), json!([2]), json!([0, 1])] {
            assert!(
                t.template(&json!({"report":0,"components":["TX1","TX2"],"offsets":offsets}))
                    .is_err()
            );
        }
        t.draft.sample["fields"][1]["source"]["reportId"] = json!(2);
        assert_eq!(
            t.compose(&b).unwrap()["profile"]["source"]["reports"][0]["reportId"],
            2
        );
        t.draft.sample["fields"][1]["source"]["reportId"] = json!(3);
        assert!(t.compose(&b).is_err());
        t.draft.sample["fields"][1]["source"]["reportId"] = json!(2);
        t.draft.sample["fields"][1]["source"]["usage"] = json!(7);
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
    fn template_compose_compare_and_audit_follow_report_slots_not_byte_offsets() {
        let mut t = target();
        let names = ["Keyboard", "Mouse", "Spare"].map(String::from);
        let second = &mut t.draft.sample["fields"][1]["source"];
        second["reportId"] = json!(2);
        second["offset"] = json!(2);
        let compose = json!({"components":[{"name":names[0],"index":1},{"name":names[1],"index":0},{"name":names[2],"index":2}]});
        let profile = t.compose(&compose).unwrap()["profile"].clone();
        let src = &profile["source"];
        assert_eq!(src["reportId"], 2);
        assert_eq!(src["reports"].as_array().unwrap().len(), 1);
        assert_eq!(src["reports"][0]["reportId"], 1);
        assert_eq!(src["batteries"][1]["report"], 1);
        assert_eq!(src["batteries"][2]["report"], 1);
        let mut template =
            json!({"report":1,"reportIndices":[1,0,0],"components":names,"offsets":[2,2,4]});
        assert!(tool_args("template", &template));
        assert_eq!(t.template(&template).unwrap()["profile"], profile);
        for ids in [
            json!([0, 1, 0]),
            json!([1, 0]),
            json!([1, 0, 256]),
            json!([1, 0, "0"]),
        ] {
            template["reportIndices"] = ids;
            assert!(!tool_args("template", &template));
            assert!(t.template(&template).is_err());
        }
        for (part, idx) in [(0, 1), (1, 0), (2, 2)] {
            reference(&mut t, &names, part, 91, &[idx]);
            reference(&mut t, &names, part, 86, &[idx]);
        }
        assert_eq!(t.compare()["profile"], profile);
        assert_eq!(t.candidates()["combinable"], true);
        t.propose(&json!({"profile":profile,"evidence":"three distinct report fields"}))
            .unwrap();
        assert_eq!(t.audit()["levelFieldsMatchReferences"], true);
        t.draft.profile["source"]["batteries"][2]["report"] = json!(0);
        assert_eq!(t.audit()["levelFieldsMatchReferences"], false);
        let frames = json!([
            {"hex":["02 AA 18 00 00 00 00 00","01 AA 25 00 3C 00 00 00"],"expect":{"percent":24,"batteries":[
                {"name":"Keyboard","percent":24},{"name":"Mouse","percent":37},{"name":"Spare","percent":60}]}},
            {"hex":["01 AA 25 00 3C 00 00 00","02 AA 18 00 00 00 00 00"]},
            {"hex":["02 AA 18 00 00 00 00 00"]}
        ]);
        let result = t
            .replay(&json!({"profile":profile,"frames":frames}))
            .unwrap();
        assert_eq!(result["hardwareRead"], false);
        assert_eq!(result["results"][0]["matches"], true);
        assert_eq!(result["results"][1]["decoded"], false);
        assert_eq!(result["results"][2]["decoded"], false);
        assert!(t.test.is_null());
    }

    #[test]
    fn query_and_every_reply_are_scoped_to_one_authorized_collection() {
        let mut t = target();
        let r = &mut t.draft.target["reports"][1];
        r["type"] = json!("input");
        r["outputIds"] = json!([3]);
        r["outputLength"] = json!(4);
        r["featureIds"] = json!([4]);
        r["featureLength"] = json!(3);
        let mut profile = t
            .template(&json!({"report":0,"components":["Receiver"],"offsets":[2]}))
            .unwrap()["profile"]
            .clone();
        let src = &mut profile["source"];
        src["reports"] = json!([{"type":"input","reportId":2,"length":8,"prefix":[187],
            "query":{"type":"output","bytes":[3,16,0,0],"timeoutMs":500}}]);
        src["batteries"][0]["charge"] = json!({"report":1,"offset":2,"mask":4});
        let mut proposal =
            json!({"profile":profile,"evidence":"documented receiver battery status"});
        let p = t.propose(&proposal).unwrap();
        assert_eq!(t.view()["requiresConfirmation"], true);
        assert_eq!(t.inspect()["requiresConfirmation"], true);
        assert_eq!(t.query_test_status()["requiresConfirmation"], true);
        assert_eq!(t.query_test_status()["hardwareRead"], false);
        assert!(t.read(false, &Value::Null).is_err());
        assert!(!t.allows_query(&json!({"profile":p})));
        assert!(!t.allows_query(&json!({"confirmQuery":true})));
        assert!(t.allows_query(&json!({"profile":p,"confirmQuery":true})));
        let simulation=t.replay(&json!({"profile":p,"frames":[{"hex":["01 AA 49 00 00 00 00 00","02 BB 04 00 00 00 00 00"],"expect":{"percent":73,"charging":true}}]})).unwrap();
        assert_eq!(simulation["results"][0]["matches"], true);
        assert_eq!(simulation["hardwareRead"], false);
        assert!(t.test.is_null());
        t.test =
            json!({"percent":73,"batteries":[{"name":"Receiver","charging":true,"percent":73}]});
        let mut data =
            json!({"confirm":true,"profile":p,"percent":73,"batteries":t.test["batteries"]});
        assert!(!t.confirmed(&data));
        data["confirmQuery"] = json!(true);
        assert!(t.confirmed(&data));
        assert_eq!(t.query_test_status()["cached"], true);
        assert_eq!(t.query_test_status()["hardwareRead"], false);
        assert_eq!(t.query_test_status()["percent"], 73);
        let extra = &mut proposal["profile"]["source"]["reports"][0];
        for (key, bad) in [
            ("reportId", json!(99)),
            ("length", json!(5)),
            ("type", json!("feature")),
            ("query", json!({"type":"output","bytes":[4,16,0,0]})),
            ("query", json!({"type":"output","bytes":[3,16,0]})),
            ("query", json!({"type":"feature","bytes":[3,16,0]})),
        ] {
            let mut invalid = p.clone();
            invalid["source"]["reports"][0][key] = bad;
            assert!(t.validated(&json!({"profile":invalid})).is_err(), "{key}");
        }
        extra["query"] = json!({"type":"feature","bytes":[4,16,0]});
        t.propose(&proposal).unwrap();
        assert!(t.test.is_null());
        assert!(!t.allows_query(&data));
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
    fn mixed_units_report_labels_without_implying_reference_percentages() {
        let mut t = target();
        let mut p = t.template(&json!({"report":0,"components":["Bar","State","Estimate","Exact"],"offsets":[2,3,4,5]})).unwrap()["profile"].clone();
        let cells = &mut p["source"]["batteries"];
        cells[0]["scale"] = json!("bars");
        cells[0]["max"] = json!(4);
        cells[1]["scale"] = json!("state");
        cells[1]["states"] = json!([{"raw":1,"label":"low"},{"raw":9,"label":"offline"}]);
        cells[2]["scale"] = json!("estimate");
        let input = json!({"profile":p,"frames":[
            {"hex":"01 AA 02 01 2A 57 00 00","expect":{"level":"Low","batteries":[
                {"name":"Bar","level":"2/4"},{"name":"State","level":"Low"},
                {"name":"Estimate","level":"~42%"},{"name":"Exact","percent":87}]}},
            {"hex":"01 AA 02 01 2A 57 00 00","expect":{"percent":15}},
            {"hex":"01 AA 02 09 2A 57 00 00","expect":{"level":"~42%","batteries":[{"name":"State","online":false}]}},
            {"hex":"01 AA 02 02 55 57 00 00","expect":{"level":"2/4","batteries":[{"name":"State","online":true,"percent":-1}]}},
            {"hex":"01 AA 02 01 2A 57 00 00","expect":{"batteries":[{"name":"Bar","percent":50}]}}
        ]});
        let replay = t.replay(&input).unwrap();
        let rows = &replay["results"];
        for (i, expected) in [true, false, true, true, false].iter().enumerate() {
            assert_eq!(rows[i]["matches"], *expected, "{rows}");
        }
        assert!(rows[0].get("percent").is_none());
        for i in 0..3 {
            assert!(rows[0]["batteries"][i].get("percent").is_none());
        }
        assert!(t.test.is_null());
        let names = ["Keyboard".to_string()];
        reference(&mut t, &names, 0, 85, &[0]);
        reference(&mut t, &names, 0, 75, &[0]);
        let mut p = t.matched().unwrap();
        p["source"]["batteries"][0]["scale"] = json!("estimate");
        t.propose(&json!({"profile":p,"evidence":"Synthetic test of documented linear endpoints"}))
            .unwrap();
        t.test = custom::command(
            "preview",
            json!({"profile":p,"packet":"01 AA 4B 00 00 00 00 00"}),
        )
        .unwrap();
        let audit = t.audit();
        assert_eq!(audit["levelFieldsMatchReferences"], false);
        assert_eq!(audit["parts"][0]["hasExactPercent"], false);
        assert_eq!(audit["parts"][0]["hasReading"], true);
        assert_eq!(audit["parts"][0]["scale"], "estimate");
    }

    #[test]
    fn replay_checks_independent_status_codes_and_rejects_mixed_flags() {
        let t = target();
        let mut p = t
            .template(&json!({"report":0,"components":["Unit"],"offsets":[2]}))
            .unwrap()["profile"]
            .clone();
        let cell = &mut p["source"]["batteries"][0];
        cell["status"] = json!({"offset":3,"mask":7,"states":[
            {"raw":0,"label":"normal"},{"raw":1,"label":"sleeping"},{"raw":2,"label":"charging"},
            {"raw":3,"label":"offline"},{"raw":4,"label":"error"}]});
        let frames = json!([
            {"hex":"01 AA 50 00 00 00 00 00","expect":{"percent":80,"batteries":[{"name":"Unit","status":"normal"}]}},
            {"hex":"01 AA 50 01 00 00 00 00","expect":{"percent":-1,"batteries":[{"name":"Unit","status":"sleeping"}]}},
            {"hex":"01 AA 50 02 00 00 00 00","expect":{"charging":true,"batteries":[{"name":"Unit","status":"charging"}]}},
            {"hex":"01 AA 50 03 00 00 00 00","expect":{"percent":-1,"batteries":[{"name":"Unit","status":"offline","online":false}]}},
            {"hex":"01 AA 50 04 00 00 00 00","expect":{"percent":-1,"batteries":[{"name":"Unit","status":"error"}]}},
            {"hex":"01 AA 50 05 00 00 00 00","expect":{"percent":-1,"batteries":[{"name":"Unit","status":"unknown"}]}}
        ]);
        let replay = t.replay(&json!({"profile":p,"frames":frames})).unwrap();
        for row in replay["results"].as_array().unwrap() {
            assert_eq!(row["matches"], true, "{row}");
        }
        let mut invalid = frames[0].clone();
        invalid["expect"]["batteries"][0]["status"] = json!("fake");
        assert!(t.replay(&json!({"profile":p,"frames":[invalid]})).is_err());
        p["source"]["batteries"][0]["charge"] = json!({"offset":4,"mask":1});
        assert!(t.validated(&json!({"profile":p})).is_err());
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
