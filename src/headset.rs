//! Optional HeadsetControl adapter. No PATH search and no shell. Only a user-
//! specified local HeadsetControl executable can receive a command.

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
static LAST: Mutex<Option<(PathBuf, Vec<Headset>)>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub setting: &'static str,
    pub value: i32,
}

#[derive(Debug)]
struct Headset {
    device: Device,
    id: String,
    choices: Vec<Choice>,
}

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

fn run(path: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut child = Command::new(path)
        .args(args)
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

fn capabilities(row: &Value) -> Vec<Choice> {
    let mut choices = Vec::new();
    let Some(caps) = row["capabilities"].as_array() else {
        return choices;
    };
    for (cap, setting, values) in [
        ("CAP_LIGHTS", "lights", &[0, 1][..]),
        ("CAP_SIDETONE", "sidetone", &[0, 32, 64, 128]),
        ("CAP_INACTIVE_TIME", "inactive", &[0, 10, 30, 60, 90]),
        ("CAP_VOICE_PROMPTS", "voice", &[0, 1]),
    ] {
        if caps.iter().any(|c| c == cap) {
            choices.extend(values.iter().map(|&value| Choice { setting, value }));
        }
    }
    if caps.iter().any(|c| c == "CAP_EQUALIZER_PRESET") {
        let named = row["equalizer_presets"]
            .as_object()
            .map_or(0, |v| v.len() as u64);
        let count = row["equalizer_presets_count"]
            .as_u64()
            .unwrap_or(0)
            .max(named)
            .min(16);
        choices.extend((0..count as i32).map(|value| Choice {
            setting: "eq",
            value,
        }));
    }
    choices
}

fn parse_row(row: &Value) -> Option<Headset> {
    let vid = usb_id(&row["id_vendor"])?;
    let pid = usb_id(&row["id_product"])?;
    let id = format!("{vid:04x}:{pid:04x}");
    let battery = &row["battery"];
    let status = battery["status"].as_str()?;
    let connected = matches!(status, "BATTERY_CHARGING" | "BATTERY_AVAILABLE");
    let level = battery["level"].as_i64().filter(|p| (0..=100).contains(p));
    let name = row["device"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .unwrap_or("Headset");
    Some(Headset {
        device: Device {
            key: format!("hsc:{id}"),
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
        },
        id,
        choices: capabilities(row),
    })
}

fn parse(data: &[u8]) -> Vec<Headset> {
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

/// Called on the poll worker. No headset settings can be changed by a poll.
pub fn append(devices: &mut Vec<Device>) {
    let Some(exe) = installed() else { return };
    let Ok(_guard) = RUN.lock() else { return };
    let found = run(&exe, POLL)
        .map(|bytes| parse(&bytes))
        .unwrap_or_default();
    for headset in &found {
        if !devices.iter().any(|d| {
            d.key == headset.device.key
                || (d.kind == "headset"
                    && d.live()
                    && (d.name.eq_ignore_ascii_case(&headset.device.name)
                        || d.key.to_ascii_lowercase().contains(&headset.id)))
        }) {
            devices.push(headset.device.clone());
        }
    }
    if let Ok(mut last) = LAST.lock() {
        *last = Some((exe, found));
    }
}

// A VID:PID alone cannot safely distinguish two identical receivers.
fn unique<'a>(headsets: &'a [Headset], key: &str) -> Option<&'a Headset> {
    let mut matches = headsets.iter().filter(|d| d.device.key == key);
    let first = matches.next()?;
    (first.device.connected && matches.next().is_none()).then_some(first)
}

/// Only expose supported options from a successful poll. Never start a helper
/// from a menu-rendering callback.
pub fn choices(key: &str) -> Vec<Choice> {
    LAST.lock()
        .ok()
        .and_then(|cache| {
            let (_, headsets) = cache.as_ref()?;
            Some(unique(headsets, key)?.choices.clone())
        })
        .unwrap_or_default()
}

fn command(headset: &Headset, setting: &str, value: i32) -> Option<[String; 4]> {
    if !headset
        .choices
        .iter()
        .any(|c| c.setting == setting && c.value == value)
    {
        return None;
    }
    let flag = match setting {
        "lights" => "-l",
        "sidetone" => "-s",
        "inactive" => "-i",
        "voice" => "-v",
        "eq" => "-p",
        _ => return None,
    };
    Some([
        "-d".into(),
        headset.id.clone(),
        flag.into(),
        value.to_string(),
    ])
}

/// Only for an explicit user action. Re-check that the same trusted executable
/// and exactly one matching headset still offer the selected setting.
pub fn apply(key: &str, setting: &str, value: i32) -> Result<(), String> {
    let exe = installed().ok_or("Set BATTERYHUB_HEADSETCONTROL to a trusted headsetcontrol.exe")?;
    let _guard = RUN.lock().map_err(|_| "HeadsetControl busy")?;
    let expected = {
        let cache = LAST.lock().map_err(|_| "HeadsetControl unavailable")?;
        let (previous, entries) = cache.as_ref().ok_or("Refresh devices first")?;
        if previous != &exe {
            return Err("HeadsetControl path changed".into());
        }
        command(
            unique(entries, key).ok_or("Headset unavailable")?,
            setting,
            value,
        )
        .ok_or("Unsupported headset choice")?
    };
    let entries = parse(&run(&exe, POLL)?);
    let current = unique(&entries, key).and_then(|h| command(h, setting, value));
    if current.as_ref() != Some(&expected) {
        return Err("Headset or capability changed".into());
    }
    run(&exe, &expected.each_ref().map(String::as_str)).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = br#"diagnostic prefix
        {"devices":[
            {"device":"Demo","id_vendor":"0x1B1C","id_product":"0A6B",
             "battery":{"status":"BATTERY_CHARGING","level":82},
             "capabilities":["CAP_LIGHTS","CAP_EQUALIZER_PRESET","CAP_SIDETONE"],
             "equalizer_presets_count":500},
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
    fn readings_and_permissions_are_validated() {
        let found = parse(FIXTURE);
        assert_eq!(found.len(), 2);
        let h = unique(&found, "hsc:1b1c:0a6b").unwrap();
        assert!(h.device.charging && h.device.live());
        assert_eq!(h.device.percent, 82);
        assert_eq!(
            command(h, "lights", 1).unwrap(),
            ["-d", "1b1c:0a6b", "-l", "1"]
        );
        assert!(command(h, "eq", 15).is_some());
        for (name, value) in [
            ("sidetone", 31),
            ("lights", 2),
            ("voice", 1),
            ("eq", 16),
            ("-s", 0),
        ] {
            assert!(command(h, name, value).is_none());
        }
        assert!(!found[1].device.connected);
        assert_eq!(found[1].device.percent, -1);
        assert!(parse(b"{broken").is_empty());
    }

    #[test]
    fn identical_receivers_cannot_be_targeted() {
        let mut entries = parse(FIXTURE);
        entries.extend(parse(FIXTURE));
        assert!(unique(&entries, "hsc:1b1c:0a6b").is_none());
    }
}
