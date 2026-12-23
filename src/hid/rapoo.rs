//! Rapoo VT receivers periodically push status to FF00:0002. Only the VT3SE
//! uses the FF02 request and a dedicated FF01 reply collection.
use super::{CABLE, Device, DeviceInfo, HidApi, WIRELESS, lengths, read_until, special::sibling};

fn model(pid: u16) -> Option<(u16, u16, String)> {
    let s = super::engine::snapshot();
    let a = s.adapters.get(&format!("24AE:{pid:04X}"))?;
    let pair = a.pair.as_ref()?;
    Some((
        u16::from_str_radix(&pair.receiver, 16).ok()?,
        u16::from_str_radix(&pair.cable, 16).ok()?,
        a.name.clone(),
    ))
}
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    super::custom::native::engine((vid, pid)).as_deref() == Some("Rapoo")
}
fn legacy(pid: u16) -> bool {
    super::engine::snapshot()
        .adapters
        .get(&format!("24AE:{pid:04X}"))
        .and_then(|a| a.pair.as_ref())
        .is_some_and(|p| p.legacy)
}
fn decode(pid: u16, r: &[u8]) -> Option<Device> {
    let (rx, cable, name) = model(pid)?;
    let (via, status, level, id) = match r {
        [0xBB, 0xB0, _, _, _, state, pct] if legacy(pid) => (
            if pid == cable { CABLE } else { WIRELESS },
            *state,
            *pct,
            None,
        ),
        [7, mode, _, _, _, _, _, state, pct, ..] => {
            let via = match mode & 15 {
                0 => WIRELESS,
                1 => "Bluetooth",
                2 => CABLE,
                _ => return None,
            };
            let id = r
                .get(13..15)
                .and_then(|p| model(u16::from_le_bytes([p[0], p[1]])));
            (via, *state, *pct, id)
        }
        _ => return None,
    };
    let (rx, _, name) = id.unwrap_or((rx, cable, name));
    if !matches!(status, 1 | 2) {
        return None;
    }
    let template = super::engine::report((0x24ae, pid), "Push");
    let reading = template.decode(r);
    let percent = match level {
        0..=100 => i32::from(reading?.percent),
        0x7F if r.len() == 7 && status == 2 => -1,
        _ => return None,
    };
    Some(Device {
        key: format!("rapoo:{rx:04X}"),
        name,
        via: via.into(),
        kind: "mouse".into(),
        charging: reading.map_or(status == 2, |v| v.charging),
        percent,
        grace_sec: 1800,
        ..Device::default()
    })
}

fn vt3se(report: &[u8]) -> Option<u8> {
    Some(
        super::engine::report((0x24AE, 0x189F), "VT")
            .decode(report)?
            .percent,
    )
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    if pid == 0x189F {
        if usage != (0xFF01, 1) || !(8..=1024).contains(&lengths(info)?.0) {
            return None;
        }
        let trigger = sibling(api, info, 0xFF02, Some(1))?;
        if lengths(trigger)?.2 != 9 {
            return None;
        }
        let rx = info.open_device(api).ok()?;
        let tx = trigger.open_device(api).ok()?;
        tx.send_feature_report(&super::engine::report((0x24ae, pid), "VT").request)
            .ok()?;
        let pct = read_until(&rx, super::engine::timeout((0x24ae, pid), 2000), vt3se)?;
        return Some(super::Reading::new(pct, false)?.device(
            "rapoo:189F".into(),
            "Rapoo VT3SE",
            "mouse",
            false,
        ));
    }
    if usage != (0xFF00, 2) {
        return None;
    }
    match lengths(info)?.0 {
        16 | 19 => (),
        13 if matches!(pid, 0x1417 | 0x1214) => (),
        7 if legacy(pid) => (),
        _ => return None,
    }
    super::events::sample(api, info, 5000, move |r| decode(pid, r))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vt3se_only_accepts_the_battery_event() {
        assert_eq!(vt3se(&[6, 0x56, 97, 1]), Some(97));
        assert_eq!(vt3se(&[6, 0x56, 101]), None);
        assert_eq!(vt3se(&[6, 0x55, 99]), None);
    }
    #[test]
    fn vt1_pro_max_status_and_legacy_sentinel() {
        let mut r = [0xBB, 0xB0, 0x71, 0x84, 3, 1, 100];
        let rx = decode(0x1233, &r).unwrap();
        assert_eq!(rx.percent, 100);
        assert!(decode(0x1417, &r).is_none());
        r[6] = 0x7F;
        assert!(decode(0x1233, &r).is_none());
        r[5] = 2;
        let cable = decode(0x4433, &r).unwrap();
        assert_eq!(cable.key, rx.key);
        assert!(cable.charging && cable.percent == -1 && cable.via == CABLE);
    }
    #[test]
    fn nordic_short_and_long() {
        let mut r = [7, 0x12, 0, 0, 0, 0, 0, 2, 86, 0, 0, 0, 0, 0x17, 0x46];
        let a = decode(0x1417, &r[..13]).unwrap();
        let b = decode(0x1214, &r).unwrap();
        assert_eq!(a.key, b.key);
        assert_eq!(b.percent, 86);
        r[1] = 3;
        assert!(decode(0x1417, &r).is_none());
    }
}
