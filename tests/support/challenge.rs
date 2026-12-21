//! Test-only black-box client. No simulator internals or fixture files are available here.
use serde_json::{Value, json};

pub(crate) fn practice_infer(initial: &Value, captures: &Value) -> Value {
    let rows = captures.as_array().unwrap();
    let bytes = |row: &Value| -> Vec<Vec<u8>> {
        row["hex"]
            .as_array()
            .unwrap()
            .iter()
            .map(|hex| {
                hex.as_str()
                    .unwrap()
                    .split_whitespace()
                    .map(|n| u8::from_str_radix(n, 16).unwrap())
                    .collect()
            })
            .collect()
    };
    let observations: Vec<_> = rows
        .iter()
        .filter(|r| r["action"] == "observe")
        .map(bytes)
        .collect();
    assert!(observations.len() >= 2);
    let baseline = &observations[0];
    let change = |action: &str| {
        let report = bytes(rows.iter().find(|r| r["action"] == action).unwrap());
        let mut changed = vec![];
        for (part, frame) in baseline.iter().enumerate() {
            for (offset, original) in frame.iter().copied().enumerate().skip(1) {
                let current = report[part][offset];
                if original != current && observations.iter().all(|r| r[part][offset] == original) {
                    changed.push((part, offset, original, current));
                }
            }
        }
        assert_eq!(
            changed.len(),
            1,
            "{action} must be identifiable by comparison"
        );
        changed[0]
    };
    let flag = |action: &str, active: bool| {
        let (part, offset, old, new) = change(action);
        let mask = old ^ new;
        assert!(mask.is_power_of_two());
        json!({"report":part,"offset":offset,"mask":mask,"inverted":((new & mask != 0) != active)})
    };
    let cells = ["Keyboard", "Mouse"].map(|name| {
        let key = name.to_lowercase();
        let (part, offset, old, new) = change(&format!("{key}Drain"));
        assert!(old <= 100 && old > new);
        json!({"name":name,"report":part,"offset":offset,"min":0,"max":100,"mask":255,
            "online":flag(&format!("{key}Offline"),false),
            "charge":flag(&format!("{key}Charge"),true)})
    });
    let descriptor = |i: usize| {
        let r = &initial["reports"][i];
        json!({"reportId":r["reportId"],"length":r["length"],"type":r["type"]})
    };
    let mut src = descriptor(0);
    for key in ["vid", "pid", "usagePage", "usage"] {
        src[key] = initial["reports"][0][key].clone();
    }
    src["reports"] = json!([descriptor(1)]);
    src["batteries"] = json!(cells);
    json!({"name":"Observed receiver","kind":initial["componentKind"],"intervalSec":30,"source":src})
}
