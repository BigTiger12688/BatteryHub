//! ASUS ROG/TUF battery reports, including the two independent receiver
//! channels. The model and layout table follows upstream rog.cpp.
use super::super::{WIRELESS, lengths, query};
use crate::Device;
use hidapi::{DeviceInfo, HidApi};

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
    super::super::flow::adapter(0x0b05, pid, "Vendor") || !layouts(pid).is_empty()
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

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    let iface = info.interface_number();
    let (input, output, _) = lengths(info)?;
    if usage.0 < 0xff00 || output < 12 || input < 12 {
        return None;
    }
    let path = info.path().to_string_lossy().to_ascii_lowercase();
    let model = layouts(pid).into_iter().find(|m| {
        let ch = &m.1;
        (ch.interface < 0 || ch.interface == iface)
            && (ch.report == 0 || path.contains(&format!("&col{:02}#", ch.report)))
    })?;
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
}
