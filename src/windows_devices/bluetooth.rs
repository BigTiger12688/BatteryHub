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
    // A container's connection flag is not evidence for either individual transport.
    container_online: Option<bool>,
    links: [Option<bool>; 2],
    readings: Vec<Reading>,
}

#[derive(Clone)]
struct Reading {
    name: String,
    source: Source,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
enum Transport {
    Classic,
    #[serde(rename = "BLE")]
    Ble,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "camelCase")]
struct Source {
    transport: Transport,
    hfp: bool,
    online: Option<bool>,
    level: u8,
    selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BluetoothSources {
    classic: Option<bool>,
    ble: Option<bool>,
    conflict: bool,
    sources: Vec<Source>,
}

impl BluetoothSources {
    pub(crate) fn route(&self) -> Option<(&'static str, bool)> {
        self.sources.iter().find(|s| s.selected).map(|s| {
            (
                match s.transport {
                    Transport::Classic => "Classic",
                    Transport::Ble => "BLE",
                },
                s.hfp,
            )
        })
    }
}

fn merge(status: &mut Option<bool>, next: Option<bool>) {
    if let Some(live) = next {
        *status = Some(live || status.unwrap_or(false));
    }
}

impl Group {
    fn node(
        &mut self,
        transport: Transport,
        name: String,
        online: Option<bool>,
        kind: Option<&'static str>,
    ) {
        merge(&mut self.links[transport as usize], online);
        self.classic |= transport == Transport::Classic;
        self.ble |= transport == Transport::Ble;
        self.main(name, online, kind);
    }

    fn candidate(
        &mut self,
        transport: Transport,
        hfp: bool,
        name: String,
        online: Option<bool>,
        level: u8,
    ) {
        if level <= 100 {
            self.readings.push(Reading {
                name,
                source: Source {
                    transport,
                    hfp,
                    online,
                    level,
                    selected: false,
                },
            });
        }
    }

    // Decide only after enumeration. A service can be idle during audio playback.
    // Never infer a transport from a sibling's container-wide flag.
    fn rank(&self, r: &Source) -> u8 {
        let link = self.links[r.transport as usize];
        if r.level == 0 || link == Some(false) {
            return 0;
        }
        match (r.online, link) {
            (Some(true), _) => 3,
            (_, Some(true)) => 2,
            _ if self.classic != self.ble
                && self.online.is_none()
                && self.container_online == Some(true)
                && r.online.is_none() =>
            {
                1
            }
            _ => 0,
        }
    }

    fn choice(&self) -> (Option<&Reading>, bool) {
        let mut best = 0;
        let mut winner: Option<&Reading> = None;
        let mut conflict = false;
        let connected = self.connected() == Some(true);
        for r in &self.readings {
            // A single unambiguous offline property can be shown as last known only.
            let rank = if !connected {
                match (r.source.level, r.source.online) {
                    (0, _) => 0,
                    (_, Some(true)) => 3,
                    (_, None) => 2,
                    _ => 1,
                }
            } else {
                self.rank(&r.source)
            };
            if rank == 0 || rank < best {
                continue;
            }
            if rank > best {
                best = rank;
                winner = Some(r);
                conflict = false;
            } else if let Some(other) = winner {
                conflict |= other.source.level != r.source.level;
                if (&r.source, &r.name) < (&other.source, &other.name) {
                    winner = Some(r);
                }
            }
        }
        (winner.filter(|_| !conflict), conflict)
    }

    pub(super) fn sources(&self, override_active: bool) -> Option<BluetoothSources> {
        if self.readings.is_empty() {
            return None;
        }
        let (winner, conflict) = self.choice();
        let active = !override_active && self.connected() == Some(true);
        let mut sources: Vec<_> = self
            .readings
            .iter()
            .map(|r| {
                let mut s = r.source;
                s.selected = active && winner.is_some_and(|w| std::ptr::eq(w, r));
                s
            })
            .collect();
        sources.sort();
        Some(BluetoothSources {
            classic: self.links[0],
            ble: self.links[1],
            conflict,
            sources,
        })
    }

    #[cfg(test)]
    pub(super) fn audio_fixture(name: &str, addr: u64, percent: u8) -> Self {
        let mut group = Self::default();
        group.node(
            Transport::Classic,
            name.to_owned(),
            Some(true),
            Some("headset"),
        );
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

    #[cfg(test)]
    fn reading(&mut self, name: String, online: Option<bool>, level: u8) {
        self.candidate(Transport::Classic, false, name, online, level);
    }

    pub(super) fn connected(&self) -> Option<bool> {
        self.online.or(self.container_online).or_else(|| {
            let mut status = None;
            for r in &self.readings {
                if r.source.level > 0 {
                    merge(&mut status, r.source.online);
                }
            }
            status
        })
    }

    pub fn allow_hid(&self, manual: bool) -> bool {
        self.connected() == Some(true)
            && self.choice().0.is_none()
            && (manual || !self.readings.iter().any(|r| r.source.level > 0))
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
        let (choice, conflict) = self.choice();
        let battery = match choice {
            None if conflict => "conflict".into(),
            Some(r) => format!("{}%", r.source.level),
            None => "unavailable".into(),
        };
        format!(
            "{link} {} {state}, cached battery {battery}, sources {:?}",
            self.kind.unwrap_or("other"),
            self.sources(false)
        )
    }

    pub fn device(self, id: String) -> Option<Device> {
        let connected = self.connected().unwrap_or(false);
        if self.readings.is_empty() && self.parts.is_none() {
            return None;
        }
        let bluetooth_sources = self.sources(self.parts.is_some());
        let (choice, _) = self.choice();
        let level = choice.map_or(0, |r| r.source.level);
        let fallback = choice
            .or_else(|| self.readings.iter().min_by_key(|r| &r.name))
            .map(|r| r.name.clone())
            .unwrap_or_default();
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
            bluetooth_sources,
            percent: base.percent,
            cached_property: !connected
                && self.parts.is_none()
                && (1..=100).contains(&base.percent),
            charging: base.charging,
            batteries: base.batteries,
            ..Device::default()
        };
        // A missing selection is not a data byte. Even a custom decoder
        // that maps zero to a valid value cannot turn it into a measurement.
        if level == 0 {
            device.percent = -1;
            device.charging = false;
            device.batteries.clear();
            device.cached_property = false;
        }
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
        let transport = if classic {
            Transport::Classic
        } else {
            Transport::Ble
        };
        let online = node
            .value::<1>(CONNECTED, DEVPROP_TYPE_BOOLEAN)
            .map(|[x]| x != 0);
        if online.is_none() {
            merge(
                &mut group.container_online,
                node.value::<1>(DEVPKEY_DeviceContainer_IsConnected, DEVPROP_TYPE_BOOLEAN)
                    .map(|[x]| x != 0),
            );
        }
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
            group.node(
                transport,
                name.clone(),
                if node.has_problem() {
                    Some(false)
                } else {
                    online
                },
                kind,
            );
        }
        if let Some([pct]) = level.filter(|_| !node.has_problem()) {
            group.candidate(
                transport,
                instance.starts_with("BTHENUM\\{0000111E-"),
                name,
                online,
                pct,
            );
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
                g.node(
                    Transport::Classic,
                    "Music".into(),
                    Some(state),
                    Some("headset"),
                );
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
        g.node(Transport::Classic, String::new(), Some(false), None);
        g.reading("Keys Stereo".into(), Some(true), 55);
        g.reading(String::new(), Some(false), 90);
        g.reading(String::new(), Some(true), 255);
        assert!(!g.allow_hid(false));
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
                group.node(Transport::Classic, name.into(), Some(connected), Some(kind));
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
            g.node(
                Transport::Classic,
                "test".into(),
                Some(false),
                Some("headset"),
            );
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
            live.node(
                Transport::Classic,
                "test".into(),
                Some(true),
                Some("headset"),
            );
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

    fn dual(classic: Option<bool>, ble: Option<bool>, hfp: u8, le: u8, order: [u8; 4]) -> Group {
        let mut g = Group::default();
        for n in order {
            match n {
                0 => g.node(Transport::Classic, "Audio".into(), classic, Some("headset")),
                1 => g.node(Transport::Ble, "LE".into(), ble, None),
                2 => g.candidate(
                    Transport::Classic,
                    true,
                    "Hands-Free".into(),
                    Some(false),
                    hfp,
                ),
                _ => g.candidate(Transport::Ble, false, "BLE".into(), ble, le),
            }
        }
        g
    }

    #[test]
    fn transport_arbitration_is_order_independent_in_both_directions() {
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    if a == b || a == c || b == c {
                        continue;
                    }
                    let order = [a, b, c, 6 - a - b - c];
                    for (hfp, le) in [(90, 100), (9, 100), (90, 5), (100, 1), (1, 100), (50, 50)] {
                        for (classic, ble, expected) in [(true, false, hfp), (false, true, le)] {
                            let g = dual(Some(classic), Some(ble), hfp, le, order);
                            assert!(!g.allow_hid(true));
                            let d = g.device("test".into()).unwrap();
                            assert!(d.live());
                            assert_eq!(d.percent, i32::from(expected));
                            let sources = d.bluetooth_sources.unwrap();
                            assert_eq!(sources.sources.iter().filter(|s| s.selected).count(), 1);
                            assert_eq!(sources.sources[0].selected, classic);
                            assert!(!sources.conflict);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn conflicting_equal_sources_wait_for_evidence_and_never_generate_periodic_io() {
        let mut g = dual(Some(true), Some(true), 90, 100, [0, 1, 2, 3]);
        // Both links up. A connected service wins over an idle sibling.
        assert_eq!(g.clone().device("id".into()).unwrap().percent, 100);
        g.readings[1].source.online = Some(false);
        assert!(!g.allow_hid(false));
        assert!(g.allow_hid(true));
        let d = g.clone().device("id".into()).unwrap();
        assert_eq!(d.percent, -1);
        assert!(d.connected && !d.live());
        assert!(d.bluetooth_sources.unwrap().conflict);
        g.readings.reverse();
        assert!(g.choice().0.is_none());
        g.readings[0].source.level = 90;
        assert_eq!(g.device("id".into()).unwrap().percent, 90);
    }

    #[test]
    fn unknown_link_cannot_borrow_a_sibling_or_container_connection() {
        let mut g = dual(Some(true), None, 0, 5, [3, 1, 2, 0]);
        g.container_online = Some(true);
        assert!(g.connected() == Some(true) && g.choice().0.is_none());
        assert!(!g.allow_hid(false));
        g.readings[0].source.online = Some(true);
        assert_eq!(g.choice().0.unwrap().source.level, 5);
        g.links[1] = Some(false);
        assert!(g.choice().0.is_none());
        let mut single = Group::default();
        single.node(Transport::Ble, "Keys".into(), None, None);
        single.container_online = Some(true);
        single.candidate(Transport::Ble, false, "".into(), None, 51);
        assert_eq!(single.device("test".into()).unwrap().percent, 51);
    }

    #[test]
    fn handoff_never_promotes_old_properties_or_refreshes_the_last_gauge() {
        let mut m = crate::monitor::Monitor::default();
        let start = 1790000000;
        let row = |a, b, h, l| {
            dual(Some(a), Some(b), h, l, [3, 2, 0, 1])
                .device("handoff".into())
                .unwrap()
        };
        let first = row(true, false, 73, 100);
        let key = first.key.clone();
        m.accept(vec![first], start);
        assert_eq!(m.minimum(), Some(73));
        let old = m.history.last_sample(&key).unwrap().time;
        for (i, d) in [
            row(false, true, 5, 0),
            row(false, true, 100, 0),
            row(false, false, 5, 100),
            row(true, false, 0, 5),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(m.accept(vec![d], start + 60 * (i as i64 + 1)).is_empty());
            let d = &m.devices[0];
            assert!(!d.live() && !d.charging && !d.full && !d.inferred_full);
            assert_eq!(d.percent, 73);
            assert_eq!(d.cached_at, Some(start));
            assert_eq!(m.minimum(), None);
            assert_eq!(m.history.last_sample(&key).unwrap().time, old);
            assert_eq!(m.status()["devices"][0]["low"], false);
        }
        m.accept(vec![row(false, true, 100, 37)], start + 300);
        assert_eq!(m.minimum(), Some(37));
        m.accept(vec![row(true, false, 81, 1)], start + 360);
        assert_eq!(m.minimum(), Some(81));
    }

    #[test]
    fn sources_are_anonymous_and_independent_reports_take_precedence() {
        let g = dual(Some(true), Some(false), 45, 100, [0, 1, 2, 3]);
        let json = serde_json::to_string(&g.sources(true)).unwrap();
        assert!(
            !json.contains("Audio")
                && !json.contains("Hands-Free")
                && !json.contains("selected\":true")
        );
        assert!(json.contains("BLE") && json.contains("Classic"));
        assert!(!g.summary().contains("Hands-Free"));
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
