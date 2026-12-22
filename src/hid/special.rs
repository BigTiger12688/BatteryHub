//! Receivers with a single model-specific status page. Model selection is by
//! the pair of vendor and product IDs. Each reader additionally checks the
//! interface or usage and report sizes before issuing a battery command.
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, product, query, read_until, vgn,
};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    sync::atomic::{AtomicU8, Ordering},
    thread,
    time::Duration,
};

#[derive(Clone, Copy)]
enum Dialect {
    Raigor,
    Sino,
    Ten,
    Nordic,
    Glorious,
    Fnatic,
    Niceboy,
    Dexp,
    Crociris,
    Zenith,
    Chimera,
    Scyrox,
    Rk,
    KonePro,
    KoneXp,
    Darkrim,
    Msi,
    Gm41,
    Mchose,
    Zebronics,
    Finalmouse,
    ZowieCw,
    ZowieDw,
    Endgame,
    Endpoint,
}
use Dialect::*;
struct Model {
    dialect: Dialect,
    name: &'static str,
    rx: u16,
}
fn model(vid: u16, pid: u16) -> Option<Model> {
    let (dialect, name, rx) = match (vid, pid) {
        (0x1EA7 | 0x32C2, 0x64 | 0x66) => (Raigor, "Raigor wireless mouse", pid),
        (0x258A, 0x2F) => (Sino, "Sinowealth wireless mouse", pid),
        (0x093A, 0xEB01 | 0xE020) => (Ten, "Ninjutso Ten / Ten Air", 0xEB01),
        (0x1915, 0xAE1C | 0xAE11) => (Nordic, "Ninjutso Sora V2", 0xAE1C),
        (0x1915, 0xAC1C | 0xAC11..=0xAC13) => (Nordic, "Sprime PM1", 0xAC1C),
        (0x1915, 0xAD8C) => (Nordic, "Sprime PM1", pid),
        (0x093A, 0x821D) => (Glorious, "Glorious Model I 2 Wireless", pid),
        (0x093A, 0x822D | 0x822A) => (Glorious, "Glorious Model O 2 Wireless", pid),
        (0x093A, 0x824D) => (Glorious, "Glorious Model D 2 Wireless", pid),
        (0x093A, 0x826D) => (Glorious, "Glorious Model O 2 Mini Wireless", pid),
        (0x2F0E, 0x203 | 0x204) => (Fnatic, "FNATIC BOLT", 0x203),
        (0x248A, 0xFA02) => (Niceboy, "Niceboy MW400", pid),
        (0x32C2, 0x27) => (Dexp, "DEXP GS Flare", pid),
        (0x36F9, 0xAA20) => (Crociris, "CROCIRIS X7", pid),
        (0x260D, 0x1114 | 0x1143) => (Zenith, "Zenith Pro", 0x1114),
        (0x3554, 0xF512) => (Chimera, "Chimera V2", pid),
        (0x395A, 6) => (Scyrox, "Scyrox V12M", pid),
        (0x2E3C, 0xA5 | 0xA6) => (Rk, "Royal Kludge MG6 Pro", 0xA6),
        (0x2E3C, 0xE5 | 0xE6) => (Rk, "Royal Kludge MG6 Pro", 0xE6),
        (0x1E7D, 0x2C8E | 0x2C92) => (KonePro, "ROCCAT Kone Pro Air", 0x2C8E),
        (0x1E7D, 0x2CB2 | 0x2CB6) => (KoneXp, "ROCCAT Kone XP Air", 0x2CB6),
        (0x3654, 0x6901) => (Darkrim, "DARKRIM SHADOW", pid),
        (0x0DB0, 0x9E22) => (Msi, "MSI VERSA 300 Elite Wireless", pid),
        (0x0DB0, 0x0D3B | 0x0D3C) => (Msi, "MSI Clutch GM31", 0x0D3C),
        (0x0DB0, 0x0D4B | 0x0D4C) => (Gm41, "MSI Clutch GM41", 0x0D4C),
        (0x3837, 0x1001 | 0x1009..=0x100C | 0x1012) | (0x5253, 1..=0xfffe) => {
            (Mchose, "MCHOSE mouse", pid)
        }
        (0x0BDA, 0x4762) => (Mchose, "MCHOSE A5 Ultra", pid),
        (0x3554, 0xFC0A) => (Zebronics, "Zebronics mouse", pid),
        (0x361D, 0x100) => (Finalmouse, "Finalmouse UltralightX", pid),
        (0x361D, 0x300 | 0x301) => (Finalmouse, "Finalmouse Starlight X", pid),
        (0x04A5, 0x8005 | 0x8006) => (ZowieCw, "ZOWIE EC-CW", 0x8006),
        (0x04A5, 0x8008) => (ZowieDw, "ZOWIE U2", pid),
        (0x04A5, 0x800A) => (ZowieDw, "ZOWIE DW", pid),
        (0x3367, 0x1970) => (Endgame, "Endgame Gear 4K", pid),
        (0x3367, 0x1960 | 0x1961) => (Endpoint, "Endgame Gear XM2we", pid),
        _ => return None,
    };
    Some(Model { dialect, name, rx })
}
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    model(vid, pid).is_some()
}

pub(super) fn feature(d: &HidDevice, len: usize, req: &[u8], wait: u64) -> Option<Vec<u8>> {
    if len < req.len() || len > 1024 || req.is_empty() {
        return None;
    }
    let mut buf = vec![0; len];
    buf[..req.len()].copy_from_slice(req);
    d.send_feature_report(&buf).ok()?;
    thread::sleep(Duration::from_millis(wait));
    buf[1..].fill(0);
    let n = d.get_feature_report(&mut buf).ok()?;
    if n == 0 || buf[0] != req[0] {
        return None;
    }
    buf.truncate(n);
    Some(buf)
}

pub(super) fn sibling<'a>(
    api: &'a HidApi,
    c: &DeviceInfo,
    page: u16,
    usage: Option<u16>,
) -> Option<&'a DeviceInfo> {
    let mut set = api.device_list().filter(|i| {
        i.vendor_id() == c.vendor_id()
            && i.product_id() == c.product_id()
            && i.usage_page() == page
            && usage.is_none_or(|u| u == i.usage())
            && !super::blocked(i)
    });
    let s = set.next()?;
    set.next().is_none().then_some(s)
}

pub(super) fn raigor(d: &HidDevice) -> Option<Reading> {
    query(d, &[0xB5, 5, 0, 0, 0, 0, 0, 0], 800, |r| match r {
        [0xB5, 5, 0x94, 4, _, _, pct, _] | [0xB5, 0x67, _, _, _, _, _, pct] => {
            Reading::new(*pct, false)
        }
        _ => None,
    })
}

pub(super) fn sino(d: &HidDevice) -> Option<Reading> {
    if !feature(d, 8, &[5, 0x80], 100)?.starts_with(&[5, 0x80, 1]) {
        return None;
    }
    let r = feature(d, 8, &[5, 0x90], 100)?;
    if r.len() != 8 || !r.starts_with(&[5, 0x90, 0x11]) {
        return None;
    }
    Reading::new(r[3], false)
}

fn ten(d: &HidDevice) -> Option<Reading> {
    let ask = |cmd| {
        let r = feature(d, 16, &[6, cmd, 0, 0, 1], 60)?;
        (r.len() == 16 && r[1] == cmd).then(|| r[8])
    };
    if ask(0x13)? != 1 {
        return None;
    }
    Reading::new(ask(0x12)?, ask(0x11)? != 0)
}

fn nordic_status(r: &[u8], sora: bool, cable: bool) -> Option<Reading> {
    if r.len() < 13 || !r.starts_with(&[5, 0x15]) || r[9] > 100 || (!cable && r[12] == 0) {
        return None;
    }
    let full = if sora { r[9] == 0 } else { r[11] != 0 };
    let mut value = Reading::new(if full { 100 } else { r[9] }, r[10] != 0)?;
    value.full = Some(full);
    Some(if full { value.completed() } else { value })
}

pub(super) fn nordic(d: &HidDevice, sora: bool, cable: bool) -> Option<Reading> {
    for _ in 0..3 {
        let b = feature(d, 32, &[5, 0x15, 0, 0, 1], 60)?;
        if let Some(level) = nordic_status(&b, sora, cable) {
            return Some(level);
        }
    }
    None
}

fn niceboy(r: &[u8]) -> Option<Reading> {
    if r.len() < 7 || r[0] != 5 || r[2..4] != [0xFA, 0x48] {
        return None;
    }
    let mv = u32::from(u16::from_le_bytes([r[4], r[5]])) * 990 / 240;
    if !(2500..=5000).contains(&mv) {
        return None;
    }
    let pct = 10
        + 10 * [3200, 3400, 3500, 3700, 3800, 3900, 4000, 4100, 4200]
            .iter()
            .filter(|&&v| mv >= v)
            .count() as u8;
    Some(Reading::new(pct, r[6] != 0)?.voltage(mv as u16))
}

fn roccat(d: &HidDevice, cable: bool) -> Option<Reading> {
    if !cable {
        for op in [4, 5] {
            let r = (0..6).find_map(|_| {
                let r = feature(d, 30, &[6, 0, 0, op], 90)?;
                (r.len() > 13 && r[3] != 0).then_some(r)
            })?;
            if r[3] != 8 || (op == 5 && r[13] != 1) {
                return None;
            }
        }
    }
    let r = feature(d, 30, &[6, u8::from(!cable), 0x44, 7], 90)?;
    if r.len() < 8 || r[2..4] != [0x44, 8] || r[6] > 1 {
        return None;
    }
    Reading::new(r[7], r[6] == 0)
}

pub(super) fn crc16(buf: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &b in buf {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 };
        }
    }
    crc
}

fn darkrim_decode(r: &[u8], seq: u8) -> Option<Reading> {
    if r.len() < 11 || !r.starts_with(&[0xFE, seq, 16, 0, 2, 0]) || r[6] > 1 {
        return None;
    }
    let end = 9 + usize::from(u16::from_le_bytes([r[7], r[8]]));
    if end > 62 || end + 2 > r.len() || crc16(&r[..end]).to_be_bytes() != r[end..end + 2] {
        return None;
    }
    let mut payload = &r[9..end];
    let mut value = None;
    while !payload.is_empty() {
        let ty = payload[0];
        let len = usize::from(*payload.get(1)?);
        let data = payload.get(2..2 + len)?;
        if ty == 1 {
            if value.is_some() || len != 1 {
                return None;
            }
            value = Some(data[0]);
        }
        payload = &payload[2 + len..];
    }
    Reading::new(value? & 127, value? & 128 != 0)
}

fn darkrim(d: &HidDevice) -> Option<Reading> {
    static SEQ: AtomicU8 = AtomicU8::new(0);
    let seq = 1 + SEQ.fetch_add(1, Ordering::Relaxed) % 15;
    let mut req = [0, 0xFE, seq, 16, 0, 1, 0, 1, 2, 0, 1, 0, 0, 0];
    let crc = crc16(&req[1..12]);
    req[12..].copy_from_slice(&crc.to_be_bytes());
    query(d, &req, 800, |r| darkrim_decode(r, seq))
}

fn m_status(r: &[u8], id: u8, vid: u16, pid: u16) -> Option<(Reading, bool)> {
    if r.len() < 13 || !r.starts_with(&[id, 0xF9]) {
        return None;
    }
    let paired = !u16::from_le_bytes([r[2], r[3]]);
    let model = !u16::from_le_bytes([r[4], r[5]]);
    let pct = !r[11];
    let matched = match vid {
        0x0BDA => matches!(paired, 1 | 0x0BDA) && model == pid && pct > 0,
        0x3837 => matches!(paired, 0x3837 | 0x41E4),
        _ => paired == vid || (pid == 0x1020 && paired == 0x3837 && model == 0x4016),
    };
    if !matched {
        return None;
    }
    let charging = r[12] != 255;
    Some((Reading::new(pct, charging)?, r[10] == 255 && charging))
}

fn mchose(d: &HidDevice, vid: u16, pid: u16, size: usize) -> Option<Option<(Reading, bool)>> {
    for id in [0x12, 0x11] {
        if vid == 0x0BDA && id != 0x11 {
            continue;
        }
        let mut req = vec![0xFF; size];
        req[0] = id;
        req[1] = 0xF9;
        let mut asleep = false;
        for attempt in 0..5 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(100));
            }
            let Some(r) = feature(d, size, &req, 120) else {
                continue;
            };
            if let Some(value) = m_status(&r, id, vid, pid) {
                return Some(Some(value));
            }
            if r.len() >= 13 && r.starts_with(&[id, 0xf9]) {
                let pair = !u16::from_le_bytes([r[2], r[3]]);
                let model = !u16::from_le_bytes([r[4], r[5]]);
                asleep |= r[2..13].iter().all(|v| *v == 255)
                    || (vid == 0x0bda
                        && matches!(pair, 1 | 0x0bda)
                        && model == pid
                        && r[11] == 255);
            }
        }
        if asleep {
            return Some(None);
        }
    }
    None
}

pub(super) fn interpolate(mv: u16, table: &[(u16, u8)]) -> u8 {
    for pair in table.windows(2) {
        let [(lo, a), (hi, b)] = [pair[0], pair[1]];
        if mv <= lo {
            return a;
        }
        if mv <= hi {
            let delta = f32::from(mv - lo) / f32::from(hi - lo);
            return (f32::from(a) + delta * (f32::from(b) - f32::from(a))).round() as u8;
        }
    }
    table.last().map_or(0, |x| x.1)
}

fn final_level(mv: u16) -> u8 {
    if mv <= 3000 {
        return 0;
    }
    if mv < 3620 {
        return (0.2 + 4.8 * f64::from(mv - 3000) / 620.).round() as u8;
    }
    interpolate(
        mv,
        &[
            (3620, 5),
            (3660, 10),
            (3740, 25),
            (3880, 50),
            (4170, 75),
            (4380, 100),
        ],
    )
}

fn finalmouse(d: &HidDevice, ulx: bool) -> Option<Option<(Reading, bool)>> {
    let (out, input, first) = if ulx { (4, 5, 21) } else { (1, 2, 57) };
    for command in [first, 96] {
        d.write(&[out, 2, 0x80 | command, 0]).ok()?;
    }
    let mut mv = 0;
    let mut soc = None;
    let mut charge = None;
    let mut linked = None;
    let _: Option<()> = read_until(d, 1000, |r| {
        if r.len() < 5 || r[0] != input || r[1] < 3 || r[3] == 0 {
            return None;
        }
        let data = r.get(4..(4 + usize::from(r[3].min(r[1] - 2))).min(r.len()))?;
        let voltage = |raw: [u8; 2]| {
            let n = u16::from_le_bytes(raw);
            if (1..5000).contains(&n) {
                Some(n)
            } else {
                None
            }
        };
        match r[2] {
            5 if data.len() >= 2 => mv = voltage([data[0], data[1]]).unwrap_or(mv),
            38 if data.len() >= 3 && data[0] <= 100 => {
                soc = Some(data[0]);
                mv = voltage([data[1], data[2]]).unwrap_or(mv);
            }
            37 => charge = Some(data[0] == 1),
            36 => linked = Some(data[0] != 0),
            _ => (),
        }
        (charge.is_some() && (soc.is_some() || (ulx && mv > 0))).then_some(())
    });
    if soc.is_none() && mv == 0 {
        return (linked == Some(false)).then_some(None);
    }
    let level = soc.unwrap_or_else(|| final_level(mv));
    Some(Some((
        Reading::new(level, charge.unwrap_or_default())?.voltage(mv),
        soc.is_none(),
    )))
}

#[derive(Default)]
struct Trend {
    point: Option<u16>,
    charging: bool,
}
impl Trend {
    fn update(&mut self, mv: u16) -> bool {
        let Some(last) = self.point else {
            self.charging = mv >= 4250;
            self.point = Some(mv);
            return self.charging;
        };
        if self.charging {
            self.charging = mv.saturating_add(20) > last;
            self.point = Some(if self.charging { last.max(mv) } else { mv });
        } else {
            self.charging = mv >= last.saturating_add(50);
            self.point = Some(if self.charging { mv } else { last.min(mv) });
        }
        self.charging
    }
}

fn zowie(mv: u16, pct: u8, cable: bool) -> Option<Reading> {
    if !(3000..=4500).contains(&mv) {
        return None;
    }
    let level = if (1..=100).contains(&pct) {
        pct
    } else {
        interpolate(
            mv,
            &[
                (3500, 0),
                (3680, 10),
                (3760, 25),
                (3890, 50),
                (4000, 75),
                (4200, 100),
            ],
        )
    };
    Some(Reading::new(level, cable)?.voltage(mv))
}

fn receiver_key(path: &str) -> Option<String> {
    let path = path.to_ascii_lowercase();
    let mut fields = path.split('#');
    let hw = fields.nth(1)?;
    let hw = hw.split_once("&col").map_or(hw, |p| p.0);
    let instance = fields.next()?.rsplit_once('&')?.0;
    Some(format!("{hw}#{instance}"))
}
fn endpoint(api: &HidApi, info: &DeviceInfo) -> Option<Option<Reading>> {
    let key = receiver_key(info.path().to_str().ok()?)?;
    let tx = api.device_list().find(|i| {
        i.vendor_id() == info.vendor_id()
            && i.product_id() == info.product_id()
            && i.usage_page() == 0xff02
            && i.usage() == 2
            && !super::blocked(i)
            && lengths(i).is_some_and(|v| v.2 >= 17)
            && i.path().to_str().ok().and_then(receiver_key).as_ref() == Some(&key)
    })?;
    let rx = info.open_device(api).ok()?;
    let tx = tx.open_device(api).ok()?;
    let ask = |op| {
        tx.send_feature_report(&vgn::da_request(op)).ok()?;
        read_until(&rx, 500, |r| {
            if r.len() < 17
                || !r.starts_with(&[9, op, 0, 0, 0])
                || !(1..=10).contains(&r[5])
                || r[..17].iter().copied().fold(0u8, u8::wrapping_add) != 0x55
            {
                return None;
            }
            Some((r[6], r[5] > 1 && r[7] == 1))
        })
    };
    let (level, charging) = ask(4)?;
    let linked = ask(3).is_some_and(|r| r.0 == 1);
    let reading = Reading::new(level, charging)?;
    Some((linked || charging).then_some(reading))
}

fn endgame(d: &HidDevice, size: usize, info: &DeviceInfo) -> Option<Device> {
    static NAMES: Mutex<BTreeMap<String, &'static str>> = Mutex::new(BTreeMap::new());
    let key = super::opaque(info.path().to_bytes());
    let get = |cmd, target| {
        d.send_feature_report(&[0xa1, cmd, target]).ok()?;
        for ms in [150, 250, 350] {
            thread::sleep(Duration::from_millis(ms));
            let mut b = vec![0; size];
            b[0] = 0xa1;
            if d.get_feature_report(&mut b).ok()? < 20 || b[0] != 0xa1 {
                return None;
            }
            if b[1] != 3 {
                return Some(b);
            }
        }
        None
    };
    let mut battery = get(0xb4, 0);
    if !battery.as_ref().is_some_and(|r| r[1] == 1) {
        // The 4K bridge needs this read-only status probe after a failed
        // command. Sending it unconditionally would keep the mouse awake.
        if !get(15, 15).is_some_and(|v| v[1] == 1) {
            get(15, 1);
        }
        battery = get(0xb4, 0);
    }
    let b = battery?;
    let mut s = Device {
        key: "endgame:1970".into(),
        kind: "mouse".into(),
        via: super::WIRELESS.into(),
        grace_sec: 1800,
        ..Device::default()
    };
    match b[1] {
        1 if b[16] <= 100 => {
            s.percent = b[16].into();
            if let Some(id) = get(14, 0).filter(|v| v[1] == 1 && v[16..18] == [0x67, 0x33]) {
                let model = match u16::from_le_bytes([id[18], id[19]]) {
                    0x1972 => Some("Endgame Gear OP1w 4k"),
                    0x1984 => Some("Endgame Gear OP1w 4k v2"),
                    0x1968 => Some("Endgame Gear XM2w 4k"),
                    0x1982 => Some("Endgame Gear XM2w 4k v2"),
                    _ => None,
                };
                if let Some(model) = model {
                    NAMES.lock().ok()?.insert(key.clone(), model);
                }
            }
        }
        8 | 17 => s.asleep = true,
        _ => return None,
    }
    s.name = NAMES
        .lock()
        .ok()?
        .get(&key)
        .copied()
        .unwrap_or("Endgame Gear 4k wireless mouse")
        .into();
    Some(s)
}

fn crociris(r: &[u8]) -> Option<(Reading, bool)> {
    let [
        0x55,
        0x12,
        len @ 2..=255,
        _,
        charge @ 0..=1,
        pct @ 1..=100,
        ..,
    ] = *r
    else {
        return None;
    };
    if usize::from(len) + 4 > r.len() {
        return None;
    }
    Some((Reading::new(pct, charge == 1)?, len > 2 && r[6] == 1))
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let m = model(vid, pid)?;
    let (i, o, f) = lengths(info)?;
    let iface = info.interface_number();
    let open = || info.open_device(api).ok();
    let mut cable = m.rx != pid;
    let mut kind = "mouse";
    let mut approximate = false;
    let mut name = m.name.to_owned();
    let unavailable = |asleep| Device {
        key: format!("hid:{vid:04X}:{:04X}", m.rx),
        name: m.name.into(),
        kind: "mouse".into(),
        via: super::WIRELESS.into(),
        grace_sec: 1800,
        connected: asleep,
        asleep,
        ..Device::default()
    };
    let level = match (m.dialect, usage) {
        (Raigor, (0xFFB5, 1)) if (i, o) == (8, 8) => raigor(&open()?)?,
        (Sino, (0xFF00, 1)) if iface == 1 && (i, o, f) == (0, 0, 8) => sino(&open()?)?,
        (Ten, (0xFF01, 1)) if f == 16 => ten(&open()?)?,
        (Nordic, (0xFFA0, 1)) if f >= 32 => nordic(&open()?, m.rx == 0xAE1C, cable)?,
        (Glorious, (0xFF00, 0xFF00)) if iface == 1 && i == 8 => {
            let charge = pid == 0x821D
                && api
                    .device_list()
                    .any(|x| x.vendor_id() == vid && x.product_id() == 0x821A);
            let mut mouse = super::events::sample(api, info, 1300, move |r| match r {
                [6, 0xFB, p, ..] => Some(Reading::new(*p, false)?.device(
                    format!("hid:093A:{pid:04X}"),
                    &name,
                    "mouse",
                    false,
                )),
                _ => None,
            })?;
            mouse.charging = charge;
            return Some(mouse);
        }
        (Fnatic, _) => {
            // The wired interface only indicates cable presence. Its reply is
            // not the BOLT receiver's battery page.
            static LAST: Mutex<Option<(std::time::Instant, u8)>> = Mutex::new(None);
            let available = |p| {
                api.device_list().filter(move |x| {
                    x.vendor_id() == vid && x.product_id() == p && !super::blocked(x)
                })
            };
            let receiver = available(0x203).find(|x| {
                (x.interface_number(), x.usage_page(), x.usage()) == (1, 0xff, 1)
                    && matches!(lengths(x), Some((65, 65, _)))
            });
            let wire = available(0x204).next();
            if receiver.or(wire)?.path() != info.path() {
                return None;
            }
            let valid = receiver.and_then(|_| {
                query(&open()?, &[0, 12], 1200, |r| {
                    (r.len() == 64 && r[0] == 12 && r[1] <= 100).then(|| r[1])
                })
            });
            let mut last = LAST.lock().ok()?;
            if let Some(percent) = valid {
                *last = Some((std::time::Instant::now(), percent));
            }
            let pct = valid.or_else(|| {
                last.filter(|(at, _)| wire.is_some() && at.elapsed() < Duration::from_secs(900))
                    .map(|(_, v)| v)
            });
            return Some(Device {
                key: "fnatic:bolt".into(),
                name,
                kind: "mouse".into(),
                via: if wire.is_some() {
                    super::CABLE
                } else {
                    super::WIRELESS
                }
                .into(),
                charging: wire.is_some() && pct != Some(100),
                connected: wire.is_some() || valid.is_some(),
                percent: pct.map_or(-1, i32::from),
                grace_sec: 60,
                ..Device::default()
            });
        }
        (Niceboy, (1, 0)) if iface == 0 && (i, o) == (33, 33) => {
            approximate = true;
            query(&open()?, &[5, 0x24, 0xFA, 0x48], 700, niceboy)?
        }
        (Dexp, (0xFF0F, 1)) if (i, o) == (32, 16) => query(&open()?, &[14, 0x20], 700, |r| {
            if !r.starts_with(&[14, 0x20]) || r.get(9)? & 128 == 0 {
                return None;
            }
            Reading::new(r[8] & 127, r[8] & 128 != 0)
        })?,
        (Crociris, (0xFF0A, 1)) if i >= 6 && o >= 5 => {
            let Some((r, full)) = query(&open()?, &[0, 0xaa, 0x12, 0, 0], 1000, crociris) else {
                return Some(unavailable(true));
            };
            let mut s = r.device(
                "hid:36F9:AA20".into(),
                &product(info, m.name),
                "mouse",
                false,
            );
            s.full_signal = true;
            if full {
                s.full = true;
                s.level = "Full".into();
                s.detail = "已充满".into();
            }
            return Some(s);
        }
        (Zenith | Chimera, (0xFF02, 2)) if (i, o) == (17, 17) && (vid == 0x3554 || iface == 1) => {
            let d = open()?;
            if vid == 0x3554 && vgn::da_link(&d, 800) != vgn::DaLink::Online {
                return None;
            }
            query(&d, &vgn::da_request(4), 800, |r| {
                if !vgn::valid_da_reply(r, 4) || (vid == 0x3554 && (r[5] != 2 || r[6] == 0)) {
                    return None;
                }
                Some(Reading::new(r[6], r[7] != 0)?.voltage(u16::from_be_bytes([r[8], r[9]])))
            })?
        }
        (Scyrox, (0xFF00, 2)) if (i, o) == (64, 64) => {
            let mut req = [0; 64];
            req[0] = 8;
            req[1] = 1;
            req[63] = 9;
            query(&open()?, &req, 900, |r| {
                if r.len() != 64
                    || !r.starts_with(&[8, 1])
                    || r[3] == 0
                    || r[62] == 1
                    || r[4] > 3
                    || r[4] != r[5]
                    || !(1..=5).contains(&r[7])
                {
                    return None;
                }
                Reading::new(r[20], false)
            })?
        }
        (Rk, (p, 1)) if (i, o) == (65, 65) && p == if cable { 0xFFF2 } else { 0xFF00 } => {
            query(&open()?, &[0, 1, 1, 2, 1], 800, |r| {
                if r.len() < 11
                    || r[0] & 31 != 1
                    || r[1] & 15 != 1
                    || r[2] != 2
                    || r[3] & 16 == 0
                    || r[7] != 0
                {
                    return None;
                }
                Some(
                    Reading::new(r[6], cable || r[10] != 0)?
                        .voltage(u16::from_le_bytes([r[4], r[5]])),
                )
            })?
        }
        (KonePro, (p, _))
            if (i, o) == (65, 65)
                && ((!cable && p == 0xFF00) || (cable && p == 0xFF13 && iface == 1)) =>
        {
            query(&open()?, &[0, 0x90, 10], 800, |r| match r {
                [0x90, 10, 4, _, _, pct @ 1..=100, ..] => Reading::new(*pct, cable),
                _ => None,
            })?
        }
        (KoneXp, (0xFF03, 0xFF00)) if iface == 2 && f == 30 => roccat(&open()?, cable)?,
        (Darkrim, (0xFF02, 2)) if iface == 3 && (i, o) == (65, 65) => {
            kind = "headset";
            darkrim(&open()?)?
        }
        (Msi, u)
            if (i, o) == (65, 65)
                && u == if pid == 0x9E22 {
                    (0xFF0D, 0xB0)
                } else {
                    (0xFF00, 1)
                } =>
        {
            query(&open()?, &[0, 15, 32], 900, |r| {
                if !r.starts_with(&[15, 32]) {
                    return None;
                }
                Reading::new(r.get(14)? & 127, r[14] & 128 != 0)
            })?
        }
        (Gm41, (0xFF10, 6)) if i >= 7 => {
            approximate = true;
            read_until(&open()?, 1000, |r| match r {
                [0xA0, raw, 7, _, _, _, _, ..] => {
                    Reading::new(((u16::from(*raw) * 51 + 1810) / 100).min(100) as u8, false)
                }
                _ => None,
            })?
        }
        (Mchose, (0xFF01, 1)) if (65..=1024).contains(&f) => {
            let raw = product(info, "");
            if vid == 0x0BDA
                && !matches!(
                    raw.to_ascii_lowercase().trim(),
                    "a5 ultra" | "mchose a5 ultra"
                )
            {
                return None;
            }
            if !raw.is_empty() {
                name = raw;
            }
            let Some((level, wired)) = mchose(&open()?, vid, pid, f.into())? else {
                return Some(unavailable(true));
            };
            cable = wired;
            level
        }
        (Zebronics, (0xFF02, 2)) if f >= 8 => {
            let mut r = vec![0; usize::from(f)];
            r[0] = 6;
            if open()?.get_feature_report(&mut r).ok()? < 8 || !r.starts_with(&[6, 0, 2]) {
                return None;
            }
            Reading::new(r[5], false)?
        }
        (Finalmouse, (0xFF00, u)) if i >= 4 && o >= 4 && (pid != 0x100 || u == 1) => {
            let Some((value, estimated)) = finalmouse(&open()?, pid == 0x100)? else {
                return Some(unavailable(true));
            };
            approximate = estimated;
            value
        }
        (ZowieCw, (0xFF00..=0xFFFF | 0xFF, _)) if o == 65 && i >= 3 => {
            let value = query(&open()?, &[0, 0xA5, 3], 1000, |r| {
                let [lo, hi, pct, ..] = r else { return None };
                if (*lo, *hi) == (0, 0) {
                    return Some(None);
                }
                Some(Some(zowie(u16::from_le_bytes([*lo, *hi]), *pct, cable)?))
            })?;
            let Some(value) = value else {
                return Some(unavailable(false));
            };
            value
        }
        (ZowieDw, (0xFF04, _)) if i == 16 => {
            let tx = sibling(api, info, 0xFF03, None)?;
            if lengths(tx)?.1 != 16 {
                return None;
            }
            let rx = open()?;
            tx.open_device(api).ok()?.write(&[8, 0xB4, 0x15]).ok()?;
            approximate = true;
            let sample = read_until(&rx, 1500, |r| match r {
                [9, 0, 0, _, 0xc8, ..] => Some(None),
                [9, hi, lo, _, 0xC8, ..] if *hi != 0xE6 => Some(Some(zowie(
                    u16::from_be_bytes([*hi, *lo]).checked_mul(10)?,
                    0,
                    false,
                )?)),
                _ => None,
            })?;
            let Some(mut value) = sample else {
                return Some(unavailable(false));
            };
            static TRENDS: Mutex<BTreeMap<u16, Trend>> = Mutex::new(BTreeMap::new());
            value.charging = TRENDS.lock().ok()?.entry(pid).or_default().update(value.mv);
            value
        }
        (Endgame, (0xff01, 2)) if (64..=1024).contains(&f) => {
            return endgame(&open()?, f.into(), info);
        }
        (Endpoint, (0xFF01, 0)) if i >= 17 => {
            let Some(v) = endpoint(api, info)? else {
                return Some(unavailable(true));
            };
            v
        }
        _ => return None,
    };
    let mut result = level.device(format!("hid:{vid:04X}:{:04X}", m.rx), &name, kind, cable);
    if approximate {
        result.detail = "Estimated from receiver telemetry".into();
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trend_tracks_both_dock_thresholds() {
        let mut state = Trend::default();
        assert_eq!(
            [3800, 3790, 3839, 3840, 3900, 3881, 3880].map(|v| state.update(v)),
            [false, false, false, true, true, true, false]
        );
        assert!(Trend::default().update(4250));
    }
    #[test]
    fn receiver_and_status_checks() {
        assert_eq!(
            receiver_key("hid#vid_3367&pid_1961&col01#8&999&0&0001#x"),
            receiver_key("hid#vid_3367&pid_1961&col02#8&999&0&0002#x")
        );
        assert_eq!(
            crociris(&[0x55, 0x12, 3, 0, 1, 96, 1]),
            Some((Reading::new(96, true).unwrap(), true))
        );
        assert_eq!(crociris(&[0x55, 0x12, 3, 0, 1, 96]), None);
        assert_eq!(
            [3000, 3620, 3740, 3880, 4380].map(final_level),
            [0, 5, 25, 50, 100]
        );
    }
    #[test]
    fn darkrim_crc_and_sequence() {
        let mut r = [0xFE, 7, 16, 0, 2, 0, 1, 3, 0, 1, 1, 0x97, 0, 0];
        let crc = crc16(&r[..12]);
        r[12..].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(darkrim_decode(&r, 7), Reading::new(23, true));
        assert!(darkrim_decode(&r, 8).is_none());
        r[11] = 1;
        assert!(darkrim_decode(&r, 7).is_none());
    }
    #[test]
    fn distinguish_sora_and_pm1_full_flags() {
        let mut r = [5, 0x15, 0, 0, 0, 0, 0, 0, 0, 15, 1, 1, 1];
        assert_eq!(
            nordic_status(&r, false, false),
            Reading::new(100, false).map(Reading::completed)
        );
        assert!(
            nordic_status(&r, true, false)
                .is_some_and(|v| v.percent == 15 && v.charging && v.full == Some(false))
        );
        r[12] = 0;
        assert!(nordic_status(&r, true, false).is_none());
        assert!(!matched(0x1915, 0xAC0B));
    }
    #[test]
    fn inverted_mchose_rejects_foreign_mouse() {
        let r = [
            0x12, 0xF9, !0x37, !0x38, !0x16, !0x40, 0, 0, 0, 0, !9, !65, 255,
        ];
        assert_eq!(
            m_status(&r, 0x12, 0x5253, 0x1020),
            Some((Reading::new(65, false).unwrap(), false))
        );
        assert!(m_status(&r, 0x12, 0x0BDA, 0x4762).is_none());
    }
    #[test]
    fn reject_bad_voltage() {
        assert!(niceboy(&[5, 0, 0xFA, 0x48, 255, 255, 1]).is_none());
        assert_eq!(zowie(3890, 0, false).unwrap().percent, 50);
        assert_eq!(zowie(4100, 0, false).unwrap().percent, 88);
    }
}
