//! Windows caches HFP and BLE Battery Service readings on PnP nodes. A paired
//! headset can have a dozen of these, and only a *service* node has its level.
//! Group by physical container, never by friendly name.
use super::pnp::Devices;
use crate::Device;
use std::collections::BTreeMap;
use windows_sys::{
    Win32::{Devices::Properties::*, Foundation::DEVPROPKEY},
    core::GUID,
};

// See upstream src/drivers/generic.cpp for the Bluetooth PnP property keys.
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
const CONNECTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 15,
};
const CLASS: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a),
    pid: 10,
};

fn class_kind(class: u32) -> Option<&'static str> {
    let minor = (class >> 2) & 63;
    match (class >> 8) & 31 {
        2 => Some("phone"),
        4 => Some("headset"),
        5 if matches!(minor & 15, 1 | 2) => Some("gamepad"),
        5 if minor >> 4 == 1 => Some("keyboard"),
        5 if minor >> 4 == 2 => Some("mouse"),
        _ => None,
    }
}

fn category_kind(category: &str) -> Option<&'static str> {
    match category {
        "Input.Keyboard" => Some("keyboard"),
        "Input.Mouse" => Some("mouse"),
        "Input.Gaming" => Some("gamepad"),
        c if c.starts_with("Communication.Phone") => Some("phone"),
        c if c.starts_with("Communication.Headset") || c.starts_with("Audio.Headphone") => {
            Some("headset")
        }
        _ => None,
    }
}

fn kind_by_name(src: &crate::hid::system::Source, name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    src.kind_names.iter().find_map(|(kind, words)| {
        words
            .iter()
            .any(|word| name.contains(word))
            .then(|| kind.key())
    })
}
pub(super) fn guess_kind(name: &str) -> &'static str {
    crate::hid::system::provider_id("bluetooth")
        .and_then(|id| crate::hid::system::with_source(id, |src| kind_by_name(src, name)))
        .unwrap_or("other")
}

#[derive(Default, Clone)]
pub(super) struct Group {
    classic: bool,
    ble: bool,
    pub(super) name: String,
    pub(super) classic_addr: Option<u64>,
    pub(super) ble_addr: Option<u64>,
    pub(super) vendor_rules: Vec<String>,
    pub(super) services: Vec<u128>,
    kind: Option<&'static str>,
    online: Option<bool>,
    pub(super) addresses: Vec<u64>,
    pub(super) broadcast_model: Option<u16>,
    pub(super) reception: super::Reception,
    pub(super) parts: Option<super::reception::Observed>,
    // Prefer services explicitly connected over unknown, then disconnected.
    battery: Option<(u8, u8, String)>,
}

impl Group {
    #[cfg(test)]
    pub(super) fn audio_fixture(name: &str, addr: u64, percent: u8) -> Self {
        let mut group = Self::default();
        group.main(name.to_owned(), Some(true), Some("headset"));
        group.classic_addr = Some(addr);
        group.reading(name.to_owned(), Some(true), percent);
        group
    }
    pub(super) fn audio_target(&self) -> bool {
        self.connected() == Some(true)
            && (self.broadcast_model.is_some()
                || self.kind.unwrap_or_else(|| guess_kind(&self.name)) == "headset")
    }

    pub(super) fn paired_model(&self) -> bool {
        self.broadcast_model.is_some() && !self.addresses.is_empty()
    }

    fn main(&mut self, name: String, online: Option<bool>, kind: Option<&'static str>) {
        if (self.name.is_empty() || online == Some(true)) && !name.is_empty() {
            self.name = name;
        }
        if self.online != Some(true) || online == Some(true) || self.kind.is_none() {
            self.kind = kind.or(self.kind);
        }
        if let Some(live) = online {
            self.online = Some(live || self.online.unwrap_or(false));
        }
    }

    fn reading(&mut self, name: String, online: Option<bool>, level: u8) {
        // A zero in this generic Windows property is commonly an uninitialised
        // field. Never raise an empty-battery alert from it.
        if level > 100 {
            return;
        }
        let rank = match (level, online) {
            (0, _) => 0,
            (_, Some(false)) => 1,
            (_, None) => 2,
            (_, Some(true)) => 3,
        };
        if self.battery.as_ref().is_none_or(|b| b.0 < rank) {
            self.battery = Some((rank, level, name));
        }
    }

    pub(super) fn connected(&self) -> Option<bool> {
        // HFP can be idle while A2DP is playing. The main BT node always wins.
        self.online.or_else(|| match self.battery.as_ref()?.0 {
            1 => Some(false),
            3 => Some(true),
            _ => None,
        })
    }

    pub fn allow_hid(&self) -> bool {
        self.connected() == Some(true) && self.battery.as_ref().is_none_or(|b| b.1 == 0)
    }

    pub fn infer_kind(&mut self, kind: Option<&'static str>) {
        self.kind = self.kind.or(kind);
    }

    pub fn summary(&self) -> String {
        let link = match (self.classic, self.ble) {
            (true, true) => "Classic + BLE",
            (true, false) => "Classic",
            _ => "BLE",
        };
        let state = match self.connected() {
            Some(true) => "online",
            Some(false) => "offline",
            None => "unknown",
        };
        let battery = match self.battery.as_ref() {
            Some((_, 0, _)) => "unknown".into(),
            Some((_, n, _)) => format!("{n}%"),
            None => "unavailable".into(),
        };
        format!(
            "{link} {} {state}, cached battery {battery}",
            self.kind.unwrap_or("other")
        )
    }

    pub fn device(self, id: String) -> Option<Device> {
        let connected = self.connected().unwrap_or(false);
        if self.battery.is_none() && self.parts.is_none() {
            return None;
        }
        let (_, level, fallback) = self.battery.unwrap_or_default();
        let name = if !self.name.is_empty() {
            self.name
        } else if fallback.is_empty() {
            "Bluetooth device".into()
        } else {
            [
                " Hands-Free AG",
                " Hands-Free",
                " Avrcp Transport",
                " Stereo",
                " Audio Gateway",
            ]
            .iter()
            .find_map(|suffix| fallback.strip_suffix(suffix))
            .unwrap_or(&fallback)
            .to_owned()
        };
        let rule = crate::hid::system::provider_id("bluetooth")?;
        let base = crate::hid::system::decode(rule, &[level]);
        if base.is_none() && self.parts.is_none() {
            return None;
        }
        let base = base.unwrap_or_default();
        let mut device = Device {
            key: format!("{rule}:{id}"),
            kind: self.kind.unwrap_or_else(|| guess_kind(&name)).into(),
            name,
            via: "Bluetooth".into(),
            connected,
            percent: base.percent,
            cached_property: !connected
                && self.parts.is_none()
                && (1..=100).contains(&base.percent),
            charging: base.charging,
            batteries: base.batteries,
            ..Device::default()
        };
        if let Some(parts) = self.parts {
            parts.value.apply(&mut device);

            device.grace_sec = if parts.value.speaker {
                120
            } else if self.broadcast_model.is_some() {
                300
            } else {
                1800
            };
            if !connected && self.broadcast_model.is_some() {
                device.connected = true;
                device.grace_sec = 0;
                device.via = "BLE advertisement".into();
            }
        }
        if !self.reception.state.is_empty() || self.parts.is_some() {
            device.reception = Some(self.reception);
        }
        Some(device)
    }
}

#[derive(Default)]
pub(super) struct Receivers {
    pub devices: Vec<Receiver>,
}
pub(super) struct Receiver {
    pub id: String,
    pub src: crate::hid::system::Source,
    pub present: bool,
}
impl Receivers {
    pub fn paired(&self, name: &str) -> Option<&Receiver> {
        let name = name.to_ascii_lowercase();
        self.devices
            .iter()
            .find(|r| r.src.transport == "gatt" && name.starts_with(&r.src.prefix))
    }
}

pub(super) fn enumerate(receivers: &mut Receivers) -> Option<BTreeMap<String, Group>> {
    let list = Devices::present(None)?;
    let mut groups = BTreeMap::<String, Group>::new();
    receivers.devices = crate::hid::system::controllers()
        .into_iter()
        .filter_map(|(id, src)| {
            if crate::hid::custom::native::deleted(&id)
                || src
                    .product
                    .is_some_and(|[vid, pid]| crate::hid::ignored(vid, pid))
                || (src.product.is_none() && id != "gamesir-g8")
            {
                return None;
            }
            Some(Receiver {
                id,
                src,
                present: false,
            })
        })
        .collect();
    let broadcast = crate::hid::system::manufacturer_broadcast().map(|(_, plan)| plan);
    let vendors = crate::hid::system::vendor_tags();
    for node in list.nodes() {
        let Some(instance) = node.instance() else {
            continue;
        };
        if let Some((vid, pid)) = super::usb_product(&instance) {
            for r in &mut receivers.devices {
                if r.src.product == Some([vid, pid]) && !node.has_problem() {
                    r.present = true
                }
            }
            continue;
        }
        let classic = instance.starts_with("BTHENUM\\");
        if !classic && !instance.starts_with("BTHLE\\") && !instance.starts_with("BTHLEDEVICE\\") {
            continue;
        }
        let main = instance.starts_with("BTHENUM\\DEV_") || instance.starts_with("BTHLE\\DEV_");
        let service = instance
            .strip_prefix("BTHENUM\\{")
            .and_then(|s| s.split_once('}'))
            .and_then(|(s, _)| u128::from_str_radix(&s.replace('-', ""), 16).ok());
        let level = node.value::<1>(BATTERY, DEVPROP_TYPE_BYTE);
        // The advertised model ID can appear on the Classic service node, which can
        // precede the main node in SetupAPI enumeration.
        let model = broadcast.as_ref().and_then(|b| {
            let super::spec::Broadcast::Manufacturer {
                instance: marker,
                model_high,
                ..
            } = b
            else {
                return None;
            };
            instance
                .split_once(marker.as_str())
                .and_then(|(_, tail)| u16::from_str_radix(tail.get(..4)?, 16).ok())
                .filter(|pid| pid >> 8 == u16::from(*model_high))
        });
        if !main && level.is_none() && model.is_none() && service.is_none() {
            continue;
        }
        let group = groups.entry(node.container(&instance)).or_default();
        group.classic |= classic;
        group.ble |= !classic;
        group.broadcast_model = model.or(group.broadcast_model);
        for (rule, tags) in &vendors {
            if tags.iter().any(|v| instance.contains(v)) && !group.vendor_rules.contains(rule) {
                group.vendor_rules.push(rule.clone())
            }
        }
        if let Some(service) = service
            && !group.services.contains(&service)
        {
            group.services.push(service);
        }
        let online = node
            .value::<1>(CONNECTED, DEVPROP_TYPE_BOOLEAN)
            .or_else(|| node.value::<1>(DEVPKEY_DeviceContainer_IsConnected, DEVPROP_TYPE_BOOLEAN))
            .map(|[x]| x != 0);
        if main
            && let Some((_, tail)) = instance.split_once("\\DEV_")
            && let Some(addr) = tail.get(..12).and_then(|s| u64::from_str_radix(s, 16).ok())
            && addr != 0
        {
            group.addresses.push(addr);
            if classic && online == Some(true) && !node.has_problem() {
                group.classic_addr = Some(addr);
            } else if !classic && !node.has_problem() {
                group.ble_addr = Some(addr);
            }
        }
        let name = node
            .string(DEVPKEY_Device_FriendlyName)
            .or_else(|| node.string(DEVPKEY_Device_DeviceDesc))
            .unwrap_or_default();
        if main {
            let kind = node
                .value(CLASS, DEVPROP_TYPE_UINT32)
                .map(u32::from_le_bytes)
                .and_then(class_kind)
                .or_else(|| {
                    node.string(DEVPKEY_DeviceContainer_Category)
                        .as_deref()
                        .and_then(category_kind)
                });
            group.main(name.clone(), online, kind);
        }
        if let Some([pct]) = level.filter(|_| !node.has_problem()) {
            group.reading(name, online, pct);
        }
    }
    Some(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bt_service_can_be_idle_while_audio_is_online() {
        for order in [[false, true], [true, false]] {
            let mut g = Group::default();
            g.reading("Music Hands-Free AG".into(), Some(false), 47);
            for state in order {
                g.main("Music".into(), Some(state), Some("headset"));
            }
            let d = g.device("id".into()).unwrap();
            assert_eq!(d.name, "Music");
            assert_eq!(d.percent, 47);
            assert!(d.connected);
        }
    }

    #[test]
    fn bt_disconnected_main_overrides_cached_services() {
        let mut g = Group::default();
        g.main(String::new(), Some(false), None);
        g.reading("Keys Stereo".into(), Some(true), 55);
        g.reading(String::new(), Some(false), 90);
        g.reading(String::new(), Some(true), 255);
        assert!(!g.allow_hid());
        let d = g.device("id".into()).unwrap();
        assert_eq!(d.name, "Keys");
        assert_eq!(d.percent, 55);
        assert!(!d.connected);
    }

    #[test]
    fn disconnected_sibling_must_not_reclassify_a_live_audio_target() {
        for order in [[false, true], [true, false]] {
            let mut group = Group::default();
            for connected in order {
                let (name, kind) = if connected {
                    ("Live", "headset")
                } else {
                    ("Other", "phone")
                };
                group.main(name.into(), Some(connected), Some(kind));
            }
            assert_eq!(group.name, "Live");
            assert!(group.audio_target());
            assert_eq!(group.kind, Some("headset"));
        }
    }

    #[test]
    fn offline_system_property_survives_normalization_without_becoming_live() {
        for level in [0, 3, 60, 100] {
            let mut g = Group::default();
            g.main("test".into(), Some(false), Some("headset"));
            g.reading("test".into(), Some(false), level);
            let d = g.device("offline-snapshot".into()).unwrap();
            let key = d.key.clone();
            let rows = crate::monitor::normalize(vec![d]);
            let expected = if level == 0 { -1 } else { i32::from(level) };
            assert_eq!(rows[0].percent, expected);
            let mut m = crate::monitor::Monitor::default();
            for t in [1790000000, 1790000060] {
                assert!(m.accept(rows.clone(), t).is_empty());
                assert_eq!(m.devices[0].percent, expected);
                assert!(!m.devices[0].live());
                assert!(m.devices[0].cached_at.is_none());
                assert_eq!(m.minimum(), None);
                assert!(m.history.last_sample(&key).is_none());
                assert_eq!(m.status()["devices"][0]["low"], false);
            }
            let mut live = Group::default();
            live.main("test".into(), Some(true), Some("headset"));
            live.reading("test".into(), Some(true), 74);
            m.accept(
                vec![live.device("offline-snapshot".into()).unwrap()],
                1790000120,
            );
            assert_eq!(m.minimum(), Some(74));
            for t in [1790000130, 1790000135] {
                m.accept(rows.clone(), t);
            }
            assert_eq!(m.devices[0].percent, 74);
            assert_eq!(m.devices[0].cached_at, Some(1790000120));
            assert_eq!(m.minimum(), None);
        }
    }
    #[test]
    fn zero_does_not_create_false_empty_alerts() {
        let mut g = Group::default();
        g.reading("Test".into(), Some(true), 0);
        assert_eq!(g.device("id".into()).unwrap().percent, -1);
    }

    #[test]
    fn classify_classic_and_ble_devices() {
        assert_eq!(class_kind(0x0540), Some("keyboard"));
        assert_eq!(class_kind(0x0580), Some("mouse"));
        assert_eq!(class_kind(0x0504), Some("gamepad"));
        assert_eq!(class_kind(0x0400), Some("headset"));
        assert_eq!(class_kind(0x0200), Some("phone"));
        assert_eq!(category_kind("Audio.Headphone"), Some("headset"));
        assert_eq!(category_kind("Input.Keyboard"), Some("keyboard"));
        assert_eq!(guess_kind("蓝牙鼠标"), "mouse");
        assert_eq!(guess_kind("AirPods Pro"), "headset");
        let mut src = crate::hid::system::provider("bluetooth").unwrap().src;
        src.kind_names = vec![(crate::DeviceIcon::Mouse, vec!["airpods".into()])];
        assert_eq!(kind_by_name(&src, "AirPods Pro"), Some("mouse"));
    }
}
