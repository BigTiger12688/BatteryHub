//! Shared wire formats. IDs come from upstream vendor tables; product and
//! transport checks precede all HID traffic, including sibling collections.
mod ajazz;
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, mice, product, query, read_until,
    special::{feature, sibling},
    vgn,
};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    sync::mpsc::Sender,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const RONGYUAN: &[u32] = &[
    0x046A012F, 0x0DB0197E, 0x0DB08E9A, 0x145F0376, 0x145F038D, 0x14A5C045, 0x25AA2008, 0x25AA4008,
    0x25AA4018, 0x31514011, 0x31514014, 0x31514017, 0x31514021, 0x31514027, 0x3151402D, 0x31514038,
    0x31515006, 0x31515007, 0x31515008, 0x31515020, 0x31515026, 0x3151502B, 0x31515031, 0x31515037,
    0x31515038, 0x3151503D, 0x3151503F, 0x31515040, 0x31515042, 0x31515045, 0x3151504B, 0x3151504E,
    0x31515050, 0x31515052, 0x31515055, 0x3151505A, 0x342DE3E0, 0x342DE3E1, 0x342DE3E2, 0x342DE3E6,
    0x342DE3E7, 0x342DE3E8, 0x342DE3F5, 0x342DE3F6, 0x342DE3F7, 0x342DE3FB, 0x342DE3FC, 0x342DE3FD,
    0x347AA302, 0x347AA305, 0x374AA205, 0x374AA217, 0x374AA220, 0x374AA223, 0x374AA226, 0x374AA229,
    0x374AA234, 0x374AA237, 0x374AA251, 0x374AA263, 0x374AA268, 0x374AA272, 0x374AA311, 0x374AA314,
    0x374AA319, 0x374AA322, 0x374AA329, 0x374AA340, 0x374AA355, 0x379A1804, 0x379A1806, 0x379A1807,
    0x38A90002, 0x38EE0000, 0x38EE0002, 0x38EE0004, 0x38EE0039, 0x391D1A04, 0x391D1A08, 0x391D1A0E,
    0x391D1A13, 0x391D1A25, 0x391D1A2B, 0x391D1A34, 0x391D2017, 0x391D2A05,
];
const BITMOUSE: &[u16] = &[
    0x1154, 0x1155, 0x11DB, 0x11DC, 0x1211, 0x1213, 0x1214, 0x1215, 0x1216, 0x1222, 0x1223, 0x1224,
    0x123A, 0x124C, 0x124D, 0x124F, 0x1251, 0x1263, 0x1264, 0x1268, 0x127B, 0x1287, 0x1288, 0x128F,
    0x1290, 0x1291, 0x1299, 0x129A, 0x129E, 0x12A3, 0x12B1, 0x12CD, 0x12CE, 0x12D0, 0x12D1, 0x12D2,
    0x12D8, 0x12D9, 0x12DC, 0x12DE, 0x12E1, 0x12E3, 0x12EA, 0x12EC, 0x12F1, 0x12F5, 0x1300, 0x1301,
    0x1302, 0x1304, 0x1305, 0x1306, 0x1307, 0x1308, 0x130B, 0x130E, 0x130F, 0x1310, 0x1311, 0x1312,
    0x1314, 0x1315, 0x1324, 0x1331, 0x1332, 0x1337, 0x1338, 0x133C, 0x133D, 0x133E, 0x133F, 0x1343,
    0x1344, 0x1345, 0x1346, 0x1347, 0x1348, 0x134B, 0x134C, 0x134D, 0x134E, 0x134F, 0x1350, 0x1357,
    0x135B, 0x135C, 0x135D, 0x135E, 0x1366, 0x1367, 0x1368, 0x1369, 0x1371, 0x1374, 0x1375,
];
const DRIVERCORE: &[u32] = &[
    0x33E40017, 0x33E42708, 0x33E42717, 0x33E43508, 0x33E43517, 0x33E43608, 0x33E43617, 0x33E43708,
    0x33E43717, 0x33E43808, 0x33E43817, 0x33E43908, 0x33E43917, 0x33E45308, 0x33E45317, 0x33E45403,
    0x33E45404, 0x33E45407, 0x33E45408, 0x33E45417, 0x33E45608, 0x33E45617, 0x33E45703, 0x33E45704,
    0x33E45707, 0x33E45708, 0x33E45717, 0x33E45803, 0x33E45804, 0x33E45807, 0x33E45808, 0x33E45817,
    0x33E45903, 0x33E45904, 0x33E45907, 0x33E45908, 0x33E45917, 0x33E46808, 0x33E46817, 0x33E47203,
    0x33E47204, 0x33E47704, 0x33E47708, 0x33E47713, 0x33E47717, 0x33E47904, 0x33E47908, 0x33E47913,
    0x33E47917, 0x37700136, 0x37700194, 0x37700300, 0x3770F101, 0x3770F301,
];
fn id(vid: u16, pid: u16) -> u32 {
    (u32::from(vid) << 16) | u32::from(pid)
}

fn rawm_receiver(pid: u16) -> Option<bool> {
    match pid {
        0x232A | 0x232B | 0x2335 | 0x2336 | 0x233B | 0x233C | 0x2346 | 0x2347 | 0x234B => {
            Some(true)
        }
        0x2328..=0x233C | 0x233E..=0x2341 | 0x2343 | 0x2344 | 0x2348..=0x234A | 0x2352 => {
            Some(false)
        }
        _ => None,
    }
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    RONGYUAN.contains(&id(vid, pid))
        || DRIVERCORE.contains(&id(vid, pid))
        || (vid == 0x373B && BITMOUSE.contains(&pid))
        || (vid == 0x1915 && rawm_receiver(pid).is_some())
        || matches!((vid,pid),
            (0x1915,0x723|0x725|0x727|0x72D|0x734)
            | (0x248A,0xFF30|0xFF31|0xFF4C|0xFF4E)
            | (0x7768,0x6434|0x6425)
            | (0x088D,0x62E)|(0x089D,0x62F)
            | (0x25A7,0xFA07..=0xFA0A|0xFA34|0xFA48..=0xFA4A|0xFA55|0xFA99|0xFA7B|0xFA7C|0xFA7E)
            | (0x372E,0x1014|0x1015|0x1028|0x1056|0x1026|0x1033|0x103D|0x1055|0x1027|0x1029|0x105E|0x108D|0x1019|0x102A|0x101F|0x1020|0x104F)
            | (0x373B,0x10D8|0x10EC|0x10F0|0x10F1|0x112D)
            | (0x320F,0x22A0)
            | (0x1D57,0xFA60|0xFA61|0xFA65|0xFA55|0x2155|0x2015)
            | (0xA8A4|0xA8A5,0x2255)|(0xA8A5,0x2266)
            | (0x0BDA,0xFFE0|0xFFE1|0xFFE5|0xFFF2|0xFFF1)
        )
}

fn sum(r: &[u8]) -> u8 {
    r.iter().copied().fold(0u8, u8::wrapping_add)
}

fn decode_slots(r: &[u8]) -> [Option<Reading>; 2] {
    if r.len() < 7 || r[2..7].iter().all(|v| *v == 0) {
        return [None, None];
    }
    [0, 1].map(|i| {
        if r[4 + i] == 0 && r[2 + i] != 0 {
            Reading::new(r[2 + i], false)
        } else {
            None
        }
    })
}

fn slot_status(d: &HidDevice, len: usize) -> Option<Vec<u8>> {
    for n in 0..3 {
        if n != 0 {
            thread::sleep(Duration::from_millis(100));
        }
        if let Some(r) = feature(d, len, &[0, 0xF7], 20)
            && r.len() >= 7
            && r[2..7].iter().any(|&b| b != 0)
        {
            return Some(r);
        }
    }
    None
}

// 3151 docks can relay GET_INFO to the mouse. F6 selects an internal slot
// for the next read. Never change routing while a keyboard is connected.
fn mouse_id(d: &HidDevice, len: usize, status: &[u8]) -> Option<u32> {
    if len < 9 || !matches!(status, [0, _, _, 1..=100, 1..=255, 0, _, ..]) {
        return None;
    }
    let send = |msg: &[u8]| {
        let mut data = vec![0; len];
        data[..msg.len()].copy_from_slice(msg);
        d.send_feature_report(&data).ok()
    };
    let wait = |idx: usize| {
        for _ in 0..5 {
            thread::sleep(Duration::from_millis(100));
            let r = feature(d, len, &[0, 0xF7], 10)?;
            if *r.get(4)? == 0 || *r.get(5)? != 0 {
                return None;
            }
            if *r.get(idx)? == 1 {
                return Some(());
            }
        }
        None
    };
    send(&[0, 0xF6, 5])?;
    wait(6)?;
    send(&[0, 0x8F, 0, 0, 0, 0, 0, 0, 0x70])?;
    wait(1)?;
    let result = feature(d, len, &[0, 0xFC], 10)?;
    if result.get(1) != Some(&0x8F) {
        return None;
    }
    let n = u32::from_le_bytes(result.get(2..6)?.try_into().ok()?);
    (!matches!(n, 0 | u32::MAX)).then_some(n)
}

fn slot_name(v: u16, p: u16, kind: &str, raw: &str, model: Option<u32>, asked: bool) -> String {
    let brand = raw
        .split_whitespace()
        .filter(|word| {
            !matches!(
                word.to_ascii_lowercase().as_str(),
                "2.4g"
                    | "2.4ghz"
                    | "8k"
                    | "4k"
                    | "2k"
                    | "1k"
                    | "receiver"
                    | "wireless"
                    | "dongle"
                    | "usb"
                    | "keyboard"
                    | "mouse"
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    let lower = raw.to_ascii_lowercase();
    match (v, p, kind) {
        (0x3151, 0x5038, "keyboard") => return "MonsGeek keyboard".into(),
        (0x3151, 0x5006, "keyboard") if lower.contains("akko") => return "Akko Air 01".into(),
        (0x3151, _, "mouse") => match model {
            Some(1754 | 3767) => return "AJAZZ AJ159 PRO".into(),
            Some(1755 | 3346 | 3806) => return "AJAZZ AJ159 APEX".into(),
            Some(3407) => return "AJAZZ AJ159P MC PRO".into(),
            Some(1851 | 3766) => return "AJAZZ AJ179 PRO".into(),
            Some(1852 | 3849) => return "AJAZZ AJ179 APEX".into(),
            Some(3441) => return "AJAZZ AJ179P MC PRO".into(),
            _ if p == 0x402D && (brand.is_empty() || lower.contains("attack shark")) => {
                return "Attack Shark R3".into();
            }
            _ => (),
        },
        _ => (),
    }
    if !raw.is_empty()
        && !["receiver", "dongle", "2.4g"]
            .iter()
            .any(|s| lower.contains(s))
    {
        raw.into()
    } else if brand.is_empty() || (asked && kind == "mouse") {
        format!("Wireless {kind}")
    } else {
        format!("{brand} wireless {kind}")
    }
}

pub(super) fn poll_slots(api: &HidApi, tx: &Sender<Device>) {
    ajazz::poll(api, tx);
    static PREVIOUS: Mutex<BTreeMap<String, (Option<u32>, u8)>> = Mutex::new(BTreeMap::new());
    let mut seen = BTreeMap::new();
    for c in api.device_list() {
        let (v, p) = (c.vendor_id(), c.product_id());
        if !RONGYUAN.contains(&id(v, p))
            || vgn::model(v, p).is_some()
            || super::blocked(c)
            || (c.interface_number(), c.usage_page(), c.usage()) != (2, 0xFFFF, 2)
        {
            continue;
        }
        let Some((_, _, len @ 7..=128)) = lengths(c) else {
            continue;
        };
        let Ok(d) = c.open_device(api) else { continue };
        let Some(r) = slot_status(&d, usize::from(len)) else {
            continue;
        };
        let [keyboard, mouse] = decode_slots(&r);
        let path = super::opaque(c.path().to_bytes());
        let (mut model, mut tries) = (None, 0);
        if v == 0x3151 && mouse.is_some() {
            if let Ok(cache) = PREVIOUS.lock() {
                (model, tries) = cache.get(&path).copied().unwrap_or_default();
            }
            if model.is_none() && r[4] != 0 && tries < 3 && len >= 9 {
                model = mouse_id(&d, usize::from(len), &r);
                tries += 1;
            }
            seen.insert(path.clone(), (model, tries));
        }
        for (kind, level) in [("keyboard", keyboard), ("mouse", mouse)] {
            let Some(level) = level else {
                continue;
            };
            let name = slot_name(v, p, kind, &product(c, ""), model, tries > 0);
            if tx
                .send(
                    level
                        .device(
                            format!("rongyuan:{v:04X}:{p:04X}:{kind}:{path}"),
                            &name,
                            kind,
                            false,
                        )
                        .with_product((v, p)),
                )
                .is_err()
            {
                return;
            }
        }
    }
    if let Ok(mut cache) = PREVIOUS.lock() {
        *cache = seen;
    }
}

pub(super) fn launcher(d: &HidDevice, op: u8) -> Option<Reading> {
    let mut req = [0u8; 65];
    req[1] = op;
    req[3] = 0x81;
    req[4] = 1;
    req[64] = 0xA1u8.wrapping_sub(sum(&req[1..64]));
    query(d, &req, 600, |r| {
        if r.len() != 64
            || r[0] != op
            || r[2..4] != [0x8C, 1]
            || (op == 0x41 && sum(r) != 0xA1)
            || (op == 1 && r[6] == 0)
        {
            return None;
        }
        Reading::new(r[6], r[5] != 0)
    })
}

pub(super) fn telink(d: &HidDevice, vid: u16, model: Option<u16>) -> Option<Reading> {
    let r = feature(d, 21, &[0x51, 6], 80)?;
    if r.len() < 13
        || !r.starts_with(&[0x51, 6, 1])
        || u16::from_le_bytes([r[4], r[5]]) != vid
        || model.is_some_and(|p| p != u16::from_le_bytes([r[6], r[7]]))
        || r[12] > 1
    {
        return None;
    }
    if r[10] & 7 > 1 || (r[10] & 7 == 1 && r[10] & 8 == 0) {
        return None;
    }
    Reading::new(r[11], r[12] == 1)
}

pub(super) fn icarus(d: &HidDevice) -> Option<Reading> {
    query(d, &[6, 5], 700, |r| {
        if r.starts_with(&[6, 5, 0x26]) {
            Reading::new(*r.get(13)?, false)
        } else {
            None
        }
    })
}
pub(super) fn cbmouse(d: &HidDevice, op: u8) -> Option<Reading> {
    query(d, &[0, op, 0, u8::from(op == 0x30)], 700, |r| {
        if r.len() < 32 || !r.starts_with(&[op, 0]) || r[31] != sum(&r[4..31]) || r[14] == 0 {
            return None;
        }
        Reading::new(r[13], if op == 0x30 { r[12] == 1 } else { r[12] != 0 })
    })
}

fn power_percent(r: &[u8]) -> Option<Reading> {
    let plausible = |pos: usize| {
        let level = *r.get(pos)?;
        let charge = *r.get(pos + 1)?;
        if level == 0 || charge > 1 {
            return None;
        }
        Reading::new(level, charge == 1)
    };
    // Some unnumbered input reports lose the ID byte. An older variant
    // also omits the byte immediately before the power field.
    if r.first() == Some(&4)
        && r.len() >= 7
        && let Some(value) = plausible(5).or_else(|| plausible(4))
    {
        return Some(value);
    }
    if r.get(1) == Some(&4) {
        plausible(6)
    } else {
        None
    }
}

fn areson_level(r: &[u8], pid: u16) -> Option<Reading> {
    if r.len() < 17 {
        return None;
    }
    // Even FA99 may respond with a checksummed 0..10 level. Prefer this
    // unambiguous format over treating it as an ordinary percentage.
    if r.starts_with(&[9, 4, 0]) && r[6] <= 10 && sum(r) == 0x55 {
        return Reading::new(r[6] * 10, r[7] != 0);
    }
    if pid == 0xFA99 {
        power_percent(r)
    } else {
        None
    }
}

fn areson(api: &HidApi, c: &DeviceInfo, pid: u16) -> Option<Reading> {
    let feature = sibling(api, c, 0xFF02, Some(2))?;
    if !(17..=1024).contains(&lengths(feature)?.2) || feature.interface_number() != 1 {
        return None;
    }
    let d = c.open_device(api).ok()?;
    let ctrl = feature.open_device(api).ok()?;
    for attempt in 0..2 {
        if attempt != 0 {
            thread::sleep(Duration::from_millis(200));
        }
        ctrl.send_feature_report(&vgn::da_request(4)).ok()?;
        if let Some(reading) = read_until(&d, 1800, |r| areson_level(r, pid)) {
            return Some(reading);
        }
    }
    None
}

#[derive(Default)]
struct PowerReply {
    reading: Option<Reading>,
    verified: bool,
}
impl PowerReply {
    fn consider(&mut self, r: &[u8]) {
        let Some(value) = power_percent(r) else {
            return;
        };
        let verified = r.len() >= 17 && sum(&r[..17]) == 0x55;
        if self.reading.is_none() || (verified && !self.verified) {
            self.reading = Some(value);
            self.verified = verified;
        }
    }
    fn finish(self, pid: u16) -> Option<Reading> {
        let mut reading = self.reading?;
        if pid == 0xFA7E {
            reading.percent = reading.percent.saturating_mul(10).min(100);
        }
        Some(reading)
    }
}

// XD5 has several firmware layouts. Query the vendor feature endpoint
// once, collect replies on the same handle and its FF01 sibling, then
// check the feature itself. Never open keyboard or pointer input reports.
fn fantech(api: &HidApi, c: &DeviceInfo, input: u16, feature: u16) -> Option<Reading> {
    let ctrl = c.open_device(api).ok()?;
    let sibling_reader = if (c.usage_page(), c.usage()) != (0xFF01, 0) {
        sibling(api, c, 0xFF01, Some(0))
            .filter(|s| {
                s.interface_number() == c.interface_number()
                    && lengths(s).is_some_and(|l| (7..=1024).contains(&l.0))
            })
            .and_then(|info| info.open_device(api).ok())
    } else {
        None
    };
    let readers = [
        (7..=1024).contains(&input).then_some(&ctrl),
        sibling_reader.as_ref(),
    ];
    let mut best = PowerReply::default();
    ctrl.send_feature_report(&vgn::da_request(4)).ok()?;
    let end = Instant::now() + Duration::from_millis(500);
    if readers.iter().all(Option::is_none) {
        thread::sleep(Duration::from_millis(40));
    } else {
        let mut buf = [0; 1024];
        'listen: while !best.verified {
            for reader in readers.into_iter().flatten() {
                let Some(wait) = end.checked_duration_since(Instant::now()) else {
                    break 'listen;
                };
                let Ok(n) = reader.read_timeout(&mut buf, wait.as_millis().clamp(1, 40) as i32)
                else {
                    break 'listen;
                };
                best.consider(&buf[..n]);
            }
        }
    }
    if !best.verified {
        let mut buf = vec![0; usize::from(feature)];
        buf[0] = 8;
        if let Ok(n) = ctrl.get_feature_report(&mut buf)
            && let Some(r) = buf.get(..n)
        {
            best.consider(r)
        }
    }
    best.finish(c.product_id())
}

fn piao_data(r: &[u8], cmd: u8, sub: u8) -> Option<u8> {
    if r.len() < 8 || r[0] != 3 || r[2] != 0 || r[4] != 0 || r[3] == 0 {
        return None;
    }
    let offset = if r[5] == cmd {
        7
    } else if [sub, sub & 15, sub & 127].contains(&r[5]) {
        6
    } else {
        return None;
    };
    r.get(offset..offset + usize::from(r[3]))?.first().copied()
}
fn ipi(d: &HidDevice, key: String, wired: bool) -> Option<Device> {
    let ask = |cmd, sub| {
        let packet = |cmd, sub| {
            [
                3,
                0x50u8.wrapping_add(cmd).wrapping_add(sub),
                0x50,
                0,
                0,
                cmd,
                sub,
            ]
        };
        d.send_feature_report(&packet(cmd, sub)).ok()?;
        for n in 0..6 {
            if n == 3 && cmd == 0x4F {
                // Read link status again. This also wakes a sleeping link.
                d.send_feature_report(&packet(0x47, 0)).ok()?;
            }
            thread::sleep(Duration::from_millis(120));
            let mut r = [0; 64];
            r[0] = 3;
            if let Ok(n) = d.get_feature_report(&mut r)
                && let Some(value) = piao_data(r.get(..n)?, cmd, sub)
            {
                return Some(value);
            }
        }
        None
    };
    let mut out = Device {
        key,
        name: "IPI PIAO wireless mouse".into(),
        kind: "mouse".into(),
        via: if wired { super::CABLE } else { super::WIRELESS }.into(),
        grace_sec: 600,
        ..Device::default()
    };
    if !wired && ask(0x47, 0)? == 0 {
        out.connected = false;
    } else if let Some(level) = ask(0x4F, 0x81) {
        if level & 127 > 100 {
            return None;
        }
        out.percent = i32::from(level & 127);
        out.charging = level & 128 != 0;
    } else {
        out.asleep = true
    }
    Some(out)
}

fn darmoshark(d: &HidDevice, model: u16) -> Option<Reading> {
    let start = Instant::now();
    let ask = |op: u8, limit: Instant| {
        let end = limit.min(Instant::now() + Duration::from_millis(500));
        if Instant::now() >= end {
            return None;
        }
        d.send_feature_report(&[0x51, op]).ok()?;
        while Instant::now() < end {
            let mut event = [0; 33];
            if d.read_timeout(&mut event, 20).is_ok_and(|n| n >= 3) && event[..3] == [0x54, 0xE4, 2]
            {
                return None;
            }
            let mut r = [0; 1001];
            r[0] = 0x51;
            if let Ok(n) = d.get_feature_report(&mut r)
                && n >= 12
                && r[..2] == [0x51, op]
            {
                return Some(r);
            }
        }
        None
    };
    for ms in [300, 1000] {
        let limit = start + Duration::from_millis(ms);
        if let Some(b) = ask(3, limit)
            && b[3..5] == [0x8A, 0x24]
            && b[5..7] == model.to_le_bytes()
            && b[7] != 0
            && let Some(r) = ask(6, limit)
            && r[2] == 1
            && r[4..6] == [0x8A, 0x24]
            && r[6..8] == model.to_le_bytes()
            && let Some(reading) = Reading::new(r[11], false)
        {
            return Some(reading);
        }
    }
    None
}

fn piao(d: &HidDevice, pid: u16, wireless: bool) -> Option<Reading> {
    let rk = matches!(pid, 0x1019 | 0x102A | 0x101F | 0x1020 | 0x104F);
    let ask = |cmd, sub| {
        let mut q = [3, 0, 0x50, 0, if rk { 2 } else { 0 }, cmd, sub];
        q[1] = sum(&q[2..]);
        let r = feature(d, 64, &q, 80)?;
        if r.len() < 8 || r[2] != 0 || r[4] != q[4] || (rk && r[5] != 1) || r[3] == 0 {
            return None;
        }
        let offset = 6;
        if offset + usize::from(r[3]) > r.len() {
            return None;
        }
        Some(r[offset])
    };
    if wireless && !rk && ask(0x47, 0)? == 0 {
        return None;
    }
    let value = ask(0x4F, 0x81)?;
    Reading::new(value & 127, value & 128 != 0)
}

fn aula_x9(d: &HidDevice) -> Option<Reading> {
    let mut down = false;
    let mut ask = |op: u8, timeout| {
        d.write(&[4, 0, 0, op]).ok()?;
        read_until(d, timeout, |r| {
            if r.starts_with(&[4, 0xAA, 0, 0xAA]) && matches!(r.get(8), Some(0 | 255)) {
                down = r[8] == 0;
            }
            if !r.starts_with(&[4, 0, 0, op, 0, 0, 0, 0]) {
                return None;
            }
            Some(r.to_vec())
        })
    };
    let status = ask(1, 450).and_then(|_| ask(0x1A, 350));
    ask(2, 200);
    let r = status?;
    if down || r.len() < 10 || r[8] == 0 || r[9] > 2 {
        return None;
    }
    Reading::new(r[8], r[9] != 0)
}

fn xenta(r: &[u8], cable: bool) -> Option<Reading> {
    match r {
        [3, model, 0x40 | 0x41, state @ 1..=3, pct, ..] if *model != 0 => {
            let level = if *state == 2 {
                100
            } else if matches!(model, 0x10 | 0xB3) {
                pct.checked_mul(10)?
            } else {
                *pct
            };
            if level == 0 {
                return None;
            }
            Reading::new(level, cable || *state == 3)
        }
        _ => None,
    }
}

#[derive(Default)]
struct XentaStatus {
    previous: Option<[u8; 5]>,
    candidate: Option<i32>,
    confirmed: Option<(Instant, i32)>,
}
impl XentaStatus {
    fn feed(&mut self, pid: u16, frame: &[u8]) -> Option<Device> {
        let r: [u8; 5] = frame.get(..5)?.try_into().ok()?;
        if r[0] != 3 || !matches!(r[2], 0x40 | 0x41) {
            return None;
        }
        let agreed = self.previous.replace(r) == Some(r);
        let cable = matches!(pid, 0xFA55 | 0x2155 | 0x2015);
        let name = match r[1] {
            0x73 => "Inphic IN10R MAX",
            0x74 => "Inphic IN10 MAX",
            0x3D | 0x30 | 0x50 => "Delux M900 Pro",
            0x55 => "Attack Shark X11",
            7 => "Attack Shark X11 SE",
            0xBE => "Attack Shark X11 Pro",
            2 => "Attack Shark X8 SE",
            6 => "Attack Shark X8 Plus",
            8 => "Attack Shark X8 Pro",
            0x4E => "Attack Shark X3 Max",
            0xE5 => "Attack Shark V3 Pro",
            0x24 => "Attack Shark V6",
            0x47 => "IO Nova SE",
            0x10 => "Attack Shark X6 / R1",
            0xB3 => "Press Play Atlas",
            _ => "Wireless mouse",
        };
        let mut d = Device {
            key: format!("xenta:{pid:04X}"),
            name: name.into(),
            kind: "mouse".into(),
            via: if cable { super::CABLE } else { super::WIRELESS }.into(),
            grace_sec: 1800,
            ..Device::default()
        };
        if pid == 0xFA60 && r[..3] == [3, 0, 0x40] {
            let pct = match r[3] {
                0x13 => 25,
                0x33 => 50,
                0x73 => 75,
                0xF3 => 100,
                _ => return None,
            };
            if self.candidate.replace(pct) == Some(pct) {
                self.confirmed = Some((Instant::now(), pct));
            }
            let (at, p) = self.confirmed?;
            if at.elapsed() > Duration::from_secs(45) {
                return None;
            }
            d.name = "ARDOR GAMING Fury V2".into();
            d.percent = p;
        } else if pid == 0xFA65 && matches!(r[1], 0x30 | 0x50) {
            match r[3] {
                2 => d.percent = 100,
                3 => {
                    d.charging = true;
                    if r[4] <= 100 {
                        d.percent = r[4].into();
                    }
                }
                1 if agreed && (1..=100).contains(&r[4]) => d.percent = r[4].into(),
                _ => return None,
            }
        } else if cable || matches!(r[3], 2 | 3) {
            d.charging = true;
            if !cable && r[3] == 2 {
                d.percent = 100
            }
            if pid == 0x2015 && (1..=100).contains(&r[4]) {
                d.percent = r[4].into()
            }
        } else if agreed {
            d.percent = xenta(&r, cable)?.percent.into();
        } else {
            return None;
        }
        Some(d)
    }
}

// A receiver and its ESB child have distinct event streams. Discard partial
// frames at the end of each bounded transaction, including any unrelated JSON.
#[derive(Default)]
struct Stream(Vec<u8>);
impl Stream {
    fn feed(&mut self, r: &[u8], child: bool) -> Option<serde_json::Value> {
        let r = if child { r.strip_prefix(&[0xC0])? } else { r };
        let size = *r.first()?;
        if size & 0xC0 != 0x80 {
            return None;
        }
        self.0.extend_from_slice(r.get(1..=usize::from(size & 63))?);
        if self.0.len() > 8192 {
            self.0.clear();
            return None;
        }
        loop {
            let index = self.0.windows(4).position(|p| p == [255; 4])?;
            let h = index + 4;
            let cmd = *self.0.get(h)?;
            let len = (usize::from(cmd & 0xF0) << 4) | usize::from(*self.0.get(h + 1)?);
            if len < 2 {
                self.0.drain(..h);
                continue;
            }
            let body = self.0.get(h + 2..h + len)?;
            let value = match cmd & 15 {
                2 => serde_json::from_slice(body.split(|b| *b == 0).next()?).ok(),
                11 if body.len() >= 3 && body[0] == 0x17 => {
                    Some(serde_json::json!({"battery":body[1],"chr":body[2]}))
                }
                _ => None,
            };
            self.0.drain(..h + len);
            if value.is_some() {
                return value;
            }
        }
    }
}
fn rawm(d: &HidDevice, pid: u16, rx: bool) -> Option<Device> {
    let end = Instant::now() + Duration::from_millis(1200);
    let ask = |child: bool| {
        let send = |event: &[u8]| {
            let mut q = vec![0];
            if child {
                q.push(0xC0);
            }
            q.push(0x80 | event.len() as u8);
            q.extend_from_slice(event);
            d.write(&q).ok()
        };
        let mut info = vec![1, 13, 3, 0, 0];
        info.extend_from_slice(
            &SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs()
                .to_le_bytes(),
        );
        send(&info)?;
        let mut stream = Stream::default();
        while Instant::now() < end {
            send(&[14, 4, 0, 0])?;
            if let Some(v) = read_until(d, 80, |r| stream.feed(r, child)) {
                return Some(v);
            }
        }
        None
    };
    let mut value = ask(false)?;
    if rx {
        value = ask(true)?;
    }
    let pct = u8::try_from(value.get("battery")?.as_u64()?).ok()?;
    let id = value
        .get("pi")
        .and_then(|p| p.as_u64())
        .and_then(|v| u16::try_from(v).ok())
        .filter(|v| *v > 0)
        .unwrap_or(pid);
    let name = value
        .get("dn")
        .and_then(|n| n.as_str())
        .filter(|s| !s.is_empty() && s.len() < 80 && !s.chars().any(char::is_control))
        .unwrap_or("RAWM mouse");
    let charge = value.get("chr").and_then(|v| v.as_u64()) == Some(1);
    Some(Reading::new(pct, charge)?.device(format!("rawm:{id:04X}"), name, "mouse", !rx))
}

// A8A5:2255 is shared with keyboards. Only select a known mouse wire
// format on positive identification, never by probing an unknown receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MouseProtocol {
    Standard,
    Extended,
}

pub(super) fn mouse_protocol(name: &str) -> Option<MouseProtocol> {
    let name = name.trim().to_ascii_lowercase();
    if name == "mchose g7" {
        Some(MouseProtocol::Extended)
    } else if ["ajazz", "aj139", "mouse"].iter().any(|s| name.contains(s)) {
        Some(MouseProtocol::Standard)
    } else {
        None
    }
}

fn extended_battery(report: &[u8]) -> Option<Reading> {
    // Some HID backends preserve the zero report ID.
    match report.strip_prefix(&[0]).unwrap_or(report) {
        [
            0xAA,
            0x30,
            0xA5,
            _,
            0x0A,
            1,
            1,
            1,
            pct @ 0..=100,
            charge @ 0..=1,
            ..,
        ] => Reading::new(*pct, *charge == 1),
        _ => None,
    }
}

pub(super) fn poll(api: &HidApi, c: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (c.vendor_id(), c.product_id());
    let (i, o, f) = lengths(c)?;
    let iface = c.interface_number();
    let open = || c.open_device(api).ok();
    let mut wired = false;
    let mut key = format!("hid:{vid:04X}:{pid:04X}");
    let mut name = product(c, "Wireless mouse");
    let level = match (vid, pid, usage) {
        (0x1915, p, (0xFF00, 1)) if (i, o) == (65, 65) && rawm_receiver(p).is_some() => {
            return rawm(&open()?, p, rawm_receiver(p)?);
        }
        (0x1915, 0x723 | 0x725 | 0x727 | 0x72D | 0x734, (0xFF0A, 1))
            if (i, o) == (65, 65) && (!matches!(pid, 0x723 | 0x727) || iface == 3) =>
        {
            wired = pid == 0x72D;
            name = match pid {
                0x727 => "Waizowl OGM Wireless",
                0x723 => "Darmoshark M3S Pro",
                _ => {
                    key = "darmoshark:m3pro".into();
                    "Darmoshark M3 PRO"
                }
            }
            .into();
            let mut level = launcher(&open()?, if wired { 1 } else { 0x41 })?;
            level.charging &= !matches!(pid, 0x723 | 0x727);
            level
        }
        (0x248A, 0xFF4C | 0xFF4E, (0x8C, 1))
            if (i, o, f) == (33, 33, 1001) && iface == if pid == 0xFF4E { 2 } else { 1 } =>
        {
            wired = pid == 0xFF4E;
            name = "Machenike L7".into();
            key = "machenike:l7".into();
            telink(&open()?, vid, Some(0xFF4E))?
        }
        (0x248A, 0xFF30 | 0xFF31, (0x8C, 1)) if (i, o, f) == (33, 33, 1001) && iface == 1 => {
            let d = open()?;
            let mouse: u16 = if pid == 0xFF30 { 0xFF12 } else { 0xFF18 };
            name = if pid == 0xFF30 {
                "Darmoshark M3"
            } else {
                "Darmoshark M3S"
            }
            .into();
            darmoshark(&d, mouse)?
        }
        (0x7768, 0x6434, (0xFFB2, 1)) if (i, o) == (64, 64) => {
            name = "Press Play ICARUS V2".into();
            icarus(&open()?)?
        }
        (0x7768, 0x6425, (0xFFB2, 1)) if iface == 1 && (i, o) == (64, 64) => {
            name = "AJAZZ AJ159NL P".into();
            let d = open()?;
            for q in [
                &[6, 5][..],
                &[6, 5],
                &[6, 7],
                &[6, 17],
                &[6, 0x31, 0x3B],
                &[6, 0x31, 5, 0x3B],
            ] {
                d.write(q).ok()?;
                thread::sleep(Duration::from_millis(15));
            }
            read_until(&d, 800, |r| match r {
                [6, 0xFA, 3, _, _, 3, pct, ch @ 0..=1, ..] => Reading::new(*pct, *ch == 1),
                _ => None,
            })?
        }
        (0x088D | 0x089D, _, (0xFF02, 0)) if (i, o) == (33, 33) => {
            wired = vid == 0x088D;
            name = "AULA SC580".into();
            key = "aula:sc580".into();
            cbmouse(&open()?, 0x30)?
        }
        (0x25A7, 0xFA7B | 0xFA7C | 0xFA7E, (0xFF02, 2) | (0xFF01, 0))
            if iface == 1 && (17..=1024).contains(&f) =>
        {
            wired = pid == 0xFA7B;
            name = if pid == 0xFA7E {
                "Redragon Invader Pro"
            } else {
                key = "fantech:xd5".into();
                "Fantech Helios Go XD5"
            }
            .into();
            fantech(api, c, i, f)?
        }
        (0x25A7, _, (0xFF01, 0))
            if (17..=1024).contains(&i)
                && iface == 1
                && !matches!(pid, 0xFA7B | 0xFA7C | 0xFA7E) =>
        {
            name = match pid {
                0xFA99 => "Xtrfy M4 RGB Wireless",
                _ => "Redragon wireless mouse",
            }
            .into();
            areson(api, c, pid)?
        }
        (0x372E, _, (0xFF00, 1)) if f == 64 => {
            wired = matches!(
                pid,
                0x1015
                    | 0x1028
                    | 0x1056
                    | 0x1027
                    | 0x1029
                    | 0x105E
                    | 0x108D
                    | 0x102A
                    | 0x1020
                    | 0x104F
            );
            if matches!(pid, 0x1014 | 0x1015 | 0x1028 | 0x1056) {
                return ipi(&open()?, key, wired);
            }
            name = match pid {
                0x1027 => "EWEADN S9 Ultra",
                0x1029 => "EWEADN S9 Pro",
                0x105E => "EWEADN S9 Max",
                0x108D => "EWEADN S9 Ultra+",
                0x1019 | 0x102A => "RK M3",
                0x101F | 0x1020 | 0x104F => "MACHENIKE L9 X1",
                _ => "EWEADN wireless mouse",
            }
            .into();
            piao(&open()?, pid, !wired)?
        }
        (0x373B, _, (0xFF05, 1)) if BITMOUSE.contains(&pid) && (i, o) == (64, 64) => {
            mice::bitmouse(&open()?, 0x1216, false)?
        }
        (0x373B, 0x10D8 | 0x10EC | 0x10F0 | 0x10F1 | 0x112D, (0xFF10, 1))
            if (i, o, f) == (65, 65, 9) =>
        {
            let d = open()?;
            d.send_feature_report(&[0, 0x82, 0, 0, 0, 0, 0, 0, 0])
                .ok()?;
            read_until(&d, 700, |r| {
                if r.len() < 10 || r[0] != 0x82 || r[9] == 0 || r[8] & 127 == 0 {
                    return None;
                }
                Reading::new(r[8] & 127, r[8] & 128 != 0)
            })?
        }
        (0x320F, 0x22A0, (0xFF1C, 0x92))
            if (i, o) == (64, 64) && iface == 1 && name == "AULA-8K Dongle" =>
        {
            name = "AULA wireless mouse (X9 / V9)".into();
            aula_x9(&open()?)?
        }
        (0x1D57, _, (page, u))
            if (page == 10 && i >= 5)
                || (pid == 0xFA65 && page == 0xFF00 && u == 1 && i == 5 && o == 0) =>
        {
            let mut status = XentaStatus::default();
            return super::events::sample(api, c, 1400, move |r| status.feed(pid, r));
        }
        (0xA8A5, 0x2255, (0xFF01, 16))
            if mouse_protocol(&name) == Some(MouseProtocol::Extended) =>
        {
            if (iface, i, o) != (2, 65, 65) {
                return None;
            }
            let mut request = [0; 65];
            request[..9].copy_from_slice(&[0, 0x55, 0x30, 0xA5, 0x0B, 0x2E, 1, 1, 1]);
            query(&open()?, &request, 700, extended_battery)?
        }
        (0xA8A4 | 0xA8A5, _, (0xFF01, 16)) if i >= 65 && o >= 65 => {
            wired = vid == 0xA8A4;
            let d = open()?;
            let ask = |q: &[u8]| {
                query(&d, q, 700, |r| match r {
                    [0xAA, 0x30, _, _, _, _, _, _, pct @ 0..=100, charge, ..] => {
                        Reading::new(*pct, *charge != 0)
                    }
                    _ => None,
                })
            };
            ask(&[0, 0x55, 0x30, 0xA5, 0x2E, 0x2E])
                .or_else(|| ask(&[0, 0x55, 0x30, 0xA5, 11, 0x2E, 1, 1]))?
        }
        (0x0BDA, 0xFFF1, _) if iface == 4 && o >= 21 => {
            return Some(Device {
                key,
                name: "Motospeed X6".into(),
                via: super::CABLE.into(),
                kind: "mouse".into(),
                charging: true,
                ..Device::default()
            });
        }
        (0x0BDA, _, (page, _)) if iface == 4 && page >= 0xFF00 && o >= 21 && i >= 21 => {
            name = "Motospeed X6".into();
            query(&open()?, &[0xB5, 6], 1000, |r| {
                if r.first() != Some(&0xB4) {
                    return None;
                }
                let pct = *r.get(20)?;
                Reading::new(pct & 127, pct & 128 != 0)
            })?
        }
        (_, _, (0xFFFF, 0)) if DRIVERCORE.contains(&id(vid, pid)) && f == 65 => {
            mice::driver_core(&open()?, false)?
        }
        _ => return None,
    };
    let mut device = level.device(key, &name, "mouse", wired);
    if vid == 0xA8A5 && level.percent == 0 {
        device.connected = false;
        device.percent = -1;
    }
    if matches!(vid, 0x088D | 0x089D) && level.charging {
        device.percent = -1;
    }
    Some(device)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_id_routes_known_products_and_replays_extended_reports() {
        assert_eq!(
            mouse_protocol("  MCHOSE G7 "),
            Some(MouseProtocol::Extended)
        );
        assert_eq!(mouse_protocol("AJ139"), Some(MouseProtocol::Standard));
        for name in ["VGN N87", "MCHOSE G75", "USB Receiver", ""] {
            assert_eq!(mouse_protocol(name), None);
        }
        for (seq, pct) in [(0x60, 83), (0x61, 84)] {
            let mut r = [0, 0xAA, 0x30, 0xA5, seq, 10, 1, 1, 1, pct, 0];
            for frame in [&r[..], &r[1..]] {
                let level = extended_battery(frame).unwrap();
                assert_eq!((level.percent, level.charging), (pct, false));
            }
            assert!(extended_battery(&r[..10]).is_none());
            r[9] = 101;
            assert!(extended_battery(&r).is_none());
            r[9] = pct;
            r[5] = 11;
            assert!(extended_battery(&r).is_none());
        }
    }
    #[test]
    fn xenta_charging_and_ardor_confirmation() {
        let mut status = XentaStatus::default();
        assert!(status.feed(0xFA60, &[3, 0, 0x40, 0x33, 7]).is_none());
        assert_eq!(
            status.feed(0xFA60, &[3, 0, 0x40, 0x33, 6]).unwrap().percent,
            50
        );
        assert_eq!(
            status.feed(0xFA60, &[3, 0, 0x40, 0x73, 8]).unwrap().percent,
            50
        );
        assert_eq!(
            status.feed(0xFA60, &[3, 0, 0x40, 0x73, 8]).unwrap().percent,
            75
        );
        let d = status.feed(0xFA65, &[3, 0x30, 0x41, 3, 29]).unwrap();
        assert_eq!((d.percent, d.charging), (29, true));
        let d = status.feed(0xFA61, &[3, 0xBE, 0x41, 3, 29]).unwrap();
        assert_eq!((d.percent, d.charging), (-1, true));
    }
    #[test]
    fn piao_multiple_echo_layouts() {
        assert_eq!(
            piao_data(&[3, 0, 0, 1, 0, 0x4F, 0x81, 55], 0x4F, 0x81),
            Some(55)
        );
        assert_eq!(
            piao_data(&[3, 0, 0, 1, 0, 1, 0xAA, 0], 0x4F, 0x81),
            Some(0xAA)
        );
        assert!(piao_data(&[3, 0, 0, 3, 0, 1, 12, 0], 0x4F, 0x81).is_none());
    }
    #[test]
    fn areson_prefers_checked_deciles_and_limits_fallback_to_fa99() {
        let mut frame = [0u8; 17];
        frame[..8].copy_from_slice(&[9, 4, 0, 0, 0, 0, 7, 1]);
        frame[16] = 0x55u8.wrapping_sub(sum(&frame[..16]));
        assert_eq!(areson_level(&frame, 0xFA99), Reading::new(70, true));
        frame[6] = 87;
        assert_eq!(areson_level(&frame, 0xFA99), Reading::new(87, true));
        assert!(areson_level(&frame, 0xFA09).is_none());
        assert!(areson_level(&frame[..8], 0xFA99).is_none());
        frame[..8].copy_from_slice(&[4, 0, 0, 0, 0, 34, 0, 0]);
        assert_eq!(areson_level(&frame, 0xFA99), Reading::new(34, false));
        frame[..8].copy_from_slice(&[4, 0, 0, 0, 72, 1, 0xFF, 0]);
        assert_eq!(areson_level(&frame, 0xFA99), Reading::new(72, true));
    }
    #[test]
    fn fantech_prefers_checksum_and_scales_redragon_only() {
        for (pid, pct) in [(0xFA7B, 8), (0xFA7C, 8), (0xFA7E, 80)] {
            let mut best = PowerReply::default();
            best.consider(&vgn::da_request(4));
            assert!(best.reading.is_none());
            best.consider(&[4, 0, 0, 0, 0, 96, 0]);
            assert_eq!(best.reading, Reading::new(96, false));
            let mut frame = [0; 17];
            frame[..8].copy_from_slice(&[8, 4, 0, 0, 0, 0, 8, 1]);
            frame[16] = 0x55u8.wrapping_sub(sum(&frame[..16]));
            best.consider(&frame);
            best.consider(&[4, 0, 0, 0, 0, 12, 0]);
            assert_eq!(best.finish(pid), Reading::new(pct, true));
        }
    }
    #[test]
    fn rongyuan_dual_slot_without_ghosts() {
        assert_eq!(
            slot_name(0x3151, 0x5007, "mouse", "AJAZZ 2.4G 8K", Some(1755), true),
            "AJAZZ AJ159 APEX"
        );
        assert_eq!(
            slot_name(0x3151, 0x402D, "mouse", "AJAZZ 2.4G 8K", None, false),
            "AJAZZ wireless mouse"
        );
        assert_eq!(
            slot_name(0x3151, 0x5007, "mouse", "AJAZZ 2.4G 8K", Some(7), true),
            "Wireless mouse"
        );
        assert_eq!(
            slot_name(0x3151, 0x5038, "keyboard", "2.4G 8K", None, false),
            "MonsGeek keyboard"
        );
        assert!(RONGYUAN.len() > 75);
        assert_eq!(
            decode_slots(&[0, 0xF7, 44, 66, 0, 0, 1]),
            [Reading::new(44, false), Reading::new(66, false)]
        );
        assert_eq!(decode_slots(&[0, 0xF7, 44, 66, 1, 1, 1]), [None, None]);
    }
    #[test]
    fn rawm_reassembles_json_only_on_target_channel() {
        let mut buf = Stream::default();
        assert!(
            buf.feed(&[0xC0, 0x86, 255, 255, 255, 255, 2, 16], true)
                .is_none()
        );
        let mut frame = vec![0xC0, 0x8E];
        frame.extend_from_slice(br#"{"battery":52}"#);
        assert!(buf.feed(&frame, false).is_none());
        assert_eq!(buf.feed(&frame, true).unwrap()["battery"], 52);
        assert!(buf.feed(&[0xC0, 0xBF, 255, 255], true).is_none());
    }
    #[test]
    fn rawm_notification_and_xenta_scaling() {
        let mut s = Stream::default();
        assert_eq!(
            s.feed(&[0x89, 255, 255, 255, 255, 11, 5, 23, 75, 1], false)
                .unwrap()["chr"],
            1
        );
        assert_eq!(xenta(&[3, 16, 0x40, 1, 9], false), Reading::new(90, false));
        assert!(xenta(&[3, 16, 0x40, 1, 12], false).is_none());
    }
}
