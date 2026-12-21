//! Opt in with BATTERYHUB_OBSERVE_PRODUCT=vvvv:pppp. Exit other monitors first.
//! Only a separate application should be polling. Optional BATTERYHUB_CONTROLS
//! is a pipe-separated sequence of independently observed labels for each round.
//! For interactive controls, append lines to BATTERYHUB_CONTROL_FILE, then END.
//! Discovery takes no driver examples, command bytes, report IDs or offsets.
//! An optional second, independent run can check previously frozen field
//! positions against a fresh vendor reading (BATTERYHUB_HOLDOUT).
#[path = "support/device_task.rs"]
mod device_task;

use device_task::{desktop, isolated, mcp};
use serde_json::{Value, json};
use std::{
    env, fs,
    process::Command,
    time::{Duration, Instant},
};

fn ensure_quiet() {
    let list = Command::new("tasklist.exe")
        .args(["/fi", "IMAGENAME eq BatteryHub.exe", "/fo", "csv", "/nh"])
        .output()
        .unwrap();
    assert!(list.status.success());
    assert!(
        !String::from_utf8_lossy(&list.stdout)
            .to_ascii_lowercase()
            .contains("batteryhub.exe"),
        "Exit BatteryHub before running this observation"
    );
}

fn select_input() -> usize {
    let product = env::var("BATTERYHUB_OBSERVE_PRODUCT").unwrap();
    let (vid, pid) = product.split_once(':').unwrap();
    let start = desktop(
        "start",
        json!({"vid":u16::from_str_radix(vid,16).unwrap(),"pid":u16::from_str_radix(pid,16).unwrap()}),
    );
    assert!(start["profile"].is_null() && start["tested"].is_null());

    let inputs: Vec<_> = start["reportOptions"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            r["type"] == "input" && r["usagePage"].as_u64().is_some_and(|u| u >= 0xff00)
        })
        .map(|(i, _)| i)
        .collect();
    assert_eq!(inputs.len(), 1, "Need exactly one unambiguous vendor input");
    inputs[0]
}

#[test]
#[ignore = "Requires USBPcap and an independent battery utility. No active commands."]
fn observe_unknown_product() {
    ensure_quiet();
    let Some(dir) = isolated("observe_unknown_product") else {
        return;
    };
    let report = select_input();
    let external = desktop("external", json!({"text":""}));
    let token = external["prompt"]
        .as_str()
        .unwrap()
        .split("task=")
        .nth(1)
        .unwrap()
        .get(..48)
        .unwrap();
    let initial = mcp(token, "selectReports", json!({"reports":[report]}));
    for key in ["candidate", "ruleExample", "tested"] {
        assert!(initial[key].is_null())
    }
    assert_eq!(initial["live"]["usb"]["traces"], json!([]));
    let controls = env::var("BATTERYHUB_CONTROLS").unwrap_or_default();
    let live = env::var_os("BATTERYHUB_CONTROL_FILE").map(std::path::PathBuf::from);
    for n in 0..6 {
        let label = if let Some(file) = &live {
            let wait = Instant::now();
            loop {
                let labels = fs::read_to_string(file).unwrap_or_default();
                if let Some(row) = labels.lines().nth(n) {
                    break row.trim().to_owned();
                }
                if wait.elapsed() > Duration::from_secs(400) {
                    break "END".to_owned();
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        } else {
            let Some(row) = controls.split('|').nth(n) else {
                break;
            };
            if n > 0 {
                std::thread::sleep(Duration::from_secs(15));
            }
            row.to_owned()
        };
        if label == "END" {
            break;
        }
        ensure_quiet();
        let now = Instant::now();
        if label.is_empty() {
            mcp(token, "usbCapture", json!({"action":"start"}));
        } else {
            desktop("usbCapture", json!({"action":"start","label":label}));
        }
        loop {
            std::thread::sleep(Duration::from_millis(900));
            let status = mcp(token, "usbCapture", json!({"action":"status"}));
            let usb = &status["usb"];
            assert!(usb["error"].is_null(), "Capture failed: {}", usb["error"]);
            if usb["running"] == false {
                break;
            }
            assert!(now.elapsed() < Duration::from_secs(70));
            assert!(usb["progress"]["elapsedMs"].is_number());
        }
        ensure_quiet();
        let result = mcp(token, "usbCapture", json!({"action":"analyze"}));
        assert_eq!(result["hardwareRead"], false);
        let window = &result["usb"];
        let a = &window["analysis"];
        if let Ok(hypothesis) = env::var("BATTERYHUB_HOLDOUT") {
            let fields: Value = serde_json::from_str(&hypothesis).unwrap();
            check_holdout(token, report, window, &fields);
        }
        eprintln!(
            "Round {}: {} outgoing, {} incoming, {} timely pairs, {} repeated patterns, next={}",
            n + 1,
            a["outgoing"],
            a["incoming"],
            a["pairs"],
            a["repeated"],
            a["next"]
        );
        for group in a["groups"].as_array().unwrap() {
            if let Some(pair) = group["request"].as_array() {
                let request = &window["traces"][pair[0].as_u64().unwrap() as usize - 1]["events"]
                    [pair[1].as_u64().unwrap() as usize];
                let hex = request["hex"].as_str().unwrap();
                eprintln!(
                    "Request kind={}, length={}, prefix={}, response ID={}, max delay={}ms",
                    request["kind"],
                    hex.split_whitespace().count(),
                    hex.split_whitespace().take(5).collect::<Vec<_>>().join(" "),
                    group["reportId"],
                    group["maxDelayMs"]
                );
            }
            eprintln!(
                "{} reports, length={}, interval={} ms, changed={}, fields={}",
                group["count"],
                group["length"],
                group["medianIntervalMs"],
                group["changed"],
                group["fields"]
            );
        }
        assert!(
            window["traces"][n]["events"]
                .as_array()
                .is_some_and(|events| !events.is_empty()),
            "No traffic, cannot infer a protocol"
        );
    }
    assert!(mcp(token, "inspect", json!({}))["tested"].is_null());
    desktop("revokeCapture", json!({}));
    desktop("cancel", json!({}));
    assert!(
        !batteryhub::monitor::data_dir()
            .join("profiles.json")
            .exists()
    );
    fs::write(dir.join("passed"), b"ok").unwrap();
}

// This path is only for evaluating a frozen hypothesis. Derive the query from
// a new window. Do not read example profiles or attempt an active transaction.
fn check_holdout(token: &str, report: usize, window: &Value, fields: &Value) {
    let a = &window["analysis"];
    assert_eq!(a["totalGroups"], 1);
    assert_eq!(a["repeated"], 1);
    let group = &a["groups"][0];
    let events = window["traces"][0]["events"].as_array().unwrap();
    let send = &events[group["request"][1].as_u64().unwrap() as usize];
    let command = send["hex"]
        .as_str()
        .unwrap()
        .split_ascii_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect::<Vec<_>>();
    let stable = group["constantStart"].as_array().unwrap();
    // A short, nonzero echoed opcode can be used as a tentative discriminator
    // for this offline test. Never include variable battery fields in a prefix.
    let end = (1..stable.len().min(command.len() - 1))
        .find(|&i| {
            command[i] != 0
                && command[i + 1] != 0
                && stable[i - 1] == command[i]
                && stable[i] == command[i + 1]
        })
        .expect("no short echoed opcode");
    let desc = mcp(token, "inspect", json!({}));
    let r = &desc["reports"][report];
    let mut profile = json!({
        "name":"Observed receiver", "kind":"other",
        "source":{"type":group["kind"],"vid":desc["vid"],"pid":desc["pid"],
            "usagePage":r["usagePage"],"usage":r["usage"],"length":group["length"],
            "reportId":group["reportId"],"batteries":[{"name":"A","offset":fields["offset"],
            "mask":fields["mask"],"min":0,"max":100}]}
    });
    let interval = group["medianIntervalMs"].as_u64().unwrap();
    profile["intervalSec"] = json!(((interval + 500) / 1000).max(3));
    let source = &mut profile["source"];
    source["prefix"] = json!(&stable[..=end]);
    source["query"] = json!({"type":send["kind"],"bytes":command,"timeoutMs":500});
    source["batteries"][0]["charge"] = fields["charge"].clone();
    let packets = events
        .iter()
        .filter(|e| e["incoming"] == true)
        .take(8)
        .map(|e| e["hex"].clone())
        .collect::<Vec<_>>();
    assert!(packets.len() >= 2);
    // Re-map the product identity for a pure generic decode, with the same
    // bytes and rules. No native device handler is eligible on this path.
    let mut generic = profile.clone();
    generic["source"]["vid"] = json!(0x1234);
    generic["source"]["pid"] = json!(0xc001);
    let lab = batteryhub::hid::custom::command("lab", json!({"profile":generic,"packets":packets}))
        .unwrap();
    eprintln!("Anonymous offline readings: {}", lab["levels"]);
    for reading in lab["readings"].as_array().unwrap() {
        assert_eq!(reading["percent"], fields["expect"]["percent"]);
        assert_eq!(reading["charging"], fields["expect"]["charging"]);
    }
    let frames = packets
        .iter()
        .map(|p| json!({"hex":p,"expect":fields["expect"]}))
        .collect::<Vec<_>>();
    let replay = mcp(token, "replay", json!({"profile":profile,"frames":frames}));
    assert_eq!(replay["hardwareRead"], false);
    assert!(
        replay["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["matches"] == true)
    );
    mcp(
        token,
        "propose",
        json!({"profile":profile,"evidence":"Passive observations and holdout comparison only. No permission to send."}),
    );
    let pending = mcp(token, "test", json!({}));
    assert_eq!(pending["requiresConfirmation"], true);
    assert_eq!(pending["hardwareRead"], false);
    eprintln!("MCP offline replay and proposal checked. No device commands sent.");
}

#[test]
#[ignore = "Needs the specified USB receiver. Checks MCP handoff without starting USBPcap or running a query."]
fn client_tools_start_idle() {
    let Some(dir) = isolated("client_tools_start_idle") else {
        return;
    };
    let report = select_input();
    assert!(desktop("mcpConfig", json!({}))["config"].is_object());
    assert!(desktop("state", json!({})).get("live").is_none());
    let handoff = desktop("external", json!({"text":""}));
    let token = &handoff["prompt"]
        .as_str()
        .unwrap()
        .split("task=")
        .nth(1)
        .unwrap()[..48];
    let inspect = mcp(token, "inspect", json!({}));
    let live = &inspect["live"];
    for key in ["canCapture", "canSelectReports"] {
        assert_eq!(live[key], true, "{key}");
    }
    let driver = desktop("state", json!({}))["usb"]["reason"].clone();
    println!("USBPcap status: {driver}");
    assert_eq!(live["canTestQueries"], driver == "ready");
    if driver == "ready" {
        assert_eq!(live["usb"]["running"], false);
        assert_eq!(live["usb"]["observations"], 0);
    }
    assert_eq!(live["captures"], json!([]));
    let selected = mcp(token, "selectReports", json!({"reports":[report]}));
    assert_eq!(selected["live"]["reports"], json!([report]));
    let again = desktop("external", json!({}));
    assert!(again["prompt"].as_str().unwrap().contains(token));
    if driver == "ready" {
        let idle = mcp(token, "usbCapture", json!({"action":"status"}));
        assert_eq!(idle["usb"]["observations"], 0);
        assert_eq!(idle["usb"]["running"], false);
    } else {
        assert!(live.get("usb").is_none());
    }
    desktop("cancel", json!({}));
    assert!(batteryhub::assist::invoke(token, "inspect", json!({})).is_err());
    fs::write(dir.join("passed"), b"ok").unwrap();
}
