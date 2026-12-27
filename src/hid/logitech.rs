//! Indexed command sessions. A physical receiver can expose several
//! endpoints and relay replies through any one of them.
use super::{
    Device, DeviceInfo, HidApi, HidDevice, engine, lengths, opaque, product,
    vendor::{Radio, text},
};
use crate::hid::traffic::MonitorIo as _;
use hidapi::BusType;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Mutex, mpsc::Sender},
    time::{Duration, Instant},
};
type Product = (u16, u16);

fn master_4(name: &str) -> bool {
    matches!(
        name.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase()
            .as_str(),
        "mx master 4" | "logitech mx master 4"
    )
}

/// Only the complete device-reported name opts a slot into this policy.
/// Index zero is an explicit unsupported feature. A failed exchange never
/// permits a fallback to coarse bars, a voltage estimate or another slot.
fn master_4_battery(
    device: &mut Device,
    mut feature: impl FnMut([u8; 2]) -> Option<u8>,
    mut call: impl FnMut(u8, u8) -> Option<Vec<u8>>,
) -> Option<()> {
    let unified = feature([0x10, 4])?;
    let (data, last_charge_state) = if unified != 0 {
        if *call(unified, 0)?.get(1)? & 2 == 0 {
            return None;
        }
        (call(unified, 1)?, 3)
    } else {
        let legacy = feature([0x10, 0]).filter(|&i| i != 0)?;
        (call(legacy, 0)?, 4)
    };
    let [level @ 0..=100, _, state, ..] = data.as_slice() else {
        return None;
    };
    device.percent = i32::from(*level);
    device.full_signal = true;
    device.full = *state == 3;
    device.charging = !device.full && (1..=last_charge_state).contains(state);
    Some(())
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Endpoint {
    report: u8,
    length: u16,
    usages: Vec<[u16; 2]>,
    exclude: Vec<u8>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Indexed {
    key: String,
    endpoints: Vec<Endpoint>,
    read_ms: u16,
    min_reply: u8,
    // Offsets of slot, index, function and payload, following the report ID.
    header: [u8; 4],
    errors: Vec<u8>,
    error_fields: [u8; 3],
    direct: u8,
    slots: Vec<u8>,
    fixed_slots: bool,
    retry_ping: bool,
    receiver_name: String,
    receiver_range: [u16; 2],
    assume_direct: bool,
    ping: Vec<u8>,
    direct_ms: u16,
    ping_ms: u16,
    version_offset: u8,
    min_version: u8,
    register_error: u8,
    lookup: [u8; 2],
    index_offset: u8,
    index_range: [u8; 2],
    function_shift: u8,
    function_flags: u8,
    call_ms: u16,
    unit_feature: [u8; 2],
    unit_function: u8,
    unit_bytes: [u8; 2],
    unit_key: String,
    info_feature: [u8; 2],
    kind_function: u8,
    kind_offset: u8,
    kinds: Vec<(u8, String)>,
    name_length_function: u8,
    name_length_offset: u8,
    name_chunk_function: u8,
    max_name: u8,
    prefix: String,
    receiver_device: String,
    kind: String,
    page_kinds: Vec<(u16, String)>,
    wired_grace_sec: u32,
    wireless_grace_sec: u32,
    discovery_retry_sec: u16,
    millivolts: [i32; 2],
    calibrated_prefix: Vec<u8>,
    curve: Vec<[i32; 2]>,
    calibrated_curve: Vec<[i32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) event: Option<super::events::Notification>,
}
#[derive(Debug, PartialEq)]
enum Reply {
    Data(Vec<u8>),
    Error(u8),
}

impl Indexed {
    // Share the exact collection and length checks with offline intake.
    // Query Windows for lengths only after a matching vendor collection.
    pub(super) fn channel(
        &self,
        usage: [u16; 2],
        sizes: impl FnOnce() -> Option<(u16, u16, u16)>,
    ) -> Option<usize> {
        let i = self
            .endpoints
            .iter()
            .position(|e| e.usages.contains(&usage))?;
        let expected = self.endpoints[i].length;
        let (input, output, _) = sizes()?;
        (output == expected && input >= expected).then_some(i)
    }

    pub(super) fn receiver_id(&self, pid: u16) -> bool {
        (self.receiver_range[0]..=self.receiver_range[1]).contains(&pid)
    }

    pub(super) fn valid(&self) -> bool {
        let [slot, index, op, start] = self.header;
        let curve = |c: &[[i32; 2]]| {
            (2..=128).contains(&c.len())
                && c.iter()
                    .all(|&[v, p]| (0..=20000).contains(&v) && (0..=100).contains(&p))
                && c.windows(2)
                    .all(|w| w[0][0] > w[1][0] && w[0][1] >= w[1][1])
        };
        (1..=8).contains(&self.endpoints.len())
            && self.endpoints.iter().all(|e| {
                (u16::from(self.min_reply)..=1024).contains(&e.length)
                    && (1..=16).contains(&e.usages.len())
                    && e.usages.iter().all(|u| u[0] >= 0xff00)
                    && e.exclude.len() <= 32
                    && usize::from(start) + self.ping.len().saturating_sub(2).max(self.lookup.len())
                        <= usize::from(e.length)
            })
            && [slot, index, op].iter().all(|&v| v > 0 && v < start)
            && slot != index
            && index != op
            && op != slot
            && start < self.min_reply
            && self.error_fields.iter().all(|&v| v < self.min_reply)
            && self.errors.len() <= 16
            && (1..=16).contains(&self.slots.len())
            && (2..=64).contains(&self.ping.len())
            && [self.read_ms, self.direct_ms, self.ping_ms, self.call_ms]
                .iter()
                .all(|t| (1..=5000).contains(t))
            && self.index_range[0] <= self.index_range[1]
            && self.receiver_range[0] <= self.receiver_range[1]
            && self.function_shift < 8
            && self.unit_bytes[0] < self.unit_bytes[1]
            && [
                self.unit_function,
                self.kind_function,
                self.name_length_function,
                self.name_chunk_function,
            ]
            .iter()
            .all(|&f| self.operation(f).is_some())
            && self.endpoints.iter().any(|e| {
                let room = e.length.saturating_sub(u16::from(start));
                room >= u16::from(self.unit_bytes[1])
                    && [
                        self.index_offset,
                        self.kind_offset,
                        self.name_length_offset,
                        self.version_offset,
                    ]
                    .iter()
                    .all(|&i| u16::from(i) < room)
            })
            && (1..=128).contains(&self.max_name)
            && [
                &self.key,
                &self.prefix,
                &self.receiver_name,
                &self.receiver_device,
                &self.kind,
                &self.unit_key,
            ]
            .into_iter()
            .all(|s| text(s))
            && self.kinds.len() <= 256
            && self.kinds.iter().all(|(_, s)| text(s))
            && self.page_kinds.len() <= 64
            && self.page_kinds.iter().all(|(_, s)| text(s))
            && self.wired_grace_sec <= 86400
            && self.wireless_grace_sec <= 86400
            && (1..=3600).contains(&self.discovery_retry_sec)
            && self.millivolts[0] > 0
            && self.millivolts[0] < self.millivolts[1]
            && self.millivolts[1] <= 20000
            && self.calibrated_prefix.len() <= 32
            && curve(&self.curve)
            && curve(&self.calibrated_curve)
            && self.event.as_ref().is_none_or(|e| e.valid())
    }
    pub(super) fn compatible(&self, b: &Self) -> bool {
        self.endpoints.len() == b.endpoints.len()
            && self.endpoints.iter().zip(&b.endpoints).all(|(e, base)| {
                e.report == base.report && e.length == base.length && e.usages == base.usages
            })
            && self
                .event
                .as_ref()
                .is_none_or(|e| b.event.as_ref().is_some_and(|v| e.compatible(v)))
    }
    fn parse(&self, r: &[u8], slot: u8, feature: u8, op: u8) -> Option<Reply> {
        let [s, i, o, p] = self.header.map(usize::from);
        let [fi, fo, err] = self.error_fields.map(usize::from);
        if r.len() < usize::from(self.min_reply)
            || !self.endpoints.iter().any(|e| e.report == r[0])
            || r[s] != slot
        {
            return None;
        }
        if r[i] == feature && r[o] == op {
            Some(Reply::Data(r[p..].to_vec()))
        } else if self.errors.contains(&r[i]) && r[fi] == feature && r[fo] == op {
            Some(Reply::Error(r[err]))
        } else {
            None
        }
    }
    fn encode(
        &self,
        endpoint: &Endpoint,
        slot: u8,
        feature: u8,
        op: u8,
        params: &[u8],
    ) -> Option<Vec<u8>> {
        let mut req = vec![0; endpoint.length.into()];
        let [s, i, o, p] = self.header.map(usize::from);
        req[0] = endpoint.report;
        req[s] = slot;
        req[i] = feature;
        req[o] = op;
        req.get_mut(p..p + params.len())?.copy_from_slice(params);
        Some(req)
    }
    fn operation(&self, function: u8) -> Option<u8> {
        let shifted = u16::from(function).checked_shl(self.function_shift.into())?;
        Some(u8::try_from(shifted).ok()? | self.function_flags)
    }
    fn supports_calls(&self, reply: Option<&Reply>) -> bool {
        matches!(reply,Some(Reply::Data(p)) if p.get(self.version_offset as usize).is_some_and(|&v|v>=self.min_version))
    }
    fn needs_route_probe(&self, bt: bool, receiver: bool) -> bool {
        !bt && !receiver && !self.fixed_slots && !self.assume_direct
    }
    fn slots(&self, bt: bool, receiver: bool, ping: Option<&Reply>) -> &[u8] {
        if self.fixed_slots {
            return &self.slots;
        }
        if bt || !receiver && (self.assume_direct || self.supports_calls(ping)) {
            std::slice::from_ref(&self.direct)
        } else {
            &self.slots
        }
    }
    fn voltage_percent(&self, mv: i32, calibrated: Option<Product>) -> i32 {
        if let Some(pair) = calibrated
            && let Some(p) = crate::battery::calibration::lookup(Some(pair)).voltage(mv)
        {
            return p;
        }
        let curve = if calibrated.is_some() {
            &self.calibrated_curve
        } else {
            &self.curve
        };
        if mv >= curve[0][0] {
            return curve[0][1];
        }
        for pair in curve.windows(2) {
            let [hi, high_pct] = pair[0];
            let [lo, low_pct] = pair[1];
            if mv >= lo {
                let span = hi - lo;
                return low_pct + ((mv - lo) * (high_pct - low_pct) + span / 2) / span;
            }
        }
        curve.last().unwrap()[1]
    }
    fn read_plans(
        &self,
        pair: Product,
        register: bool,
        plans: &[super::flow::Flow],
        device: &mut Device,
        mut send: impl FnMut(&[u8], u64) -> Option<Vec<u8>>,
    ) -> Option<()> {
        for plan in plans {
            let mut calibrated = false;
            let Some(mut v) = plan.call(register, |q, ms| {
                calibrated = q.starts_with(&self.calibrated_prefix);
                send(q, ms)
            }) else {
                continue;
            };
            if v.millivolts != 0 || v.percent == 0 && plan.voltage_field() {
                let mv = v.millivolts;
                if !(self.millivolts[0]..=self.millivolts[1]).contains(&mv) {
                    continue;
                }
                v.voltage_only = true;
                v.percent = self.voltage_percent(mv, calibrated.then_some(pair));
                v.detail = format!("Estimated from {mv} mV");
            }
            v.key.clone_from(&device.key);
            v.name.clone_from(&device.name);
            v.kind.clone_from(&device.kind);
            v.via.clone_from(&device.via);
            v.grace_sec = device.grace_sec;
            *device = v;
            return Some(());
        }
        None
    }
}

pub(super) fn indexed(cfg: &engine::Config) -> Option<&Indexed> {
    if let Radio::Indexed(p) = cfg.radio.as_deref()? {
        Some(p)
    } else {
        None
    }
}
pub(super) fn known(vid: u16, pid: u16) -> bool {
    engine::snapshot()
        .configs
        .get(&engine::key((vid, pid)))
        .and_then(indexed)
        .is_some()
}
fn select(c: &DeviceInfo) -> Option<(String, bool)> {
    let pair = (c.vendor_id(), c.product_id());
    let lib = engine::snapshot();
    let id = engine::key(pair);
    if lib.configs.get(&id).and_then(indexed).is_some() {
        return (!super::blocked(c)).then_some((id, false));
    }
    // A wildcard can never override an exact binding or opt a user into a probe.
    if !super::access::permitted(c) || matches!(pair.1, 0 | 65535) {
        return None;
    }
    let family = format!("{:04X}:*", pair.0);
    indexed(lib.configs.get(&family)?)?;
    (!super::blocked(c) && !super::matched(pair.0, pair.1)).then_some((family, true))
}
fn physical_key(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let mut parts = lower.split('#').skip(1);
    let hardware = parts.next().unwrap_or(&lower);
    let device = parts.next().unwrap_or("");
    let model = hardware.split("&col").next().unwrap_or(hardware);
    let index = device.rsplit_once('&').map_or(device, |(prefix, _)| prefix);
    opaque(format!("{model}#{index}").as_bytes())
}

struct Session<'a> {
    policy: &'a Indexed,
    endpoints: Vec<(&'a Endpoint, HidDevice)>,
}
impl Session<'_> {
    fn request(
        &self,
        slot: u8,
        feature: u8,
        op: u8,
        params: &[u8],
        timeout_ms: u64,
    ) -> Option<Reply> {
        super::traffic::check_deadline()?;
        let (endpoint, target) = self
            .endpoints
            .iter()
            .find(|(e, _)| !e.exclude.contains(&feature))?;
        let req = self.policy.encode(endpoint, slot, feature, op, params)?;
        target.monitor_write(&req).ok()?;
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        // A short collection can relay a reply from a longer collection.
        let longest = usize::from(self.policy.endpoints.iter().map(|e| e.length).max()?);
        let mut report = [0u8; 1024];
        while Instant::now() < deadline {
            for (_, device) in &self.endpoints {
                let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                    super::access::abnormal();
                    return None;
                };
                let left = remaining.as_millis().max(1);
                let wait = left.min(u128::from(self.policy.read_ms)) as i32;
                let size = device.read_timeout(&mut report[..longest], wait).ok()?;
                if let Some(reply) = self.policy.parse(&report[..size], slot, feature, op) {
                    return Some(reply);
                }
            }
        }
        super::access::abnormal();
        None
    }
    fn ping(&self, slot: u8) -> Option<Reply> {
        let p = self.policy;
        let ms = if slot == p.direct {
            p.direct_ms
        } else {
            p.ping_ms
        };
        self.request(slot, p.ping[0], p.ping[1], &p.ping[2..], ms.into())
    }
    fn data(&self, slot: u8, feature: u8, op: u8, params: &[u8], ms: u64) -> Option<Vec<u8>> {
        match self.request(slot, feature, op, params, ms)? {
            Reply::Data(v) => Some(v),
            Reply::Error(_) => None,
        }
    }
    fn call(&self, slot: u8, feature: u8, function: u8, params: &[u8]) -> Option<Vec<u8>> {
        self.data(
            slot,
            feature,
            self.policy.operation(function)?,
            params,
            self.policy.call_ms.into(),
        )
    }
    fn feature_index(&self, slot: u8, id: [u8; 2]) -> Option<u8> {
        let p = self.policy;
        let [feature, op] = p.lookup;
        let idx = *self
            .data(slot, feature, op, &id, p.call_ms.into())?
            .get(p.index_offset as usize)?;
        (idx == 0 || (p.index_range[0]..=p.index_range[1]).contains(&idx)).then_some(idx)
    }
    fn lookup(&self, slot: u8, id: [u8; 2]) -> Option<u8> {
        self.feature_index(slot, id).filter(|&v| v != 0)
    }
    fn battery(
        &self,
        slot: u8,
        pair: Product,
        register: bool,
        plans: &[super::flow::Flow],
        device: &mut Device,
    ) -> Option<()> {
        self.policy
            .read_plans(pair, register, plans, device, |q, ms| {
                let (feature, op) = match *q {
                    [reg, op] if register => (reg, op),
                    [hi, lo, func] if !register => {
                        (self.lookup(slot, [hi, lo])?, self.policy.operation(func)?)
                    }
                    _ => return None,
                };
                self.data(slot, feature, op, &[], ms)
            })
    }
    fn identify(&self, slot: u8, d: &mut Device) -> Option<bool> {
        let p = self.policy;
        let [a, b] = p.unit_bytes.map(usize::from);
        if let Some(f) = self.lookup(slot, p.unit_feature)
            && let Some(data) = self.call(slot, f, p.unit_function, &[])
            && let Some(unit) = data.get(a..b)
            && unit.iter().any(|&x| x != 0)
            && unit.iter().any(|&x| x != 255)
        {
            d.key = format!("{}:{}", p.unit_key, opaque(unit));
        }
        let f = self.lookup(slot, p.info_feature)?;
        if let Some(data) = self.call(slot, f, p.kind_function, &[])
            && let Some(id) = data.get(p.kind_offset as usize)
            && let Some((_, kind)) = p.kinds.iter().find(|(i, _)| i == id)
        {
            d.kind.clone_from(kind)
        }
        let length = self.call(slot, f, p.name_length_function, &[])?;
        let &len = length.get(p.name_length_offset as usize)?;
        if !(1..=p.max_name).contains(&len) {
            return None;
        }
        let len = usize::from(len);
        let mut bytes = Vec::with_capacity(len);
        while bytes.len() < len {
            let chunk = self.call(slot, f, p.name_chunk_function, &[bytes.len() as u8])?;
            let count = chunk.len().min(len - bytes.len());
            if count == 0 {
                return None;
            }
            bytes.extend_from_slice(&chunk[..count]);
        }
        if let Ok(raw) = std::str::from_utf8(&bytes) {
            let name = raw.trim_matches(char::from(0)).trim();
            if text(name) {
                d.name = if name.starts_with(&p.prefix) {
                    name.into()
                } else {
                    format!("{} {name}", p.prefix)
                };
                return Some(master_4(name));
            }
        }
        None
    }
}

static RETRY_AFTER: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
pub(super) fn invalidate() {
    if let Ok(mut map) = RETRY_AFTER.lock() {
        map.clear()
    }
}
pub(super) fn poll(api: &HidApi, tx: &Sender<Device>) {
    let library = engine::snapshot();
    let mut groups: BTreeMap<String, BTreeMap<usize, &DeviceInfo>> = BTreeMap::new();
    for info in super::poll_targets(api) {
        let Some((id, _)) = select(info) else {
            continue;
        };
        let Some(p) = library.configs.get(&id).and_then(indexed) else {
            continue;
        };
        let usage = [info.usage_page(), info.usage()];
        let Some(i) = p.channel(usage, || lengths(info)) else {
            continue;
        };
        let key = physical_key(&info.path().to_string_lossy());
        groups.entry(key).or_default().insert(i, info);
    }
    for (key, group) in groups {
        let Some(&info) = group.values().next() else {
            continue;
        };
        let Some((id, probe)) = select(info) else {
            continue;
        };
        let pair = (info.vendor_id(), info.product_id());
        let pid = pair.1;
        let cfg = engine::config(&id);
        let Some(p) = indexed(&cfg) else { continue };
        if cfg.flows.is_empty() {
            continue;
        }
        let attempt = if probe {
            let Some(a) = super::access::Probe::start(info, &id) else {
                continue;
            };
            Some(a)
        } else {
            None
        };
        if probe && let Ok(mut retry) = RETRY_AFTER.lock() {
            let now = Instant::now();
            retry.retain(|_, t| *t > now);
            if retry.contains_key(&key) {
                continue;
            }
            retry.insert(
                key.clone(),
                now + Duration::from_secs(p.discovery_retry_sec.into()),
            );
        }
        // Opening every collection can itself disturb a busy peripheral.
        // Keep one lazy session, shared only by the admitted slots.
        let session = std::cell::OnceCell::new();
        let open = || {
            session.get_or_init(|| Session {
                policy: p,
                endpoints: group
                    .iter()
                    .filter_map(|(&i, d)| {
                        Some((p.endpoints.get(i)?, crate::hid::access::open(d, api).ok()?))
                    })
                    .collect(),
            })
        };
        let path = info.path().to_string_lossy();
        let bt = matches!(info.bus_type(), BusType::Bluetooth)
            || path.contains("{00001812-")
            || path.contains("{00001124-");
        let receiver = p.receiver_id(pid)
            || product(info, "")
                .to_ascii_lowercase()
                .contains(&p.receiver_name);
        // A denied probe supplies no evidence that this is a receiver.
        // Keep an accepted probe inside the same transaction as its gauge:
        // dropping it here would count a failure on every successful poll.
        let mut direct_ping = None;
        if p.needs_route_probe(bt, receiver) {
            let batch = super::traffic::begin(info, p.direct, None, Some(&id));
            if !super::traffic::reserve() {
                continue;
            }
            let ping = open().ping(p.direct);
            if super::traffic::denied() {
                continue;
            }
            if let Some(reply) = ping.filter(|r| p.supports_calls(Some(r))) {
                direct_ping = Some((batch, reply));
            }
        }
        let mut retry = p.retry_ping;
        let mut visited = [false; 256];
        for &slot in p.slots(bt, receiver, direct_ping.as_ref().map(|(_, r)| r)) {
            if !super::traffic::inventory_live() {
                break;
            }
            if std::mem::replace(&mut visited[usize::from(slot)], true) {
                continue;
            }
            if select(info)
                .as_ref()
                .is_none_or(|(current, _)| *current != id)
            {
                break;
            }
            let direct = slot == p.direct;
            let (_batch, initial) = match direct_ping.take() {
                Some((guard, reply)) => (guard, Some(reply)),
                None => (super::traffic::begin(info, slot, None, Some(&id)), None),
            };
            if !super::traffic::reserve() {
                continue;
            }
            let session = open();
            let mut d = Device {
                key: format!("{}:{pid:04X}:{key}:{slot}", p.key),
                name: if direct {
                    product(info, &p.prefix)
                } else {
                    p.receiver_device.clone()
                },
                via: if bt {
                    "Bluetooth"
                } else if direct {
                    super::CABLE
                } else {
                    super::WIRELESS
                }
                .into(),
                kind: p
                    .page_kinds
                    .iter()
                    .find(|(page, _)| *page == info.usage_page())
                    .map(|(_, v)| v)
                    .unwrap_or(&p.kind)
                    .clone(),
                grace_sec: if direct && !bt {
                    p.wired_grace_sec
                } else {
                    p.wireless_grace_sec
                },
                ..Device::default()
            };
            let mut ping = initial.or_else(|| session.ping(slot));
            if ping.is_none()
                && retry
                && !super::traffic::denied()
                && super::traffic::inventory_live()
            {
                retry = false;
                super::traffic::retry();
                ping = session.ping(slot)
            }
            let register = if p.supports_calls(ping.as_ref()) {
                false
            } else if ping == Some(Reply::Error(p.register_error)) {
                true
            } else {
                continue;
            };
            let raw_master = !register && session.identify(slot, &mut d) == Some(true);
            let result = if raw_master {
                master_4_battery(
                    &mut d,
                    |id| session.feature_index(slot, id),
                    |idx, func| session.call(slot, idx, func, &[]),
                )
            } else {
                session.battery(slot, pair, register, &cfg.flows, &mut d)
            };
            if result.is_none() {
                super::meter::result(info, slot, None);
                continue;
            }
            if let Some(a) = &attempt {
                a.success();
                super::safety::detected(pair.0, pair.1);
                if let Ok(mut retry) = RETRY_AFTER.lock() {
                    retry.remove(&key);
                }
            }
            super::meter::result(info, slot, Some(&d));
            let mut d = d.with_hid(info);
            if raw_master {
                // Preserve the logical unit key across transports. Bind reused
                // readings to this transport, slot and unit evidence only.
                d.battery_identity = Some(format!(
                    "hidpp={}",
                    opaque(
                        format!(
                            "{}:{key}:{slot}:{}",
                            d.battery_identity.as_deref().unwrap_or(""),
                            d.key
                        )
                        .as_bytes()
                    )
                ));
            }
            if tx.send(d).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn proto() -> &'static Indexed {
        indexed(&engine::BASE.configs["046D:C547"]).unwrap()
    }
    #[test]
    fn only_ambiguous_routes_need_an_extra_slot_probe() {
        let mut p = proto().clone();
        p.slots = vec![3, 6];
        p.direct = 255;
        let valid = Reply::Data(vec![255; p.version_offset as usize + 1]);
        for flags in 0..16 {
            let bt = flags & 1 != 0;
            let receiver = flags & 2 != 0;
            p.fixed_slots = flags & 4 != 0;
            p.assume_direct = flags & 8 != 0;
            let initial = p.slots(bt, receiver, None);
            let after = p.slots(bt, receiver, Some(&valid));
            assert_eq!(p.needs_route_probe(bt, receiver), initial != after);
            if initial != after {
                assert_eq!(after, [p.direct]);
            }
        }
    }

    #[test]
    fn local_commands_change_both_payload_and_slot_selection() {
        let mut p = proto().clone();
        let build = |p: &Indexed| {
            p.encode(&p.endpoints[1], 1, p.ping[0], p.ping[1], &p.ping[2..])
                .unwrap()
        };
        assert_eq!(build(&p), [16, 1, 0, 29, 0, 0, 90]);
        p.ping[4] = 34;
        p.slots = vec![4, 6];
        assert_eq!(build(&p), [16, 1, 0, 29, 0, 0, 34]);
        assert_eq!(p.slots(false, true, None), [4, 6]);
        assert_eq!(p.operation(1), Some(29));
        p.function_flags = 2;
        assert_eq!(p.operation(1), Some(18));
        assert_eq!(build(proto())[6], 90);
        assert!(p.compatible(proto()));
        p.header = [1, 2, 3, 7];
        assert!(!p.valid());
        p = proto().clone();
        p.endpoints[0].usages[0] = [1, 6];
        assert!(!p.compatible(proto()));
        assert!(!p.valid());
        assert_eq!(
            indexed(&engine::BASE.configs["046D:*"]).unwrap().event,
            None
        );
    }

    #[test]
    fn master_4_percent_requires_explicit_capability_or_absent_unified_feature() {
        assert!(master_4("  Logitech MX   Master 4 "));
        assert!(master_4("MX MASTER 4"));
        assert!(!master_4("MX Master 4S"));
        let mut d = Device::default();
        for (capabilities, percent) in [(0, 35), (2, 101), (2, 0)] {
            let result = master_4_battery(
                &mut d,
                |id| {
                    assert_eq!(id, [16, 4]);
                    Some(7)
                },
                |idx, op| {
                    assert_eq!(idx, 7);
                    Some(if op == 0 {
                        vec![0, capabilities]
                    } else {
                        vec![percent, 8, 3]
                    })
                },
            );
            assert_eq!(result.is_some(), percent == 0);
        }
        assert_eq!((d.percent, d.full, d.charging), (0, true, false));
        assert!(master_4_battery(&mut d, |_| None, |_, _| unreachable!()).is_none());
        master_4_battery(
            &mut d,
            |id| Some(if id == [16, 4] { 0 } else { 5 }),
            |idx, op| {
                assert_eq!((idx, op), (5, 0));
                Some(vec![64, 0, 4])
            },
        )
        .unwrap();
        assert_eq!((d.percent, d.full, d.charging), (64, false, true));
    }
    #[test]
    fn wired_collections_do_not_inherit_fixed_superstrike_slots() {
        for id in ["046D:C0A9", "046D:C0A4", "046D:C36D"] {
            let cfg = engine::BASE.configs.load(id).unwrap();
            let p = indexed(&cfg).unwrap();
            assert!(!p.fixed_slots);
            for (len, usage) in [(7, 0x0301), (20, 0x0302)] {
                assert!(
                    p.endpoints
                        .iter()
                        .any(|e| e.length == len && e.usages.contains(&[0xff43, usage]))
                );
            }
            assert_eq!(
                p.slots(false, false, Some(&Reply::Data(vec![2, 0, 0]))),
                [255]
            );
        }
    }
    #[test]
    fn catalog_hidpp_legacy_and_dynamic_feature_selection() {
        let plans = &super::super::engine::BASE.configs["046D:C547"].flows;
        let mut d = Device::default();
        let mut requests = vec![];
        proto()
            .read_plans((0x046d, 0), true, plans, &mut d, |q, _| {
                requests.push(q.to_vec());
                Some(if q[1] == 13 {
                    vec![0, 0, 0]
                } else {
                    vec![6, 33, 0]
                })
            })
            .unwrap();
        assert_eq!(requests, [vec![129, 13], vec![129, 7]]);
        assert_eq!(d.percent, 75);
        assert!(d.charging);
    }
    fn battery_data(id: u16, pid: u16, p: &[u8], d: &mut Device) -> Option<()> {
        let plans = &super::super::engine::BASE.configs["046D:C547"].flows;
        proto().read_plans((0x046d, pid), false, plans, d, |q, _| {
            q.starts_with(&id.to_be_bytes()).then(|| p.to_vec())
        })
    }
    #[test]
    fn cable_bluetooth_passthrough_and_receiver_slots() {
        let slots = |pid, bt, rx, ping: Option<&Reply>| {
            let cfg = engine::BASE
                .configs
                .get(&engine::key((0x046d, pid)))
                .unwrap_or(&engine::BASE.configs["046D:*"]);
            indexed(cfg).unwrap().slots(bt, rx, ping)
        };
        assert!(
            indexed(&engine::BASE.configs["046D:C534"])
                .unwrap()
                .retry_ping
        );
        let data = Reply::Data(vec![2, 1, 0x5A]);
        assert_eq!(slots(0xC54F, false, true, Some(&data)), [1]);
        assert_eq!(slots(0xC547, false, true, None), [1, 2, 3, 4, 5, 6]);
        assert_eq!(slots(0xC090, false, false, Some(&data)), [255]);
        assert_eq!(slots(0xB013, true, false, None), [255]);
        let mut d = Device::default();
        battery_data(0x1004, 0, &[0, 7, 0], &mut d).unwrap();
        assert_eq!((d.percent, d.level.as_str()), (60, "Good"));
    }

    #[test]
    fn foreign_replies_and_explicit_errors() {
        let ping = [0x10, 1, 0, 0x1D, 2, 0, 0x5A];
        assert_eq!(
            proto().parse(&ping, 1, 0, 0x1D),
            Some(Reply::Data(vec![2, 0, 0x5A]))
        );
        assert!(proto().parse(&ping, 2, 0, 0x1D).is_none());
        assert!(proto().parse(&ping, 1, 0, 0x1A).is_none());
        assert_eq!(
            proto().parse(&[0x10, 3, 0x8F, 0, 0x1D, 1, 0], 3, 0, 0x1D),
            Some(Reply::Error(1))
        );
    }

    #[test]
    fn separate_physical_receivers_but_join_endpoints() {
        let p1 = physical_key("hid#vid_046d&pid_c547&mi_02&col01#8&abcd&0&0000#guid");
        let p2 = physical_key("hid#vid_046d&pid_c547&mi_02&col02#8&abcd&0&0001#guid");
        let p3 = physical_key("hid#vid_046d&pid_c547&mi_02&col02#8&dcba&0&0001#guid");
        assert_eq!(p1, p2);
        assert_ne!(p1, p3);
    }

    #[test]
    fn feature_decoding_and_voltage_curve() {
        let mut d = Device::default();
        battery_data(0x1004, 0, &[0, 4, 0], &mut d).unwrap();
        assert_eq!((d.percent, d.level.as_str()), (60, "Good"));
        battery_data(0x1000, 0, &[0, 0, 3], &mut d).unwrap();
        assert_eq!(d.percent, 100);
        assert!(d.full && !d.charging);
        for id in [0x1004, 0x1000] {
            let mut device = Device::default();
            battery_data(id, 0, &[100, 8, 1], &mut device).unwrap();
            assert!(!device.full && device.charging);
            battery_data(id, 0, &[100, 8, 3], &mut device).unwrap();
            assert!(device.full && !device.charging);
        }
        assert!(battery_data(0x1001, 0, &[0, 0, 0], &mut d).is_none());
        let voltage_percent =
            |mv, pid: Option<u16>| proto().voltage_percent(mv, pid.map(|id| (0x046d, id)));
        assert_eq!(voltage_percent(4300, None), 100);
        assert_eq!(voltage_percent(3579, None), 2);
        assert_eq!(voltage_percent(3758, Some(0x0ABA)), 50);
        for pid in [None, Some(0x0AB5), Some(0x0A66), Some(0x0AAA)] {
            for mv in 3000..4300 {
                assert!(voltage_percent(mv, pid) <= voltage_percent(mv + 1, pid));
            }
        }
    }
}
