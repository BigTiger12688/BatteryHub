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
    pub(super) fn extension_route(
        &self,
        pid: u16,
        pair: Option<&engine::Pairing>,
        request_len: usize,
    ) -> bool {
        // A cable/receiver alias belongs to the same VID and must agree with
        // the actual decoder. A pair need not be installed simultaneously.
        let aligned = match pair {
            None => self.receiver.is_none_or(|v| v == pid) && self.cable.is_none_or(|v| v == pid),
            Some(p) => {
                let (Some(rx), Some(usb)) = (self.receiver, self.cable) else {
                    return false;
                };
                !matches!(rx, 0 | 65535)
                    && !matches!(usb, 0 | 65535)
                    && rx != usb
                    && (pid == rx || pid == usb)
                    && p.receiver == format!("{rx:04X}")
                    && p.cable == format!("{usb:04X}")
            }
        };
        aligned
            && self.trigger.map_or(request_len == 0, |[page, _, size]| {
                page >= 0xff00 && (1..=1024).contains(&size) && usize::from(size) == request_len
            })
            && super::custom::valid_label(&self.key, 128)
            && super::custom::valid_label(&self.kind, 64)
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
struct Route {
    pair: Pair,
    name: String,
    notification: Box<Notification>,
    wire: models::Wire,
    input: u16,
    timeout: u64,
}

impl Route {
    fn select(id: Pair, usage: Pair, input: impl FnOnce() -> Option<u16>) -> Option<Self> {
        let key = engine::key(id);
        // Reject unrelated collections from the index before loading any
        // report template or asking Windows for the descriptor lengths.
        let snapshot = engine::snapshot();
        if !snapshot.declares_collection(&key, usage) {
            return None;
        }
        let cfg = engine::config(&key);
        let notification = cfg.notification?;
        let wire = engine::report_by_id(&key, &notification.template)?;
        if usage != wire.collection {
            return None;
        }
        let len = input()?;
        if !notification
            .lengths
            .iter()
            .any(|&[lo, hi]| (lo..=hi).contains(&len))
        {
            return None;
        }
        let timeout = cfg.timeout_ms.unwrap_or(notification.timeout).into();
        Some(Self {
            pair: id,
            name: snapshot.adapters.get(&key)?.name.clone(),
            notification,
            wire,
            input: len,
            timeout,
        })
    }

    fn decode(&self, report: &[u8]) -> Option<Device> {
        // A rule can serve several distinct collections. Keep a fixed
        // format on its own channel, while permitting short variable reports.
        let size = u16::try_from(report.len()).ok()?;
        let fixed = &self.notification.fixed_lengths;
        if size > self.input
            || (size != self.input && (fixed.contains(&size) || fixed.contains(&self.input)))
        {
            return None;
        }
        self.notification
            .decode(self.pair, &self.name, &self.wire, report)
    }

    fn trigger(
        &self,
        api: &HidApi,
        info: &DeviceInfo,
        stamp: super::discovery::ReadStamp,
    ) -> Option<Device> {
        let [page, us, len] = self.notification.trigger?;
        let tx = sibling(api, info, page, Some(us))?;
        if lengths(tx)?.2 != len || self.wire.request.len() != len as usize {
            return None;
        }
        let key = engine::key(self.pair);
        let _batch = super::traffic::begin(info, 0, None, Some(&key));
        if !super::traffic::reserve() {
            return None;
        }
        let rx = crate::hid::access::open(info, api).ok()?;
        let handle = crate::hid::access::open(tx, api).ok()?;
        if !stamp.current() || super::blocked(info) || super::blocked(tx) {
            return None;
        }
        let result = handle
            .monitor_set(&self.wire.request)
            .ok()
            .and_then(|_| read_until(&rx, self.timeout, |r| self.decode(r)));
        if !stamp.current() {
            return None;
        }
        super::meter::result(info, 0, result.as_ref());
        result
    }
}

/// Open receive-only handles before slower requests on other devices. No
/// notification wait or feature transfer takes place during this step.
pub(super) struct Routes<'a> {
    stamp: super::discovery::ReadStamp,
    active: Vec<(&'a DeviceInfo, Route)>,
    passive: Vec<(&'a DeviceInfo, super::events::Pending)>,
}
pub(super) fn arm<'a>(
    api: &HidApi,
    targets: impl Iterator<Item = &'a DeviceInfo>,
) -> Option<Routes<'a>> {
    let stamp = super::discovery::ReadStamp::capture();
    let mut active = Vec::new();
    let mut passive = Vec::new();
    for info in targets {
        let pair = (info.vendor_id(), info.product_id());
        if !matched(pair.0, pair.1) || super::blocked(info) {
            continue;
        }
        let usage = (info.usage_page(), info.usage());
        let Some(route) = Route::select(pair, usage, || Some(lengths(info)?.0)) else {
            continue;
        };
        if !stamp.current() {
            return None;
        }
        if route.notification.trigger.is_some() {
            active.push((info, route));
        } else if let Some(listener) =
            super::events::listen(api, info, route.timeout, move |r| route.decode(r))
        {
            passive.push((info, listener));
        }
    }
    stamp.current().then_some(Routes {
        stamp,
        active,
        passive,
    })
}

impl Routes<'_> {
    pub(super) fn finish(self, api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) -> bool {
        let stamp = self.stamp;
        let collect = |info: &DeviceInfo, value: Option<Device>| {
            if !stamp.current() {
                return false;
            }
            value.is_none_or(|d| super::blocked(info) || tx.send(d.with_hid(info)).is_ok())
        };
        // Optional triggers keep their usual, serialized traffic policy.
        for (info, route) in self.active {
            if !stamp.current()
                || (!super::blocked(info) && !collect(info, route.trigger(api, info, stamp)))
            {
                return false;
            }
        }
        for (info, listener) in self.passive {
            if !stamp.current() || (!super::blocked(info) && !collect(info, listener.finish())) {
                return false;
            }
        }
        stamp.current()
    }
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
    fn mixed_collections_select_only_the_declared_status_endpoint() {
        // Inventory from #18. Two vendor collections even share page/usage.
        let id = (0x24ae, 0x1851);
        for (usage, len) in [
            ((1, 2), 8),
            ((1, 6), 9),
            ((1, 0x80), 2),
            ((0xc, 1), 3),
            ((0xff00, 0xe), 32),
        ] {
            assert!(
                Route::select(id, usage, || panic!(
                    "unrelated descriptor {usage:?}, {len}"
                ))
                .is_none()
            );
        }
        let usage = (0xff00, 2);
        assert!(Route::select(id, usage, || Some(12)).is_none());
        let short = Route::select(id, usage, || Some(7)).unwrap();
        assert!(short.notification.trigger.is_none() && short.wire.request.is_empty());
        let status = [0xbb, 0xb0, 0, 0, 0, 1, 0];
        let normal = [7, 1, 0, 0, 0, 0, 0, 1, 54];
        assert_eq!(short.decode(&status).unwrap().percent, 0);
        assert!(short.decode(&normal).is_none());
        for len in [16, 19] {
            let long = Route::select(id, usage, || Some(len)).unwrap();
            assert!(long.decode(&status).is_none());
            assert_eq!(long.decode(&normal).unwrap().percent, 54);
        }
    }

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

    #[test]
    fn paired_status_routes_share_one_device_and_never_send_a_trigger() {
        let mut pairs = 0;
        for row in include_str!("../../docs/audits/device-coverage-20261229/profiles.tsv").lines() {
            let cols: Vec<_> = row.split('\t').collect();
            if cols[2] != "VT status 07" || cols[0] != cols[1] {
                continue;
            }
            let id = u16::from_str_radix(&cols[0][5..], 16).unwrap();
            let route = |pid| Route::select((0x24ae, pid), (0xff00, 2), || Some(19)).unwrap();
            let rx = route(id);
            let cable = rx.notification.cable.unwrap();
            let usb = route(cable);
            let [lo, hi] = cable.to_le_bytes();
            let mut report = [
                7, 0x20, 0, 0, 0, 0, 0, 1, 84, 0, 0, 0, 0, lo, hi, 0, 0, 0, 0,
            ];
            let key = rx.decode(&report).unwrap().key;
            for (path, mode, via) in [(&rx, 0x20, WIRELESS), (&usb, 0x22, CABLE)] {
                assert!(path.notification.trigger.is_none() && path.wire.request.is_empty());
                assert_eq!(path.notification.receiver, Some(id));
                report[1] = mode;
                for state in 0..=3 {
                    report[7] = state;
                    let d = path.decode(&report).unwrap();
                    assert_eq!(d.name, cols[3]);
                    assert_eq!(d.key, key);
                    assert_eq!(d.via, via);
                    assert_eq!((d.percent, d.charging), (84, state >= 2));
                }
                for (index, value) in [(0, 6), (1, 3), (7, 4), (8, 0), (8, 101), (8, 127)] {
                    let mut invalid = report;
                    invalid[index] = value;
                    assert!(path.decode(&invalid).is_none(), "{}", cols[0]);
                }
                assert!(path.decode(&report[..8]).is_none());
            }
            pairs += 1;
        }
        assert!(pairs > 0);
    }
}
