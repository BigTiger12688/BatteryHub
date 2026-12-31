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

// Use the files distributed with BatteryHub. Neither import nor replay grants
// permission to send a vendor request, even after an export and a new import.
fn receiver_profiles() -> [Value; 2] {
    let mut profiles = [
        include_str!("../docs/custom-device.multi-report.json"),
        include_str!("../docs/custom-device.lark-a2.json"),
    ]
    .map(|raw| command("validate", json!({"json":raw})).unwrap());
    // Keep one legacy rule and one explicit policy through disk reopen,
    // export, deletion, re-import and the original packet replay.
    profiles[0]["powerPolicy"] = json!({"mode":"adaptive","idleIntervalSec":30,"idleWatch":"events","chargeWatch":"scheduled"});
    profiles
}

fn check_reimport(row: &Value, expected: &Value) {
    let id = &row["id"];
    assert_eq!(row["enabled"], false);
    let exported = command("export", json!({"id":id})).unwrap();
    assert_eq!(&exported, expected);
    command("delete", json!({"id":id,"confirm":true})).unwrap();
    let saved = command("save", json!({"json":exported.to_string(),"enabled":true})).unwrap();
    let imported = saved.as_array().unwrap().last().unwrap();
    let new_id = &imported["id"];
    assert_ne!(id, new_id);
    assert_eq!(imported["enabled"], false);
    let profile = command("export", json!({"id":new_id})).unwrap();
    assert_eq!(&profile, expected);
    let replay =
        |packet: Value| command("preview", json!({"profile":profile,"packet":packet})).unwrap();
    if profile["source"]["reports"]
        .as_array()
        .is_some_and(|r| !r.is_empty())
    {
        let both = replay(json!(["02 A1 4B 21", "03 B1 03 02"]));
        assert_eq!(both["percent"], 33);
        assert_eq!(both["batteries"][1]["charging"], true);
        let alone = replay(json!(["02 A1 00 21", "03 B1 01 03"]));
        assert_eq!(alone["percent"], 0);
        assert_eq!(alone["batteries"][0]["charging"], true);
        assert_eq!(alone["batteries"][1]["online"], false);
        assert_eq!(alone["batteries"][1]["charging"], false);
    } else {
        assert_eq!(
            profile["source"]["query"]["bytes"]
                .as_array()
                .unwrap()
                .len(),
            64
        );
        let frame = format!(
            "55 BB DD 10 80 00 10 01 01 60 32 {}09 {}",
            "00 ".repeat(11),
            "00 ".repeat(41)
        );
        let pair = replay(json!(frame));
        assert_eq!(pair["percent"], 50);
        assert_eq!(pair["batteries"][0]["percent"], 96);
        assert_eq!(pair["batteries"][0]["muted"], true);
        assert_eq!(pair["batteries"][1]["charging"], true);
    }
    assert!(
        command(
            "toggle",
            json!({"id":new_id,"enabled":true,"confirm":true,"confirmQuery":true})
        )
        .is_err()
    );
    command("delete", json!({"id":new_id,"confirm":true})).unwrap();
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
        std::fs::remove_file(storage.join("library-overrides.json")).unwrap();
        assert!(!storage.join("device-library.bin").exists());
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
    let index = command("ruleIndex", json!({})).unwrap();
    let rows = index.as_array().unwrap();
    let ids: std::collections::BTreeSet<_> =
        rows.iter().map(|row| row["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), rows.len());
    assert!(ids.len() > 1500);
    let mut d = batteryhub::Device {
        key: "xinput:0:test".into(),
        name: "Controller".into(),
        ..Default::default()
    };
    use batteryhub::hid::custom::native;
    let export = |id: &str| -> Value {
        let v = command("ruleFile", json!({"rule":id})).unwrap();
        serde_json::from_str(v["json"].as_str().unwrap()).unwrap()
    };
    let id = "3434:D030";
    if std::env::var("BATTERYHUB_TEST_PHASE").unwrap() == "add" {
        let mut r = export(id);
        r["templates"]["QMK"]["frames"][0]["percent"] = json!(5);
        r["config"]["graceSec"] = json!(77);
        r["powerPolicy"] = json!({"mode":"fixed","idleIntervalSec":73,"interaction":"gentle","maxDeferralMs":100,
            "backoffSec":120,"preferActivity":false,"idleWatch":"events","chargeWatch":"scheduled","firstReplyExtraMs":1000});
        for field in ["idleWatch", "chargeWatch"] {
            let mut invalid = r.clone();
            invalid["powerPolicy"][field] = json!("invalid");
            assert!(command("rulePreview", json!({"rule":id,"file":invalid})).is_err());
        }
        let mut bad = r.clone();
        bad["powerPolicy"]["backoffSec"] = json!(121);
        assert!(command("ruleEdit", json!({"rule":id,"file":bad})).is_err());
        let update = json!({"rule":id,"file":r});
        command("rulePreview", update.clone()).unwrap();
        assert_eq!(export(id)["templates"]["QMK"]["frames"][0]["percent"], 1);
        command("ruleEdit", update).unwrap();
    } else {
        assert_eq!(export(id)["config"]["graceSec"], 77);
        assert_eq!(export(id)["powerPolicy"]["idleIntervalSec"], 73);
        let reader = batteryhub::Device {
            library_id: Some(id.into()),
            ..Default::default()
        };
        let policy = batteryhub::hid::custom::power_policy(&reader);
        assert_eq!(policy.idle_interval_sec, 73);
        assert_eq!(policy.interaction, batteryhub::energy::Interaction::Gentle);
        assert_eq!(policy.max_deferral_ms, 100);
        assert_eq!(policy.backoff_sec, 120);
        assert!(!policy.prefer_activity);
        assert_eq!(policy.idle_watch, batteryhub::energy::IdleWatch::Events);
        assert_eq!(
            policy.charge_watch,
            batteryhub::energy::ChargeWatch::Scheduled
        );
        assert_eq!(policy.first_reply_extra_ms, 1000);
        assert_eq!(export(id)["powerPolicy"], json!(policy));
        assert_eq!(export(id)["templates"]["QMK"]["frames"][0]["percent"], 5);
        assert_eq!(
            export("3434:D031")["templates"]["QMK"]["frames"][0]["percent"],
            1
        );
        command("ruleReset", json!({"rule":id})).unwrap();
        assert_eq!(
            batteryhub::hid::custom::power_policy(&reader),
            Default::default()
        );
        assert_eq!(export(id)["templates"]["QMK"]["frames"][0]["percent"], 1);
    }
    // Simulate another user sharing a modified factory snapshot. No HID I/O.
    let key = "3434:D031";
    let query = json!({"rule":key});
    let view =
        |file: &Value| command("rulePreview", json!({"rule":key,"json":file.to_string()})).unwrap();
    let commit = |preview: &Value| {
        command(
            "ruleEdit",
            json!({"rule":key,"revision":preview["revision"],"file":preview["imported"]}),
        )
    };
    let hidden = || {
        command("ruleIndex", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == key)
            .unwrap()["deleted"]
            == true
    };
    if std::env::var("BATTERYHUB_TEST_PHASE").unwrap() == "add" {
        let original = export(key);
        let mut shared = original.clone();
        shared["config"]["graceSec"] = json!(87);
        shared["name"] = json!("Shared receiver");
        let first = view(&shared);
        assert_eq!(first["current"], original);
        assert_eq!(first["identical"], false);
        assert_eq!(export(key), original);
        commit(&first).unwrap();
        assert_eq!(export(key), shared);
        let same = view(&shared);
        assert_eq!(same["identical"], true);
        commit(&same).unwrap();
        assert_eq!(view(&shared)["revision"], same["revision"]);
        let mut local = shared.clone();
        local["templates"]["QMK"]["frames"][0]["percent"] = json!(5);
        commit(&view(&local)).unwrap();
        command("ruleDelete", query.clone()).unwrap();
        assert!(hidden());
        assert!(commit(&first).is_err());
        assert!(hidden());
        let mut invalid = shared.clone();
        invalid["templates"]["QMK"]["request"][0] = json!(255);
        assert!(command("rulePreview", json!({"rule":key,"file":invalid})).is_err());
        assert!(command("ruleEdit", json!({"rule":key,"file":invalid})).is_err());
        let dup = shared
            .to_string()
            .replacen('{', "{\"id\":\"3434:D031\",", 1);
        assert!(command("rulePreview", json!({"rule":key,"json":dup})).is_err());
        assert!(command("rulePreview", json!({"rule":key,"json":" ".repeat(65537)})).is_err());
        assert!(hidden());
        assert_eq!(export(key), local);
        // Imported templates must not accidentally include the local override.
        let incoming = view(&shared);
        assert_eq!(incoming["deleted"], true);
        assert_eq!(incoming["current"], local);
        assert_eq!(incoming["imported"], shared);
        assert!(hidden());
        commit(&incoming).unwrap();
        assert!(!hidden());
        assert_eq!(export(key), shared);
        assert_eq!(
            command("ruleIndex", json!({}))
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            rows.len()
        );
    } else {
        assert!(!hidden());
        assert_eq!(export(key)["name"], "Shared receiver");
        assert_eq!(export(key)["config"]["graceSec"], 87);
        assert_eq!(export(key)["templates"]["QMK"]["frames"][0]["percent"], 1);
        command("ruleDelete", query.clone()).unwrap();
        let identical = view(&export(key));
        assert_eq!(identical["identical"], true);
        assert_eq!(identical["deleted"], true);
        command(
            "ruleRestore",
            json!({"rule":key,"revision":identical["revision"]}),
        )
        .unwrap();
        assert!(!hidden());
        command("ruleReset", query).unwrap();
        assert_ne!(export(key)["name"], "Shared receiver");
    }
    let target = json!({"rule":"xinput"});
    if std::env::var("BATTERYHUB_TEST_PHASE").unwrap() == "add" {
        let file = command("ruleFile", target.clone()).unwrap();
        let mut rule: Value = serde_json::from_str(file["json"].as_str().unwrap()).unwrap();
        rule["config"]["graceSec"] = json!(88);
        rule["name"] = "Game night".into();
        rule["icon"] = "gamepad".into();
        let update = json!({"rule":"xinput","file":rule});
        assert_eq!(
            command("rulePreview", update.clone()).unwrap()["name"],
            "Game night"
        );
        native::apply(&mut d);
        assert_eq!(d.name, "Controller");
        command("ruleEdit", update).unwrap();
        native::apply(&mut d);
        assert_eq!(d.name, "Game night");
        assert_eq!(d.icon, Some(batteryhub::DeviceIcon::Gamepad));
        command("ruleDelete", target.clone()).unwrap();
        assert!(!native::visible(&d));
        assert!(native::visible(&batteryhub::Device {
            key: "bt:1".into(),
            ..Default::default()
        }));
    } else {
        assert!(!native::visible(&d));
        command("ruleRestore", target.clone()).unwrap();
        assert!(native::visible(&d));
        native::apply(&mut d);
        assert_eq!(d.name, "Game night");
        assert_eq!(d.grace_sec, 88);
        command("ruleReset", target).unwrap();
        native::apply(&mut d);
        assert_eq!(d.name, "Controller");
        assert_eq!(d.icon, None);
        assert_eq!(d.grace_sec, 0);
    }
    // Changing the installed request must never invalidate an independent
    // personal decoder created from that template. No command is sent here.
    let scheduled_id = "3547:0411";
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
        for profile in receiver_profiles() {
            let copy = json!({"profile":profile});
            let before = command("save", copy.clone()).unwrap();
            let check = command("importProfile", copy.clone()).unwrap();
            assert_eq!(check["existing"]["profile"], profile);
            assert_eq!(check["existing"]["enabled"], false);
            assert!(check["active"].is_null());
            assert!(command("save", copy).is_err());
            assert_eq!(before, command("list", json!({})).unwrap());
            let mut alternative = profile.clone();
            alternative["name"] = json!("Alternate mapping");
            let alt = command("save", json!({"profile":alternative})).unwrap();
            let last = alt.as_array().unwrap().last().unwrap();
            assert_eq!(last["enabled"], false);
            assert!(
                command(
                    "save",
                    json!({"id":last["id"],"profile":alternative,"original":profile})
                )
                .is_err()
            );
            assert_eq!(
                before,
                command("delete", json!({"id":last["id"],"confirm":true})).unwrap()
            );
        }
        let mut file = export(scheduled_id);
        let report = file["config"]["reports"][0].as_str().unwrap().to_owned();
        file["templates"][report]["request"][4] = json!(0x41);
        command("ruleEdit", json!({"rule":scheduled_id,"file":file})).unwrap();
        let mut draft = receiver_profiles()[1].clone();
        draft["source"]["query"]["bytes"][4] = json!(0x41);
        let added = command("save", json!({"profile":draft})).unwrap();
        let id = &added.as_array().unwrap().last().unwrap()["id"];
        command("ruleReset", json!({"rule":scheduled_id})).unwrap();
        let stored = command("export", json!({"id":id})).unwrap();
        assert!(command("portable", json!({"profile":stored})).is_ok());
    } else {
        let rows = command("list", json!({})).unwrap();
        let previous = rows.as_array().unwrap().last().unwrap();
        assert_eq!(previous["profile"]["source"]["query"]["bytes"][4], 0x41);
        assert_eq!(previous["enabled"], false);
        command("delete", json!({"id":previous["id"],"confirm":true})).unwrap();
        let saved = command("list", json!({})).unwrap();
        let profiles = receiver_profiles();
        assert_eq!(saved.as_array().unwrap().len(), 2 + profiles.len());
        for (row, expected) in saved.as_array().unwrap()[2..].iter().zip(&profiles) {
            check_reimport(row, expected);
        }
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

fn profile_lab(input: Value) -> Value {
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_BatteryHub"))
        .args(["profile-lab", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{input} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn zaopin_trials_keep_usb_and_receiver_separate_and_read_the_charge_byte_at_100() {
    // #30. OpenMouse-Project/mouse-protocol @ 9076d4c, src/drivers/zaopin/hid.test.ts
    // has the full 40% F524 reply. docs/zaopin-testing.md gives only the first
    // ten bytes for F526 at 95%. Its padding/checksum and all other cases are synthetic.
    let frames = [
        "08 04 00 00 00 02 28 00 0F 06 00 00 00 00 00 00 0A",
        "08 04 00 00 00 02 5F 01 10 65 00 00 00 00 00 00 72",
        "08 04 00 00 00 02 64 01 00 00 00 00 00 00 00 00 E2",
        "08 04 00 00 00 02 64 00 00 00 00 00 00 00 00 00 E3",
        "08 04 00 00 00 02 00 00 00 00 00 00 00 00 00 00 47",
        "08 04 00 00 00 02 65 00 00 00 00 00 00 00 00 00 E2",
        "08 04 00 00 00 02 5F 02 00 00 00 00 00 00 00 00 E6",
        "08 04 00 00 00 02 5F 07 00 00 00 00 00 00 00 00 E1",
    ];
    for (pid, mode, raw) in [
        (
            "F524",
            "2.4g",
            include_str!("fixtures/device-trials/3554-F524.json"),
        ),
        (
            "F526",
            "usb",
            include_str!("fixtures/device-trials/3554-F526.json"),
        ),
    ] {
        let data = profile_lab(json!({
            "json":raw, "packets":frames, "expected":[40,95,100,100,0,-1,-1,-1]
        }));
        assert_eq!(data["isolated"], true);
        assert_eq!(data["enabled"], true);
        let source = &data["profile"]["source"];
        assert_eq!(source["connection"], mode);
        assert_eq!(source["usagePage"], 0xff02);
        assert_eq!(source["usage"], 2);
        assert_eq!(source["query"]["type"], "output");
        assert_eq!(
            source["query"]["bytes"],
            json!([8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 73])
        );
        for (i, reading) in data["readings"].as_array().unwrap().iter().enumerate() {
            assert_eq!(reading["detail"], format!("3554:{pid}"));
            assert_eq!(reading["charging"], matches!(i, 1 | 2));
            assert_eq!(reading["batteries"][0]["full"], false);
            if i >= 6 {
                assert_eq!(reading["batteries"][0]["status"], "unknown");
            }
        }
        // Neither a request echo nor a link-status reply is a battery sample.
        for packet in [
            "08 04 00 00 00 00 00 00 00 00 00 00 00 00 00 00 49",
            "08 03 00 00 00 01 01 00 00 00 00 00 00 00 00 00 48",
        ] {
            assert!(command("preview", json!({"json":raw,"packet":packet})).is_err());
        }
    }
}

#[test]
fn profile_lab_replays_coarse_levels_and_status_without_converting_unknown_to_empty() {
    let profile = json!({"name":"Combined receiver","kind":"other","intervalSec":10,
    "source":{"type":"feature","vid":4660,"pid":43981,"usagePage":65280,"usage":1,
        "reportId":1,"length":5,"prefix":[170],
        "batteries":[
            {"name":"Keyboard","offset":2,"mask":7,"min":0,"max":4,"scale":"bars",
             "status":{"offset":2,"mask":112,"states":[{"raw":0,"label":"offline"},
                {"raw":1,"label":"normal"},{"raw":2,"label":"charging"},{"raw":3,"label":"full"},
                {"raw":4,"label":"sleeping"},{"raw":5,"label":"error"}]}},
            {"name":"Mouse","offset":3,"mask":255,"min":0,"max":100,"scale":"state",
             "states":[{"raw":0,"label":"offline"},{"raw":1,"label":"low"},{"raw":2,"label":"normal"}]},
            {"name":"Dock","offset":4,"mask":255,"min":0,"max":200,"scale":"estimate",
             "online":{"offset":2,"mask":128}}
        ]
    }});
    let packets = [
        "01 AA 12 02 00",
        "01 AA A4 02 54",
        "01 AA 34 01 00",
        "01 AA 44 00 00",
        "01 AA 54 00 00",
        "01 AA 00 00 00",
        "01 AA 10 00 00",
    ];
    let data = profile_lab(
        json!({"profile":profile,"packets":packets,"expected":["2/4","~42%","Low",-1,-1,-1,"0/4"]}),
    );
    assert_eq!(data["isolated"], true);
    assert_eq!(data["enabled"], true);
    let readings = &data["readings"];
    for (i, text) in ["2/4", "~42%", "Low", "", "", "", "0/4"].iter().enumerate() {
        assert_eq!(readings[i]["level"], *text);
        let preview = command(
            "preview",
            json!({"profile":data["profile"],"packet":packets[i]}),
        )
        .unwrap();
        assert_eq!(preview["level"], *text);
        let device: batteryhub::Device = serde_json::from_value(preview).unwrap();
        assert_eq!(
            device.external_reading()["batteries"],
            readings[i]["batteries"]
        );
        if !text.is_empty() {
            assert!(readings[i]["percent"].is_null());
        }
    }
    assert_eq!(readings[1]["batteries"][0]["status"], "charging");
    assert_eq!(readings[1]["batteries"][0]["full"], false);
    assert_eq!(readings[2]["batteries"][0]["full"], true);
    assert_eq!(readings[3]["asleep"], true);
    assert_eq!(readings[4]["batteries"][0]["status"], "error");
    assert_eq!(readings[5]["connected"], false);
    let invalid = profile_lab(json!({"profile":data["profile"],
        "packets":["01 AA 27 00 00","01 AA 40 00 00","01 AA 50 00 00"],"expected":[-1,-1,-1]}));
    assert_eq!(invalid["enabled"], false);
    assert_eq!(invalid["readings"][0]["batteries"][0]["charging"], true);
}

#[test]
fn custom_sample_combinations_round_trip_through_stdin_and_the_profile_reader() {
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
        let data = profile_lab(json!({"example":kind,"components":names}));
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

#[test]
fn large_query_profile_replays_eight_full_reports_without_hardware() {
    let mut reports = Vec::new();
    let mut batteries = Vec::new();
    let mut packets = Vec::new();
    for i in 0..8u8 {
        let mut bytes = [0u8; 256];
        bytes[0] = 42;
        bytes[1] = i;
        reports.push(
            json!({"type":"input","reportId":1,"length":256,"prefix":[i],
            "query":{"type":"output","bytes":bytes.as_slice(),"timeoutMs":150}}),
        );
        batteries.push(json!({"name":format!("Cell {i}"), "report":i,"offset":255,"mask":255,"min":0,"max":100}));
        packets.push(format!("01 {i:02X} {}{:02X}", "00 ".repeat(253), 80 - i));
    }
    let mut source = reports.remove(0);
    source["vid"] = json!(4660);
    source["pid"] = json!(49154);
    source["usagePage"] = json!(65281);
    source["usage"] = json!(1);
    source["reports"] = json!(reports);
    source["batteries"] = json!(batteries);
    let p = json!({"name":"Set","kind":"other","intervalSec":30,"source":source});
    let profile = serde_json::to_string_pretty(&p).unwrap();
    assert!(profile.len() > 8192);
    let request = json!({"json":profile,"packets":vec![packets;32],"expected":vec![73;32]});
    assert!(request.to_string().len() > 65536);
    let result = profile_lab(request);
    assert_eq!(result["isolated"], true);
    assert_eq!(result["readings"][31]["batteries"][7]["percent"], 73);
    assert_eq!(result["readings"][31]["batteries"][0]["percent"], 80);
}
