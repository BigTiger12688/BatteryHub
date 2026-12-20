//! AJAZZ, AULA, MCHOSE and DAREU receivers. A shared USB ID can serve
//! unrelated devices, so verify the expected collection before any request.
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, product, query, read_until, vgn,
};
use std::{thread, time::Duration};

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (
            0x363C,
            0xED00
                | 0xED05
                | 0xED08
                | 0xED0A
                | 0xED0C
                | 0xED1C
                | 0xED1E
                | 0xED26
                | 0xFC08
                | 0xFC0A
                | 0xFC0C
                | 0xFC1C
                | 0xFC1E
                | 0xFC26
        ) | (0x0C45, 0xFEFC)
            | (0x38A6, 1)
            | (0x05AC, 0x024F)
            | (0x3554, 0xFA09 | 0xFB40 | 0xFA08)
            | (0x41E4, 0x2001 | 0x2004)
            | (
                0x3837,
                0x4245 | 0x418C | 0x1014 | 0x1018 | 0x1016 | 0x102C | 0x102D | 0x4028
            )
            | (0x2023, 0xF013 | 0xF015 | 0xF017 | 0xF018 | 0xF019)
            | (0x260D, 0x1154 | 0x1196 | 0x1090 | 0x1074)
    )
}

fn ajazz_mouse(r: &[u8]) -> Option<Reading> {
    if r.len() < 21
        || !matches!(r[0], 10 | 11)
        || r[1] != 0x13
        || r[2] < 18
        || r[3] != 0
        || r[18] == 0
    {
        return None;
    }
    Reading::new(r[18], r[17] == 1 && r[20] != 1)
}

fn sonix(r: &[u8], f99: bool) -> Option<Reading> {
    if !r.starts_with(&[0x55, 0x10]) || r.get(25).copied()? == 0 {
        return None;
    }
    if f99
        && (r.len() != 32 || r[2..4] != [0x18, 0] || r[12..16] != [0x45, 12, 10, 0x80] || r[26] > 1)
    {
        return None;
    }
    Reading::new(r[25], f99 && r[26] == 1)
}

fn f99_query(d: &HidDevice) -> Option<Reading> {
    let reading = query(d, &[0, 0xAA, 0x10, 0x18], 750, |r| sonix(r, true))?;
    // F99 MAX responds to a second page request at offset 0x18.
    query(d, &[0, 0xAA, 0x10, 0x18, 0x18, 0, 0, 1], 750, |r| {
        (r.len() == 32 && r.starts_with(&[0x55, 0x10, 0x18, 0x18, 0, 0, 1])).then_some(reading)
    })
}

fn by_keyboard(r: &[u8]) -> Option<Reading> {
    if r.len() < 20 || r[0] != 0x13 || r[1] & 0x7F != 0x4A || r[5] == 0 {
        return None;
    }
    let sum = r[..19].iter().copied().fold(0u8, u8::wrapping_add);
    // Some M HUB devices omit the checksum on single-packet replies.
    if sum != r[19] && !(r[19] == 0 && r[2..4] == [1, 0]) {
        return None;
    }
    Reading::new(r[5], r[6] >> 4 == 1)
}

fn modern_mouse(r: &[u8]) -> Option<Reading> {
    if !r.starts_with(&[0x4D, 1]) || r.get(4..6)? != [0, 9] || r[3] < 14 {
        return None;
    }
    let end = 8 + usize::from(r[3]);
    if *r.get(end)? != r[2..end].iter().fold(0, |a, b| a ^ b)
        || r[8..10] != [0x37, 0x38]
        || !matches!(r[18], 1 | 2)
    {
        return None;
    }
    Reading::new(r[20], r[19] == 1)
}

fn a5_decode(r: &[u8]) -> Option<Reading> {
    match r.strip_prefix(&[0]).unwrap_or(r) {
        [0xA1, _, _, _, 0, 0x83, charge, pct, ..] => Reading::new(*pct, *charge != 0),
        _ => None,
    }
}

fn a5(d: &HidDevice) -> Option<Reading> {
    let mut req = [0u8; 65];
    req[3..7].copy_from_slice(&[2, 2, 0, 0x83]);
    for attempt in 0..8 {
        if matches!(attempt, 0 | 3) {
            d.send_feature_report(&req).ok()?;
        }
        thread::sleep(Duration::from_millis(34));
        let mut reply = [0u8; 65];
        if let Ok(n) = d.get_feature_report(&mut reply)
            && let Some(level) = a5_decode(&reply[..n])
        {
            return Some(level);
        }
    }
    None
}

// The EM901X replies on a different collection from the query. Never mix
// sibling collections when two devices of the same model are attached.
fn em901x(api: &HidApi, info: &DeviceInfo) -> Option<Reading> {
    let siblings = || {
        api.device_list().filter(|c| {
            c.vendor_id() == 0x260D
                && c.product_id() == info.product_id()
                && c.interface_number() == 1
        })
    };
    if siblings()
        .filter(|c| (c.usage_page(), c.usage()) == (0xFF01, 0))
        .count()
        != 1
    {
        return None;
    }
    let mut features = siblings().filter(|c| {
        (c.usage_page(), c.usage()) == (0xFF02, 2) && lengths(c).is_some_and(|(_, _, f)| f == 17)
    });
    let feature = features.next()?;
    if features.next().is_some() {
        return None;
    }
    let rx = info.open_device(api).ok()?;
    let tx = feature.open_device(api).ok()?;
    tx.send_feature_report(&vgn::da_request(4)).ok()?;
    read_until(&rx, 1000, |r| {
        if r.len() != 17 || !r.starts_with(&[9, 4, 0]) {
            return None;
        }
        Reading::new(r[6], r[7] != 0)
    })
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let (i, o, f) = lengths(info)?;
    let iface = info.interface_number();
    let open = || info.open_device(api).ok();
    let name = |fallback| product(info, fallback);
    let key = format!("hid:{vid:04X}:{pid:04X}");
    match (vid, pid, usage) {
        (0x363C, _, (0xFFA0, 2)) if (i, o) == (128, 128) => {
            let level = query(&open()?, &[11, 0x13, 0], 500, ajazz_mouse)?;
            Some(level.device(key, &name("AJAZZ AJ200 / AJ200P"), "mouse", false))
        }
        (0x0C45, 0xFEFC, (0xFF80, 1)) if (i, o) == (33, 33) => {
            let d = open()?;
            let ask = || query(&d, &[0, 0xAA, 0x10], 750, |r| sonix(r, false));
            Some(
                ask()
                    .or_else(ask)?
                    .device(key, &name("Wireless keyboard"), "keyboard", false),
            )
        }
        (0x05AC, 0x024F, (0xFF60, 0x61))
            if iface == 3
                && (i, o) == (33, 33)
                && name("").eq_ignore_ascii_case("F99 MAX Dongle") =>
        {
            let d = open()?;
            Some(f99_query(&d).or_else(|| f99_query(&d))?.device(
                key,
                "AULA F99 MAX",
                "keyboard",
                false,
            ))
        }
        (0x38A6, 1, (0xFF90, 1))
            if iface == 0 && (i, o, f) == (64, 64, 0) && name("") == "AULA-A7Pro" =>
        {
            let level = query(&open()?, &[0x55, 0x65, 1], 750, |r| match r {
                [0x55, 0x65, pct, state @ (0 | 2), ..] if r.len() == 64 => {
                    Reading::new(*pct, *state == 0 && *pct < 100)
                }
                _ => None,
            })?;
            Some(level.device(key, "AULA A7Pro", "headset", false))
        }
        (0x3554 | 0x41E4, _, (0xFF02 | 0xFF04, 2)) if (i, o) == (20, 20) => {
            let d = open()?;
            let ask = |index: u8| {
                let mut req = [0u8; 20];
                req[..3].copy_from_slice(&[0x13, 0x4A, index]);
                req[19] = 0x5D + index;
                query(&d, &req, 1300, by_keyboard)
            };
            let level = ask(0).or_else(|| ask(1))?;
            let mut device = level.device(key, &name("Wireless keyboard"), "keyboard", false);
            // This family can report a constant cached percentage on charge.
            if level.charging && level.percent < 100 {
                device.percent = -1;
            }
            Some(device)
        }
        (0x3837, 0x4245 | 0x418C, (0xFF01, 0x10)) if (i, o) == (65, 65) => {
            let level = query(
                &open()?,
                &[0, 0x55, 0x30, 0xA5, 11, 0x2E, 1, 1, 1],
                1000,
                |r| match r {
                    [0xAA, 0x30, _, _, _, _, _, _, pct, charge, ..] if *pct > 0 => {
                        Reading::new(*pct, *charge == 1)
                    }
                    _ => None,
                },
            )?;
            Some(level.device("mchose:g3v2".into(), "MCHOSE G3 V2", "mouse", pid == 0x418C))
        }
        (0x3837, 0x1014 | 0x1018 | 0x1016 | 0x102C | 0x102D | 0x4028, (0xFF01 | 0xFF0B, 1))
            if (i, o) == (64, 64) =>
        {
            let d = open()?;
            let ask = || query(&d, &[0x4D, 1, 1, 0, 0, 9, 0, 0, 8], 400, modern_mouse);
            let level = ask().or_else(ask)?;
            let key = if pid == 0x4028 {
                "hid:3837:1014".into()
            } else {
                key
            };
            Some(level.device(key, &name("MCHOSE mouse"), "mouse", pid == 0x4028))
        }
        (0x2023, _, (0xFFFF, _)) if iface == 2 && f == 65 => Some(a5(&open()?)?.device(
            "mchose:a5".into(),
            "MCHOSE A5 Pro / Pro Max",
            "mouse",
            matches!(pid, 0xF017 | 0xF019),
        )),
        (0x260D, 0x1154 | 0x1196, (0xFF02, 2)) if iface == 1 && (i, o) == (17, 17) => {
            let level = query(&open()?, &vgn::da_request(4), 1000, |r| {
                if !vgn::valid_da_reply(r, 4) {
                    return None;
                }
                Some(Reading::new(r[6], r[7] != 0)?.voltage(u16::from_be_bytes([r[8], r[9]])))
            })?;
            Some(level.device(
                "dareu:a950".into(),
                "DAREU A950 Wing",
                "mouse",
                pid == 0x1196,
            ))
        }
        (0x260D, 0x1074 | 0x1090, (0xFF01, 0)) if iface == 1 && i == 17 => {
            Some(em901x(api, info)?.device(
                "dareu:em901x".into(),
                "DAREU EM901X",
                "mouse",
                pid == 0x1090,
            ))
        }
        _ => None,
    }
}
