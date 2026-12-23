//! Opt-in USB family detection. A match requires the complete report layout,
//! an ordinary USB product, and absence of a dedicated driver or exclusion.
use super::{
    Device, DeviceInfo, HidApi, Reading, boards, keyboards, lengths, mice, product, query,
    read_until, safety, shared, sound_pad, special, vgn,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::{LazyLock, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

type Id = (u16, u16);
type Sizes = (u16, u16, u16);

// Upstream kysona_not_compx.h. These devices have incompatible vendor commands,
// even when the interface matches a familiar CompX / Semico shape.
pub(super) const NOT_COMPX: &[u32] = &[
    0x33E40017, 0x33E42708, 0x33E42717, 0x33E43508, 0x33E43517, 0x33E43608, 0x33E43617, 0x33E43708,
    0x33E43717, 0x33E43808, 0x33E43817, 0x33E43908, 0x33E43917, 0x33E45308, 0x33E45317, 0x33E45403,
    0x33E45404, 0x33E45407, 0x33E45408, 0x33E45417, 0x33E45608, 0x33E45617, 0x33E45703, 0x33E45704,
    0x33E45707, 0x33E45708, 0x33E45717, 0x33E45803, 0x33E45804, 0x33E45807, 0x33E45808, 0x33E45817,
    0x33E45903, 0x33E45904, 0x33E45907, 0x33E45908, 0x33E45917, 0x33E46808, 0x33E46817, 0x33E47203,
    0x33E47204, 0x33E47704, 0x33E47708, 0x33E47713, 0x33E47717, 0x33E47904, 0x33E47908, 0x33E47913,
    0x33E47917, 0x33E4FFFF, 0x3554FA09, 0x35BBA009, 0x35BBA209, 0x37102402, 0x37102403, 0x37102404,
    0x37102407, 0x37102408, 0x37102502, 0x37102503, 0x37102504, 0x37102506, 0x37102507, 0x37108601,
    0x3710F003, 0x373B1028, 0x373B1029, 0x373B10D8, 0x373B10EC, 0x373B10F0, 0x373B10F1, 0x373B112D,
    0x373B1147, 0x373B1148, 0x373B1154, 0x373B1155, 0x373B1178, 0x373B1196, 0x373B11CA, 0x373B11CB,
    0x373B11DB, 0x373B11DC, 0x373B1203, 0x373B1204, 0x373B120C, 0x373B1211, 0x373B1213, 0x373B1214,
    0x373B1215, 0x373B1216, 0x373B1222, 0x373B1223, 0x373B1224, 0x373B123A, 0x373B124C, 0x373B124D,
    0x373B124F, 0x373B1251, 0x373B1261, 0x373B1262, 0x373B1263, 0x373B1264, 0x373B1268, 0x373B127B,
    0x373B1287, 0x373B1288, 0x373B128F, 0x373B1290, 0x373B1291, 0x373B1299, 0x373B129A, 0x373B129E,
    0x373B129F, 0x373B12A3, 0x373B12B1, 0x373B12CD, 0x373B12CE, 0x373B12D0, 0x373B12D1, 0x373B12D2,
    0x373B12D3, 0x373B12D4, 0x373B12D5, 0x373B12D6, 0x373B12D8, 0x373B12D9, 0x373B12DC, 0x373B12DE,
    0x373B12E1, 0x373B12E3, 0x373B12EA, 0x373B12EC, 0x373B12F1, 0x373B12F5, 0x373B1300, 0x373B1301,
    0x373B1302, 0x373B1304, 0x373B1305, 0x373B1306, 0x373B1307, 0x373B1308, 0x373B130B, 0x373B130E,
    0x373B130F, 0x373B1310, 0x373B1311, 0x373B1312, 0x373B1314, 0x373B1315, 0x373B1324, 0x373B1331,
    0x373B1332, 0x373B1337, 0x373B1338, 0x373B133C, 0x373B133D, 0x373B133E, 0x373B133F, 0x373B1343,
    0x373B1344, 0x373B1345, 0x373B1346, 0x373B1347, 0x373B1348, 0x373B134B, 0x373B134C, 0x373B134D,
    0x373B134E, 0x373B134F, 0x373B1350, 0x373B1357, 0x373B135B, 0x373B135C, 0x373B135D, 0x373B135E,
    0x373B1366, 0x373B1367, 0x373B1368, 0x373B1369, 0x373B1371, 0x373B1374, 0x373B1375, 0x373B2151,
    0x373B2152, 0x373B215E, 0x37700136, 0x37700194, 0x37700300, 0x3770F101, 0x3770F301,
];

fn never(id: Id) -> bool {
    super::scheduled::reserved(id.0, id.1)
        || matches!(
            id,
            (0 | 0x054C | 0x045E | 0x057E | 0x046D, _)
                | (_, 0xFFFF)
                | (0x0ECB, 0x20D9)
                | (0x03F0, 0x0D93)
                | (0x3554, 0xFA09 | 0xFB40)
                | (0x1915, 0xAC0B)
        )
}
pub(super) fn family((vid, pid): Id, iface: i32, usage: Id, size: Sizes) -> Option<&'static str> {
    if never((vid, pid)) {
        return None;
    }
    let incompatible = NOT_COMPX
        .binary_search(&((u32::from(vid) << 16) | u32::from(pid)))
        .is_ok();
    Some(match (usage, size) {
        ((0xFF02, 2), (17, 17, _)) if !incompatible => "compx",
        ((0xFF05, 1), (64, 64, _)) => "bitmouse",
        ((0xFF02, 2), (65, 65, _)) if iface == 0 && !incompatible => "semico",
        ((0x8C, 1), (33, 33, 1001)) => "telink",
        ((0xFF00, 1), (0, 0, 8)) if iface == 1 => "sinowealth",
        ((0xFF1C, 0x92), (64, 64, _))
            if !matches!(vid, 0x046A | 0x38EE) && (vid, pid) != (0x320F, 0x22A0) =>
        {
            "evision"
        }
        ((1, 0), (65, 65, 0)) if vid == 0x19F5 => "nuphy",
        ((0xFF0A, 1), (65, 65, _)) if !matches!(vid, 0x3434 | 0x362D) => "launcher",
        ((0xFFB2, 1), (64, 64, _)) => "icarus",
        ((0xFF02, 0), (33, 33, _)) => "cbmouse",
        ((0xFF90, 1), (64, 64, 0) | (65, 65, 0))
            if vid != 0x36F9
                && !matches!((vid, pid), (0x10D6, 0x4801 | 0x4802 | 0x16 | 0xB011)) =>
        {
            "blk"
        }
        ((0xFF90 | 0xFF82, 1), (64, 64, _)) if vid == 0x36F9 => "xiberia",
        ((0xFF13, 1), (62, 62, _)) if !matches!(vid, 0x413C | 0x03F0 | 0x0951) => "race",
        ((0xFFB5, 1), (8, 8, _)) => "raigor",
        ((0xFFFF, 0), (0, 0, 65)) => "drivercore",
        ((0xFFA0, 1), (0, 0, 74)) => "nordic",
        ((0xFF01, 16), (65, 65, _)) => "yjx",
        ((0xFF10, 1), (65, 65, 9)) => "holtek",
        _ => return None,
    })
}

fn ask(api: &HidApi, c: &DeviceInfo, family: &str) -> Option<Reading> {
    let open = || c.open_device(api).ok();
    match family {
        "compx" => {
            let d = open()?;
            if !vgn::da_link(&d, 400).allows_battery() {
                return None;
            }
            query(&d, &vgn::da_request(4), 500, mice::compx_battery)
        }
        "bitmouse" => mice::bitmouse(&open()?, 0x1216, false),
        "semico" => boards::semico(&open()?),
        "telink" => shared::telink(&open()?, c.vendor_id(), None),
        "sinowealth" => special::sino(&open()?),
        "evision" => keyboards::evision(&open()?, c, 0),
        "nuphy" => boards::nuphy(&open()?),
        "launcher" => shared::launcher(&open()?, 0x41),
        "icarus" => shared::icarus(&open()?),
        "cbmouse" => shared::cbmouse(&open()?, 0x30),
        "blk" => sound_pad::probe_blk(api, c),
        "xiberia" => sound_pad::probe_xiberia(api, c),
        "race" => sound_pad::probe_race(api, c),
        "raigor" => special::raigor(&open()?),
        "drivercore" => mice::driver_core(&open()?, false),
        "nordic" => special::nordic(&open()?, false, false),
        "yjx" => query(
            &open()?,
            &[0, 0x55, 0x30, 0xA5, 11, 0x2E, 1, 1, 1],
            800,
            |r| match r {
                [
                    0xAA,
                    0x30,
                    _,
                    _,
                    _,
                    _,
                    _,
                    _,
                    pct @ 1..=100,
                    charge @ 0..=1,
                    ..,
                ] => Reading::new(*pct, *charge == 1),
                _ => None,
            },
        ),
        "holtek" => {
            let d = open()?;
            d.send_feature_report(&[0, 0x82, 0, 0, 0, 0, 0, 0, 0])
                .ok()?;
            read_until(&d, 600, |r| {
                if r.len() < 10 || r[0] != 0x82 || r[9] == 0 {
                    return None;
                }
                Reading::new(r[8] & 127, r[8] & 128 != 0)
            })
        }
        _ => None,
    }
}

#[derive(Default)]
struct History {
    confirmed: BTreeMap<Id, String>,
    attempts: BTreeMap<Id, (Instant, u8)>,
    last: BTreeMap<Id, Device>,
    pinned: BTreeMap<Id, String>,
}
impl History {
    fn load() -> Self {
        let mut h = Self::default();
        if let Ok(text) = fs::read_to_string(crate::monitor::data_dir().join("hid-families.tsv")) {
            for line in text.lines().take(4096) {
                if let Some((id, profile)) = line.split_once('\t')
                    && let Some((v, p)) = id.split_once(':')
                    && let (Ok(v), Ok(p)) = (u16::from_str_radix(v, 16), u16::from_str_radix(p, 16))
                {
                    h.confirmed.insert((v, p), profile.to_string());
                }
            }
        }
        h
    }
    fn persist(&self) {
        let dir = crate::monitor::data_dir();
        if fs::create_dir_all(&dir).is_ok() {
            let text: String = self
                .confirmed
                .iter()
                .map(|((v, p), f)| format!("{v:04X}:{p:04X}\t{f}\n"))
                .collect();
            let _ = fs::write(dir.join("hid-families.tsv"), text);
        }
    }
    fn remove_absent(&mut self, present: &BTreeSet<Id>) {
        self.last.retain(|id, _| present.contains(id));
        self.attempts
            .retain(|id, (_, failures)| *failures > 0 || present.contains(id));
    }
    fn due(&self, id: Id, profile: &str) -> bool {
        if self.confirmed.get(&id).is_some_and(|name| name != profile) {
            return false;
        }
        let Some((last, failures)) = self.attempts.get(&id) else {
            return true;
        };
        let delay = match failures {
            0..=2 => 0,
            3 => 300,
            4 => 600,
            5 => 1200,
            _ => 3600,
        };
        last.elapsed() >= Duration::from_secs(delay.max(if profile == "evision" { 600 } else { 0 }))
    }
    fn record(&mut self, id: Id, profile: &str, ok: bool) {
        let count = self.attempts.get(&id).map_or(0, |p| p.1);
        self.attempts.insert(
            id,
            (Instant::now(), if ok { 0 } else { count.saturating_add(1) }),
        );
        if ok && self.confirmed.insert(id, profile.into()).is_none() {
            self.persist();
        }
    }
}

pub(super) fn poll(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>, excluded: &BTreeSet<Id>) {
    if !safety::EXPERIMENTAL.load(Ordering::Acquire) {
        return;
    }
    static LOG: LazyLock<Mutex<History>> = LazyLock::new(|| Mutex::new(History::load()));
    let Ok(mut log) = LOG.lock() else { return };
    let mut groups = BTreeMap::<Id, BTreeMap<&str, Vec<&DeviceInfo>>>::new();
    let mut present = BTreeSet::new();
    let mut names = BTreeMap::new();
    for c in api.device_list() {
        let id = (c.vendor_id(), c.product_id());
        present.insert(id);
        if never(id)
            || excluded.contains(&id)
            || super::matched(id.0, id.1)
            || super::custom::configured(id.0, id.1)
            || mice::family_candidate(id.0, id.1)
            || super::keychron::candidate(c)
            || safety::blocked(c)
            || !matches!(c.bus_type(), hidapi::BusType::Usb)
        {
            continue;
        }
        let name = product(c, "");
        if !name.is_empty() {
            names.insert(id, name);
        }
        let Some(size) = lengths(c) else { continue };
        let Some(f) = family(id, c.interface_number(), (c.usage_page(), c.usage()), size) else {
            continue;
        };
        if log
            .confirmed
            .get(&id)
            .or_else(|| log.pinned.get(&id))
            .is_some_and(|p| p != f)
        {
            continue;
        }
        if super::custom::native::deleted(&format!("auto:{f}")) {
            continue;
        }
        groups.entry(id).or_default().entry(f).or_default().push(c);
    }
    log.remove_absent(&present);
    let end = Instant::now() + Duration::from_secs(3);
    for (id, profiles) in groups {
        if !safety::EXPERIMENTAL.load(Ordering::Acquire) || Instant::now() >= end {
            return;
        }
        // Never guess between unrelated families on one unconfirmed product.
        if profiles.len() != 1 {
            continue;
        }
        let Some((f, interfaces)) = profiles.into_iter().next() else {
            continue;
        };
        if log.confirmed.contains_key(&id) {
            safety::detected(id.0, id.1);
        }
        if !log.due(id, f) {
            if let Some(d) = log.last.get(&id) {
                let _ = tx.send(Device {
                    replayed: true,
                    ..d.clone()
                });
            }
            continue;
        }
        let Some(name) = names.remove(&id) else {
            continue;
        };
        let reply = interfaces.into_iter().take(4).find_map(|c| {
            if safety::blocked(c)
                || super::custom::configured(id.0, id.1)
                || Instant::now() >= end
                || !safety::EXPERIMENTAL.load(Ordering::Acquire)
            {
                return None;
            }
            ask(api, c, f)
        });
        let reading = reply.filter(|r| {
            (r.percent > 0 || log.confirmed.contains_key(&id)) && !(f == "cbmouse" && r.charging)
        });
        if reply.is_some() && reading.is_none() {
            log.pinned.insert(id, f.to_owned());
        }
        log.record(id, f, reading.is_some());
        let Some(r) = reading else {
            log.last.remove(&id);
            continue;
        };
        let kind = match f {
            "semico" | "evision" | "nuphy" => "keyboard",
            "blk" | "xiberia" | "race" => "headset",
            _ => "mouse",
        };
        let mut device = r.device(
            format!("auto:{f}:{:04X}:{:04X}", id.0, id.1),
            &name,
            kind,
            false,
        );
        device = device.with_product(id);
        device.library_id = Some(format!("auto:{f}"));
        device.detail = format!("Auto-detected ({f})");
        if f == "evision" {
            log.last.insert(id, device.clone());
        }
        safety::detected(id.0, id.1);
        if tx.send(device).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusions_cover_other_vendor_firmware() {
        for pid in [0x0411, 0x0412] {
            assert!(family((0x3547, pid), 0, (0xFF90, 1), (64, 64, 0)).is_none());
        }
        assert!(NOT_COMPX.len() > 150);
        assert!(NOT_COMPX.windows(2).all(|w| w[0] < w[1]));
        for id in [
            (0x3554, 0xFA09),
            (0x1915, 0xAC0B),
            (0x0ECB, 0x20D9),
            (0x03F0, 0xD93),
            (0x057E, 1),
            (0x054C, 42),
            (0x045E, 88),
        ] {
            assert!(never(id));
        }
        assert!(family((0x373B, 0x1029), 1, (0xFF02, 2), (17, 17, 0)).is_none());
        assert!(family((0x413C, 1), 1, (0xFF13, 1), (62, 62, 0)).is_none());
        assert_eq!(
            family((0x1234, 1), 1, (0xFF02, 2), (17, 17, 0)),
            Some("compx")
        );
    }
    #[test]
    fn absence_drops_paced_sample_but_preserves_confirmed_protocol() {
        let id = (7, 12);
        let mut h = History::default();
        h.last.insert(id, Device::default());
        h.attempts.insert(id, (Instant::now(), 0));
        h.confirmed.insert(id, "evision".to_string());
        assert!(!h.due(id, "evision"));
        h.remove_absent(&BTreeSet::new());
        assert!(h.last.is_empty());
        assert!(h.due(id, "evision"));
        assert!(!h.due(id, "compx"));
    }
    #[test]
    fn failed_queries_back_off_and_never_switch_confirmed_profiles() {
        let mut h = History::default();
        let id = (1, 2);
        h.record(id, "evision", false);
        assert!(!h.due(id, "evision"));
        for _ in 0..2 {
            h.record(id, "compx", false);
        }
        assert!(!h.due(id, "compx"));
        h.attempts.get_mut(&id).unwrap().0 -= Duration::from_secs(301);
        assert!(h.due(id, "compx"));
        h.confirmed.insert(id, "drivercore".into());
        assert!(!h.due(id, "compx"));
    }
}
