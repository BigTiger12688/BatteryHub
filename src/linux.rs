//! Linux CLI sources in priority order: device-scoped kernel power supplies,
//! UPower peripherals and connected BlueZ Battery1 devices. D-Bus is optional.
use crate::Device;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

fn read(path: &Path, name: &str) -> String {
    fs::read_to_string(path.join(name))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn guess(name: &str) -> &'static str {
    let name = name.to_lowercase();
    for (kind, names) in [
        ("mouse", &["mouse", "trackball", "鼠标"][..]),
        ("keyboard", &["keyboard", "keychron", "键盘"]),
        (
            "headset",
            &["headset", "headphone", "earbuds", "airpods", "耳机"],
        ),
        (
            "gamepad",
            &["gamepad", "controller", "xbox", "dualsense", "手柄"],
        ),
        ("phone", &["phone", "手机"]),
        ("speaker", &["speaker", "音箱"]),
    ] {
        if names.iter().any(|word| name.contains(word)) {
            return kind;
        }
    }
    "other"
}

fn address(text: &str) -> Option<String> {
    // Match both Bluetooth MACs in sysfs and /org/bluez/hci0/dev_AA_BB_...
    let bytes = text.as_bytes();
    if bytes.len() == 12 && bytes.iter().all(u8::is_ascii_hexdigit) {
        return Some(text.to_ascii_lowercase());
    }
    bytes.windows(17).find_map(|chunk| {
        let separator = chunk[2];
        if !matches!(separator, b':' | b'-' | b'_')
            || !chunk.iter().enumerate().all(|(i, &b)| {
                if i % 3 == 2 {
                    b == separator
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            return None;
        }
        Some(
            chunk
                .iter()
                .filter(|&&b| b != separator)
                .map(|b| b.to_ascii_lowercase() as char)
                .collect(),
        )
    })
}

fn key(ids: &[&str]) -> String {
    // Keep hardware addresses, serial numbers and bus paths out of diagnostics.
    let identity = ids.iter().find_map(|s| address(s)).unwrap_or_else(|| {
        ids.iter()
            .find(|s| !s.is_empty())
            .copied()
            .unwrap_or_default()
            .to_lowercase()
    });
    let hash = identity.bytes().fold(0xcbf29ce484222325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("linux:{hash:016x}")
}

fn combine(vendor: &str, name: &str) -> String {
    let vendor = vendor.trim();
    let name = name.trim();
    if name.is_empty() {
        return vendor.to_owned();
    }
    if vendor.is_empty() || name.to_lowercase().starts_with(&vendor.to_lowercase()) {
        return name.to_owned();
    }
    format!("{vendor} {name}")
}

fn sysfs() -> Vec<Device> {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return vec![];
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let p = entry.path();
            let id = entry.file_name().to_string_lossy().to_string();
            let scope = read(&p, "scope");
            let peripheral = scope == "Device"
                || (scope.is_empty()
                    && ["hid-", "hidpp_", "ps-controller-", "sony_controller_"]
                        .iter()
                        .any(|s| id.starts_with(s)));
            if read(&p, "type") != "Battery"
                || !peripheral
                || read(&p, "present") == "0"
                || read(&p, "online") == "0"
            {
                return None;
            }
            let percent = read(&p, "capacity")
                .parse()
                .ok()
                .filter(|p| (0..=100).contains(p))
                .unwrap_or(-1);
            let level = if percent < 0 {
                read(&p, "capacity_level")
            } else {
                String::new()
            };
            if percent < 0 && (level.is_empty() || level == "Unknown") {
                return None;
            }
            let event = read(&p, "device/uevent");
            let field = |key: &str| {
                event
                    .lines()
                    .find_map(|line| line.strip_prefix(key))
                    .unwrap_or_default()
            };
            let mut name = combine(&read(&p, "manufacturer"), &read(&p, "model_name"));
            if name.is_empty() {
                name = read(&p, "device/name")
            }
            if name.is_empty() {
                name = field("HID_NAME=").to_owned()
            }
            if name.is_empty() {
                name = "Wireless device".into();
            }
            Some(Device {
                key: key(&[&id, field("HID_UNIQ="), &read(&p, "serial_number")]),
                kind: guess(&name).into(),
                name,
                via: "Linux power_supply".into(),
                percent,
                level,
                charging: matches!(read(&p, "status").as_str(), "Charging" | "Full"),
                millivolts: read(&p, "voltage_now").parse::<i32>().unwrap_or(0) / 1000,
                ..Default::default()
            })
        })
        .collect()
}

// Use the system bus client without a shell or auto-starting inactive daemons.
// On a minimal installation without busctl the kernel reader still works.
fn call(args: &[&str]) -> Option<Value> {
    let output = Command::new("/usr/bin/busctl")
        .args([
            "--system",
            "--auto-start=no",
            "--no-pager",
            "--timeout=1s",
            "--json=short",
            "call",
        ])
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.len() > 8 * 1024 * 1024 {
        return None;
    }
    let mut response: Value = serde_json::from_slice(&output.stdout).ok()?;
    Some(response.get_mut("data")?.get_mut(0)?.take())
}

fn string<'a>(props: &'a Value, name: &str) -> &'a str {
    props[name]["data"].as_str().unwrap_or_default().trim()
}

fn percentage(props: &Value) -> Option<i32> {
    let pct = props["Percentage"]["data"].as_f64()?;
    (0.0..=100.0).contains(&pct).then(|| pct.round() as i32)
}

fn upower_device(path: &str, props: &Value) -> Option<Device> {
    let ty = props["Type"]["data"].as_u64()?;
    if ty <= 3 || props["IsPresent"]["data"] == false || props["PowerSupply"]["data"] == true {
        return None;
    }
    let mut name = combine(string(props, "Vendor"), string(props, "Model"));
    if name.is_empty() {
        name = "UPower device".into();
    }
    let kind = match ty {
        5 => "mouse",
        6 => "keyboard",
        7 => "phone",
        12 => "gamepad",
        16 => "speaker",
        17 | 19 => "headset",
        _ => guess(&name),
    };
    let native = string(props, "NativePath")
        .rsplit('/')
        .next()
        .unwrap_or_default();
    let voltage = props["Voltage"]["data"].as_f64().unwrap_or_default();
    Some(Device {
        key: key(&[native, string(props, "Serial"), path]),
        name,
        kind: kind.into(),
        via: "UPower".into(),
        percent: percentage(props)?,
        charging: matches!(props["State"]["data"].as_u64(), Some(1 | 4)),
        millivolts: (voltage.max(0.0) * 1000.0).round() as i32,
        ..Device::default()
    })
}

fn upower() -> Vec<Device> {
    const SERVICE: &str = "org.freedesktop.UPower";
    let deadline = Instant::now() + Duration::from_secs(2);
    let Some(Value::Array(paths)) = call(&[
        SERVICE,
        "/org/freedesktop/UPower",
        SERVICE,
        "EnumerateDevices",
    ]) else {
        return vec![];
    };
    paths
        .iter()
        .filter_map(Value::as_str)
        .filter(|path| path.starts_with("/org/freedesktop/UPower/devices/"))
        .take_while(|_| Instant::now() < deadline)
        .filter_map(|path| {
            let props = call(&[
                SERVICE,
                path,
                "org.freedesktop.DBus.Properties",
                "GetAll",
                "s",
                "org.freedesktop.UPower.Device",
            ])?;
            upower_device(path, &props)
        })
        .collect()
}

fn bluez_device(path: &str, interfaces: &Value) -> Option<Device> {
    let props = &interfaces["org.bluez.Device1"];
    if props["Connected"]["data"] != true {
        return None;
    }
    let name = [string(props, "Alias"), string(props, "Name")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("Bluetooth device");
    let kind = match string(props, "Icon") {
        "input-mouse" => "mouse",
        "input-keyboard" => "keyboard",
        "input-gaming" | "input-joystick" => "gamepad",
        "audio-headset" | "audio-headphones" | "audio-card" => "headset",
        "audio-input-microphone" => "microphone",
        "phone" => "phone",
        _ => guess(name),
    };
    Some(Device {
        key: key(&[string(props, "Address"), path]),
        name: name.to_owned(),
        kind: kind.into(),
        via: "Bluetooth".into(),
        percent: percentage(&interfaces["org.bluez.Battery1"])?,
        ..Device::default()
    })
}

fn add(out: &mut BTreeMap<String, Device>, d: Device) {
    let current = out.entry(d.key.clone()).or_insert_with(|| d.clone());
    if current.percent < 0 && d.percent >= 0 {
        current.percent = d.percent;
        current.level.clear();
    }
    if current.kind == "other" && d.kind != "other" {
        current.kind = d.kind;
    }
    if current.name == "Wireless device" || current.name == "UPower device" {
        current.name = d.name;
    }
}

pub fn scan() -> Vec<Device> {
    let mut out = BTreeMap::new();
    for d in sysfs().into_iter().chain(upower()) {
        add(&mut out, d);
    }
    if let Some(Value::Object(objects)) = call(&[
        "org.bluez",
        "/",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
    ]) {
        for (path, interfaces) in objects {
            if let Some(device) = bluez_device(&path, &interfaces) {
                add(&mut out, device);
            }
        }
    }
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn linux_identity_is_consistent_across_power_sources() {
        let k = key(&["hid-aa:bb:cc:dd:ee:ff-battery"]);
        assert_eq!(k, key(&["AA-BB-CC-DD-EE-FF"]));
        assert_eq!(k, key(&["/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF"]));
        assert_ne!(k, key(&["aa:bb:cc:dd:ee:01"]));
        assert!(!k.contains("aa:bb"));
    }

    #[test]
    fn ignores_system_supplies_and_reads_peripheral_power() {
        let mut props = json!({
            "Type":{"type":"u","data":5}, "IsPresent":{"type":"b","data":true},
            "PowerSupply":{"type":"b","data":false},
            "Vendor":{"type":"s","data":"Demo"}, "Model":{"type":"s","data":"Demo Mouse"},
            "State":{"type":"u","data":1}, "Percentage":{"type":"d","data":74.8},
            "Voltage":{"type":"d","data":3.75}
        });
        let d = upower_device("/mouse", &props).unwrap();
        assert_eq!(d.name, "Demo Mouse");
        assert_eq!(d.kind, "mouse");
        assert_eq!(d.percent, 75);
        assert_eq!(d.millivolts, 3750);
        assert!(d.charging);
        props["Type"]["data"] = json!(2);
        assert!(upower_device("/battery", &props).is_none());
    }

    #[test]
    fn bluez_enriches_a_coarse_reading_only_with_valid_connected_data() {
        let mut obj = json!({
            "org.bluez.Device1":{
                "Alias":{"type":"s","data":"Demo"}, "Icon":{"type":"s","data":"input-gaming"},
                "Connected":{"type":"b","data":true}, "Address":{"type":"s","data":"AA:BB:CC:DD:EE:FF"}
            },
            "org.bluez.Battery1":{"Percentage":{"type":"y","data":65}}
        });
        let mut out = BTreeMap::new();
        let d = bluez_device("/test", &obj).unwrap();
        add(
            &mut out,
            Device {
                key: key(&["AA-BB-CC-DD-EE-FF"]),
                level: "Normal".into(),
                ..Device::default()
            },
        );
        add(&mut out, d);
        assert_eq!(out.len(), 1);
        let d = out.values().next().unwrap();
        assert_eq!(d.percent, 65);
        assert_eq!(d.kind, "gamepad");
        assert_eq!(d.level, "");
        obj["org.bluez.Battery1"]["Percentage"]["data"] = json!(101);
        assert!(bluez_device("/test", &obj).is_none());
        obj["org.bluez.Device1"]["Connected"]["data"] = json!(false);
        obj["org.bluez.Battery1"]["Percentage"]["data"] = json!(30);
        assert!(bluez_device("/test", &obj).is_none());
    }
}
