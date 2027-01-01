use super::*;
use std::process::Command;
const NEW: &str = "DA3C:E107";
const OTHER: &str = "7CA9:11B5";
const STREAM: &str = "DA3C:E110";

fn scheduled() -> Value {
    let mut file: Value = serde_json::from_str(include_str!(
        "../../../../../device-library/rules/3547-0411.json"
    ))
    .unwrap();
    file["id"] = json!(STREAM);
    file["name"] = json!("Dual sensor");
    file["poll"]["identity"] = json!("sensor:stub:");
    file["poll"]["exclude"] = json!([OTHER]);
    file
}

fn sample() -> Value {
    json!({
        "id":NEW, "adapter":"DirectHid", "name":"Desk sensor",
        "config":{"icon":"mouse","flows":[{
            "key":format!("hid:{NEW}"),"name":"Desk sensor","kind":"mouse",
            "page":65296,"usages":[17],"sizes":[[0,8,8],[1,8,8]],
            "steps":[{"op":"output","request":[71,3],"padOutput":true,"min":4,
                "timeout":300,"accept":[[0,0,72,72,255],[0,2,0,100,255]]}],
            "fields":[{"from":[0,2],"charging":[[0,3,1,1,1]]}]
        }]}
    })
}

fn model() -> Value {
    let mut v: Value = serde_json::from_str(include_str!(
        "../../../../../device-library/rules/342D-E479.json"
    ))
    .unwrap();
    v["product"] = json!(OTHER);
    v["name"] = json!("Independent keyboard");
    v
}

fn proposed(id: &str, v: &Value) -> Value {
    command("rulePreview", json!({"rule":id,"json":v.to_string()})).unwrap()
}

#[test]
fn standalone_files_validate_contract_before_opening_a_route() {
    let mut v = sample();
    v["compat"] = json!({"revision":1,"aliases":["Desk"]});
    assert!(Local::parse(NEW, &v).is_ok());
    v["compat"]["revision"] = json!(0);
    assert!(Local::parse(NEW, &v).is_err());
    v["compat"] = json!({"revision":2,"requires":{"future.transport":2}});
    assert!(Local::parse(NEW, &v).is_err());
}

#[test]
fn a_new_receiver_variant_previews_as_a_local_rule_without_auto_install() {
    run_isolated(&["preview-receiver"]);
}

fn preview_receiver() {
    let id = "DA3C:E109";
    let mut input: Value = serde_json::from_str(include_str!(
        "../../../../../tests/fixtures/device-trials/373B-10C9.json"
    ))
    .unwrap();
    input["id"] = json!(id);
    input["config"]["flows"][0]["key"] = json!(format!("hid:{id}"));
    let preview = proposed(id, &input);
    assert_eq!(preview["adding"], true);
    let repeat = proposed(id, &preview["imported"]);
    assert_eq!(preview["imported"], repeat["imported"]);
    let local = Local::parse(id, &preview["imported"]).unwrap();
    let saved: Value = serde_json::from_slice(&local.bytes().unwrap()).unwrap();
    let mut entries = Files::new();
    entries.insert(id.into(), Arc::new(Local::parse(id, &saved).unwrap()));
    let layer = merge(base().unwrap().1.clone(), entries);
    let config = layer.snapshot.configs.load(id).unwrap();
    assert_eq!(config.flows.len(), 1);
    assert_eq!(config.flows[0].key, format!("hid:{id}"));
    assert!(!engine::snapshot().configs.contains_key(id));
}
fn save(v: &Value) -> Value {
    json!({"rule":v["id"],"revision":v["revision"],"file":v["imported"]})
}

#[test]
fn preview_is_independent_of_registration_and_the_active_generation() {
    run_isolated(&["preview-generation"]);
}

fn preview_generation() {
    for (id, input) in [(NEW, sample()), (OTHER, model())] {
        let p = proposed(id, &input);
        assert_eq!(p["adding"], true);
        assert_eq!(p["id"], id);
        assert!(p.get("current").is_none());
        let copy = proposed(id, &p["imported"]);
        assert_eq!(p["imported"], copy["imported"]);
        assert!(!engine::snapshot().configs.contains_key(id));
        assert!(!engine::BASE.configs.contains_key(id));
        let mut entries = Files::new();
        entries.insert(
            id.into(),
            Arc::new(Local::parse(id, &p["imported"]).unwrap()),
        );
        let layer = merge(base().unwrap().1.clone(), entries);
        let s = layer.snapshot;
        assert_eq!(s.configs.len(), engine::BASE.configs.len() + 1);
        assert_eq!(s.protocols.len(), engine::BASE.protocols.len());
        assert!(s.configs.contains_key(id));
        assert!(Arc::ptr_eq(
            s.configs.shared("35BB:A226").unwrap(),
            engine::BASE.configs.shared("35BB:A226").unwrap()
        ));
        if id == NEW {
            let flow = &s.configs.get(id).unwrap().flows[0];
            let (sent, d) = flow.simulate(&[72, 19, 83, 1, 0, 0, 0, 0]).unwrap();
            assert_eq!(&sent[..2], &[71, 3]);
            assert_eq!((d.percent, d.charging), (83, true));
            assert!(flow.simulate(&[72, 19, 255, 0, 0, 0, 0, 0]).is_none());
            assert!(flow.simulate(&[72, 19]).is_none());
        } else {
            assert!(s.wire(id, "Sonix").is_some());
            assert!(layer.models.contains_key(&models::pair(id).unwrap()));
        }
    }
}

#[test]
fn file_targets_and_invalid_data_do_not_mutate_any_catalog() {
    let valid = sample();
    for id in ["", "1234:AB", "../etc", "E500:0001/..", "E500:*", OTHER] {
        assert!(command("rulePreview", json!({"rule":id,"file":valid})).is_err());
    }
    let mut incomplete = valid.clone();
    incomplete["config"]["flows"] = json!([]);
    assert_eq!(Local::parse(NEW, &incomplete).err().unwrap(), INCOMPLETE);
    let mut malformed = valid.clone();
    malformed["config"]["flows"][0]["fields"][0]["from"] = json!([300, 220]);
    assert!(Local::parse(NEW, &malformed).is_err());
    assert!(
        command(
            "rulePreview",
            json!({"rule":NEW,
        "json":valid.to_string().replacen('{',r#"{"id":"DA3C:E107","#,1)})
        )
        .is_err()
    );
    let mut missing = model();
    missing["templates"] = json!({});
    assert!(Local::parse(OTHER, &missing).is_err());
    assert!(!engine::snapshot().configs.contains_key(NEW));
}

#[test]
fn every_usb_file_carries_its_reading_steps_without_the_bundled_index() {
    let doc: Value = serde_json::from_slice(bundled()).unwrap();
    for rule in doc["rules"].as_array().unwrap() {
        let id = rule["id"]
            .as_str()
            .or_else(|| rule["product"].as_str())
            .unwrap();
        // OS providers and wildcard selectors are not per-device USB profiles.
        if models::pair(id).is_none() {
            continue;
        }
        let entry = Local::parse(id, rule).unwrap_or_else(|err| panic!("{id}: {err}"));
        let bytes = entry.bytes().unwrap();
        let mut file: Value = serde_json::from_slice(&bytes).unwrap();
        let copy = Local::parse(id, &file).unwrap_or_else(|err| panic!("{id}: {err}"));
        assert_eq!(entry.override_key, copy.override_key, "{id}");
        file["id"] = json!(NEW);
        let other = Local::parse(NEW, &file).unwrap_or_else(|err| panic!("{id} -> {NEW}: {err}"));
        assert_eq!(other.file.id, NEW);
    }
}

#[test]
fn catalog_extensions_follow_the_transport_not_the_brand_or_adapter_label() {
    // Simulate an older client with neither exact ID. Both recent support
    // requests can ship as data to a client implementing these capabilities.
    let mut doc: Value = serde_json::from_slice(bundled()).unwrap();
    let existing = doc["rules"].as_array_mut().unwrap();
    for (original, id) in [("3837:1015", NEW), ("35BB:A226", OTHER)] {
        let mut extra = existing
            .iter()
            .find(|v| v["id"] == original)
            .unwrap()
            .clone();
        extra["id"] = json!(id);
        for flow in extra["config"]["flows"].as_array_mut().unwrap() {
            flow["key"] = json!(format!("hid:{id}"));
        }
        existing.push(extra);
    }
    let mut dual = scheduled();
    dual["poll"]["exclude"] = json!([]);
    existing.push(dual);
    let n = existing.len();
    let Prepared((_, details)) = Prepared::parse(&serde_json::to_vec(&doc).unwrap()).unwrap();
    for id in [NEW, OTHER, STREAM] {
        assert!(!engine::BASE.configs.contains_key(id));
        assert!(details.snapshot.configs.contains_key(id));
    }
    let pair = models::pair(STREAM).unwrap();
    assert!(details.snapshot.schedules().inputs.contains_key(&pair));
    doc["rules"][n - 1]["poll"]["exclude"] = json!(["35BB:A226"]);
    assert!(Prepared::parse(&serde_json::to_vec(&doc).unwrap()).is_err());
}

fn installed(id: &str) -> Value {
    let v = command("ruleFile", json!({"rule":id})).unwrap();
    serde_json::from_str(v["json"].as_str().unwrap()).unwrap()
}
fn writeable(id: &str) -> Value {
    let mut v = command("ruleFile", json!({"rule":id})).unwrap();
    v["file"] = serde_json::from_str(v["json"].as_str().unwrap()).unwrap();
    v["rule"] = json!(id);
    v
}
fn overview(id: &str) -> Value {
    let rows = command("ruleIndex", json!({})).unwrap();
    let matches: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["id"] == id)
        .collect();
    assert_eq!(matches.len(), 1);
    matches[0].clone()
}

// Start independent processes to exercise cold loads, file writes and an update.
// The workers use disposable storage and never enumerate or send to hardware.
#[test]
fn offline_install_reopen_edit_revert_and_adopt() {
    run_isolated(&[
        "publish",
        "install",
        "refresh",
        "restart",
        "supplied",
        "routes",
        "routes-restart",
        "personal",
        "ownership",
    ]);
}

// Other tests advance the global revision while previewing. Keep the
// production stale-preview rejection active and isolate these readers too.
fn run_isolated(stages: &[&str]) {
    let dir = std::env::temp_dir().join(format!(
        "batteryhub-local-{}-{}",
        std::process::id(),
        new_id()
    ));
    fs::create_dir(&dir).unwrap();
    let root = dir.canonicalize().unwrap();
    assert_eq!(
        root.parent().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    for &stage in stages {
        fs::write(dir.join("phase"), stage).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "hid::custom::catalog::community::tests::isolated_file_worker",
                "--nocapture",
            ])
            .env("LOCALAPPDATA", &dir)
            .env("BATTERYHUB_LOCAL_RULE_FIXTURE", &dir)
            .output()
            .unwrap();
        let output = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && output.contains("1 passed"),
            "{stage}: {output} {}",
            String::from_utf8_lossy(&child.stderr)
        );
    }
    assert_eq!(dir.canonicalize().unwrap(), root);
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "started by the isolated local-file test"]
fn isolated_file_worker() {
    let Some(dir) = std::env::var_os("BATTERYHUB_LOCAL_RULE_FIXTURE").map(PathBuf::from) else {
        return;
    };
    assert!(
        dir.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("batteryhub-local-")
    );
    assert_eq!(
        dir.parent().unwrap().canonicalize().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert_eq!(crate::monitor::data_dir(), dir.join("BatteryHub-Rust"));
    let phase = fs::read_to_string(dir.join("phase")).unwrap();
    if phase == "preview-receiver" {
        return preview_receiver();
    }
    if phase == "preview-generation" {
        return preview_generation();
    }
    if phase == "personal" {
        let p: Value = serde_json::from_str(include_str!(
            "../../../../../docs/custom-device.example.json"
        ))
        .unwrap();
        fs::write(
            crate::monitor::data_dir().join("profiles.json"),
            json!([{"id":"aa", "enabled":true,"profile":p}]).to_string(),
        )
        .unwrap();
    }
    refresh_local().unwrap();
    if phase == "publish" {
        // Add a signed binding to an existing personal reader, then offer
        // a catalog that would remove that binding while it is still used.
        let profile: Profile = serde_json::from_str(include_str!(
            "../../../../../docs/custom-device.example.json"
        ))
        .unwrap();
        let id = engine::key(profile.ids());
        let mut file = sample();
        file["id"] = json!(id);
        file["config"]["flows"][0]["key"] = json!(format!("hid:{id}"));
        let mut doc: Value = serde_json::from_slice(bundled()).unwrap();
        doc["rules"].as_array_mut().unwrap().push(file);
        let next = Prepared::parse(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let base = Prepared::parse(bundled()).unwrap();
        with_state(|state| {
            state.records.push(Record {
                id: "ae".into(),
                enabled: true,
                profile,
            });
            Ok(())
        })
        .unwrap();
        activate_library(&next, || Ok(())).unwrap();
        let active = engine::snapshot();
        assert!(active.configs.contains_key(&id));
        let mut committed = false;
        assert!(
            activate_library(&base, || {
                committed = true;
                Ok(())
            })
            .is_err()
        );
        assert!(!committed);
        assert!(Arc::ptr_eq(&active, &engine::snapshot()));
        with_state(|state| {
            let record = &state.records[0];
            assert!(record.enabled);
            assert_eq!(record.profile.layout().library_rule.as_ref(), Some(&id));
            assert_eq!(
                record
                    .profile
                    .decode("ae", &[1, 170, 63, 0])
                    .unwrap()
                    .percent,
                63
            );
            Ok(())
        })
        .unwrap();
        return;
    }
    if phase == "install" {
        let first = proposed(NEW, &sample());
        let old_model = proposed(OTHER, &model());
        assert!(!directory().exists());
        let mut stale = save(&first);
        stale["revision"] = json!(u64::MAX);
        assert!(command("ruleInstall", stale).is_err());
        assert!(!directory().exists());
        command("ruleInstall", save(&first)).unwrap();
        assert!(command("ruleInstall", save(&first)).is_err());
        assert!(command("ruleInstall", save(&old_model)).is_err());
        let p = proposed(OTHER, &model());
        command("ruleInstall", save(&p)).unwrap();
        assert_eq!(proposed(NEW, &sample())["identical"], true);
        assert_eq!(installed(OTHER), old_model["imported"]);
        let mut change = writeable(NEW);
        change["file"]["name"] = json!("Local sensor");
        change["file"]["config"]["flows"][0]["fields"][0]["from"] = json!([0, 4]);
        command("ruleEdit", change).unwrap();
        command("ruleDelete", writeable(OTHER)).unwrap();
        assert!(native::disabled(models::pair(OTHER).unwrap()));
        assert_eq!(engine::snapshot().local.len(), 2);
        fs::write(directory().join("CCCC-BBBB.json"), b"{").unwrap();
        fs::write(directory().join("FFFF-FFFF.json"), sample().to_string()).unwrap();
        fs::write(directory().join("broken.tmp"), b"not committed").unwrap();
        return;
    }
    if phase == "refresh" {
        use std::os::windows::fs::OpenOptionsExt;
        let file = directory().join(filename(NEW).unwrap());
        let second = directory().join(filename(OTHER).unwrap());
        let bytes = fs::read(&file).unwrap();
        let stale = writeable(NEW);
        let before = native::revision();
        let saved = engine::snapshot();
        assert!(saved.local.contains_key(NEW) && saved.local.contains_key(OTHER));

        // A text editor's workspace or an in-progress write cannot evict an
        // unrelated locked profile or invalidate a perfectly good preview.
        let busy = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&second)
            .unwrap();
        fs::write(directory().join("not-a-rule.tmp"), b"working").unwrap();
        refresh_local().unwrap();
        assert!(engine::snapshot().local.contains_key(OTHER));
        assert_eq!(native::revision(), before);

        // Change a file in place (the directory modification time may stay
        // unchanged). Keep its last good route while a writer owns it.
        let mut edited: Value = serde_json::from_slice(&bytes).unwrap();
        edited["name"] = json!("New local sensor name");
        fs::write(&file, serde_json::to_vec(&edited).unwrap()).unwrap();
        let editing = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        refresh_local().unwrap();
        assert_eq!(native::revision(), before);
        assert!(engine::snapshot().local.contains_key(NEW));
        drop(editing);
        assert_eq!(installed(NEW)["name"], "New local sensor name");
        assert!(command("ruleEdit", stale).is_err());
        assert_ne!(native::revision(), before);
        assert!(engine::snapshot().local.contains_key(OTHER));
        drop(busy);
        // A formatting-only rewrite must not churn device schedules.
        let current = native::revision();
        fs::write(&file, serde_json::to_vec_pretty(&edited).unwrap()).unwrap();
        refresh_local().unwrap();
        assert_eq!(native::revision(), current);
        let pending = writeable(NEW);
        fs::write(&file, b"{").unwrap();
        refresh_local().unwrap();
        assert_eq!(native::revision(), current);
        assert!(engine::snapshot().local.contains_key(NEW));
        assert!(command("ruleDelete", pending).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{");

        // Removing a file really does remove the route; an unrelated
        // profile keeps its identity, and a direct read sees the re-add.
        let moved = file.with_extension("paused");
        fs::rename(&file, &moved).unwrap();
        refresh_local().unwrap();
        assert!(!engine::snapshot().local.contains_key(NEW));
        assert!(engine::snapshot().local.contains_key(OTHER));
        fs::write(&file, bytes).unwrap();
        assert_eq!(installed(NEW)["name"], "Local sensor");
        return;
    }
    if phase == "restart" {
        assert_eq!(engine::snapshot().local.len(), 2);
        assert_eq!(overview(NEW)["local"], true);
        assert_eq!(installed(NEW)["name"], "Local sensor");
        assert_eq!(overview(OTHER)["deleted"], true);
        command("ruleRestore", writeable(OTHER)).unwrap();
        assert!(!native::disabled(models::pair(OTHER).unwrap()));
        assert_eq!(
            models::lookup(0x7CA9, 0x11B5).unwrap().name,
            "Independent keyboard"
        );
        let (_, d) = engine::config(NEW).flows[0]
            .simulate(&[72, 19, 83, 1, 65, 0, 0, 0])
            .unwrap();
        assert_eq!(d.percent, 65);
        let before = writeable(NEW);
        let mut official = sample();
        official["adapter"] = json!("Vendor");
        official["name"] = json!("Supplied sensor");
        let mut doc: Value = serde_json::from_slice(bundled()).unwrap();
        doc["rules"].as_array_mut().unwrap().push(official);
        // A subsequent signed catalog can add an audio model to the active
        // editor and assistant index while a personal route stays in effect.
        let mut audio: Value = serde_json::from_str(include_str!(
            "../../../../../device-library/rules/beyerdynamic-miy.json"
        ))
        .unwrap();
        let id = "community-studio";
        let model = "example studio audio";
        audio["id"] = json!(id);
        let route = &mut audio["config"]["flows"][0];
        route["key"] = json!(id);
        route["system"]["names"] = json!([model]);
        route["system"]["audio"]["rank"] = json!(240);
        doc["rules"].as_array_mut().unwrap().push(audio);
        let mut pad: Value = serde_json::from_str(include_str!(
            "../../../../../device-library/rules/gamesir.json"
        ))
        .unwrap();
        let pad_id = "studio-pad";
        pad["id"] = json!(pad_id);
        let flow = &mut pad["config"]["flows"][0];
        flow["key"] = json!(pad_id);
        flow["fixedSteps"] = json!(true);
        let src = flow["system"].as_object_mut().unwrap();
        src.remove("product");
        src.remove("prefix");
        src.insert("names".into(), json!(["studio pad", "studio pad mini"]));
        doc["rules"].as_array_mut().unwrap().push(pad);
        let next = Prepared::parse(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let count = next.count();
        // A storage error after validation must leave all published
        // indexes, local bindings and previously issued edits untouched.
        let old = engine::snapshot();
        let rev = native::revision();
        assert_eq!(
            activate_library(&next, || Err("storage".to_owned())).unwrap_err(),
            "storage"
        );
        assert!(Arc::ptr_eq(&old, &engine::snapshot()));
        assert_eq!(native::revision(), rev);
        assert!(!crate::hid::system::active_windows_ids().contains(id));
        assert!(crate::hid::system::named_controller("studio pad").is_none());
        assert_eq!(before, writeable(NEW));
        assert_eq!(activate_library(&next, || Ok(())).unwrap(), count);
        assert!(command("ruleEdit", before).is_err());
        use crate::hid::system;
        assert!(system::active_windows_ids().contains(id));
        assert!(
            system::find_audio(|key, src| src
                .names
                .iter()
                .any(|n| n == model)
                .then(|| key.clone()))
            .is_some_and(|key| key == id)
        );
        let added = installed(id);
        assert_eq!(added["config"]["flows"][0]["system"]["names"][0], model);
        assert_eq!(proposed(id, &added)["identical"], true);
        assert!(system::active_windows_ids().contains(pad_id));
        for name in ["studio pad", "studio pad mini"] {
            assert_eq!(system::named_controller(name).as_deref(), Some(pad_id));
        }
        assert!(system::named_controller("studio pad xl").is_none());
        let pad = installed(pad_id);
        assert_eq!(proposed(pad_id, &pad)["identical"], true);
        assert_eq!(system::query(pad_id, 0).unwrap().0, [1, 1]);
        let mut frame = [0; 20];
        frame[0] = 0xc9;
        frame[19] = 67;
        assert_eq!(system::decode(pad_id, &frame).unwrap().percent, 67);
        command("ruleDelete", writeable(pad_id)).unwrap();
        assert!(system::named_controller("studio pad").is_none());
        command("ruleRestore", writeable(pad_id)).unwrap();
        assert_eq!(
            system::named_controller("studio pad").as_deref(),
            Some(pad_id)
        );
        assert_eq!(overview(NEW)["alsoSupplied"], true);
        assert_eq!(installed(NEW)["name"], "Local sensor");
        // An external replacement with a preserved timestamp and length
        // must not be moved out of the way using a stale preview.
        let reverting = writeable(NEW);
        let path = directory().join(filename(NEW).unwrap());
        let old = fs::read_to_string(&path).unwrap();
        let previous = fs::metadata(&path).unwrap().modified().unwrap();
        let external = old.replace("Desk sensor", "Test sensor");
        assert_ne!(old, external);
        assert_eq!(old.len(), external.len());
        fs::write(&path, &external).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(previous)
            .unwrap();
        assert!(command("ruleUseLibrary", reverting).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), external);
        fs::write(&path, old).unwrap();
        refresh_local().unwrap();
        command("ruleUseLibrary", writeable(NEW)).unwrap();
        assert_eq!(installed(NEW)["name"], "Supplied sensor");
        assert_eq!(
            engine::config(NEW).flows[0]
                .simulate(&[72, 19, 83, 1, 65, 0, 0, 0])
                .unwrap()
                .1
                .percent,
            83
        );
        assert_eq!(overview(NEW)["local"], Value::Null);
        assert!(engine::snapshot().local.contains_key(OTHER));
    } else if phase == "supplied" {
        assert_eq!(engine::snapshot().local.len(), 1);
        assert!(!engine::snapshot().local.contains_key(NEW));
        assert_eq!(installed(OTHER)["name"], "Independent keyboard");
        command("ruleReset", writeable(OTHER)).unwrap();
        assert_eq!(overview(OTHER)["edited"], Value::Null);
        let mut file = scheduled();
        file["poll"]["length"] = json!(8);
        assert!(
            command(
                "rulePreview",
                json!({"rule":STREAM,"json":file.to_string()})
            )
            .is_err()
        );
        let plan = proposed(STREAM, &scheduled());
        let locked = writer().unwrap();
        assert!(command("ruleInstall", save(&plan)).is_err());
        drop(locked);
        command("ruleInstall", save(&plan)).unwrap();
        let pair = models::pair(STREAM).unwrap();
        let guard = profile_policy::pause(pair).unwrap().unwrap();
        assert!(!profile_policy::excluded(models::pair(OTHER).unwrap()));
        let mut file = sample();
        file["id"] = json!("CCCC:BBBB");
        file["config"]["flows"][0]["key"] = json!("hid:CCCC:BBBB");
        command("ruleInstall", save(&proposed("CCCC:BBBB", &file))).unwrap();
        assert!(profile_policy::pause(pair).is_err());
        drop(guard);
        assert!(profile_policy::pause(pair).unwrap().is_some());
        assert!(
            fs::read_dir(directory())
                .unwrap()
                .flatten()
                .any(|entry| entry.path().extension().is_some_and(|e| e == "bad"))
        );
    } else if phase == "routes" {
        let pair = models::pair(STREAM).unwrap();
        let input = profile_policy::shared(pair).unwrap();
        assert_eq!(input.spec.identity, "local-schedule:DA3C:E110:sensor:stub:");
        let key = format!("{}aabbccdd", input.spec.identity);
        assert!(crate::hid::scheduled_key(&key));
        assert!(!crate::hid::scheduled_key("sensor:stub:aabbccdd"));
        assert_eq!(native::device_key(pair, &key), key);
        assert!(!profile_policy::excluded(models::pair(OTHER).unwrap()));
        let mut incoming = sample();
        incoming["id"] = json!(STREAM);
        incoming["config"]["flows"][0]["key"] = json!("hid:DA3C:E110");
        let mut imported = proposed(STREAM, &incoming);
        assert_eq!(imported["replaceRoute"], true);
        assert_eq!(
            imported["current"]["source"]["poll"]["identity"],
            "sensor:stub:"
        );
        imported["imported"]["icon"] = json!("keyboard");
        let mut data = save(&imported);
        assert!(command("ruleInstall", data.clone()).is_err());
        data["replaceRoute"] = json!(true);
        command("ruleInstall", data).unwrap();
        assert!(profile_policy::shared(pair).is_none());
        assert_eq!(installed(STREAM)["icon"], "keyboard");
        command("ruleDelete", writeable(STREAM)).unwrap();
        command("ruleRestore", writeable(STREAM)).unwrap();
        assert_eq!(installed(STREAM)["icon"], "keyboard");
        let mut update = writeable(STREAM);
        update["file"]["icon"] = Value::Null;
        command("ruleEdit", update).unwrap();
        assert!(installed(STREAM)["icon"].is_null());
        // The same hardware number can switch between a preinstalled
        // binding and a standalone flow, preserving both native and local edits.
        let known = "342D:E479";
        let base = installed(known);
        incoming["id"] = json!(known);
        incoming["config"]["flows"][0]["key"] = json!("hid:342D:E479");
        let plan = proposed(known, &incoming);
        assert_eq!(plan["replaceRoute"], true);
        let mut install = save(&plan);
        install["replaceRoute"] = json!(true);
        command("ruleInstall", install).unwrap();
        assert!(models::lookup(0x342D, 0xE479).is_none());
        assert_eq!(overview(known)["alsoSupplied"], true);
        command("ruleDelete", writeable(known)).unwrap();
        command("ruleUseLibrary", writeable(known)).unwrap();
        assert_eq!(installed(known), base);
        let mut install = save(&proposed(known, &incoming));
        install["replaceRoute"] = json!(true);
        command("ruleInstall", install).unwrap();
        assert!(!native::disabled((0x342D, 0xE479)));
    } else if phase == "routes-restart" {
        assert!(profile_policy::shared(models::pair(STREAM).unwrap()).is_none());
        assert!(installed(STREAM)["icon"].is_null());
        command("ruleReset", writeable(STREAM)).unwrap();
        assert_eq!(installed(STREAM)["icon"], "keyboard");
        assert_eq!(installed("342D:E479")["name"], "Desk sensor");
        assert_eq!(installed("CCCC:BBBB")["name"], "Desk sensor");
        let pair = models::pair(STREAM).unwrap();
        for key in ["shared-model", "custom:aa", "hid:1234:1234", "lark:a2:1"] {
            let make = |id| {
                Device {
                    key: key.into(),
                    ..Default::default()
                }
                .with_product(id)
            };
            let a = make(pair);
            let b = make((0xCCCC, 0xBBBB));
            assert_ne!(a.key, b.key);
            assert_eq!(native::device_key(pair, key), a.key);
            assert_eq!(native::device_key(pair, &a.key), a.key);
            assert_eq!(make((0x35BB, 0xA226)).key, key);
            assert!(!crate::hid::scheduled_key(&a.key));
            assert!(!a.key.starts_with("custom:"));
        }
        assert_eq!(native::device_key(pair, "hid:DA3C:E110"), "hid:DA3C:E110");
        // Two unregistered products copied from the same stream template
        // must not publish either other's reports or share the template's key.
        let mut file = installed("3554:FB56");
        let source = file["config"]["wireless"]["routes"][0]["key"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut keys = std::collections::HashSet::from([source.clone()]);
        for id in ["DA3C:E111", "DA3C:E112"] {
            file["id"] = json!(id);
            let plan = proposed(id, &file);
            command("ruleInstall", save(&plan)).unwrap();
            let pair = models::pair(id).unwrap();
            let route = engine::config(id).wireless.unwrap().routes.remove(0);
            assert!(route.stream.is_some());
            let listener = route.device_key(pair, pair);
            let inventory = Device {
                key: source.clone(),
                ..Default::default()
            }
            .with_product(pair);
            assert_eq!(listener, inventory.key);
            assert!(keys.insert(listener));
        }
    } else {
        let pair = (0x1234, 0xABCD);
        let id = engine::key(pair);
        if phase == "personal" {
            let mut incoming = sample();
            incoming["id"] = json!(id);
            incoming["config"]["flows"][0]["key"] = json!(format!("hid:{id}"));
            let plan = proposed(&id, &incoming);
            assert_eq!(plan["personal"], true);
            command("ruleInstall", save(&plan)).unwrap();
        }
        let records = command("list", json!({})).unwrap();
        let r = &records[0];
        assert_eq!(r["id"], "aa");
        assert_eq!(r["enabled"], true);
        let profile: Profile = serde_json::from_value(r["profile"].clone()).unwrap();
        assert_eq!(profile.layout().library_rule.as_ref(), Some(&id));
        assert_eq!(profile.layout().usage_page, 0xff00);
        assert_eq!(profile.layout().usage, 1);
        assert_eq!(profile.decode("aa", &[1, 170, 63, 0]).unwrap().percent, 63);
        assert!(crate::hid::custom::replaced(pair));
        assert_eq!(overview(&id)["personal"], true);
        if phase == "ownership" {
            command(
                "toggle",
                json!({"id":"aa","enabled":false,"original":r["profile"]}),
            )
            .unwrap();
            assert!(!crate::hid::custom::replaced(pair));
            assert_eq!(overview(&id)["personal"], false);
            assert_eq!(installed(&id)["config"]["flows"][0]["page"], 0xff10);
        }
    }
}
