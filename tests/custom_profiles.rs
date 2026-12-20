//! Use a fresh process for each disk phase so no in-memory cache can pass
//! as persistence. Both the actual Windows profile directory and HID stay untouched.
use batteryhub::hid::custom::command;
use serde_json::{Value, json};
use std::process::Command;

#[test]
fn personal_profile_roundtrip() {
    let Some(sandbox) = std::env::var_os("BATTERYHUB_TEST_PROFILE_DIR") else {
        let dir = std::env::temp_dir().join(format!("batteryhub-roundtrip-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        for phase in ["add", "reopen"] {
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "personal_profile_roundtrip", "--nocapture"])
                .env("LOCALAPPDATA", &dir)
                .env("BATTERYHUB_TEST_PROFILE_DIR", &dir)
                .env("BATTERYHUB_TEST_PHASE", phase)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{phase}: {} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(dir.join("BatteryHub-Rust/profiles.json").is_file());
        }
        let storage = dir.join("BatteryHub-Rust");
        std::fs::remove_file(storage.join("profiles.json")).unwrap();
        std::fs::remove_dir(storage).unwrap();
        std::fs::remove_dir(dir).unwrap();
        return;
    };
    let dir = std::path::PathBuf::from(sandbox);
    assert_eq!(dir.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        dir.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("batteryhub-roundtrip-")
    );
    assert_eq!(batteryhub::monitor::data_dir(), dir.join("BatteryHub-Rust"));
    if std::env::var("BATTERYHUB_TEST_PHASE").unwrap() == "add" {
        for kind in ["earbuds", "dual-mic"] {
            let result = command("lab", json!({"example":kind})).unwrap();
            assert!(result["enabled"] == true);
            assert!(
                command("list", json!({}))
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .len()
                    < 2
            );
            command("save", json!({"profile":result["profile"]})).unwrap();
        }
    } else {
        let saved = command("list", json!({})).unwrap();
        assert_eq!(saved.as_array().unwrap().len(), 2);
        for (row, kind) in saved
            .as_array()
            .unwrap()
            .iter()
            .zip(["earbuds", "dual-mic"])
        {
            let id = &row["id"];
            assert_eq!(row["enabled"], false);
            let exported = command("export", json!({"id":id})).unwrap();
            let lab = command("lab", json!({"example":kind})).unwrap();
            assert_eq!(exported, lab["profile"]);
            let replay = command(
                "preview",
                json!({"json":exported.to_string(),"packet":lab["packets"][0]}),
            )
            .unwrap();
            assert_eq!(replay["percent"], lab["levels"][0]);
            assert_eq!(replay["batteries"], lab["readings"][0]["batteries"]);
            assert!(command("toggle", json!({"id":id,"enabled":true,"confirm":true})).is_err());
            command("delete", json!({"id":id,"confirm":true})).unwrap();
        }
        let after: Value = command("list", json!({})).unwrap();
        assert_eq!(after, json!([]));
    }
}
