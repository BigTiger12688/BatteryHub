//! Passive notifications and optional cross-collection feature triggers.
use super::{
    CABLE, Device, DeviceInfo, HidApi, WIRELESS, engine, lengths, models, read_until,
    special::sibling,
};
use crate::hid::traffic::MonitorIo as _;
use serde::{Deserialize, Serialize};
type Pair = (u16, u16);
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Notification {
    template: String,
    lengths: Vec<[u16; 2]>,
    trigger: Option<[u16; 3]>,
    timeout: u16,
    key: String,
    kind: String,
    mode: Option<[u8; 2]>,
    #[serde(default)]
    modes: Vec<(u8, String)>,
    identity: Option<[u8; 2]>,
    #[serde(default)]
    fixed_lengths: Vec<u16>,
    unknown_while_charging: Option<u8>,
    cable: Option<u16>,
    receiver: Option<u16>,
}
impl Notification {
    pub(super) fn valid(&self, reports: &[String]) -> bool {
        reports.contains(&self.template)
            && (1..=10000).contains(&self.timeout)
            && !self.key.is_empty()
            && !self.lengths.is_empty()
            && self
                .lengths
                .iter()
                .all(|[a, b]| *a > 0 && a <= b && *b <= 4096)
    }
    pub(super) fn compatible(&self, b: &Self) -> bool {
        self.trigger == b.trigger
            && self.lengths == b.lengths
            && self.template == b.template
            && self.key == b.key
    }
    fn decode(&self, id: Pair, name: &str, w: &models::Wire, r: &[u8]) -> Option<Device> {
        let fixed = self.fixed_lengths.contains(&u16::try_from(r.len()).ok()?);
        let via = if fixed || self.mode.is_none() {
            if self.cable == Some(id.1) {
                CABLE
            } else {
                WIRELESS
            }
        } else {
            let [at, mask] = self.mode?;
            let val = r.get(at as usize)? & mask;
            self.modes.iter().find(|(i, _)| *i == val)?.1.as_str()
        };
        let model = self.identity.and_then(|[hi, lo]| {
            Some(u16::from_be_bytes([
                *r.get(hi as usize)?,
                *r.get(lo as usize)?,
            ]))
        });
        let s = engine::snapshot();
        let lookup = model
            .and_then(|pid| s.adapters.get(&engine::key((id.0, pid))))
            .filter(|a| a.config.notification.is_some());
        let receiver = lookup
            .and_then(|a| a.config.notification.as_ref()?.receiver)
            .or(self.receiver)
            .unwrap_or(id.1);
        let key = self.key.replace("{pid}", &format!("{receiver:04X}"));
        let frame = w.frames.iter().find(|f| f.accepts(r))?;
        let charging = frame.charging(r);
        let percent = if fixed && charging && frame.raw(r) == self.unknown_while_charging {
            -1
        } else {
            i32::from(frame.fields(r)?.percent)
        };
        Some(Device {
            key,
            via: via.into(),
            name: lookup.map_or_else(|| name.to_owned(), |a| a.name.clone()),
            kind: self.kind.clone(),
            percent,
            charging,
            grace_sec: 1800,
            ..Device::default()
        })
    }
}
pub(super) fn matched(v: u16, p: u16) -> bool {
    engine::snapshot()
        .configs
        .get(&engine::key((v, p)))
        .is_some_and(|c| c.notification.is_some())
}
pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: Pair) -> Option<Device> {
    let id = (info.vendor_id(), info.product_id());
    let key = engine::key(id);
    let cfg = engine::config(&key);
    let n = cfg.notification?;
    let wire = engine::report_by_id(&key, &n.template)?;
    if usage != wire.collection {
        return None;
    }
    let len = lengths(info)?.0;
    if !n.lengths.iter().any(|&[lo, hi]| (lo..=hi).contains(&len)) {
        return None;
    }
    let name = engine::snapshot().adapters.get(&key)?.name.clone();
    let timeout = cfg.timeout_ms.unwrap_or(n.timeout).into();
    if let Some([page, us, len]) = n.trigger {
        let tx = sibling(api, info, page, Some(us))?;
        if lengths(tx)?.2 != len || wire.request.len() != len as usize {
            return None;
        }
        let _batch = super::traffic::begin(info, 0, None, Some(&key));
        if !super::traffic::reserve() {
            return None;
        }
        let rx = crate::hid::access::open(info, api).ok()?;
        let tx = crate::hid::access::open(tx, api).ok()?;
        let result = tx
            .monitor_set(&wire.request)
            .ok()
            .and_then(|_| read_until(&rx, timeout, |r| n.decode(id, &name, &wire, r)));
        super::meter::result(info, 0, result.as_ref());
        return result;
    }
    super::events::sample(api, info, timeout, move |r| n.decode(id, &name, &wire, r))
}
#[cfg(test)]
fn decode(pid: u16, r: &[u8]) -> Option<Device> {
    let id = (0x24ae, pid);
    let key = engine::key(id);
    let n = engine::config(&key).notification?;
    n.decode(
        id,
        &engine::snapshot().adapters.get(&key)?.name,
        &engine::report_by_id(&key, &n.template)?,
        r,
    )
}
#[cfg(test)]
fn vt3se(r: &[u8]) -> Option<u8> {
    u8::try_from(decode(0x189f, r)?.percent).ok()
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
    fn passive_short_receivers_accept_their_own_layouts_without_triggering() {
        for (pid, key) in [
            (0x1214, "rapoo:1214"),
            (0x1423, "rapoo:1423"),
            (0x4616, "rapoo:1416"),
        ] {
            let cfg = engine::config(&engine::key((0x24ae, pid)));
            let n = cfg.notification.unwrap();
            assert!(n.trigger.is_none());
            assert!(n.lengths.contains(&[13, 13]));
            assert_eq!(n.lengths.contains(&[7, 7]), pid == 0x1214);
            let wire = engine::report_by_id(&engine::key((0x24ae, pid)), "Push").unwrap();
            assert_eq!(wire.collection, (0xff00, 2));
            assert!(wire.request.is_empty());
            let frame = [7, 2, 0, 0, 0, 0, 0, 2, 71, 0, 0, 0, 0];
            let row = decode(pid, &frame).unwrap();
            assert_eq!((row.key.as_str(), row.percent), (key, 71));
            assert!(row.charging);
            let legacy = [0xbb, 0xb0, 0, 0, 0, 2, 127];
            if pid == 0x1214 {
                let row = decode(pid, &legacy).unwrap();
                assert!(row.charging && row.percent == -1);
                assert_eq!(
                    decode(pid, &[0xbb, 0xb0, 0, 0, 0, 1, 34]).unwrap().percent,
                    34
                );
                assert!(decode(pid, &[0xbb, 0xb1, 0, 0, 0, 1, 34]).is_none());
            } else {
                assert!(decode(pid, &legacy).is_none());
            }
        }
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
