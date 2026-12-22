//! ASUS ROG/TUF battery reports, including the two independent receiver
//! channels. The model and layout table follows upstream rog.cpp.
use super::super::{CABLE, WIRELESS, lengths, query};
use crate::Device;
use hidapi::{DeviceInfo, HidApi, HidDevice};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Keyboard,
    Mouse,
}
use Kind::*;

// PID, product, kind, report ID (Omni collection when non-zero), interface
// (-1 means any vendor interface), battery offset, raw multiplier.
type Layout = (u16, &'static str, Kind, u8, i32, usize, u16);
const LAYOUTS: &[Layout] = &[
    (0x1a85, "ROG Azoth", Keyboard, 2, 2, 6, 1),
    (0x1a85, "ROG Azoth", Keyboard, 0, 1, 6, 1),
    (0x1a83, "ROG Azoth", Keyboard, 0, 1, 6, 1),
    (0x1c10, "ROG Azoth 96 HE", Keyboard, 0, 1, 6, 1),
    (0x1b42, "ROG Azoth Extreme", Keyboard, 2, 2, 6, 1),
    (0x1b3f, "ROG Azoth Extreme", Keyboard, 0, 1, 6, 1),
    (0x1cf1, "ROG Azoth Extreme SE", Keyboard, 2, 2, 6, 1),
    (0x1cef, "ROG Azoth Extreme SE", Keyboard, 0, 1, 6, 1),
    (0x1c25, "ROG Azoth X", Keyboard, 0, 1, 6, 1),
    (0x1c24, "ROG Azoth X", Keyboard, 0, 1, 6, 1),
    (0x193e, "ROG Falchion", Keyboard, 0, 1, 11, 1),
    (0x193c, "ROG Falchion", Keyboard, 0, 1, 11, 1),
    (0x1b04, "ROG Falchion RX", Keyboard, 0, -1, 11, 1),
    (0x1b06, "ROG Falchion RX Low Profile", Keyboard, 2, 2, 11, 1),
    (0x1ab0, "ROG Strix Scope II 96", Keyboard, 2, 2, 6, 1),
    (0x1aae, "ROG Strix Scope II 96", Keyboard, 0, 1, 6, 1),
    (0x1b7a, "ROG Strix Scope II 96 RX", Keyboard, 2, 2, 6, 1),
    (0x1b78, "ROG Strix Scope II 96 RX", Keyboard, 0, 1, 6, 1),
    (0x1a07, "ROG Strix Scope RX TKL", Keyboard, 0, -1, 6, 1),
    (0x18e5, "ROG Chakram", Mouse, 0, 0, 5, 25),
    (0x18e3, "ROG Chakram", Mouse, 0, 0, 5, 25),
    (0x1a1a, "ROG Chakram X", Mouse, 0, 0, 5, 1),
    (0x1a18, "ROG Chakram X", Mouse, 0, 0, 5, 1),
    (0x18a0, "ROG Gladius II Wireless", Mouse, 0, 2, 5, 25),
    (0x197f, "ROG Gladius III Wireless", Mouse, 0, 0, 5, 1),
    (0x197d, "ROG Gladius III Wireless", Mouse, 0, 0, 5, 1),
    (0x1a72, "ROG Gladius III Aimpoint", Mouse, 3, 2, 5, 1),
    (0x1a72, "ROG Gladius III Aimpoint", Mouse, 0, 0, 5, 1),
    (0x1a70, "ROG Gladius III Aimpoint", Mouse, 0, 0, 5, 1),
    (0x1b0c, "ROG Gladius III Aimpoint EVA-02", Mouse, 0, 0, 5, 1),
    (0x1b0a, "ROG Gladius III Aimpoint EVA-02", Mouse, 0, 0, 5, 1),
    (0x1a94, "ROG Harpe Ace Aim Lab Edition", Mouse, 3, 2, 5, 1),
    (0x1a94, "ROG Harpe Ace Aim Lab Edition", Mouse, 0, 0, 5, 1),
    (0x1a92, "ROG Harpe Ace Aim Lab Edition", Mouse, 0, 0, 5, 1),
    (0x1b68, "ROG Harpe Ace Extreme", Mouse, 3, 2, 5, 1),
    (0x1b69, "ROG Harpe Ace Extreme", Mouse, 3, 2, 5, 1),
    (0x1b67, "ROG Harpe Ace Extreme", Mouse, 0, 0, 5, 1),
    (0x1b65, "ROG Harpe Ace Mini", Mouse, 3, 2, 5, 1),
    (0x1b63, "ROG Harpe Ace Mini", Mouse, 0, 0, 5, 1),
    (0x1ad0, "ROG Harpe II Ace", Mouse, 3, 2, 5, 1),
    (0x1c69, "ROG Harpe II Ace", Mouse, 0, 0, 5, 1),
    (0x1960, "ROG Keris Wireless", Mouse, 0, 0, 5, 25),
    (0x195e, "ROG Keris Wireless", Mouse, 0, 0, 5, 25),
    (0x1a59, "ROG Keris Wireless EVA Edition", Mouse, 0, 0, 5, 25),
    (0x1a57, "ROG Keris Wireless EVA Edition", Mouse, 0, 0, 5, 25),
    (0x1a68, "ROG Keris Wireless Aimpoint", Mouse, 3, 2, 5, 1),
    (0x1a6a, "ROG Keris Wireless Aimpoint", Mouse, 3, 2, 5, 1),
    (0x1a68, "ROG Keris Wireless Aimpoint", Mouse, 0, 0, 5, 1),
    (0x1a66, "ROG Keris Wireless Aimpoint", Mouse, 0, 0, 5, 1),
    (0x1b1a, "ROG Keris II Ace", Mouse, 3, 2, 5, 1),
    (0x1b18, "ROG Keris II Ace", Mouse, 3, 2, 5, 1),
    (0x1b16, "ROG Keris II Ace", Mouse, 0, 0, 5, 1),
    (0x1c0e, "ROG Keris II Origin", Mouse, 3, 2, 5, 1),
    (0x1c0c, "ROG Keris II Origin", Mouse, 0, 0, 5, 1),
    (0x1d4e, "ROG Keris II Origin KJP", Mouse, 3, 2, 5, 1),
    (0x1d4c, "ROG Keris II Origin KJP", Mouse, 0, 0, 5, 1),
    (0x1908, "ROG Pugio II", Mouse, 0, 0, 5, 25),
    (0x1906, "ROG Pugio II", Mouse, 0, 0, 5, 25),
    (0x1979, "ROG Spatha X", Mouse, 0, 0, 5, 1),
    (0x1977, "ROG Spatha X", Mouse, 0, 0, 5, 1),
    (0x18b4, "ROG Strix Carry", Mouse, 0, 1, 7, 25),
    (0x1949, "ROG Strix Impact II Wireless", Mouse, 0, 0, 5, 25),
    (0x1947, "ROG Strix Impact II Wireless", Mouse, 0, 0, 5, 25),
    (0x1ad7, "ROG Strix Impact III Wireless", Mouse, 3, 2, 5, 1),
    (0x19f4, "TUF Gaming M4 Wireless", Mouse, 0, 0, 5, 1),
    (0x1a8d, "TX Gaming Mouse", Mouse, 0, 0, 5, 1),
    (0x1af5, "TX Gaming Mouse Mini", Mouse, 0, 0, 5, 1),
    (0x1af3, "TX Gaming Mouse Mini", Mouse, 0, 0, 5, 1),
    (0x1c57, "TUF Gaming Mini Miku Edition", Mouse, 0, 0, 5, 1),
    (0x1c56, "TUF Gaming Mini Miku Edition", Mouse, 0, 0, 5, 1),
    // The SpeedNova 8K receiver also has a keyboard channel alongside Harpe.
    (0x1ad0, "ROG Azoth 96 HE", Keyboard, 2, 2, 6, 1),
];

pub(super) fn matched(pid: u16) -> bool {
    matches!(pid, 0x1ace | 0x1b82 | 0x1b84 | 0x1afa | 0x1e6b | 0x1cac)
        || LAYOUTS.iter().any(|m| m.0 == pid)
}

fn parse_input(model: Layout, r: &[u8]) -> Option<Device> {
    let (_, name, kind, rid, _, offset, scale) = model;
    // hidapi strips the leading zero report ID on unnumbered reports. The
    // offsets in the table include it, so address the payload explicitly.
    let payload = if rid == 0 { r } else { r.strip_prefix(&[rid])? };
    if payload.len() < 11 || !payload.starts_with(&[0x12, if kind == Keyboard { 1 } else { 7 }]) {
        // FF AA also means an empty receiver channel. Don't invent a device.
        return None;
    }
    let level = u16::from(*payload.get(offset.checked_sub(1)?)?) * scale;
    if level > 100 || (level == 0 && kind == Mouse) {
        return None;
    }
    let (kind, suffix, charging) = match kind {
        Keyboard => ("keyboard", "kb", payload[8] == 1),
        Mouse => ("mouse", "ms", payload[9] != 0),
    };
    // Cable and radio paths for the same product share history.
    let id = LAYOUTS.iter().find(|m| m.1 == name)?.0;
    Some(Device {
        key: format!("rog:{id:04x}:{suffix}"),
        name: name.into(),
        kind: kind.into(),
        via: if rid == 0 {
            crate::hid::WIRELESS_OR_USB
        } else {
            WIRELESS
        }
        .into(),
        percent: level.into(),
        charging,
        grace_sec: 1800,
        ..Device::default()
    })
}

fn omni_instance(path: &str) -> Option<&str> {
    let (_, tail) = path.split_once("&mi_02&col")?;
    let (col, tail) = tail.split_once('#')?;
    if col.len() != 2 {
        return None;
    }
    let (instance, _) = tail.split_once('#')?;
    if instance.is_empty() {
        return None;
    }
    if let Some((base, last)) = instance.rsplit_once('&')
        && last.len() == 4
        && last.bytes().all(|b| b.is_ascii_hexdigit())
    {
        Some(base)
    } else {
        Some(instance)
    }
}

fn omni_layout(api: &HidApi, path: &str) -> Option<Layout> {
    // Ask only the matching receiver's collection 01 for its paired PIDs.
    let instance = omni_instance(path)?;
    let rid = if path.contains("&col02#") {
        2
    } else if path.contains("&col03#") {
        3
    } else {
        return None;
    };
    let control = api.device_list().find(|i| {
        if i.vendor_id() != 0x0b05
            || i.product_id() != 0x1ace
            || i.interface_number() != 2
            || super::super::blocked(i)
        {
            return false;
        }
        let p = i.path().to_string_lossy().to_ascii_lowercase();
        p.contains("&col01#")
            && omni_instance(&p) == Some(instance)
            && lengths(i).is_some_and(|(input, output, _)| input >= 12 && output >= 12)
    })?;
    let d = control.open_device(api).ok()?;
    let paired = query(&d, &[1, 0xa0, 0], 500, |r| {
        (r.len() >= 12 && r.starts_with(&[1, 0xa0, 0])).then(|| r.to_vec())
    })?;
    for pair in paired[5..].chunks(4) {
        let pid = u16::from_le_bytes([*pair.first()?, *pair.get(1)?]);
        if pid == 0 {
            break;
        }
        if let Some(layout) = LAYOUTS.iter().find(|m| m.0 == pid && m.3 == rid) {
            return Some(*layout);
        }
    }
    None
}

fn headset_read(d: &HidDevice, cmd: u8) -> Option<[u8; 3]> {
    query(d, &[0xcc, 0x12, cmd], 900, |r| {
        if !r.starts_with(&[0xcc, 0x12, cmd]) || r.len() < 8 || r[5..7] == [0xff, 0xaa] {
            return None;
        }
        Some([r[5], r[6], r[7]])
    })
}

fn headset(d: &HidDevice, pid: u16) -> Option<Device> {
    let (id, name) = match pid {
        0x1b82 | 0x1b84 => (0x1b84, "ROG Pelta"),
        0x1afa | 0x1e6b => (pid, "ROG Delta II"),
        0x1cac => (pid, "ROG Cetra Open Wireless"),
        _ => return None,
    };
    let cable = pid == 0x1b82;
    let mut device = Device {
        key: format!("rog:{id:04x}:hs"),
        name: name.into(),
        kind: "headset".into(),
        via: if cable { CABLE } else { WIRELESS }.into(),
        ..Device::default()
    };
    if pid == 0x1cac {
        let levels = headset_read(d, 0x12)?;
        device.batteries = ["Left", "Right", "Case"]
            .into_iter()
            .zip(levels)
            .filter(|(_, n)| (1..=100).contains(n))
            .map(|(name, n)| crate::Component {
                name: name.into(),
                percent: n.into(),
                ..Default::default()
            })
            .collect();
        device.battery_summary = crate::BatterySummary::Buds;
        device.summarize_batteries();
        if device.percent < 0 {
            return None;
        }
    } else {
        let pct = headset_read(d, 7)?[1];
        if pct > 100 {
            return None;
        }
        device.percent = pct.into();
        device.charging = cable || headset_read(d, 8).is_some_and(|r| r[0] == 1);
    }
    Some(device)
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    let iface = info.interface_number();
    let (input, output, _) = lengths(info)?;
    if matches!(pid, 0x1b82 | 0x1b84 | 0x1afa | 0x1e6b | 0x1cac) {
        if iface != 3 || usage != (0xff00, 1) || input < 8 || output < 8 {
            return None;
        }
        return headset(&info.open_device(api).ok()?, pid);
    }
    if usage.0 < 0xff00 || output < 12 || input < 12 {
        return None;
    }
    let path = info.path().to_string_lossy().to_ascii_lowercase();
    let model = if pid == 0x1ace && iface == 2 {
        omni_layout(api, &path)?
    } else {
        *LAYOUTS.iter().find(|m| {
            m.0 == pid
                && (m.4 < 0 || m.4 == iface)
                && (m.3 == 0 || path.contains(&format!("&col{:02}#", m.3)))
        })?
    };
    let cmd = if model.2 == Keyboard { 1 } else { 7 };
    let d = info.open_device(api).ok()?;
    query(&d, &[model.3, 0x12, cmd], 500, |r| parse_input(model, r))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rog_uses_report_id_aware_offsets() {
        let m = *LAYOUTS.iter().find(|m| m.0 == 0x1a85 && m.3 == 2).unwrap();
        let mut r = [2, 0x12, 1, 0, 0, 0, 71, 0, 0, 1, 0, 0];
        let k = parse_input(m, &r).unwrap();
        assert_eq!(k.percent, 71);
        assert!(k.charging);
        let cable = *LAYOUTS.iter().find(|m| m.0 == 0x1a83).unwrap();
        assert_eq!(parse_input(cable, &r[1..]).unwrap().key, k.key);
        r[1..3].copy_from_slice(&[0xff, 0xaa]);
        assert!(parse_input(m, &r).is_none());
    }

    #[test]
    fn rog_coarse_mouse_ignores_unavailable_level() {
        let m = *LAYOUTS.iter().find(|m| m.0 == 0x1960).unwrap();
        let mut r = [0x12, 7, 0, 0, 3, 0, 0, 0, 0, 0, 0];
        assert_eq!(parse_input(m, &r).unwrap().percent, 75);
        r[4] = 0;
        assert!(parse_input(m, &r).is_none());
        r[4] = 255;
        assert!(parse_input(m, &r).is_none());
    }

    #[test]
    fn omni_matches_siblings_on_one_receiver() {
        let a = omni_instance("a&mi_02&col02#7&test&0002#suffix");
        let b = omni_instance("a&mi_02&col01#7&test&0001#suffix");
        assert_eq!(a, Some("7&test"));
        assert_eq!(a, b);
        assert_ne!(a, omni_instance("a&mi_02&col01#7&other&0001#suffix"));
    }
}
