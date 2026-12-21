//! Replay directly from the current grant. No user-supplied frames, no device
//! I/O, no task mutation and no implication that a command is safe to send.
use super::*;
use crate::assist::usb_analysis::{cycles::Plan, fields::compare_labels, sequence::exchanges};

impl Task {
    pub(in crate::assist) fn observed(&self, p: &Value, source: &str) -> Result<Value> {
        let live = self.live.as_ref().ok_or(DENIED)?;
        let slots = live.query_slots(&self.draft.target, p);
        if slots.len() != profile_reports(&p["source"]).count() {
            return Err(SCOPE.into());
        }
        let mut report = Report::default();
        match source {
            "capture" => {
                if has_query(p) {
                    return Err("被动回放无法验证主动查询，请使用 USB 采集记录。".into());
                }
                for row in &live.captures {
                    if row["source"] != "read" {
                        continue;
                    }
                    let packets = slots
                        .iter()
                        .map(|&(_, global)| {
                            let i = row["reports"]
                                .as_array()?
                                .iter()
                                .position(|r| *r == global)?;
                            row["hex"].get(i)
                        })
                        .collect::<Option<Vec<_>>>();
                    report.add(row, None, p, packets.map(|v| json!(v)));
                }
            }
            "usb" => {
                let usb = live.usb.as_ref().ok_or(traffic::NO_USB)?;
                if usb.running.is_some() {
                    return Err(traffic::BUSY.into());
                }
                report.usb(p, &usb.traces)?;
            }
            _ => return Err(SCOPE.into()),
        }
        Ok(report.finish(source))
    }
}

#[derive(Default)]
pub(super) struct Report {
    rows: Vec<Value>,
    levels: std::collections::BTreeMap<usize, std::collections::BTreeSet<String>>,
    incomplete: usize,
    incomplete_reasons: std::collections::BTreeMap<&'static str, usize>,
    queries: usize,
    failures: usize,
    conflicts: usize,
    observations: usize,
    unchecked: usize,
    ai_labels: usize,
}
impl Report {
    pub(super) fn usb(&mut self, p: &Value, traces: &[Value]) -> Result<()> {
        let plan = profile_reports(&p["source"]).collect::<Vec<_>>();
        let cycle = Plan::new(&plan);
        if plan.iter().any(|part| part["query"].is_null()) {
            return Err("USB 自动回放要求每份报告均有关联查询。".into());
        }
        self.queries = cycle.len();
        for trace in traces {
            let rows = exchanges(trace);
            for result in cycle.scan(&rows) {
                let cycle = match result {
                    Ok(c) => c,
                    Err(reason) => {
                        self.incomplete += 1;
                        *self.incomplete_reasons.entry(reason).or_default() += 1;
                        continue;
                    }
                };
                let packets = cycle
                    .replies
                    .iter()
                    .map(|packet| {
                        packet
                            .iter()
                            .map(|b| format!("{b:02X}"))
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect::<Vec<_>>();
                self.add(trace, Some(cycle.requests[0]), p, Some(json!(packets)));
                if let Some(row) = self.rows.last_mut() {
                    row["requests"] = json!(cycle.requests);
                    row["spanMs"] = json!(cycle.span_ms);
                    row["resumed"] = json!(cycle.resumed);
                    row["branches"] = json!(cycle.branches);
                }
            }
        }
        Ok(())
    }

    fn add(&mut self, origin: &Value, request: Option<usize>, p: &Value, packets: Option<Value>) {
        let Some(packet) = packets else {
            self.incomplete += 1;
            return;
        };
        let label = origin["label"].as_str().unwrap_or_default();
        let mut result =
            json!({"seq":origin["seq"],"request":request,"aiLabel":label.starts_with("AI · ")});
        if let Ok(mut d) = custom::command("preview", json!({"profile":p,"packet":packet})) {
            hide_ranking_values(&mut d);
            let checks = compare_labels(label, &d, &p["source"]);
            // One unchanged display seen in many polls is one control. AI
            // annotations and inconsistent rows never increase this count.
            let parts = d["batteries"].as_array().filter(|v| !v.is_empty());
            for part in 1..=parts.map_or(1, Vec::len) {
                let levels = self.levels.entry(part).or_default();
                if !label.starts_with("AI · ")
                    && checks["conflicts"] == json!([])
                    && checks["levelParts"]
                        .as_array()
                        .is_some_and(|v| v.contains(&json!(part)))
                {
                    let cell = parts.map_or(&d, |v| &v[part - 1]);
                    levels.insert(json!([cell["percent"], cell["level"]]).to_string());
                }
            }
            self.unchecked += usize::from(
                checks["unchecked"] != 0
                    || (checks["matched"] == 0 && checks["conflicts"] == json!([])),
            );
            self.ai_labels += usize::from(label.starts_with("AI · "));
            self.observations += usize::from(checks["matched"] != 0);
            self.conflicts += usize::from(checks["conflicts"] != json!([]));
            result["decoded"] = json!(true);
            result["checks"] = checks;
            for field in ["charging", "percent", "level", "batteries"] {
                if let Some(value) = d.get(field) {
                    result[field] = value.clone()
                }
            }
        } else {
            self.failures += 1;
            result["decoded"] = json!(false);
        }
        self.rows.push(result);
    }

    pub(super) fn finish(mut self, source: &str) -> Value {
        let total = self.rows.len();
        // Bound model context. Count every outcome, even omitted rows.
        if total > 8 {
            self.rows.drain(4..total - 4);
        }
        let controls = self
            .levels
            .iter()
            .map(|(part, levels)| json!({"part":part,"distinctLevels":levels.len()}))
            .collect::<Vec<_>>();
        json!({"source":source,"hardwareRead":false,"desktopControls":controls,"total":total,"omitted":total-self.rows.len(),
            "incomplete":self.incomplete,"incompleteReasons":self.incomplete_reasons,"queriesPerCycle":self.queries,"decodeFailures":self.failures,"rowsWithConflicts":self.conflicts,
            "rowsWithMatches":self.observations,"rowsUnchecked":self.unchecked,"aiLabeledRows":self.ai_labels,"results":self.rows})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assist::{tool_args, usb_analysis::sequence::supported};
    fn fixture() -> Value {
        let query = json!({"type":"output","bytes":[31,4,0]});
        let p = json!({"kind":"other","name":"Field pack","intervalSec":30,"source":{
        "vid":4660,"pid":43981,"usagePage":65280,"usage":7,
        "type":"input","length":5,"reportId":7,"prefix":[161],"query":query,
        "reports":[{"type":"input","length":5,"reportId":7,"prefix":[162],"query":query}],
        "batteries":[
          {"name":"Unit A","offset":2,"mask":7,"min":0,"max":5,"scale":"bars","charge":{"report":1,"offset":3,"mask":4}},
          {"name":"Unit B","offset":2,"mask":255,"min":0,"max":100,"report":1}
        ]}});
        custom::command("validate", json!({"profile":p})).unwrap()
    }
    fn trace(seq: usize, label: &str) -> Value {
        json!({"seq":seq,"label":label,"events":[
          {"ms":0,"kind":"output","incoming":false,"hex":"1F 04 00"},
          {"ms":10,"kind":"input","incoming":true,"hex":"07 A2 00 04 11"},
          {"ms":20,"kind":"input","incoming":true,"hex":"07 A1 03 00 11"}
        ]})
    }
    #[test]
    fn cannot_mix_requests_to_satisfy_a_multi_reply_query() {
        let p = fixture();
        let plan = profile_reports(&p["source"]).collect::<Vec<_>>();
        let mut broken = vec![];
        for i in 0..4 {
            let mut t = trace(i, "");
            t["events"].as_array_mut().unwrap().remove(1 + i % 2);
            broken.push(t);
        }
        assert!(plan.iter().all(|p| supported(&broken, &[p])));
        assert!(!supported(&broken, &plan));
        let mut ambiguous = trace(5, "");
        ambiguous["events"]
            .as_array_mut()
            .unwrap()
            .push(json!({"ms":30,"kind":"input","incoming":true,"hex":"07 A2 42 04 11"}));
        broken.push(ambiguous);
        broken.push(trace(6, ""));
        assert!(!supported(&broken, &plan));
        broken.push(trace(7, ""));
        assert!(supported(&broken, &plan));
        let mut summary = Report::default();
        summary.usb(&p, &broken).unwrap();
        assert_eq!(summary.incomplete, 5);
        assert_eq!(summary.rows.len(), 2);
        assert_eq!(summary.unchecked, 2);
    }
    #[test]
    fn multistep_replay_never_stitches_traces_or_crosses_intervening_commands() {
        let mut p = fixture();
        p["source"]["reports"].as_array_mut().unwrap().push(json!({
            "type":"input","length":5,"reportId":7,"prefix":[163],
            "query":{"type":"feature","bytes":[31,5,0]}
        }));
        p["source"]["batteries"][1]["charge"] = json!({"report":2,"offset":3,"mask":1});
        let p = custom::command("validate", json!({"profile":p})).unwrap();
        let mut good = trace(1, "p1=3/5 p1.charge=1 p2=0% p2.charge=1");
        good["events"].as_array_mut().unwrap().extend([
            json!({"ms":40,"kind":"feature","incoming":false,"hex":"1F 05 00"}),
            json!({"ms":60,"kind":"input","incoming":true,"hex":"07 A3 00 01 00"}),
        ]);
        let mut tail = good.clone();
        tail["events"].as_array_mut().unwrap().drain(0..3);
        let mut noise = good.clone();
        noise["events"].as_array_mut().unwrap().insert(
            3,
            json!({"ms":25,"kind":"output","incoming":false,"hex":"1F 05 00"}),
        );
        let mut missing = good.clone();
        missing["events"].as_array_mut().unwrap().remove(1);
        let mut conflict = good.clone();
        conflict["events"].as_array_mut().unwrap().insert(
            3,
            json!({"ms":22,"kind":"input","incoming":true,"hex":"07 A2 43 04 11"}),
        );
        let mut slow = good.clone();
        slow["events"][4]["ms"] = json!(550);
        let mut late = good.clone();
        late["events"][3]["ms"] = json!(1390);
        late["events"][4]["ms"] = json!(1401);
        let mut traces = [
            trace(0, ""),
            tail,
            noise,
            missing,
            conflict,
            slow,
            late,
            good,
        ];
        for (seq, t) in traces.iter_mut().enumerate() {
            t["seq"] = json!(seq);
        }
        let parts = profile_reports(&p["source"]).collect::<Vec<_>>();
        assert!(!Plan::new(&parts).repeated(&traces));
        let mut report = Report::default();
        report.usb(&p, &traces).unwrap();
        let v = report.finish("usb");
        assert_eq!(v["queriesPerCycle"], 2);
        assert_eq!(v["total"], 1);
        assert_eq!(v["incomplete"], 6);
        assert_eq!(
            v["incompleteReasons"],
            json!({"truncated":1,"interrupted":1,"missingOrAmbiguousReply":3,"spanExceeded":1})
        );
        let row = &v["results"][0];
        assert_eq!(row["requests"], json!([0, 3]));
        assert_eq!(row["spanMs"], 60);
        assert_eq!(row["seq"], 7);
        assert_eq!(row["checks"]["matched"], 4);
    }

    #[test]
    fn labelled_replay_verifies_units_not_ranks_and_keeps_omitted_failures() {
        let p = fixture();
        let mut rows = (1..=10)
            .map(|i| trace(i, "p1=3/5 p1.charge=1 p2=0%"))
            .collect::<Vec<_>>();
        rows[4]["label"] = json!("AI · p1=60% p2=1%");
        rows[5]["label"] = json!("p1=3/5 p2.charge=0");
        let mut summary = Report::default();
        summary.usb(&p, &rows).unwrap();
        let v = summary.finish("usb");
        assert_eq!(v["total"], 10);
        assert_eq!(v["omitted"], 2);
        assert_eq!(v["rowsWithConflicts"], 1);
        assert_eq!(v["rowsUnchecked"], 1);
        assert_eq!(v["aiLabeledRows"], 1);
        assert_eq!(v["desktopControls"][0]["distinctLevels"], 1);
        assert_eq!(v["results"][0]["checks"]["matched"], 3);
        assert!(v["results"][0]["batteries"][0].get("percent").is_none());
        assert_eq!(v["hardwareRead"], false);
        assert!(!v.to_string().contains("07 A2"));
        for bad in [
            json!({"profile":p}),
            json!({"profile":p,"observed":"other"}),
            json!({"profile":p,"observed":"usb","frames":[]}),
        ] {
            assert!(!tool_args("replay", &bad));
        }
        assert!(tool_args("replay", &json!({"profile":p,"observed":"usb"})));
    }
}
