//! AJ179 and AJ-series mouse receivers without a Rongyuan slot table.
use super::{Device, HidApi, Sender, lengths, product, query, sum};
use crate::hid::{CABLE, WIRELESS, blocked, matched, safety};
use std::{collections::BTreeSet, thread, time::Duration};

fn aj179(r: &[u8], cable: bool) -> Option<Device> {
    if r.len() < 32 || !r.starts_with(&[0x10, 0]) || sum(&r[4..31]) != r[31] || r[13] > 100 {
        return None;
    }
    let name = if r[4] == b'M' && r[5..8].iter().all(|b| (0x20..0x7f).contains(b)) {
        format!("Ajazz AJ{}", std::str::from_utf8(&r[5..8]).ok()?)
    } else {
        "Ajazz mouse".into()
    };
    let connected = cable || r[14] != 0;
    Some(Device {
        name,
        kind: "mouse".into(),
        via: if cable { CABLE } else { WIRELESS }.into(),
        connected,
        charging: r[12] != 0,
        percent: if connected { r[13].into() } else { -1 },
        grace_sec: if cable { 60 } else { 1800 },
        ..Device::default()
    })
}

fn aj_series(r: &[u8]) -> Option<Device> {
    let [5, 0, 0, pct @ 0..=100, ..] = r else {
        return None;
    };
    Some(Device {
        kind: "mouse".into(),
        via: WIRELESS.into(),
        connected: *pct > 0,
        percent: if *pct == 0 { -1 } else { (*pct).into() },
        grace_sec: 1800,
        ..Device::default()
    })
}

pub(super) fn poll(api: &HidApi, tx: &Sender<Device>) {
    let mut seen = BTreeSet::new();
    for c in api.device_list() {
        let id = (c.vendor_id(), c.product_id());
        let (vid, pid) = id;
        // Dedicated readers (in particular 3151 Rongyuan docks and 248A
        // Telink devices) take priority even while their mice are asleep.
        if !matches!(vid, 0x249a | 0x248a | 0x3151)
            || matches!(pid, 0 | 0xffff)
            || seen.contains(&id)
            || matched(vid, pid)
            || blocked(c)
            || matches!(c.bus_type(), hidapi::BusType::Bluetooth)
        {
            continue;
        }
        let Some((i, o, f)) = lengths(c) else {
            continue;
        };
        let result = match vid {
            0x249a | 0x248a
                if c.interface_number() == 2
                    && (i, o) == (33, 33)
                    && (c.usage_page(), c.usage()) != (0x8c, 1) =>
            {
                let Ok(d) = c.open_device(api) else { continue };
                query(&d, &[0, 0x10], 1500, |r| aj179(r, vid == 0x248a))
            }
            0x3151 if (c.usage_page(), c.usage()) == (0xffff, 2) && (65..=4096).contains(&f) => {
                let Ok(d) = c.open_device(api) else { continue };
                // F7 requests status with an unnumbered feature report.
                // The reply uses a different report ID (05).
                let mut data = vec![0; f.into()];
                data[1] = 0xf7;
                if d.send_feature_report(&data).is_err() {
                    continue;
                }
                thread::sleep(Duration::from_millis(30));
                data.fill(0);
                data[0] = 5;
                let Ok(n) = d.get_feature_report(&mut data) else {
                    continue;
                };
                data.get(..n).and_then(aj_series).map(|mut s| {
                    s.name = product(c, "AJAZZ mouse");
                    s
                })
            }
            _ => None,
        };
        if let Some(mut s) = result {
            seen.insert(id);
            safety::detected(vid, pid);
            s.key = format!("ajazz:{vid:04X}:{pid:04X}");
            if tx.send(s.with_product((vid, pid))).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checksum_model_link_and_cable() {
        let mut r = [0u8; 32];
        r[0] = 0x10;
        r[4..8].copy_from_slice(b"M179");
        r[12..15].copy_from_slice(&[1, 73, 0]);
        r[31] = sum(&r[4..31]);
        let cable = aj179(&r, true).unwrap();
        assert!(cable.charging && cable.connected);
        assert_eq!(cable.name, "Ajazz AJ179");
        assert_eq!(cable.percent, 73);
        assert_eq!(aj179(&r, false).unwrap().percent, -1);
        r[14] = 1;
        assert!(aj179(&r, false).is_none());
        r[31] = sum(&r[4..31]);
        assert_eq!(aj179(&r, false).unwrap().percent, 73);
    }
    #[test]
    fn ignore_transient_receiver_frames() {
        assert!(aj_series(&[5, 1, 0, 84]).is_none());
        assert!(aj_series(&[5, 0, 1, 84]).is_none());
        assert!(aj_series(&[5, 0, 0, 101]).is_none());
        assert!(!aj_series(&[5, 0, 0, 0]).unwrap().connected);
        assert_eq!(aj_series(&[5, 0, 0, 84]).unwrap().percent, 84);
        assert!(matched(0x3151, 0x5007));
        assert!(matched(0x248a, 0xff4e));
    }
}
