//! BLK, ACT and Xiberia use overlapping report IDs with different fields.
//! A reply is meaningful only in the context of the selected layout.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Layout {
    Pro,
    Turbo,
    Pro2,
    Hub,
    Dark,
    Aula,
    K03,
}
use Layout::*;
type Model = (Layout, &'static str, &'static str);

pub(super) fn model(vid: u16, pid: u16) -> Option<Model> {
    Some(match (vid, pid) {
        (0x291d, 0x385d) => (Pro, "mchose:v9pro1", "MCHOSE V9 PRO"),
        (0x3837, 0x6011) => (Pro2, "mchose:v9pro2", "MCHOSE V9 Pro 2"),
        (0x3837, 0x600a) => (Turbo, "mchose:v9turbo", "MCHOSE V9 Turbo+"),
        (0x3837, 0x6009) => (Turbo, "mchose:6009", "MCHOSE V9 Turbo"),
        (0x3837, 0x600d) => (Turbo, "mchose:600d", "MCHOSE V9 Turbo"),
        (0x3837, 0x6045) => (Hub, "mchose:x9", "MCHOSE X9"),
        (0x373b, 0x1262) => (Hub, "atkn9:1262", "ATK N9 V2 Ultimate"),
        (0x373b, 0x12d4) => (Hub, "atkn9:12d4", "ATK N9 V2 PRO"),
        (0x373b, 0x12d6) => (Hub, "atkn9:12d6", "ATK N9 V2 Ultra"),
        (0x10d6, 0x0016) => (Hub, "vxe:v1", "VXE V1"),
        (0x10d6, 0xb011) => (Hub, "havit:h2039bg", "Havit H2039BG"),
        (0x38a6, 1) => (Aula, "aula:a7pro", "AULA A7Pro"),
        (0x36f9, 0xc001) => (K03, "xiberia:k03s:c001", "XIBERIA K03S Wireless 7.1"),
        _ => return None,
    })
}

#[derive(Debug, PartialEq)]
enum Answer {
    Off,
    Charging,
    Value(Reading),
}
use Answer::*;

fn pro2(r: &[u8]) -> Option<Answer> {
    if !r.starts_with(&[0x55, 0xaa, 1])
        || r.len() < 11
        || r[5] != 0
        || !matches!((r[6], r[7]), (1, 11) | (4, 0x22))
    {
        return None;
    }
    let n = usize::from(r[4]);
    if n < 3 || n + 7 >= r.len() {
        return None;
    }
    let check = if r[3] == 1 {
        r[3..n + 7].iter().fold(0, |x, y| x ^ y)
    } else {
        0
    };
    if check != r[n + 7] {
        return None;
    }
    if r[8] == 0 {
        return Some(Off);
    }
    Reading::new(r[9] & 127, r[9] & 128 != 0).map(Value)
}

fn unpack(layout: Layout, r: &[u8]) -> Option<Answer> {
    if layout == Pro2 {
        return pro2(r);
    }
    if r.starts_with(&[0x55, 10]) {
        return Some(Off);
    }
    let [0x55, 0x65, p, s, ..] = *r else {
        return None;
    };
    match layout {
        Dark if p == 1 && s > 0 && r.len() == 64 => Reading::new(s, false),
        Dark => None,
        Aula if r.len() == 64 && matches!(s, 0 | 2) => Reading::new(p, s == 0 && p < 100),
        K03 if r.len() == 64 && s == 0 && (2..=100).contains(&p) => return Some(Charging),
        K03 if r.len() == 64 && s == 2 => Reading::new(p, false),
        Aula | K03 => None,
        _ if s == 26 => return Some(Off),
        Hub if s == 4 && !(1..=100).contains(&p) => Reading::new(100, false),
        _ if (2..=4).contains(&s) || layout == Turbo => Reading::new(p, s == 3),
        _ => None,
    }
    .map(Value)
}

fn get(d: &HidDevice, layout: Layout, len: u16) -> Option<Answer> {
    let command: &[u8] = if layout == Pro2 {
        &[0x55, 0xaa, 1, 0, 1, 0, 1, 11, 0]
    } else {
        &[0x55, 0x65, 1]
    };
    let mut buf = vec![0; usize::from(len)];
    buf[..command.len()].copy_from_slice(command);
    let ms = match layout {
        Hub => 1500,
        Aula => 750,
        _ => 1000,
    };
    (0..if layout == Pro { 2 } else { 1 }).find_map(|_| query(d, &buf, ms, |r| unpack(layout, r)))
}

pub(super) fn probe(api: &HidApi, info: &DeviceInfo) -> Option<Reading> {
    // LARK A2 uses the same FF90 collection and report ID, but never BLK.
    if crate::hid::scheduled::reserved(info.vendor_id(), info.product_id()) {
        return None;
    }
    let (i, o, f) = lengths(info)?;
    if (info.usage_page(), info.usage()) != (0xff90, 1)
        || !matches!(i, 64 | 65)
        || i != o
        || f != 0
        || matches!(
            (info.vendor_id(), info.product_id()),
            (0x36f9, _) | (0x10d6, 0x4801 | 0x4802 | 0x16 | 0xb011)
        )
    {
        return None;
    }
    if let Value(v) = get(&info.open_device(api).ok()?, Pro, o)? {
        Some(v)
    } else {
        None
    }
}

pub(super) fn xiberia(api: &HidApi, info: &DeviceInfo) -> Option<Reading> {
    if info.vendor_id() != 0x36f9
        || !matches!(info.usage_page(), 0xff90 | 0xff82)
        || info.usage() != 1
        || !matches!(lengths(info)?, (64, 64, _))
    {
        return None;
    }
    let d = info.open_device(api).ok()?;
    let mut buf = [0; 64];
    buf[..2].copy_from_slice(&[0x55, 0x65]);
    query(&d, &buf, 500, |r| {
        if r.len() == 64 && r.starts_with(&[0x55, 0x65, 0]) && r[3] > 0 {
            Reading::new(r[3], false)
        } else {
            None
        }
    })
    .or_else(|| {
        buf[1] = 0x10;
        buf[2] = 1;
        query(&d, &buf, 500, |r| {
            if r.len() == 64 && r.starts_with(&[0x55, 0x10, 1]) && r[4] == 1 {
                Reading::new(r[7] & 127, false)
            } else {
                None
            }
        })
    })
}

pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    (mut layout, key, mut name): Model,
    usage: (u16, u16),
    (i, o, f): (u16, u16, u16),
) -> Option<Device> {
    let valid = match layout {
        Pro2 => usage == (0xff07, 0x222),
        Turbo => matches!(usage, (0xff90 | 0xff82, 1)),
        Pro => usage == (0xff90, 1),
        Hub | Dark => usage == (0xff90, 1) && (i, o) == (64, 64),
        K03 | Aula => {
            usage == (0xff90, 1)
                && (i, o) == (64, 64)
                && info.interface_number() == 0
                && if layout == Aula {
                    f == 0 && info.product_string() == Some("AULA-A7Pro")
                } else {
                    info.product_string() == Some(name)
                }
        }
    };
    if !valid || !(64..=65).contains(&i) || !(64..=65).contains(&o) {
        return None;
    }
    if key == "havit:h2039bg" && info.product_string() == Some("DP-HS-1015") {
        layout = Dark;
        name = "Dark Project HS5 V2";
    }
    let mut out = headset(
        key,
        name,
        if matches!(layout, Hub | Dark) {
            600
        } else {
            1800
        },
    );
    if matches!(layout, Pro | Pro2 | Turbo) {
        out.name = product(info, name);
    }
    match get(&info.open_device(api).ok()?, layout, o) {
        Some(Value(r)) => {
            out.percent = r.percent.into();
            out.charging = r.charging;
        }
        Some(Charging) => out.charging = true,
        None if layout == Aula || (layout == Hub && info.vendor_id() == 0x10d6) => return None,
        _ => out.asleep = true,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_fields_and_sleep() {
        let mut b = [0; 64];
        b[..4].copy_from_slice(&[0x55, 0x65, 1, 73]);
        assert_eq!(
            unpack(Dark, &b),
            Some(Value(Reading::new(73, false).unwrap()))
        );
        assert_eq!(unpack(Pro, &b), None);
        b[2] = 70;
        b[3] = 0;
        assert_eq!(unpack(K03, &b), Some(Charging));
        assert_eq!(
            unpack(Aula, &b),
            Some(Value(Reading::new(70, true).unwrap()))
        );
        b[3] = 26;
        assert_eq!(unpack(Pro, &b), Some(Off));
        assert_eq!(unpack(Turbo, &b), Some(Off));
    }
    #[test]
    fn pro2_validates_xor_and_body() {
        let mut r = [0x55, 0xaa, 1, 1, 3, 0, 4, 0x22, 1, 0xb2, 0];
        r[10] = r[3..10].iter().fold(0, |x, y| x ^ y);
        assert_eq!(pro2(&r), Some(Value(Reading::new(50, true).unwrap())));
        r[9] ^= 1;
        assert_eq!(pro2(&r), None);
        r[4] = 255;
        assert_eq!(pro2(&r), None);
    }
}
