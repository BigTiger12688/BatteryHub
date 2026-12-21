//! Run the desktop task and two separate CLI/MCP client processes under a
//! temporary app-data directory. Only synthetic reports are used.
use batteryhub::{assist, monitor};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

fn desktop(action: &str, data: Value) -> Value {
    assist::command(action, data, "zh-CN").unwrap_or_else(|e| panic!("{action}: {e}"))
}

fn client(args: &[&str], body: &Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_BatteryHub"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    if args.contains(&"--stdin") || args.contains(&"--stdio") {
        writeln!(child.stdin.take().unwrap(), "{body}").unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    serde_json::from_slice(&out.stdout).unwrap()
}

fn mcp(token: &str, name: &str, mut data: Value) -> Value {
    data["task"] = json!(token);
    let r = client(
        &["mcp", "--stdio"],
        &json!({"jsonrpc":"2.0","method":"tools/call","id":1,
        "params":{"name":name,"arguments":data}}),
    );
    assert_eq!(r["result"]["isError"], false, "{name}");
    serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn practice_isolated_across_cli_mcp_and_desktop() {
    let Some(dir) = std::env::var_os("BATTERYHUB_PRACTICE_TMP") else {
        let dir = std::env::temp_dir().join(format!("bh-practice-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "practice_isolated_across_cli_mcp_and_desktop",
                "--nocapture",
            ])
            .env("LOCALAPPDATA", &dir)
            .env("BATTERYHUB_PRACTICE_TMP", &dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let store = dir.join("BatteryHub-Rust");
        fs::remove_file(store.join("pending-device.json")).unwrap();
        // Any unexpected profile, history or settings write fails the test.
        fs::remove_dir(&store).unwrap();
        fs::remove_dir(&dir).unwrap();
        return;
    };
    let dir = PathBuf::from(dir);
    assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("bh-practice-")
    );
    let store = dir.join("BatteryHub-Rust");
    assert_eq!(monitor::data_dir(), store);
    fs::create_dir(&store).unwrap();
    let paused = store.join("pending-device.json");
    let marker = json!({
        "target": {"name":"Paused hardware"},
        "notes": "not part of practice",
        "updated": chrono::Utc::now().timestamp()
    })
    .to_string();
    fs::write(&paused, &marker).unwrap();

    let task = desktop("practice", json!({}));
    assert_eq!(task["practice"], true);
    assert!(task["tested"].is_null() && task["exercise"].is_null());
    assert!(task["profile"].is_null());
    for op in [
        "start",
        "resume",
        "watch",
        "reference",
        "notes",
        "retry",
        "approve",
        "pause",
    ] {
        assert!(
            assist::command(op, json!({"confirm":true,"confirmQuery":true}), "zh-CN").is_err(),
            "{op}"
        );
    }
    let handoff = desktop("external", json!({}));
    let prompt = handoff["prompt"].as_str().unwrap();
    assert!(prompt.contains("无硬件练习"));
    let token = prompt.split("task=").nth(1).unwrap().get(..48).unwrap();
    let open = client(&["assist", "open", token, "--json"], &json!({}));
    assert_eq!(open["tools"].as_array().unwrap().len(), 7);
    assert_eq!(open["device"]["practice"], true);
    assert!(!open.to_string().contains("not part of practice"));
    assert_eq!(mcp(token, "inspect", json!({})), open["device"]);
    let schema = mcp(token, "schema", json!({}));
    assert!(schema.get("query").is_none());
    for path in [
        "/properties/source/properties",
        "/properties/source/properties/reports/items/properties",
    ] {
        let fields = schema["profile"].pointer(path).unwrap();
        assert!(fields["reportId"].is_object() && fields.get("query").is_none());
    }
    assert!(assist::invoke(token, "sample", json!({})).is_err());
    assert!(assist::invoke(token, "test", json!({})).is_err());
    let reference: Value =
        serde_json::from_str(include_str!("../docs/custom-device.multi-report.json")).unwrap();
    let mut query = reference.clone();
    query["source"]["query"] = json!({"type":"feature","bytes":[3,10,0,0]});
    assert!(assist::invoke(token, "validate", json!({"profile":query})).is_err());
    let mut wrong = reference.clone();
    // A missing keyboard must be detected even though the mouse at 33%
    // still gives the right minimum and the right aggregate charge flag.
    wrong["source"]["batteries"][0]["online"]["mask"] = json!(4);
    mcp(
        token,
        "propose",
        json!({"profile":wrong,"evidence":"incorrect sample online bit"}),
    );
    let failed = mcp(token, "test", json!({}));
    assert_eq!(failed["hardwareRead"], false);
    let case = &failed["exercise"]["cases"][0];
    assert_eq!(case["expected"]["percent"], 33);
    assert_eq!(case["actual"]["percent"], 33);
    assert_eq!(case["matched"], false);
    assert_eq!(failed["exercise"]["passed"], false);
    let proposal = client(
        &["assist", "propose", token, "--stdin", "--json"],
        &json!({"profile":reference,"evidence":"Input 02 and Feature 03"}),
    );
    assert_eq!(desktop("state", json!({}))["profile"], proposal);
    assert!(mcp(token, "status", json!({}))["exercise"].is_null());
    let checked = desktop("check", json!({}));
    let exercise = &checked["exercise"];
    assert_eq!(exercise["passed"], true);
    assert_eq!(exercise["cases"].as_array().unwrap().len(), 4);
    assert_eq!(exercise["cases"][1]["actual"]["percent"], 75);
    assert_eq!(exercise["cases"][2]["actual"]["percent"], 0);
    assert_eq!(exercise["cases"][2]["actual"]["charging"], true);
    assert_eq!(exercise["cases"][3]["actual"]["percent"], -1);
    assert_eq!(mcp(token, "status", json!({}))["exercise"], *exercise);
    assert!(checked["tested"].is_null());
    for (language, phrase) in [
        ("zh-TW", "模擬鍵鼠接收器"),
        ("ja", "Simulated receiver"),
        ("zh-CN", "模拟键鼠接收器"),
    ] {
        let changed = assist::command("state", json!({}), language).unwrap();
        assert!(changed["protocol"].as_str().unwrap().contains(phrase));
        assert_eq!(changed["exercise"], *exercise);
        let handoff = assist::command("external", json!({}), language).unwrap();
        assert!(handoff["prompt"].as_str().unwrap().contains(token));
        let seen = mcp(token, "inspect", json!({}));
        assert_eq!(seen["protocol"], changed["protocol"]);
    }
    let mut bad_prefix = reference.clone();
    bad_prefix["source"]["prefix"] = json!([170]);
    mcp(
        token,
        "propose",
        json!({"profile":bad_prefix,"evidence":"incorrect report prefix"}),
    );
    let failed = desktop("check", json!({}));
    for case in failed["exercise"]["cases"].as_array().unwrap() {
        assert!(case["actual"].is_null());
        assert_eq!(case["matched"], false);
    }
    let replaced = desktop("solution", json!({}));
    assert!(replaced["exercise"].is_null());
    assert_eq!(desktop("check", json!({}))["exercise"], *exercise);
    desktop("cancel", json!({"practice":true}));
    assert!(assist::invoke(token, "status", json!({})).is_err());
    // Closing the practice twice must never discard the saved hardware task.
    desktop("cancel", json!({"practice":true}));
    assert_eq!(desktop("state", json!({}))["pending"], "Paused hardware");

    desktop("practice", json!({}));
    desktop("solution", json!({}));
    assert_eq!(desktop("check", json!({}))["exercise"], *exercise);
    desktop("cancel", json!({}));
    assert_eq!(fs::read_to_string(paused).unwrap(), marker);
}
