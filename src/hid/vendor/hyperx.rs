//! HyperX Cloud and Pulsefire receiver protocols, based on upstream hyperx.cpp.
//! Distinguish Kingston and HP revisions by both USB identifiers and HID layout.
use super::super::{CABLE, WIRELESS, lengths, query};
use crate::Device;
use hidapi::{DeviceInfo, HidApi, HidDevice};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    thread::sleep,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Protocol {
    Cloud3,
    Cloud3S,
    Cloud2,
    Kingston,
    Alpha,
    Alpha2,
    Haste,
    Haste2,
    Dart,
    Stinger,
    Flight,
}

pub(super) fn model(vid: u16, pid: u16) -> Option<(Protocol, &'static str)> {
    use Protocol::*;
    Some(match (vid, pid) {
        (0x03f0, 0x0fcc | 0x05b7 | 0x0c9d) => (Cloud3, "Cloud III Wireless"),
        (0x03f0, 0x069f | 0x0995 | 0x0795) => (Cloud3, "Cloud II Core Wireless"),
        (0x03f0, 0x06be | 0x02cc) => (Cloud3S, "Cloud III S Wireless"),
        (0x03f0, 0x03c6) => (Cloud3S, "Cloud Stinger 3 Wireless"),
        (0x03f0, 0x0696 | 0x018b) => (Cloud2, "Cloud II Wireless"),
        (0x03f0, 0x0c8c) => (Cloud2, "Cloud Flight for PS"),
        (0x0951, 0x1718) => (Kingston, "Cloud II Wireless"),
        (0x03f0, 0x0d93) => (Cloud2, "Cloud Stinger 2 Wireless"),
        (0x0951, 0x16ea | 0x16eb) => (Kingston, "Cloud Flight S"),
        (0x03f0, 0x098d) => (Alpha, "Cloud Alpha Wireless"),
        (0x03f0, 0x08be) => (Alpha2, "Cloud Alpha 2 Wireless"),
        (0x03f0, 0x028e | 0x048e) => (Haste, "Pulsefire Haste Wireless"),
        (0x03f0, 0x0ab5) => (Haste2, "Pulsefire Haste 2 Core Wireless"),
        (0x03f0, 0x0d97 | 0x0f98) => (Haste2, "Pulsefire Haste 2 Wireless"),
        (0x03f0, 0x0da0) => (Haste2, "Pulsefire Haste 2 Mini"),
        (0x03f0, 0x06bf) => (Haste2, "Pulsefire Saga Pro"),
        (0x0951, 0x16e1) => (Dart, "Pulsefire Dart"),
        (0x0951, 0x16c4 | 0x1723 | 0x1749) | (0x03f0, 0x0e90) => (Flight, "Cloud Flight"),
        (0x03f0, 0x0a8e) => (Stinger, "Cloud Stinger Core Wireless DTS"),
        (0x0951, 0x173f) => (Stinger, "Cloud Core Wireless"),
        (0x03f0, 0x0a93 | 0x0b93) | (0x0951, 0x170b | 0x1713) => {
            (Stinger, "Cloud Stinger Core Wireless")
        }
        _ => return None,
    })
}

fn accepts(
    protocol: Protocol,
    pid: u16,
    usage: (u16, u16),
    (input, output, feature): (u16, u16, u16),
) -> bool {
    use Protocol::*;
    if usage.0 < 0xff00 {
        return false;
    }
    match protocol {
        Cloud3 if matches!(pid, 0x069f | 0x0995 | 0x0795) => input >= 62 && output >= 62,
        Cloud3 => input == 62 && output == 62,
        Cloud3S => input == 64 && output == 64,
        Cloud2 => usage == (0xff90, 0x0303) && input >= 8 && output >= 4,
        Kingston => usage == (0xff13, 1) && input == 62 && output == 62,
        Alpha | Flight => input >= 5 && output >= 3,
        Alpha2 => usage == (0xff13, 0xff00) && input >= 8 && output >= 2,
        Haste => usage == (0xff00, 1) && input >= 65 && output >= 65,
        Haste2 => input >= 8 && output >= 2,
        Dart => usage.0 == 0xff00 && input >= 6 && output >= 2,
        Stinger => usage == (0xff00, 1) && feature >= 32,
    }
}

fn level(n: u8) -> Option<i32> {
    (n <= 100).then_some(i32::from(n))
}

fn reply(d: &HidDevice, cmd: &[u8], prefix: &[u8], min: usize) -> Option<Vec<u8>> {
    query(d, cmd, 800, |r| {
        (r.len() >= min && r.starts_with(prefix)).then(|| r.to_vec())
    })
}

fn cloud2(d: &HidDevice, kingston: bool, status: &mut Device) -> Option<()> {
    let get = |cmd| {
        if kingston {
            let req = [
                6, 0, 2, 0, 0x9a, 0, 0, 0x68, 0x4a, 0x8e, 0x0a, 0, 0, 0, 0xbb, cmd, 0,
            ];
            reply(d, &req, &[0x0b, 0, 0xbb, cmd], 8)
        } else {
            let req = [6, 0xff, 0xbb, cmd];
            reply(d, &req, &req, 8)
        }
    };
    let r = get(2)?;
    status.percent = level(r[7])?;
    if !kingston {
        status.millivolts = u16::from_be_bytes([r[5], r[6]]).into();
    }
    status.charging = get(3).is_some_and(|r| r[4] == 1);
    Some(())
}

fn haste_heartbeat(r: &[u8], dart: bool) -> Option<(i32, bool)> {
    if r.len() < 6 || r[0] != 0x51 {
        return None;
    }
    if dart && r[1..4] != [0, 0, 3] {
        return None;
    } // 51 00 02 EC 05 is NOT 5%
    if !dart && r[4] == 0 {
        return None;
    }
    Some((level(r[4])?, r[5] == 1 || (!dart && r[5] == 2)))
}

fn next_gen(d: &HidDevice, mouse: bool, status: &mut Device) -> Option<()> {
    let link = reply(d, &[0x52, 1], &[0x53, 1], 8);
    if !mouse && link.is_none() {
        return None;
    }
    status.connected = status.via == CABLE || link.is_none_or(|r| r[2] != 0);
    if mouse && status.via != CABLE {
        // Receivers can briefly report 40% just after reconnection.
        static LINKS: Mutex<BTreeMap<String, Option<Instant>>> = Mutex::new(BTreeMap::new());
        let mut links = LINKS.lock().ok()?;
        let now = Instant::now();
        let since = links
            .entry(status.key.clone())
            .or_insert(now.checked_sub(Duration::from_secs(6)));
        if !status.connected {
            *since = None;
            return Some(());
        }
        if since.get_or_insert(now).elapsed() < Duration::from_secs(6) {
            status.asleep = true;
            return Some(());
        }
    }
    if !status.connected {
        return Some(());
    }
    for _ in 0..4 {
        let r = query(d, &[0x50, 2], 800, |r| {
            (r.starts_with(&[0xff]) || (r.starts_with(&[0x51, 2]) && r.len() >= 8))
                .then(|| r.to_vec())
        })?;
        if r[0] == 0xff {
            if !mouse {
                return None;
            }
            sleep(Duration::from_millis(30));
            continue;
        }
        status.percent = level(r[2])?;
        status.charging = r[3] == 1 || (mouse && r[3] == 2);
        status.millivolts = u16::from_le_bytes([r[6], r[7]]).into();
        return Some(());
    }
    None
}

fn stinger_level(mv: u16, charging: bool) -> i32 {
    let curve = if charging {
        [
            4130, 4090, 4050, 4000, 3967, 3946, 3930, 3916, 3871, 3831, 3400,
        ]
    } else {
        [
            4121, 4042, 3954, 3905, 3838, 3785, 3763, 3738, 3700, 3651, 3517,
        ]
    };
    let mv = i32::from(mv);
    for (i, pair) in curve.windows(2).enumerate() {
        if mv >= pair[1] {
            let drop = (pair[0] - mv).max(0) * 10 / (pair[0] - pair[1]);
            return 100 - (i as i32 * 10) - drop;
        }
    }
    0
}

fn stinger(d: &HidDevice, size: u16, status: &mut Device) -> Option<()> {
    let get = |req: &[u8], battery: bool| {
        d.send_feature_report(req).ok()?;
        for _ in 0..10 {
            sleep(Duration::from_millis(20));
            let mut r = vec![0; size.into()];
            r[0] = 0xff;
            if d.get_feature_report(&mut r).ok()? < 13 || r[0] != 0xff {
                continue;
            }
            if r[1..3] != [1, 0] && (r[1..3] == [0x12, 5]) == battery {
                return Some(r);
            }
        }
        None
    };
    let r = get(
        &[
            0xff, 7, 0, 0xfd, 4, 0, 0, 2, 0x82, 3, 5, 0x29, 0x0f, 0, 0, 3, 0x68, 0x10, 0, 0,
        ],
        false,
    )?;
    status.connected = r[11] == 1;
    if !status.connected {
        return Some(());
    }
    let r = get(
        &[0xff, 7, 0, 0xfd, 4, 0x0c, 0xf1, 2, 1, 4, 0xf0, 0x0c],
        true,
    )?;
    let mv = u16::from_le_bytes([r[11], r[12]]);
    if !matches!(r[9], 3 | 5 | 6) || !(3000..=4500).contains(&mv) {
        return None;
    }
    status.millivolts = mv.into();
    status.charging = r[9] == 5;
    status.percent = if r[9] == 6 {
        100
    } else {
        stinger_level(mv, status.charging)
    };
    Some(())
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    use Protocol::*;
    let pid = info.product_id();
    let (protocol, model) = model(info.vendor_id(), pid)?;
    let caps = lengths(info)?;
    if !accepts(protocol, pid, usage, caps) {
        return None;
    }
    let d = info.open_device(api).ok()?;
    let mouse = matches!(protocol, Haste | Haste2 | Dart);
    let id = match pid {
        0x0795 => 0x0995,
        0x048e => 0x028e,
        0x0d97 => 0x0f98,
        _ => pid,
    };
    let mut s = Device {
        key: format!("hyperx:{id:04x}"),
        name: format!("HyperX {model}"),
        kind: if mouse { "mouse" } else { "headset" }.into(),
        via: if matches!(pid, 0x048e | 0x0d97) {
            CABLE
        } else {
            WIRELESS
        }
        .into(),
        grace_sec: if mouse { 1800 } else { 0 },
        ..Device::default()
    };
    match protocol {
        Cloud3 => {
            let get = |cmd| reply(&d, &[0x66, cmd], &[0x66, cmd], 5);
            s.connected = get(0x82)?[2] != 0;
            if s.connected {
                s.charging = get(0x8a).is_some_and(|r| r[2] == 1);
                let r = get(0x89)?;
                s.percent = level(r[4])?;
                s.millivolts = u16::from_be_bytes([r[2], r[3]]).into();
            }
        }
        Cloud3S => {
            let get = |cmd| {
                query(&d, &[0x0c, 2, 3, 1, 0, cmd], 800, |r| {
                    if r.len() >= 7 && r[0] == 12 && r[5] == cmd && r[6] != 255 {
                        Some(r[6])
                    } else {
                        None
                    }
                })
            };
            s.connected = get(2)? == 2;
            if s.connected {
                s.percent = level(get(6)?)?;
                s.charging = matches!(get(0x48), Some(1 | 2));
            }
        }
        Kingston if pid == 0x1718 => {
            // Exactly one write per primed handle. The interrupt handle is
            // already open when the control handle sends the level request.
            let control = super::super::sound_pad::Control::open(api, info)?;
            let _ = control.input(6, 62);
            let mut b = [0; 62];
            b[..17].copy_from_slice(&[
                6, 0, 2, 0, 0x9a, 0, 0, 0x68, 0x4a, 0x8e, 10, 0, 0, 0, 0xbb, 2, 0,
            ]);
            control.write(&b)?;
            s.percent = super::super::read_until(&d, 1000, |r| match r {
                [11, _, 0xbb, 2, _, _, _, p, ..] => level(*p),
                _ => None,
            })?;
        }
        Cloud2 if pid == 0x0d93 => {
            return super::scheduled(info, 60, || {
                let get = |cmd| {
                    let b = [6, 0xff, 0xbb, cmd];
                    reply(&d, &b, &b, 8)
                };
                s.connected = get(1)?[4] == 1;
                if s.connected {
                    s.percent = level(get(2)?[7])?;
                    let charge = get(3).map(|r| r[4]);
                    s.charging = charge == Some(1);
                    s.full_signal = true;
                    s.full = charge == Some(2);
                }
                Some(s)
            });
        }
        Cloud2 | Kingston => cloud2(&d, protocol == Kingston, &mut s)?,
        Alpha => {
            let get = |cmd| {
                query(&d, &[0x21, 0xbb, cmd], 800, |r| {
                    if r.len() >= 4 && r[0] == 0x21 && r[2] == cmd {
                        Some(r[3])
                    } else {
                        None
                    }
                })
            };
            s.connected = get(3)? != 1;
            if s.connected {
                s.charging = get(12) == Some(1);
                s.percent = level(get(11)?)?;
            }
        }
        Haste | Dart => {
            let r = reply(&d, &[0, 0x51], &[0x51], 6)?;
            if let Some((percent, charging)) = haste_heartbeat(&r, protocol == Dart) {
                s.percent = percent;
                s.charging = charging;
            } else {
                s.asleep = true;
            }
        }
        Alpha2 | Haste2 => next_gen(&d, mouse, &mut s)?,
        Stinger => stinger(&d, caps.2, &mut s)?,
        Flight => {
            let r = reply(&d, &[0x21, 0xff, 5], &[0x21], 5)?;
            let mv = u16::from_be_bytes([r[3], r[4]]);
            if !(3000..=4500).contains(&mv) {
                return None;
            }
            s.millivolts = mv.into();
            s.charging = mv > 0x100b;
            if !s.charging {
                let v = f64::from(mv);
                let fit = (((0.00000002547505 * v - 0.0003900299) * v + 2.238321) * v - 5706.256)
                    * v
                    + 5452299.0;
                s.percent = match mv {
                    ..=3648 => (0.00125 * v) as i32,
                    3976.. => 100,
                    _ => (fit.round() as i32).clamp(0, 100),
                };
            }
        }
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dart_non_level_heartbeat_is_not_five_percent() {
        assert!(haste_heartbeat(&[0x51, 0, 2, 0xec, 5, 0], true).is_none());
        assert_eq!(
            haste_heartbeat(&[0x51, 0, 0, 3, 69, 0], true),
            Some((69, false))
        );
        assert_eq!(
            haste_heartbeat(&[0x51, 0, 0, 0, 84, 2], false),
            Some((84, true))
        );
        assert!(haste_heartbeat(&[0x51, 0, 0, 0, 0, 2], false).is_none());
        assert!(haste_heartbeat(&[0x51], false).is_none());
    }

    #[test]
    fn exact_ids_and_report_sizes() {
        assert!(model(0x03f0, 0x1718).is_none());
        assert!(model(0x0951, 0x16ea).is_some());
        assert!(!accepts(Protocol::Haste, 0x028e, (0xff00, 1), (64, 64, 0)));
        assert!(accepts(Protocol::Haste, 0x028e, (0xff00, 1), (65, 65, 0)));
        assert!(!accepts(Protocol::Cloud3, 0x0c9d, (1, 2), (62, 62, 0)));
    }

    #[test]
    fn stinger_voltage_interpolation_is_monotonic() {
        assert_eq!(stinger_level(3785, false), 50);
        assert_eq!(stinger_level(3946, true), 50);
        for charging in [true, false] {
            for mv in 3000..4500 {
                let current = stinger_level(mv, charging);
                assert!((0..=100).contains(&current));
                assert!(stinger_level(mv + 1, charging) >= current);
            }
        }
    }
}
