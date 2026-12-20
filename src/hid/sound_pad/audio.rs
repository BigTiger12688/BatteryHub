//! Other headset and microphone USB interfaces. The consumer-control
//! collections in particular must be checked against the product allowlist.
use super::*;

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x352f, 0x040e)
            | (0x36bc, 1 | 0x2001)
            | (0x047f, 0x02e6 | 0x02ee | 0x02f7)
            | (0x1e7d, 0x3a3f)
            | (0x372e, 0x10bb)
            | (0x373b, 0x107c)
            | (0x35d8, 0x133)
    )
}

fn sum16(data: &[u8]) -> u16 {
    data.iter().fold(0u16, |s, v| s.wrapping_sub(u16::from(*v)))
}

fn maono(r: &[u8]) -> Option<Reading> {
    let [0xc4, len @ 11..=255, 0, 0, 4, ..] = r else {
        return None;
    };
    let packet = r.get(..usize::from(*len))?;
    let (body, check) = packet.split_at(packet.len() - 2);
    if check != sum16(body).to_le_bytes() {
        return None;
    }
    let (entries, remainder) = body[5..].as_chunks::<4>();
    if !remainder.is_empty() {
        return None;
    }
    let [_, _, p, hi] = entries.iter().find(|v| v[..2] == [0x42, 0])?;
    if *hi != 0 {
        return None;
    }
    Reading::new(*p, false)
}

fn poly_level(r: &[u8]) -> Option<Reading> {
    let [
        7,
        1,
        1,
        0x10,
        _,
        2,
        _,
        _,
        3,
        10,
        0x1a,
        level,
        count,
        power,
        ..,
    ] = *r
    else {
        return None;
    };
    if count < 2 || level >= count {
        return None;
    }
    Reading::new(
        (u16::from(level) * 100 / u16::from(count - 1)) as u8,
        power != 0,
    )
}

fn poly(d: &HidDevice) -> Option<Reading> {
    d.write(&[6, 1]).ok()?;
    let hello = |target| {
        query(d, &[7, 1, 1, 0x10, 7, target, 0, 0, 1, 1, 2], 1000, |r| {
            (r.len() > 10
                && r.starts_with(&[7, 1, 1, 0x10])
                && r[5] == target >> 4
                && r[8..11] == [8, 1, 2])
            .then_some(())
        })
    };
    hello(0);
    hello(0x20)?;
    query(
        d,
        &[7, 1, 1, 0x10, 6, 0x20, 0, 0, 2, 10, 0x1a],
        1000,
        poly_level,
    )
}

fn scape(d: &HidDevice, cable: bool) -> Option<Reading> {
    let get = |target| {
        query(d, &[2, target, 0x21], 1000, |r| {
            (r.len() >= 24 && r.starts_with(&[2, target, 0x21])).then(|| (r[4], r[15], r[23]))
        })
    };
    if !cable && get(0x11)?.0 != 1 {
        return None;
    }
    let (_, level, state) = get(0xf1)?;
    Reading::new(level, state == 1)
}

// Measured discharge curve under load in upstream roccat.cpp. While the
// headset is charging, use only its coarse indicator to avoid a false jump.
fn syn_percent(mv: u16) -> u8 {
    const CURVE: &[(u16, u16)] = &[
        (3500, 0),
        (3600, 3),
        (3640, 7),
        (3660, 11),
        (3680, 15),
        (3700, 20),
        (3720, 26),
        (3740, 34),
        (3760, 45),
        (3780, 53),
        (3800, 60),
        (3820, 63),
        (3840, 66),
        (3880, 70),
        (3900, 74),
        (3920, 78),
        (3960, 86),
        (4000, 92),
        (4040, 97),
        (4080, 100),
    ];
    if mv <= 3500 {
        return 0;
    }
    for p in CURVE.windows(2) {
        let ((x0, y0), (x1, y1)) = (p[0], p[1]);
        if mv <= x1 {
            return (y0 + (mv - x0) * (y1 - y0) / (x1 - x0)) as u8;
        }
    }
    100
}
fn syn(r: &[u8]) -> Option<Device> {
    if !r.starts_with(&[0x8a, 0x83, 6]) || r.len() < 10 {
        return None;
    }
    let mut s = headset("roccat:3a3f", "ROCCAT Syn Max Air", 60);
    let mv = u16::from_le_bytes([r[6], r[7]]);
    s.millivolts = mv.into();
    s.charging = r.get(10) == Some(&1);
    if s.charging {
        s.level = if mv >= 4180 { "Full" } else { "Charging" }.into();
    } else {
        s.percent = syn_percent(mv).into();
    }
    s.detail = format!("{} mV · {}/5", mv, r[4].min(5));
    Some(s)
}

fn mercury(d: &HidDevice) -> Option<Reading> {
    let get = |p: &[u8]| {
        let mut b = [0; 64];
        b[..p.len()].copy_from_slice(p);
        d.send_feature_report(&b).ok()?;
        wait(300);
        b.fill(0);
        b[0] = 0xaa;
        (d.get_feature_report(&mut b).ok()? == 64).then_some(b)
    };
    let fw = get(&[0xaa, 1])?;
    if !fw.starts_with(&[0xaa, 1, 0, 0, 0, 7])
        && !fw.starts_with(&[0xaa, 1, 0, 0, 1, 3, 255, 0x25, 5, 8, 0x11, 0x34])
    {
        return None;
    }
    // These two read-only status registers are fixed by firmware version.
    // Never follow an unexpected pointer or send an arbitrary address.
    let signature = get(&[0xaa, 3, 0, 1, 4, 1, 0, 0xfe, 0x94])?;
    if !signature.starts_with(&[0xaa, 3, 4, 0x5c, 0xfe, 0, 1]) {
        return None;
    }
    let value = get(&[0xaa, 3, 0, 1, 4, 1, 0, 0xfe, 0x78])?;
    if !value.starts_with(&[0xaa, 3, 4]) || value[4..7] != [0, 0, 0] {
        return None;
    }
    Reading::new(value[3], false)
}

// Inspect HID short items, ignoring payload bytes that just happen to look
// like Report ID, Input or Output items. Fail closed on malformed descriptors.
fn walkplay_descriptor(mut data: &[u8]) -> bool {
    let (mut id, mut input, mut output) = (0, false, false);
    while let Some((&item, rest)) = data.split_first() {
        if item == 0xfe {
            return false;
        }
        let n = [0, 1, 2, 4][usize::from(item & 3)];
        if n > rest.len() {
            return false;
        }
        match item {
            0x85 => id = rest[0],
            0x81..=0x83 if id == 0x4b => input = true,
            0x91..=0x93 if id == 0x4b => output = true,
            _ => {}
        }
        data = &rest[n..];
    }
    input && output
}

fn moondrop(api: &HidApi, info: &DeviceInfo, can_query: bool) -> Option<Device> {
    let mut s = headset("moondrop:0133", "MOONDROP GM01 Pro", 1800);
    if !can_query {
        if info
            .path()
            .to_str()
            .ok()?
            .to_ascii_lowercase()
            .contains("&col")
        {
            return None;
        }
        s.via = CABLE.into();
        s.charging = true;
        return Some(s);
    }
    let d = info.open_device(api).ok()?;
    let mut desc = [0; 4096];
    let n = d.get_report_descriptor(&mut desc).ok()?;
    if !walkplay_descriptor(&desc[..n]) {
        return None;
    }
    let get = |cmd, minimum| {
        query(&d, &[0x4b, 0x80, cmd, 0], 400, |r| {
            if r.len() < 4 || !r.starts_with(&[0x4b, 0x80, cmd]) || r[3] < minimum {
                return None;
            }
            Some(r.get(4..4 + usize::from(r[3]))?.to_vec())
        })
    };
    if get(0x31, 1).is_some_and(|p| p[0] == 0) {
        s.connected = false;
    } else if let Some(p) = get(0x27, 6).filter(|p| p[4] != 0 && p[5] <= 100) {
        s.percent = p[5].into();
    } else {
        s.asleep = true;
    }
    Some(s)
}

pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    usage: (u16, u16),
    (i, o, f): (u16, u16, u16),
) -> Option<Device> {
    let iface = info.interface_number();
    let pid = info.product_id();
    let open = || info.open_device(api).ok();
    match (info.vendor_id(), usage) {
        (0x047f, (0xffa2, 3)) if i >= 14 && o >= 11 => Some(poly(&open()?)?.device(
            format!("plantronics:{pid:04x}"),
            "Poly / Plantronics headset",
            "headset",
            false,
        )),
        (0x36bc, (0xff00, 1)) if i >= 24 && o >= 4 => {
            let cable = pid == 0x2001;
            Some(scape(&open()?, cable)?.device(
                "fractal:scape".into(),
                "Fractal Scape",
                "headset",
                cable,
            ))
        }
        (0x352f, (12, 1)) if iface == 3 && (i, o, f) == (64, 64, 0) => {
            let mut b = [0xc4, 9, 0, 0, 4, 0x42, 0, 0, 0];
            let sum = sum16(&b[..7]);
            b[7..].copy_from_slice(&sum.to_le_bytes());
            Some(query(&open()?, &b, 1000, maono)?.device(
                "maono:pd200w".into(),
                "MAONO PD200W",
                "microphone",
                false,
            ))
        }
        (0x1e7d, (0xff00, 1)) if i >= 64 && o >= 64 => {
            query(&open()?, &[0, 0x8a, 7, 6, 1], 1500, syn)
        }
        (0x372e, (12, 1)) if (63..=65).contains(&o) && i >= 3 => {
            let d = open()?;
            let control = Control::open(api, info)?;
            let mut request = vec![0; usize::from(o)];
            request[..3].copy_from_slice(&[0x55, 0x65, 1]);
            control.output(&request)?;
            let value = read_until(&d, 800, |r| {
                let r = r.strip_prefix(&[0x55]).unwrap_or(r);
                Reading::new(*r.strip_prefix(&[0x65])?.first()?, false)
            })?;
            Some(value.device(
                "vgn:zhou".into(),
                &product(info, "VGN OMNISOUND (ZHOUTING)"),
                "headset",
                false,
            ))
        }
        (0x373b, (0xff22, 1))
            if f == 64
                && info.release_number() == 5
                && info
                    .path()
                    .to_str()
                    .ok()?
                    .to_ascii_lowercase()
                    .contains("&mi_00&col02") =>
        {
            Some(mercury(&open()?)?.device(
                "atk_mercury:107c".into(),
                "ATK Mercury I / M1",
                "headset",
                false,
            ))
        }
        (0x35d8, (12, 1)) if iface == 3 => moondrop(api, info, i >= 10 && o >= 4),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maono_checks_register_and_checksum() {
        let mut r = [0xc4, 15, 0, 0, 4, 0x41, 0, 3, 0, 0x42, 0, 78, 0, 0, 0];
        let sum = sum16(&r[..13]);
        r[13..].copy_from_slice(&sum.to_le_bytes());
        assert_eq!(maono(&r), Reading::new(78, false));
        r[8] = 2;
        assert_eq!(maono(&r), None);
        r[1] = 0xff;
        assert_eq!(maono(&r), None);
    }
    #[test]
    fn poly_discrete_levels_and_syn_discharge() {
        let mut r = [7, 1, 1, 0x10, 0, 2, 0, 0, 3, 10, 0x1a, 3, 5, 1];
        assert_eq!(poly_level(&r), Reading::new(75, true));
        r[11] = 5;
        assert_eq!(poly_level(&r), None);
        assert_eq!(syn_percent(3740), 34);
        assert_eq!(syn_percent(3750), 39);
        let mut r = [0x8a, 0x83, 6, 2, 3, 0, 0xa0, 15, 0, 0, 0];
        assert_eq!(syn(&r).unwrap().percent, 92);
        r[10] = 1;
        assert_eq!(syn(&r).unwrap().percent, -1);
    }
    #[test]
    fn walkplay_requires_both_report_kinds() {
        assert!(!walkplay_descriptor(&[
            0x85, 0x4b, 0x81, 0, 0x85, 0x45, 0x91, 0
        ]));
        assert!(walkplay_descriptor(&[0x85, 0x4b, 0x81, 0, 0x91, 0]));
        assert!(!walkplay_descriptor(&[0x85]));
    }
}
