//! Multi-part status reports and conditional identification sequences.
mod ajazz;
#[cfg(test)]
use super::Reading;
use super::{
    Device, HidApi, HidDevice, engine, lengths,
    mice::{self, Layout, Tests, matches_bytes, valid_tests},
    product,
    special::feature,
};
use crate::hid::traffic::MonitorIo as _;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Mutex, mpsc::Sender},
    thread,
    time::Duration,
};
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    engine::snapshot()
        .shared
        .contains_key(&engine::key((vid, pid)))
        || super::flow::adapter(vid, pid, "Shared")
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Slots {
    pub report: String,
    layout: Layout,
    waits: Vec<u16>,
    delay_ms: u16,
    nonzero: [usize; 2],
    key: String,
    parts: Vec<Part>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Part {
    kind: String,
    frame: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    or_empty: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    probe: Option<Probe>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Probe {
    min_size: usize,
    tries: u8,
    when: Tests,
    wait_ms: u16,
    delay_ms: u16,
    attempts: u8,
    status: Vec<u8>,
    require: Tests,
    steps: Vec<Step>,
    result: Vec<u8>,
    accept: Tests,
    offset: usize,
    width: usize,
    little_endian: bool,
    ignore: Vec<u32>,
    names: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Step {
    request: Vec<u8>,
    ready: Tests,
}
impl Slots {
    pub(super) fn compatible(&self, base: &Self) -> bool {
        self.report == base.report
            && self.layout == base.layout
            && self.parts.iter().all(|a| {
                base.parts.iter().any(|b| {
                    a.frame == b.frame
                        && match (&a.probe, &b.probe) {
                            (None, _) => true,
                            (Some(_), None) => false,
                            (Some(p), Some(q)) => {
                                p.min_size >= q.min_size
                                    && p.steps.len() == q.steps.len()
                                    && p.steps
                                        .iter()
                                        .zip(&q.steps)
                                        .all(|(x, y)| x.request.len() == y.request.len())
                                    && p.result.len() == q.result.len()
                                    && p.status.len() == q.status.len()
                            }
                        }
                })
            })
    }
    pub(super) fn valid(&self) -> bool {
        self.layout.valid()
            && self.nonzero[0] < self.nonzero[1]
            && self.nonzero[1] <= 1024
            && (1..=8).contains(&self.parts.len())
            && (1..=5).contains(&self.waits.len())
            && self.waits.iter().all(|w| *w <= 1000)
            && self.delay_ms <= 1000
            && self.parts.iter().all(|p| {
                p.frame < 16 && !p.kind.is_empty() && p.probe.as_ref().is_none_or(|x| x.valid())
            })
    }
    fn read(&self, d: &HidDevice, len: usize, req: &[u8]) -> Option<Vec<u8>> {
        let [start, end] = self.nonzero;
        for &wait in &self.waits {
            if wait > 0 {
                thread::sleep(Duration::from_millis(wait.into()))
            }
            if let Some(r) = feature(d, len, req, self.delay_ms.into())
                && r.get(start..end).is_some_and(|s| s.iter().any(|b| *b != 0))
            {
                return Some(r);
            }
        }
        None
    }
}
impl Probe {
    fn valid(&self) -> bool {
        (1..=1024).contains(&self.min_size)
            && (1..=8).contains(&self.tries)
            && (1..=8).contains(&self.attempts)
            && (1..=4).contains(&self.steps.len())
            && self.wait_ms <= 500
            && self.delay_ms <= 500
            && (u32::from(self.wait_ms) + u32::from(self.delay_ms))
                * u32::from(self.attempts)
                * self.steps.len() as u32
                <= 5000
            && self.offset <= 1024
            && (1..=4).contains(&self.width)
            && [&self.when, &self.require, &self.accept]
                .iter()
                .all(|t| !t.is_empty() && valid_tests(t))
            && [&self.status, &self.result]
                .iter()
                .all(|q| (1..=self.min_size).contains(&q.len()))
            && self.steps.iter().all(|s| {
                !s.ready.is_empty()
                    && valid_tests(&s.ready)
                    && (1..=self.min_size).contains(&s.request.len())
            })
            && self.names.len() <= 512
            && self.names.iter().all(|(k, v)| {
                k.parse::<u32>().is_ok_and(|n| n.to_string() == *k)
                    && !v.trim().is_empty()
                    && v.len() <= 128
                    && !v.chars().any(char::is_control)
            })
    }
    fn decode(&self, r: &[u8]) -> Option<u32> {
        if !matches_bytes(r, &self.accept) {
            return None;
        }
        let mut data = [0; 4];
        let bytes = r.get(self.offset..self.offset.checked_add(self.width)?)?;
        data.get_mut(..self.width)?.copy_from_slice(bytes);
        if !self.little_endian {
            data.get_mut(..self.width)?.reverse()
        }
        let n = u32::from_le_bytes(data);
        (!self.ignore.contains(&n)).then_some(n)
    }
    fn run(&self, d: &HidDevice, len: usize, r: &[u8]) -> Option<u32> {
        if len < self.min_size || len > 1024 || !matches_bytes(r, &self.when) {
            return None;
        }
        for step in &self.steps {
            super::traffic::check_deadline()?;
            let mut data = vec![0; len];
            data.get_mut(..step.request.len())?
                .copy_from_slice(&step.request);
            d.monitor_set(&data).ok()?;
            let mut ready = false;
            for _ in 0..self.attempts {
                super::traffic::wait_for_retry(self.wait_ms.into())?;
                let reply = feature(d, len, &self.status, self.delay_ms.into())?;
                if !matches_bytes(&reply, &self.require) {
                    return None;
                }
                if matches_bytes(&reply, &step.ready) {
                    ready = true;
                    break;
                }
            }
            if !ready {
                return None;
            }
        }
        super::traffic::check_deadline()?;
        self.decode(&feature(d, len, &self.result, self.delay_ms.into())?)
    }
}
impl Part {
    fn display(&self, raw: &str, model: Option<u32>, asked: bool) -> String {
        let kind = &self.kind;
        if let Some(id) = model
            && let Some(name) = self
                .probe
                .as_ref()
                .and_then(|p| p.names.get(&id.to_string()))
        {
            return name.clone();
        }
        let brand = raw
            .split_whitespace()
            .filter(|word| {
                !matches!(
                    word.to_ascii_lowercase().as_str(),
                    "2.4g"
                        | "2.4ghz"
                        | "8k"
                        | "4k"
                        | "2k"
                        | "1k"
                        | "receiver"
                        | "wireless"
                        | "dongle"
                        | "usb"
                        | "keyboard"
                        | "mouse"
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        let lower = raw.to_ascii_lowercase();

        if let Some(name) = &self.name
            && (self
                .contains
                .as_ref()
                .is_none_or(|s| lower.contains(&s.to_ascii_lowercase()))
                || self.or_empty == Some(true) && brand.is_empty())
        {
            return name.clone();
        }
        if !raw.is_empty()
            && !["receiver", "dongle", "2.4g"]
                .iter()
                .any(|s| lower.contains(s))
        {
            raw.into()
        } else if brand.is_empty() || asked {
            format!("Wireless {kind}")
        } else {
            format!("{brand} wireless {kind}")
        }
    }
}
pub(super) fn poll_slots(api: &HidApi, tx: &Sender<Device>) {
    ajazz::poll(api, tx);
    type Cache = BTreeMap<(u64, String), (Option<u32>, u8)>;
    static PREVIOUS: Mutex<Cache> = Mutex::new(BTreeMap::new());
    let revision = super::custom::native::revision();
    let mut seen = BTreeMap::new();
    let snapshot = engine::snapshot();
    for c in super::poll_targets(api) {
        let id = (c.vendor_id(), c.product_id());
        let key = engine::key(id);
        if !snapshot
            .configs
            .get(&key)
            .is_some_and(|cfg| cfg.wireless.as_ref().is_some_and(|w| w.slots.is_some()))
            || super::blocked(c)
            || super::custom::blocks_auxiliary(id)
        {
            continue;
        }
        let Some(s) = engine::config(&key).wireless.and_then(|w| w.slots) else {
            continue;
        };
        let Some(sz) = lengths(c) else { continue };
        if !s.layout.accepts_info(c, sz) {
            continue;
        }
        let len = usize::from(sz.2);
        let Some(w) = engine::report_by_id(&key, &s.report) else {
            continue;
        };
        // All parts arrive in a single indivisible frame. As long as a
        // sibling needs it, keep the shared read and omit optional probes
        // for paused parts. Do not bind the receiver to the first reply.
        let path = super::opaque(c.path().to_bytes());
        let policy = super::custom::policy_for_id(&key).unwrap_or_default();
        let keys: Vec<_> = s
            .parts
            .iter()
            .map(|part| format!("{}:{key}:{}:{path}", s.key, part.kind))
            .collect();
        let chosen = super::traffic::shared_key(id, &keys, policy);
        let Some(chosen) = chosen else { continue };
        let _batch = super::traffic::known(id, chosen, policy);
        if !super::traffic::reserve() {
            continue;
        }
        let Ok(d) = crate::hid::access::open(c, api) else {
            continue;
        };
        let Some(r) = s.read(&d, len, &w.request) else {
            for slot in 0..s.parts.len() {
                super::meter::result(c, slot as u8, None);
            }
            continue;
        };
        for (slot, part) in s.parts.iter().enumerate() {
            let Some(level) = w.frames.get(part.frame).and_then(|f| f.decode(&r)) else {
                continue;
            };
            let kind = &part.kind;
            let device_key = format!("{}:{key}:{kind}:{path}", s.key);
            let (mut model, mut tries) = (None, 0);
            if let Some(probe) = &part.probe
                && !super::traffic::is_passive(&device_key, policy)
            {
                let cache_key = (revision, device_key.clone());
                if let Ok(cache) = PREVIOUS.lock() {
                    (model, tries) = cache.get(&cache_key).copied().unwrap_or_default()
                }
                if model.is_none()
                    && super::traffic::due(id, &device_key)
                    && tries < probe.tries
                    && len >= probe.min_size
                    && matches_bytes(&r, &probe.when)
                {
                    model = probe.run(&d, len, &r);
                    tries += 1;
                }
                seen.insert(cache_key, (model, tries));
            }
            let name = part.display(&product(c, ""), model, tries > 0);
            let d = level.device(device_key, &name, kind, false).with_hid(c);
            super::meter::result(c, slot as u8, Some(&d));
            if tx.send(d).is_err() {
                return;
            }
        }
    }
    if let Ok(mut cache) = PREVIOUS.lock() {
        if super::traffic::focused() {
            cache.extend(seen);
        } else {
            *cache = seen;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn slot_name(v: u16, p: u16, kind: &str, raw: &str, model: Option<u32>, asked: bool) -> String {
        let slots = engine::config(&engine::key((v, p)))
            .wireless
            .unwrap()
            .slots
            .unwrap();
        slots
            .parts
            .iter()
            .find(|p| p.kind == kind)
            .unwrap()
            .display(raw, model, asked)
    }
    fn decode_slots(r: &[u8]) -> [Option<Reading>; 2] {
        let w = engine::report((0x3151, 0x5007), "Slots");
        [0, 1].map(|i| w.frames[i].decode(r))
    }
    fn mouse_route(name: &str) -> Option<mice::Route> {
        engine::config("A8A5:2255")
            .wireless
            .unwrap()
            .routes
            .into_iter()
            .find(|r| r.kind == "mouse" && r.names.as_ref().is_some_and(|n| n.accepts(name)))
    }
    #[test]
    fn probe_replays_model_offsets_and_guard() {
        let mut probe = engine::config("3151:5007")
            .wireless
            .unwrap()
            .slots
            .unwrap()
            .parts
            .remove(1)
            .probe
            .unwrap();
        assert!(matches_bytes(&[0, 0, 0, 73, 1, 0], &probe.when));
        assert!(!matches_bytes(&[0, 0, 0, 73, 1, 1], &probe.when));
        assert_eq!(probe.decode(&[0, 143, 7, 0, 0, 0, 0]), Some(7));
        probe.offset = 3;
        assert_eq!(probe.decode(&[0, 143, 7, 0, 0, 0, 0]), None);
    }
    #[test]
    fn shared_id_routes_known_products_and_replays_extended_reports() {
        let route = mouse_route("  MCHOSE G7 ").unwrap();
        assert_eq!(route.report, "Extended");
        assert_eq!(mouse_route("AJ139").unwrap().report, "Standard");
        for name in ["VGN N87", "MCHOSE G75", "USB Receiver", ""] {
            assert!(mouse_route(name).is_none());
        }
        let wire = engine::report_by_id("A8A5:2255", &route.report).unwrap();
        assert_eq!(wire.collection, (0xff01, 0x0010));
        assert!(route.accepts(2, wire.collection, (65, 65, 0)));
        assert!(!route.accepts(1, wire.collection, (65, 65, 0)));

        // wadezyj, issue #4. Only the request has a known zero-padded tail.
        // The two replies are the captured prefixes, with no invented bytes.
        let mut frames = include_str!("../../tests/fixtures/mchose-g7.hex")
            .lines()
            .map(|line| {
                line.split_ascii_whitespace()
                    .map(|byte| u8::from_str_radix(byte, 16).unwrap())
                    .collect::<Vec<_>>()
            });
        let mut request = frames.next().unwrap();
        request.resize(65, 0);
        assert_eq!(wire.request, request);
        let decode = |frame: &[u8]| route.decode(&wire, frame, false);
        for pct in [83, 84] {
            let mut r = frames.next().unwrap();
            for frame in [&r[..], &r[1..]] {
                let level = decode(frame).unwrap();
                assert_eq!((level.percent, level.charging), (i32::from(pct), false));
            }
            assert!(decode(&r[..10]).is_none());
            r[9] = 101;
            assert!(decode(&r).is_none());
            r[9] = pct;
            r[5] = 11;
            assert!(decode(&r).is_none());
        }
        assert!(frames.next().is_none());
    }
    #[test]
    fn every_declared_shared_route_is_indexed_once() {
        #[derive(Deserialize)]
        struct Row {
            id: Option<String>,
            product: Option<String>,
            shared: Option<String>,
        }
        #[derive(Deserialize)]
        struct Document {
            rules: Vec<Row>,
        }
        let doc: Document = serde_json::from_slice(crate::library_files::bundled()).unwrap();
        let mut expected = BTreeMap::new();
        for row in doc.rules {
            if let Some(group) = row.shared {
                let key = row.id.or(row.product).unwrap();
                assert!(expected.insert(key, group).is_none());
            }
        }
        // Retain regression floors, but additions never need a code edit.
        assert!(expected.len() >= 245);
        assert!(expected.values().filter(|g| *g == "Rongyuan").count() >= 88);
        assert_eq!(engine::BASE.shared, expected);
    }

    #[test]
    fn rongyuan_dual_slot_without_ghosts() {
        assert_eq!(
            slot_name(0x3151, 0x5007, "mouse", "AJAZZ 2.4G 8K", Some(1755), true),
            "AJAZZ AJ159 APEX"
        );
        assert_eq!(
            slot_name(0x3151, 0x402D, "mouse", "AJAZZ 2.4G 8K", None, false),
            "AJAZZ wireless mouse"
        );
        assert_eq!(
            slot_name(0x3151, 0x5007, "mouse", "AJAZZ 2.4G 8K", Some(7), true),
            "Wireless mouse"
        );
        assert_eq!(
            slot_name(0x3151, 0x5038, "keyboard", "2.4G 8K", None, false),
            "MonsGeek keyboard"
        );
        let snapshot = super::super::engine::snapshot();
        for pid in [
            0x12af, 0x1325, 0x1326, 0x135a, 0x1372, 0x1376, 0x137e, 0x1385,
        ] {
            let key = format!("373B:{pid:04X}");
            assert_eq!(snapshot.shared[&key], "BitMouse");
        }
        for id in ["374A:A281", "374A:A334"] {
            assert_eq!(snapshot.shared[id], "Rongyuan");
            let slots = engine::report_by_id(id, "Slots").unwrap();
            assert_eq!(slots.collection, (0xffff, 2));
            assert_eq!(slots.request, [0, 0xf7]);
            let frame = [0, 0xf7, 48, 75, 0, 1, 1];
            assert_eq!(slots.frames[0].decode(&frame), Reading::new(48, false));
            assert!(slots.frames[1].decode(&frame).is_none());
        }
        assert_eq!(
            decode_slots(&[0, 0xF7, 44, 66, 0, 0, 1]),
            [Reading::new(44, false), Reading::new(66, false)]
        );
        assert_eq!(decode_slots(&[0, 0xF7, 44, 66, 1, 1, 1]), [None, None]);
    }
}
