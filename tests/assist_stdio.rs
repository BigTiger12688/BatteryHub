//! Exercise both transports on the packaged binary without creating a desktop
//! session. The policy tool enumerates local bridge counts but never opens a device here.
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::Write,
    process::{Command, Output, Stdio},
};

fn launch(args: &[&str], input: &str) -> Output {
    // MCP diagnostics and previews must use the bundled rules, never the
    // developer's saved checkpoints or personal overrides.
    let empty =
        std::env::temp_dir().join(format!("batteryhub-assist-empty-{}", std::process::id()));
    assert!(!empty.exists());
    let mut child = Command::new(env!("CARGO_BIN_EXE_BatteryHub"))
        .args(args)
        .env("LOCALAPPDATA", empty)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch BatteryHub");
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}

fn messages(requests: &[Value]) -> Vec<Value> {
    let mut input = String::new();
    for request in requests {
        input.push_str(&request.to_string());
        input.push('\n');
    }
    let output = launch(&["mcp", "--stdio"], &input);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .map(|line| {
            assert!(
                line.starts_with('{') && line.ends_with('}'),
                "unexpected stdout: {line:?}"
            );
            let reply: Value = serde_json::from_str(line).unwrap();
            assert_eq!(reply["jsonrpc"], "2.0");
            assert_ne!(reply.get("result").is_some(), reply.get("error").is_some());
            reply
        })
        .collect();
    let ids: Vec<_> = requests
        .iter()
        .filter_map(|request| request.get("id"))
        .collect();
    assert_eq!(lines.len(), ids.len(), "notifications must be silent");
    for (reply, id) in lines.iter().zip(ids) {
        assert_eq!(&reply["id"], id)
    }
    lines
}

#[test]
fn initialize_and_list_match_local_tool_contract() {
    let r = messages(&[
        json!({"jsonrpc":"2.0","id":"first","method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"integration","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
        json!({"jsonrpc":"2.0","id":3,"method":"ping"}),
    ]);
    let init = &r[0]["result"];
    assert_eq!(init["protocolVersion"], "2025-06-18");
    assert_eq!(init["serverInfo"]["name"], "BatteryHub");
    assert_eq!(init["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(init["capabilities"]["tools"].is_object());
    assert!(init["capabilities"]["resources"].is_object());
    assert_eq!(
        init["instructions"],
        include_str!("../src/assist/guide.en.md").trim()
    );
    assert_eq!(r[2]["result"], json!({}));
    let list = r[1]["result"]["tools"].as_array().unwrap();
    let names: BTreeSet<_> = list
        .iter()
        .map(|item| {
            let schema = &item["inputSchema"];
            assert!(
                schema["required"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("task"))
            );
            assert_eq!(schema["properties"]["task"]["type"], "string");
            assert!(schema["properties"].get("apiKey").is_none());
            if item["name"] == "monitorPolicy" {
                let power = &schema["properties"]["patch"]["properties"]["powerPolicy"];
                assert!(power.get("required").is_none());
                assert_eq!(power["minProperties"], 1);
                let options = &power["properties"];
                assert_eq!(
                    options["interaction"]["enum"],
                    json!(["normal", "gentle", "passive"])
                );
                assert_eq!(options["maxDeferralMs"]["default"], 1200);
                assert_eq!(options["backoffSec"]["default"], 15);
                assert_eq!(
                    options["retryMode"]["enum"],
                    json!(["adaptive", "configured"])
                );
                assert_eq!(options["lateReplyMs"]["default"], 125);
                assert_eq!(options["commandGapMs"]["maximum"], 250);
                assert_eq!(options["preferActivity"]["type"], "boolean");
                assert_eq!(options["preferActivity"]["default"], true);
                assert_eq!(options["idleWatch"]["default"], "auto");
                assert_eq!(
                    options["idleWatch"]["enum"],
                    json!(["auto", "timed", "events"])
                );
                assert_eq!(options["chargeWatch"]["type"], "string");
                assert_eq!(options["chargeWatch"]["default"], "auto");
                assert_eq!(options["chargeWatch"]["enum"], json!(["auto", "scheduled"]));
                assert_eq!(options["firstReplyExtraMs"]["minimum"], 0);
                assert_eq!(options["firstReplyExtraMs"]["maximum"], 1000);
                assert_eq!(options["firstReplyExtraMs"]["default"], 0);
            }
            if matches!(item["name"].as_str(), Some("template" | "compose")) {
                assert_eq!(
                    schema["properties"]["kind"]["enum"],
                    json!([
                        "mouse",
                        "keyboard",
                        "headset",
                        "gamepad",
                        "microphone",
                        "speaker",
                        "phone",
                        "other"
                    ])
                );
            }
            if item["name"] == "validate" {
                let power = &schema["properties"]["profile"]["properties"]["powerPolicy"];
                assert_eq!(power["required"], json!(["mode", "idleIntervalSec"]));
                assert_eq!(power["additionalProperties"], false);
                assert_eq!(power["properties"]["preferActivity"]["default"], true);
                assert_eq!(power["properties"]["idleWatch"]["default"], "auto");
                assert_eq!(power["properties"]["chargeWatch"]["default"], "auto");
                assert_eq!(
                    power["properties"]["chargeWatch"]["enum"],
                    json!(["auto", "scheduled"])
                );
                assert_eq!(power["properties"]["firstReplyExtraMs"]["maximum"], 1000);
            }
            if item["name"] == "monitorPolicy" {
                let diagnostics = &schema["properties"]["diagnostics"];
                assert_eq!(diagnostics["type"], "boolean");
                let help = diagnostics["description"].as_str().unwrap();
                assert!(help.contains("transport.idleStats"));
                assert!(help.contains("devices[].screen") && help.contains("firstLiveMs"));
                assert!(help.contains("transport.stages[]") && help.contains("firstTimeouts"));
            }
            if item["name"] == "template" {
                assert_eq!(schema["properties"]["components"]["maxItems"], 8);
                assert_eq!(schema["properties"]["offsets"]["maxItems"], 8);
                assert!(
                    schema["properties"]["components"]["items"]
                        .get("enum")
                        .is_none()
                );
                assert!(
                    !schema["required"]
                        .as_array()
                        .unwrap()
                        .contains(&json!("layout"))
                );
            }
            item["name"].as_str().unwrap()
        })
        .collect();
    assert_eq!(list.len(), names.len());
    assert_eq!(
        names,
        BTreeSet::from([
            "inspect",
            "monitorPolicy",
            "deviceLibrary",
            "sample",
            "capture",
            "selectReports",
            "exportProfile",
            "usbCapture",
            "cycleLab",
            "validate",
            "propose",
            "test",
            "status",
            "template",
            "compose",
            "schema",
            "diff",
            "calibration",
            "replay",
            "audit",
        ])
    );
}

#[test]
fn mcp_rejects_missing_or_inactive_task_and_privileged_actions() {
    let call = |id: u32, name: &str, arguments: Value| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":arguments}});
    let r = messages(&[
        call(1, "inspect", json!({})),
        call(2, "status", json!({"task":"invalid"})),
        call(3, "status", json!({"task":"0".repeat(48)})),
        call(4, "approve", json!({"task":"invalid","confirm":true})),
        call(5, "write", json!({"task":"invalid"})),
        json!({"jsonrpc":"2.0","id":6,"method":"not_supported"}),
        json!({"jsonrpc":"2.0","id":7,"method":"ping"}),
        call(
            8,
            "monitorPolicy",
            json!({"task":"0".repeat(48),"diagnostics":true}),
        ),
    ]);
    for row in [&r[0], &r[3], &r[4]] {
        assert_eq!(row["error"]["code"], -32602)
    }
    for row in [&r[1], &r[2], &r[7]] {
        let result = &row["result"];
        assert_eq!(result["isError"], true);
        assert_eq!(result["content"][0]["type"], "text");
        assert!(!result["content"][0]["text"].as_str().unwrap().is_empty());
    }
    assert_eq!(r[5]["error"]["code"], -32601);
    assert_eq!(r[6]["result"], json!({}));
}

#[test]
fn assist_help_and_cli_failures_keep_stdout_script_friendly() {
    let help = launch(&["assist", "help"], "");
    assert!(help.status.success());
    let help = String::from_utf8(help.stdout).unwrap();
    for text in ["assist open TASK", "--stdin", "mcp --stdio"] {
        assert!(help.contains(text))
    }
    for (args, input) in [
        (vec!["assist", "open", "invalid", "--json"], ""),
        (
            vec!["assist", "status", "invalid", "--json", "--stdin"],
            "{}\n",
        ),
        (vec!["assist", "test", "invalid", "--stdin"], "not-json\n"),
        (vec!["mcp", "--bad-transport"], ""),
    ] {
        let result = launch(&args, input);
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(!result.stderr.is_empty());
    }
}

#[test]
fn mcp_only_serves_embedded_guides_without_a_device_task() {
    let manuals = [
        ("en", include_str!("../src/assist/guide.en.md")),
        ("zh-CN", include_str!("../src/assist/guide.zh-CN.md")),
        ("zh-TW", include_str!("../src/assist/guide.zh-TW.md")),
    ];
    let mut requests = vec![json!({"jsonrpc":"2.0","id":0,"method":"resources/list"})];
    for (locale, _) in manuals {
        requests.push(
            json!({"jsonrpc":"2.0","id":locale,"method":"resources/read",
            "params":{"uri":format!("batteryhub://guide/{locale}")}}),
        );
    }
    requests.push(json!({"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"file:///anything.md"}}));
    let replies = messages(&requests);
    let resources = replies[0]["result"]["resources"].as_array().unwrap();
    assert_eq!(resources.len(), manuals.len());
    for (i, (locale, document)) in manuals.iter().enumerate() {
        let uri = format!("batteryhub://guide/{locale}");
        assert!(resources.iter().any(|r| r["uri"] == uri));
        let content = &replies[i + 1]["result"]["contents"][0];
        assert_eq!(content["uri"], uri);
        assert_eq!(content["mimeType"], "text/markdown");
        assert_eq!(content["text"], document.trim());
    }
    assert_eq!(replies[4]["error"]["code"], -32002);
}

#[test]
fn local_session_policy_exports_validated_rules_and_rejects_transport_changes() {
    let call = |id, rule: &str, patch: Value| {
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
        "params":{"name":"monitorPolicy","arguments":{"task":"local:system","rule":rule,"patch":patch}}})
    };
    let results = messages(&[
        call(1, "galaxy", json!({"listen":true,"freshnessSec":3})),
        call(2, "gamesir", json!({"listen":true})),
        call(3, "apple", json!({"listen":false})),
        call(4, "sony", json!({"listen":true})),
        call(5, "galaxy", json!({"transport":"gatt"})),
        call(6, "apple", json!({"expiry":4,"freshnessSec":5})),
        call(7, "apple", json!({"retry":[]})),
    ]);
    for (i, r) in results.iter().enumerate() {
        let answer = &r["result"];
        assert_eq!(answer["isError"], i >= 3, "{answer}");
        if i >= 3 {
            continue;
        }
        let value: Value =
            serde_json::from_str(answer["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(value["hardwareRead"], false);
        assert_eq!(value["applied"], false);
        let file: Value = serde_json::from_str(value["json"].as_str().unwrap()).unwrap();
        assert_eq!(
            file["config"]["flows"][0]["system"]["polling"]["listen"]
                .as_bool()
                .unwrap_or(false),
            i != 2
        );
    }
}

#[test]
fn communication_policy_previews_are_scoped_and_never_probe() {
    let call = |id, rule: &str, patch: Value| {
        json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"monitorPolicy","arguments":{"task":"local:system","diagnostics":true,"rule":rule,"patch":patch}}})
    };
    let policy = json!({"mode":"fixed","idleIntervalSec":43,"retryMode":"configured","lateReplyMs":0,"commandGapMs":250,
        "preferActivity":false,"idleWatch":"timed","chargeWatch":"scheduled","firstReplyExtraMs":1000});
    let replies = messages(&[
        call(1, "3434:D030", json!({"powerPolicy":policy})),
        call(2, "galaxy", json!({"listen":true,"powerPolicy":policy})),
        call(3, "3434:D030", json!({"listen":true})),
        call(
            4,
            "3434:D030",
            json!({"powerPolicy":{"mode":"fixed","idleIntervalSec":121}}),
        ),
        call(
            5,
            "galaxy",
            json!({"powerPolicy":{"mode":"fixed","idleIntervalSec":0}}),
        ),
        call(
            6,
            "galaxy",
            json!({"powerPolicy":{"mode":"fixed","idleIntervalSec":43,"query":[1]}}),
        ),
        call(7, "custom:../unknown", json!({"powerPolicy":policy})),
        call(
            8,
            "3434:D030",
            json!({"powerPolicy":{"interaction":"fast"}}),
        ),
        call(9, "galaxy", json!({"powerPolicy":{"maxDeferralMs":99}})),
        call(10, "galaxy", json!({"powerPolicy":{"maxDeferralMs":3001}})),
        call(11, "3434:D030", json!({"powerPolicy":{"backoffSec":121}})),
        call(12, "3434:D030", json!({"powerPolicy":{"backoffSec":-1}})),
        call(13, "galaxy", json!({"powerPolicy":{}})),
        call(14, "galaxy", json!({"powerPolicy":{"interaction":null}})),
        call(
            15,
            "galaxy",
            json!({"powerPolicy":{"interaction":{"passive":null}}}),
        ),
        call(
            16,
            "galaxy",
            json!({"powerPolicy":{"mode":{"adaptive":null}}}),
        ),
        call(17, "galaxy", json!({"powerPolicy":{"backoffSec":3.5}})),
        call(
            18,
            "3434:D030",
            json!({"powerPolicy":{"retryMode":{"adaptive":null}}}),
        ),
        call(19, "3434:D030", json!({"powerPolicy":{"lateReplyMs":501}})),
        call(20, "3434:D030", json!({"powerPolicy":{"commandGapMs":251}})),
        call(21, "3434:D030", json!({"powerPolicy":{"commandGapMs":-1}})),
        call(
            22,
            "3434:D030",
            json!({"powerPolicy":{"firstReplyExtraMs":1001}}),
        ),
        call(
            23,
            "3434:D030",
            json!({"powerPolicy":{"firstReplyExtraMs":null}}),
        ),
        call(
            24,
            "3434:D030",
            json!({"powerPolicy":{"preferActivity":"false"}}),
        ),
        call(25, "3434:D030", json!({"powerPolicy":{"preferActivity":0}})),
        call(26, "3434:D030", json!({"powerPolicy":{"stages":[]}})),
        call(
            27,
            "3434:D030",
            json!({"powerPolicy":{"idleWatch":"unknown"}}),
        ),
        call(
            28,
            "3434:D030",
            json!({"powerPolicy":{"idleWatch":{"timed":null}}}),
        ),
        call(
            29,
            "3434:D030",
            json!({"powerPolicy":{"chargeWatch":"events"}}),
        ),
        call(
            30,
            "galaxy",
            json!({"powerPolicy":{"chargeWatch":{"scheduled":null}}}),
        ),
        call(31, "galaxy", json!({"powerPolicy":{"chargeWatch":null}})),
    ]);
    for (i, r) in replies.iter().enumerate() {
        let answer = &r["result"];
        assert_eq!(answer["isError"], i >= 2, "{answer}");
        if i >= 2 {
            continue;
        }
        let value: Value =
            serde_json::from_str(answer["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(value["hardwareRead"], false);
        assert_eq!(value["applied"], false);
        assert_eq!(value["diagnostics"]["windowHours"], 24);
        assert!(value["current"]["powerPolicy"]["interaction"].is_string());
        assert!(value["current"]["powerPolicy"]["maxDeferralMs"].is_u64());
        assert!(value["current"]["powerPolicy"]["backoffSec"].is_u64());
        assert_eq!(value["current"]["powerPolicy"]["preferActivity"], true);
        assert_eq!(value["current"]["powerPolicy"]["idleWatch"], "auto");
        assert_eq!(value["current"]["powerPolicy"]["chargeWatch"], "auto");
        assert_eq!(value["current"]["powerPolicy"]["firstReplyExtraMs"], 0);
        let file: Value = serde_json::from_str(value["json"].as_str().unwrap()).unwrap();
        assert_eq!(file["powerPolicy"], policy);
        assert_eq!(file["id"], value["current"]["rule"]);
    }
}

#[test]
fn offline_personal_policy_preview_preserves_packets_and_installed_file() {
    let tmp = std::env::temp_dir().join(format!("batteryhub-assist-policy-{}", std::process::id()));
    std::fs::create_dir(&tmp).unwrap();
    let store = tmp.join("BatteryHub-Rust");
    std::fs::create_dir(&store).unwrap();
    let mut input: Value =
        serde_json::from_str(include_str!("../docs/custom-device.multi-report.json")).unwrap();
    input["powerPolicy"] = json!({"mode":"fixed","idleIntervalSec":39,"interaction":"gentle","maxDeferralMs":3000,
        "backoffSec":0,"retryMode":"configured","lateReplyMs":500,"commandGapMs":60,
        "preferActivity":false,"idleWatch":"timed","chargeWatch":"scheduled","firstReplyExtraMs":110});
    let original = json!([{"profile":input,"id":"abc123","enabled":false}]).to_string();
    let path = store.join("profiles.json");
    std::fs::write(&path, &original).unwrap();
    let checkpoint = store.join("communication.json");
    let transport = json!({"interaction":"gentle","paused":false,"bluetooth":false,
        "idleStats":{"timerReads":1,"wakeReads":1,"priorityReads":0,"watchdogReads":1,
            "idleHolds":4,"coveredPolls":1,"passiveReports":3,"eventWait":true},
        "lastSuccessMs":13, "pending":1, "timeouts":2, "suppressedRetries":1,"retriedReads":1,"recoveredReads":1,"lateReplies":0,"longReads":1,
        "stages":[{"stage":"measurement","firstAttempts":2,"firstTimeouts":1,"retries":1,"lateReplies":0,
            "suppressedRetries":0,"firstResponses":1,"lastFirstResponseMs":13,"lastDurationMs":17,
            "gapMs":12,"firstReplyExtraMs":50,"trial":true,"rollbacks":0,
            "activeAttempts":1,"activeTimeouts":0,"idleAttempts":1,"idleTimeouts":1}],
        "recent":[{"at":1760000001,"kind":"pending","durationMs":17},{"at":1760000000,"kind":"success","durationMs":13}],
        "lastDurationMs":17,"sends":3,"retries":1,"failures":1,"slow":0,
        "deferred":1,"conflicts":0,"backoffMs":0});
    let bin = (chrono::Utc::now().timestamp() / 300).to_string();
    let mut counters = json!({"private-path-never-export":{
        "idle_hint":{"pair":[1,2],"kind":"keyboard","at":1760000001,"route":"private-path-never-export"},
        "bins":{(bin):[2,1,0,0,1,0]},"rule":"custom:abc123","transport":transport}});
    counters["private-path-never-export"]["transport"]["path"] = json!("private-path-never-export");
    counters["private-path-never-export"]["transport"]["recent"][0]["path"] =
        json!("private-path-never-export");
    counters["private-path-never-export"]["transport"]["stages"][0]["payload"] =
        json!("private-path-never-export");
    counters["private-path-never-export"]["transport"]["idleStats"]["privatePath"] =
        json!("private-path-never-export");
    std::fs::write(&checkpoint, counters.to_string()).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_BatteryHub"))
        .args([
            "assist",
            "monitorPolicy",
            "local:system",
            "--stdin",
            "--json",
        ])
        .env("LOCALAPPDATA", &tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let request = json!({"rule":"custom:abc123","diagnostics":true,"patch":{"powerPolicy":{"interaction":"passive","idleWatch":"events"}}});
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let after = std::fs::read_to_string(&path).unwrap();
    let stats = std::fs::read_to_string(&checkpoint).unwrap();
    std::fs::remove_file(&checkpoint).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&store).unwrap();
    std::fs::remove_dir(&tmp).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(after, original);
    assert_eq!(stats, counters.to_string());
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    let row = &reply["diagnostics"]["devices"][0];
    assert_eq!(row["rule"], "custom:abc123");
    assert_eq!(row["transport"], transport);
    assert!(!reply.to_string().contains("private-path-never-export"));
    assert_eq!(reply["applied"], false);
    assert_eq!(reply["hardwareRead"], false);
    assert_eq!(reply["current"]["enabled"], false);
    assert_eq!(reply["current"]["powerPolicy"], input["powerPolicy"]);
    let preview: Value = serde_json::from_str(reply["json"].as_str().unwrap()).unwrap();
    let mut expected = input["powerPolicy"].clone();
    expected["interaction"] = json!("passive");
    expected["idleWatch"] = json!("events");
    assert_eq!(preview["powerPolicy"], expected);
    let decode =
        |v: Value| batteryhub::hid::custom::command("validate", json!({"profile":v})).unwrap();
    assert_eq!(decode(preview)["source"], decode(input)["source"]);
}
