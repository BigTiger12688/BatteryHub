//! HID feature transactions with an optional directory of paired targets.
//! A direct target, a directory entry and an auxiliary target all share
//! exactly the same read, checksum, charge and scaling code.
use super::{Radio, engine, text};
use crate::hid::traffic::MonitorIo as _;
use crate::{
    Device,
    hid::{blocked, ignored, lengths, models::Wire, product},
};
use hidapi::{HidApi, HidDevice};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    thread::sleep,
    time::Duration,
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Directory {
    feature_length: u16,
    transaction_offset: u8,
    echo: Vec<[u8; 2]>,
    xor: [u8; 3],
    status_offset: u8,
    busy: u8,
    offline: u8,
    reject: Vec<u8>,
    attempts: u8,
    resend_busy: bool,
    resend_invalid: bool,
    delay_ms: u16,
    directory_delay_ms: u16,
    level: String,
    charge: String,
    directory: String,
    count_offset: u8,
    online: u8,
    inactive: u8,
    slots: Vec<Slot>,
    names: BTreeMap<String, String>,
    fallback: String,
    child_via: String,
    key: String,
    grace_sec: u32,
    kind: String,
    name: String,
    via: String,
    trim_suffix: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    canonical: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auxiliary: Option<Auxiliary>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Slot {
    active: u8,
    // High and low byte offsets relative to the directory template's field.
    pid: [u8; 2],
    transaction: u8,
    kind: String,
    name: String,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Auxiliary {
    transactions: Vec<u8>,
    kind: String,
    name: String,
}
fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |a, b| a ^ b)
}
enum Reply<'a> {
    Data(&'a [u8], u8),
    Busy,
    Offline,
    Unsupported,
}
#[derive(Debug, PartialEq)]
enum Reading {
    Value(u8),
    Offline,
}
impl Directory {
    pub(super) fn valid(&self) -> bool {
        let within = |i: u8| u16::from(i) < self.feature_length;
        let [a, b, c] = self.xor;
        let valid_pid = |s: &str| u16::from_str_radix(s, 16).is_ok_and(|n| n > 0 && n < u16::MAX);
        (2..=1024).contains(&self.feature_length)
            && self.transaction_offset > 0
            && within(self.transaction_offset)
            && within(self.status_offset)
            && (1..=16).contains(&self.echo.len())
            && self
                .echo
                .iter()
                .all(|&[i, j]| i < j && u16::from(j) <= self.feature_length)
            && a < b
            && u16::from(b) <= self.feature_length
            && within(c)
            && !(a..b).contains(&c)
            && c > 0
            && c != self.transaction_offset
            && c != self.status_offset
            && self.transaction_offset != self.status_offset
            && self
                .echo
                .iter()
                .any(|&[i, j]| (i..j).contains(&self.transaction_offset))
            && self.echo.iter().any(|&[i, _]| i == 0)
            && self.busy != self.offline
            && !self.reject.contains(&self.busy)
            && !self.reject.contains(&self.offline)
            && self.reject.len() <= 16
            && (1..=8).contains(&self.attempts)
            && (1..=500).contains(&self.delay_ms)
            && (1..=500).contains(&self.directory_delay_ms)
            && [
                &self.level,
                &self.charge,
                &self.directory,
                &self.fallback,
                &self.child_via,
                &self.key,
                &self.name,
                &self.kind,
                &self.via,
            ]
            .into_iter()
            .all(|s| text(s))
            && within(self.count_offset)
            && self.online != self.inactive
            && (1..=16).contains(&self.slots.len())
            && self.slots.iter().all(|s| {
                within(s.active)
                    && s.pid[0] != s.pid[1]
                    && s.pid.iter().all(|i| within(*i))
                    && text(&s.kind)
                    && text(&s.name)
            })
            && self.names.len() <= 256
            && self.names.iter().all(|(k, v)| valid_pid(k) && text(v))
            && self.grace_sec <= 86400
            && self.trim_suffix.len() <= 32
            && self.trim_suffix.iter().all(|s| text(s))
            && self.canonical.as_deref().is_none_or(valid_pid)
            && self.auxiliary.as_ref().is_none_or(|a| {
                text(&a.name) && text(&a.kind) && (1..=8).contains(&a.transactions.len())
            })
    }
    pub(super) fn valid_for(&self, cfg: &engine::Config) -> bool {
        cfg.charging_value.is_some()
            && cfg.raw_max.is_some_and(|v| v > 0)
            && !cfg.transactions.is_empty()
            && [&self.level, &self.charge, &self.directory]
                .into_iter()
                .all(|s| cfg.reports.contains(s))
    }
    pub(super) fn compatible(&self, b: &Self) -> bool {
        self.feature_length == b.feature_length
            && self.level == b.level
            && self.charge == b.charge
            && self.directory == b.directory
    }
    fn request(&self, w: &Wire, transaction: Option<u8>) -> Option<Vec<u8>> {
        let mut req = w.request.clone();
        if req.len() != usize::from(self.feature_length) {
            return None;
        }
        if let Some(t) = transaction {
            *req.get_mut(self.transaction_offset as usize)? = t;
        }
        let [a, b, c] = self.xor.map(usize::from);
        let checksum = xor(req.get(a..b)?);
        *req.get_mut(c)? = checksum;
        Some(req)
    }
    fn response<'a>(&self, w: &Wire, req: &[u8], r: &'a [u8]) -> Option<Reply<'a>> {
        let [a, b, c] = self.xor.map(usize::from);
        if r.len() != usize::from(self.feature_length)
            || req.len() != r.len()
            || *r.get(c)? != xor(r.get(a..b)?)
        {
            return None;
        }
        for &[i, j] in &self.echo {
            let range = usize::from(i)..usize::from(j);
            if req.get(range.clone())? != r.get(range)? {
                return None;
            }
        }
        let status = *r.get(self.status_offset as usize)?;
        if status == self.busy {
            return Some(Reply::Busy);
        }
        if status == self.offline {
            return Some(Reply::Offline);
        }
        if self.reject.contains(&status) {
            return Some(Reply::Unsupported);
        }
        let field = w.frames.iter().find(|f| f.accepts(r))?;
        Some(Reply::Data(r.get(field.percent as usize..)?, field.raw(r)?))
    }
    fn slots<'a>(&'a self, r: &[u8]) -> Option<Vec<(&'a Slot, u16, bool)>> {
        if usize::from(*r.get(self.count_offset as usize)?) != self.slots.len() {
            return None;
        }
        let mut seen = BTreeSet::new();
        self.slots
            .iter()
            .map(|s| {
                let status = *r.get(s.active as usize)?;
                let [h, l] = s.pid.map(usize::from);
                let pid = u16::from_be_bytes([*r.get(h)?, *r.get(l)?]);
                if (status != self.online && status != self.inactive)
                    || matches!(pid, 0 | 65535)
                    || !seen.insert(pid)
                {
                    return None;
                }
                Some((s, pid, status == self.online))
            })
            .collect()
    }
    fn device(&self, pid: u16, kind: &str, name: String, via: &str) -> Device {
        Device {
            key: format!("{}:{pid:04x}", self.key),
            kind: kind.into(),
            name,
            via: via.into(),
            grace_sec: self.grace_sec,
            connected: false,
            ..Device::default()
        }
    }
}

struct Queries<'a> {
    policy: &'a Directory,
    level: Wire,
    charge: Wire,
    pairing: Wire,
    max: u8,
    charging: u8,
}
impl<'a> Queries<'a> {
    fn load(pair: (u16, u16), cfg: &'a engine::Config) -> Option<Self> {
        let Radio::Directory(policy) = cfg.radio.as_deref()? else {
            return None;
        };
        let key = engine::key(pair);
        let wire = |name: &str| engine::report_by_id(&key, name);
        Some(Self {
            policy,
            level: wire(&policy.level)?,
            charge: wire(&policy.charge)?,
            pairing: wire(&policy.directory)?,
            max: cfg.raw_max?,
            charging: cfg.charging_value?,
        })
    }
    fn exchange<T>(
        &self,
        d: &HidDevice,
        w: &Wire,
        tid: Option<u8>,
        decode: impl Fn(Reply<'_>) -> Option<T>,
    ) -> Option<T> {
        self.exchange_with(
            w,
            tid,
            |send, delay, r| {
                if let Some(req) = send {
                    d.monitor_set(req).ok()?;
                }
                sleep(Duration::from_millis(delay.into()));
                d.monitor_get(r).ok()
            },
            decode,
        )
    }

    // A stale reply and a busy reply can require different retry actions.
    // The same bounded loop is used for directory and scalar queries.
    fn exchange_with<T>(
        &self,
        w: &Wire,
        tid: Option<u8>,
        mut transfer: impl FnMut(Option<&[u8]>, u16, &mut [u8]) -> Option<usize>,
        decode: impl Fn(Reply<'_>) -> Option<T>,
    ) -> Option<T> {
        let req = self.policy.request(w, tid)?;
        let delay = if tid.is_some() {
            self.policy.delay_ms
        } else {
            self.policy.directory_delay_ms
        };
        let mut send = true;
        let mut r = vec![0; req.len()];
        for attempt in 0..self.policy.attempts {
            crate::hid::traffic::check_deadline()?;
            r.fill(0);
            r[0] = req[0];
            let size = crate::hid::traffic::attempt(attempt > 0 && send, || {
                transfer(send.then_some(req.as_slice()), delay, &mut r)
            })?;
            if size != req.len() {
                // A short frame is invalid regardless of whether the previous
                // reply asked us to wait or retransmit.
                send = self.policy.resend_invalid;
                continue;
            }
            match self.policy.response(w, &req, &r) {
                Some(Reply::Busy) => send = self.policy.resend_busy,
                Some(reply) => return decode(reply),
                None => send = self.policy.resend_invalid,
            }
        }
        None
    }
    fn read(&self, d: &HidDevice, w: &Wire, tid: u8) -> Option<Reading> {
        self.exchange(d, w, Some(tid), |reply| match reply {
            Reply::Data(_, v) => Some(Reading::Value(v)),
            Reply::Offline => Some(Reading::Offline),
            _ => None,
        })
    }
    fn battery(
        &self,
        mut out: Device,
        active: bool,
        mut read: impl FnMut(&Wire) -> Option<Reading>,
    ) -> Option<Device> {
        if active && let Reading::Value(raw) = read(&self.level)? {
            if raw > self.max || self.max == 0 {
                return None;
            }
            let max = i32::from(self.max);
            out.connected = true;
            out.percent = (i32::from(raw) * 100 + max / 2) / max;
            out.charging = read(&self.charge) == Some(Reading::Value(self.charging));
        }
        Some(out)
    }
    fn sample(&self, d: &HidDevice, tid: u8, out: Device, active: bool) -> Option<Device> {
        self.battery(out, active, |w| self.read(d, w, tid))
    }
}
fn configured(lib: &engine::Snapshot, vid: u16, pid: u16) -> Option<&Directory> {
    if let Some(Radio::Directory(d)) = lib.configs.get(&engine::key((vid, pid)))?.radio.as_deref() {
        Some(d)
    } else {
        None
    }
}
pub(super) fn receivers(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    let mut seen = BTreeSet::new();
    let lib = engine::snapshot();
    for info in crate::hid::poll_targets(api) {
        let pair = (info.vendor_id(), info.product_id());
        let (vid, pid) = pair;
        let Some(base) = configured(&lib, vid, pid) else {
            continue;
        };
        if seen.contains(&pair)
            || blocked(info)
            || !lengths(info).is_some_and(|(_, _, f)| f == base.feature_length)
        {
            continue;
        }
        let cfg = engine::config(&engine::key(pair));
        let Some(q) = Queries::load(pair, &cfg) else {
            continue;
        };
        let p = q.policy;
        let Some((directory, members)) = crate::hid::traffic::directory(info) else {
            continue;
        };
        let Ok(d) = crate::hid::access::open(info, api) else {
            continue;
        };
        let paired = q.exchange(&d, &q.pairing, None, |r| match r {
            Reply::Data(data, _) => p.slots(data),
            _ => None,
        });
        if crate::hid::traffic::denied() {
            continue;
        }
        if let Some(paired) = paired {
            seen.insert(pair);
            members.remember(paired.iter().map(|(slot, _, _)| slot.transaction));
            drop(directory);
            for (s, target, active) in paired {
                if ignored(vid, target) {
                    continue;
                }
                let name = api
                    .device_list()
                    .find(|i| i.vendor_id() == vid && i.product_id() == target)
                    .map(|i| product(i, &p.fallback))
                    .or_else(|| p.names.get(&format!("{target:04X}")).cloned())
                    .unwrap_or_else(|| format!("{} ({target:04X})", s.name));
                let device = p.device(target, &s.kind, name, &p.child_via);
                // A directory record for an inactive child does not itself
                // cause a battery query on that child.
                let _batch =
                    crate::hid::traffic::begin(info, s.transaction, Some(&device.key), None);
                if active {
                    if !crate::hid::traffic::reserve() {
                        continue;
                    }
                    crate::energy::observe(&device.key, crate::energy::Event::Query);
                }
                let key = device.key.clone();
                let result = q.sample(&d, s.transaction, device, active);
                crate::hid::traffic::finish_device(Some(&key), result.as_ref());
                if active && result.is_none() {
                    crate::energy::observe(&key, crate::energy::Event::Failed);
                }
                if let Some(out) = result
                    && tx.send(out.with_hid(info)).is_err()
                {
                    return;
                }
            }
            continue;
        }
        drop(directory);
        let name = product(info, &p.name);
        let name = p
            .trim_suffix
            .iter()
            .find_map(|s| name.strip_suffix(s))
            .unwrap_or(&name);
        let id = p
            .canonical
            .as_ref()
            .and_then(|s| u16::from_str_radix(s, 16).ok())
            .unwrap_or(pid);
        let direct_key = p.device(id, &p.kind, name.into(), &p.via).key;
        let direct_session = crate::hid::traffic::begin(info, 0, Some(&direct_key), None);
        if !crate::hid::traffic::reserve() {
            continue;
        }
        let mut replied = false;
        let Some(direct) = cfg.transactions.iter().find_map(|&t| {
            let out = q.sample(&d, t, p.device(id, &p.kind, name.into(), &p.via), true)?;
            replied = true;
            out.connected.then_some(out)
        }) else {
            if !cfg.transactions.is_empty() {
                crate::energy::observe(&direct_key, crate::energy::Event::Query);
                if replied {
                    crate::hid::traffic::finish(
                        Some(&direct_key),
                        crate::hid::traffic::Report::Status,
                    );
                } else {
                    crate::energy::observe(&direct_key, crate::energy::Event::Failed);
                }
            }
            continue;
        };
        crate::hid::traffic::finish_device(Some(&direct.key), Some(&direct));
        drop(direct_session);
        members.remember(
            std::iter::once(0).chain(
                p.auxiliary
                    .iter()
                    .flat_map(|a| a.transactions.iter().copied()),
            ),
        );
        crate::energy::observe(&direct.key, crate::energy::Event::Query);
        seen.insert(pair);
        if tx.send(direct.with_hid(info)).is_err() {
            return;
        }
        if let Some(a) = &p.auxiliary
            && !api.device_list().any(|i| {
                i.vendor_id() == vid
                    && configured(&lib, vid, i.product_id()).is_some_and(|v| v.kind == a.kind)
            })
        {
            for &t in &a.transactions {
                let _aux = crate::hid::traffic::begin(info, t, None, None);
                let Some(mut out) = q.sample(
                    &d,
                    t,
                    p.device(pid, &a.kind, a.name.clone(), &p.child_via),
                    true,
                ) else {
                    continue;
                };
                if out.connected {
                    out.key.push_str(&format!(":{t:02x}"));
                    crate::hid::traffic::finish_device(Some(&out.key), Some(&out));
                    crate::energy::observe(&out.key, crate::energy::Event::Query);
                    if tx.send(out.with_hid(info)).is_err() {
                        return;
                    }
                } else {
                    // Attribute an offline child only to an already known slot.
                    crate::hid::traffic::finish_device(None, Some(&out));
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> engine::Config {
        engine::BASE.configs["1532:00A6"].clone()
    }
    #[test]
    fn feature_queries_reproduce_the_original_bytes_for_every_transaction() {
        let mut count = 0;
        for (key, c) in &engine::BASE.configs {
            if !c.reports.iter().any(|k| k == "Pairing") {
                continue;
            }
            count += 1;
            let q = Queries::load(crate::hid::models::pair(key).unwrap(), c).unwrap();
            for &tid in &c.transactions {
                for (w, cmd) in [(&q.level, 0x80), (&q.charge, 0x84)] {
                    let mut expected = [0; 91];
                    expected[2] = tid;
                    expected[6..9].copy_from_slice(&[2, 7, cmd]);
                    expected[89] = xor(&expected[3..89]);
                    assert_eq!(q.policy.request(w, Some(tid)).unwrap(), expected);
                }
            }
            let r = q.policy.request(&q.pairing, None).unwrap();
            assert_eq!(&r[6..10], &[0x31, 0, 0xbf, 0x10]);
            assert_eq!(r[89], xor(&r[3..89]));
        }
        assert!(count >= 247);
    }
    #[test]
    fn expired_busy_reply_stops_both_retransmission_and_extra_reads() {
        for resend in [false, true] {
            let mut cfg = config();
            let Radio::Directory(d) = cfg.radio.as_deref_mut().unwrap() else {
                panic!()
            };
            d.resend_busy = resend;
            d.attempts = 4;
            let q = Queries::load((0x1532, 0xa6), &cfg).unwrap();
            crate::hid::traffic::test_expiry(|expire| {
                let mut calls = 0;
                let result = q.exchange_with(
                    &q.level,
                    Some(0x9f),
                    |send, _, reply| {
                        calls += 1;
                        reply.copy_from_slice(send.unwrap());
                        reply[1] = 1;
                        expire();
                        Some(reply.len())
                    },
                    |_| Some(()),
                );
                assert!(result.is_none());
                assert_eq!(calls, 1);
            });
        }
    }

    #[test]
    fn short_replies_use_the_invalid_policy_after_send_or_busy() {
        for busy_first in [false, true] {
            for resend in [false, true] {
                let mut cfg = config();
                let Radio::Directory(d) = cfg.radio.as_deref_mut().unwrap() else {
                    panic!()
                };
                d.resend_busy = !resend;
                d.resend_invalid = resend;
                d.attempts = 3;
                let q = Queries::load((0x1532, 0xa6), &cfg).unwrap();
                let mut sent = vec![];
                let result = q.exchange_with(
                    &q.level,
                    Some(0x9f),
                    |cmd, _, r| {
                        sent.push(cmd.is_some());
                        if busy_first && sent.len() == 1 {
                            r.copy_from_slice(cmd.unwrap());
                            r[1] = 1;
                            return Some(r.len());
                        }
                        Some(r.len() - 1)
                    },
                    |_| Some(()),
                );
                assert!(result.is_none());
                assert_eq!(
                    sent,
                    [true, if busy_first { !resend } else { resend }, resend]
                );
            }
        }
    }
    #[test]
    fn busy_retry_waits_without_sending_and_rejects_foreign_frames() {
        let mut cfg = config();
        for (resend, attempts, expected) in [
            (false, 4, vec![true, false, true]),
            (true, 4, vec![true, true, true]),
            (false, 2, vec![true, false]),
        ] {
            let Radio::Directory(d) = cfg.radio.as_deref_mut().unwrap() else {
                panic!()
            };
            d.resend_busy = resend;
            d.attempts = attempts;
            d.delay_ms = 24;
            let q = Queries::load((0x1532, 0xa6), &cfg).unwrap();
            let mut sends = vec![];
            let mut req = vec![];
            let result = q.exchange_with(
                &q.level,
                Some(0x9f),
                |send, delay, r| {
                    sends.push(send.is_some());
                    if let Some(cmd) = send {
                        req = cmd.to_vec()
                    }
                    assert_eq!(delay, 24);
                    assert_eq!(req[2], 0x9f);
                    r.copy_from_slice(&req);
                    r[1] = if sends.len() == 1 { 1 } else { 2 };
                    r[10] = 81;
                    if sends.len() == 2 {
                        r[2] = 0xee;
                    }
                    r[89] = xor(&r[3..89]);
                    Some(r.len())
                },
                |r| {
                    if let Reply::Data(_, v) = r {
                        Some(v)
                    } else {
                        None
                    }
                },
            );
            assert_eq!(sends, expected);
            assert_eq!(result, (attempts >= 3).then_some(81));
        }
    }
    #[test]
    fn exact_model_id_list() {
        let cfg = config();
        let q = Queries::load((0x1532, 0xa6), &cfg).unwrap();
        let slots = q.policy.slots(&[2, 1, 0, 0xa8, 0, 2, 0x5c]).unwrap();
        assert_eq!(
            slots
                .into_iter()
                .map(|(s, id, on)| (s.transaction, id, on))
                .collect::<Vec<_>>(),
            [(31, 0xa8, true), (159, 0x25c, false)]
        );
        for r in [
            [2, 1, 0, 0xa8, 0, 0, 0],
            [2, 1, 0, 0xa8, 1, 0, 0xa8],
            [2, 1, 0, 1, 3, 2, 0],
        ] {
            assert!(q.policy.slots(&r).is_none())
        }
        assert_eq!(engine::BASE.configs["1532:0296"].transactions, [0x9f]);
        assert_eq!(engine::BASE.configs["1532:025A"].transactions, [0x3f]);
        for pid in [0xa6, 0x550, 0x555] {
            assert!(super::super::matched(0x1532, pid))
        }
        assert!(!super::super::matched(0x1532, 0xffff));
    }
    #[test]
    fn feature_replies_must_match_query_and_checksum() {
        let cfg = config();
        let q = Queries::load((0x1532, 0xa6), &cfg).unwrap();
        let req = q.policy.request(&q.level, Some(0x1f)).unwrap();
        assert_eq!(req[89], 0x85);
        let mut r = req.clone();
        r[1] = 1;
        assert!(matches!(
            q.policy.response(&q.level, &req, &r),
            Some(Reply::Busy)
        ));
        r[1] = 2;
        r[10] = 128;
        assert!(q.policy.response(&q.level, &req, &r).is_none());
        r[89] = 0x05;
        assert!(matches!(
            q.policy.response(&q.level, &req, &r),
            Some(Reply::Data(_, 128))
        ));
        r[2] = 0xff;
        assert!(q.policy.response(&q.level, &req, &r).is_none());
        r[2] = 0x1f;
        r[1] = 4;
        assert!(matches!(
            q.policy.response(&q.level, &req, &r),
            Some(Reply::Offline)
        ));
    }
    #[test]
    fn paired_and_direct_devices_use_identical_personal_scale_and_charge_code() {
        let mut cfg = config();
        for (max, code, percent, charging) in [(255, 1, 31, false), (100, 7, 80, true)] {
            cfg.raw_max = Some(max);
            cfg.charging_value = Some(code);
            let q = Queries::load((0x1532, 0xa6), &cfg).unwrap();
            let p = q.policy;
            for out in [
                p.device(0xa6, &p.kind, p.name.clone(), &p.via),
                p.device(
                    0xa8,
                    &p.slots[0].kind,
                    p.slots[0].name.clone(),
                    &p.child_via,
                ),
            ] {
                let v = q
                    .battery(out.clone(), true, |w| {
                        Some(Reading::Value(if w == &q.level { 80 } else { 7 }))
                    })
                    .unwrap();
                assert_eq!((v.percent, v.charging), (percent, charging));
                assert!(
                    !q.battery(out.clone(), false, |_| panic!("inactive target queried"))
                        .unwrap()
                        .connected
                );
                assert!(
                    !q.battery(out, true, |_| Some(Reading::Offline))
                        .unwrap()
                        .connected
                );
            }
        }
    }
    #[test]
    fn directory_offsets_and_dynamic_checksum_are_local() {
        let mut cfg = config();
        let Radio::Directory(d) = cfg.radio.as_deref_mut().unwrap() else {
            panic!()
        };
        d.slots[0].pid = [3, 2];
        d.slots[0].transaction = 43;
        d.transaction_offset = 11;
        d.echo.push([11, 12]);
        assert!(cfg.compatible(&config()));
        let q = Queries::load((0x1532, 0xa6), &cfg).unwrap();
        let (slot, id, on) = q.policy.slots(&[2, 1, 0xa8, 0, 0, 2, 0x5c]).unwrap()[0];
        assert_eq!((id, on), (0xa8, true));
        let req = q.policy.request(&q.level, Some(slot.transaction)).unwrap();
        assert_eq!(req[11], 43);
        assert_eq!(req[89], xor(&req[3..89]));
    }
}
