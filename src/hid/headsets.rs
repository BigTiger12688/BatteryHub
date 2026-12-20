//! Device-specific USB headsets using query/reply rather than HID++.
//! The payload is accepted only on the expected report and transaction.
use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, query, read_until};
use std::sync::atomic::{AtomicU16, Ordering};

fn model(vid: u16, pid: u16) -> Option<&'static str> {
    Some(match (vid, pid) {
        (0x054C, 0x0FA8) => "Sony INZONE H9 II",
        (0x054C, 0x0EBF) => "Sony INZONE H5",
        (0x054C, 0x0EC2) => "Sony INZONE Buds",
        (0x046D, 0x0AF7) => "Logitech G PRO X 2 LIGHTSPEED",
        (0x046D, 0x0B18) => "Logitech G522 LIGHTSPEED",
        (0x046D, 0x0B21) => "Logitech G325 LIGHTSPEED",
        (0x046D, 0x0B35) => "Logitech ASTRO A20 X",
        (0x046D, 0x0B39) => "Logitech G321 LIGHTSPEED",
        (0x046D, 0x0AD8) => "Logitech G735",
        _ => return None,
    })
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    model(vid, pid).is_some()
}

fn checksum(b: &[u8]) -> u8 {
    b.iter().copied().fold(0, u8::wrapping_add)
}

pub(crate) fn sony_request(id: u16) -> [u8; 14] {
    let [lo, hi] = id.to_le_bytes();
    let mut r = [2, 12, 1, 0, 0xFC, 8, 0x96, 0xC3, 0x41, 4, 1, lo, hi, 0];
    r[13] = checksum(&r[6..13]);
    r
}

fn sony_payload(r: &[u8], id: u16) -> Option<&[u8]> {
    let [2, len @ 14..=62, body @ ..] = r else {
        return None;
    };
    let packet = body.get(..*len as usize)?;
    sony_body(packet, id)
}

pub(crate) fn sony_body(packet: &[u8], id: u16) -> Option<&[u8]> {
    if !(14..=258).contains(&packet.len()) {
        return None;
    }
    let (&sum, data) = packet.split_last()?;
    if !matches!(
        data,
        [4, 0xFF, _, 0, 0x96, 0xC3, 0x10..=0x1F, 4, 0x10 | 0xA0, ..]
    ) || data[9..11] != id.to_le_bytes()
        || data[2] as usize + 3 != packet.len()
        || checksum(&data[3..]) != sum
    {
        return None;
    }
    data.get(11..)
}

fn sony(d: &HidDevice, buds: bool, name: &str, pid: u16) -> Option<Device> {
    static ID: AtomicU16 = AtomicU16::new(2);
    let id = ID.fetch_add(1, Ordering::Relaxed).max(2);
    let mut s = Device {
        key: format!("headset:054C:{pid:04X}"),
        name: name.into(),
        kind: "headset".into(),
        via: super::WIRELESS.into(),
        grace_sec: 60,
        ..Device::default()
    };
    let p = query(d, &sony_request(id), 1500, |r| {
        let p = sony_payload(r, id)?;
        (p.len() >= if buds { 6 } else { 2 }).then(|| p.to_vec())
    });
    let Some(p) = p else {
        if buds {
            s.connected = false;
            return Some(s);
        }
        return None;
    };
    if !buds {
        s.connected = p[1] != 255;
        if p[1] <= 100 {
            s.percent = p[1].into();
        }
        s.charging = p[0] != 0;
        return Some(s);
    }
    s.percent = [p[1], p[3]]
        .into_iter()
        .filter(|p| *p <= 100)
        .min()
        .map_or(-1, i32::from);
    s.connected = s.percent >= 0;
    s.batteries = ["Left", "Right", "Case"]
        .into_iter()
        .zip([p[1], p[3], p[5]])
        .filter(|(_, v)| *v <= 100)
        .map(|(label, v)| crate::Component {
            name: label.into(),
            percent: v.into(),
            full: v == 100,
            charging: false,
            ..Default::default()
        })
        .collect();
    s.detail = s
        .batteries
        .iter()
        .map(|c| format!("{} {}%", c.name, c.percent))
        .collect::<Vec<_>>()
        .join(" · ");
    Some(s)
}

fn frame(prefix: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = prefix.to_vec();
    out.extend_from_slice(&[(payload.len() + 1) as u8, 0]);
    out.extend_from_slice(payload);
    out
}

fn message<'a>(r: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let [len @ 2..=255, 0, payload @ ..] = r.strip_prefix(prefix)? else {
        return None;
    };
    payload.get(..usize::from(*len) - 1)
}

fn bridged(r: &[u8], prefix: &[u8], bridge: u8, feature: u8, operation: u8) -> Option<Vec<u8>> {
    let [b, 0x10, _, _, 0, f, op, data @ ..] = message(r, prefix)? else {
        return None;
    };
    (*b == bridge && *f == feature && *op == operation).then(|| data.to_vec())
}

fn centurion(d: &HidDevice, pid: u16) -> Option<Reading> {
    let prefix: &[u8] = if pid == 0x0AF7 {
        &[0x51]
    } else {
        &[0x50, 0x23]
    };
    let bridge = query(d, &frame(prefix, &[0, 1, 0, 3]), 1500, |r| {
        match message(r, prefix)? {
            [0, 1, bridge @ 1..=254, ..] => Some(*bridge),
            _ => None,
        }
    })?;
    let call = |feature, op, params: &[u8]| {
        let mut p = vec![bridge, 0x11, 0, (params.len() + 3) as u8, 0, feature, op];
        p.extend_from_slice(params);
        query(d, &frame(prefix, &p), 1500, |r| {
            bridged(r, prefix, bridge, feature, op)
        })
    };
    let index = *call(0, 1, &[1, 4])?.first()?;
    if index == 0 || index == 255 {
        return None;
    }
    let status = call(index, 1, &[])?;
    let mut value = Reading::new(*status.first()?, matches!(status.get(2), Some(1..=3)))?;
    if pid == 0x0B21
        && let Some(v) = call(index, 0x11, &[])
        && let [hi, lo, ..] = v[..]
    {
        let mv = u16::from_be_bytes([hi, lo]);
        if (2500..=4500).contains(&mv) {
            value.mv = mv;
        }
    }
    Some(value)
}

fn g735(d: &HidDevice) -> Option<Reading> {
    let call = |feature, params: &[u8]| {
        let mut req = vec![
            0xF2, 1, 5, 0x1E, 0xFA, 0x82, 0x40, 0xCE, 0, 0, 0, 0x20, 0, 0, 0, 0, feature, 0x0B,
        ];
        req.extend_from_slice(params);
        query(d, &req, 500, |r| {
            (r.len() >= 21 && r.starts_with(&[0xF2, 0]) && r[16..18] == [feature, 0x0B])
                .then(|| r[18..21].to_vec())
        })
    };
    let index = call(0, &[1, 4])?[0];
    if index == 0 || index == 255 {
        return None;
    }
    let p = call(index, &[])?;
    Reading::new(p[0], matches!(p[2], 1..=3))
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let name = model(vid, pid)?;
    let open = || info.open_device(api).ok();
    let (i, o, f) = lengths(info)?;
    let (value, detail) = match (vid, pid, usage) {
        (0x054C, _, (0xFF04, _)) if i >= 15 && o >= 64 => {
            return sony(&open()?, pid == 0x0EC2, name, pid);
        }
        (0x046D, 0x0AD8, (0xFF03, 1)) if i == 271 && o == 271 => (g735(&open()?)?, String::new()),
        (0x046D, 0x0B39, (0xFF00, 0x0212)) if info.interface_number() == 3 && i > 14 && f >= 3 => {
            let d = open()?;
            d.send_feature_report(&[0x24, 0x2B, 0]).ok()?;
            let reading = read_until(&d, 800, |r| {
                if !r.starts_with(&[0x27, 0x2B, 0, 0x0B]) {
                    return None;
                }
                Reading::new(*r.get(14)?, false)
            })?;
            (reading, String::new())
        }
        (0x046D, 0x0AF7 | 0x0B18 | 0x0B21 | 0x0B35, (0xFFA0, 1)) if i >= 64 && o >= 64 => {
            let d = open()?;
            let value = centurion(&d, pid).or_else(|| {
                if pid != 0x0af7 {
                    return None;
                }
                query(&d, &[0x51, 8, 0, 3, 0x1a, 0, 3, 0, 4, 10], 1500, |r| {
                    if r.len() >= 13 && r.starts_with(&[0x51, 11]) && r[8] == 4 {
                        Reading::new(r[10], r[12] == 2)
                    } else {
                        None
                    }
                })
            })?;
            (value, String::new())
        }
        _ => return None,
    };
    let mut s = value.device(
        format!("headset:{vid:04X}:{pid:04X}"),
        name,
        "headset",
        false,
    );
    s.detail = detail;
    s.grace_sec = 60;
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sony_packet_and_transaction_checks() {
        assert_eq!(
            sony_request(2),
            [2, 12, 1, 0, 0xFC, 8, 0x96, 0xC3, 0x41, 4, 1, 2, 0, 0xA1]
        );
        // H9 event from upstream sony_inzone_protocol_test.cpp with HID envelope.
        let mut r = [
            2, 14, 4, 0xFF, 11, 0, 0x96, 0xC3, 0x14, 4, 0x10, 2, 0, 0, 50, 0xB5,
        ];
        assert_eq!(sony_payload(&r, 2), Some(&[0, 50][..]));
        assert!(sony_payload(&r, 3).is_none());
        assert!(sony_payload(&r[..15], 2).is_none());
        r[15] ^= 1;
        assert!(sony_payload(&r, 2).is_none());
    }
    #[test]
    fn g325_ignores_receiver_ack() {
        let pre = &[0x50, 0x23];
        let ack = frame(pre, &[3, 0x11]);
        let answer = frame(pre, &[3, 0x10, 0, 6, 0, 7, 1, 10, 10, 0]);
        assert!(bridged(&ack, pre, 3, 7, 1).is_none());
        assert!(bridged(&answer, pre, 3, 7, 0x11).is_none());
        assert_eq!(bridged(&answer, pre, 3, 7, 1), Some(vec![10, 10, 0]));
        assert!(message(&answer[..6], pre).is_none());
    }
}
