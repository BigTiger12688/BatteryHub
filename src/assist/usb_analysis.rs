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

fn controls(label: &str) -> impl Iterator<Item = (&str, u8, bool)> {
    label.split([' ', ',', '，', ';', '；']).filter_map(|item| {
        let (name, val) = item.rsplit_once('=').unwrap_or(("battery", item));
        let percent = val.ends_with('%');
        let n = val.trim_end_matches('%').parse::<u8>().ok()?;
        (name.chars().count() <= 32
            && !name.is_empty()
            && (if percent {
                n <= 100
            } else {
                n <= 1 && item.contains('=')
            }))
        .then_some((name, n, percent))
    })
}

fn fields(g: &Group, labels: &BTreeMap<u64, &str>) -> Vec<Value> {
    let mut refs = BTreeMap::<_, Vec<_>>::new();
    for (seq, _, _, data) in &g.rows {
        for (name, n, pct) in controls(labels[seq]) {
            refs.entry((name, pct)).or_default().push((n, data));
        }
    }
    refs.into_iter()
        .take(12)
        .map(|((name, pct), rows)| {
            let levels = rows.iter().map(|r| r.0).collect::<BTreeSet<_>>();
            let mut candidates = vec![];
            if levels.len() >= 2 {
                for offset in 1..rows[0].1.len() {
                    if pct {
                        for mask in [255, 127] {
                            if rows.iter().all(|(n, d)| d[offset] & mask == *n) {
                                candidates.push(json!({"offset":offset,"mask":mask}));
                                break;
                            }
                        }
                    } else {
                        for bit in 0..8 {
                            let mask = 1u8 << bit;
                            for inverted in [false, true] {
                                if rows
                                    .iter()
                                    .all(|(n, d)| (d[offset] & mask != 0) ^ inverted == (*n == 1))
                                {
                                    candidates.push(
                                        json!({"offset":offset,"mask":mask,"inverted":inverted}),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            json!({"name":name,"unit":if pct{"percent"}else{"flag"},"distinct":levels.len(),
            "matches":candidates.len(),"positions":candidates.iter().take(8).collect::<Vec<_>>()})
        })
        .collect()
}

pub fn analyze(traces: &[Value]) -> Value {
    let mut groups = BTreeMap::<_, Group>::new();
    let mut labels = BTreeMap::new();
    let (mut incoming, mut outgoing) = (0, 0);
    for trace in traces {
        let Some(seq) = trace["seq"].as_u64() else {
            continue;
        };
        labels.insert(seq, trace["label"].as_str().unwrap_or_default());
        let mut last = None;
        let mut seen = BTreeSet::new();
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
            let req = last.filter(|(at, _, _, _)| {
                time.checked_sub(*at).is_some_and(|d| d <= 1000) && seen.insert(reply)
            });
            let group = groups
                .entry((req.map(|(_, _, k, h)| (k, h)), reply))
                .or_default();
            if let Some((at, index, _, _)) = req {
                group.sent.get_or_insert((seq, index));
                group.delays.push(time - at);
            }
            group.rows.push((seq, i, time, bytes));
        }
    }
    let mut ranked = groups.into_iter().collect::<Vec<_>>();
    ranked.sort_by_key(|(_, g)| std::cmp::Reverse((g.rows.len(), g.sent.is_some())));
    let pairs: usize = ranked.iter().map(|(_, g)| g.delays.len()).sum();
    let repeats = ranked
        .iter()
        .filter(|(_, g)| g.sent.is_some() && g.rows.len() >= 2)
        .count();
    let mut next = if incoming == 0 && outgoing == 0 {
        "openPage"
    } else if incoming == 0 {
        "checkReports"
    } else if repeats == 0 && outgoing > 0 {
        "repeat"
    } else {
        "changeState"
    };
    let mut results = vec![];
    for ((_, (kind, id, length)), g) in ranked.iter().take(6) {
        let first = &g.rows[0];
        let changes = (1..*length)
            .filter(|&i| g.rows.iter().any(|r| r.3[i] != first.3[i]))
            .collect::<Vec<_>>();
        let stable = changes.first().copied().unwrap_or(*length).min(17);
        let mut periods = g
            .rows
            .windows(2)
            .filter(|r| r[0].0 == r[1].0)
            .map(|r| r[1].2.saturating_sub(r[0].2))
            .collect::<Vec<_>>();
        periods.sort_unstable();
        let candidates = fields(g, &labels);
        if candidates
            .iter()
            .any(|c| c["matches"] == 1 && c["unit"] == "percent")
        {
            next = "verify"
        }
        results.push(json!({"kind":kind,"reportId":id,"length":length,"count":g.rows.len(),
            "request":g.sent,"reply":[first.0,first.1],"maxDelayMs":g.delays.iter().max(),
            "medianIntervalMs":periods.get(periods.len()/2),"constantStart":if g.rows.len()>1 {&first.3[1..stable]}else{&[]},
            "changed":changes.iter().take(32).collect::<Vec<_>>(),"fields":candidates}));
    }
    json!({"incoming":incoming,"outgoing":outgoing,"pairs":pairs,"repeated":repeats,"next":next,"groups":results,"totalGroups":ranked.len()})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn trace(seq: u8, label: &str, reply: &str) -> Value {
        json!({"seq":seq,"label":label,"events":[{"ms":1,"kind":"output","incoming":false,"hex":"0A 17 32"},{"ms":15,"kind":"input","incoming":true,"hex":reply}]})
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
