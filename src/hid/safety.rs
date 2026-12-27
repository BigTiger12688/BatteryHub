//! Filters applied before opening a collection. Firmware update channels can
//! reuse the VID/PID of an application but assign different meanings to commands.
use super::{Device, DeviceInfo, HidApi, matched, product};
use std::collections::{BTreeMap, BTreeSet};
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

pub(super) fn blocked_product(id: (u16, u16)) -> bool {
    id == (0x1915, 0xAC0B)
}

pub(super) fn blocked(info: &DeviceInfo) -> bool {
    let id = (info.vendor_id(), info.product_id());
    blocked_product(id) || ignored(id.0, id.1) || info.product_string().is_some_and(loader)
}

static UNSUPPORTED: RwLock<Vec<Device>> = RwLock::new(Vec::new());

/// No separate polling. Only use product and usage strings obtained during
/// the last normal HID enumeration, excluding Bluetooth and ignored devices.
pub fn unsupported() -> Vec<Device> {
    UNSUPPORTED.read().map(|x| x.clone()).unwrap_or_default()
}

type Product = (u16, u16);
/// Resolve HID siblings through SetupAPI metadata. A second interface of a
/// vendor device is not an independent unknown mouse. No report handles here.
fn sibling_exclusions(api: &HidApi) -> BTreeSet<Product> {
    use crate::windows_devices::pnp::Devices;
    use windows_sys::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;
    let mut skip = BTreeSet::new();
    let mut paths = BTreeMap::new();
    for c in api.device_list() {
        let id = (c.vendor_id(), c.product_id());
        if blocked(c)
            || matched(id.0, id.1)
            || super::endpoints::candidate(c)
            || matches!(c.bus_type(), hidapi::BusType::Bluetooth)
            || matches!(
                (c.usage_page(), c.usage()),
                (1, 4 | 5 | 8) | (0x0d, _) | (0x84 | 0x85, _)
            )
        {
            skip.insert(id);
        }
        paths.insert(c.path().to_string_lossy().to_ascii_lowercase(), id);
    }
    let mut inputs = crate::activity::Inventory::default();
    if let Some(nodes) = Devices::present(Some(&GUID_DEVINTERFACE_HID)) {
        let mut groups: BTreeMap<String, Vec<Product>> = BTreeMap::new();
        for (path, node) in nodes.interfaces(GUID_DEVINTERFACE_HID) {
            let id = paths.get(&path.to_ascii_lowercase());
            let group = node.container(&path);
            inputs.add(&path, &group, id.copied());
            if let Some(id) = id {
                // Never group unrelated devices under a system or placeholder ID.
                if crate::windows_devices::pnp::peripheral_container(&group) {
                    groups.entry(group).or_default().push(*id);
                }
            }
        }
        for ids in groups.into_values() {
            if ids.iter().any(|id| skip.contains(id)) {
                skip.extend(ids);
            }
        }
    }
    inputs.install();
    skip
}
struct Inventory {
    hardware: u64,
    listed: BTreeSet<Product>,
    unavailable: BTreeSet<(Product, u64)>,
}
static PRESENT: RwLock<Option<Inventory>> = RwLock::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Absence {
    Unconfirmed,
    Unavailable,
    Removed,
}
impl Inventory {
    fn absence(&self, id: Product, route: Option<u64>, hardware: u64) -> Absence {
        if self.hardware != hardware {
            Absence::Unconfirmed
        } else if route.is_some_and(|token| self.unavailable.contains(&(id, token))) {
            // The keyboard or audio sibling of a composite receiver can
            // remain readable while its own gauge collection is busy.
            Absence::Unavailable
        } else if self.listed.is_empty()
            || self.listed.contains(&id)
            || self.unavailable.iter().any(|&(product, _)| product == id)
        {
            // A completely empty enumeration can also mean a service failure.
            Absence::Unconfirmed
        } else {
            Absence::Removed
        }
    }
}

pub(crate) fn absence(d: &Device) -> Absence {
    let Some(id) = d.usb_id.or(d.input_id) else {
        return Absence::Unconfirmed;
    };
    PRESENT
        .read()
        .ok()
        .and_then(|v| {
            v.as_ref()
                .map(|i| i.absence(id, d.hid_route, super::hotplug_revision()))
        })
        .unwrap_or(Absence::Unconfirmed)
}

pub(super) fn inventory(api: &HidApi, hardware: u64) -> BTreeSet<Product> {
    let unavailable = super::discovery::unavailable(api)
        .into_iter()
        .map(|entry| (entry.product, entry.token))
        .collect();
    if let Ok(mut present) = PRESENT.write() {
        let listed = api
            .device_list()
            .map(|d| (d.vendor_id(), d.product_id()))
            .collect();
        *present = Some(Inventory {
            hardware,
            listed,
            unavailable,
        });
    }
    let excluded = sibling_exclusions(api);
    if !super::traffic::refresh_inventory() {
        return excluded;
    }
    let mut entries = BTreeMap::new();
    for c in api.device_list() {
        let (vid, pid) = (c.vendor_id(), c.product_id());
        if excluded.contains(&(vid, pid)) {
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
        // On hotplug, entries outside the target set will not run detected()
        // again. Retain their previous classification only while still present.
        if super::traffic::focused() {
            entries.retain(|&id, d| {
                super::traffic::targeted(id) || list.iter().any(|old| old.key == d.key)
            });
        }
        *list = entries
            .into_values()
            .filter(|d| {
                let lower = d.name.to_lowercase();
                d.kind != "other"
                    && [
                        "wireless",
                        "receiver",
                        "dongle",
                        "2.4g",
                        "bluetooth",
                        "无线",
                        "接收器",
                    ]
                    .iter()
                    .any(|s| lower.contains(s))
            })
            .collect();
    }
    excluded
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
    fn inaccessible_is_not_removed_and_old_enumerations_cannot_detach() {
        let mut inventory = Inventory {
            hardware: 7,
            listed: [(1, 2)].into(),
            unavailable: [((1, 2), 11), ((3, 4), 22)].into(),
        };
        assert_eq!(inventory.absence((1, 2), Some(11), 7), Absence::Unavailable);
        assert_eq!(inventory.absence((1, 2), Some(12), 7), Absence::Unconfirmed);
        assert_eq!(inventory.absence((3, 4), Some(22), 7), Absence::Unavailable);
        assert_eq!(inventory.absence((3, 4), None, 7), Absence::Unconfirmed);
        assert_eq!(inventory.absence((5, 6), None, 7), Absence::Removed);
        for id in [(3, 4), (5, 6)] {
            assert_eq!(inventory.absence(id, Some(22), 8), Absence::Unconfirmed);
        }
        inventory.listed.clear();
        assert_eq!(inventory.absence((5, 6), None, 7), Absence::Unconfirmed);
        assert_eq!(inventory.absence((3, 4), Some(22), 7), Absence::Unavailable);
    }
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
