//! Exercise the same GUI-subsystem binary that goes in the portable ZIP.
use std::process::Command;

fn run(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_BatteryHub"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
#[test]
fn demo_preserves_split_cells_and_capacities() {
    let out = run(&["--demo", "--json"]);
    let devices: Vec<batteryhub::Device> = serde_json::from_str(&out).unwrap();
    assert_eq!(devices.len(), 4);
    assert_eq!(devices[0].health(), Some(94));
    assert_eq!(
        devices[1]
            .batteries
            .iter()
            .map(|b| b.percent)
            .collect::<Vec<_>>(),
        [58, 69, 94]
    );
    assert!(devices[1].batteries[0].charging);
    assert!(!devices[1].batteries[2].charging);
    assert_eq!(devices[1].health(), None);
}

#[test]
fn version_and_status_bar_are_script_friendly() {
    assert_eq!(
        run(&["--version"]).trim(),
        concat!("BatteryHub ", env!("CARGO_PKG_VERSION"))
    );
    let text = run(&["--demo", "--text"]);
    assert_eq!(text.lines().count(), 1);
    for level in ["86%", "58%", "18%", "100%"] {
        assert!(text.contains(level));
    }
    let list = run(&["--demo", "--list"]);
    assert!(list.contains("Studio Wireless") && list.contains("DualSense"));
}
