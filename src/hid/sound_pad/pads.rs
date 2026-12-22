//! GameSir (Nova, Cyclone, SAPJOY), Flydigi, Beitong and MOJHON, following
//! upstream gamesir*.cpp, flydigi.cpp, beitong.cpp and hecate_mojhon.cpp.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Protocol {
    Nova,
    Nova7,
    Cyclone3,
    Cyclone2,
    G7,
    Sapjoy,
    Beitong,
    Flydigi,
    Mojhon,
}
use Protocol::*;
type Pad = (Protocol, &'static str);

pub(super) fn model(vid: u16, pid: u16) -> Option<Pad> {
    Some(match (vid, pid) {
        (0x3537, 0x1098 | 0x100f | 0x1040) => (Nova, "GameSir Nova"),
        (0x3537, 0x1141 | 0x10bd) => (Nova7, "GameSir Nova Vision"),
        (0x3537, 0x105a | 0x10be) => (Nova7, "GameSir T3XS"),
        (0x3537, 0x10ed | 0x10ef) => (Cyclone3, "GameSir Cyclone 3"),
        (0x3537, 0x10e8 | 0x10e9) => (Cyclone3, "GameSir N3S"),
        (0x3537, 0x100b) => (Cyclone2, "GameSir Cyclone 2"),
        (0x3537, 0x10c5 | 0x10c6 | 0x10b8) => (G7, "GameSir G7 Pro 8K"),
        (0x3537, 0x100e | 0x103e | 0x1050) => (Sapjoy, "GameSir controller"),
        (0x20bc, 0x5128) => (Beitong, "BEITONG KP20"),
        (0x20bc, 0x515c) => (Beitong, "BEITONG KP40D"),
        (0x20bc, 0x5130) => (Beitong, "BEITONG KP70"),
        (0x37d7, 0x2401) => (Flydigi, "Flydigi Vader 5 Pro"),
        (0x37d7, 0x2501) => (Flydigi, "Flydigi Apex 5"),
        (0x37d7, 0x2502) => (Flydigi, "Flydigi Apex 6"),
        (0xe2b7, 0x122c) => (Mojhon, "MOJHON gamepad"),
        _ => return None,
    })
}

fn accepts(
    protocol: Protocol,
    (page, usage): (u16, u16),
    (input, out, feat): (u16, u16, u16),
) -> bool {
    match protocol {
        Nova | Nova7 => page == 0xff7a && out >= 3 && input >= 19,
        Cyclone3 => page == 0xff7a && out >= 6 && input >= 36,
        Cyclone2 | G7 => page == 0xfff0 && usage == 0x40 && out >= 3 && input >= 37,
        Sapjoy => page == 0xffa0 && (input, out, feat) == (64, 32, 0),
        Beitong => (page, usage) == (0x00ff, 3) && out >= 3 && input >= 5,
        Flydigi => (page, usage) == (0xffa0, 1) && input >= 12 && out >= 6,
        Mojhon => page == 0xffab && input == 65 && out == 65,
    }
}

fn request(p: Protocol, pid: u16) -> &'static [u8] {
    match p {
        Nova | Nova7 => &[0, 1, 1],
        Cyclone3 => &[0, 0x20, 0, 4, 0x24],
        Cyclone2 => &[0x0f, 3],
        G7 => &[0x0f, 0xf2],
        Sapjoy => &[7, 3, 0x0a, 1],
        Beitong if pid == 0x5130 => &[2, 0x15],
        Beitong => &[2, 0xad],
        Flydigi if pid == 0x2501 => &[3, 0x5a, 0xa5, 1, 2, 0],
        Flydigi => &[0, 0x5a, 0xa5, 1, 2, 0],
        Mojhon => &[0, 0xa5, 4, 4, 0xad],
    }
}

fn beitong_byte(v: u8, plain: bool) -> u8 {
    if plain {
        return v;
    }
    const HIGH: [u8; 16] = [0, 4, 6, 9, 12, 14, 2, 10, 15, 7, 1, 13, 5, 11, 8, 3];
    HIGH[usize::from(v >> 4)] << 4 | ((v & 15) ^ 8)
}

fn fly_frame(r: &[u8], command: u8) -> Option<&[u8]> {
    let b = r.strip_prefix(&[4]).unwrap_or(r);
    (b.len() >= 5 && b.starts_with(&[0x5a, 0xa5, command])).then_some(b)
}

fn decode((protocol, name): Pad, pid: u16, r: &[u8], modern: bool) -> Option<Device> {
    let manufacturer = match protocol {
        Beitong => "beitong",
        Flydigi => "flydigi",
        Mojhon => "mojhon",
        _ => "gamesir",
    };
    let mut device = Device {
        key: format!("{manufacturer}:{pid:04x}"),
        name: name.to_owned(),
        kind: "gamepad".into(),
        via: if matches!(pid, 0x100f | 0x1141 | 0x105a | 0x10c5 | 0x100e) {
            CABLE
        } else if matches!(protocol, Cyclone3 | Cyclone2) {
            crate::hid::WIRELESS_OR_USB
        } else {
            WIRELESS
        }
        .into(),
        ..Device::default()
    };
    let (level, charging) = match protocol {
        Nova | Nova7 if r.len() >= 19 && r[0] == 1 => {
            if protocol == Nova7 {
                (r[18] & 127, r[18] & 128 != 0)
            } else {
                (r[18], r[18] == 255)
            }
        }
        Cyclone3 if r.len() >= 35 && r.starts_with(&[0x20, 0, 0x23]) => (r[21], r[22] == 1),
        Cyclone2 | G7 if r.len() >= 37 && r[0] == 0x12 => {
            if protocol == G7 && r[1..].iter().all(|v| *v == 0) {
                return None;
            }
            (
                r[36],
                if protocol == G7 {
                    r[35] & 1 != 0
                } else {
                    r[35] == 1
                },
            )
        }
        Sapjoy
            if r.len() >= 15
                && r[0] == 6
                && r[2..4] == [0x0a, 1]
                && r[1] >= 14
                && usize::from(r[1]) < r.len() =>
        {
            let id = &r[7..13];
            if id != [0; 6] && id != [255; 6] {
                device.key = format!("gamesir:sapjoy:{}", opaque(id));
            }
            (r[13], r[13] == 255)
        }
        Beitong if r.len() >= 5 && r.starts_with(request(protocol, pid)) => {
            let plain = pid == 0x5130;
            if plain && r[2..].iter().all(|x| *x == 0) {
                return None;
            }
            let state = beitong_byte(r[4], plain);
            (
                beitong_byte(r[2], plain),
                if pid == 0x5128 {
                    state == 1
                } else {
                    state & 15 == 1
                },
            )
        }
        Mojhon if r.len() >= 5 && r[0] == 0xa5 && r[2] == 4 => {
            let bytes = r.get(..usize::from(r[1]))?;
            let (&sum, body) = bytes.split_last()?;
            if bytes.len() < 5 || body.iter().copied().fold(0, u8::wrapping_add) != sum {
                return None;
            }
            device.grace_sec = 300;
            (r[3], bytes.len() > 5 && r[4] == 1)
        }
        Flydigi => {
            let r = fly_frame(r, 1)?;
            if r.len() < 12
                || !matches!(
                    (pid, r[5]),
                    (0x2401, 130) | (0x2501, 128 | 129 | 133..=135) | (0x2502, 149 | 150 | 152)
                )
            {
                return None;
            }
            let connection = r[6].checked_sub(u8::from(!modern))?;
            if connection > 1 {
                return None;
            }
            let n = r[11] & 15;
            let state = r[11] >> 4;
            let max = if pid == 0x2502 { 10 } else { 5 };
            if state > 2 || n > max {
                return None;
            }
            if pid == 0x2502 && r[5] != 149 {
                device.name.push_str(" Pro");
            }
            device.via = if connection == 0 { CABLE } else { WIRELESS }.into();
            device.full_signal = true;
            device.full = state == 2;
            (if device.full { 100 } else { n * (100 / max) }, state == 1)
        }
        _ => return None,
    };
    if level <= 100 {
        device.percent = level.into();
    } else if !(level == 255 && charging && matches!(protocol, Nova | Sapjoy)) {
        return None;
    }
    device.charging = charging;
    Some(device)
}

pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    model: Pad,
    usage: (u16, u16),
    caps: (u16, u16, u16),
) -> Option<Device> {
    let pid = info.product_id();
    if !accepts(model.0, usage, caps) {
        return None;
    }
    let d = info.open_device(api).ok()?;
    let command = request(model.0, pid);
    let modern = model.0 == Flydigi
        && query(&d, &[command[0], 0x5a, 0xa5, 7, 0, 0], 650, |r| {
            Some(fly_frame(r, 7)?[3..5] == [1, 0])
        })
        .unwrap_or(false);
    let timeout = if matches!(model.0, Cyclone2 | G7) {
        1500
    } else {
        900
    };
    let mut device = query(&d, command, timeout, |r| decode(model, pid, r, modern))?;
    if model.0 == Sapjoy {
        device.name = product(info, model.1);
    }
    Some(device)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gamesir_layouts_do_not_cross_contaminate() {
        let mut r = [0; 64];
        r[0] = 1;
        r[18] = 128 | 40;
        let get = |pid, r: &[u8]| decode(model(0x3537, pid).unwrap(), pid, r, false);
        assert!(get(0x1098, &r).is_none());
        let d = get(0x1141, &r).unwrap();
        assert!(d.charging);
        assert_eq!(d.percent, 40);
        r[18] = 255;
        assert_eq!(get(0x1098, &r).unwrap().percent, -1);
        r[..4].copy_from_slice(&[6, 14, 10, 1]);
        r[13] = 67;
        r[7] = 1;
        let a = get(0x100e, &r).unwrap();
        assert_eq!(a.key, get(0x103e, &r).unwrap().key);
        assert_eq!(a.percent, 67);
        r[1] = 64;
        assert!(get(0x100e, &r).is_none());
        r = [0; 64];
        r[0] = 0x12;
        assert!(get(0x10c5, &r).is_none());
        r[36] = 71;
        r[35] = 3;
        assert!(get(0x10c5, &r).unwrap().charging);
        assert!(!get(0x100b, &r).unwrap().charging);
    }
    #[test]
    fn validate_flydigi_id_before_reading() {
        let mut r = [4, 0x5a, 0xa5, 1, 0, 0, 150, 1, 0, 0, 0, 0, 0x18];
        let pad = model(0x37d7, 0x2502).unwrap();
        let d = decode(pad, 0x2502, &r, true).unwrap();
        assert!(d.charging);
        assert_eq!(d.percent, 80);
        assert!(d.name.ends_with("Pro"));
        r[12] = 0x1a;
        let top = decode(pad, 0x2502, &r, true).unwrap();
        assert!(top.charging && !top.full && top.percent == 100);
        r[12] = 0x2a;
        assert!(decode(pad, 0x2502, &r, true).unwrap().full);
        r[6] = 128;
        assert!(decode(pad, 0x2502, &r, true).is_none());
    }
    #[test]
    fn beitong_and_mojhon_reject_echoes() {
        let p = model(0x20bc, 0x5130).unwrap();
        assert!(decode(p, 0x5130, &[2, 0x15, 0, 0, 0], false).is_none());
        assert_eq!(beitong_byte(0xad, false), 0x15);
        assert_eq!(beitong_byte(0x1a, false), 0x42);
        let p = model(0xe2b7, 0x122c).unwrap();
        let mut r = [0xa5, 6, 4, 50, 1, 0xe2];
        assert!(decode(p, 0x122c, &r, false).unwrap().charging);
        r[3] = 48;
        assert!(decode(p, 0x122c, &r, false).is_none());
    }
}
