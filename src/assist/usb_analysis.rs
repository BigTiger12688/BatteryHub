//! Device-independent evidence. No descriptors, driver tables, VID/PID or example profiles.
//! Pair only within one trace. A repeated sequence does not authorize a write.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Group {
    rows: Vec<(u64, usize, u64, Vec<u8>)>,
    sent: Option<(u64, usize)>,
    delays: Vec<u64>,
}

pub(super) mod cycles;
mod dependencies;
pub(super) mod fields;
mod flows;
pub(super) mod sequence;
use fields::fields;
pub(super) use fields::valid_label;

/// Passive HID snapshots and confirmed trials have no USB timing. Separate
/// each authorized descriptor, source and reply occurrence within a group.
pub(crate) fn snapshots(captures: &[Value]) -> Vec<Value> {
    let mut groups = BTreeMap::new();
    let mut labels = BTreeMap::new();
    for row in captures {
        let Some(seq) = row["seq"].as_u64() else {
            continue;
        };
        labels.insert(seq, row["label"].as_str().unwrap_or_default());
        let mut seen = BTreeMap::<u64, usize>::new();
        let (Some(reports), Some(hex)) = (row["reports"].as_array(), row["hex"].as_array()) else {
            continue;
        };
        for (index, (report, packet)) in reports.iter().zip(hex).enumerate() {
            let (Some(report), Some(text)) = (report.as_u64(), packet.as_str()) else {
                continue;
            };
            let Ok(bytes) = text
                .split_ascii_whitespace()
                .map(|b| u8::from_str_radix(b, 16))
                .collect::<Result<Vec<_>, _>>()
            else {
                continue;
            };
            let Some(&id) = bytes.first() else { continue };
            let nth = seen.entry(report).or_default();
            let key = (
                report,
                row["source"].as_str().unwrap_or("read"),
                *nth,
                id,
                bytes.len(),
            );
            *nth += 1;
            groups
                .entry(key)
                .or_insert_with(Group::default)
                .rows
                .push((seq, index, 0, bytes));
        }
    }
    groups
        .into_iter()
        .filter(|(_, group)| group.rows.len() >= 2)
        .take(8)
        .map(|((report, source, nth, id, len), g)| {
            json!({"report":report,"reportId":id,"source":source,"occurrence":nth,"length":len,
            "count":g.rows.len(),"changed":changes(&g),"fields":fields(&g,&labels)})
        })
        .collect()
}

fn changes(g: &Group) -> Vec<usize> {
    let data = &g.rows[0].3;
    (1..data.len())
        .filter(|&i| g.rows.iter().any(|row| row.3[i] != data[i]))
        .collect()
}

pub fn analyze(traces: &[Value]) -> Value {
    let mut groups = BTreeMap::<_, Group>::new();
    let mut labels = BTreeMap::new();
    let mut latest = Value::Null;
    let (mut incoming, mut outgoing) = (0, 0);
    for trace in traces {
        let Some(seq) = trace["seq"].as_u64() else {
            continue;
        };
        let (in_before, out_before) = (incoming, outgoing);
        let mut paired = std::collections::BTreeSet::new();
        labels.insert(seq, trace["label"].as_str().unwrap_or_default());
        let mut last = None;
        let mut seen = BTreeMap::<_, usize>::new();
        for (i, e) in trace["events"].as_array().into_iter().flatten().enumerate() {
            let Some(time) = e["ms"].as_u64() else {
                continue;
            };
            let Some(hex) = e["hex"].as_str() else {
                continue;
            };
            let Some(kind) = e["kind"].as_str() else {
                continue;
            };
            if e["incoming"] == false {
                outgoing += 1;
                last = Some((time, i, kind, hex));
                seen.clear();
                continue;
            }
            incoming += 1;
            let Ok(bytes) = hex
                .split_ascii_whitespace()
                .map(|x| u8::from_str_radix(x, 16))
                .collect::<Result<Vec<_>, _>>()
            else {
                continue;
            };
            let Some(&id) = bytes.first() else { continue };
            let reply = (kind, id, bytes.len());
            let req = last.filter(|(at, _, _, _)| time.checked_sub(*at).is_some_and(|d| d <= 1000));
            // Some receivers multiplex parts on one report ID. Keep subsequent
            // replies separate, but do not count duplicates as extra requests.
            let occurrence = if req.is_some() {
                let n = seen.entry(reply).or_default();
                let index = *n;
                *n += 1;
                index
            } else {
                0
            };
            let group = groups
                .entry((req.map(|(_, _, k, h)| (k, h)), reply, occurrence))
                .or_default();
            if let Some((at, index, _, _)) = req {
                paired.insert(index);
                group.sent.get_or_insert((seq, index));
                group.delays.push(time - at);
            }
            group.rows.push((seq, i, time, bytes));
        }
        let (received, sent) = (incoming - in_before, outgoing - out_before);
        let status = match (received, sent, paired.len()) {
            (0, 0, _) => "empty",
            (0, _, _) => "requestsOnly",
            (_, 0, _) => "inputOnly",
            (_, _, 0) => "unpaired",
            _ => "paired",
        };
        latest = json!({"seq":seq,"incoming":received,"outgoing":sent,"pairs":paired.len(),"status":status});
    }
    let mut ranked = groups.into_iter().collect::<Vec<_>>();
    ranked.sort_by_key(|(_, g)| std::cmp::Reverse((g.rows.len(), g.sent.is_some())));
    let pairs: usize = ranked
        .iter()
        .filter(|((_, _, n), _)| *n == 0)
        .map(|(_, g)| g.delays.len())
        .sum();
    let repeats = ranked
        .iter()
        .filter(|((_, _, n), g)| *n == 0 && g.sent.is_some() && g.rows.len() >= 2)
        .count();
    let sequences = sequence::hints(traces);
    let mut next = if incoming == 0 && outgoing == 0 {
        "openPage"
    } else if incoming == 0 {
        "checkReports"
    } else if !sequences.is_empty() {
        "sequence"
    } else if repeats == 0 && outgoing > 0 {
        "repeat"
    } else {
        "changeState"
    };
    let mut results = vec![];
    for ((_, (kind, id, length), occurrence), g) in ranked.iter().take(8) {
        let first = &g.rows[0];
        let changes = changes(g);
        let stable = changes.first().copied().unwrap_or(*length).min(17);
        let mut periods = g
            .rows
            .windows(2)
            .filter(|r| r[0].0 == r[1].0)
            .map(|r| r[1].2.saturating_sub(r[0].2))
            .collect::<Vec<_>>();
        periods.sort_unstable();
        let candidates = fields(g, &labels);
        if next == "changeState"
            && candidates.iter().any(|c| {
                c["matches"] == 1
                    && matches!(c["unit"].as_str(), Some("percent" | "bars" | "state"))
            })
        {
            next = "verify"
        }
        results.push(json!({"kind":kind,"reportId":id,"length":length,"count":g.rows.len(),
            "occurrence":occurrence,"request":g.sent,"reply":[first.0,first.1],"maxDelayMs":g.delays.iter().max(),
            "medianIntervalMs":periods.get(periods.len()/2),"constantStart":if g.rows.len()>1 {&first.3[1..stable]}else{&[]},
            "changed":changes.iter().take(32).collect::<Vec<_>>(),"fields":candidates}));
    }
    let cycles = cycles::discover(traces, &results);
    json!({"latest":latest,"flows":flows::hints(traces),"dependencies":dependencies::hints(traces),"cycles":cycles,"sequences":sequences,"incoming":incoming,"outgoing":outgoing,"pairs":pairs,"repeated":repeats,"next":next,"groups":results,"totalGroups":ranked.len()})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn trace(seq: u8, label: &str, reply: &str) -> Value {
        json!({"seq":seq,"label":label,"events":[{"ms":1,"kind":"output","incoming":false,"hex":"0A 17 32"},{"ms":15,"kind":"input","incoming":true,"hex":reply}]})
    }
    #[test]
    fn latest_capture_does_not_inherit_old_pairs() {
        let first = trace(1, "", "01 02 03");
        for (events, status) in [
            (json!([]), "empty"),
            (json!([first["events"][0]]), "requestsOnly"),
            (json!([first["events"][1]]), "inputOnly"),
            (json!([first["events"][1], first["events"][0]]), "unpaired"),
            (first["events"].clone(), "paired"),
        ] {
            let stats = analyze(&[first.clone(), json!({"seq":2,"events":events})]);
            assert_eq!(stats["latest"]["status"], status);
            assert_eq!(stats["latest"]["pairs"], usize::from(status == "paired"));
            assert!(stats["pairs"].as_u64().unwrap() >= 1);
        }
    }
    #[test]
    fn changed_fields_need_independent_references() {
        let a = trace(1, "A=57% charge=0", "07 0A 00 39 03");
        let b = trace(2, "A=58% charge=1", "07 0A 80 3A 03");
        let c = trace(3, "A=55% charge=0", "07 0A 00 37 03");
        let v = analyze(&[a.clone(), a.clone()]);
        assert_eq!(v["groups"][0]["fields"][0]["matches"], 0);
        let v = analyze(&[a, b, c]);
        let g = &v["groups"][0];
        assert_eq!(v["next"], "verify");
        assert_eq!(g["changed"], json!([2, 3]));
        assert_eq!(g["fields"][0]["positions"][0]["offset"], 3);
        assert_eq!(g["fields"][1]["positions"][0]["mask"], 128);
        assert_eq!(g["maxDelayMs"], 14);
        assert!(g["medianIntervalMs"].is_null());
    }
    #[test]
    fn independent_parts_voltage_and_states_survive_descriptor_reordering() {
        let samples = [
            json!({"seq":1,"label":"AI · L=72% R=2/5 V=3800mV level=low mode=status:normal","reports":[5,2],"hex":["09 C1 48 20 0E D8","06 03 00"]}),
            json!({"seq":2,"label":"L=64% R=3/5 V=3900mV level=normal mode=status:charging","reports":[2,5],"hex":["06 0A 04","09 C1 40 30 0F 3C"]}),
            json!({"seq":3,"label":"L=55% R=1/5 V=4000mV level=low mode=status:normal","reports":[5,2],"hex":["09 C1 37 10 0F A0","06 03 00"]}),
            json!({"seq":4,"source":"query","label":"L=0%","reports":[5],"hex":["09 C1 02 FF FF FF"]}),
        ];
        let groups = snapshots(&samples);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[1]["report"], 5);
        let field = |i: usize, name: &str| {
            groups[i]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["name"] == name)
                .unwrap()
                .clone()
        };
        assert_eq!(field(1, "L")["positions"][0]["offset"], 2);
        let bars = field(1, "R");
        assert_eq!(bars["positions"][0]["mask"], 240);
        assert_eq!(bars["positions"][0]["max"], 5);
        let mv = field(1, "V");
        assert_eq!(mv["positions"][0]["encoding"], "u16be");
        assert_eq!(mv["positions"][0]["calibrationRequired"], true);
        assert_eq!(
            field(0, "level")["positions"][0]["states"][0]["label"],
            "low"
        );
        assert_eq!(
            field(0, "mode")["positions"][1]["states"][1]["label"],
            "charging"
        );
        assert_eq!(field(0, "mode")["matches"], 2);
    }
    #[test]
    fn additional_replies_do_not_inflate_poll_counts() {
        let rows = [
            (1, "A=69% B=31%", "07 B2 02", "07 1F 00"),
            (2, "A=72% B=44%", "07 D0 02", "07 2C 00"),
            (3, "A=68% B=36%", "07 A8 02", "07 24 00"),
        ]
        .map(|(seq, label, a, b)| {
            let mut v = trace(seq, label, a);
            v["events"]
                .as_array_mut()
                .unwrap()
                .push(json!({"ms":20,"kind":"input","incoming":true,"hex":b}));
            v
        });
        let v = analyze(&rows);
        assert_eq!(v["pairs"], 3);
        assert_eq!(v["repeated"], 1);
        assert_eq!(
            v["groups"][0]["fields"][0]["positions"][0]["encoding"],
            "u16le"
        );
        assert_eq!(v["groups"][1]["occurrence"], 1);
        assert_eq!(v["groups"][1]["fields"][1]["positions"][0]["offset"], 1);
    }
    #[test]
    fn late_unsolicited_and_duplicate_replies_do_not_prove_a_query() {
        let mut a = trace(1, "", "00 02");
        let reply = a["events"][1].clone();
        a["events"].as_array_mut().unwrap().push(reply);
        let mut b = trace(2, "", "00 03");
        b["events"][1]["ms"] = json!(1200);
        let v = analyze(&[a, b]);
        assert_eq!(v["repeated"], 0);
        assert_eq!(v["pairs"], 1);
        assert_eq!(v["incoming"], 3);
        assert_eq!(analyze(&[])["next"], "openPage");
    }
}
