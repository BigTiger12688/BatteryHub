//! USB keyboard protocols sharing an unnumbered raw HID transport. Each
//! receiver selects exactly one protocol, except the shared VIA/PMO ID.
use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, opaque, product, query};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

pub(super) const SONIX: &[(u16, u16, i32)] = &[
    (0x05AC, 0x024F, 3),
    (0x0C45, 0xFEFE, 3),
    (0x0C45, 0xFDFD, 3),
    (0x342D, 0xE479, -1),
    (0x342D, 0xE411, 1),
    (0x342D, 0xE489, 2),
    (0x342D, 0xE485, -1),
    (0x342D, 0xE4BC, -1),
    (0x342D, 0xE4C2, -1),
    (0x342D, 0xE407, -1),
    (0x388D, 0x0003, -1),
    (0x0DB0, 0x0CA0, -1),
    (0x36B0, 0x30BD, -1),
    (0x342D, 0xE51A, -1),
    (0x342D, 0xE487, -1),
    (0x342D, 0xE537, -1),
    (0x19F5, 0x3245, -1),
    (0x362D, 0xD028, -1),
    (0x362D, 0xD030, -1),
    (0x362D, 0xD101, -1),
    (0x342D, 0xE49F, -1),
    (0x0DB0, 0x8A8F, -1),
    (0x373B, 0x111F, -1),
    (0x55D4, 0x0664, -1),
    (0xFFFE, 0x003D, -1),
    (0xFFFE, 0x0047, -1),
    (0x373B, 0x1053, -1),
    (0x6D66, 0x8888, -1),
    (0x373B, 0x1151, -1),
    (0x373B, 0x1193, -1),
    (0x373B, 0x11FF, -1),
    (0x6D66, 0x8572, -1),
    (0x36B0, 0x3122, -1),
    (0x342D, 0xE4C5, -1),
    (0x342D, 0xE471, -1),
    (0x19F5, 0x32F5, -1),
    (0x36B0, 0x3035, -1),
    (0x36B0, 0x3005, -1),
    (0x342D, 0xEA80, -1),
    (0x36B0, 0x2003, -1),
    (0x362D, 0xD107, -1),
    (0x388D, 2, 2), // Lofree Flow2 receiver with custom firmware
];

fn sonix_interface(vid: u16, pid: u16) -> Option<i32> {
    SONIX
        .iter()
        .find_map(|&(v, p, i)| ((v, p) == (vid, pid)).then_some(i))
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    sonix_interface(vid, pid).is_some()
        || matches!(
            (vid, pid),
            (0x19F5, 0xA011 | 0x3247)
                | (0x3837, 0x300D | 0x3033 | 0x1015)
                | (0x1A2C, 0x8FFF | 0xA034 | 0xA036)
                | (
                    0x36B0,
                    0x3071 | 0x3075 | 0x3002 | 0x3009 | 0x3004 | 0x302B | 0x3012
                )
        )
}

fn sum(r: &[u8]) -> u8 {
    r.iter().copied().fold(0, u8::wrapping_add)
}
fn flagged(v: u8) -> Option<Reading> {
    Reading::new(v & 127, v & 128 != 0)
}

pub(super) fn nuphy(d: &HidDevice) -> Option<Reading> {
    query(d, &[0, 0x55, 5, 0, 0x21, 1, 0x20], 500, |r| {
        if r.len() != 64
            || !r.starts_with(&[0xAA, 5, 0])
            || r[4..8] != [1, 0x20, 0, 0]
            || sum(&r[4..]) != r[3]
        {
            return None;
        }
        flagged(r[8])
    })
}

fn mchose(r: &[u8]) -> Option<Reading> {
    if r.len() < 41
        || !r.starts_with(&[0xAA, 5])
        || r[4] < 33
        || r[5..7] != [0, 0]
        || sum(r.get(4..8 + usize::from(r[4]))?) != r[3]
    {
        return None;
    }
    flagged(r[40])
}

fn k87(r: &[u8]) -> Option<Reading> {
    if r.len() < 29
        || r[..2] != [0x4D, 1]
        || r[3] < 20
        || r[4..6] != [0, 9]
        || r[8..12] != [0x37, 0x38, 0x23, 0x20]
        || r[18] == 0
    {
        return None;
    }
    let end = 8 + usize::from(r[3]);
    if *r.get(end)? != r[2..end].iter().fold(0, |a, b| a ^ b) {
        return None;
    }
    Reading::new(r[20], r[19] == 1)
}

pub(super) fn semico(d: &HidDevice) -> Option<Reading> {
    query(d, &[0, 0xAA, 0x55, 0xCC, 0x33, 14], 750, |r| match r {
        [0xAA, 0x55, 0xCC, 0x33, 14, pct, 1..=3, ..] => Reading::new(*pct, false),
        _ => None,
    })
}

fn sonix_reply(r: &[u8], flow: bool) -> Option<Reading> {
    if !r.starts_with(&[0x20, 1, 0]) || r.len() < 4 {
        return None;
    }
    if flow {
        if r.len() != 32 || r[4..9] != [1, b'L', b'F', b'2', 1] || r[31] != sum(&r[..31]) {
            return None;
        }
    } else if r[3] == 0 {
        return None;
    }
    Reading::new(r[3], false)
}

static STOCK: Mutex<BTreeMap<String, ()>> = Mutex::new(BTreeMap::new());
static BRIDGES: Mutex<BTreeMap<String, Bridge>> = Mutex::new(BTreeMap::new());

pub(super) fn sync(api: &HidApi) {
    let present = |key: &String| {
        api.device_list()
            .any(|i| !super::blocked(i) && opaque(i.path().to_bytes()) == *key)
    };
    if let Ok(mut m) = STOCK.lock() {
        m.retain(|k, _| present(k));
    }
    if let Ok(mut m) = BRIDGES.lock() {
        m.retain(|k, _| present(k));
    }
}

fn sonix(d: &HidDevice, info: &DeviceInfo) -> Option<Option<Reading>> {
    let vid = info.vendor_id();
    let flow = (vid, info.product_id()) == (0x388D, 2);
    let key = opaque(info.path().to_bytes());
    if flow && STOCK.lock().ok()?.contains_key(&key) {
        return None;
    }
    let mut req = [0; 33];
    req[1..3].copy_from_slice(&[0x20, 1]);
    req[32] = 0x21;
    let ask = || {
        query(d, &req, if flow { 2000 } else { 500 }, |r| {
            (r.len() >= 4 && r.starts_with(&[0x20, 1, 0])).then(|| r.to_vec())
        })
    };
    let r = ask().or_else(ask)?;
    if flow {
        if r.len() != 32 || r[5..9] != [b'L', b'F', b'2', 1] {
            STOCK.lock().ok()?.insert(key, ());
            return None;
        }
        return sonix_reply(&r, true).map(Some);
    }
    if r[3] != 0 || vid != 0x0C45 {
        return Some(sonix_reply(&r, false));
    }
    let page = |addr: u8| {
        query(
            d,
            &[0, 0xAA, 16, 24, addr, 0, 0, u8::from(addr != 0)],
            500,
            |r| (r.len() >= 32 && r.starts_with(&[0x55, 16, 24, addr, 0])).then(|| r.to_vec()),
        )
    };
    let info = page(0)?;
    page(24)?;
    if info[24] > 3 || info[25] == 0 {
        return None;
    }
    Reading::new(info[25], info[26] != 0).map(Some)
}

fn pmo_name(pid: u16) -> Option<&'static str> {
    Some(match pid {
        0x3009 => "WAVE 75",
        0x3004 => "Aurora 80",
        0x302B => "PMO P75",
        0x3012 => "PMO 80",
        _ => return None,
    })
}

fn pmo(d: &HidDevice, pid: u16, size: u16) -> Option<(u16, Reading)> {
    let ask = |cmd: u8| {
        let len = if cmd == 0x30 { 24 } else { size as u8 - 9 };
        query(d, &[0, 0xAA, cmd, 0, 0, len], 600, |r| {
            (r.len() > 8 && r.starts_with(&[0xAA, cmd, 0, 0]) && r[7] == 0x55).then(|| r.to_vec())
        })
    };
    let start = ask(16).or_else(|| ask(16));
    let result = start.and_then(|s| {
        let model = if pid == 0x3002 && s.len() > 12 && s[9..11] == [0xB0, 0x36] {
            u16::from_le_bytes([s[11], s[12]])
        } else {
            pid
        };
        Some((model, Reading::new(ask(0x30)?[8], false)?))
    });
    // CLOSE is mandatory even if OPEN or the battery read timed out.
    ask(17);
    result
}

#[derive(Default)]
struct Bridge {
    via: Option<bool>,
    misses: u8,
    next: Option<Instant>,
    paired: Option<u16>,
}
impl Bridge {
    fn miss(&mut self) {
        self.misses = self.misses.saturating_add(1);
        if self.misses >= 6 {
            self.via = None;
        }
        let secs = if self.via.is_some() {
            20
        } else {
            (30u64 << (self.misses - 1).min(4)).min(300)
        };
        self.next = Some(Instant::now() + Duration::from_secs(secs));
    }
}
fn bridge(d: &HidDevice, info: &DeviceInfo, size: u16) -> Option<(u16, Reading)> {
    let pid = info.product_id();
    let mut bridges = BRIDGES.lock().ok()?;
    let b = bridges.entry(opaque(info.path().to_bytes())).or_default();
    if b.next.is_some_and(|at| at > Instant::now()) {
        return None;
    }
    let first = b.via.unwrap_or_else(|| {
        pid == 0x3002
            && info
                .product_string()
                .unwrap_or_default()
                .to_ascii_uppercase()
                .contains("URX")
    });
    for via in [first, !first] {
        if (via && pid != 0x3002) || b.via.is_some_and(|p| p != via) {
            continue;
        }
        let result = if via {
            (0..2).find_map(|_| {
                query(d, &[0, 8, 0, 7], 600, |r| match r {
                    [8, 0, 7, pct @ 1..=100, ..] if r.len() >= 9 => {
                        Some((pid, Reading::new(*pct, false)?))
                    }
                    _ => None,
                })
            })
        } else {
            pmo(d, pid, size)
        };
        if let Some((model, r)) = result {
            b.via = Some(via);
            b.next = None;
            b.misses = 0;
            if pmo_name(model).is_some() {
                b.paired = Some(model);
            }
            return Some((b.paired.unwrap_or(model), r));
        }
    }
    b.miss();
    None
}

fn rainy(r: &[u8]) -> Option<Reading> {
    match r {
        [0xBE, 0xBB, 6, pct, charge, _, ..] => Reading::new(*pct, *charge != 0),
        _ => None,
    }
}

#[derive(Default)]
struct Halo {
    stage: u8,
    charge: bool,
    pct: u8,
    start: Option<Instant>,
}
impl Halo {
    fn consume(&mut self, r: &[u8]) -> Option<Reading> {
        let [3, code, 0] = r else { return None };
        if self
            .start
            .is_some_and(|s| s.elapsed() > Duration::from_millis(500))
        {
            self.stage = 0;
        }
        match (self.stage, *code) {
            (_, 15) => {
                self.stage = 1;
                self.start = Some(Instant::now())
            }
            (_, 7) => {
                self.charge = self.stage == 1;
                self.stage = 2;
                self.start = Some(Instant::now())
            }
            (2, 8..=14) => {
                self.pct = (*code - 8) << 4;
                self.stage = 3
            }
            (3, 16..=31) => {
                self.pct |= *code - 16;
                self.stage = 4
            }
            (4, 0) => {
                self.stage = 0;
                return Reading::new(self.pct, self.charge);
            }
            _ => self.stage = 0,
        }
        None
    }
}

pub(super) fn due(info: &DeviceInfo, seconds: u64) -> bool {
    static NEXT: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
    let Ok(mut next) = NEXT.lock() else {
        return false;
    };
    let key = opaque(info.path().to_bytes());
    let now = Instant::now();
    next.retain(|_, t| *t > now);
    if next.contains_key(&key) {
        return false;
    }
    next.insert(key, now + Duration::from_secs(seconds));
    true
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let (i, o, _) = lengths(info)?;
    let iface = info.interface_number();
    let open = || info.open_device(api).ok();
    let mut name = product(info, "Wireless keyboard");
    let mut key = format!("keyboard:{vid:04X}:{pid:04X}");
    let mut cable = false;
    let level = match (vid, pid, usage, i, o) {
        (0x19F5, 0xA011, (1, 0), 65, 65) if iface == 1 => {
            cable = true;
            name = "NuPhy WH80".into();
            nuphy(&open()?)?
        }
        (0x19F5, 0x3247, (12, 1), 3, _) if iface == 1 => {
            name = "NuPhy Halo96 V2".into();
            let mut halo = Halo::default();
            return super::events::sample(api, info, 800, move |r| {
                Some(
                    halo.consume(r)?
                        .device(key.clone(), &name, "keyboard", false),
                )
            });
        }
        (0x3837, 0x300D | 0x3033, (1, 0) | (0xFF31, 0x74), 65, 65) if due(info, 600) => {
            if pid == 0x300D {
                name = "MCHOSE Mix 87-III".into();
            }
            let d = open()?;
            let ask = || query(&d, &[0, 0x55, 5, 0, 56, 56], 500, mchose);
            ask().or_else(ask)?
        }
        (0x3837, 0x1015, (0xFF80, 1), 64, 64) if due(info, 180) => {
            name = "MCHOSE K87 V3".into();
            query(&open()?, &[0x4D, 1, 1, 0, 0, 9, 0, 0, 8], 500, k87)?
        }
        (0x1A2C, _, (0xFF02, 2), 65, 65) if iface == 0 => {
            cable = pid != 0x8FFF;
            key = "semico:8FFF".into();
            if cable {
                name = if pid == 0xA034 {
                    "Attack Shark X98"
                } else {
                    "AJAZZ AK820 Max Plus"
                }
                .into();
            }
            semico(&open()?)?
        }
        (0x36B0, 0x3071 | 0x3075, (0xFF60, 0x61), 256.., 256..) => {
            cable = pid == 0x3075;
            name = "Wobkey Rainy75 V2".into();
            key = "wobkey:3071".into();
            super::gaming::pooled(api, info, |d, fresh| {
                if fresh {
                    d.write(&[0, 0xBE, 0x93, 5, 1, 0xED]).ok()?;
                }
                let mut value = None;
                let mut frame = [0; 1024];
                for _ in 0..64 {
                    let n = d.read_timeout(&mut frame, 30).ok()?;
                    if n == 0 {
                        break;
                    }
                    value = rainy(&frame[..n]).or(value);
                }
                Some(value.or_else(|| super::read_until(d, 4000, rainy)))
            })??
        }
        (0x36B0, _, (0xFF60, 0x61), 33 | 65, _)
            if iface == 1 && i == o && (pmo_name(pid).is_some() || (pid == 0x3002 && i == 33)) =>
        {
            cable = pid != 0x3002;
            let (model, level) = bridge(&open()?, info, i)?;
            if let Some(board) = pmo_name(model) {
                name = board.into();
            }
            key = format!("via:36B0:{model:04X}");
            level
        }
        (_, _, (0xFF60, 0x61), 33, 33)
            if sonix_interface(vid, pid).is_some_and(|n| n < 0 || n == iface) =>
        {
            if name.eq_ignore_ascii_case("F99 MAX Dongle") {
                return None;
            }
            if (vid, pid) == (0x388D, 2)
                && !api.device_list().any(|s| {
                    (
                        s.vendor_id(),
                        s.product_id(),
                        s.interface_number(),
                        s.usage_page(),
                        s.usage(),
                    ) == (vid, pid, 0, 1, 0)
                        && !super::blocked(s)
                        && lengths(s) == Some((64, 64, 0))
                })
            {
                return None;
            }
            match sonix(&open()?, info)? {
                Some(r) => r,
                None => {
                    return Some(Device {
                        key,
                        name,
                        kind: "keyboard".into(),
                        via: super::WIRELESS.into(),
                        connected: false,
                        ..Device::default()
                    });
                }
            }
        }
        _ => return None,
    };
    Some(level.device(key, &name, "keyboard", cable))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bridge_backoff_and_rainy_status() {
        let mut b = Bridge {
            via: Some(true),
            ..Bridge::default()
        };
        for _ in 0..5 {
            b.miss();
        }
        assert_eq!(b.via, Some(true));
        b.miss();
        assert!(b.via.is_none());
        assert!(b.next.unwrap() > Instant::now() + Duration::from_secs(290));
        assert!(rainy(&[0xbe, 0xbb, 6, 45, 1, 0]).unwrap().charging);
        assert!(rainy(&[0xbe, 0xbb, 6, 101, 1, 0]).is_none());
    }
    #[test]
    fn halo_requires_full_frame() {
        let mut h = Halo::default();
        for x in [15, 7, 13, 18] {
            assert!(h.consume(&[3, x, 0]).is_none());
        }
        assert_eq!(h.consume(&[3, 0, 0]), Reading::new(82, true));
        assert!(h.consume(&[3, 0, 0]).is_none());
    }
    #[test]
    fn mchose_bounds_and_checksum() {
        let mut r = [0; 64];
        r[..5].copy_from_slice(&[0xAA, 5, 0, 0, 56]);
        r[40] = 132;
        assert!(mchose(&r).is_none());
        r[3] = sum(&r[4..]);
        assert_eq!(mchose(&r), Reading::new(4, true));
        r[4] = 255;
        assert!(mchose(&r).is_none());
    }
    #[test]
    fn flow2_needs_custom_signature() {
        assert!(SONIX.len() > 40);
        let mut r = [0; 32];
        r[..4].copy_from_slice(&[32, 1, 0, 64]);
        assert!(sonix_reply(&r, true).is_none());
        assert_eq!(sonix_reply(&r, false), Reading::new(64, false));
        r[4..9].copy_from_slice(&[1, b'L', b'F', b'2', 1]);
        r[31] = sum(&r[..31]);
        assert_eq!(sonix_reply(&r, true), Reading::new(64, false));
    }
}
