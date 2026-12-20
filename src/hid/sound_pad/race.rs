//! Airoha FF13:0001. RACE can split one indication across control reads or
//! pack multiple frames after a single header. An ACK is never a battery level.
use super::*;
use std::{collections::BTreeMap, sync::Mutex};

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x0ecb, 0x20d9)
            | (0x3738, 0x72)
            | (0x413c, 0xa515)
            | (0x3329, 0x4b1a | 0x4b1e | 0x4b19 | 0x4b18 | 0x4b28 | 0x4b29)
            | (0x10f5, 0x2251 | 0x2262 | 0x2253)
    )
}
const GET: [u8; 62] = {
    let mut b = [0; 62];
    b[0] = 6;
    b[1] = 7;
    b[2] = 0x80;
    b[3] = 5;
    b[4] = 0x5a;
    b[5] = 3;
    b[7] = 0xd6;
    b[8] = 0x0c;
    b
};

#[derive(Default)]
struct Stream {
    data: Vec<u8>,
    acked: bool,
}
impl Stream {
    fn add(&mut self, frame: &[u8], require_ack: bool) -> Option<u8> {
        let [7, len, _, rest @ ..] = frame else {
            return None;
        };
        self.data.extend_from_slice(rest.get(..usize::from(*len))?);
        while self.data.len() >= 4 {
            let n = usize::from(u16::from_le_bytes([self.data[2], self.data[3]]));
            if self.data[0] != 5 || !(2..=256).contains(&n) {
                self.data.remove(0);
                continue;
            }
            if self.data.len() < n + 4 {
                break;
            }
            let b = &self.data[..4 + n];
            if b[4..6] == [0xd6, 0x0c] {
                if b[1] == 0x5b {
                    self.acked = true;
                }
                if (self.acked || !require_ack)
                    && b[1] == 0x5d
                    && n >= 5
                    && b[6] == 0
                    && b[8] <= 100
                {
                    return Some(b[8]);
                }
            }
            self.data.drain(..n + 4);
        }
        None
    }
}

fn level(d: &Control, akg: bool) -> Option<u8> {
    for _ in 0..if akg { 2 } else { 1 } {
        let mut s = Stream::default();
        let mut before = d.input(7, 62);
        if akg {
            for _ in 0..31 {
                if before.as_ref().is_none_or(|v| v.get(1) == Some(&0)) {
                    break;
                }
                before = d.input(7, 62);
            }
        }
        d.write(&GET)?;
        let count = if akg { 40 } else { 12 };
        for n in 1..=count {
            wait(if akg { 15 } else { 60 });
            if let Some(b) = d.input(7, 62) {
                if !akg && before.as_ref() == Some(&b) && n < count {
                    continue;
                }
                if let Some(p) = s.add(&b, akg) {
                    return Some(p);
                }
            }
        }
    }
    None
}

pub(super) fn probe(api: &HidApi, info: &DeviceInfo) -> Option<Reading> {
    if (info.usage_page(), info.usage()) != (0xff13, 1)
        || !matches!(lengths(info)?, (62, 62, _))
        || matches!(info.vendor_id(), 0x413c | 0x03f0 | 0x0951)
    {
        return None;
    }
    Reading::new(level(&Control::open(api, info)?, false)?, false)
}

fn aw920h(r: &[u8]) -> Option<Reading> {
    if r.len() < 14
        || !r.starts_with(&[7, 0xc0, 0x0a, 9])
        || r[6] == 0
        || r[3..13].iter().fold(0, |a, b| a ^ b) != r[13]
    {
        return None;
    }
    Reading::new(if r[8] == 1 { r[11] } else { r[6] }, r[7] == 1)
}

fn alienware(api: &HidApi, info: &DeviceInfo) -> Option<Device> {
    let d = info.open_device(api).ok()?;
    let control = Control::open(api, info)?;
    let mut request = [0; 62];
    request[..3].copy_from_slice(&[6, 0xc0, 0x0a]);
    let mut s = headset("alienware:a515", "Alienware AW920H", 180);
    for _ in 0..3 {
        control.output(&request)?;
        let result = read_until(&d, 20, aw920h).or_else(|| {
            (0..10).find_map(|_| {
                wait(15);
                aw920h(&control.input(7, 62)?)
            })
        });
        if let Some(r) = result {
            s.percent = r.percent.into();
            s.charging = r.charging;
            return Some(s);
        }
    }
    None
}

fn maxwell_level(r: &[u8]) -> Option<u8> {
    r.windows(5).enumerate().find_map(|(i, s)| {
        (s[..4] == [0xd6, 0x0c, 0, 0] && s[4] <= 100 && !(i >= 3 && r[i - 3..i] == [0x5b, 3, 0]))
            .then_some(s[4])
    })
}

fn maxwell(api: &HidApi, info: &DeviceInfo, pid: u16) -> Option<Device> {
    static STATE: Mutex<BTreeMap<u16, (Instant, u32)>> = Mutex::new(BTreeMap::new());
    let cable = matches!(pid, 0x4b1a | 0x4b1e);
    if !cable && product(info, "").to_ascii_lowercase().ends_with("dongle") {
        STATE.lock().ok()?.remove(&pid);
        return None;
    }
    let d = Control::open(api, info)?;
    d.write(&GET)?;
    let mut value = None;
    let mut empty = 0;
    let mut frames = 0;
    for i in 0..10 {
        if i >= 3 && (value.is_some() || frames == 0) {
            break;
        }
        wait(60);
        if let Some(r) = d.input(7, 62) {
            frames += 1;
            if r.get(1) == Some(&0) {
                empty += 1;
            }
            value = maxwell_level(&r).or(value);
        }
    }
    let mut state = STATE.lock().ok()?;
    let (first, silent) = state.entry(pid).or_insert((Instant::now(), 0));
    *silent = if frames > 0 && frames == empty {
        silent.saturating_add(1)
    } else {
        0
    };
    let mut s = headset(
        "audeze:maxwell",
        if pid >= 0x4b28 {
            "Audeze Maxwell 2"
        } else {
            "Audeze Maxwell"
        },
        300,
    );
    if cable {
        s.via = CABLE.into();
    }
    if !cable && *silent >= 2 {
        s.detail = "请重新插拔 USB 接收器".into();
        s.asleep = true;
    } else if let Some(v) = value.filter(|v| *v > 0 || first.elapsed().as_secs() >= 90) {
        s.percent = v.into();
        s.charging = cable;
    } else {
        s.asleep = true;
    }
    Some(s)
}

fn gsi(data: &[u8]) -> Option<u8> {
    let s = String::from_utf8_lossy(data);
    if !s.contains(r#""GSI""#) {
        return None;
    }
    s.rsplit(r#""240":""#)
        .take(s.matches(r#""240":""#).count())
        .find_map(|part| {
            let v = part.split_once('"')?.0;
            if v.is_empty() || v.len() > 4 || !v.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            v.parse::<u8>().ok().filter(|x| *x <= 100)
        })
}

fn turtle(d: &Control) -> Option<u8> {
    // The receiver transports GSI over a per-connection CoAP client. Only
    // start this query session and GET GSI, never write headset parameters.
    for packet in [
        &[5, 0x5a, 2, 0, 0x42, 0x99][..],
        &[
            5, 0x5a, 10, 0, 2, 0x99, 0x40, 1, 0, 1, 0xb3, b'G', b'S', b'I',
        ],
    ] {
        for _ in 0..5 {
            d.input(7, 62);
        }
        let mut req = [0; 62];
        req[0] = 6;
        req[1] = packet.len() as u8;
        req[3..3 + packet.len()].copy_from_slice(packet);
        d.write(&req)?;
        if packet.len() == 6 {
            wait(300);
        }
    }
    let mut data = Vec::new();
    for _ in 0..30 {
        wait(30);
        if let Some(r) = d.input(7, 62)
            && let Some(payload) = r.get(3..3 + usize::from(*r.get(1)?))
        {
            data.extend_from_slice(payload);
            if let Some(v) = gsi(&data) {
                return Some(v);
            }
        }
    }
    None
}

pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    usage: (u16, u16),
    caps: (u16, u16, u16),
) -> Option<Device> {
    if usage != (0xff13, 1) || (caps.0, caps.1) != (62, 62) {
        return None;
    }
    let pid = info.product_id();
    let mut s = match info.vendor_id() {
        0x413c if info.interface_number() == 5 => return alienware(api, info),
        0x3329 => return maxwell(api, info, pid),
        0x0ecb if info.interface_number() == 3 => headset("akg:20d9", "AKG N9 Hybrid", 600),
        0x3738 => headset("endorfy:viro", "ENDORFY Viro Wireless", 180),
        0x10f5 => {
            let mut name = product(info, "Stealth 700 Gen 3");
            if !name.to_ascii_lowercase().starts_with("turtle beach") {
                name = format!("Turtle Beach {name}");
            }
            let mut s = headset("turtlebeach:stealth700", &name, 300);
            if pid == 0x2253 {
                s.via = CABLE.into();
            }
            if let Some(v) = turtle(&Control::open(api, info)?) {
                s.percent = v.into();
            } else {
                s.asleep = true;
            }
            return Some(s);
        }
        _ => return None,
    };
    s.percent = level(&Control::open(api, info)?, pid == 0x20d9)?.into();
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_ack_and_indication() {
        let mut s = Stream::default();
        let part = [7, 5, 128, 5, 0x5b, 3, 0, 0xd6];
        let last = [7, 11, 128, 12, 0, 5, 0x5d, 5, 0, 0xd6, 12, 0, 0, 97];
        assert_eq!(s.add(&part, true), None);
        assert_eq!(s.add(&last, true), Some(97));
        assert_eq!(Stream::default().add(&last, true), None);
        assert_eq!(Stream::default().add(&last, false), Some(97));
        assert_eq!(maxwell_level(&[5, 0x5b, 3, 0, 0xd6, 12, 0, 0, 97]), None);
    }
    #[test]
    fn alienware_xor_and_turtle_record() {
        let mut r = [7, 0xc0, 10, 9, 0, 0, 40, 1, 1, 0, 0, 70, 0, 0];
        assert!(aw920h(&r).is_none());
        r[13] = r[3..13].iter().fold(0, |a, b| a ^ b);
        assert_eq!(aw920h(&r), Reading::new(70, true));
        assert_eq!(gsi(br#""GSI" "240":"63" "240":"87""#), Some(87));
        assert_eq!(gsi(br#""GSI" "240":"120""#), None);
    }
}
