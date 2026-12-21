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
    assert_eq!(start["usb"]["reason"], "ready");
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
    desktop(
        "grantCapture",
        json!({"confirm":true,"recipient":"client","reports":[report],"usb":true}),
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
    let initial = mcp(token, "inspect", json!({}));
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

use std::io::Write;
#[path = "support/loopback.rs"]
mod loopback;

#[test]
#[ignore = "Requires USBPcap and a separate vendor utility. Uses a loopback model."]
fn observe_builtin() {
    use loopback::{call, ok, read_request};
    let Some(dir) = isolated("observe_builtin") else {
        return;
    };
    ensure_quiet();
    let id = select_input();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let saved =
        batteryhub::ai::command("save", json!({"baseUrl":url,"model":"local-test"})).unwrap();
    assert_eq!(saved["baseUrl"], url);
    assert_eq!(saved["hasKey"], false);
    desktop(
        "grantCapture",
        json!({"confirm":true,"recipient":"builtin","reports":[id],"usb":true,"baseUrl":url}),
    );
    assert!(batteryhub::assist::command("external", json!({}), "en").is_err());
    let model = std::thread::spawn(move || {
        for turn in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let (headers, body) = read_request(&mut stream);
            assert!(!headers.contains("authorization:"));
            let message = if turn == 0 {
                let tools = body["tools"].as_array().unwrap();
                assert!(tools.iter().any(|t| t["function"]["name"] == "usbCapture"));

                json!({"role":"assistant","tool_calls":[call("usbCapture",json!({}))]})
            } else {
                let result = body["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|m| m["tool_call_id"] == "call-usbCapture")
                    .unwrap();
                let result: Value =
                    serde_json::from_str(result["content"].as_str().unwrap()).unwrap();
                assert_eq!(result["hardwareRead"], true);
                let analysis = &result["usb"]["analysis"];
                assert_eq!(analysis["repeated"], 1);
                assert!(analysis["pairs"].as_u64().unwrap() >= 3);
                eprintln!(
                    "Built-in tool: {} pairs, median {}ms",
                    analysis["pairs"], analysis["groups"][0]["medianIntervalMs"]
                );
                if let Ok(hypothesis) = env::var("BATTERYHUB_HOLDOUT") {
                    let fields: Value = serde_json::from_str(&hypothesis).unwrap();
                    let mut levels = vec![];
                    for e in result["usb"]["traces"][0]["events"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter(|e| e["incoming"] == true)
                    {
                        let bytes = e["hex"]
                            .as_str()
                            .unwrap()
                            .split_ascii_whitespace()
                            .map(|b| u8::from_str_radix(b, 16).unwrap())
                            .collect::<Vec<_>>();
                        let read = |f: &Value| {
                            bytes[f["offset"].as_u64().unwrap() as usize]
                                & f["mask"].as_u64().unwrap() as u8
                        };
                        levels.push((read(&fields), read(&fields["charge"]) != 0));
                    }
                    eprintln!("Frozen fields on built-in tool responses: {levels:?}");
                    assert!(levels.len() >= 3);
                    assert!(
                        levels
                            .iter()
                            .all(|(pct, charge)| fields["expect"]["percent"] == *pct
                                && fields["expect"]["charging"] == *charge)
                    );
                }
                json!({"role":"assistant","content":"Local observation complete."})
            };
            stream.write_all(ok(message).as_bytes()).unwrap();
        }
    });
    let view = desktop("ai", json!({}));
    model.join().unwrap();
    assert!(view["tested"].is_null());
    desktop("revokeCapture", json!({}));
    desktop("cancel", json!({}));
    ensure_quiet();
    assert!(
        !batteryhub::monitor::data_dir()
            .join("profiles.json")
            .exists()
    );
    fs::write(dir.join("passed"), b"ok").unwrap();
}
