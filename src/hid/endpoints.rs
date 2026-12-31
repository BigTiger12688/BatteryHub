//! Descriptor-scoped transactions. All requests, selectors, timing, byte
//! layouts and names come from the selected file. No traffic on a mismatch.
use super::{
    Device, DeviceInfo, HidApi, Reading, WIRELESS, custom::native, engine, lengths, models, product,
};
use serde::{Deserialize, Serialize};
mod exchange;
use exchange::Stage;
pub(super) use exchange::retry_window;

type Pair = (u16, u16);
use std::{collections::BTreeMap, sync::Mutex};
// Cache confirmed signature mismatches only, never a timeout.
#[derive(Default)]
struct Rejections(BTreeMap<String, (u64, Endpoint)>);
impl Rejections {
    fn blocked(&self, key: &str, revision: u64, endpoint: &Endpoint) -> bool {
        self.0
            .get(key)
            .is_some_and(|(rev, rule)| *rev == revision && rule == endpoint)
    }
    fn reject(&mut self, key: String, revision: u64, endpoint: &Endpoint) {
        self.0.insert(key, (revision, endpoint.clone()));
    }
}
static REJECTED: Mutex<Rejections> = Mutex::new(Rejections(BTreeMap::new()));
pub(super) fn sync(present: impl Fn(&String) -> bool) {
    if let Ok(mut paths) = REJECTED.lock() {
        paths.0.retain(|k, _| present(k));
    }
}

type Check = [u16; 4]; // index, minimum, maximum, mask
fn check(r: &[u8], c: &[Check]) -> bool {
    c.iter().all(|&[i, a, b, m]| {
        r.get(i as usize)
            .is_some_and(|x| (a..=b).contains(&(u16::from(*x) & m)))
    })
}
fn word(r: &[u8], at: u16, be: bool) -> Option<u16> {
    let b = *r.get(usize::from(at)..)?.first_chunk::<2>()?;
    Some(if be {
        u16::from_be_bytes(b)
    } else {
        u16::from_le_bytes(b)
    })
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Directory {
    request: Vec<u8>,
    timeout: u16,
    attempts: u8,
    accept: Vec<Check>,
    min: u16,
    start: u16,
    stride: u8,
    count: Option<u16>,
    limit: u8,
    matches: Vec<Check>,
    pid_at: u16,
    big_endian: bool,
    #[serde(default)]
    allow: Vec<u16>,
    #[serde(default)]
    deny: Vec<u16>,
    prefer_role: Option<String>,
    exclude_role: Option<String>,
    max_id: Option<u16>,
    #[serde(default)]
    direct_on_timeout: bool,
    #[serde(default)]
    skip_invalid: bool,
}
impl Directory {
    fn select(&self, vid: u16, packet: &[u8]) -> Option<u16> {
        if packet.len() < self.min as usize || !check(packet, &self.accept) {
            return None;
        }
        let max = match self.count {
            Some(i) => *packet.get(i as usize)?,
            None => self.limit,
        }
        .min(self.limit);
        let mut fallback = None;
        for row in packet
            .get(self.start as usize..)?
            .chunks_exact(self.stride.max(1) as usize)
            .take(max as usize)
        {
            if !check(row, &self.matches) {
                continue;
            }
            let id = word(row, self.pid_at, self.big_endian)?;
            if matches!(id, 0 | 65535)
                || self.deny.contains(&id)
                || (!self.allow.is_empty() && !self.allow.contains(&id))
            {
                continue;
            }
            let role = role((vid, id));
            if self
                .exclude_role
                .as_deref()
                .is_some_and(|v| role.as_deref() == Some(v))
            {
                continue;
            }
            if self
                .prefer_role
                .as_deref()
                .is_some_and(|v| role.as_deref() == Some(v))
            {
                return Some(id);
            }
            if self.max_id.is_none_or(|n| id <= n) {
                fallback.get_or_insert(id);
            }
        }
        fallback
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Read {
    #[serde(default)]
    ids: Vec<u16>,
    wired: Option<bool>,
    template: String,
    waits: Vec<u16>,
    #[serde(default)]
    use_child: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Packet {
    request: Vec<u8>,
    timeout: u16,
    min: u16,
    #[serde(default)]
    accept: Vec<Check>,
    #[serde(default)]
    echo: Vec<[u16; 2]>,
}
impl Packet {
    fn accepts(&self, r: &[u8]) -> bool {
        r.len() >= self.min as usize
            && check(r, &self.accept)
            && self.echo.iter().all(|&[a, b]| {
                self.request
                    .get(a as usize)
                    .is_some_and(|x| Some(x) == r.get(b as usize))
            })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Branch {
    #[serde(default)]
    when: Vec<Check>,
    #[serde(default)]
    unless: Vec<Vec<Check>>,
    #[serde(default)]
    missing: bool,
    query: Option<Packet>,
    #[serde(default)]
    accept: Vec<Check>,
    percent: u16,
    mask: u8,
    charging: Vec<Check>,
    wired: Option<bool>,
    identify: Option<Packet>,
    model_at: Option<u16>,
    #[serde(default)]
    terminal: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Endpoint {
    collection: [u16; 2],
    sizes: Vec<[u16; 3]>,
    interface: Option<i32>,
    pub(super) role: Option<String>,
    pub(super) brand: Option<String>,
    #[serde(default)]
    pub(super) usb_only: bool,
    #[serde(default)]
    exclude: Vec<String>,
    require: Option<(i32, u16, u16, u16, u16, u16)>,
    kind: String,
    key: String,
    name: String,
    #[serde(default)]
    product_name: bool,
    #[serde(default)]
    ignore_names: Vec<String>,
    #[serde(default)]
    names: Vec<(u16, String)>,
    wired: bool,
    #[serde(default)]
    pending: bool,
    directory: Option<Directory>,
    #[serde(default)]
    reads: Vec<Read>,
    probe: Option<Packet>,
    #[serde(default)]
    branches: Vec<Branch>,
    #[serde(default)]
    flow: bool,
    #[serde(default)]
    offline_on_invalid: bool,
    #[serde(default)]
    fallback_when: Vec<Check>,
    #[serde(default)]
    fallback: Vec<Packet>,
    #[serde(default)]
    prefix: Vec<u8>,
    signature: Option<(usize, Vec<Check>)>,
}
fn role(id: Pair) -> Option<String> {
    engine::snapshot()
        .configs
        .get(&engine::key(id))?
        .endpoints
        .iter()
        .find_map(|e| e.role.clone())
}
pub(super) fn known(v: u16, p: u16) -> bool {
    engine::snapshot()
        .configs
        .get(&engine::key((v, p)))
        .is_some_and(|cfg| cfg.endpoints.iter().any(|e| e.usb_only))
}
fn candidate_key(c: &DeviceInfo) -> Option<String> {
    if matches!(c.product_id(), 0 | 65535) || matches!(c.bus_type(), hidapi::BusType::Bluetooth) {
        return None;
    }
    let id = format!("{:04X}:*", c.vendor_id());
    let s = engine::snapshot();
    let cfg = s.configs.get(&id)?;
    cfg.endpoints
        .iter()
        .any(|e| {
            e.collection == [c.usage_page(), c.usage()]
                && e.brand.as_ref().is_some_and(|word| {
                    [c.manufacturer_string(), c.product_string()]
                        .into_iter()
                        .flatten()
                        .any(|s| s.to_ascii_lowercase().contains(word))
                })
        })
        .then_some(id)
}
pub(super) fn candidate(c: &DeviceInfo) -> bool {
    candidate_key(c).is_some()
}
// Only a declared child with a matching report envelope may supply a
// template. Explicit personal changes beat either installed definition.
fn routed_wire(
    library: &engine::Snapshot,
    file: &str,
    child: Option<&str>,
    template: &str,
    personal: impl Fn(&str, &str) -> Option<models::Wire>,
) -> Option<models::Wire> {
    let parent = library.wire(file, template)?;
    let linked = child.and_then(|id| {
        let wire = library.wire(id, template)?;
        wire.compatible(&parent).then_some((id, wire))
    });
    let child_patch = linked
        .as_ref()
        .and_then(|(id, w)| personal(id, template).filter(|patch| patch.compatible(w)));
    Some(
        child_patch
            .or_else(|| personal(file, template).filter(|patch| patch.compatible(&parent)))
            .unwrap_or_else(|| linked.map_or(parent, |(_, w)| w)),
    )
}

impl Endpoint {
    /// Non-vendor endpoints may only select an independently checked flow.
    /// Direct commands and directory queries stay on private collections.
    pub(super) fn extension_route(&self, flows: &[super::flow::Flow]) -> bool {
        let [page, usage] = self.collection;
        if page >= 0xff00 {
            return true;
        }
        self.flow
            && self.reads.is_empty()
            && self.branches.is_empty()
            && self.probe.is_none()
            && self.fallback.is_empty()
            && self.directory.is_none()
            && flows.iter().any(|f| f.declares_collection(page, usage))
    }
    pub(super) fn valid(&self, reports: &[String]) -> bool {
        let packet = |p: &Packet| {
            !p.request.is_empty()
                && p.request.len() <= 1024
                && (1..=5000).contains(&p.timeout)
                && p.min <= 1024
        };
        !self.key.is_empty()
            && self.key.len() <= 96
            && self.name.len() <= 160
            && self.brand.as_ref().is_none_or(|b| !b.is_empty())
            && self.sizes.iter().all(|[i, a, b]| *i < 3 && a <= b)
            && self.directory.as_ref().is_none_or(|d| {
                d.stride >= 2
                    && d.pid_at < u16::from(d.stride) - 1
                    && (1..=8).contains(&d.attempts)
                    && (1..=5000).contains(&d.timeout)
                    && !d.request.is_empty()
                    && d.request.len() <= 1024
            })
            && self.reads.len() <= 16
            && self.reads.iter().all(|r| {
                reports.contains(&r.template)
                    && (1..=8).contains(&r.waits.len())
                    && r.waits.iter().all(|w| (1..=5000).contains(w))
            })
            && self.probe.as_ref().is_none_or(packet)
            && self.branches.len() <= 16
            && self.branches.iter().all(|b| {
                b.mask != 0
                    && b.query.as_ref().is_none_or(packet)
                    && b.identify.as_ref().is_none_or(packet)
            })
            && self.fallback.len() <= 8
            && self.fallback.iter().all(packet)
            && (self.flow || !self.reads.is_empty() || self.probe.is_some())
    }
    pub(super) fn compatible(&self, b: &Self) -> bool {
        self.collection == b.collection
            && self.sizes == b.sizes
            && self.brand == b.brand
            && self.interface == b.interface
            && self.require == b.require
            && self.usb_only == b.usb_only
            && self.flow == b.flow
            && self.role == b.role
            && self.key == b.key
    }
    pub(super) fn matches(&self, iface: i32, usage: Pair, (i, o, f): (u16, u16, u16)) -> bool {
        self.collection == [usage.0, usage.1]
            && self.interface.is_none_or(|v| v < 0 || v == iface)
            && self
                .sizes
                .iter()
                .all(|&[k, a, b]| (a..=b).contains(&[i, o, f][k as usize]))
    }
    pub(super) fn request_matches(
        &self,
        c: &super::RequestInterface,
        all: &[super::RequestInterface],
    ) -> bool {
        self.matches(c.iface, (c.page, c.usage), c.sizes)
            && self.require.is_none_or(|(iface, page, usage, i, o, f)| {
                all.iter()
                    .any(|p| (p.iface, p.page, p.usage, p.sizes) == (iface, page, usage, (i, o, f)))
            })
    }
    fn display(&self, pid: u16, raw: &str) -> String {
        if let Some((_, n)) = self.names.iter().find(|(i, _)| *i == pid) {
            return n.clone();
        }
        if self.product_name
            && !raw.is_empty()
            && !self
                .ignore_names
                .iter()
                .any(|s| raw.to_ascii_lowercase().contains(s))
        {
            return raw.into();
        }
        self.name.clone()
    }
    fn execute(
        &self,
        id: Pair,
        file: &str,
        raw: &str,
        mut reject_signature: impl FnMut(),
        mut ask: impl FnMut(&[u8], &[u16], &dyn Fn(&[u8]) -> bool, Stage<'_>) -> Option<Vec<u8>>,
    ) -> Option<Device> {
        // Every directory, battery or fallback request here is independent.
        // The previous request may have consumed the caller's whole budget.
        let mut ask =
            |q: &[u8], waits: &[u16], accept: &dyn Fn(&[u8]) -> bool, stage: Stage<'_>| {
                super::traffic::check_deadline()?;
                ask(q, waits, accept, stage)
            };
        let mut wired = self.wired;
        let mut pid = id.1;
        let mut directory_confirmed = false;
        let mut timeout = engine::config(file).timeout_ms;
        if let Some(d) = &self.directory {
            let select = |r: &[u8]| d.select(id.0, r);
            let accept = |r: &[u8]| {
                r.len() >= d.min as usize
                    && check(r, &d.accept)
                    && (!d.skip_invalid || select(r).is_some())
            };
            let waits = [d.timeout; 8];
            match ask(
                &d.request,
                waits.get(..usize::from(d.attempts))?,
                &accept,
                Stage::Directory {
                    adaptive: timeout.is_none(),
                },
            ) {
                Some(r) => {
                    pid = select(&r)?;
                    directory_confirmed = true;
                }
                None if d.direct_on_timeout => wired = true,
                None => return None,
            }
        }
        let child = engine::key((id.0, pid));
        if pid != id.1 && native::deleted(&child) {
            return None;
        }
        let mut name = self.display(pid, raw);
        let key = self
            .key
            .replace("{pid}", &format!("{pid:04X}"))
            .replace("{id}", &engine::key(id));
        let mut run = |p: &Packet| ask(&p.request, &[p.timeout], &|r| p.accepts(r), Stage::Other);
        if let Some(probe) = &self.probe {
            let first = run(probe);
            for b in &self.branches {
                if first.as_deref().map_or(!b.missing, |r| {
                    !check(r, &b.when) || b.unless.iter().any(|g| check(r, g))
                }) {
                    continue;
                }
                let response = b.query.as_ref().and_then(&mut run);
                let sample = if b.query.is_some() { &response } else { &first };
                let value = sample
                    .as_deref()
                    .filter(|r| check(r, &b.accept))
                    .and_then(|r| {
                        Reading::new(
                            *r.get(b.percent as usize)? & b.mask,
                            !b.charging.is_empty() && check(r, &b.charging),
                        )
                    });
                if let Some(v) = value {
                    if let Some(model) = b
                        .identify
                        .as_ref()
                        .and_then(&mut run)
                        .and_then(|r| word(&r, b.model_at?, false))
                    {
                        name = self.display(model, raw)
                    }
                    return Some(v.device(key, &name, &self.kind, b.wired.unwrap_or(wired)));
                }
                if b.terminal {
                    return None;
                }
            }
            return None;
        }
        let plan = self.reads.iter().find(|r| {
            (r.ids.is_empty() || r.ids.contains(&pid)) && r.wired.is_none_or(|w| w == wired)
        })?;
        let child_route = plan.use_child && pid != id.1 && role((id.0, pid)).is_some();
        let library = engine::snapshot();
        let wire = routed_wire(
            &library,
            file,
            child_route.then_some(child.as_str()),
            &plan.template,
            native::report,
        )?;
        if child_route {
            if let Some(binding) = models::lookup(id.0, pid) {
                name = binding.name.clone()
            }
            let child_timeout = engine::config(&child).timeout_ms;
            let installed = |id: &str| library.configs.get(id).and_then(|c| c.timeout_ms);
            if child_timeout != installed(&child) || timeout == installed(file) {
                timeout = child_timeout.or(timeout);
            }
        }
        // A short stock reply or an exact echo identifies unsupported firmware.
        // A corrupt or unknown extension must not disable this path until unplug.
        let stock = |r: &[u8]| {
            self.signature.is_some()
                && r.starts_with(&self.prefix)
                && (r.len() == self.prefix.len() + 1 || wire.request.get(1..) == Some(r))
        };
        let accept = |r: &[u8]| {
            if let Some((n, tests)) = &self.signature {
                return stock(r) || (r.len() == *n && check(r, tests) && wire.decode(r).is_some());
            }
            if self.prefix.is_empty() {
                wire.decode(r).is_some()
            } else {
                r.starts_with(&self.prefix) && r.len() > self.prefix.len()
            }
        };
        let stage = if directory_confirmed {
            Stage::Measurement {
                child: &child,
                child_route,
                // A prefix or a stock signature can match a non-gauge reply.
                adaptive: timeout.is_none() && self.prefix.is_empty() && self.signature.is_none(),
            }
        } else {
            Stage::Other
        };
        let overrides;
        let waits = if let Some(ms) = timeout {
            overrides = [ms; 8];
            overrides.get(..plan.waits.len())?
        } else {
            &plan.waits
        };
        let result = ask(&wire.request, waits, &accept, stage);
        let mut device = if result.is_some() || !self.fallback.is_empty() {
            if result.as_deref().is_some_and(stock) {
                reject_signature();
                return None;
            }
            let mut value = result.as_deref().and_then(|r| wire.decode(r));
            // Some receivers never answer GET_LEVEL, but do return both
            // GET_DEVICE_INFO pages. Only try this on an explicit fallback route.
            if !self.fallback.is_empty()
                && result
                    .as_deref()
                    .is_none_or(|r| check(r, &self.fallback_when))
            {
                let mut replies = Vec::new();
                for p in &self.fallback {
                    replies.push(ask(
                        &p.request,
                        &[p.timeout],
                        &|r| p.accepts(r),
                        Stage::Other,
                    )?)
                }
                let b = self.branches.first()?;
                let r = replies.first()?;
                if !check(r, &b.accept) {
                    return None;
                }
                value = Some(Reading::new(
                    *r.get(b.percent as usize)? & b.mask,
                    !b.charging.is_empty() && check(r, &b.charging),
                )?);
            }
            match value {
                Some(v) => v.device(key, &name, &self.kind, wired),
                None if self.offline_on_invalid => Device {
                    key,
                    name,
                    kind: self.kind.clone(),
                    via: WIRELESS.into(),
                    connected: false,
                    ..Device::default()
                },
                None => return None,
            }
        } else if self.pending && !wired {
            Device {
                key,
                name,
                kind: self.kind.clone(),
                via: WIRELESS.into(),
                grace_sec: 1800,
                detail: "接收器确认设备在线，暂未收到新的电量读数。".into(),
                ..Device::default()
            }
        } else {
            return None;
        };
        if child_route {
            device.library_id = Some(child)
        }
        Some(device)
    }
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: Pair) -> Option<Device> {
    let stamp = super::discovery::ReadStamp::capture();
    let id = (info.vendor_id(), info.product_id());
    let file = native::binding(id);
    let sizes = lengths(info)?;
    let raw = product(info, "");
    let revision = native::revision();
    let cfg = engine::config(&file);
    let e = cfg.endpoints.iter().find(|e| {
        e.matches(info.interface_number(), usage, sizes)
            && (!e.usb_only || !matches!(info.bus_type(), hidapi::BusType::Bluetooth))
            && (e.brand.is_none() || candidate(info))
            && !e.exclude.iter().any(|v| raw.eq_ignore_ascii_case(v))
            && e.require.is_none_or(|(iface, page, u, i, o, f)| {
                let receiver = super::discovery::Receiver::new(api, info);
                api.device_list().any(|c| {
                    (c.interface_number(), c.usage_page(), c.usage()) == (iface, page, u)
                        && receiver.contains(c)
                        && !super::blocked(c)
                        && lengths(c) == Some((i, o, f))
                })
            })
    })?;
    if e.flow {
        let mut d = super::meter::flow(info, || super::flow::poll(api, info, &cfg.flows))?;
        if let Some(model) = d
            .key
            .rsplit(':')
            .next()
            .and_then(|v| u16::from_str_radix(v, 16).ok())
            .and_then(|p| models::lookup(id.0, p))
            && model
                .config
                .endpoints
                .iter()
                .any(|candidate| candidate.flow && candidate.kind == e.kind)
        {
            d.name = model.name.clone()
        }
        super::safety::detected(id.0, id.1);
        return Some(d);
    }
    let path = e
        .signature
        .as_ref()
        .map(|_| super::identity::cache_key(info));
    if let Some(k) = &path
        && REJECTED.lock().ok()?.blocked(k, revision, e)
    {
        return None;
    }
    let _batch = super::traffic::begin(info, 0, None, None);
    if !super::traffic::reserve() {
        return None;
    }
    let handle = (e.directory.is_some() && !super::access::probing())
        .then(|| super::discovery::session(info, api))
        .flatten();
    let mut selected = false;
    let result = super::session::transaction(info, api, e.probe.is_none(), |d| {
        e.execute(
            id,
            &file,
            &raw,
            || {
                if let Some(k) = &path
                    && let Ok(mut rejected) = REJECTED.lock()
                {
                    rejected.reject(k.clone(), revision, e)
                }
            },
            |q, waits, accept, stage| {
                selected |= matches!(stage, Stage::Measurement { .. });
                exchange::ask(d, handle.as_deref(), stamp, stage, q, waits, accept)
            },
        )
        .filter(|_| stamp.current())
    });
    // No child selected this time. A later pairing under the same product
    // ID must prove its own timing and retry behavior.
    if !selected && let Some(mut p) = handle.as_ref().and_then(|h| h.measurement.lock().ok()) {
        *p = Default::default();
    }
    super::meter::result(info, 0, result.as_ref());
    if result.is_some() && e.usb_only {
        super::safety::detected(id.0, id.1)
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    impl Endpoint {
        // Feed the descriptor parser one synthetic reply per declared attempt.
        fn replay(
            &self,
            id: Pair,
            file: &str,
            raw: &str,
            reject: impl FnMut(),
            mut ask: impl FnMut(&[u8], u64, &dyn Fn(&[u8]) -> bool, Stage<'_>) -> Option<Vec<u8>>,
        ) -> Option<Device> {
            self.execute(id, file, raw, reject, |q, waits, accept, stage| {
                waits.iter().find_map(|ms| {
                    super::super::traffic::check_deadline()?;
                    ask(q, (*ms).into(), accept, stage)
                })
            })
        }
    }
    fn ep(pid: u16, page: u16) -> Endpoint {
        engine::config(&engine::key((0x3434, pid)))
            .endpoints
            .into_iter()
            .find(|e| e.collection[0] == page)
            .unwrap()
    }
    fn run(
        pid: u16,
        page: u16,
        mut ask: impl FnMut(&[u8], u64) -> Option<Vec<u8>>,
    ) -> Option<Device> {
        let id = (0x3434, pid);
        ep(pid, page).replay(
            id,
            &engine::key(id),
            "Keychron Link",
            || {},
            |q, t, ok, _| ask(q, t).filter(|r| ok(r)),
        )
    }
    #[test]
    fn packed_mouse_channels_keep_usb_routes_and_reject_wrong_status_frames() {
        let fallback = engine::BASE.configs.load("3434:*").unwrap();
        for pid in [
            0xd024, 0xd049, 0xd050, 0xd051, 0xd052, 0xd053, 0xd054, 0xd055, 0xd056, 0xd060,
        ] {
            let key = format!("3434:{pid:04X}");
            let exact = engine::BASE.configs.load(&key).unwrap();
            assert!(exact.endpoints.starts_with(&fallback.endpoints));
            let status = ep(pid, 0xffc1);
            assert!(status.matches(4, (0xffc1, 1), (64, 64, 0)));
            assert!(!status.matches(4, (0xffc1, 1), (20, 64, 0)));
            let mut r = [0; 64];
            r[..2].copy_from_slice(&[180, 6]);
            r[20] = 0x80 | 53;
            let d = run(pid, 0xffc1, |q, _| {
                assert_eq!(q, [179, 6]);
                Some(r.to_vec())
            })
            .unwrap();
            assert_eq!((d.percent, d.charging), (53, true), "{key}");
            r[20] = 255;
            assert!(run(pid, 0xffc1, |_, _| Some(r.to_vec())).is_none());
        }
    }
    #[test]
    fn late_reply_can_cancel_a_resend_without_extending_the_deadline() {
        for ms in [1, 50, 400, 1500, 5000] {
            let mut heard = 0;
            let sent = retry_window(
                ms,
                true,
                |t| {
                    heard = t;
                    None
                },
                Some,
            )
            .unwrap();
            assert_eq!(heard + sent, ms);
            assert!(sent > 0);
        }
        assert_eq!(
            retry_window(500, true, |_| Some(42), |_| panic!("duplicate write")),
            Some(42)
        );
    }
    #[test]
    fn an_expired_directory_read_cannot_probe_the_child_or_retry() {
        for reply in [None, Some(vec![178, 1, 52, 52, 160, 8, 1])] {
            crate::hid::traffic::test_expiry(|expire| {
                let mut calls = 0;
                run(0xd030, 0xff60, |q, _| {
                    calls += 1;
                    assert_eq!(q, [0, 178]);
                    expire();
                    reply.clone()
                });
                assert_eq!(calls, 1);
            });
        }
    }

    #[test]
    fn bridge_timeout_and_empty_are_distinct() {
        let mut waits = vec![];
        let mut slots = [None, Some(vec![178, 1, 52, 52, 160, 8, 1])].into_iter();
        let pending = run(0xd030, 0xff60, |q, t| match q {
            [0, 178] => slots.next().unwrap(),
            [0, 164] => {
                waits.push(t);
                None
            }
            _ => panic!("unexpected request"),
        })
        .unwrap();
        assert_eq!(waits, [1300, 1500]);
        assert_eq!(pending.key, "keychron-kb:08A0");
        assert!(pending.connected && !pending.asleep && !pending.live());
        assert_eq!(pending.percent, -1);
        for (r, n) in [(None, 2), (Some(vec![178, 0, 0, 0, 0, 0, 0]), 1)] {
            let mut count = 0;
            assert!(
                run(0xd030, 0xff60, |q, _| {
                    assert_eq!(q, [0, 178]);
                    count += 1;
                    r.clone()
                })
                .is_none()
            );
            assert_eq!(count, n)
        }
        let mut calls = vec![];
        assert!(
            run(0x8a0, 0xff60, |q, t| {
                assert_eq!(q, [0, 164]);
                calls.push(t);
                None
            })
            .is_none()
        );
        assert_eq!(calls, [400]);
    }
    #[test]
    fn only_a_routed_child_can_override_the_receiver_policy() {
        for routed in [true, false] {
            let mut e = ep(0xd030, 0xff60);
            for plan in &mut e.reads {
                plan.use_child = routed;
            }
            let pending = e
                .execute(
                    (0x3434, 0xd030),
                    "3434:D030",
                    "",
                    || {},
                    |_, waits, _, stage| match stage {
                        Stage::Directory { .. } => {
                            assert_eq!(waits, [300, 300]);
                            Some(vec![178, 1, 52, 52, 160, 8, 1])
                        }
                        Stage::Measurement {
                            child, child_route, ..
                        } => {
                            assert_eq!(child, "3434:08A0");
                            assert_eq!(child_route, routed);
                            assert_eq!(waits, [1300, 1500]);
                            None
                        }
                        Stage::Other => panic!("missing directory context"),
                    },
                )
                .unwrap();
            assert!(!pending.live());
            assert_eq!(pending.library_id.is_some(), routed);
        }
    }
    #[test]
    fn child_and_receiver_precedence_is_scoped_to_compatible_templates() {
        let mut lib = engine::Snapshot::default();
        let parent = "3434:D030";
        let child = "3434:08A0";
        let wire = |cmd| {
            let mut w = engine::BASE.wire(parent, "QMK").unwrap().clone();
            w.request[1] = cmd;
            w
        };
        lib.register(parent, BTreeMap::from([("QMK".into(), wire(1))]));
        lib.register(child, BTreeMap::from([("QMK".into(), wire(2))]));
        let resolve =
            |lib: &engine::Snapshot, local_parent: Option<u8>, local_child: Option<u8>| {
                routed_wire(lib, parent, Some(child), "QMK", |id, _| {
                    if id == child {
                        local_child
                    } else {
                        local_parent
                    }
                    .map(wire)
                })
                .unwrap()
                .request[1]
            };
        assert_eq!(resolve(&lib, Some(3), Some(4)), 4);
        assert_eq!(resolve(&lib, Some(3), None), 3);
        assert_eq!(resolve(&lib, None, None), 2);
        let mut different = wire(9);
        different.request[0] = 7;
        lib.register(child, BTreeMap::from([("QMK".into(), different)]));
        assert_eq!(resolve(&lib, None, Some(4)), 1);
        assert!(routed_wire(&lib, "3434:0001", Some(child), "QMK", |_, _| None).is_none());
    }
    #[test]
    fn late_reading_and_modified_retry() {
        let mut replies = [None, Some(vec![164, 94, 219, 15, 0, 4, 0])].into_iter();
        let d = run(0xd030, 0xff60, |q, _| {
            if q == [0, 178] {
                Some(vec![178, 1, 52, 52, 161, 8, 1])
            } else {
                replies.next().unwrap()
            }
        })
        .unwrap();
        assert_eq!((d.percent, d.millivolts), (94, 4059));
        assert!(d.live());
        assert_eq!(d.name, "Keychron Q10 Max");
        let published = d.with_product((0x3434, 0xd030));
        assert_eq!(published.key, "keychron-kb:08A1");
        assert_eq!(published.library_id.as_deref(), Some("3434:08A1"));
        assert_eq!(published.usb_id, Some((0x3434, 0xd030)));
        let mut e = ep(0xd030, 0xff60);
        e.directory.as_mut().unwrap().request[1] = 88;
        e.reads
            .iter_mut()
            .find(|p| p.ids.contains(&0x8a0))
            .unwrap()
            .waits = vec![712];
        let mut sent = vec![];
        e.replay(
            (0x3434, 0xd030),
            "3434:D030",
            "",
            || {},
            |q, t, _, _| {
                sent.push((q.to_vec(), t));
                Some(vec![178, 1, 52, 52, 160, 8, 1])
            },
        );
        assert_eq!(sent, [(vec![0, 88], 300), (vec![0, 164], 712)]);
    }
    #[test]
    fn directory_endian_and_role() {
        let slots = [52, 52, 96, 18, 1, 52, 52, 100, 208, 1, 0, 0, 0, 0, 0];
        let select = |pid, page, r: &[u8]| ep(pid, page).directory.unwrap().select(0x3434, r);
        let mut a = vec![178, 3];
        a.extend(slots);
        let mut b = vec![182, 3, 0];
        b.extend(slots);
        b.resize(64, 0);
        assert_eq!(select(0xd028, 0xff60, &a), Some(0x1260));
        assert_eq!(select(0xd028, 0xffc1, &b), Some(0xd064));
        assert_eq!(select(0xd026, 0xffc1, &b), Some(0xd064));
        b[10] = 0x60;
        assert_eq!(select(0xd026, 0xffc1, &b), Some(0xd060));
        b[10] = 0x61;
        assert_eq!(select(0xd026, 0xffc1, &b), None);
        b[10] = 0x64;
        b[0] = 181;
        assert_eq!(select(0xd026, 0xffc1, &b), None);
        b[12] = 0;
        assert_eq!(select(0xd028, 0xffc1, &b), None);
        a[6] = 0;
        assert_eq!(select(0xd028, 0xff60, &a), None);
        let mut a = [0; 17];
        a[0] = 178;
        a[12..].copy_from_slice(&[52, 52, 64, 4, 1]);
        assert_eq!(select(0xd026, 0xff60, &a), Some(0x4004));
        assert_eq!(select(0xd026, 0xff60, &a[..16]), None);
        a.swap(14, 15);
        assert_eq!(select(0xd026, 0xff60, &a), None);
        assert_eq!(
            select(
                0xd030,
                0xff60,
                &[
                    178, 3, 52, 52, 128, 10, 0, 52, 52, 80, 10, 1, 17, 34, 51, 68, 1
                ]
            ),
            Some(0xa50)
        );
    }
    #[test]
    fn only_reject_a_confirmed_mismatch_on_the_same_path_and_revision() {
        let id = (0x388d, 2);
        let key = engine::key(id);
        let e = engine::config(&key).endpoints.remove(0);
        let mut cache = Rejections::default();
        let mut timeouts = 0;
        assert!(
            e.replay(
                id,
                &key,
                "",
                || panic!("timeout cannot reject a device"),
                |_, _, _, _| {
                    timeouts += 1;
                    None
                }
            )
            .is_none()
        );
        assert_eq!(timeouts, 2);
        let mut raw = vec![0; 32];
        raw[..4].copy_from_slice(&[32, 1, 0, 64]);
        let test = |data: &[u8], cache: &mut Rejections| {
            e.replay(
                id,
                &key,
                "",
                || cache.reject("p1".into(), 2, &e),
                |_, _, check, _| check(data).then(|| data.to_vec()),
            )
        };
        assert!(test(&raw, &mut cache).is_none());
        assert!(!cache.blocked("p1", 2, &e));
        assert!(test(&raw[..4], &mut cache).is_none());
        assert!(cache.blocked("p1", 2, &e));
        assert!(!cache.blocked("p2", 2, &e));
        assert!(!cache.blocked("p1", 3, &e));
        let mut edited = e.clone();
        edited.signature = None;
        assert!(!cache.blocked("p1", 2, &edited));
        raw[5..9].copy_from_slice(&[76, 70, 50, 1]);
        cache.0.clear();
        let _ = test(&raw, &mut cache);
        assert!(!cache.blocked("p1", 2, &e));
        let mut echo = [0u8; 32];
        echo[..2].copy_from_slice(&[32, 1]);
        echo[31] = 33;
        assert!(test(&echo, &mut cache).is_none());
        assert!(cache.blocked("p1", 2, &e));
    }
    #[test]
    fn sonix_device_info_after_silence_needs_both_pages() {
        for (pid, size) in [(0xfefd, 33), (0xfef9, 65), (0xfefa, 65)] {
            let id = (0x0c45, pid);
            let key = engine::key(id);
            let e = engine::config(&key)
                .endpoints
                .into_iter()
                .find(|e| e.matches(3, (0xff60, 97), (size, size, 0)))
                .unwrap();
            assert!(!e.matches(3, (0xff60, 97), (size, 32, 0)));
            let read = |bad_page: bool| {
                let mut count = 0;
                let value = e.replay(
                    id,
                    &key,
                    "",
                    || panic!("unexpected signature check"),
                    |q, _, accept, _| {
                        count += 1;
                        if count <= 2 {
                            assert_eq!(q.len(), usize::from(size));
                            assert_eq!(&q[..3], &[0, 32, 1]);
                            assert_eq!(q[32], 33);
                            return None;
                        }
                        let page = if count == 3 { 0 } else { 24 };
                        assert_eq!(&q[..5], &[0, 170, 16, 24, page]);
                        let mut r = vec![0; usize::from(size - 1)];
                        r[..4].copy_from_slice(&[85, 16, 24, if bad_page { 0 } else { page }]);
                        if page == 0 {
                            r[25] = 67;
                            r[26] = 1;
                        }
                        accept(&r).then_some(r)
                    },
                );
                assert_eq!(count, 4);
                value
            };
            let row = read(false).unwrap();
            assert_eq!((row.percent, row.charging), (67, true));
            assert!(read(true).is_none());
        }
    }

    #[test]
    fn lofree_legacy_and_extended_frames_check_band_flags_padding_and_sum() {
        let wire = engine::report_by_id("388D:0002", "Flow").unwrap();
        let mut r = [0u8; 32];
        r[..9].copy_from_slice(&[32, 1, 0, 15, 1, 76, 70, 50, 1]);
        let seal = |r: &mut [u8; 32]| {
            r[31] = r[..31].iter().copied().fold(0, u8::wrapping_add);
        };
        seal(&mut r);
        assert_eq!(wire.decode(&r), Reading::new(15, false));
        for (level, band) in [(0, 2), (5, 2), (6, 1), (20, 1), (21, 0), (100, 0)] {
            for flag in [0, 100, 101, 102] {
                r[3] = level;
                r[9..13].copy_from_slice(&[80, 1, flag, band]);
                seal(&mut r);
                let v = wire.decode(&r).unwrap();
                assert_eq!(
                    (v.percent, v.charging, v.low),
                    (level, flag == 100, band > 0)
                );
                assert_eq!(v.full, (flag != 0).then_some(flag == 102));
            }
        }
        for i in [3, 8, 9, 10, 11, 12, 13, 30, 31] {
            let mut bad = r;
            bad[i] += 1;
            if i != 31 {
                seal(&mut bad);
            }
            assert!(wire.decode(&bad).is_none(), "offset {i}");
        }
    }

    #[test]
    fn fields_and_signatures() {
        let read = |k, r: &[u8]| engine::report_by_id("3434:08A0", k).unwrap().decode(r);
        for r in [
            [164, 72, 255, 255, 0, 4, 0],
            [164, 0, 0, 0, 0, 0, 0],
            [255, 50, 0, 0, 0, 0, 0],
        ] {
            assert!(read("QMK", &r).is_none())
        }
        assert!(read("ZMK", &[167, 49, 0, 0]).is_none());
        assert_eq!(
            read("QMK", &[164, 72, 160, 15, 0, 4, 0]),
            Reading::new(72, false).map(|v| v.voltage(4000))
        );
        assert_eq!(
            read("QMK", &[164, 60, 216, 14, 1, 2, 1]),
            Reading::new(60, true).map(|v| v.voltage(3800))
        );
        let mut r = vec![0; 64];
        r[..2].copy_from_slice(&[180, 6]);
        r[20] = 203;
        let d = run(0xd062, 0xffc1, |q, _| {
            assert_eq!(q, [179, 6]);
            Some(r.clone())
        })
        .unwrap();
        assert_eq!((d.percent, d.charging), (75, true));
        r[20] = 255;
        assert!(run(0xd062, 0xffc1, |_, _| Some(r.clone())).is_none());
    }
    #[test]
    fn strict_shapes() {
        for (pid, u, size, ok) in [
            (0xd030, (140, 1), (0, 0, 1001), true),
            (0xd030, (140, 1), (0, 0, 15), false),
            (0xd029, (0xffc1, 1), (64, 64, 0), true),
            (0xd026, (0xffc1, 1), (65, 65, 0), false),
            (0xd026, (0xff60, 97), (33, 33, 0), true),
            (0xd038, (0xff0a, 1), (65, 65, 0), true),
            (0xd038, (0xff0a, 1), (64, 65, 0), false),
            (0xd038, (0xffc1, 1), (65, 65, 0), false),
        ] {
            let cfg = engine::config(&engine::key((0x3434, pid)));
            let c = crate::hid::RequestInterface {
                iface: 0,
                page: u.0,
                usage: u.1,
                sizes: size,
            };
            assert_eq!(
                cfg.endpoints
                    .iter()
                    .any(|e| e.request_matches(&c, std::slice::from_ref(&c))),
                ok
            )
        }
    }
    #[test]
    fn model_lookup_and_cable() {
        for (pid, n) in [
            (0x620u16, "M3 mini"),
            (0x621, "M4"),
            (0x622, "M3 mini"),
            (0x624, "M6"),
            (0x7a0, "M3"),
        ] {
            let d = run(0xd038, 0xff0a, |q, _| {
                let mut r = vec![0; 13];
                r[0] = q[1];
                r[3] = q[4];
                match (q[1], q[4], q[64]) {
                    (1, 1, 30) => r[6] = 99,
                    (65, 1, 222) => {
                        r[5] = 1;
                        r[6] = 75
                    }
                    (64, 0, 224) => r[4..6].copy_from_slice(&pid.to_le_bytes()),
                    _ => panic!(),
                }
                Some(r)
            })
            .unwrap();
            assert_eq!(d.name, format!("Keychron {n} 4K"));
            assert_eq!(
                (d.percent, d.charging, d.via.as_str()),
                (75, true, WIRELESS)
            )
        }
        let mut r = vec![0; 13];
        r[0] = 1;
        r[3] = 1;
        r[6..8].copy_from_slice(&0x362du16.to_le_bytes());
        r[11] = 54;
        let cable = |r: Vec<u8>| run(0xd09d, 0xff0a, |q, _| (q[1] == 1).then(|| r.clone()));
        assert!(cable(r.clone()).is_none());
        r[5] = 8;
        assert_eq!(cable(r.clone()).unwrap().via, super::super::CABLE);
        r[11] = 0;
        assert!(cable(r.clone()).is_none());
        r[0] = 65;
        r[11] = 55;
        let d = run(0xd05a, 0xff0a, |q, _| (q[1] == 65).then(|| r.clone())).unwrap();
        assert_eq!(d.percent, 55);
        assert_eq!(d.name, "Keychron mouse");
    }
}
