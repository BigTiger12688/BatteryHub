//! ASUS ROG/TUF battery reports, including the two independent receiver
//! channels. The model and layout table follows upstream rog.cpp.
use super::super::{CABLE, WIRELESS, lengths, query};
use crate::Device;
use hidapi::{DeviceInfo, HidApi, HidDevice};

use crate::hid::engine;
type Layout = (u16, engine::Channel);
fn layouts(pid: u16) -> Vec<Layout> {
    engine::snapshot()
        .adapters
        .get(&format!("0B05:{pid:04X}"))
        .map(|a| a.channels.iter().map(|ch| (pid, ch.clone())).collect())
        .unwrap_or_default()
}
pub(super) fn matched(pid: u16) -> bool {
    matches!(pid, 0x1ace | 0x1b82 | 0x1b84 | 0x1afa | 0x1e6b | 0x1cac) || !layouts(pid).is_empty()
}

fn parse_input(model: Layout, r: &[u8]) -> Option<Device> {
    let (pid, ch) = model;
    let rid = ch.report;
    let payload = if rid == 0 { r } else { r.strip_prefix(&[rid])? };
    let w = engine::report((0x0b05, pid), &ch.template);
    let value = w.decode(payload)?;
    let level = u16::from(value.percent) * ch.scale;
    if level > 100 || (level == 0 && ch.kind == "mouse") {
        return None;
    }
    let suffix = if ch.kind == "keyboard" { "kb" } else { "ms" };
    let id = u16::from_str_radix(&ch.canonical, 16).ok()?;
    let name = ch.name;
    let kind = ch.kind;
    let charging = value.charging;
    Some(Device {
        key: format!("rog:{id:04x}:{suffix}"),
        name,
        kind,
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
        if let Some(layout) = layouts(pid).into_iter().find(|m| m.1.report == rid) {
            return Some(layout);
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
        layouts(pid).into_iter().find(|m| {
            let ch = &m.1;
            (ch.interface < 0 || ch.interface == iface)
                && (ch.report == 0 || path.contains(&format!("&col{:02}#", ch.report)))
        })?
    };
    let id = (0x0b05, model.0);
    let w = engine::report(id, &model.1.template);
    let d = info.open_device(api).ok()?;
    query(&d, &w.request, engine::timeout(id, 500), |r| {
        parse_input(model.clone(), r)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rog_uses_report_id_aware_offsets() {
        let m = layouts(0x1a85)
            .into_iter()
            .find(|m| m.1.report == 2)
            .unwrap();
        let mut r = [2, 0x12, 1, 0, 0, 0, 71, 0, 0, 1, 0, 0];
        let k = parse_input(m.clone(), &r).unwrap();
        assert_eq!(k.percent, 71);
        assert!(k.charging);
        let cable = layouts(0x1a83).pop().unwrap();
        assert_eq!(parse_input(cable, &r[1..]).unwrap().key, k.key);
        r[1..3].copy_from_slice(&[0xff, 0xaa]);
        assert!(parse_input(m.clone(), &r).is_none());
    }

    #[test]
    fn rog_coarse_mouse_ignores_unavailable_level() {
        let m = layouts(0x1960).pop().unwrap();
        let mut r = [0x12, 7, 0, 0, 3, 0, 0, 0, 0, 0, 0];
        assert_eq!(parse_input(m.clone(), &r).unwrap().percent, 75);
        r[4] = 0;
        assert!(parse_input(m.clone(), &r).is_none());
        r[4] = 255;
        assert!(parse_input(m.clone(), &r).is_none());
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
