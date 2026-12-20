//! Filters applied before opening a collection. Firmware update channels can
//! reuse the VID/PID of an application but assign different meanings to commands.
use super::{Device, DeviceInfo, HidApi, matched, product};
use std::collections::BTreeMap;
use std::sync::{
    RwLock,
    atomic::{AtomicBool, Ordering},
};

static IGNORED: RwLock<Vec<(u16, u16)>> = RwLock::new(Vec::new());
pub(super) static EXPERIMENTAL: AtomicBool = AtomicBool::new(false);

/// Replace the complete HID ignore list. Changes affect subsequent requests.
pub fn ignore(ids: &[(u16, u16)]) {
    if let Ok(mut ignored) = IGNORED.write() {
        ignored.clear();
        ignored.extend_from_slice(ids);
        ignored.sort_unstable();
        ignored.dedup();
    }
}

pub fn set_experimental(enabled: bool) {
    EXPERIMENTAL.store(enabled, Ordering::Release);
}

pub fn ignored(vid: u16, pid: u16) -> bool {
    IGNORED
        .read()
        .map_or(true, |set| set.binary_search(&(vid, pid)).is_ok())
}

fn loader(s: &str) -> bool {
    let s = s.to_lowercase();
    [
        "boot", "dfu", "firmware", "upgrade", "updater", "固件", "升级",
    ]
    .iter()
    .any(|x| s.contains(x))
        || s.split(|c: char| !c.is_alphanumeric())
            .any(|word| matches!(word, "isp" | "ota"))
}

pub(super) fn blocked(info: &DeviceInfo) -> bool {
    let id = (info.vendor_id(), info.product_id());
    id == (0x1915, 0xAC0B) || ignored(id.0, id.1) || info.product_string().is_some_and(loader)
}

static UNSUPPORTED: RwLock<Vec<Device>> = RwLock::new(Vec::new());

/// No separate polling. Only use product and usage strings obtained during
/// the last normal HID enumeration, excluding Bluetooth and ignored devices.
pub fn unsupported() -> Vec<Device> {
    UNSUPPORTED.read().map(|x| x.clone()).unwrap_or_default()
}

pub(super) fn inventory(api: &HidApi) {
    let mut entries = BTreeMap::new();
    for c in api.device_list() {
        let (vid, pid) = (c.vendor_id(), c.product_id());
        if blocked(c) || matched(vid, pid) || matches!(c.bus_type(), hidapi::BusType::Bluetooth) {
            continue;
        }
        let d = entries.entry((vid, pid)).or_insert_with(|| Device {
            key: format!("unsupported:{vid:04X}:{pid:04X}"),
            via: "HID".into(),
            detail: format!("{vid:04X}:{pid:04X}"),
            ..Device::default()
        });
        if d.name.is_empty() {
            d.name = product(c, "");
        }
        match (c.usage_page(), c.usage()) {
            (1, 2) => d.kind = "mouse".into(),
            (1, 6) if d.kind == "other" => d.kind = "keyboard".into(),
            _ => (),
        }
    }
    if let Ok(mut list) = UNSUPPORTED.write() {
        *list = entries
            .into_values()
            .filter(|d| {
                let lower = d.name.to_lowercase();
                d.kind != "other"
                    && ["wireless", "receiver", "dongle", "2.4g", "无线", "接收器"]
                        .iter()
                        .any(|s| lower.contains(s))
            })
            .collect();
    }
}

pub(super) fn detected(vid: u16, pid: u16) {
    if let Ok(mut list) = UNSUPPORTED.write() {
        let key = format!("unsupported:{vid:04X}:{pid:04X}");
        list.retain(|d| d.key != key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avoid_firmware_interfaces() {
        for name in [
            "Bootloader",
            "USB_Pico_DFU",
            "ISP-dongle",
            "OTA 1.0",
            "固件升级",
        ] {
            assert!(loader(name));
        }
        assert!(!loader("Display Controller"));
        assert!(!loader("Rotation Mouse"));
    }
}
