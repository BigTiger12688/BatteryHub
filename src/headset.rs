//! Optional, read-only HeadsetControl battery adapter. Run only a user-specified
//! local executable with a fixed argument list, without a shell or PATH lookup.

use crate::Device;
use serde_json::Value;
use std::{
    env,
    io::Read,
    os::windows::process::CommandExt,
    path::{Component, Path, PathBuf, Prefix},
    process::{Command, Stdio},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const MAX_OUTPUT: usize = 1024 * 1024;
const POLL: &[&str] = &["-b", "-o", "json", "--timeout", "1500"];
static RUN: Mutex<()> = Mutex::new(());
fn local_exe(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if
            matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        && path
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("headsetcontrol.exe"))
}

fn installed(path: PathBuf) -> Option<PathBuf> {
    if !local_exe(&path) {
        return None;
    }
    let path = path.canonicalize().ok()?;
    (local_exe(&path) && path.is_file()).then_some(path)
}

fn read_battery(path: &Path) -> Result<Vec<u8>, String> {
    let mut child = Command::new(path)
        .args(POLL)
        .current_dir(path.parent().ok_or("Invalid HeadsetControl path")?)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Drain stdout concurrently so an oversized reply cannot fill the pipe
    // and deadlock the helper. Bound both the memory use and the wall time.
    let stdout = child.stdout.take().expect("piped stdout");
    let (tx, rx) = mpsc::channel();
    let reader = thread::Builder::new().spawn(move || {
        let mut data = Vec::new();
        let result = stdout.take(MAX_OUTPUT as u64 + 1).read_to_end(&mut data);
        let _ = tx.send(result.map(|_| data));
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if reader.is_ok() && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("HeadsetControl failed or timed out".into());
            }
        }
    };
    if !status.success() {
        return Err(format!("HeadsetControl: {status}"));
    }
    let data = rx
        .recv_timeout(Duration::from_millis(250))
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    if data.len() > MAX_OUTPUT {
        return Err("HeadsetControl output limit exceeded".into());
    }
    Ok(data)
}

fn usb_id(value: &Value) -> Option<u16> {
    let number = if let Some(id) = value.as_str() {
        let hex = id
            .strip_prefix("0x")
            .or_else(|| id.strip_prefix("0X"))
            .unwrap_or(id);
        if hex.len() > 4 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u16::from_str_radix(hex, 16).ok()?
    } else {
        u16::try_from(value.as_u64()?).ok()?
    };
    (number != 0).then_some(number)
}

fn parse_row(row: &Value) -> Option<Device> {
    let vid = usb_id(&row["id_vendor"])?;
    let pid = usb_id(&row["id_product"])?;
    let battery = &row["battery"];
    let status = battery["status"].as_str()?;
    let level = battery["level"].as_i64().filter(|p| (0..=100).contains(p));
    let connected = match status {
        "BATTERY_AVAILABLE" if level.is_some() => true,
        "BATTERY_CHARGING" => true,
        "BATTERY_UNAVAILABLE" => false,
        _ => return None,
    };
    let name = row["device"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .unwrap_or("Headset");
    Some(Device {
        key: format!("hsc:{vid:04x}:{pid:04x}"),
        kind: "headset".into(),
        name: name.chars().take(128).collect(),
        via: "HeadsetControl".into(),
        connected,
        charging: status == "BATTERY_CHARGING",
        percent: if connected {
            level.unwrap_or(-1) as i32
        } else {
            -1
        },
        ..Device::default()
    })
}

fn parse_inventory(data: &[u8]) -> Option<(Vec<Device>, bool)> {
    let start = data.iter().position(|&b| b == b'{')?;
    let root: Value = serde_json::from_slice(&data[start..]).ok()?;
    let rows = root["devices"].as_array()?;
    let found: Vec<_> = rows.iter().filter_map(parse_row).collect();
    let complete = found.len() == rows.len()
        && root
            .get("device_count")
            .is_none_or(|n| n.as_u64() == Some(rows.len() as u64));
    Some((found, complete))
}

fn merge(devices: &mut Vec<Device>, found: Vec<Device>) {
    // Resolve interfaces before checking native aliases. A nameless offline
    // interface must not revive a helper product already supplied by HID.
    let quality = |d: &Device| (d.live(), d.connected, d.charging);
    let mut helpers: Vec<Device> = Vec::new();
    for row in found {
        if let Some(old) = helpers.iter_mut().find(|d| d.key == row.key) {
            if quality(&row) > quality(old) {
                *old = row;
            }
        } else {
            helpers.push(row);
        }
    }
    for headset in helpers {
        let Some(id) = headset.key.strip_prefix("hsc:") else {
            continue;
        };
        if let Some(old) = devices.iter_mut().find(|d| d.key == headset.key) {
            if old.replayed
                || old.poll_deferred
                || (!old.live() && quality(&headset) > quality(old))
            {
                *old = headset;
            }
            continue;
        }
        let duplicate = devices.iter().any(|d| {
            // CLI fallback clones the previous row before ScanGauges sets
            // cached_at. That row is not evidence of a fresh native reading.
            if d.kind != "headset"
                || !d.live()
                || d.replayed
                || d.poll_deferred
                || d.key.starts_with("hsc:")
            {
                return false;
            }
            // Native keys may be opaque and product names are not unique.
            if let Some((vid, pid)) = d.usb_id {
                return id == format!("{vid:04x}:{pid:04x}");
            }
            d.name.eq_ignore_ascii_case(&headset.name)
                || d.key.to_ascii_lowercase().match_indices(id).any(|(i, _)| {
                    (i == 0 || d.key.as_bytes()[i - 1] == b':')
                        && matches!(d.key.as_bytes().get(i + id.len()), None | Some(b':'))
                })
        });
        if !duplicate {
            devices.push(headset);
        }
    }
}

pub fn append(devices: &mut Vec<Device>) {
    append_with_fallback(devices, Vec::new);
}

pub(crate) fn append_with_fallback(
    devices: &mut Vec<Device>,
    missing: impl FnOnce() -> Vec<Device>,
) {
    if let Some(snapshot) = inventory() {
        snapshot.append(devices, missing);
    }
}

pub(crate) struct Inventory(Option<Vec<u8>>);

impl Inventory {
    pub(crate) fn append(self, devices: &mut Vec<Device>, missing: impl FnOnce() -> Vec<Device>) {
        apply_inventory(devices, self.0.as_deref(), missing);
    }
}

// The optional external helper discovers and deduplicates all devices at
// once. It cannot safely be restricted to an individual hotplug event.
pub(crate) fn configured() -> bool {
    env::var_os("BATTERYHUB_HEADSETCONTROL").is_some()
}

pub(crate) fn inventory() -> Option<Inventory> {
    // An absent setting disables this source. A configured helper that
    // failed to run cannot tell us that any headset was removed.
    let path = env::var_os("BATTERYHUB_HEADSETCONTROL")?;
    let data = installed(PathBuf::from(path)).and_then(|exe| {
        let _guard = RUN.try_lock().ok()?;
        read_battery(&exe).ok()
    });
    Some(Inventory(data))
}

fn apply_inventory(
    devices: &mut Vec<Device>,
    data: Option<&[u8]>,
    missing: impl FnOnce() -> Vec<Device>,
) {
    let (found, complete) = data.and_then(parse_inventory).unwrap_or_default();
    if !complete {
        // An explicit offline row is as conclusive as a successful reading.
        // A malformed sibling cannot demote either one or another source.
        for old in missing() {
            if old.key.starts_with("hsc:")
                && !found.iter().chain(devices.iter()).any(|d| d.key == old.key)
            {
                devices.push(Device::unavailable(old.key));
            }
        }
    }
    merge(devices, found);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(data: &[u8]) -> Vec<Device> {
        parse_inventory(data).unwrap_or_default().0
    }

    const FIXTURE: &[u8] = br#"diagnostic prefix
        {"devices":[
            {"device":"Demo","id_vendor":"0x1B1C","id_product":"0A6B",
             "battery":{"status":"BATTERY_CHARGING","level":82}},
            {"id_vendor":"1234","id_product":"aaaa","battery":{"status":"BATTERY_UNAVAILABLE","level":35}},
            {"id_vendor":"0","id_product":"aaaa","battery":{"status":"BATTERY_AVAILABLE","level":100}}
        ]}"#;

    #[test]
    fn rejects_relative_scripts_and_network_paths() {
        for path in [
            r"headsetcontrol.exe",
            r"C:\headsetcontrol.cmd",
            r"\\server\share\headsetcontrol.exe",
        ] {
            assert!(!local_exe(Path::new(path)));
        }
        assert!(local_exe(Path::new(r"C:\Tools\HEADSETCONTROL.EXE")));
    }

    #[test]
    fn validates_battery_only_readings() {
        assert_eq!(POLL, ["-b", "-o", "json", "--timeout", "1500"]);
        let found = parse(FIXTURE);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].key, "hsc:1b1c:0a6b");
        assert!(found[0].charging && found[0].live());
        assert_eq!(found[0].percent, 82);
        assert!(!found[1].connected);
        assert_eq!(found[1].percent, -1);
        assert!(parse(b"{broken").is_empty());
    }

    #[test]
    fn headset_helper_failure_retires_the_gauge_until_the_next_valid_reply() {
        let mut monitor = crate::monitor::Monitor::default();
        let key = "hsc:1b1c:0a6b";
        let start = 1_790_000_000;
        monitor.accept(vec![parse(FIXTURE).remove(0)], start);
        for (i, data) in [
            None,
            Some(b"{broken".as_slice()),
            Some(br#"{"devices":null}"#.as_slice()),
            Some(br#"{"device_count":1,"devices":[]}"#.as_slice()),
            Some(br#"{"devices":[{"id_vendor":"1b1c","id_product":"0a6b","battery":{"status":"BATTERY_AVAILABLE","level":101}}]}"#.as_slice()),
        ].into_iter().enumerate() {
            let mut rows = Vec::new();
            apply_inventory(&mut rows, data, || vec![Device::deferred(key.into())]);
            assert_eq!(rows.len(), 1);
            assert!(rows[0].replayed && rows[0].poll_deferred);
            assert!(monitor.accept(rows, start + 60 * (i as i64 + 1)).is_empty());
            let d = &monitor.devices[0];
            assert!(d.connected && !d.live() && !d.charging);
            assert_eq!((d.percent, d.cached_at), (82, Some(start)));
            assert_eq!(monitor.minimum(), None);
        }
        let mut rows = Vec::new();
        apply_inventory(&mut rows, Some(br#"{"devices":[{"id_vendor":"1b1c","id_product":"0a6b","battery":{"status":"BATTERY_AVAILABLE","level":74}}]}"#), || unreachable!());
        monitor.accept(rows, start + 360);
        assert_eq!(monitor.minimum(), Some(74));
        assert!(monitor.devices[0].live());
    }

    #[test]
    fn incomplete_headset_inventory_preserves_valid_and_explicit_offline_rows() {
        let mut rows = Vec::new();
        apply_inventory(&mut rows, Some(FIXTURE), || {
            [
                "hsc:1b1c:0a6b",
                "hsc:1234:aaaa",
                "hsc:0123:abcd",
                "bt:unrelated",
                "hsc:0123:abcd",
            ]
            .map(|key| Device::deferred(key.into()))
            .into()
        });
        assert_eq!(rows.len(), 3);
        let row = |key: &str| rows.iter().find(|d| d.key == key).unwrap();
        assert!(row("hsc:1b1c:0a6b").live());
        let offline = row("hsc:1234:aaaa");
        assert!(!offline.connected && !offline.replayed);
        assert!(row("hsc:0123:abcd").poll_deferred);
    }

    #[test]
    fn successful_empty_headset_inventory_can_confirm_disconnection() {
        let mut monitor = crate::monitor::Monitor::default();
        let start = 1_790_000_000;
        monitor.accept(vec![parse(FIXTURE).remove(0)], start);
        for offset in [5, 10] {
            let mut rows = Vec::new();
            apply_inventory(&mut rows, Some(br#"{"devices":[]}"#), || unreachable!());
            assert!(rows.is_empty());
            monitor.accept(rows, start + offset);
        }
        assert!(!monitor.devices[0].connected);
        assert_eq!(monitor.minimum(), None);
    }

    #[test]
    fn live_headset_wins_over_unavailable_and_charging_only_duplicates() {
        let live = parse(FIXTURE).remove(0);
        for (connected, charging) in [(false, false), (true, false), (true, true)] {
            let mut other = live.clone();
            other.percent = -1;
            other.connected = connected;
            other.charging = charging;
            for input in [
                vec![other.clone(), live.clone()],
                vec![live.clone(), other.clone()],
            ] {
                let mut devices = Vec::new();
                merge(&mut devices, input);
                assert_eq!(devices.len(), 1);
                assert_eq!(devices[0].percent, 82);
                assert!(devices[0].live() && devices[0].charging);
            }
        }
    }

    #[test]
    fn unnamed_headsets_with_distinct_product_ids_survive_in_either_order() {
        let found = parse(br#"{"devices":[
            {"id_vendor":"1111","id_product":"1234","battery":{"status":"BATTERY_AVAILABLE","level":8}},
            {"id_vendor":"1111","id_product":"1235","battery":{"status":"BATTERY_AVAILABLE","level":72}}
        ]}"#);
        for input in [found.clone(), found.into_iter().rev().collect()] {
            let mut devices = Vec::new();
            merge(&mut devices, input);
            devices.sort_by_key(|d| d.percent);
            assert_eq!(devices.len(), 2);
            assert_eq!(devices[0].key, "hsc:1111:1234");
            assert_eq!(devices[1].key, "hsc:1111:1235");
        }
    }

    #[test]
    fn native_headset_product_matches_only_complete_usb_fields() {
        for (key, count) in [
            ("usb:1B1C:0A6B:unit", 1),
            ("usb:21b1c:0a6b", 2),
            ("usb:1b1c:0a6ba", 2),
        ] {
            let mut devices = vec![Device {
                key: key.into(),
                kind: "headset".into(),
                percent: 52,
                ..Default::default()
            }];
            merge(&mut devices, vec![parse(FIXTURE).remove(0)]);
            assert_eq!(devices.len(), count, "{key}");
            assert_eq!(devices[0].percent, 52);
        }
    }

    #[test]
    fn preserves_native_readings_and_skips_duplicates() {
        let mut devices = vec![Device {
            key: "usb:1b1c:0a6b".into(),
            kind: "headset".into(),
            percent: 20,
            ..Default::default()
        }];
        merge(&mut devices, parse(FIXTURE));
        merge(&mut devices, parse(FIXTURE));
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].percent, 20);
        assert_eq!(devices[1].key, "hsc:1234:aaaa");
    }

    #[test]
    fn helper_and_native_renamed_rows_share_the_same_physical_product() {
        let mut rows = vec![Device {
            key: "native:custom-name".into(),
            name: "Studio".into(),
            kind: "headset".into(),
            usb_id: Some((0x1b1c, 0x0a6b)),
            percent: 54,
            ..Default::default()
        }];
        merge(&mut rows, vec![parse(FIXTURE).remove(0)]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].percent, 54);
    }

    #[test]
    fn identical_headset_names_do_not_override_different_known_usb_products() {
        let mut rows = vec![Device {
            key: "native:opaque".into(),
            name: "Demo".into(),
            kind: "headset".into(),
            usb_id: Some((0x1b1c, 0x0a6c)),
            percent: 16,
            ..Default::default()
        }];
        merge(&mut rows, vec![parse(FIXTURE).remove(0)]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].percent, 82);
    }

    #[test]
    fn multiple_helper_interfaces_cannot_resurrect_a_native_alias() {
        let live = parse(FIXTURE).remove(0);
        let offline = Device {
            name: "Headset".into(),
            percent: -1,
            connected: false,
            charging: false,
            ..live.clone()
        };
        for helpers in [
            vec![offline.clone(), live.clone()],
            vec![live.clone(), offline.clone()],
        ] {
            let mut rows = vec![Device {
                key: "native:legacy".into(),
                name: live.name.clone(),
                kind: "headset".into(),
                percent: 73,
                ..Default::default()
            }];
            merge(&mut rows, helpers);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].percent, 73);
        }
    }

    #[test]
    fn charging_only_headset_preserves_link_without_fabricating_a_gauge() {
        for p in [
            serde_json::Value::Null,
            serde_json::json!(-1),
            serde_json::json!(255),
        ] {
            let d = parse_row(&serde_json::json!({"id_vendor":1234,"id_product":4321,"battery":{"status":"BATTERY_CHARGING","level":p}})).unwrap();
            assert!(d.connected && d.charging && !d.live());
            assert_eq!(d.percent, -1);
        }
    }

    #[test]
    fn watch_hid_failure_never_hides_a_current_helper_reading() {
        let start = 1_791_000_000;
        for (key, name, usb_id, source) in [
            (
                "opaque",
                "Renamed",
                Some((0x1b1c, 0x0a6b)),
                crate::InventorySource::Hid,
            ),
            (
                "usb:1b1c:0a6b",
                "Renamed",
                None,
                crate::InventorySource::Windows,
            ),
            ("bt:demo", "Demo", None, crate::InventorySource::Windows),
        ] {
            let mut watch = crate::monitor::ScanGauges::default();
            let mut tracker = Default::default();
            let mut native = Device {
                key: key.into(),
                name: name.into(),
                usb_id,
                kind: "headset".into(),
                percent: 3,
                ..Default::default()
            };
            watch.apply(std::slice::from_mut(&mut native), start, &mut tracker);
            let mut rows = watch.deferred_inventory(source);
            assert!(rows[0].replayed && rows[0].poll_deferred && rows[0].cached_at.is_none());
            merge(&mut rows, vec![parse(FIXTURE).remove(0)]);
            watch.apply(&mut rows, start + 60, &mut tracker);
            assert_eq!(rows.len(), 2, "{key}");
            assert_eq!(rows[0].cached_at, Some(start));
            assert!(!rows[0].live() && rows[1].live());
            assert_eq!(rows[1].percent, 82);
            let mut recovered = vec![native];
            merge(&mut recovered, vec![parse(FIXTURE).remove(0)]);
            assert_eq!(recovered.len(), 1);
            assert_eq!(recovered[0].key, key);
        }
    }

    #[test]
    fn current_helper_reply_beats_same_key_replay_including_explicit_offline() {
        for reply in parse(FIXTURE) {
            let mut rows = vec![Device {
                percent: 8,
                connected: true,
                replayed: true,
                poll_deferred: true,
                ..reply.clone()
            }];
            merge(&mut rows, vec![reply.clone()]);
            assert_eq!(rows, [reply]);
        }
    }
}
