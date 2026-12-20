//! Replay example or user-supplied reports in an isolated profile store.
//! No global State, device handles, disk writes or AI calls in this module.
use super::{Device, Record, Result, State, Value, decode_store, json, packet};

fn fixture(kind: &str) -> Result<Value> {
    let (profile, frames, expected) = match kind {
        "earbuds" => (
            include_str!("../../../docs/custom-device.earbuds.json"),
            vec![
                vec![1, 170, 84, 38, 71, 7, 2, 0],
                vec![1, 170, 0, 64, 24, 6, 0, 0],
                vec![1, 170, 100, 100, 100, 7, 0, 7],
                vec![1, 170, 0, 0, 0, 0, 0, 0],
            ],
            [38, 24, 100, -1],
        ),
        "dual-mic" => {
            // First report follows the supplied LARK A2 capture including the ID.
            // The other three are synthetic transitions, never sent as commands.
            let mut one = vec![
                0x55, 0xbb, 0xdd, 0x10, 0x80, 0, 16, 1, 0, 96, 0, 0, 0, 2, 1, 0, 1, 0, 0, 0, 0, 4,
                0,
            ];
            one.resize(64, 0);
            let mut both = one.clone();
            both[8] = 1;
            both[10] = 18;
            both[22] = 9;
            let mut two = one.clone();
            two[7..11].copy_from_slice(&[0, 1, 0, 0]);
            let mut none = one.clone();
            none[7] = 0;
            (
                include_str!("../../../docs/custom-device.dual-mic.json"),
                vec![one, both, two, none],
                [96, 18, 0, -1],
            )
        }
        _ => return Err("未知的示例设备".into()),
    };
    let packets = frames
        .iter()
        .map(|bytes| {
            bytes
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>();
    Ok(json!({"json":profile,"packets":packets,"expected":expected}))
}

fn serialize(records: &[Record]) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(records).map_err(|e| e.to_string())
}

pub(super) fn run(data: Value) -> Result<Value> {
    let input = match data.get("example").and_then(Value::as_str) {
        Some(kind) => fixture(kind)?,
        None => data,
    };
    let packets = input["packets"]
        .as_array()
        .filter(|items| (1..=32).contains(&items.len()))
        .ok_or("请输入 1 至 32 份十六进制报告")?;
    let mut state = State::default();
    let mut store = Vec::new();
    // Save through the same transaction and reopen the exact serialized profile.
    state.apply(
        "save",
        &json!({"json":input["json"],"profile":input["profile"]}),
        |r| {
            store = serialize(r)?;
            Ok(())
        },
    )?;
    let mut state = decode_store(&store)?;
    let record = state.records.first().ok_or("未能恢复测试设备")?.clone();
    let toggle = json!({"id":record.id,"confirm":true,"enabled":true});
    if record.enabled || state.replace("toggle", &toggle).is_ok() {
        return Err("试读前不应允许启用".into());
    }
    let readings: Vec<Device> = packets
        .iter()
        .map(|p| {
            let bytes = packet(p.as_str().unwrap_or_default())?;
            record.profile.decode(&record.id, &bytes)
        })
        .collect::<Result<_>>()?;
    let levels = readings
        .iter()
        .map(|d| if d.live() { d.percent } else { -1 })
        .collect::<Vec<_>>();
    if let Some(expected) = input.get("expected")
        && *expected != json!(levels)
    {
        return Err(format!("回放电量与预期不符。{levels:?}"));
    }
    // The temporary verification is local to this call. No record ID or
    // verification token accepted by the real profile store is returned.
    let enabled = if let Some(reading) = readings.iter().find(|d| d.live()) {
        state.verify_read(&record, reading)?;
        state.apply("toggle", &toggle, |r| {
            store = serialize(r)?;
            Ok(())
        })?;
        let reopened = decode_store(&store)?;
        let saved = reopened.lookup(&record.id)?;
        saved.enabled && saved.profile == record.profile
    } else {
        false
    };
    Ok(
        json!({"isolated":true,"profile":record.profile,"packets":packets,
        "readings":readings,"levels":levels,"enabled":enabled}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_examples_pass_the_real_save_reload_and_enable_gate() {
        let ears = run(json!({"example":"earbuds"})).unwrap();
        assert_eq!(ears["levels"], json!([38, 24, 100, -1]));
        assert_eq!(ears["enabled"], true);
        assert_eq!(ears["readings"][0]["batteries"][1]["charging"], true);
        assert_eq!(ears["readings"][1]["batteries"][0]["online"], false);
        assert_eq!(ears["readings"][2]["batteries"][2]["full"], true);
        let mic = run(json!({"example":"dual-mic"})).unwrap();
        assert_eq!(mic["levels"], json!([96, 18, 0, -1]));
        assert_eq!(mic["enabled"], true);
        assert_eq!(mic["readings"][1]["batteries"][0]["muted"], true);
        assert_eq!(mic["readings"][1]["batteries"][1]["charging"], true);
        assert_eq!(mic["readings"][0]["batteries"][1]["online"], false);
    }

    #[test]
    fn unknown_data_must_not_authorize_a_real_profile() {
        let sample = fixture("earbuds").unwrap();
        let mut data = json!({"json":sample["json"],"packets":[sample["packets"][3]]});
        assert_eq!(run(data.clone()).unwrap()["enabled"], false);
        data["expected"] = json!([0]);
        assert!(run(data.clone()).is_err());
        data["packets"] = json!(["FF AA 54 26 47 07 02 00"]);
        assert!(run(data).is_err());
        assert!(run(json!({"example":"missing"})).is_err());
        assert!(run(json!({"packets":vec!["01";33]})).is_err());
    }
}
