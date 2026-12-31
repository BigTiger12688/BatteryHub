//! Scheduled HID reads with configurable collection, validation and part layout.
mod reconnect;
#[cfg(test)]
use super::profile_policy::SHARED;
use super::{
    Device, ignored, lengths, opaque,
    profile_policy::{self, SharedInput},
    query,
};
use crate::Component;
use crate::energy::ChargeWatch;
use crate::idle::QueryPlan;
use std::sync::Arc;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

pub(super) fn reserved(vid: u16, pid: u16) -> bool {
    profile_policy::scheduled_or_excluded((vid, pid))
}
pub(crate) fn scheduled_key(key: &str) -> bool {
    profile_policy::active()
        .inputs
        .values()
        .any(|d| key.starts_with(&d.spec.identity))
}
impl SharedInput {
    // A composite receiver can expose several collections with the same
    // usage but different report sizes. Only a proven mismatch may be
    // excluded. A missing descriptor leaves ownership unresolved (None).
    fn single_candidate<T>(
        &self,
        candidates: &[T],
        partial: bool,
        mut sizes: impl FnMut(&T) -> Option<(u16, u16, u16)>,
    ) -> Option<bool> {
        if partial {
            return None;
        }
        if candidates.len() == 1 {
            return Some(true);
        }
        let mut found = false;
        for candidate in candidates {
            let sizes = sizes(candidate)?;
            if self.accepts(self.product.0, self.product.1, self.collection, sizes) {
                if found {
                    return Some(false);
                }
                found = true;
            }
        }
        Some(found)
    }

    fn attach(&self, reading: Device, personal: bool) -> Device {
        let mut device = reading.with_product(self.product);
        if personal {
            // Retain the receiver identity for history and input tracking,
            // without applying the deleted factory rule to the personal decoder.
            device.library_id = None;
            // Shared receivers use a stable scheduled key rather than
            // custom:<id>. Do not inherit the library curve through input_id.
            device.calibration.get_or_insert_with(Default::default);
        }
        device
    }

    fn accepts(&self, vid: u16, pid: u16, usage: (u16, u16), sizes: (u16, u16, u16)) -> bool {
        (vid, pid) == self.product
            && usage == self.collection
            && sizes.0 == self.report.1
            && usize::from(sizes.1) == self.output.len()
    }
    fn detail(&self, r: &[u8], d: &mut Device) {
        if let Some((label, i, max)) = &self.spec.detail
            && let Some(v) = r.get(*i)
            && v <= max
        {
            d.detail = format!("{label} {v}");
        }
    }
    fn decode(&self, r: &[u8], key: &str) -> Option<Device> {
        if !self.valid_frame(r) {
            return None;
        }
        let mut d = Device {
            key: key.into(),
            name: self.name.clone(),
            via: self.via.into(),
            kind: self.kind.clone(),
            connected: false,
            ..Device::default()
        };
        let report =
            super::engine::report_by_id(&super::engine::key(self.product), &self.template)?;
        for part in &report.frames {
            // Keep the frame's header, checksum and explicit global limits.
            // An absent cell need not supply a valid percentage or voltage.
            if !part.accepts(r) {
                return None;
            }
            let name = part.label.clone()?;
            if !part.online(r) {
                d.batteries.push(Component {
                    name,
                    percent: -1,
                    online: false,
                    ..Default::default()
                });
                continue;
            }
            let value = part.fields(r)?;
            d.batteries.push(Component {
                name,
                low_signal: value.low,
                millivolts: value.mv.into(),
                percent: value.percent.into(),
                charging: value.charging,
                muted: part.muted(r),
                online: true,
                full_signal: value.full.is_some(),
                full: value.full.unwrap_or(false),
                ..Default::default()
            });
        }
        d.battery_summary = crate::BatterySummary::FirstLowest;
        d.summarize_batteries();
        d.connected = d.percent >= 0;

        self.detail(r, &mut d);
        Some(d)
    }
}
pub fn receiver_interval() -> Duration {
    profile_policy::active()
        .inputs
        .values()
        .map(|d| super::custom::shared_interval(d))
        .min()
        .unwrap_or(Duration::from_secs(60))
}
pub fn poll_scheduled() -> Vec<Device> {
    ReceiverSchedule::default().poll(&QueryPlan::default(), true)
}

/// Track each physical receiver independently, including devices with the
/// same VID:PID. A skipped round is neither a new sample nor a disconnect.
#[derive(Default)]
pub struct ReceiverSchedule {
    attempts: BTreeMap<String, (Instant, Duration)>,
    links: BTreeMap<String, Receiver>,
    selected: BTreeMap<(u16, u16), Decoder>,
}

struct Port<'a> {
    info: &'a hidapi::DeviceInfo,
    key: String,
    layout: std::cell::OnceCell<Option<(u16, u16, u16)>>,
}
impl Port<'_> {
    fn sizes(&self) -> Option<(u16, u16, u16)> {
        *self.layout.get_or_init(|| lengths(self.info))
    }
}

// Keep only the decoders for receivers in the last complete inventory. A
// settings write or a different product's edit must not force a USB request.
#[derive(PartialEq, Eq)]
struct Decoder {
    template: super::models::Wire,
    custom: Option<super::custom::PollOverride>,
}

// Capture independent state changes as well as the minimum percentage.
// A small voltage fluctuation is not a new link or charge state.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Signal {
    online: bool,
    percent: i32,
    charging: bool,
    low: bool,
    full: bool,
    full_signal: bool,
    muted: bool,
    status: String,
    level: String,
}
pub(super) type Levels = Vec<Signal>;
pub(super) fn levels(d: &Device) -> Levels {
    std::iter::once(Signal {
        online: d.connected,
        percent: d.percent,
        charging: d.charging,
        low: d.low_signal,
        full: d.full,
        full_signal: d.full_signal,
        muted: false,
        status: if d.asleep {
            "sleeping".into()
        } else if !d.connected && d.batteries.is_empty() && d.percent < 0 {
            "offline".into()
        } else {
            String::new()
        },
        level: d.level.clone(),
    })
    .chain(d.batteries.iter().map(|b| Signal {
        online: b.online,
        percent: b.percent,
        charging: b.charging,
        low: b.low_signal,
        full: b.full,
        full_signal: b.full_signal,
        muted: b.muted,
        status: b.status.clone(),
        level: b.level.clone(),
    }))
    .collect()
}

pub(super) fn urgent(levels: &[Signal]) -> bool {
    levels.iter().any(|s| {
        s.online
            && (s.charging
                || s.low
                || matches!(s.status.as_str(), "unknown" | "error")
                || (s.status != "sleeping" && !(0..=100).contains(&s.percent)))
    })
}

// Only hints in the receiver's old input queue are filtered. The completed
// exchange still reports every field and resets stability on any change.
fn wake_on_hint(last: &[Signal], next: &[Signal], watch: ChargeWatch) -> bool {
    if watch == ChargeWatch::Auto {
        return last != next;
    }
    // A personal decoder may expose the charge flag as a status as well.
    let charge_state = |s: &str| matches!(s, "" | "normal" | "charging" | "full");
    last.len() != next.len()
        || last.iter().zip(next).any(|(a, b)| {
            let charge_label = (a.charging != b.charging || a.full != b.full)
                && charge_state(&a.status)
                && charge_state(&b.status);
            a.online != b.online
                || a.percent != b.percent
                || a.low != b.low
                || a.full_signal != b.full_signal
                || a.muted != b.muted
                || a.level != b.level
                || (a.status != b.status && !charge_label)
        })
}

struct Receiver {
    device: hidapi::HidDevice,
    input: Arc<SharedInput>,
    api: std::sync::Weak<hidapi::HidApi>,
    revision: u64,
    epoch: u64,
    last: Levels,
    reconnect: reconnect::Reconnect,
    stable: super::session::Stability<Levels>,
    gap: Duration,
    wake: bool,
    adaptive: bool,
    charge_watch: ChargeWatch,
    personal: bool,
}
impl Receiver {
    fn current(&self) -> bool {
        self.epoch == super::discovery::generation()
            && self.revision == super::custom::native::revision()
            && self.api.strong_count() != 0
    }
    // An unsolicited frame can be old or belong to a previous transaction.
    // Use it as a hint only. A fresh, validated exchange supplies the reading.
    fn hint(&mut self, key: &str) -> bool {
        if !self.current() || !self.adaptive || self.wake {
            return false;
        }
        if !self.last.iter().any(|s| s.online) && crate::activity::busy(self.input.product) {
            self.wake = true;
            return true;
        }
        let mut buf = [0; 1024];
        for _ in 0..8 {
            match self.device.read_timeout(&mut buf, 0) {
                Ok(0) => {
                    self.reconnect.drained(Instant::now());
                    break;
                }
                Err(_) => {
                    self.reconnect = Default::default();
                    self.gap = self.gap.min(super::traffic::STABLE_LIMIT);
                    break;
                }
                Ok(n) => {
                    let row = if self.personal {
                        super::custom::override_for(&self.input)
                            .and_then(|p| p.decode(&buf[..n], key))
                    } else {
                        self.input.decode(&buf[..n], key)
                    };
                    if let Some(next) = row.map(|r| levels(&r))
                        && wake_on_hint(&self.last, &next, self.charge_watch)
                    {
                        self.reconnect.hint(&next);
                        self.wake = true;
                        return true;
                    }
                }
            }
        }
        false
    }
}
impl ReceiverSchedule {
    fn refresh_rule(&self, pair: (u16, u16), refresh: &super::Refresh, decoder: &Decoder) -> bool {
        refresh.includes(pair) || self.selected.get(&pair).is_some_and(|old| old != decoder)
    }

    // The first ownership lookup loads personal profiles and may advance
    // the rules revision, even in a one-shot CLI scan. Do this before taking
    // the batch stamp, without loading the store for an empty inventory.
    fn batch_stamp<T>(
        first: Option<(u16, u16)>,
        resolve: impl FnOnce((u16, u16)) -> bool,
        capture: impl FnOnce() -> T,
    ) -> T {
        if let Some(pair) = first {
            resolve(pair);
        }
        capture()
    }

    // A discarded inventory (including uncached enumeration on systems without
    // a HID watcher) invalidates handles, not the previous poll deadline.
    // Hotplug, manual refresh and configuration changes already supply force.
    fn wake_due(
        current: bool,
        wake: bool,
        attempt: Option<&(Instant, Duration)>,
        now: Instant,
    ) -> bool {
        current
            && wake
            && attempt.is_some_and(|(at, base)| now.saturating_duration_since(*at) >= *base)
    }

    pub fn wake_requested(&mut self) -> bool {
        let now = Instant::now();
        self.links.iter_mut().any(|(key, link)| {
            // Do not turn a stream of duplicate inputs or a noisy composite
            // interface into a 200 ms query loop. Latch hints until eligible.
            link.hint(key);
            Self::wake_due(link.current(), link.wake, self.attempts.get(key), now)
        })
    }
    // Charging stays exempt from general adaptive backoff. Keep listening
    // from the first charging reply, before the post-poll budget can grant
    // a longer deadline. A hint still has to pass wake_due's base interval.
    fn charge_hints(
        key: &str,
        plan: &QueryPlan,
        policy: crate::energy::PowerPolicy,
        last: &[Signal],
    ) -> bool {
        plan.exempt(key)
            && policy.mode == crate::energy::Mode::Adaptive
            && last.iter().any(|s| s.online && s.charging)
            && !super::traffic::is_passive(key, policy)
    }
    fn gap(&self, key: &str, base: Duration, plan: &QueryPlan) -> Duration {
        if let Some(gap) = plan.charge_gap(key, base) {
            return gap;
        }
        if plan.exempt(key) {
            return base;
        }
        let normal = plan.interval(key, base);
        self.links
            .get(key)
            .filter(|l| l.current() && l.adaptive)
            .map_or(normal, |link| normal.max(link.gap))
    }
    pub fn next_due(&self, fallback: Instant, plan: &QueryPlan) -> Instant {
        self.next_due_after(Instant::now(), fallback, plan)
    }
    // A sibling can become due while another receiver waits for a response.
    // The caller clamps past deadlines to its non-spinning retry floor.
    pub fn next_due_after(&self, started: Instant, fallback: Instant, plan: &QueryPlan) -> Instant {
        self.attempts
            .iter()
            .map(|(key, (at, base))| *at + self.gap(key, *base, plan))
            .filter(|t| *t > started)
            .fold(fallback, Instant::min)
    }
    fn eligible(
        &self,
        key: &str,
        now: Instant,
        base: Duration,
        plan: &QueryPlan,
        force: bool,
    ) -> bool {
        force
            || self.attempts.get(key).is_none_or(|(last, previous)| {
                *previous != base
                    || now.saturating_duration_since(*last) >= self.gap(key, base, plan)
            })
    }
    fn due(
        &mut self,
        key: &str,
        now: Instant,
        base: Duration,
        plan: &QueryPlan,
        force: bool,
    ) -> bool {
        if !self.eligible(key, now, base, plan, force) {
            return false;
        }
        self.attempts.insert(key.into(), (now, base));
        true
    }
    // Admission also throttles failed opens. For an actual exchange, count
    // from dispatch instead: opening a handle or yielding to foreground input
    // can consume the entire interval before we send a single byte.
    fn dispatched(&mut self, key: &str, at: Instant) {
        if let Some((last, _)) = self.attempts.get_mut(key) {
            *last = at;
        }
    }
    fn interrupted(&mut self, key: String) -> Device {
        // A busy interface is not proof of disconnection. Keep the deadline
        // so a sharing violation cannot spin up a tight retry loop.
        self.links.remove(&key);
        Device::unavailable(key)
    }
    // Missing descriptor data is not a change of decoder. Keep the last
    // selected rule and never switch queries based on a partial inventory.
    fn unresolved(
        &mut self,
        key: String,
        now: Instant,
        default: Duration,
        plan: &QueryPlan,
        refresh: bool,
    ) -> Device {
        let base = self.attempts.get(&key).map_or(default, |&(_, base)| base);
        if self.due(&key, now, base, plan, refresh) {
            self.interrupted(key)
        } else {
            Device {
                key,
                replayed: true,
                ..Default::default()
            }
        }
    }
    fn unavailable(&mut self) -> Vec<Device> {
        // Discovery failed. There is no evidence of removal and no usable
        // handle until enumeration recovers. Keep the last poll deadlines.
        self.links.clear();
        self.attempts
            .keys()
            .cloned()
            .map(Device::unavailable)
            .collect()
    }
    pub fn poll(&mut self, plan: &QueryPlan, force: bool) -> Vec<Device> {
        self.poll_changes(plan, force.into())
    }
    pub fn poll_changes(&mut self, plan: &QueryPlan, refresh: super::Refresh) -> Vec<Device> {
        let hardware = super::discovery::hotplug_revision();
        let mut present = BTreeSet::new();
        let mut selected = BTreeMap::new();
        let Ok(api) = super::discovery::api() else {
            return self.unavailable();
        };
        let inventory = super::discovery::generation();
        self.links
            .retain(|_, link| link.current() && std::ptr::eq(link.api.as_ptr(), &*api));
        let mut out = vec![];
        // Walk the current inventory once. Unattached products need no
        // template, transaction lock or policy lookup.
        let registry = profile_policy::active();
        let mut attached = BTreeMap::new();
        for info in api.device_list() {
            let pair = (info.vendor_id(), info.product_id());
            let Some(input) = registry.inputs.get(&pair) else {
                continue;
            };
            if (info.usage_page(), info.usage()) == input.collection
                && !super::safety::blocked(info)
            {
                attached
                    .entry(pair)
                    .or_insert_with(|| (input, Vec::new()))
                    .1
                    .push(Port {
                        info,
                        key: format!("{}{}", input.spec.identity, opaque(info.path().to_bytes())),
                        layout: Default::default(),
                    });
            }
        }
        // Preserve the original inventory through lazy profile loading. A
        // second receiver cannot adopt a newer generation on the old list.
        let stamp = Self::batch_stamp(
            attached.keys().next().copied(),
            super::custom::replaced,
            super::discovery::ReadStamp::capture,
        );
        if hardware != super::discovery::hotplug_revision()
            || inventory != super::discovery::generation()
            || !Arc::ptr_eq(&registry, &profile_policy::active())
        {
            return self.unavailable();
        }
        let mut partial = BTreeSet::new();
        for entry in super::discovery::unavailable(&api) {
            let (vid, pid) = entry.product;
            let Some(input) = registry.inputs.get(&entry.product) else {
                continue;
            };
            if input.collection != entry.collection
                || ignored(vid, pid)
                || super::custom::replaced(entry.product)
            {
                continue;
            }
            partial.insert(entry.product);
            let key = format!("{}{:016x}", input.spec.identity, entry.token);
            if self.attempts.contains_key(&key)
                && (!super::custom::native::disabled(entry.product)
                    || super::custom::override_for(input).is_some())
            {
                present.insert(key.clone());
                out.push(Device::unavailable(key));
            }
        }
        for ((vid, pid), (input, receivers)) in attached {
            if ignored(vid, pid) || super::custom::replaced(input.product) {
                continue;
            }
            let guard = profile_policy::reserve(input.product);
            let mut custom = super::custom::override_for(input);
            if custom.is_some() {
                let now = Instant::now();
                let force = refresh.includes(input.product);
                let probe = std::cell::OnceCell::new();
                let single =
                    input.single_candidate(&receivers, partial.contains(&input.product), |port| {
                        if let Some(size) = super::discovery::cached_lengths(port.info, &api) {
                            return Some(size);
                        }
                        let due = *probe.get_or_init(|| {
                            receivers.iter().any(|p| {
                                self.attempts.get(&p.key).is_none_or(|&(_, base)| {
                                    self.eligible(&p.key, now, base, plan, force)
                                })
                            })
                        });
                        (guard.is_ok() && due && stamp.current())
                            .then(|| port.sizes())
                            .flatten()
                    });
                match single {
                    Some(true) => (),
                    Some(false) => custom = None,
                    None => {
                        let period = super::custom::selected_interval(input, custom.as_ref());
                        for port in receivers {
                            present.insert(port.key.clone());
                            out.push(self.unresolved(port.key, now, period, plan, force));
                        }
                        if let Some(previous) = self.selected.remove(&input.product) {
                            selected.insert(input.product, previous);
                        }
                        continue;
                    }
                }
            }
            // A shared personal decoder owns this scheduled read. Hiding the
            // factory rule must not disable its transport or start a second poller.
            if custom.is_none() && super::custom::native::disabled(input.product) {
                continue;
            }
            let interval = super::custom::selected_interval(input, custom.as_ref());
            let timeout = custom.as_ref().map_or_else(
                || super::engine::timeout(input.product, 750),
                |rule| rule.timeout(),
            );
            let Some(template) =
                super::engine::report_by_id(&super::engine::key(input.product), &input.template)
            else {
                continue;
            };
            let decoder = Decoder { template, custom };
            let force = self.refresh_rule(input.product, &refresh, &decoder);
            let custom = &decoder.custom;
            let request = custom
                .as_ref()
                .and_then(|rule| rule.request())
                .unwrap_or(&decoder.template.request);
            for mut port in receivers {
                let info = port.info;
                if !stamp.current() {
                    return self.unavailable();
                }
                let key = std::mem::take(&mut port.key);
                present.insert(key.clone());
                let policy = custom
                    .as_ref()
                    .map(|r| r.policy())
                    .or_else(|| super::custom::policy_for_id(&super::engine::key(input.product)))
                    .unwrap_or_default();
                let limit = super::traffic::adaptive_limit(&key, policy);
                // A personal decoder sharing this transport follows its own
                // power policy. Fixed and Normal always respect the chosen period.
                let adaptive = limit.is_some();
                let mut hinted = false;
                // A previous receiver may have spent its full timeout waiting.
                // Admit each sibling against the clock when we reach it.
                let start = Instant::now();
                if let Some(link) = self.links.get_mut(&key) {
                    hinted =
                        Self::wake_due(link.current(), link.wake, self.attempts.get(&key), start);
                    let reset = !adaptive || force || link.personal != custom.is_some();
                    if reset {
                        link.reconnect = Default::default();
                    }
                    if reset || hinted {
                        link.gap = interval;
                        link.stable = Default::default();
                    }
                    link.adaptive = adaptive || Self::charge_hints(&key, plan, policy, &link.last);
                    link.charge_watch = policy.charge_watch;
                    link.personal = custom.is_some();
                }
                let effective = self.gap(&key, interval, plan);
                crate::energy::cadence(&key, interval, effective);
                if guard.is_err() {
                    // Do not spin on a latched wake hint while a foreground
                    // operation owns this interface. Leave the attempt due.
                    if self.eligible(&key, start, interval, plan, force || hinted) {
                        self.links.remove(&key);
                        out.push(Device::deferred(key));
                    } else {
                        out.push(Device {
                            key,
                            replayed: true,
                            ..Default::default()
                        });
                    }
                    continue;
                }
                if !self.due(&key, start, interval, plan, force || hinted) {
                    if self
                        .attempts
                        .get(&key)
                        .is_some_and(|(at, _)| start.saturating_duration_since(*at) >= interval)
                    {
                        crate::energy::deferred(&key, interval);
                    }
                    out.push(Device {
                        key,
                        replayed: true,
                        ..Default::default()
                    });
                    continue;
                }
                let Some(size) = port.sizes() else {
                    out.push(self.interrupted(key));
                    continue;
                };
                if !input.accepts(vid, pid, (info.usage_page(), info.usage()), size) {
                    continue;
                }
                if !stamp.current() || ignored(vid, pid) {
                    out.push(self.interrupted(key));
                    continue;
                }
                let _batch = super::traffic::known(input.product, &key, policy);
                if !super::traffic::reserve() {
                    self.links.remove(&key);
                    out.push(Device::deferred(key));
                    continue;
                }
                let mut receiver = match self.links.remove(&key) {
                    Some(link)
                        if link.current()
                            && std::ptr::eq(link.api.as_ptr(), &*api)
                            && super::session::ready(&link.device) =>
                    {
                        link
                    }
                    _ => {
                        let Ok(device) = crate::hid::access::open(info, &api) else {
                            out.push(self.interrupted(key));
                            continue;
                        };
                        Receiver {
                            device,
                            input: input.clone(),
                            api: std::sync::Arc::downgrade(&api),
                            revision: super::custom::native::revision(),
                            epoch: super::discovery::generation(),
                            last: vec![],
                            reconnect: Default::default(),
                            stable: Default::default(),
                            gap: interval,
                            wake: false,
                            adaptive,
                            charge_watch: policy.charge_watch,
                            personal: custom.is_some(),
                        }
                    }
                };
                if !stamp.current() || !receiver.current() {
                    out.push(self.interrupted(key));
                    continue;
                }
                receiver.wake = false;
                crate::energy::observe(&key, crate::energy::Event::Query);
                self.dispatched(&key, Instant::now());
                let reply = query(&receiver.device, request, timeout, |r| match custom {
                    Some(rule) => rule.decode(r, &key).map(|mut d| {
                        input.detail(r, &mut d);
                        d
                    }),
                    None => input.decode(r, &key),
                });
                if !stamp.current() || !receiver.current() || ignored(vid, pid) {
                    out.push(self.interrupted(key));
                    continue;
                }
                if let Some(reading) = reply {
                    super::traffic::finish_device(Some(&key), Some(&reading));
                    receiver.last = levels(&reading);
                    receiver.adaptive =
                        adaptive || Self::charge_hints(&key, plan, policy, &receiver.last);
                    receiver
                        .stable
                        .observe(receiver.last.clone(), urgent(&receiver.last));
                    // Keep the ordinary safety net until independent wake
                    // reports have been confirmed for every component.
                    let covered = receiver.reconnect.confirmed(
                        &receiver.last,
                        Instant::now(),
                        Duration::from_millis(timeout),
                    );
                    let ceiling = if adaptive && covered {
                        super::traffic::offline_limit(&key, policy)
                    } else {
                        limit
                    };
                    receiver.gap = receiver.stable.gap(interval, ceiling);
                    if receiver.current() {
                        self.links.insert(key.clone(), receiver);
                    }
                    crate::energy::cadence(&key, interval, self.gap(&key, interval, plan));
                    out.push(
                        input
                            .attach(reading, custom.is_some())
                            .with_hid_identity(info),
                    );
                } else {
                    crate::energy::observe(&key, crate::energy::Event::Failed);
                }
            }
            selected.insert(input.product, decoder);
        }
        if !stamp.current() {
            // A partial list is not evidence that the missing devices detached.
            return self.unavailable();
        }
        self.attempts.retain(|k, _| present.contains(k));
        self.links.retain(|k, _| present.contains(k));
        self.selected = selected;
        out
    }
}

#[cfg(test)]
mod lifecycle;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_one_query_does_not_wake_other_scheduled_receivers() {
        let mut schedule = ReceiverSchedule::default();
        let background = super::super::Refresh::default();
        let explicit = super::super::Refresh::from(true);
        let a = (1, 2);
        let b = (3, 4);
        let decoder = |byte| Decoder {
            template: super::super::models::Wire {
                transport: None,
                collection: (0xff00, 1),
                request: vec![1, byte],
                frames: Vec::new(),
            },
            custom: None,
        };
        schedule.selected.insert(a, decoder(4));
        schedule.selected.insert(b, decoder(6));
        assert!(!schedule.refresh_rule(a, &background, &decoder(4)));
        assert!(schedule.refresh_rule(a, &background, &decoder(5)));
        assert!(!schedule.refresh_rule(b, &background, &decoder(6)));
        assert!(schedule.refresh_rule(b, &explicit, &decoder(6)));
    }
    #[test]
    fn indexed_receivers_and_exclusions_match_all_schedules() {
        for item in SHARED.iter() {
            assert!(Arc::ptr_eq(
                item,
                &super::super::profile_policy::shared(item.product).unwrap()
            ));
            for pair in &item.spec.exclude {
                assert!(super::super::profile_policy::excluded(
                    super::super::models::pair(pair).unwrap()
                ));
            }
        }
        assert!(super::super::profile_policy::shared((0, 0)).is_none());
    }
    #[test]
    fn busy_collection_preserves_age_and_does_not_retry_until_due() {
        use crate::monitor::{Feed, Monitor};
        let mut schedule = ReceiverSchedule::default();
        let mut m = Monitor::default();
        let key = format!("{}busy", target().spec.identity);
        let at = Instant::now();
        let gap = Duration::from_secs(30);
        let plan = QueryPlan::default();
        m.receive(Feed::Scheduled, vec![decode(&sample(), &key).unwrap()], 100);
        assert!(schedule.due(&key, at, gap, &plan, false));
        m.receive(
            Feed::Scheduled,
            vec![schedule.interrupted(key.clone())],
            130,
        );
        assert_eq!(m.devices[0].cached_at, Some(100));
        assert!(!m.devices[0].live());
        assert!(!schedule.due(&key, at + Duration::from_secs(1), gap, &plan, false));
        assert!(schedule.due(&key, at + gap, gap, &plan, false));
    }
    #[test]
    fn expired_inventory_does_not_bypass_poll_deadlines() {
        let mut schedule = ReceiverSchedule::default();
        let plan = QueryPlan::default();
        let start = Instant::now();
        let period = Duration::from_secs(60);
        assert!(schedule.due("rx", start, period, &plan, false));
        for second in 1..60 {
            let now = start + Duration::from_secs(second);
            let hint = ReceiverSchedule::wake_due(false, true, schedule.attempts.get("rx"), now);
            assert!(!schedule.due("rx", now, period, &plan, hint));
        }
        let at = start + period;
        let last = schedule.attempts.get("rx");
        assert!(!ReceiverSchedule::wake_due(false, true, last, at));
        assert!(!ReceiverSchedule::wake_due(true, false, last, at));
        assert!(ReceiverSchedule::wake_due(true, true, last, at));
        assert!(schedule.due("rx", at, period, &plan, false));
        // A real reinsertion still reads immediately.
        assert!(schedule.due("rx", at + Duration::from_secs(1), period, &plan, true));
    }

    #[test]
    fn failed_discovery_is_not_an_empty_inventory_or_a_new_sample() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let mut schedule = ReceiverSchedule::default();
        let now = Instant::now();
        let key = format!("{}inventory", target().spec.identity);
        let base = Duration::from_secs(3);
        let plan = QueryPlan::default();
        assert!(schedule.due(&key, now, base, &plan, false));
        m.receive(Feed::Scheduled, vec![decode(&sample(), &key).unwrap()], 100);
        for t in [103, 106] {
            m.receive(Feed::Scheduled, schedule.unavailable(), t);
            assert_eq!(m.devices[0].cached_at, Some(100));
            assert!(!m.devices[0].presentation().live());
            assert!(m.devices[0].connected && !m.devices[0].live());
            assert!(!m.needs_confirmation(Feed::Scheduled));
        }
        assert!(schedule.due(&key, now + base, base, &plan, false));
        for t in [109, 112] {
            m.receive(Feed::Scheduled, vec![], t);
        }
        assert!(!m.devices[0].connected);
    }

    #[test]
    fn individual_status_changes_wake_a_stable_receiver_without_resetting_on_voltage_noise() {
        let mut d = Device {
            percent: 75,
            batteries: vec![
                Component {
                    percent: 75,
                    ..Default::default()
                },
                Component {
                    percent: 89,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let same = levels(&d);
        d.batteries[1].millivolts += 1;
        assert!(same == levels(&d));
        for mut part in [
            Component {
                muted: true,
                ..Default::default()
            },
            Component {
                status: "sleeping".into(),
                ..Default::default()
            },
            Component {
                status: "error".into(),
                ..Default::default()
            },
            Component {
                full_signal: true,
                ..Default::default()
            },
            Component {
                full: true,
                ..Default::default()
            },
            Component {
                low_signal: true,
                ..Default::default()
            },
            Component {
                level: "coarse".into(),
                ..Default::default()
            },
        ] {
            part.percent = 89;
            d.batteries[1] = part;
            assert!(same != levels(&d));
        }
    }

    #[test]
    fn a_sleeping_slot_is_not_a_missing_live_reading() {
        let mut d = Device {
            percent: 54,
            batteries: vec![
                Component {
                    percent: 54,
                    ..Default::default()
                },
                Component {
                    percent: -1,
                    status: "sleeping".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(!urgent(&levels(&d)));
        for status in ["error", "unknown", "normal", ""] {
            d.batteries[1].status = status.into();
            assert!(urgent(&levels(&d)));
        }
        d.batteries[1].status = "sleeping".into();
        d.batteries[0].charging = true;
        assert!(urgent(&levels(&d)));
        d.batteries[0].charging = false;
        d.batteries[0].low_signal = true;
        assert!(urgent(&levels(&d)));
    }

    #[test]
    fn a_changed_component_breaks_the_run_even_when_minimum_is_unchanged() {
        let mut d = decode(&sample(), "test").unwrap();
        let mut state = super::super::session::Stability::default();
        let base = Duration::from_secs(3);
        let limit = Some(Duration::from_secs(15));
        for _ in 0..10 {
            state.observe(levels(&d), false)
        }
        assert_eq!(state.gap(base, limit).as_secs(), 15);
        d.batteries[1].online = true;
        d.batteries[1].percent = 99;
        state.observe(levels(&d), false);
        assert_eq!(state.gap(base, limit), base);
        for _ in 0..10 {
            state.observe(levels(&d), false)
        }
        d.batteries[1].charging = true;
        state.observe(levels(&d), false);
        assert_eq!(state.gap(base, limit), base);
    }
    #[test]
    fn a_slow_sibling_cannot_skip_a_deadline_crossed_during_poll() {
        let mut schedule = ReceiverSchedule::default();
        let plan = QueryPlan::default();
        let sec = Duration::from_secs(1);
        let start = Instant::now() - sec * 5;
        let fallback = start + sec * 30;
        schedule.attempts.insert("slow".into(), (start, sec * 60));
        schedule
            .attempts
            .insert("other".into(), (start - sec * 4, sec * 5));
        assert_eq!(schedule.next_due_after(start, fallback, &plan), start + sec);
        // An already overdue, blocked rule must not cause a busy loop.
        assert_eq!(
            schedule.next_due_after(start + sec, fallback, &plan),
            fallback
        );
    }

    #[test]
    fn charging_and_idle_receivers_do_not_share_a_timer() {
        let mut schedule = ReceiverSchedule::default();
        let plan = QueryPlan::resting(&["active"]);
        let t = Instant::now();
        let mut counts = [0; 3];
        for s in 0..3600 {
            for (i, key) in ["active", "idle", "slow"].iter().enumerate() {
                if schedule.due(
                    key,
                    t + Duration::from_secs(s),
                    Duration::from_secs([3, 3, 45][i]),
                    &plan,
                    false,
                ) {
                    counts[i] += 1;
                }
            }
        }
        assert_eq!(counts, [1200, 120, 80]);
        let t = t + Duration::from_secs(3600);
        let period = Duration::from_secs(3);
        assert!(schedule.due("idle", t, period, &plan, false));
        assert!(!schedule.due("idle", t + period, period, &plan, false));
        assert!(schedule.due("idle", t + period, period, &plan, true));
        assert!(schedule.due("idle", t + period * 2, period, &QueryPlan::default(), false));
    }

    #[test]
    fn stable_charge_has_a_bounded_deadline_without_delaying_a_forced_check() {
        let mut schedule = ReceiverSchedule::default();
        let key = "charging-rx";
        let plan = QueryPlan::with_charge_gap(key, 15);
        let start = Instant::now();
        let sec = Duration::from_secs(1);
        let base = 3 * sec;
        assert!(schedule.due(key, start, base, &plan, false));
        assert_eq!(
            schedule.next_due_after(start, start + 30 * sec, &plan),
            start + 15 * sec
        );
        assert_eq!(schedule.gap("idle", base, &plan), 30 * sec);
        assert_eq!(schedule.gap(key, 45 * sec, &plan), 45 * sec);
        assert!(!schedule.due(key, start + base, base, &plan, false));
        assert!(schedule.due(key, start + base, base, &plan, true));
        assert!(!schedule.due(key, start + 15 * sec, base, &plan, false));
        assert!(schedule.due(key, start + 18 * sec, base, &plan, false));
        let urgent = QueryPlan::resting(&[key]);
        assert!(schedule.due(key, start + 21 * sec, base, &urgent, false));
    }

    #[test]
    #[ignore = "Requires a matching physical scheduled receiver"]
    fn hardware_scheduled_round_does_not_reopen_before_due() {
        let mut schedule = ReceiverSchedule::default();
        let plan = QueryPlan::resting(&[]);
        let first = schedule.poll(&plan, false);
        let before = schedule.attempts.clone();
        assert!(!before.is_empty(), "no scheduled receiver attached");
        let second = schedule.poll(&plan, false);
        assert_eq!(before, schedule.attempts);
        assert!(second.iter().all(|d| d.replayed));
        assert_eq!(before.len(), second.len());
        println!(
            "first valid responses {}, skipped endpoints {}",
            first.len(),
            second.len()
        );
        let Some((key, (first_at, base))) = before.iter().find(|(k, (_, base))| {
            *base <= Duration::from_secs(30) && first.iter().any(|d| &d.key == *k)
        }) else {
            panic!("need a responsive scheduled receiver with a period up to 30 seconds");
        };
        let deadline = *first_at + plan.interval(key, *base);
        for n in 1..=3 {
            let tick = *first_at + Duration::from_secs(n * 8);
            std::thread::sleep(tick.saturating_duration_since(Instant::now()));
            let rows = schedule.poll(&plan, false);
            assert!(rows.iter().any(|d| d.key == *key && d.replayed));
            assert_eq!(schedule.attempts.get(key), before.get(key));
        }
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        let due = schedule.poll(&plan, false);
        assert!(
            schedule
                .attempts
                .get(key)
                .is_some_and(|(t, _)| *t >= deadline)
        );
        assert!(due.iter().any(|d| d.key == *key && !d.replayed));
        let summary =
            crate::energy::report(key).expect("missing receiver communication statistics");
        assert_eq!(summary["active"], 2);
        assert_eq!(summary["failed"], 0);
        assert_eq!(summary["intervalSec"], 30);
        println!(
            "fresh receiver response after {:?}, stats {}",
            first_at.elapsed(),
            summary
        );
    }
    const VID: u16 = 0x3547;
    const RX: u16 = 0x0411;
    const CAMERA: u16 = 0x0412;
    fn target() -> Arc<SharedInput> {
        super::super::profile_policy::shared((VID, RX)).unwrap()
    }
    fn decode(r: &[u8], key: &str) -> Option<Device> {
        target().decode(r, key)
    }

    fn sample() -> [u8; 64] {
        let mut r = [0; 64];
        // Report ID is included. The 04 in the example is offset 21.
        r[..23].copy_from_slice(&[
            0x55, 0xBB, 0xDD, 0x10, 0x80, 0, 0x10, 1, 0, 0x60, 0, 0, 0, 2, 1, 0, 1, 0, 0, 0, 0, 4,
            0,
        ]);
        r
    }

    #[test]
    fn personal_decoder_keeps_the_receiver_key_without_the_factory_binding() {
        for driver in SHARED.iter() {
            let key = format!("{}sample", driver.spec.identity);
            let reading = Device {
                key: key.clone(),
                ..Default::default()
            };
            let factory = driver.attach(reading.clone(), false);
            let personal = driver.attach(reading.clone(), true);
            assert!(factory.calibration.is_none());
            assert_eq!(personal.calibration.as_deref(), Some(&Default::default()));
            let explicit = std::sync::Arc::new(crate::battery::options::Options {
                learning: false,
                ..Default::default()
            });
            let configured = driver.attach(
                Device {
                    calibration: Some(explicit.clone()),
                    ..reading
                },
                true,
            );
            assert_eq!(configured.calibration, Some(explicit));
            assert!(super::super::custom::native::rule_id(&factory).is_some());
            assert!(super::super::custom::native::rule_id(&personal).is_none());
            assert_eq!(personal.key, key);
            assert_eq!(personal.usb_id, Some(driver.product));
        }
    }

    #[test]
    fn exact_request_and_dedicated_collection() {
        assert_eq!(u32::from(target().interval_sec) * 1000, 3000);
        assert_eq!(target().output.len(), 64);
        assert_eq!(&target().output[..7], &[0x55, 0xAA, 0xDD, 0x10, 0x40, 0, 0]);
        assert!(target().output[7..].iter().all(|b| *b == 0));
        assert!(target().accepts(VID, RX, (0xFF90, 1), (64, 64, 0)));
        assert!(!target().accepts(VID, CAMERA, (0xFF90, 1), (64, 64, 0)));
        assert!(!target().accepts(VID, RX, (0xFF90, 2), (64, 64, 0)));
        assert!(!target().accepts(VID, RX, (0xFF90, 1), (63, 64, 0)));
        assert!(!target().accepts(VID, RX, (0xFF90, 1), (64, 65, 0)));
        assert!(!target().accepts(0x38A6, 1, (0xFF90, 1), (64, 64, 0)));
        assert!(super::super::matched(VID, RX));
        assert!(super::super::matched(VID, CAMERA));
    }

    #[test]
    fn sample_distinguishes_an_offline_transmitter_from_empty() {
        let d = decode(&sample(), "test").unwrap();
        assert_eq!(d.via, "2.4 GHz");
        assert_eq!(d.percent, 96);
        assert!(d.live() && !d.charging);
        assert_eq!(d.batteries.len(), 2);
        assert_eq!(
            d.batteries[0],
            Component {
                name: "TX1".into(),
                percent: 96,
                ..Default::default()
            }
        );
        assert_eq!(
            d.batteries[1],
            Component {
                name: "TX2".into(),
                percent: -1,
                online: false,
                ..Default::default()
            }
        );
        assert_eq!(d.detail, "Noise reduction 2");
        let mut r = sample();
        r[8] = 1;
        let d = decode(&r, "test").unwrap();
        assert!(d.live());
        assert_eq!(d.percent, 0);
        assert!(d.batteries[1].online);
    }

    #[test]
    fn online_bit_can_precede_the_gauge_in_a_valid_receiver_reply() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let key = format!("{}reconnect", target().spec.identity);
        let mut frame = sample();
        for (delta, online, gauge, expected) in [
            (0, 1, 66, Some(66)),
            (3, 0, 0, None),
            (6, 0, 0, None),
            (24, 1, 0, None),
            (27, 1, 66, Some(66)),
        ] {
            frame[7] = online;
            frame[9] = gauge;
            let row = target().attach(decode(&frame, &key).unwrap(), false);
            assert!(
                m.receive(Feed::Scheduled, vec![row], 1_760_000_000 + delta)
                    .is_empty()
            );
            assert_eq!(m.minimum(), expected);
            assert_eq!(m.status()["devices"][0]["low"], false);
        }
    }

    #[test]
    fn monitored_pair_rejects_rebound_without_suppressing_other_transmitter() {
        let mut tracker = crate::battery::Tracker::default();
        let mut r = sample();
        for (now, fields, flags, expected) in [
            (0, [1, 1, 40, 80], 0, 40),
            (5, [1, 1, 41, 85], 9, 40),
            (10, [0, 1, 0, 85], 0, 85),
        ] {
            r[7..11].copy_from_slice(&fields);
            r[22] = flags;
            let mut d = decode(&r, "test").unwrap();
            tracker.adjust(&mut d, now);
            assert_eq!(d.percent, expected);
            if now == 5 {
                assert!(d.batteries[0].muted && d.batteries[1].charging);
                assert_eq!(d.batteries[1].percent, 85);
            }
        }
    }

    #[test]
    fn dual_transmitters_keep_mute_and_charging_independent() {
        let mut r = sample();
        r[7..11].copy_from_slice(&[1, 1, 93, 63]);
        r[22] = 0b1001;
        let d = decode(&r, "test").unwrap();
        assert_eq!((d.percent, d.charging), (63, true));
        assert!(d.batteries[0].muted && !d.batteries[0].charging);
        assert!(!d.batteries[1].muted && d.batteries[1].charging);
        r[22] = 0b0110;
        let d = decode(&r, "test").unwrap();
        assert_eq!((d.percent, d.charging), (63, false));
        assert!(!d.batteries[0].muted && d.batteries[0].charging);
        assert!(d.batteries[1].muted && !d.batteries[1].charging);
        r[9] = 63;
        let tie = decode(&r, "test").unwrap();
        assert_eq!((tie.percent, tie.charging), (63, true));
    }

    #[test]
    fn charge_watch_filters_only_queued_charge_changes_per_transmitter() {
        let mut packet = sample();
        packet[7..11].copy_from_slice(&[1, 1, 63, 93]);
        let last = levels(&decode(&packet, "rx").unwrap());
        for mode in [ChargeWatch::Auto, ChargeWatch::Scheduled] {
            assert!(!wake_on_hint(&last, &last, mode));
        }
        for bit in [0b0100, 0b1000] {
            packet[22] = bit;
            let reading = decode(&packet, "rx").unwrap();
            let next = levels(&reading);
            // The second transmitter can change while the summary stays put.
            assert_eq!(reading.charging, bit == 0b0100);
            assert!(urgent(&next));
            for (a, b) in [(&last, &next), (&next, &last)] {
                assert!(wake_on_hint(a, b, ChargeWatch::Auto));
                assert!(!wake_on_hint(a, b, ChargeWatch::Scheduled));
            }
            // A second change on either transmitter must still wake the owner.
            for (index, value) in [(7, 0), (8, 0), (9, 62), (10, 92), (22, bit | 1)] {
                let mut other = packet;
                other[index] = value;
                let mixed = levels(&decode(&other, "rx").unwrap());
                assert!(wake_on_hint(&last, &mixed, ChargeWatch::Scheduled));
            }
        }
    }

    #[test]
    fn personal_charge_status_never_masks_a_warning_or_link_change() {
        let mut last = levels(&decode(&sample(), "rx").unwrap());
        last[1].status = "normal".into();
        let mut next = last.clone();
        next[1].charging = true;
        next[1].status = "charging".into();
        assert!(!wake_on_hint(&last, &next, ChargeWatch::Scheduled));
        let mut full = next.clone();
        full[1].charging = false;
        full[1].full = true;
        full[1].status = "full".into();
        assert!(wake_on_hint(&next, &full, ChargeWatch::Auto));
        assert!(!wake_on_hint(&next, &full, ChargeWatch::Scheduled));
        for status in ["sleeping", "offline", "unknown", "error"] {
            let mut changed = next.clone();
            changed[1].status = status.into();
            assert!(wake_on_hint(&last, &changed, ChargeWatch::Scheduled));
        }
        next[1].low = true;
        assert!(wake_on_hint(&last, &next, ChargeWatch::Scheduled));
        assert!(wake_on_hint(&last, &full[..2], ChargeWatch::Scheduled));
    }

    #[test]
    fn repeated_charge_hints_stay_within_the_existing_receiver_budget() {
        let last = levels(&decode(&sample(), "rx").unwrap());
        let mut next = last.clone();
        next[1].charging = true;
        let start = Instant::now();
        let plan = QueryPlan::resting(&[]);
        let base = Duration::from_secs(3);
        for (mode, expected) in [(ChargeWatch::Auto, 20), (ChargeWatch::Scheduled, 2)] {
            let mut schedule = ReceiverSchedule::default();
            let mut polls = 0;
            for tick in 0..300 {
                let now = start + Duration::from_millis(200 * tick);
                let due = ReceiverSchedule::wake_due(
                    true,
                    wake_on_hint(&last, &next, mode),
                    schedule.attempts.get("rx"),
                    now,
                );
                polls += usize::from(schedule.due("rx", now, base, &plan, due));
            }
            assert_eq!(polls, expected);
        }
    }

    #[test]
    fn charging_sibling_keeps_queue_hints_before_and_during_the_longer_gap() {
        use crate::energy::{Interaction, Mode, PowerPolicy};
        let key = "charging-rx";
        let mut packet = sample();
        packet[7..11].copy_from_slice(&[1, 1, 63, 93]);
        let unplugged = levels(&decode(&packet, key).unwrap());
        packet[22] = 0b1000;
        let last = levels(&decode(&packet, key).unwrap());
        assert!(!last[0].charging && last[2].charging);
        let warm = QueryPlan::resting(&[key]);
        let stable = QueryPlan::with_charge_gap(key, 15);
        let listens =
            |plan: &QueryPlan, policy| ReceiverSchedule::charge_hints(key, plan, policy, &last);
        assert!(listens(&warm, PowerPolicy::default()));
        assert!(listens(&stable, PowerPolicy::default()));
        assert!(!listens(&QueryPlan::default(), PowerPolicy::default()));
        assert!(!listens(
            &stable,
            PowerPolicy {
                mode: Mode::Fixed,
                ..Default::default()
            }
        ));
        assert!(!listens(
            &stable,
            PowerPolicy {
                interaction: Interaction::Passive,
                ..Default::default()
            }
        ));
        let mut schedule = ReceiverSchedule::default();
        let now = Instant::now();
        let base = Duration::from_secs(3);
        assert!(schedule.due(key, now, base, &stable, false));
        let wake = |mode, at| {
            ReceiverSchedule::wake_due(
                true,
                wake_on_hint(&last, &unplugged, mode),
                schedule.attempts.get(key),
                at,
            )
        };
        assert!(!wake(ChargeWatch::Auto, now + base / 2));
        assert!(!wake(ChargeWatch::Scheduled, now + base));
        let hinted = wake(ChargeWatch::Auto, now + base);
        assert!(hinted && schedule.due(key, now + base, base, &stable, hinted));
    }

    #[test]
    fn only_matching_collections_participate_in_personal_receiver_selection() {
        let input = target();
        let good = Some((input.report.1, input.output.len() as u16, 0));
        let other = Some((8, 8, 0));
        let one = |ports: &[_]| input.single_candidate(ports, false, |size| *size);
        assert_eq!(one(&[good, other]), Some(true));
        assert_eq!(one(&[other, good]), Some(true));
        assert_eq!(one(&[other, good, other]), Some(true));
        assert_eq!(one(&[good, good]), Some(false));
        assert_eq!(one(&[other, other]), Some(false));
        assert_eq!(one(&[good, None]), None);
        assert_eq!(one(&[None, good]), None);
        assert_eq!(one(&[]), Some(false));
        // The normal path still waits for admission. It must not open
        // anything just to choose the personal interval or query.
        assert_eq!(
            input.single_candidate(&[good], false, |_| panic!("early descriptor")),
            Some(true)
        );
        assert_eq!(
            input.single_candidate(&[good, other], true, |_| panic!("incomplete list")),
            None
        );
    }

    #[test]
    fn unreadable_sibling_cannot_reset_the_personal_deadline() {
        let mut schedule = ReceiverSchedule::default();
        let plan = QueryPlan::default();
        let start = Instant::now();
        let interval = Duration::from_secs(60);
        let other = Duration::from_secs(3);
        assert!(schedule.due("target", start, interval, &plan, false));
        for second in 1..=120 {
            let now = start + Duration::from_secs(second);
            let row = schedule.unresolved("target".into(), now, other, &plan, false);
            assert!(row.replayed);
            assert_eq!(row.poll_deferred, second % 60 == 0);
            assert_eq!(schedule.attempts["target"].1, interval);
        }
        let now = start + Duration::from_secs(121);
        assert!(
            schedule
                .unresolved("target".into(), now, other, &plan, true)
                .poll_deferred
        );
        assert!(!schedule.due("target", now, interval, &plan, false));
    }

    #[test]
    fn offline_placeholder_cannot_hide_a_valid_peer_or_weaken_packet_checks() {
        let mut rules = profile_policy::Registry::build(&super::super::engine::snapshot());
        let mut input = rules.inputs.remove(&(VID, RX)).unwrap();
        let decoder = Arc::get_mut(&mut input).unwrap();
        // The base fixture has stricter all-frame limits. A different
        // protocol only defines a range for cells marked online.
        let mut r = sample();
        r[10] = 255;
        assert!(decoder.decode(&r, "test").is_none());
        decoder.spec.limits.retain(|(i, _)| *i != 9 && *i != 10);
        for placeholder in 101..=255 {
            r[10] = placeholder;
            let d = decoder.decode(&r, "test").unwrap();
            assert_eq!(d.percent, 96);
            assert!(!d.batteries[1].online);
            assert_eq!(d.batteries[1].percent, -1);
            r[8] = 1;
            assert!(decoder.decode(&r, "test").is_none());
            r[8] = 0;
        }
        r[7] = 0;
        r[9] = 255;
        let d = decoder.decode(&r, "test").unwrap();
        assert!(!d.connected && d.percent == -1);
        assert!(
            d.batteries
                .iter()
                .all(|b| !b.online && !b.low_signal && !b.full && !b.charging)
        );
        r[8] = 2;
        assert!(decoder.decode(&r, "test").is_none());
        r[8] = 1;
        r[10] = 0;
        assert_eq!(decoder.decode(&r, "test").unwrap().percent, 0);
        r[1] ^= 1;
        assert!(decoder.decode(&r, "test").is_none());
    }

    #[test]
    fn ignore_stale_fields_on_offline_transmitters() {
        let mut r = sample();
        r[7..11].copy_from_slice(&[0, 1, 10, 100]);
        r[22] = 0xFF;
        let d = decode(&r, "test").unwrap();
        assert_eq!((d.percent, d.charging), (100, true));
        assert!(!d.batteries[1].full);
        assert!(!d.batteries[0].muted && !d.batteries[0].charging);
        r[8] = 0;
        let d = decode(&r, "test").unwrap();
        assert_eq!((d.percent, d.connected, d.charging), (-1, false, false));
        assert!(
            d.batteries
                .iter()
                .all(|b| !b.online && !b.full && b.percent == -1)
        );
    }

    #[test]
    fn power_off_keeps_the_last_live_minimum_without_reviving_either_mic() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let mut r = sample();
        let now = 1_760_000_000;
        for (i, fields) in [[1, 1, 94, 38], [1, 0, 94, 38], [0; 4], [0; 4]]
            .into_iter()
            .enumerate()
        {
            r[7..11].copy_from_slice(&fields);
            r[22] = 0x0f;
            let d = decode(&r, "lark:a2:test").unwrap();
            m.receive(Feed::Scheduled, vec![d], now + 3 * i as i64);
            assert_eq!(m.minimum(), [Some(38), Some(94), None, None][i]);
        }
        let off = &m.devices[0];
        assert_eq!((off.percent, off.cached_at), (94, Some(now + 3)));
        assert!(!off.connected && !off.charging);
        assert!(
            off.batteries
                .iter()
                .all(|b| !b.online && !b.muted && !b.charging && b.percent == -1)
        );
    }

    #[test]
    fn malformed_headers_lengths_online_bits_and_levels_are_rejected() {
        assert!(decode(&target().output, "test").is_none());
        assert!(decode(&sample()[..63], "test").is_none());
        assert!(decode(&[0; 65], "test").is_none());
        for (index, value) in [
            (0, 0),
            (1, 0xAA),
            (2, 1),
            (3, 2),
            (5, 1),
            (6, 15),
            (6, 58),
            (7, 2),
            (8, 2),
            (9, 101),
            (10, 255),
        ] {
            let mut r = sample();
            r[index] = value;
            assert!(
                decode(&r, "test").is_none(),
                "accepted malformed byte {index}"
            );
        }
        let mut max = sample();
        max[6] = 57;
        max[13] = 255;
        assert!(decode(&max, "test").unwrap().detail.is_empty());
    }

    #[test]
    fn transmitter_state_round_trips_in_device_json() {
        let device = decode(&sample(), "test").unwrap();
        let json = serde_json::to_value(&device).unwrap();
        assert_eq!(json["batteries"][1]["online"], false);
        assert_eq!(json["batteries"][0]["muted"], false);
        assert_eq!(serde_json::from_value::<Device>(json).unwrap(), device);
    }

    #[test]
    #[ignore = "Only polls the explicitly matched USB LARK A2 with a status request"]
    fn attached_lark() {
        let devices = poll_scheduled();
        assert!(
            !devices.is_empty(),
            "LARK A2 did not return a valid status reply"
        );
        println!("LARK A2 status reports decoded: {}", devices.len());
        for tx in devices.iter().flat_map(|d| &d.batteries) {
            println!(
                "{} online={} battery={} charging={} muted={}",
                tx.name, tx.online, tx.percent, tx.charging, tx.muted
            );
        }
        for d in devices {
            assert_eq!(d.batteries.len(), 2);
            assert!(
                d.batteries
                    .iter()
                    .all(|tx| tx.online == (0..=100).contains(&tx.percent))
            );
        }
    }
}
