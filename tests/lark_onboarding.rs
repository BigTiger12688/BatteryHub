//! Opt-in Windows tests for the PC receiver. Isolate the profile store and
//! never contact an AI provider. The passive test needs an independent
//! utility refreshing the selected receiver's battery status.
use batteryhub::{assist, hid, monitor};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
#[path = "support/device_task.rs"]
mod device_task;
use device_task::{desktop, isolated, mcp};

#[test]
#[ignore = "Requires a 3547:0411 LARK A2 PC receiver and a live transmitter. Runs three documented status queries."]
fn lark_desktop_and_mcp() {
    let Some(dir) = isolated("lark_desktop_and_mcp") else {
        return;
    };
    let store = dir.join("BatteryHub-Rust");
    run_profile_test(dir, store);
}

fn run_profile_test(dir: PathBuf, store: PathBuf) {
    let target = json!({"vid":0x3547,"pid":0x0411});
    let start = desktop("start", target);
    assert!(start["profile"].is_null());
    assert!(start["tested"].is_null());
    let profile: Value = hid::custom::command(
        "validate",
        json!({"json":include_str!("../docs/custom-device.lark-a2.json")}),
    )
    .unwrap();
    let mut expected = [0u8; 64];
    expected[..5].copy_from_slice(&[0x55, 0xaa, 0xdd, 0x10, 0x40]);
    assert_eq!(
        profile["source"]["query"]["bytes"],
        json!(expected.as_slice())
    );
    assert_eq!(profile["intervalSec"], 3);

    let notes = "55 BB DD 10 ".repeat(250);
    desktop("pause", json!({"text":notes}));
    let resumed = desktop("resume", json!({}));
    assert_eq!(resumed["notes"], notes);
    assert!(resumed["tested"].is_null());
    let notes = format!("{notes}end of local sample");
    let before = desktop("external", json!({"text":notes}));
    let old = before["prompt"]
        .as_str()
        .unwrap()
        .split("task=")
        .nth(1)
        .unwrap()
        .get(..48)
        .unwrap();
    assert_eq!(mcp(old, "inspect", json!({}))["live"]["canCapture"], true);
    desktop("revokeCapture", json!({}));
    assert!(assist::invoke(old, "grantCapture", json!({"confirm":true})).is_err());
    let report_idx = resumed["reportOptions"]
        .as_array()
        .unwrap()
        .iter()
        .position(|r| {
            r["type"] == "input"
                && r["usagePage"] == 0xff90
                && r["usage"] == 1
                && r["length"] == 64
                && r["reportId"] == 0x55
        })
        .unwrap();
    let granted = desktop(
        "grantCapture",
        json!({"confirm":true,"recipient":"client","reports":[report_idx]}),
    );
    assert!(granted["live"].get("remaining").is_none());
    assert!(assist::invoke(old, "inspect", json!({})).is_err());
    assert!(assist::command("ai", json!({}), "zh-CN").is_err());
    let external = desktop("external", json!({"text":notes}));
    let token = external["prompt"]
        .as_str()
        .unwrap()
        .split("task=")
        .nth(1)
        .unwrap()
        .get(..48)
        .unwrap();
    let inspect = mcp(token, "inspect", json!({}));
    assert_ne!(token, old);
    assert_eq!(inspect["live"]["captures"], json!([]));
    assert_eq!(inspect["live"]["canCapture"], true);
    let opened = assist::invoke(token, "open", json!({})).unwrap();
    assert!(
        opened["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["function"]["name"] == "capture")
    );
    assert!(inspect["candidate"].is_null());
    // Windows may not supply a snapshot for a query-driven receiver. A
    // missing snapshot must not disable subsequent captures or USB observation.
    if let Ok(result) = assist::invoke(token, "capture", json!({"reports":[report_idx],"count":1}))
    {
        assert_eq!(result["captures"][0]["reports"], json!([report_idx]));
    }
    assert_eq!(mcp(token, "inspect", json!({}))["live"]["canCapture"], true);
    assert_eq!(inspect["notes"], notes);
    // Use a distinct transmitter label to distinguish the custom rule from
    // the default driver when the shared scheduler delivers the next reading.
    let mut profile = profile;
    profile["source"]["batteries"][0]["name"] = json!("Host");
    let proposed = mcp(
        token,
        "propose",
        json!({"profile":profile,"evidence":"LARK A2 PC HEART_GET"}),
    );
    assert_eq!(proposed, profile);
    assert!(
        assist::command(
            "retry",
            json!({"profile":inspect["candidate"],"confirmQuery":true}),
            "zh-CN"
        )
        .is_err()
    );
    let replay = mcp(
        token,
        "replay",
        json!({"profile":profile,"frames":[{"hex":format!("55BBDD10800010010060{}", "00".repeat(54)),"expect":{"percent":96}}]}),
    );
    assert_eq!(replay["results"][0]["matches"], true);
    assert_eq!(replay["hardwareRead"], false);
    let pending = mcp(token, "test", json!({}));
    assert_eq!(pending["requiresConfirmation"], true);
    assert_eq!(pending["hardwareRead"], false);
    assert!(assist::command("retry", json!({"profile":profile}), "zh-CN").is_err());
    assert!(!store.join("profiles.json").exists());

    let trial = desktop(
        "retry",
        json!({"profile":profile,"confirmQuery":true,"label":"TX status"}),
    );
    let status = mcp(token, "status", json!({}));
    let captured = status["live"]["captures"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert_eq!(captured["label"], "TX status");
    assert_eq!(captured["reports"], json!([report_idx]));
    assert_eq!(captured["source"], "query");
    let bytes = captured["hex"][0].as_str().unwrap();
    assert!(bytes.starts_with("55 BB DD 10 "));
    assert_eq!(bytes.split_whitespace().count(), 64);
    let pending_file = fs::read_to_string(store.join("pending-device.json")).unwrap();
    assert!(!pending_file.contains(bytes) && !pending_file.contains("TX status"));
    let decoded = mcp(
        token,
        "replay",
        json!({"profile":profile,"frames":[{"hex":bytes}]}),
    );
    assert_eq!(
        decoded["results"][0]["batteries"],
        trial["tested"]["batteries"]
    );
    eprintln!(
        "Confirmed HEART_GET -> 64 bytes via authorized MCP -> offline replay matched both parts."
    );
    let read = &trial["tested"];
    assert_eq!(read["batteries"].as_array().unwrap().len(), 2);
    eprintln!("Isolated trial TX1/TX2: {}", read["batteries"]);
    mcp(
        token,
        "propose",
        json!({"profile":profile,"evidence":"LARK A2 PC HEART_GET"}),
    );
    let cached = mcp(token, "test", json!({}));
    assert_eq!(cached["cached"], true);
    assert_eq!(cached["hardwareRead"], false);
    assert_eq!(mcp(token, "inspect", json!({}))["tested"], *read);
    assert!(!store.join("profiles.json").exists());

    let revoked = desktop("revokeCapture", json!({}));
    assert!(revoked.get("live").is_none());
    assert!(assist::invoke(token, "inspect", json!({})).is_err());
    let mut review = json!({"confirm":true,"profile":profile,"percent":read["percent"],"batteries":read["batteries"]});
    assert!(assist::command("approve", review.clone(), "zh-CN").is_err());
    std::thread::sleep(hid::receiver_interval());
    review["confirmQuery"] = json!(true);
    let saved = desktop("approve", review);
    assert_eq!(saved["enabled"], true);
    assert!(!store.join("pending-device.json").exists());
    let records: Value =
        serde_json::from_slice(&fs::read(store.join("profiles.json")).unwrap()).unwrap();
    assert_eq!(records.as_array().unwrap().len(), 1);
    assert_eq!(records[0]["profile"], profile);

    std::thread::sleep(hid::receiver_interval());
    let list = hid::poll_scheduled();
    assert_eq!(list.len(), 1);
    assert!(list[0].key.starts_with("lark:a2:"));
    assert_eq!(list[0].via, "2.4 GHz");
    assert_eq!(list[0].batteries.len(), 2);
    assert_eq!(list[0].batteries[0].name, "Host");
    assert!(list[0].connected);
    eprintln!(
        "Shared poll returned one LARK device, custom name Host, lowest {}%",
        list[0].percent
    );
    hid::custom::command("toggle", json!({"id":saved["id"],"enabled":false})).unwrap();
    assert_eq!(
        hid::custom::command("list", json!({})).unwrap()[0]["enabled"],
        false
    );
    fs::write(dir.join("passed"), b"ok").unwrap();
}

#[test]
#[ignore = "Requires USBPcap access on Windows and a separate app refreshing LARK A2 PC at least twice in thirty seconds"]
fn lark_passive_usb_mcp() {
    let Some(dir) = isolated("lark_passive_usb_mcp") else {
        return;
    };
    let (state, id) = usb_receiver();
    assert!(state["profile"].is_null());
    desktop(
        "grantCapture",
        json!({"confirm":true,"recipient":"client","reports":[id],"usb":true}),
    );
    let external = desktop("external", json!({"text":""}));
    let token = external["prompt"]
        .as_str()
        .unwrap()
        .split("task=")
        .nth(1)
        .unwrap()
        .get(..48)
        .unwrap();
    let opened = assist::invoke(token, "open", json!({})).unwrap();
    let tools = opened["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["function"]["name"] == "capture"));
    assert!(tools.iter().any(|t| t["function"]["name"] == "usbCapture"));
    let started = std::time::Instant::now();
    let result = mcp(token, "usbCapture", json!({"durationMs":30000}));
    eprintln!("MCP passive capture duration: {:?}", started.elapsed());
    assert!(started.elapsed().as_millis() >= 29_900);
    let events = result["usb"]["traces"][0]["events"].as_array().unwrap();
    let last = check_pairs(events);
    let profile: Value = hid::custom::command(
        "validate",
        json!({"json":include_str!("../docs/custom-device.lark-a2.json")}),
    )
    .unwrap();
    let replay = mcp(
        token,
        "replay",
        json!({"profile":profile,"frames":[{"hex":[last]}]}),
    );
    assert_eq!(
        replay["results"][0]["batteries"].as_array().unwrap().len(),
        2
    );
    let raw: Vec<_> = last
        .split_ascii_whitespace()
        .map(|v| u8::from_str_radix(v, 16).unwrap())
        .collect();
    for i in 0..2 {
        let tx = &replay["results"][0]["batteries"][i];
        let online = raw[7 + i] == 1;
        assert_eq!(tx["online"], online);
        let percent = if online { raw[9 + i] as i32 } else { -1 };
        assert_eq!(tx["percent"], percent);
        if online {
            assert_eq!(tx["charging"], raw[22] & (4 << i) != 0);
            assert_eq!(tx["muted"], raw[22] & (1 << i) != 0);
        }
        eprintln!(
            "USB replay TX{} online={online} battery={percent} charging={} muted={}",
            i + 1,
            tx["charging"],
            tx["muted"]
        );
    }
    assert!(mcp(token, "inspect", json!({}))["tested"].is_null());
    desktop("revokeCapture", json!({}));
    assert!(assist::invoke(token, "inspect", json!({})).is_err());
    desktop("cancel", json!({}));
    assert!(!monitor::data_dir().join("profiles.json").exists());
    fs::write(dir.join("passed"), b"ok").unwrap();
}

fn usb_receiver() -> (Value, usize) {
    let state = desktop("start", json!({"vid":0x3547,"pid":0x0411}));
    assert_eq!(state["usb"]["reason"], "ready");
    let id = state["reportOptions"]
        .as_array()
        .unwrap()
        .iter()
        .position(|r| {
            r["type"] == "input"
                && r["usagePage"] == 0xff90
                && r["usage"] == 1
                && r["reportId"] == 0x55
                && r["length"] == 64
        })
        .unwrap();
    (state, id)
}

fn check_pairs(events: &[Value]) -> &str {
    let mut matched = 0;
    let mut sent = None;
    let mut last = None;
    for event in events {
        let hex = event["hex"].as_str().unwrap();
        let ms = event["ms"].as_u64().unwrap();
        assert_eq!(hex.split_ascii_whitespace().count(), 64);
        assert!(hex.starts_with("55 "));
        if event["incoming"] == false {
            sent = (event["kind"] == "output"
                && hex.starts_with("55 AA DD 10 40 ")
                && hex.split_ascii_whitespace().skip(5).all(|v| v == "00"))
            .then_some(ms);
        } else if event["kind"] == "input"
            && hex.starts_with("55 BB DD 10 ")
            && sent.is_some_and(|t| ms >= t && ms - t <= 750)
        {
            matched += 1;
            last = Some(hex);
            sent = None;
        }
    }
    eprintln!(
        "LARK A2 · {} scoped reports, {matched} battery query/reply pairs",
        events.len()
    );
    assert!(matched >= 2);
    last.unwrap()
}
