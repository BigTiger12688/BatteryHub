//! The kernel exposes Bluetooth and USB peripheral batteries as device-scoped supplies.
use crate::Device;
use std::{fs, path::Path};

fn read(path: &Path, name: &str) -> String {
    fs::read_to_string(path.join(name))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

pub fn scan() -> Vec<Device> {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else {
        return vec![];
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let p = entry.path();
            if read(&p, "type") != "Battery" || read(&p, "scope") != "Device" {
                return None;
            }
            let percent = read(&p, "capacity").parse().unwrap_or(-1);
            let level = if percent < 0 {
                read(&p, "capacity_level")
            } else {
                String::new()
            };
            let id = entry.file_name().to_string_lossy().to_string();
            let mut name = read(&p, "model_name");
            if name.is_empty() {
                name = read(&p, "device/name")
            }
            if name.is_empty() {
                name = id.clone()
            }
            let low = name.to_lowercase();
            let kind = ["mouse", "keyboard", "headset", "gamepad", "phone"]
                .into_iter()
                .find(|k| low.contains(k))
                .unwrap_or("other");
            Some(Device {
                key: format!("linux:{id}"),
                name,
                kind: kind.into(),
                via: "Linux power_supply".into(),
                percent,
                level,
                connected: read(&p, "present") != "0",
                charging: matches!(read(&p, "status").as_str(), "Charging" | "Full"),
                millivolts: read(&p, "voltage_now").parse::<i32>().unwrap_or(0) / 1000,
                ..Default::default()
            })
        })
        .collect()
}
