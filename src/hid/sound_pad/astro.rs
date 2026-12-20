//! A50 (Gen 3, Gen 4, Gen 5, X) and A20 stations.
use super::*;

pub(super) fn model(vid: u16, pid: u16) -> Option<&'static str> {
    Some(match (vid, pid) {
        (0x046d, 0x0b0b) => "ASTRO A50 X",
        (0x046d, 0x0b1c) => "ASTRO A50 Gen 5",
        (0x9886, 0x2a | 0x2c | 0x2d) => "ASTRO A50 Gen 4",
        (0x9886, 0x15 | 0x14 | 0x18 | 0x1d | 0x26) => "ASTRO A50 Gen 3",
        (0x9886, 0x37..=0x39 | 0x43..=0x45) => "ASTRO A20 Wireless",
        _ => return None,
    })
}

fn modern(r: &[u8]) -> Option<Reading> {
    let [2, 12, n @ 6..=255, 0, 6, 0 | 12, p, _, c, ..] = *r else {
        return None;
    };
    if usize::from(n) + 3 > r.len() {
        return None;
    }
    Reading::new(p, c != 0)
}

fn legacy(d: &HidDevice, mut s: Device) -> Option<Device> {
    let mut framing = None;
    let mut get = |cmd| {
        for numbered in [true, false] {
            if framing.is_some_and(|v| v != numbered) {
                continue;
            }
            let mut req = if numbered {
                vec![2, cmd]
            } else {
                vec![0, 2, cmd]
            };
            if cmd == 0x72 {
                req.extend_from_slice(&[1, 1]);
            }
            if let Some(reply) = query(d, &req, 500, |r| match r {
                [2, 1, _, _, ..] => Some(Err(())),
                [2, 2, _, _, ..] => Some(Ok(r.to_vec())),
                _ => None,
            }) {
                framing = Some(numbered);
                return Some(reply);
            }
        }
        None
    };
    let status = get(0x54).and_then(Result::ok).map(|b| b[3]);
    if status.is_some_and(|b| b & 3 == 0) {
        s.connected = false;
        return Some(s);
    }
    let docked = status.is_some_and(|b| b & 1 != 0);
    let level = match get(0x7c)? {
        Ok(r) => r[3],
        Err(()) if status.is_some() => {
            let r = get(0x72)?.ok()?;
            if r.len() < 19 || r[2] & 63 < 16 || r[15..17] != [2, 4] {
                return None;
            }
            r[17]
        }
        _ => return None,
    };
    if level & 127 > 100 {
        return None;
    }
    s.percent = (level & 127).into();
    s.charging = level & 128 != 0 || (docked && s.percent < 100);
    if docked {
        s.detail = "docked".into();
    }
    Some(s)
}

pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    name: &str,
    usage: (u16, u16),
    (i, o, _): (u16, u16, u16),
) -> Option<Device> {
    let key = format!("astro:{:04x}", info.product_id());
    if info.vendor_id() == 0x046d {
        if usage != (0xff32, 0x74) || i != 64 || o != 64 {
            return None;
        }
        return Some(
            query(
                &info.open_device(api).ok()?,
                &[2, 12, 3, 0, 6, 12],
                1000,
                modern,
            )?
            .device(key, name, "headset", false),
        );
    }
    if !matches!(usage.0, 0xff32 | 0xff31 | 0xff00) || i < 64 || o < 64 {
        return None;
    }
    let mut s = headset(&key, name, 1800);
    if let Ok(d) = info.open_device(api) {
        legacy(&d, s)
    } else {
        s.asleep = true;
        s.detail = "Astro Command Center".into();
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modern_checks_id_length_and_level() {
        assert_eq!(
            modern(&[2, 12, 6, 0, 6, 12, 54, 0, 1]),
            Reading::new(54, true)
        );
        assert_eq!(modern(&[2, 12, 7, 0, 6, 12, 54, 0, 1]), None);
        assert_eq!(modern(&[2, 12, 6, 0, 6, 11, 54, 0, 1]), None);
    }
}
