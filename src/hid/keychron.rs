//! Keychron Link receivers expose independent interfaces for keyboards,
//! trackballs and mice. Never send an unnumbered request to a numbered channel.

use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, WIRELESS, lengths, query};
use std::{thread, time::Duration};

fn legacy_name(pid: u16) -> Option<&'static str> {
    Some(match pid {
        0xD032 | 0xD033 => "Keychron M3",
        0xD035 => "Keychron M1",
        0xD036 | 0xD03E => "Keychron M3 mini",
        0xD03B => "Keychron M2",
        0xD03D => "Keychron M2 mini",
        0xD03F => "Keychron M6",
        0xD044 => "Keychron M7",
        _ => return None,
    })
}

fn keyboard_name(pid: u16) -> Option<&'static str> {
    Some(match pid {
        // Keychron/qmk_firmware, wireless_playground, q10_max/{ansi,iso}_encoder/info.json
        0x08A0 | 0x08A1 => "Keychron Q10 Max",
        0x0A50..=0x0A58 => "Keychron K5 Max",
        0x0A80..=0x0A85 => "Keychron K8 Max",
        0x1260 => "Keychron Q6 Ultra 8K",
        _ => return None,
    })
}

pub(super) fn known(pid: u16) -> bool {
    legacy_name(pid).is_some()
        || keyboard_name(pid).is_some()
        || matches!(
            pid,
            0xD026
                | 0xD028
                | 0xD029
                | 0xD030
                | 0xD031
                | 0xD038
                | 0xD048
                | 0xD05A
                | 0xD062
                | 0xD09D
                | 0x0440
        )
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    let open = || info.open_device(api).ok();
    match usage {
        (0x008C, 1) if matches!(pid, 0xD030 | 0xD031) || legacy_name(pid).is_some() => {
            // A barcode HID collection with the same usage exists on the
            // keyboard receiver. Require the exact mouse report size.
            if lengths(info)?.2 != 1001 {
                return None;
            }
            legacy(&open()?, pid)
        }
        (0xFF60, 0x61)
            if matches!(pid, 0xD026 | 0xD028 | 0xD030 | 0xD031 | 0x0440)
                || keyboard_name(pid).is_some() =>
        {
            let (input, output, _) = lengths(info)?;
            if input != 33 || output != 33 {
                return None;
            }
            raw(&open()?, pid)
        }
        (0xFFC1, 1)
            if matches!(
                pid,
                0xD026 | 0xD028 | 0xD029 | 0xD048 | 0xD05A | 0xD062 | 0xD09D
            ) =>
        {
            let (input, output, _) = lengths(info)?;
            if input != 64 || output != 64 {
                return None;
            }
            ultra(&open()?, pid)
        }
        (0xFF0A, 1) if matches!(pid, 0xD038 | 0xD05A | 0xD09D) => {
            let (input, output, _) = lengths(info)?;
            if input != 65 || output != 65 {
                return None;
            }
            launcher(&open()?, pid)
        }
        _ => None,
    }
}

fn legacy_reply(r: &[u8]) -> Option<(u16, Reading)> {
    let [0x51, 6, 1, _, 0x34, 0x34, lo, hi, _, _, _, pct, ch, ..] = r else {
        return None;
    };
    let pid = u16::from_le_bytes([*lo, *hi]);
    if pid == 0 || pid == 0xFFFF || *ch > 1 {
        return None;
    }
    Some((pid, Reading::new(*pct, *ch == 1)?))
}

fn legacy(d: &HidDevice, pid: u16) -> Option<Device> {
    d.send_feature_report(&[0x51, 6]).ok()?;
    for _ in 0..5 {
        thread::sleep(Duration::from_millis(40));
        let mut buf = [0u8; 1001];
        buf[0] = 0x51;
        let Ok(n) = d.get_feature_report(&mut buf) else {
            continue;
        };
        if let Some((model, value)) = legacy_reply(buf.get(..n)?) {
            let wired = legacy_name(pid).is_some();
            let id = if wired { pid } else { model };
            let name = legacy_name(id).unwrap_or("Keychron mouse");
            return Some(value.device(format!("keychron:{id:04X}"), name, "mouse", wired));
        }
    }
    None
}

/// Slots are five bytes each: vendor, product, connection. The Nape Pro
/// receiver writes its product ID big-endian; others use little-endian.
fn slots(payload: &[u8], max: usize, big_endian: bool) -> impl Iterator<Item = u16> + '_ {
    payload
        .as_chunks::<5>()
        .0
        .iter()
        .take(max)
        .filter_map(move |s| {
            if s[0..2] != [0x34, 0x34] || s[4] != 1 {
                return None;
            }
            let id = if big_endian {
                u16::from_be_bytes([s[2], s[3]])
            } else {
                u16::from_le_bytes([s[2], s[3]])
            };
            (id != 0 && id != 0xFFFF).then_some(id)
        })
}

fn qmk(r: &[u8]) -> Option<Reading> {
    let [0xA4, pct, lo, hi, state, _, _, ..] = r else {
        return None;
    };
    let mv = u16::from_le_bytes([*lo, *hi]);
    if *state > 2 || (mv != 0 && !(2000..=5000).contains(&mv)) || r[1..].iter().all(|b| *b == 0) {
        return None;
    }
    Some(Reading::new(*pct, *state == 1)?.voltage(mv))
}

fn zmk(r: &[u8]) -> Option<Reading> {
    // Stock firmware can echo the command with a zero payload.
    match r {
        [0xA7, 0x31, pct @ 1..=100, ch @ 0..=1, ..] => Reading::new(*pct, *ch == 1),
        _ => None,
    }
}

fn raw(d: &HidDevice, pid: u16) -> Option<Device> {
    let nape = matches!(pid, 0xD026 | 0x0440);
    let wired = keyboard_name(pid).is_some() || pid == 0x0440;
    let id = if wired {
        pid
    } else {
        query(d, &[0, 0xB2], 300, |r| {
            let [0xB2, count, payload @ ..] = r else {
                return None;
            };
            let max = if matches!(pid, 0xD026 | 0xD028) {
                3
            } else {
                (*count as usize).min(5)
            };
            slots(payload, max, nape).find(|model| match pid {
                0xD026 => *model == 0x4004,
                0xD028 => *model == 0x1260,
                _ => legacy_name(*model).is_none() && *model < 0xD000,
            })
        })?
    };
    let reading = if nape || id == 0x1260 {
        query(d, &[0, 0xA7, 0x31], 600, zmk)
    } else {
        let first = query(d, &[0, 0xA4], 400, qmk);
        if first.is_none() && !wired {
            // After the receiver wakes, the first request can be lost.
            query(d, &[0, 0xA4], 850, qmk)
        } else {
            first
        }
    };
    if nape {
        return Some(reading?.device("keychron:nape".into(), "Keychron Nape Pro", "mouse", wired));
    }
    let key = format!("keychron-kb:{id:04X}");
    let name = keyboard_name(id).unwrap_or("Keychron keyboard");
    if let Some(r) = reading {
        return Some(r.device(key, name, "keyboard", wired));
    }
    // Report an occupied slot separately from the absence of a battery
    // report. A4/A7 require compatible firmware; never change firmware here.
    (!wired).then(|| Device {
        key,
        name: name.into(),
        kind: "keyboard".into(),
        via: WIRELESS.into(),
        detail: "接收器已连接，暂未收到电量。".into(),
        grace_sec: 1800,
        ..Device::default()
    })
}

fn ultra_power(r: &[u8]) -> Option<Reading> {
    if !matches!(r, [0xB3 | 0xB4, 6, ..]) {
        return None;
    }
    let power = *r.get(20)?;
    if power == 0 {
        return None;
    }
    Reading::new(power & 0x7F, power & 0x80 != 0)
}

fn ultra(d: &HidDevice, pid: u16) -> Option<Device> {
    let wired = matches!(pid, 0xD048 | 0xD062 | 0xD09D);
    let model = if wired {
        pid
    } else {
        query(d, &[0xB5, 3], 600, |r| {
            let [0xB5 | 0xB6, 3, _, payload @ ..] = r else {
                return None;
            };
            slots(payload, 3, false).find(|id| {
                if pid == 0xD026 {
                    matches!(*id, 0xD062 | 0xD064)
                } else {
                    keyboard_name(*id).is_none()
                }
            })
        })?
    };
    let value = query(d, &[0xB3, 6], 600, ultra_power)?;
    let name = match model {
        0xD062 => "Keychron BM25",
        0xD064 => "Keychron M6",
        0xD048 => "Keychron M5",
        0xD09D => "Keychron G6 HE 8K",
        _ => "Keychron mouse",
    };
    Some(value.device(format!("keychron:{model:04X}"), name, "mouse", wired))
}

fn launcher_cmd(cmd: u8, sub: u8) -> [u8; 65] {
    let mut req = [0; 65];
    req[1..5].copy_from_slice(&[cmd, 0, 0x81, sub]);
    req[64] = req[..64].iter().copied().fold(0xA1u8, u8::wrapping_sub);
    req
}

fn launcher(d: &HidDevice, pid: u16) -> Option<Device> {
    let ask = |cmd, sub| {
        query(d, &launcher_cmd(cmd, sub), 600, |r| {
            (r.len() >= 13 && r[0] == cmd && r[3] == sub).then(|| r.to_vec())
        })
    };
    let first = ask(1, 1)?;
    let tag = u16::from_le_bytes([first[6], first[7]]);
    let mut name = "Keychron mouse";
    let value = if tag == 0x3434 {
        Reading::new(first[11], first[10] != 0)?
    } else if tag == 0x362D || pid != 0xD038 {
        let r = if pid == 0xD09D { first } else { ask(0x41, 1)? };
        if r[10] > 3 || r[11] == 0 {
            return None;
        }
        Reading::new(r[11], r[10] == 1)?
    } else {
        let r = ask(0x41, 1)?;
        if r[6] == 0 {
            return None;
        }
        if let Some(reply) = ask(0x40, 0) {
            name = match u16::from_le_bytes([reply[4], reply[5]]) {
                0x0620 | 0x0622 => "Keychron M3 mini 4K",
                0x0621 => "Keychron M4 4K",
                0x0624 => "Keychron M6 4K",
                0x07A0 => "Keychron M3 4K",
                _ => "Keychron 4K mouse",
            };
        }
        Reading::new(r[6], r[5] != 0)?
    };
    Some(value.device(format!("keychron:{pid:04X}"), name, "mouse", pid == 0xD09D))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identify_q10_max_on_link() {
        let id = slots(&[0x34, 0x34, 0xA0, 8, 1], 1, false).next().unwrap();
        assert_eq!(keyboard_name(id), Some("Keychron Q10 Max"));
        assert_eq!(
            qmk(&[0xA4, 72, 0xA0, 0x0F, 0, 4, 0]),
            Some(Reading {
                percent: 72,
                charging: false,
                mv: 4000
            })
        );
        assert!(qmk(&[0xA4, 72, 0xFF, 0xFF, 0, 4, 0]).is_none());
    }

    #[test]
    fn legacy_requires_status_vendor_and_level() {
        let mut r = [0x51, 6, 1, 0, 0x34, 0x34, 0x33, 0xD0, 0, 0, 0, 64, 1];
        assert_eq!(
            legacy_reply(&r),
            Some((0xD033, Reading::new(64, true).unwrap()))
        );
        assert!(legacy_reply(&r[..12]).is_none());
        for i in [0, 1, 2, 4, 5, 11, 12] {
            let old = r[i];
            r[i] = 255;
            assert!(legacy_reply(&r).is_none());
            r[i] = old;
        }
    }

    #[test]
    fn link_filters_idle_and_off_brand_devices() {
        let payload = [
            0x34, 0x34, 0x80, 0x0A, 0, 0x34, 0x34, 0x50, 0x0A, 1, 0x11, 0x22, 0x33, 0x44, 1,
        ];
        assert_eq!(slots(&payload, 3, false).collect::<Vec<_>>(), [0x0A50]);
        assert_eq!(slots(&payload, 1, false).count(), 0);
        assert_eq!(
            slots(&[0x34, 0x34, 0x40, 4, 1], 3, true).next(),
            Some(0x4004)
        );
    }

    #[test]
    fn keyboard_echo_is_not_an_empty_battery() {
        assert!(zmk(&[0xA7, 0x31, 0, 0]).is_none());
        assert!(qmk(&[0xA4, 0, 0, 0, 0, 0, 0]).is_none());
        assert!(qmk(&[0xFF, 50, 0, 0, 0, 0, 0]).is_none());
        assert_eq!(
            qmk(&[0xA4, 60, 0xD8, 0x0E, 1, 2, 1]),
            Some(Reading {
                percent: 60,
                charging: true,
                mv: 3800
            })
        );
    }

    #[test]
    fn ultra_and_launcher_frames() {
        let mut r = [0; 64];
        r[..2].copy_from_slice(&[0xB4, 6]);
        r[20] = 0x80 | 75;
        assert_eq!(ultra_power(&r), Reading::new(75, true));
        r[20] = 255;
        assert!(ultra_power(&r).is_none());
        assert_eq!(launcher_cmd(1, 1)[64], 0x1E);
        assert_eq!(launcher_cmd(0x41, 1)[64], 0xDE);
        assert_eq!(launcher_cmd(0x40, 0)[64], 0xE0);
    }
}
