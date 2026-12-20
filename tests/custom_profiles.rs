//! Use a fresh process for each disk phase so no in-memory cache can pass
//! as persistence. Both the actual Windows profile directory and HID stay untouched.
use batteryhub::hid::custom::command;
use serde_json::{Value, json};
use std::process::Command;

fn renamed_sample(kind: &str) -> Value {
    let mut sample = command("lab", json!({"example":kind})).unwrap();
    let aliases: &[(&str, &str)] = match kind {
        "earbuds" => &[("Left", "A"), ("Right", "B"), ("Case", "Dock")],
        "dual-mic" => &[("microphone", "主持人"), ("microphone", "嘉宾")],
        _ => unreachable!(),
    };
    for (i, (role, name)) in aliases.iter().enumerate() {
        let part = &mut sample["profile"]["source"]["batteries"][i];
        part["role"] = json!(role);
        part["name"] = json!(name);
    }
    let replay = command(
        "lab",
        json!({"profile":sample["profile"], "packets":sample["packets"], "expected":sample["levels"]}),
    ).unwrap();
    assert_eq!(replay["profile"], sample["profile"]);
    for (i, (_, name)) in aliases.iter().enumerate() {
        assert_eq!(replay["readings"][0]["batteries"][i]["name"], *name);
    }
    replay
}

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
            let result = renamed_sample(kind);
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
            let lab = renamed_sample(kind);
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

#[test]
fn custom_sample_combinations_round_trip_through_stdin_and_the_profile_reader() {
    use std::process::Stdio;

    for (kind, names, expected) in [
        ("dual-mic", vec!["TX3"], [96, -1, 100, -1]),
        (
            "dual-mic",
            vec!["TX4", "TX2", "TX1", "TX3"],
            [60, 72, 100, -1],
        ),
        (
            "dual-mic",
            vec!["TX8", "TX7", "TX6", "TX5", "TX4", "TX3", "TX2", "TX1"],
            [12, 24, 100, -1],
        ),
        ("earbuds", vec!["Case"], [96, -1, 100, -1]),
        ("earbuds", vec!["Right", "Case"], [84, 96, 100, -1]),
        ("earbuds", vec!["Case", "Right"], [84, 96, 100, -1]),
        ("dual-mic", vec!["主持人", "TX2", "嘉宾"], [72, 84, 100, -1]),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_BatteryHub"))
            .args(["profile-lab", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        serde_json::to_writer(
            child.stdin.take().unwrap(),
            &json!({"example":kind,"components":names}),
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{kind} {names:?} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let data: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(data["isolated"], true);
        assert_eq!(data["enabled"], true);
        assert_eq!(data["levels"], json!(expected));
        let source = &data["profile"]["source"];
        assert_eq!(source["vid"], 0x1234);
        assert_eq!(
            source["pid"],
            if kind == "earbuds" { 0xc001 } else { 0xc002 }
        );
        assert_eq!(source["reportId"], 0x31);
        assert_eq!(source["length"], 14);
        assert_eq!(source["batteries"].as_array().unwrap().len(), names.len());
        let replay = command(
            "lab",
            json!({"profile":data["profile"],"packets":data["packets"],"expected":expected}),
        )
        .unwrap();
        for scenario in 0..4 {
            let cells = &data["readings"][scenario]["batteries"];
            assert_eq!(replay["readings"][scenario]["batteries"], *cells);
            let bytes: Vec<_> = data["packets"][scenario]
                .as_str()
                .unwrap()
                .split_whitespace()
                .collect();
            assert_eq!(bytes.len(), 14);
            assert_eq!(&bytes[0..2], &["31", "AA"]);
            assert!(bytes[2 + names.len()..10].iter().all(|&b| b == "FF"));
            for (i, name) in names.iter().enumerate() {
                let online = scenario != 3 && !(scenario == 1 && i + 1 == names.len());
                assert_eq!(source["batteries"][i]["name"], *name);
                assert_eq!(cells[i]["name"], *name);
                assert_eq!(cells[i]["online"], online);
                assert_eq!(cells[i]["charging"], online && scenario != 2 && i == 1);
                assert_eq!(
                    cells[i]["muted"],
                    online && scenario != 2 && i == 0 && kind == "dual-mic"
                );
                assert_eq!(cells[i]["full"], scenario == 2);
                if !online {
                    assert_eq!(cells[i]["percent"], -1);
                    assert_eq!(bytes[i + 2], "FF");
                }
            }
        }
    }
}
