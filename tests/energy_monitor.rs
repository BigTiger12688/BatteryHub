//! Run the monitor and the local assistant in separate processes under a
//! disposable data directory. Neither test touches the user's history.
use batteryhub::{
    Device, energy,
    monitor::{Feed, Monitor},
    screen,
};
use serde_json::Value;
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};
fn run(hardware: bool) {
    let dir = std::env::temp_dir().join(format!(
        "batteryhub-comms-{}-{hardware}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "isolated_worker", "--ignored", "--nocapture"])
        .env("LOCALAPPDATA", &dir)
        .env("BATTERYHUB_TEST_METER_DIR", &dir)
        .env("BATTERYHUB_TEST_HARDWARE", if hardware { "1" } else { "0" })
        .status();
    fs::remove_dir_all(&dir).unwrap();
    assert!(result.unwrap().success());
}
#[test]
fn counters_survive_restart_and_clear_with_history() {
    run(false)
}
#[test]
#[ignore = "Requires a physical Windows HID device with an active profile"]
fn hardware_monitor_to_local_client() {
    run(true)
}
#[test]
#[ignore = "Run by the parent integration test in isolation"]
fn isolated_worker() {
    let Some(root) = std::env::var_os("BATTERYHUB_TEST_METER_DIR") else {
        return;
    };
    assert_eq!(Some(root.clone()), std::env::var_os("LOCALAPPDATA"));
    assert!(std::path::Path::new(&root).starts_with(std::env::temp_dir()));
    let mut monitor = Monitor::open(false);
    monitor.settings.record = true;
    monitor.settings.configure_drivers();
    energy::start(true);
    // Drive only the isolated process gate. Never change the user's desktop.
    let hardware = std::env::var("BATTERYHUB_TEST_HARDWARE").unwrap() == "1";
    screen::set(screen::START, screen::START);
    screen::set(screen::LOCK, screen::LOCK);
    screen::set(screen::START, 0);
    screen::set(screen::OFF, screen::OFF);
    screen::set(screen::LOCK, 0);
    assert!(screen::paused());
    if !hardware {
        screen::paused_cycle("opaque-local-path");
        energy::observe("opaque-local-path", energy::Event::Failed);
    }
    screen::set(screen::OFF, 0);
    assert!(!screen::paused());
    let readings = if hardware {
        batteryhub::hid::scan()
    } else {
        let key = "opaque-local-path";
        energy::observe(key, energy::Event::Query);
        vec![Device {
            key: key.into(),
            percent: 80,
            connected: true,
            name: "private-alias".into(),
            ..Default::default()
        }]
    };
    monitor.receive(Feed::Standard, readings, chrono::Utc::now().timestamp());
    monitor.persist(true);
    assert!(monitor.error.is_none(), "{:?}", monitor.error);
    let active = monitor
        .devices
        .iter()
        .filter_map(|d| energy::report(&d.key))
        .map(|r| r["active"].as_u64().unwrap())
        .sum::<u64>();
    assert!(active > 0);
    monitor.close();
    let mut child = Command::new(env!("CARGO_BIN_EXE_BatteryHub"))
        .args([
            "assist",
            "monitorPolicy",
            "local:system",
            "--stdin",
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"diagnostics":true}"#)
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["hardwareRead"], false);
    let diagnostics = &report["diagnostics"];
    let rows = diagnostics["devices"].as_array().unwrap();
    let total = rows
        .iter()
        .map(|r| r["active"].as_u64().unwrap())
        .sum::<u64>();
    assert!(total >= active);
    if !hardware {
        assert_eq!(rows[0]["screen"]["lastReason"], "displayOff");
        assert_eq!(rows[0]["screen"]["pausedCycles"], 1);
        assert!(rows[0]["screen"]["firstLiveMs"].is_u64());
        assert_eq!(rows[0]["failed"], 0);
    }
    println!("visible queries={active}, checkpoint queries={total}, client hardwareRead=false");
    for s in ["opaque-local-path", "private-alias"] {
        assert!(!diagnostics.to_string().contains(s));
    }
    let mut m = Monitor::open(false);
    m.clear(None);
    assert!(energy::all()["devices"].as_array().unwrap().is_empty());
    m.settings.record = false;
    m.persist(true);
    assert!(
        !batteryhub::monitor::data_dir()
            .join("communication.json")
            .exists()
    );
}
