//! Replay example or user-supplied reports in an isolated profile store.
//! No global State, device handles, disk writes or AI calls in this module.
use super::{Device, Record, Result, State, Value, decode_store, json, packets};

fn fixture(kind: &str) -> Result<Value> {
    let (profile, frames, expected) = match kind {
        "gamepads" => {
            return Ok(json!({
                "json":include_str!("../../../docs/custom-device.gamepads.json"),
                "packets":[
                    ["09 A1 0A 01 31","09 A1 0B 02 12"],
                    ["09 A1 19 01 21","09 A1 1A 02 13"],
                    ["09 A1 FE 01 01","09 A1 FF 02 41"],
                    ["09 A1 00 01 30","09 A1 01 02 40"]
                ],
                "expected":["1/4","2/4","0/4",-1]
            }));
        }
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
    Ok(json!({"json":profile,"packets":hex_packets(&frames),"expected":expected}))
}

fn hex_packets<T: AsRef<[u8]>>(frames: &[T]) -> Vec<String> {
    frames
        .iter()
        .map(|bytes| {
            bytes
                .as_ref()
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// Build a fictional report, never an altered recording. A distinct ID keeps
/// the editor from filling in the recorded LARK or stock earbud test packet.
/// Eight slots and the same flag offsets leave space to add parts later.
fn synthetic(example: &str, components: &Value, data: &Value) -> Result<Value> {
    const REPORT_ID: u8 = 0x31;
    const LENGTH: usize = 14;
    const LEVELS: [u8; 8] = [96, 84, 72, 60, 48, 36, 24, 12];
    const ONLINE: usize = 10;
    const CHARGE: usize = 11;
    const FULL: usize = 12;
    const MUTE: usize = 13;
    let kind = match example {
        "custom" => data
            .get("kind")
            .map_or(Ok("other"), |v| v.as_str().ok_or("设备类型无效"))?,
        "dual-mic" => "microphone",
        "earbuds" => "headset",
        _ => return Err("未知的示例设备".into()),
    };
    let (name, device_kind, pid, mode, page, interval) = match kind {
        "headset" => ("Earbuds", kind, 0xc001, "feature", 0xff01, 10),
        "microphone" => ("Microphones", kind, 0xc002, "input", 0xff90, 3),
        "gamepad" => ("Controller", kind, 0xc001, "input", 0xff01, 10),
        _ => ("Custom device", kind, 0xc001, "feature", 0xff01, 10),
    };
    let microphones = kind == "microphone";
    let names = components
        .as_array()
        .filter(|v| (1..=LEVELS.len()).contains(&v.len()))
        .ok_or("部件数量应为 1 至 8 个")?;
    // Keep each simulated report field with its part when the user reorders
    // the display. The CLI defaults to consecutive slots in insertion order.
    let invalid = "示例位置必须与部件一一对应";
    let slots: Vec<usize> = match data.get("slots") {
        Some(items) => serde_json::from_value(items.clone()).map_err(|_| invalid)?,
        None => (0..names.len()).collect(),
    };
    if slots.len() != names.len() {
        return Err(invalid.into());
    }
    let numbered_mic = |s: &str| {
        matches!(
            s.trim().to_ascii_uppercase().as_bytes(),
            [b'T', b'X', b'1'..=b'8']
        )
    };
    let has_mic = names.iter().filter_map(Value::as_str).any(numbered_mic);
    let mut all = 0u8;
    let mut mics = 0u8;
    let mut parts = Vec::with_capacity(names.len());
    for (&index, label) in slots.iter().zip(names) {
        if index >= LEVELS.len() || all & (1 << index) != 0 {
            return Err(invalid.into());
        }
        all |= 1 << index;
        // State::apply checks these names for uniqueness with the same rules
        // as a real profile. Check controls before trimming the label.
        let label = label
            .as_str()
            .filter(|s| super::valid_label(s, 24))
            .ok_or("部件名称需为 1 至 24 个字符，不能含控制字符或重复")?;
        let flag = |offset: usize| json!({"offset":offset,"mask":1u8 << index});
        let mut part = json!({
            "name":label.trim(),"offset":index + 2,"mask":255,"min":0,"max":100,
            "online":flag(ONLINE),"charge":flag(CHARGE),"full":flag(FULL)
        });
        if microphones
            && (example != "custom" || !has_mic || numbered_mic(label))
            && !matches!(
                label.trim().to_ascii_lowercase().as_str(),
                "left" | "right" | "case"
            )
        {
            mics |= 1 << index;
            part["mute"] = flag(MUTE);
        }
        parts.push(part);
    }
    let profile = json!({"name":name,"kind":device_kind,"intervalSec":interval,"source":{
        "type":mode,"vid":0x1234,"pid":pid,"usagePage":page,"usage":1,
        "reportId":REPORT_ID,"length":LENGTH,"prefix":[170],"connection":"2.4g",
        "batteries":parts
    }});
    let frame = |online: u8, full: bool| {
        let mut bytes = [0xff; LENGTH];
        bytes[0] = REPORT_ID;
        bytes[1] = 0xaa;
        for (i, &level) in LEVELS.iter().enumerate() {
            if online & (1 << i) != 0 {
                bytes[2 + i] = if full { 100 } else { level };
            }
        }
        bytes[ONLINE] = online;
        bytes[CHARGE] = if full { 0 } else { online & 2 };
        bytes[FULL] = if full { online } else { 0 };
        bytes[MUTE] = if full { 0 } else { online & mics & 1 };
        bytes
    };
    let partial = all & !(1 << slots[names.len() - 1]);
    let frames = [
        frame(all, false),
        frame(partial, false),
        frame(all, true),
        frame(0, false),
    ];
    let lowest = |mask: u8| {
        slots
            .iter()
            .filter(|&&i| mask & (1 << i) != 0)
            .map(|&i| i32::from(LEVELS[i]))
            .min()
            .unwrap_or(-1)
    };
    let expected = [lowest(all), lowest(partial), 100, -1];
    Ok(json!({"profile":profile,"packets":hex_packets(&frames),"expected":expected}))
}

fn serialize(records: &[Record]) -> Result<Vec<u8>> {
    serde_json::to_vec_pretty(records).map_err(|e| e.to_string())
}

pub(super) fn run(data: Value) -> Result<Value> {
    let input = match (data.get("example"), data.get("components")) {
        (Some(Value::String(kind)), Some(names)) => synthetic(kind, names, &data)?,
        (Some(Value::String(kind)), None) => fixture(kind)?,
        (None, None) => data,
        _ => return Err("未知的示例设备".into()),
    };
    let frames = input["packets"]
        .as_array()
        .filter(|items| (1..=32).contains(&items.len()))
        .ok_or("请输入 1 至 32 组十六进制报告")?;
    let mut state = State::default();
    let mut store = Vec::new();
    // Resolve old shared files just like importProfile before exercising
    // the normal save, reopen and local verification path.
    let imported = super::parse_personal(&input, true)?;
    state.apply("save", &json!({"profile":imported}), |r| {
        store = serialize(r)?;
        Ok(())
    })?;
    let mut state = decode_store(&store)?;
    let record = state.records.first().ok_or("未能恢复测试设备")?.clone();
    let toggle = json!({"id":record.id,"confirm":true,"enabled":true,"confirmQuery":true,"profile":record.profile});
    if record.enabled || state.replace("toggle", &toggle).is_ok() {
        return Err("试读前不应允许启用".into());
    }
    let readings: Vec<Device> = frames
        .iter()
        .map(|frame| record.profile.decode_set(&record.id, &packets(frame)?))
        .collect::<Result<_>>()?;
    let levels = readings
        .iter()
        .map(|d| {
            if !d.live() {
                json!(-1)
            } else if !d.level.is_empty() {
                json!(d.level)
            } else {
                json!(d.percent)
            }
        })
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
        json!({"isolated":true,"profile":record.profile,"packets":frames,
        "readings":readings,"levels":levels,"enabled":enabled}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_combines_only_reports_from_the_same_frame() {
        let mut data = json!({
            "profile":{"name":"Receiver","kind":"keyboard","intervalSec":60,"source":{
                "type":"feature","vid":4660,"pid":43981,"usagePage":65280,"usage":1,
                "reportId":1,"length":4,"prefix":[170],
                "reports":[{"type":"input","reportId":2,"length":2}],
                "batteries":[{"name":"Main","offset":2,"encoding":"u16le","mask":65535,"min":0,"max":100,
                    "online":{"report":1,"offset":1,"mask":1},
                    "charge":{"report":1,"offset":1,"mask":2}}]
            }},
            "packets":[["01 AA 32 00","02 03"],["01 AA 32 00","02 00"],["01 AA 00 00","02 01"]],
            "expected":[50,-1,0]
        });
        let replay = run(data.clone()).unwrap();
        assert_eq!(replay["packets"], data["packets"]);
        assert_eq!(replay["enabled"], true);
        assert_eq!(replay["isolated"], true);
        assert_eq!(replay["readings"][0]["charging"], true);
        assert_eq!(replay["readings"][1]["connected"], false);
        assert_eq!(replay["readings"][2]["connected"], true);
        data.as_object_mut().unwrap().remove("expected");
        for broken in [
            json!("01 AA 32 00"),
            json!(["01 AA 32 00"]),
            json!(["02 03", "01 AA 32 00"]),
            json!(["01 AA 32 00", ""]),
            json!(["01 AA 32 00", "02 01", "02 01"]),
            json!(["01 AA 32 00", null]),
            json!([]),
        ] {
            data["packets"][1] = broken;
            assert!(run(data.clone()).is_err());
        }
    }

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
    fn gamepads_with_counters_show_bars_and_ignore_sleeping_or_disconnected_slots() {
        let v = run(json!({"example":"gamepads"})).unwrap();
        assert_eq!(v["levels"], json!(["1/4", "2/4", "0/4", -1]));
        assert_eq!(v["readings"][0]["batteries"][1]["charging"], true);
        assert_eq!(v["readings"][1]["batteries"][1]["status"], "sleeping");
        assert_eq!(v["readings"][2]["batteries"][0]["online"], true);
        assert_eq!(v["readings"][3]["batteries"][0]["online"], false);
        assert_eq!(v["enabled"], true);
    }

    #[test]
    fn documented_multi_report_profile_ignores_a_disconnected_mouse() {
        let replay = run(json!({
            "json":include_str!("../../../docs/custom-device.multi-report.json"),
            "packets":[["02 A1 4B 26","03 B1 03 02"],["02 A1 4B 26","03 B1 01 00"]],
            "expected":[38, 75]
        }))
        .unwrap();
        assert_eq!(replay["isolated"], true);
        assert_eq!(replay["enabled"], true);
        assert_eq!(replay["readings"][0]["batteries"][1]["charging"], true);
        assert_eq!(replay["readings"][1]["batteries"][1]["online"], false);
        assert_eq!(replay["readings"][1]["batteries"][0]["percent"], 75);
    }

    #[test]
    fn lark_query_profile_replays_the_capture_without_sending_a_command() {
        let mut data = fixture("dual-mic").unwrap();
        data["json"] = json!(include_str!("../../../docs/custom-device.lark-a2.json"));
        let replay = run(data.clone()).unwrap();
        assert_eq!(
            replay["profile"]["source"]["query"]["bytes"],
            json!(
                super::super::super::profile_policy::shared((0x3547, 0x0411))
                    .unwrap()
                    .output
            )
        );
        assert_eq!(replay["levels"], json!([96, 18, 0, -1]));
        assert_eq!(replay["isolated"], true);
        assert_eq!(replay["enabled"], true);
        let cells = &replay["readings"][0]["batteries"];
        assert_eq!(cells[0]["percent"], 96);
        assert_eq!(cells[0]["online"], true);
        assert_eq!(cells[0]["charging"], false);
        assert_eq!(cells[0]["muted"], false);
        assert_eq!(cells[1]["online"], false);
        assert_eq!(replay["readings"][1]["batteries"][0]["muted"], true);
        assert_eq!(replay["readings"][1]["batteries"][1]["charging"], true);
        // An invalid payload length must fail even if all configured byte
        // positions still contain values that look like battery readings.
        let first = data["packets"][0].as_str().unwrap();
        data["packets"][0] = json!(first.replacen("80 00 10", "80 00 0F", 1));
        assert!(run(data).is_err());
    }

    #[test]
    fn custom_replay_accepts_all_device_kinds_and_named_components() {
        for kind in [
            "mouse",
            "keyboard",
            "gamepad",
            "headset",
            "microphone",
            "speaker",
            "phone",
            "other",
        ] {
            let replay =
                run(json!({"example":"custom","kind":kind,"components":["Main"]})).unwrap();
            assert_eq!(replay["profile"]["kind"], kind);
            assert_eq!(replay["levels"], json!([96, -1, 100, -1]));
            assert_eq!(
                replay["readings"][0]["batteries"][0]["muted"],
                kind == "microphone"
            );
        }
        let combo = run(json!({"example":"custom","components":["键盘","鼠标"]})).unwrap();
        assert_eq!(combo["profile"]["kind"], "other");
        assert_eq!(combo["levels"], json!([84, 96, 100, -1]));
        assert!(run(json!({"example":"custom","kind":"unknown","components":["Main"]})).is_err());
    }

    #[test]
    fn reordering_simulated_parts_does_not_move_fields_or_flags() {
        let mut data =
            json!({"example":"dual-mic","components":["Right","TX1","Case"],"slots":[2,1,0]});
        let r = run(data.clone()).unwrap();
        assert_eq!(r["levels"], json!([72, 72, 100, -1]));
        let b = &r["profile"]["source"]["batteries"];
        assert_eq!(b[0]["offset"], 4);
        assert_eq!(b[1]["charge"]["mask"], 2);
        assert_eq!(b[2]["offset"], 2);
        assert!(b[2].get("mute").is_none());
        assert_eq!(r["readings"][1]["batteries"][2]["online"], false);
        for invalid in [
            json!([1, 2]),
            json!([1, 2, 1]),
            json!([0, 1, 8]),
            json!([-1, 2, 3]),
        ] {
            data["slots"] = invalid;
            assert!(run(data.clone()).is_err());
        }
    }

    #[test]
    fn invalid_component_lists_never_fall_back_to_a_recording() {
        for components in [
            Value::Null,
            json!("TX1"),
            json!([]),
            json!(vec!["A"; 9]),
            json!(["A", false]),
            json!([""]),
            json!(["   "]),
            json!(["TX1", " tx1 "]),
            json!(["a".repeat(25)]),
            json!(["\u{202e}"]),
            json!(["TX1\n"]),
        ] {
            assert!(
                run(json!({"example":"dual-mic","components":components})).is_err(),
                "{components}"
            );
        }
        assert!(run(json!({"example":"unknown","components":["a"]})).is_err());
        assert!(run(json!({"components":["a"]})).is_err());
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
