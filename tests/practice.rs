//! Run the desktop task and two separate CLI/MCP client processes under a
//! temporary app-data directory. Only synthetic reports are used.
#[path = "support/challenge.rs"]
mod challenge;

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
        if store.join("device-library.bin").exists() {
            fs::remove_file(store.join("device-library.bin")).unwrap();
        }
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
        "solution",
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
    assert!(prompt.contains("未知设备挑战"));
    let token = prompt.split("task=").nth(1).unwrap().get(..48).unwrap();
    let open = client(&["assist", "open", token, "--json"], &json!({}));
    assert_eq!(open["tools"].as_array().unwrap().len(), 8);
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
    let initial = &open["device"];
    for key in [
        "protocol",
        "exercise",
        "ruleExample",
        "candidate",
        "sample",
        "solution",
    ] {
        assert!(initial[key].is_null(), "leaked {key}");
    }
    assert_eq!(initial["captures"], json!([]));
    assert_eq!(initial["actions"].as_array().unwrap().len(), 7);
    assert!(assist::invoke(token, "test", json!({})).is_err());
    for bad in [
        json!({"actions":[]}),
        json!({"actions":["observe","offline"]}),
        json!({"actions":vec!["observe";17]}),
        json!({"actions":["observe"],"expected":55}),
    ] {
        assert!(assist::invoke(token, "sample", bad).is_err());
    }
    assert_eq!(desktop("state", json!({}))["captures"], json!([]));
    let baseline = mcp(token, "sample", json!({}));
    assert_eq!(baseline["captures"][0]["action"], "observe");
    assert_eq!(baseline["hardwareRead"], false);
    let early = json!({"profile":{},"evidence":"No controlled changes"});
    assert!(
        assist::invoke(token, "propose", early)
            .unwrap_err()
            .contains("采集")
    );
    let batch = client(
        &["assist", "sample", token, "--stdin", "--json"],
        &json!({"actions":initial["actions"]}),
    );
    assert_eq!(batch["captures"].as_array().unwrap().len(), 7);
    let data = desktop("state", json!({}));
    assert_eq!(data["captures"].as_array().unwrap().len(), 8);
    let captures = &data["captures"];
    assert_ne!(captures[0]["hex"], captures[1]["hex"]);
    assert_eq!(mcp(token, "status", json!({}))["captures"], *captures);
    for row in captures.as_array().unwrap() {
        assert_eq!(row.as_object().unwrap().len(), 2);
        assert!(row["action"].is_string() && row["hex"].is_array());
    }

    // The solver sees only the same descriptor and measurements as a local client.
    let inferred = challenge::practice_infer(initial, captures);
    let profile = assist::invoke(token, "validate", json!({"profile":inferred})).unwrap();
    let frames: Vec<_> = captures
        .as_array()
        .unwrap()
        .iter()
        .map(|r| json!({"hex":r["hex"]}))
        .collect();
    let replay = mcp(token, "replay", json!({"profile":profile,"frames":frames}));
    assert_eq!(replay["hardwareRead"], false);
    assert!(
        replay["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["decoded"] == true)
    );
    assert_eq!(
        replay["results"][0]["batteries"],
        replay["results"][1]["batteries"]
    );
    let mut query = profile.clone();
    query["source"]["query"] = json!({"type":"feature","bytes":[3,10,0,0]});
    assert!(assist::invoke(token, "validate", json!({"profile":query})).is_err());

    // Deliberately drop a flag. This cannot be detected using only the percentage.
    let mut wrong = profile.clone();
    wrong["source"]["batteries"][1]
        .as_object_mut()
        .unwrap()
        .remove("charge");
    mcp(
        token,
        "propose",
        json!({"profile":wrong,"evidence":"Deliberately ignore mouse charging"}),
    );
    let failed = mcp(token, "test", json!({}));
    assert_eq!(failed["hardwareRead"], false);
    let case = &failed["exercise"]["cases"][0];
    assert_eq!(case["expected"]["percent"], case["actual"]["percent"]);
    assert_eq!(case["expected"]["charging"], true);
    assert_eq!(case["matched"], false);
    assert_eq!(failed["exercise"]["passed"], false);
    assert!(!failed.to_string().contains("\"hex\""));
    let proposal = client(
        &["assist", "propose", token, "--stdin", "--json"],
        &json!({"profile":profile,"evidence":"Compared independent trials against repeated controls"}),
    );
    assert_eq!(desktop("state", json!({}))["profile"], proposal);
    assert!(mcp(token, "status", json!({}))["exercise"].is_null());
    let checked = desktop("check", json!({}));
    let exercise = &checked["exercise"];
    assert_eq!(exercise["passed"], true, "{exercise}");
    assert_eq!(exercise["cases"].as_array().unwrap().len(), 6);
    assert_eq!(exercise["cases"][3]["actual"]["percent"], 0);
    assert_eq!(exercise["cases"][3]["actual"]["charging"], true);
    assert_eq!(exercise["cases"][5]["actual"]["percent"], -1);
    assert_eq!(mcp(token, "status", json!({}))["exercise"], *exercise);
    assert!(checked["tested"].is_null());
    assert_eq!(checked["captures"], *captures);
    for (language, phrase) in [
        ("zh-TW", "未知裝置挑戰"),
        ("ja", "unknown device challenge"),
        ("zh-CN", "未知设备挑战"),
    ] {
        let handoff = assist::command("external", json!({}), language).unwrap();
        assert!(handoff["prompt"].as_str().unwrap().contains(phrase));
        let seen = mcp(token, "inspect", json!({}));
        assert!(seen["guide"].as_str().unwrap().contains("capture"));
        assert_eq!(seen["captures"], *captures);
        assert_eq!(seen["exercise"], *exercise);
    }
    desktop("cancel", json!({"practice":true}));
    assert!(assist::invoke(token, "status", json!({})).is_err());
    desktop("cancel", json!({"practice":true}));
    assert_eq!(desktop("state", json!({}))["pending"], "Paused hardware");

    let next = desktop("practice", json!({}));
    assert_eq!(next["captures"], json!([]));
    assert!(next["profile"].is_null() && next["exercise"].is_null());
    desktop("cancel", json!({}));
    assert_eq!(fs::read_to_string(paused).unwrap(), marker);
}
