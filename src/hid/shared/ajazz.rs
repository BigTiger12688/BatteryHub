//! Vendor-scoped discovery runs only after dedicated bindings have declined.
use super::{Device, HidApi, Sender, mice};
use crate::hid::{blocked, matched, safety};
use std::collections::BTreeSet;
pub(super) fn poll(api: &HidApi, tx: &Sender<Device>) {
    let mut seen = BTreeSet::new();
    for c in crate::hid::poll_targets(api) {
        let id = (c.vendor_id(), c.product_id());
        let Some(key) = mice::discovery(id, mice::Scope::Direct) else {
            continue;
        };
        if seen.contains(&id)
            || matched(id.0, id.1)
            || blocked(c)
            || super::super::custom::configured(id.0, id.1)
            || matches!(c.bus_type(), hidapi::BusType::Bluetooth)
        {
            continue;
        }
        if let Some(s) = mice::single(api, c, &key, "") {
            seen.insert(id);
            safety::detected(id.0, id.1);
            if tx.send(s.with_hid(c)).is_err() {
                return;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn sum(r: &[u8]) -> u8 {
        r.iter().copied().fold(0u8, u8::wrapping_add)
    }
    fn replay(id: &str, bytes: &[u8]) -> Option<Device> {
        use crate::hid::engine;
        let route = engine::config(id).wireless.unwrap().routes.remove(0);
        route.decode(&engine::report_by_id(id, &route.report)?, bytes, false)
    }
    fn aj179(r: &[u8], cable: bool) -> Option<Device> {
        replay(
            if cable {
                "auto:ajazz-248a"
            } else {
                "auto:ajazz-249a"
            },
            r,
        )
    }
    fn aj_series(r: &[u8]) -> Option<Device> {
        replay("auto:ajazz-3151", r)
    }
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
