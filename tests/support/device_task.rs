use batteryhub::{assist, monitor};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

pub fn desktop(action: &str, args: Value) -> Value {
    assist::command(action, args, "zh-CN").unwrap_or_else(|e| panic!("{action}: {e}"))
}

pub fn mcp(token: &str, name: &str, mut args: Value) -> Value {
    args["task"] = json!(token);
    let msg = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}});
    let mut child = Command::new(env!("CARGO_BIN_EXE_BatteryHub"))
        .args(["mcp", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{msg}").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let reply: Value = serde_json::from_slice(&out.stdout).unwrap();
    if reply["result"]["isError"] == true {
        panic!("{name}: {}", reply["result"]["content"][0]["text"]);
    }
    assert_eq!(reply["result"]["isError"], false, "{name}");
    serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

pub fn isolated(test: &str) -> Option<PathBuf> {
    let Some(dir) = std::env::var_os("BATTERYHUB_TEST_HOME") else {
        let dir = std::env::temp_dir().join(format!("batteryhub-hid-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--ignored", "--nocapture"])
            .env("LOCALAPPDATA", &dir)
            .env("BATTERYHUB_TEST_HOME", &dir)
            .status()
            .unwrap();
        let completed = dir.join("passed").is_file();
        if completed {
            fs::remove_file(dir.join("passed")).unwrap();
        }
        // Remove only this test's own files.
        let store = dir.join("BatteryHub-Rust");
        for name in [
            "profiles.json",
            "pending-device.json",
            "ai.json",
            "device-library.bin",
        ] {
            let path = store.join(name);
            if path.exists() {
                fs::remove_file(path).unwrap();
            }
        }
        if store.exists() {
            fs::remove_dir(&store).unwrap();
        }
        fs::remove_dir(&dir).unwrap();
        assert!(result.success() && completed);
        return None;
    };
    let dir = PathBuf::from(dir);
    assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        dir.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("batteryhub-hid-")
    );
    let store = dir.join("BatteryHub-Rust");
    assert_eq!(monitor::data_dir(), store);
    assert!(!store.exists());
    Some(dir)
}
