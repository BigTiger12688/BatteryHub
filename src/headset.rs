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

fn installed() -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os("BATTERYHUB_HEADSETCONTROL")?);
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
    let connected = matches!(status, "BATTERY_CHARGING" | "BATTERY_AVAILABLE");
    let level = battery["level"].as_i64().filter(|p| (0..=100).contains(p));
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

fn parse(data: &[u8]) -> Vec<Device> {
    let Some(start) = data.iter().position(|&b| b == b'{') else {
        return vec![];
    };
    let mut json = serde_json::Deserializer::from_slice(&data[start..]).into_iter::<Value>();
    let Some(Ok(root)) = json.next() else {
        return vec![];
    };
    root["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_row)
        .collect()
}

fn merge(devices: &mut Vec<Device>, found: Vec<Device>) {
    for headset in found {
        let Some(id) = headset.key.strip_prefix("hsc:") else {
            continue;
        };
        let duplicate = devices.iter().any(|d| {
            d.key == headset.key
                || (d.kind == "headset"
                    && d.live()
                    && (d.name.eq_ignore_ascii_case(&headset.name)
                        || d.key.to_ascii_lowercase().contains(id)))
        });
        if !duplicate {
            devices.push(headset);
        }
    }
}

pub fn append(devices: &mut Vec<Device>) {
    let Some(exe) = installed() else { return };
    let Ok(_guard) = RUN.lock() else { return };
    if let Ok(bytes) = read_battery(&exe) {
        merge(devices, parse(&bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
