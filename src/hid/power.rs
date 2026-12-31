//! Watch only unambiguous, known status collections. Read all valid battery
//! messages, including replies to another client. If that stream goes quiet,
//! refresh just this endpoint, never the entire HID inventory.
use super::{Device, DeviceInfo, HidApi, Reading, blocked, custom, engine, ignored, lengths, mice};
use crate::energy::{Event, observe};
use std::{
    collections::{BTreeMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
type Pair = (u16, u16);
static LINK_CHANGES: Mutex<std::collections::BTreeSet<Pair>> =
    Mutex::new(std::collections::BTreeSet::new());
pub(super) fn notify_link(id: Pair) {
    if let Ok(mut changes) = LINK_CHANGES.lock() {
        changes.insert(id);
    }
}
pub fn take_link_changes() -> std::collections::BTreeSet<Pair> {
    LINK_CHANGES
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default()
}
#[cfg(test)]
use super::{models, vgn};
#[cfg(test)]
const PERIOD: Duration = Duration::from_secs(5);

pub(crate) fn conserve_power(quiet: &std::collections::BTreeSet<Pair>) {
    if let Ok(channels) = CHANNELS.try_lock() {
        for (pair, channel) in channels.iter() {
            let paused = quiet.contains(pair);
            channel.passive.store(paused, Ordering::Release);
            if let Ok(traffic) = channel.traffic.try_lock()
                && let Some(key) = &traffic.key
            {
                crate::energy::supplement(
                    key,
                    channel.running().then_some((
                        traffic.period.unwrap_or(channel.plan.stream.period_ms),
                        paused,
                    )),
                );
            }
        }
    }
}
static ENABLED: AtomicBool = AtomicBool::new(false);
static CHANNELS: Mutex<BTreeMap<Pair, Arc<Channel>>> = Mutex::new(BTreeMap::new());
thread_local! {
    // Each inventory has its own short-lived thread. Other scans and workers
    // never inherit permission to reuse an observation.
    static RECHECKS: std::cell::RefCell<Option<HashSet<String>>> = const { std::cell::RefCell::new(None) };
}
pub(super) fn regular_inventory(keys: HashSet<String>) {
    RECHECKS.replace(Some(keys));
}
pub(super) fn can_share(key: &str) -> bool {
    RECHECKS.with_borrow(|keys| keys.as_ref().is_some_and(|due| !due.contains(key)))
}

pub fn enable_power_events() {
    ENABLED.store(true, Ordering::Release);
}

pub(super) fn async_delivery() -> bool {
    ENABLED.load(Ordering::Acquire)
}

struct Channel {
    path: String,
    attachment: super::discovery::Attachment,
    identity: Option<String>,
    plan: Plan,
    passive: AtomicBool,
    stop: AtomicBool,
    sample: Mutex<Option<(Instant, Reading)>>,
    traffic: Mutex<Traffic>,
}
// A separate HID handle can receive the same reply as the foreground
// scan. Keep that data available, but do not count it as a passive report.
#[derive(Default)]
struct Traffic {
    period: Option<u16>,
    key: Option<String>,
    rule: String,
    scanning: bool,
    other_reader: bool,
    finished: Option<Instant>,
    delivered: Option<Reading>,
    // The listener may or may not see the scan's HID reply. The timestamp
    // survives echo filtering and can only suppress a redundant write.
    gauge_at: Option<Instant>,
    // Original raw measurement and its own clock, separate from a later
    // charging flag on the same already-open status collection.
    measured: Option<(i64, Reading)>,
    charge: Option<(Instant, bool)>,
    // A stream report already given to the monitor can cover a nearby
    // scheduled poll, but must never be issued as a second observation.
    published: Option<(Instant, Reading)>,
    silence: Option<Silence>,
    peer_seen: bool,
}
#[derive(Clone, Copy)]
struct Silence {
    first: Instant,
    last: Instant,
}
impl Silence {
    fn record(previous: Option<Self>, now: Instant) -> Self {
        let first = previous.filter(|s| s.current(now)).map_or(now, |s| s.first);
        Self { first, last: now }
    }
    fn current(self, now: Instant) -> bool {
        now.checked_duration_since(self.last)
            .is_some_and(|gap| gap <= Duration::from_secs(180))
    }
    fn sustained(self, now: Instant) -> bool {
        self.current(now)
            && self.last > self.first
            && self.last.duration_since(self.first) >= Duration::from_secs(60)
    }
}
impl Traffic {
    // A foreground scan can establish silence before the stream ever
    // receives its first link frame. Consume that evidence only once.
    fn note_peer(&mut self) -> bool {
        self.peer_seen = true;
        self.silence.take().is_some() && self.key.is_some() && !self.other_reader
    }
}
pub(super) struct Scan {
    channel: Arc<Channel>,
    started: Instant,
    same_reader: bool,
    prior: Option<Silence>,
}
pub(super) fn recent(
    info: &DeviceInfo,
    route: &mice::Route,
    wire: &super::models::Wire,
    rule: &str,
    key: &str,
) -> Option<Device> {
    if route.stream.is_none() || !can_share(key) {
        return None;
    }
    let pair = (info.vendor_id(), info.product_id());
    let channel = CHANNELS.lock().ok()?.get(&pair)?.clone();
    if channel.path != super::identity::cache_key(info)
        || !channel.running()
        || !channel.plan.selects(route, wire)
        || super::traffic::adaptive_limit(key, channel.plan.policy).is_none()
    {
        return None;
    }
    let d = channel.recent(rule, key, Instant::now())?;
    channel.running().then_some(d)
}

pub(super) fn begin(
    info: &DeviceInfo,
    route: &mice::Route,
    wire: &super::models::Wire,
) -> Option<Scan> {
    let id = (info.vendor_id(), info.product_id());
    let channel = CHANNELS.lock().ok()?.get(&id)?.clone();
    if !channel.running() {
        return None;
    }
    let same_reader =
        channel.path == super::identity::cache_key(info) && channel.plan.selects(route, wire);
    Scan::start(channel, same_reader)
}
impl Scan {
    fn start(channel: Arc<Channel>, same_reader: bool) -> Option<Self> {
        let prior = {
            let mut traffic = channel.traffic.lock().ok()?;
            traffic.scanning = true;
            traffic.delivered = None;
            traffic.gauge_at = None;
            traffic.measured = None;
            traffic.charge = None;
            traffic.published = None;
            traffic.peer_seen = false;
            // A failed or interrupted transaction breaks the sequence.
            traffic.silence.take().filter(|_| same_reader)
        };
        Some(Self {
            channel,
            started: Instant::now(),
            same_reader,
            prior,
        })
    }
    fn quiet_owner(&self, key: &str, rule: &str, now: Instant) -> bool {
        let ch = &self.channel;
        self.same_reader
            && self.prior.is_some_and(|s| s.sustained(now))
            && ch.passive.load(Ordering::Acquire)
            && ch.plan.adaptive
            && ch.plan.requires_link()
            && ch.traffic.try_lock().is_ok_and(|t| {
                t.scanning
                    && !t.other_reader
                    && !t.peer_seen
                    && t.key.as_deref() == Some(key)
                    && t.rule == rule
            })
            && ch.sample.try_lock().is_ok_and(|s| s.is_none())
    }

    pub(super) fn resting(&self, pair: Pair, key: &str, rule: &str) -> bool {
        can_share(key)
            && self.quiet_owner(key, rule, Instant::now())
            && self.channel.running()
            && !custom::blocks_auxiliary(pair)
            && !super::traffic::manual_pending(Instant::now())
            && super::traffic::adaptive_limit(key, self.channel.plan.policy).is_some()
            && crate::activity::quiet_source(pair, &self.channel.plan.route.kind)
    }

    pub(super) fn identify(&self, device: &Device, rule: &str) {
        let key = device.key.as_str();
        let Ok(mut traffic) = self.channel.traffic.lock() else {
            return;
        };
        // A different collection or protocol won the foreground scan. It
        // cannot grant permission for the stream's independent commands.
        let previously_other = traffic.other_reader;
        traffic.other_reader = !self.same_reader;
        if !self.same_reader {
            traffic.rule.clear();
            if let Some(old) = traffic.key.take() {
                crate::energy::supplement(&old, None);
            }
            if let Ok(mut pending) = self.channel.sample.lock() {
                pending.take();
            }
            return;
        }
        if device.radio_silent
            && !device.connected
            && !device.replayed
            && device.cached_at.is_none()
            && !traffic.peer_seen
        {
            let prior = self.prior.filter(|_| {
                !previously_other && traffic.key.as_deref() == Some(key) && traffic.rule == rule
            });
            traffic.silence = Some(Silence::record(prior, self.started));
        } else {
            traffic.silence = None;
        }
        rule.clone_into(&mut traffic.rule);
        traffic.delivered = raw_report(device);
        // identify() runs only after a validated foreground response.
        // Discard mail predating that scan, or addressed to a former peer.
        let rebound = previously_other || traffic.key.as_deref().is_some_and(|old| old != key);
        traffic.gauge_at =
            (traffic.delivered.is_some() && !device.replayed && !rebound).then(Instant::now);
        traffic.measured = traffic
            .gauge_at
            .and(traffic.delivered)
            .map(|reading| (chrono::Utc::now().timestamp(), reading));
        if let Ok(mut sample) = self.channel.sample.lock() {
            sample.take_if(|(received, _)| rebound || *received < self.started);
        }
        if traffic.key.as_deref() == Some(key) {
            return;
        }
        if let Some(old) = traffic.key.replace(key.to_owned()) {
            crate::energy::supplement(&old, None);
        }
    }
}
impl Drop for Scan {
    fn drop(&mut self) {
        if let Ok(mut traffic) = self.channel.traffic.lock() {
            traffic.scanning = false;
            traffic.finished = Some(Instant::now());
        }
    }
}
impl Channel {
    fn recent(&self, rule: &str, key: &str, now: Instant) -> Option<Device> {
        // A stream carries one gauge. It cannot identify a new peer, replace
        // an inventory of slots, or establish a link required by this route.
        let route = &self.plan.route;
        if route.pairing.is_some()
            || route.ascii_name.is_some()
            || route.merge == Some(true)
            || route.sibling.is_some()
            || (route.link.is_some() && !self.plan.requires_link())
        {
            return None;
        }
        let mut t = self.traffic.lock().ok()?;
        if t.scanning || t.rule != rule || t.key.as_deref() != Some(key) {
            return None;
        }
        let mut pending = self.sample.lock().ok()?;
        let replayed = pending.is_none();
        let (at, reading) = (*pending).or(t.published)?;
        if now.checked_duration_since(at)? >= self.plan.fresh().min(Duration::from_secs(2))
            || t.finished.is_some_and(|end| {
                at.saturating_duration_since(end)
                    <= Duration::from_millis(self.plan.stream.read_ms.into())
            })
        {
            return None;
        }
        // Consume the handoff just once. A queued physical report retains
        // its charge, voltage and alert bits. Already delivered data goes
        // through Monitor's replay path, preserving the original timestamp.
        *pending = None;
        t.note_peer();
        t.published = None;
        if !replayed {
            t.measured = Some((chrono::Utc::now().timestamp(), reading));
            t.charge.take_if(|(received, _)| *received <= at);
        }
        let mut d = reading.device(String::new(), "", &route.kind, false);
        d.replayed = replayed;
        Some(d)
    }

    #[cfg(test)]
    fn take_report(&self) -> Option<(Instant, Reading)> {
        self.take_locked(&mut *self.traffic.lock().ok()?)
    }

    fn take_locked(&self, traffic: &mut Traffic) -> Option<(Instant, Reading)> {
        if traffic.scanning {
            return None;
        }
        let (time, value) = self.sample.lock().ok()?.take()?;
        traffic.published = None;
        // Both handles can see one USB reply. Compare the raw fields,
        // not the displayed (possibly calibrated) percentage. A changed
        // voltage or status must get through even on the same tick.
        if traffic.delivered.take() == Some(value)
            && traffic.finished.is_some_and(|end| {
                time.saturating_duration_since(end)
                    <= Duration::from_millis(self.plan.stream.read_ms.into())
            })
        {
            return None;
        }
        Some((time, value))
    }

    fn event(&self, id: Pair, devices: &[Device]) -> Option<Device> {
        // Keep mailbox drain and publication atomic with respect to loss
        // of link and foreground scans. Never restore a revoked receipt.
        let mut t = self.traffic.try_lock().ok()?;
        if t.scanning {
            return None;
        }
        let gauge = self.take_locked(&mut t);
        if gauge.is_some() {
            t.note_peer();
        }
        let charge = t.charge.take();
        if gauge.is_none() && charge.is_none() {
            return None;
        }
        if t.other_reader
            || (self.plan.require_owner && t.key.is_none())
            || custom::blocks_auxiliary(id)
        {
            return None;
        }
        let mut matches = devices.iter().filter(|d| {
            d.input_id == Some(id)
                && crate::monitor::Feed::of(&d.key) == crate::monitor::Feed::Standard
        });
        let d = matches.next()?;
        if matches.next().is_some()
            || t.key.as_ref().is_some_and(|k| k != &d.key)
            || !d.batteries.is_empty()
            || !d.level.is_empty()
            || self.identity != d.battery_identity
        {
            return None;
        }
        let Some((time, reading)) = gauge else {
            let (at, charging) = charge?;
            if at.elapsed() > self.plan.fresh()
                || !self.plan.watch_charge()
                || t.key.is_none()
                || t.silence.is_some()
                || t.finished.is_none_or(|end| at <= end)
            {
                return None;
            }
            let (measured, raw) = t.measured?;
            let patch = charge_patch(d, raw, measured, charging, chrono::Utc::now().timestamp())?;
            // A published gauge with an older charge bit can no longer
            // stand in for a scheduled read.
            t.published = None;
            return Some(patch);
        };
        if time.elapsed() > self.plan.fresh() {
            return None;
        }
        t.measured = Some((chrono::Utc::now().timestamp(), reading));
        // The two mailboxes can both fill before the desktop event tick.
        // Publish a newer status on the following tick. An older one would
        // undo the fresh gauge, and must be discarded.
        t.charge = charge.filter(|(at, _)| *at > time);
        if t.charge.is_none()
            && d.live()
            && t.key.is_some()
            && t.finished.is_none_or(|end| time > end)
        {
            t.published = Some((time, reading));
        }
        Some(refresh(d, reading))
    }

    fn invalidate_link(&self) {
        if let Ok(mut traffic) = self.traffic.lock() {
            traffic.delivered = None;
            traffic.gauge_at = None;
            traffic.measured = None;
            traffic.charge = None;
            traffic.published = None;
            if let Ok(mut pending) = self.sample.lock() {
                pending.take();
            }
        }
    }

    fn independent(&self, now: Instant) -> Option<String> {
        let traffic = self.traffic.lock().ok()?;
        if traffic.scanning
            || traffic.finished.is_some_and(|last| {
                now.saturating_duration_since(last)
                    <= Duration::from_millis(self.plan.stream.read_ms.into())
            })
        {
            return None;
        }
        traffic.key.clone()
    }
    fn running(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
            && self.plan.revision == custom::native::revision()
            && self.attachment.current()
    }
}

fn raw_report(d: &Device) -> Option<Reading> {
    if !d.live()
        || d.status_only()
        || !d.level.is_empty()
        || !d.batteries.is_empty()
        || d.voltage_only
    {
        return None;
    }
    Some(Reading {
        percent: d.percent.try_into().ok()?,
        charging: d.charging,
        full: d.full_signal.then_some(d.full),
        low: d.low_signal,
        mv: d.millivolts.try_into().ok()?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Plan {
    adaptive: bool,
    require_owner: bool,
    policy: crate::energy::PowerPolicy,
    revision: u64,
    wire: super::models::Wire,
    route: mice::Route,
    stream: mice::StreamPlan,
}
impl Plan {
    fn selects(&self, route: &mice::Route, wire: &super::models::Wire) -> bool {
        self.route == *route && self.wire == *wire
    }
    fn load(id: Pair, usage: Pair, iface: i32, sz: (u16, u16, u16), product: &str) -> Option<Self> {
        let revision = custom::native::revision();
        let key = engine::key(id);
        let routes = engine::config(&key).wireless?.routes;
        let multiple = routes.len() > 1;
        let mut candidates = routes.into_iter().filter(|r| {
            r.stream.is_some()
                && r.sibling.is_none()
                && r.feature.is_none()
                && r.feature_send != Some(true)
                && r.names.as_ref().is_none_or(|n| n.accepts(product))
                && !r.exclude.as_ref().is_some_and(|p| p.contains(&id.1))
                && r.accepts(iface, usage, sz)
        });
        let route = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        let stream = route.stream.clone()?;
        let wire = engine::report_by_id(&key, &route.report)?;
        if wire.collection != usage
            || (sz.0, sz.1) != (stream.size, stream.size)
            || wire.request.is_empty()
            || wire.request.len() > sz.1.into()
            || route
                .link
                .as_ref()
                .is_some_and(|l| l.request.len() > sz.1.into())
        {
            return None;
        }
        let policy = custom::policy_for_id(&key).unwrap_or_default();
        (revision == custom::native::revision()).then_some(Self {
            adaptive: policy.mode == crate::energy::Mode::Adaptive,
            require_owner: multiple || route.pairing.is_some(),
            policy,
            revision,
            wire,
            route,
            stream,
        })
    }
    fn requires_link(&self) -> bool {
        self.route.link.is_some() && self.stream.require_link != Some(false)
    }
    fn watch_charge(&self) -> bool {
        self.adaptive
            && self.policy.charge_watch == crate::energy::ChargeWatch::Auto
            && self.requires_link()
    }
    fn fresh(&self) -> Duration {
        Duration::from_millis(self.stream.fresh_ms.into())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    Link,
    Battery,
}

// A native stream can publish just after a periodic check. Observe only
// independent, decoded frames, never replies to our own pending transaction.
// Three matching gaps cover scheduling jitter, not a missing observation.
#[derive(Default)]
struct PushCadence {
    owner: String,
    last: Option<Instant>,
    gap: Duration,
    streak: u8,
}
impl PushCadence {
    fn report(&mut self, key: &str, now: Instant) {
        if self.owner != key {
            *self = Self {
                owner: key.into(),
                last: Some(now),
                ..Default::default()
            };
            return;
        }
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let gap = now.saturating_duration_since(last);
        if gap < Duration::from_millis(100) || gap > super::traffic::STABLE_LIMIT {
            self.streak = 0;
        } else if self.gap.abs_diff(gap) <= (gap / 8).min(Duration::from_millis(250)) {
            self.streak = self.streak.saturating_add(1);
        } else {
            self.streak = 1;
        }
        self.gap = gap;
    }
    fn grace(&self, now: Instant, period: Duration, fresh: Duration) -> Option<Duration> {
        // This delays only the next optional write. A 5s push interval
        // does not make a 2s-old sample current again.
        let jitter = (period / 8).min(Duration::from_millis(250)).min(fresh);
        if self.streak < 3 || self.gap.abs_diff(period) > jitter {
            return None;
        }
        let late = now
            .saturating_duration_since(self.last?)
            .checked_sub(period)?;
        jitter.checked_sub(late).filter(|d| !d.is_zero())
    }
}
struct Stream {
    push: PushCadence,
    stable: super::session::Stability<(u8, bool, bool, Option<bool>)>,
    period: Duration,
    plan: Plan,
    link: Option<(Instant, bool)>,
    battery: Option<(Instant, Reading)>,
    charge_hint: Option<(Instant, bool)>,
    status_changed: bool,
    requested: Option<Instant>,
    waiting: Option<Instant>,
    skipped: bool,
}
impl Stream {
    fn new(plan: Plan) -> Self {
        Self {
            push: Default::default(),
            period: Duration::from_millis(plan.stream.period_ms.into()),
            stable: Default::default(),
            plan,
            link: None,
            battery: None,
            charge_hint: None,
            status_changed: false,
            requested: None,
            waiting: None,
            skipped: false,
        }
    }
    // Some receivers send the two reports in reverse order. Only allow a
    // directly adjacent, validated online frame on this listener to confirm
    // the charge bit. Never replay the gauge or reschedule a transaction.
    fn ingest(&mut self, frame: &[u8], now: Instant) -> (Option<Reading>, Option<(Instant, bool)>) {
        let prior = self.charge_hint.take();
        let sample = self.decode(frame, now);
        if sample.is_some() || !self.plan.watch_charge() || self.link != Some((now, true)) {
            return (sample, None);
        }
        let explicit = self
            .plan
            .route
            .link
            .as_ref()
            .and_then(|l| l.charge_status(frame));
        let window =
            Duration::from_millis(self.plan.stream.read_ms.min(250).into()).min(self.plan.fresh());
        let confirmed = explicit.map(|value| (now, value)).or_else(|| {
            prior.filter(|(at, _)| {
                now.checked_duration_since(*at)
                    .is_some_and(|dt| dt <= window)
            })
        });
        (None, confirmed)
    }
    fn decode(&mut self, frame: &[u8], now: Instant) -> Option<Reading> {
        if let Some(up) = self
            .plan
            .route
            .link
            .as_ref()
            .and_then(|link| link.online(frame))
        {
            self.link = Some((now, up));
            if !up {
                self.push = Default::default();
                self.stable = Default::default();
                self.period = Duration::from_millis(self.plan.stream.period_ms.into());
                self.battery = None;
                self.charge_hint = None;
                self.status_changed = false;
                self.waiting = None
            }
            return None;
        }
        let stale = if self.plan.requires_link() {
            let (at, true) = self.link? else { return None };
            now.duration_since(at) >= self.plan.fresh()
        } else {
            false
        };
        if stale
            && (!self.plan.watch_charge()
                || !self.battery.is_some_and(|(at, _)| {
                    now.duration_since(at) < self.period
                        && self.requested.is_none_or(|sent| sent < at)
                }))
        {
            return None;
        }
        let d = self.plan.route.decode(&self.plan.wire, frame, false)?;
        if !d.connected || d.asleep {
            return None;
        }
        let reading = raw_report(&d)?;
        if stale {
            if self.plan.route.has_charge_signal(&self.plan.wire, frame) {
                self.charge_hint = Some((now, reading.charging));
            }
            return None;
        }
        self.record_gauge(reading, now);
        Some(reading)
    }
    fn record_gauge(&mut self, reading: Reading, now: Instant) {
        // A charge transition, percentage step or full flag change must
        // restore the quick check even before the next monitor budget tick.
        self.stable.observe(
            (reading.percent, reading.charging, reading.low, reading.full),
            reading.low,
        );
        self.battery = Some((now, reading));
        self.status_changed = false;
        self.skipped = false;
        self.waiting = None;
    }
    fn note_status(&mut self, charging: bool) {
        if self.battery.is_some_and(|(_, r)| r.charging != charging) {
            // Keep the previous watchdog deadline. Revoking the allowance
            // must not turn an old gauge into an immediately due query.
            self.status_changed = true;
            self.stable = Default::default();
            self.push = Default::default();
        }
    }
    fn request(&self, command: Request) -> Option<&[u8]> {
        match command {
            Request::Link => Some(&self.plan.route.link.as_ref()?.request),
            Request::Battery => Some(&self.plan.wire.request),
        }
    }
    fn reschedule(&mut self, timing: Option<(Duration, Duration)>) {
        if self.status_changed {
            return;
        }
        let base = Duration::from_millis(self.plan.stream.period_ms.into());
        self.period = self.stable.stream_gap(base, timing);
    }
    fn scan_covers(&self, traffic: &Traffic, now: Instant) -> bool {
        // The regular timer starts *after* the entire inventory completes.
        // Allow one bounded handoff window for that skew. A missed scan
        // still leaves the watchdog armed, without a new battery sample.
        self.waiting.is_none()
            && self.period > Duration::from_millis(self.plan.stream.period_ms.into())
            && traffic.gauge_at.is_some_and(|at| {
                now.saturating_duration_since(at)
                    < self.period + self.plan.fresh().min(Duration::from_secs(2))
            })
    }
    fn ready(&self, now: Instant) -> bool {
        // A status-only event can lift the idle guard. Never spend a query
        // skipped while asleep on the old gauge when that happens. A new
        // measurement (including regular inventory) clears both flags.
        if self.skipped && self.status_changed {
            return false;
        }
        self.battery.is_some_and(|(last, _)| {
            now.duration_since(last) >= self.period
                && self.requested.is_none_or(|t| t < last)
                && (!self.plan.requires_link() || self.link.is_some_and(|(_, up)| up))
        })
    }
    // A silent receiver is not queried repeatedly: one new valid battery
    // report rearms at most one supplement, even across many timer ticks.
    fn skip(&mut self, now: Instant) -> bool {
        if !self.skipped && self.ready(now) {
            self.skipped = true;
            return true;
        }
        false
    }
    fn due(&mut self, now: Instant) -> Option<Request> {
        let receiver = self.plan.requires_link();
        if let Some(sent) = self.waiting {
            if now.duration_since(sent) > Duration::from_millis(self.plan.stream.wait_ms.into()) {
                self.waiting = None;
            } else if self.link.is_some_and(|(time, up)| up && time >= sent) {
                self.waiting = None;
                return Some(Request::Battery);
            }
            return None;
        }
        // Never start polling a dormant receiver or chase an unanswered
        // request. A full scan or fresh external traffic rearms the timer.
        if !self.ready(now) {
            return None;
        }
        self.requested = Some(now);
        if receiver {
            self.waiting = Some(now);
            Some(Request::Link)
        } else {
            Some(Request::Battery)
        }
    }
}

fn watch(
    api: &HidApi,
    info: &DeviceInfo,
    id: Pair,
    plan: Plan,
    path: String,
) -> Option<Arc<Channel>> {
    let attachment = super::discovery::Attachment::capture(id);
    let device = crate::hid::access::open(info, api).ok()?;
    if !attachment.current() {
        return None;
    }
    let channel = Arc::new(Channel {
        path,
        attachment,
        identity: super::identity::signature(info),
        plan: plan.clone(),
        passive: AtomicBool::new(false),
        stop: AtomicBool::new(false),
        sample: Mutex::new(None),
        traffic: Mutex::default(),
    });
    let worker = channel.clone();
    thread::Builder::new()
        .name("battery-power".into())
        .spawn(move || {
            let receiver = plan.requires_link();
            let mut frame = vec![0u8; plan.stream.size.into()];
            let mut state = Stream::new(plan);
            let mut rejected = false;
            let mut pending_query: Option<(String, Instant)> = None;
            let mut batch = None;
            let mut deferred_since = None;
            let mut grace = None;
            while worker.running() && !ignored(id.0, id.1) {
                let read_ms = i32::from(state.plan.stream.read_ms);
                let timeout = grace.take().map_or(read_ms, |d: Duration| {
                    read_ms.min((d.as_millis() as i32).max(1))
                });
                let Ok(n) = device.read_timeout(&mut frame, timeout) else {
                    break;
                };
                if !worker.running() {
                    break;
                }
                let now = Instant::now();
                if n == frame.len() {
                    let previous = state.link;
                    let (sample, charge) = state.ingest(&frame, now);
                    let link_up = sample.is_none() && state.link == Some((now, true));
                    let resumed = (sample.is_some() || link_up)
                        && worker.traffic.lock().is_ok_and(|mut t| t.note_peer());
                    // Read the optional status bit from the existing link
                    // report. Never open a second handle or send a status poll.
                    if link_up
                        && !resumed
                        && state.plan.watch_charge()
                        && pending_query.is_none()
                        && !crate::screen::paused()
                        && let Some((observed, charging)) = charge
                        && let Ok(mut t) = worker.traffic.lock()
                        && !t.scanning
                        && !t.other_reader
                        && t.measured.is_some()
                        && t.gauge_at.is_none_or(|last| observed > last)
                        && t.finished.is_some_and(|end| {
                            observed.saturating_duration_since(end)
                                > Duration::from_millis(state.plan.stream.read_ms.into())
                        })
                    {
                        t.charge = Some((observed, charging));
                        state.note_status(charging);
                    }
                    if sample.is_some() {
                        super::traffic::finish(None, super::traffic::Report::Gauge);
                        drop(batch.take());
                        if pending_query.take().is_none()
                            && let Some(key) = worker.independent(now)
                        {
                            if sample.as_ref().is_some_and(|r| r.low) {
                                state.push = Default::default();
                            } else {
                                state.push.report(&key, now);
                            }
                            observe(&key, Event::Passive);
                        } else {
                            state.push = Default::default();
                        }
                    } else if receiver && state.link == Some((now, false)) {
                        state.push = Default::default();
                        // A negative link answer is valid, not a transport failure.
                        super::traffic::finish(None, super::traffic::Report::Status);
                        drop(batch.take());
                        pending_query = None;
                    }
                    // A validated up frame after a confirmed quiet scan is
                    // not an echo of that scan, even inside the echo window.
                    // A pending two-step query already owns its battery read.
                    if receiver
                        && link_up
                        && pending_query.is_none()
                        && (resumed
                            || (previous.is_some_and(|(_, up)| !up)
                                && worker.independent(now).is_some()))
                    {
                        notify_link(id);
                    }
                    if receiver && state.link.is_some_and(|(_, up)| !up) {
                        worker.invalidate_link();
                        // One negative reply may race a wake-up. Let the standard
                        // driver confirm a sustained loss, not a single frame.
                        if previous.is_some_and(|(_, up)| up)
                            && !rejected
                            && worker.independent(now).is_some()
                        {
                            notify_link(id);
                            rejected = true;
                        }
                    }
                    if let Some(value) = sample
                        && let Ok(mut pending) = worker.sample.lock()
                    {
                        rejected = false;
                        *pending = Some((now, value));
                    }
                }
                let passive = worker.passive.load(Ordering::Acquire);
                let paused = crate::screen::paused();
                if paused || pending_query.is_some() || (n != 0 && n != frame.len()) {
                    state.charge_hint = None;
                }
                if paused {
                    state.waiting = None;
                    pending_query = None;
                    super::traffic::cancel_supplement();
                    drop(batch.take());
                    continue;
                }
                if passive && state.waiting.take().is_some() && pending_query.take().is_some() {
                    // A policy change cancelled the second command. Retain
                    // the first send, but do not report a hardware failure.
                    super::traffic::cancel_supplement();
                    drop(batch.take());
                }
                if let Some((key, _)) = pending_query.take_if(|(_, deadline)| now > *deadline) {
                    drop(batch.take());
                    observe(&key, Event::Failed);
                }
                if state.plan.adaptive
                    && let Some((_, reading)) = state.battery
                    && let Ok(mut traffic) = worker.traffic.lock()
                    && let Some(key) = traffic.key.as_ref()
                {
                    let timing = super::traffic::stream_timing(key, state.plan.policy, reading);
                    state.reschedule(timing);
                    let push_due = !passive
                        && state.waiting.is_none()
                        && state.ready(now)
                        && state.plan.policy.prefer_activity
                        && state.plan.policy.idle_watch != crate::energy::IdleWatch::Timed
                        && state.push.owner == *key
                        && state.link.is_none_or(|(_, up)| up)
                        && timing.is_some();
                    traffic.period = Some(state.period.as_millis() as u16);
                    if push_due
                        && let Some(left) = state.push.grace(now, state.period, state.plan.fresh())
                    {
                        grace = Some(left);
                        continue;
                    }
                    if !passive && state.ready(now) && state.scan_covers(&traffic, now) {
                        deferred_since = None;
                        continue;
                    }
                }
                if passive {
                    if state.skip(now)
                        && let Some(key) = worker.independent(now)
                    {
                        observe(&key, Event::Skipped);
                    }
                    continue;
                }
                // Don't initiate another exchange while a foreground query
                // is in flight or its answer may still be queued. Keep any
                // already admitted two-step exchange intact.
                if state.ready(now) && state.waiting.is_none() && worker.independent(now).is_none()
                {
                    continue;
                }
                if state.ready(now) && state.waiting.is_none() && crate::activity::busy(id) {
                    let source = worker
                        .traffic
                        .lock()
                        .ok()
                        .and_then(|t| Some((t.key.clone()?, t.rule.clone())));
                    if let Some((key, rule)) = source {
                        let gap = super::traffic::supplemental_gap(
                            &key,
                            custom::policy_for_id(&rule).unwrap_or_default(),
                        );
                        if now.duration_since(*deferred_since.get_or_insert(now)) < gap {
                            continue;
                        }
                    }
                }
                deferred_since = None;
                let continuing = state.waiting.is_some();
                if let Some(command) = state.due(now)
                    && !custom::blocks_auxiliary(id)
                    && !ignored(id.0, id.1)
                    && worker.running()
                {
                    // Link and battery are one logical query, even on two writes.
                    let first = !continuing;
                    let key = if first {
                        let source = worker
                            .traffic
                            .lock()
                            .ok()
                            .and_then(|t| Some((t.key.clone()?, t.rule.clone())));
                        let Some((key, rule)) = source else { continue };
                        drop(batch.take());
                        let policy = custom::policy_for_id(&rule).unwrap_or_default();
                        batch = Some(super::traffic::supplement(id, &key, policy));
                        Some(key)
                    } else {
                        pending_query.take().map(|(key, _)| key)
                    };
                    let Some(key) = key.filter(|_| batch.is_some()) else {
                        continue;
                    };
                    state.push = Default::default();
                    if !worker.running() {
                        super::traffic::cancel_supplement();
                        break;
                    }
                    if !super::traffic::io(true) {
                        // Denial is not a write error. Leave this listener
                        // alive so unsolicited battery updates still arrive.
                        state.waiting = None;
                        drop(batch.take());
                        continue;
                    }
                    if first {
                        observe(&key, Event::Query);
                    }
                    let timeout = if command == Request::Link {
                        Duration::from_millis(state.plan.stream.wait_ms.into())
                    } else {
                        state.plan.fresh()
                    };
                    if state
                        .request(command)
                        .is_none_or(|q| device.write(q).is_err())
                    {
                        observe(&key, Event::Failed);
                        pending_query = None;
                        break;
                    }
                    let sent = Instant::now();
                    if command == Request::Link {
                        state.waiting = Some(sent);
                    }
                    pending_query = Some((key, sent + timeout));
                }
            }
            if let Some((key, _)) = pending_query {
                if worker.running() && !ignored(id.0, id.1) {
                    observe(&key, Event::Failed);
                } else {
                    super::traffic::cancel_supplement();
                }
            }
            worker.stop.store(true, Ordering::Release);
        })
        .ok()?;
    Some(channel)
}

pub(super) fn sync(api: &HidApi) {
    if !async_delivery() {
        return;
    }
    let mut targets = BTreeMap::new();
    for c in api.device_list() {
        let id = (c.vendor_id(), c.product_id());
        if blocked(c) || matches!(c.bus_type(), hidapi::BusType::Bluetooth) {
            continue;
        }
        let snapshot = engine::snapshot();
        let key = engine::key(id);
        if !snapshot
            .configs
            .get(&key)
            .and_then(|cfg| cfg.wireless.as_ref())
            .is_some_and(|w| w.routes.iter().any(|r| r.stream.is_some()))
            || custom::blocks_auxiliary(id)
        {
            continue;
        }
        let Some(sz) = lengths(c) else { continue };
        let Some(plan) = Plan::load(
            id,
            (c.usage_page(), c.usage()),
            c.interface_number(),
            sz,
            &super::product(c, ""),
        ) else {
            continue;
        };
        targets.entry(id).and_modify(|t| *t = None).or_insert(Some((
            c,
            plan,
            super::identity::cache_key(c),
        )));
    }
    let Ok(mut channels) = CHANNELS.lock() else {
        return;
    };
    channels.retain(|id, w| {
        let keep = w.running()
            && targets
                .get(id)
                .and_then(Option::as_ref)
                .is_some_and(|(_, plan, p)| p == &w.path && plan == &w.plan);
        if !keep {
            w.stop.store(true, Ordering::Release);
            if let Ok(traffic) = w.traffic.lock()
                && let Some(key) = &traffic.key
            {
                crate::energy::supplement(key, None);
            }
        }
        keep
    });
    for (id, target) in targets {
        if let Some((c, plan, path)) = target
            && !channels.contains_key(&id)
            && let Some(w) = watch(api, c, id, plan, path)
        {
            channels.insert(id, w);
        }
    }
}

// Reuse the ordinary status-only path. Preserve the displayed (possibly
// calibrated) percentage, but never learn it as another raw measurement.
fn charge_patch(
    d: &Device,
    raw: Reading,
    measured: i64,
    charging: bool,
    now: i64,
) -> Option<Device> {
    if !d.live()
        || d.asleep
        || d.radio_silent
        || d.replayed
        || d.poll_deferred
        || d.cached_property
        || d.no_response
        || d.inventory_incomplete
        || d.voltage_only
        || d.charging == charging
        || measured > now
        || !d.batteries.is_empty()
        || !d.level.is_empty()
    {
        return None;
    }
    let mut patch = d.clone();
    patch.charging = charging;
    patch.full = false;
    patch.inferred_full = false;
    patch.full_signal = false;
    patch.reception = Some(crate::windows_devices::Reception {
        state: "received".into(),
        bridge: None,
        samples: vec![crate::windows_devices::Sample {
            name: String::new(),
            source: "HID".into(),
            at: measured,
            raw: i32::from(raw.percent),
            charging,
            repeated: true,
            step: None,
            status_at: Some(now),
            status_source: Some("HID".into()),
        }],
    });
    Some(patch)
}

// Keep identity and calibration, but never carry an earlier source's
// timestamps, cache state, link failure or charge flags into a new frame.
fn refresh(d: &Device, reading: Reading) -> Device {
    Device {
        connected: true,
        asleep: false,
        radio_silent: false,
        no_response: false,
        inventory_incomplete: false,
        cached_property: false,
        reception: None,
        voltage_only: false,
        cached_at: None,
        sleep_hold_until: None,
        pending_until: None,
        poll_deferred: false,
        idle_guarded: false,
        retained_display: None,
        replayed: false,
        detail: String::new(),
        charging: reading.charging,
        percent: reading.percent.into(),
        millivolts: reading.mv.into(),
        low_signal: reading.low,
        full_signal: reading.full.is_some(),
        full: reading.full.unwrap_or(false),
        inferred_full: false,
        ..d.clone()
    }
}

/// Only update a unique, already identified standard device. Never turn a
/// cached radio frame or a different slot on the same receiver into a sample.
pub fn power_events(devices: &[Device]) -> Vec<Device> {
    // The caller holds the desktop monitor lock. If sync() is opening a
    // device, leave the sample in its mailbox for the next event pass.
    let Ok(channels) = CHANNELS.try_lock() else {
        return vec![];
    };
    let mut rows = vec![];
    for (id, w) in channels.iter() {
        if !w.running() || ignored(id.0, id.1) {
            continue;
        }
        if let Some(event) = w.event(*id, devices) {
            if event.status_only() {
                observe(&event.key, Event::Passive);
            }
            rows.push(event);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passive_cadence_only_bridges_short_jitter_without_extending_sample_lifetime() {
        let mut p = PushCadence::default();
        let start = Instant::now();
        let gap = Duration::from_secs(5);
        let fresh = Duration::from_secs(2);
        for i in 0..3 {
            p.report("a", start + gap * i);
            assert!(p.grace(start + gap * (i + 1), gap, fresh).is_none());
        }
        p.report("a", start + gap * 3);
        let due = start + gap * 4;
        assert_eq!(p.grace(due, gap, fresh), Some(Duration::from_millis(250)));
        assert_eq!(
            p.grace(due + Duration::from_millis(200), gap, fresh),
            Some(Duration::from_millis(50))
        );
        assert!(
            p.grace(due + Duration::from_millis(250), gap, fresh)
                .is_none()
        );
        assert!(p.grace(due, gap, Duration::ZERO).is_none());
        assert!(p.grace(due, fresh, fresh).is_none());
        p.report("b", due);
        assert!(p.grace(due + gap, gap, fresh).is_none());
    }
    #[test]
    #[ignore = "Requires a supported receiver with a secondary HID status stream"]
    fn attached_scan_and_supplement_have_distinct_schedules() {
        use crate::energy::{cadence, report};
        enable_power_events();
        let rows = crate::hid::scan();
        let ids = CHANNELS.lock().unwrap().keys().copied().collect();
        conserve_power(&ids);
        let mut seen = 0;
        for d in rows {
            let Some(r) = report(&d.key) else { continue };
            let Some(period) = r["supplementalMs"].as_u64() else {
                continue;
            };
            cadence(&d.key, Duration::from_secs(60), Duration::from_secs(60));
            let quiet = report(&d.key).unwrap();
            assert_eq!(quiet["supplementalPaused"], true);
            assert_eq!(quiet["intervalSec"], 60);
            println!(
                "{} scan=60s, supplemental={}ms, paused=true",
                d.kind, period
            );
            seen += 1;
        }
        assert!(seen > 0);
        conserve_power(&Default::default());
        for c in CHANNELS.lock().unwrap().values() {
            if let Some(k) = &c.traffic.lock().unwrap().key
                && let Some(r) = report(k)
            {
                assert_eq!(r["supplementalPaused"], false);
            }
        }
    }
    #[test]
    #[ignore = "Requires an awake, supported receiver on this PC"]
    fn attached_power_stream() {
        let api = HidApi::new().unwrap();
        enable_power_events();
        sync(&api);
        let ids: Vec<_> = CHANNELS.lock().unwrap().keys().copied().collect();
        println!("channels {ids:X?}");
        let mut monitor = crate::monitor::Monitor::default();
        let rows: Vec<_> = api
            .device_list()
            .filter(|info| ids.contains(&(info.vendor_id(), info.product_id())))
            .filter_map(|i| super::super::single(&api, i).map(|d| d.with_hid(i)))
            .collect();
        for d in &rows {
            println!(
                "initial {} raw={} mV={} live={}",
                d.name,
                d.percent,
                d.millivolts,
                d.live()
            );
        }
        assert!(rows.iter().any(Device::live));
        monitor.accept(rows, chrono::Utc::now().timestamp());
        let start = Instant::now();
        let mut count = 0;
        while start.elapsed() < Duration::from_secs(13) {
            thread::sleep(Duration::from_millis(100));
            let events = power_events(&monitor.devices);
            if let Some(d) = events.first() {
                let key = d.key.clone();
                print!(
                    "{:?} raw={} mv={} charging={}",
                    start.elapsed(),
                    d.percent,
                    d.millivolts,
                    d.charging
                );
                monitor.receive_power(events, chrono::Utc::now().timestamp());
                let d = monitor.devices.iter().find(|d| d.key == key).unwrap();
                println!(" display={} live={}", d.percent, d.live());
                count += 1;
            }
        }
        assert!(count >= 2);
    }
    #[test]
    #[ignore = "Requires a physical mouse: move, leave still for 75 seconds, then move again"]
    fn attached_sleep_hold_cycle() {
        const SLEEP_SECONDS: i64 = 60;
        let api = HidApi::new().unwrap();
        let info = api
            .device_list()
            .find(|i| {
                (i.usage_page(), i.usage()) == (0xff02, 2)
                    && !blocked(i)
                    && models::lookup(i.vendor_id(), i.product_id()).is_some_and(|m| {
                        matches!(
                            m.driver,
                            models::Driver::Vgn {
                                family: vgn::Family::Da,
                                receiver: true
                            }
                        )
                    })
            })
            .expect("connect a supported wireless mouse receiver");
        let mut m = crate::monitor::Monitor::default();
        let start = Instant::now();
        let mut last_live = None;
        let mut first_sleep = None;
        let mut expired = false;
        let mut previous = None;
        let mut poll = Instant::now();
        while start.elapsed() < Duration::from_secs(300) {
            if Instant::now() >= poll {
                if let Some(d) = super::super::single(&api, info) {
                    let now = chrono::Utc::now().timestamp();
                    if d.live() {
                        println!(
                            "device {}% {} mV charging={}",
                            d.percent, d.millivolts, d.charging
                        );
                    }
                    let alerts = m.accept(vec![d.with_hid(info)], now);
                    let current = &m.devices[0];
                    if current.live() {
                        if expired {
                            assert_eq!(m.tray_meter().0, Some(current.percent));
                            assert!(!current.holding());
                            if models::power(info.vendor_id(), info.product_id())
                                .is_some_and(|p| p.discharge.is_some())
                                && !current.charging
                                && let Some((_, level)) = last_live
                            {
                                assert!(current.percent <= level);
                            }
                            println!("awake {:?} fresh {}%", start.elapsed(), current.percent);
                            return;
                        }
                        last_live = Some((now, current.percent));
                        first_sleep = None;
                    } else if let Some((stamp, level)) = last_live
                        && current.connected
                        && (current.asleep || current.holding())
                    {
                        let since = *first_sleep.get_or_insert(now);
                        assert!(alerts.is_empty());
                        assert_eq!(current.cached_at, Some(stamp));
                        if now - since < SLEEP_SECONDS {
                            assert!(current.holding());
                            assert_eq!(m.tray_meter().0, Some(level));
                        }
                    }
                }
                poll = Instant::now() + Duration::from_secs(3);
            }
            let now = chrono::Utc::now().timestamp();
            m.expire_sleep_holds(now);
            if let Some(d) = m.devices.first() {
                let state = (d.live(), d.asleep, d.holding(), m.tray_meter().0);
                if previous != Some(state) {
                    println!(
                        "{:?} live={} asleep={} holding={} tray={:?} cached={:?}",
                        start.elapsed(),
                        d.live(),
                        d.asleep,
                        d.holding(),
                        m.tray_meter().0,
                        d.cached_at
                    );
                    previous = Some(state);
                }
                if let Some(t) = first_sleep
                    && now - t >= SLEEP_SECONDS
                    && d.asleep
                {
                    assert!(!d.holding() && m.tray_meter().0.is_none());
                    if !expired {
                        println!("expired after {} seconds; move now", now - t);
                    }
                    expired = true;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("did not observe a full sleep and wake cycle");
    }

    #[test]
    fn passive_frames_replace_prior_alarm_and_completion_flags() {
        let prev = Device {
            cached_at: Some(3),
            cached_property: true,
            inventory_incomplete: true,
            no_response: true,
            radio_silent: true,
            reception: Some(Default::default()),
            voltage_only: true,
            battery_identity: Some("same-receiver".into()),
            full: true,
            full_signal: true,
            inferred_full: true,
            low_signal: true,
            sleep_hold_until: Some(12),
            pending_until: Some(9),
            poll_deferred: true,
            replayed: true,
            ..Default::default()
        };
        let normal = refresh(&prev, Reading::new(41, false).unwrap());
        assert!(!normal.full && !normal.inferred_full && !normal.full_signal && !normal.low_signal);
        assert!(normal.live() && normal.sleep_hold_until.is_none() && !normal.replayed);
        assert!(!normal.poll_deferred && normal.pending_until.is_none());
        assert!(!normal.inventory_incomplete && !normal.no_response && !normal.radio_silent);
        assert!(!normal.voltage_only && normal.reception.is_none());
        assert_eq!(normal.battery_identity, prev.battery_identity);
        let mut low = Reading::new(6, false).unwrap();
        low.low = true;
        let d = refresh(&normal, low);
        assert!(d.low_signal);
        let full = refresh(&d, Reading::new(100, false).unwrap().completed());
        assert!(full.full && full.full_signal && !full.low_signal);
    }

    fn sample_stream() -> Stream {
        // As in sync(), initialize the override index before taking a
        // revision snapshot. Parallel channel tests may be its first reader.
        let _ = custom::blocks_auxiliary((0x3554, 0xfb56));
        Stream::new(Plan::load((0x3554, 0xfb56), (0xff02, 2), 1, (17, 17, 0), "").unwrap())
    }
    #[test]
    fn same_receiver_samples_keep_history_dependent_voltage_recovery() {
        // The starting voltage seeds an accepted 91% for the warm session.
        // Then both sessions receive the same observed raw value and voltages.
        let id = (0x3554, 0xfb56);
        let mut stream = sample_stream();
        let now = Instant::now();
        let mut decode = |mv: u16| {
            let [hi, lo] = mv.to_be_bytes();
            let bytes = frame(4, &[70, 0, hi, lo]);
            stream.decode(&frame(3, &[1]), now);
            let reading = stream.decode(&bytes, now).unwrap();
            // d023286 used Wire::decode after the same link confirmation.
            assert_eq!(stream.plan.wire.decode(&bytes), Some(reading));
            assert_eq!(
                (reading.percent, reading.mv, reading.charging),
                (70, mv, false)
            );
            reading
                .device(stream.plan.route.key.clone(), "Receiver", "mouse", false)
                .with_product(id)
        };
        let mut monitor = crate::monitor::Monitor::default();
        let mut tracker = crate::battery::Tracker::default();
        let mut baseline = decode(4064);
        monitor.accept(vec![baseline.clone()], 100);
        tracker.adjust(&mut baseline, 100);
        assert_eq!((baseline.percent, monitor.devices[0].percent), (91, 91));
        for (elapsed, mv, candidate) in [(5, 4076, 94), (10, 4072, 93), (15, 4076, 94)] {
            let mut row = decode(mv);
            let mut cold = crate::monitor::Monitor::default();
            cold.accept(vec![row.clone()], 100 + elapsed);
            monitor.receive_power(vec![row.clone()], 100 + elapsed);
            tracker.adjust(&mut row, 100 + elapsed);
            let study = serde_json::to_value(&tracker.study).unwrap();
            let sample = study[&row.key][""]["recent"]
                .as_array()
                .unwrap()
                .last()
                .unwrap();
            println!(
                "raw={} mV={} candidate={} cold={} warm={} reason={}",
                sample["raw"],
                mv,
                sample["candidate"],
                cold.devices[0].percent,
                monitor.devices[0].percent,
                sample["reason"]
            );
            assert_eq!(sample["reason"], "voltageRecovery");
            assert_eq!(sample["candidate"], candidate);
            assert_eq!(cold.devices[0].percent, candidate);
            assert_eq!((row.percent, monitor.devices[0].percent), (91, 91));
        }
    }

    #[test]
    fn stale_channel_is_ineligible_for_writes_or_pending_readings() {
        let mut plan = sample_stream().plan;
        plan.revision = custom::native::revision().wrapping_sub(1);
        let old = Channel {
            plan,
            attachment: Default::default(),
            identity: None,
            path: String::new(),
            passive: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            sample: Mutex::new(None),
            traffic: Mutex::default(),
        };
        assert!(!old.running());
    }
    #[test]
    fn edited_wire_is_shared_by_both_paths() {
        let mut s = sample_stream();
        let now = Instant::now();
        s.plan.wire.request[1] = 42;
        s.plan.wire.frames[0].percent = 10;
        let mut packet = frame(4, &[0xff, 1, 15, 155, 61]);
        packet[5] = 4;
        packet[16] = packet[..16].iter().fold(85u8, |v, x| v.wrapping_sub(*x));
        assert_eq!(s.request(Request::Battery).unwrap()[1], 42);
        s.decode(&frame(3, &[1]), now);
        let active = s.plan.route.decode(&s.plan.wire, &packet, false).unwrap();
        let passive = s.decode(&packet, now).unwrap();
        assert_eq!((active.percent, passive.percent), (61, 61));
    }
    fn frame(op: u8, data: &[u8]) -> [u8; 17] {
        let mut f = vgn::da_request(op);
        f[5] = 2;
        f[6..6 + data.len()].copy_from_slice(data);
        f[16] = f[..16].iter().fold(0x55u8, |s, x| s.wrapping_sub(*x));
        f
    }
    #[test]
    fn captured_charge_cycle_updates_status_before_adjusting_percentage() {
        let mut stream = sample_stream();
        let mut m = crate::monitor::Monitor::default();
        let mut row = Device {
            key: "rx".into(),
            kind: "mouse".into(),
            input_id: Some((0x3554, 0xfb56)),
            percent: 55,
            millivolts: 3963,
            ..Device::default()
        };
        m.accept(vec![row.clone()], 100);
        let start = Instant::now();
        for (t, packet, charging, expected) in [
            (
                5,
                [8, 4, 0, 0, 0, 2, 80, 1, 0x10, 0x94, 0, 0, 0, 0, 0, 0, 0x52],
                true,
                66,
            ),
            (
                95,
                [8, 4, 0, 0, 0, 2, 80, 1, 0x10, 0x94, 0, 0, 0, 0, 0, 0, 0x52],
                true,
                80,
            ),
            (
                96,
                [8, 4, 0, 0, 0, 2, 85, 0, 0x0f, 0xbf, 0, 0, 0, 0, 0, 0, 0x24],
                false,
                80,
            ),
            (
                115,
                [8, 4, 0, 0, 0, 2, 75, 0, 0x0f, 0x9b, 0, 0, 0, 0, 0, 0, 0x52],
                false,
                74,
            ),
            (
                120,
                [8, 4, 0, 0, 0, 2, 75, 0, 0x0f, 0x9b, 0, 0, 0, 0, 0, 0, 0x52],
                false,
                74,
            ),
            (
                180,
                [8, 4, 0, 0, 0, 2, 65, 0, 0x0f, 0x9b, 0, 0, 0, 0, 0, 0, 0x5c],
                false,
                74,
            ),
        ] {
            let now = start + Duration::from_secs(t);
            stream.decode(&frame(3, &[1]), now);
            let reading = stream.decode(&packet, now).unwrap();
            row.charging = reading.charging;
            row.percent = reading.percent.into();
            row.millivolts = reading.mv.into();
            assert!(
                m.receive_power(vec![row.clone()], 100 + t as i64)
                    .is_empty()
            );
            let d = &m.devices[0];
            assert_eq!((d.charging, d.percent), (charging, expected));
            assert_eq!(m.minimum(), Some(expected));
        }
    }
    #[test]
    fn only_valid_online_packets_rearm_the_fallback() {
        let mut s = sample_stream();
        let now = Instant::now();
        let up = frame(3, &[1]);
        let down = frame(3, &[0]);
        let level = frame(4, &[75, 0, 15, 155]);
        assert!(s.decode(&level, now).is_none());
        s.decode(&up, now);
        assert_eq!(s.decode(&level, now).unwrap().mv, 3995);
        assert_eq!(s.due(now + PERIOD), Some(Request::Link));
        let next = now + PERIOD;
        s.decode(&up, next);
        assert_eq!(s.due(next), Some(Request::Battery));
        assert!(s.due(next + PERIOD).is_none());
        s.decode(&down, next);
        assert!(s.decode(&level, next).is_none());
        assert!(s.due(next + PERIOD).is_none());
    }
    #[test]
    fn quiet_stable_stream_yields_to_inventory_but_never_delays_incoming_changes() {
        let mut s = sample_stream();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let timing = Some((Duration::from_secs(60), Duration::ZERO));
        let level = frame(4, &[75, 0, 15, 155]);
        let up = frame(3, &[1]);
        let mut extra = Vec::new();
        // Replay ten minutes. Both the scheduled scan and the listener receive
        // simulated replies. Use whole-second timer ticks and 1 ms USB latency.
        for t in 0..=600 {
            let now = at(t);
            if t % 60 == 0 {
                s.decode(&up, now);
                s.decode(&level, now).unwrap();
            }
            s.reschedule(timing);
            if let Some(request) = s.due(now) {
                assert_eq!(request, Request::Link);
                extra.push(t);
                let reply = now + Duration::from_millis(1);
                s.decode(&up, reply);
                assert_eq!(s.due(reply), Some(Request::Battery));
                s.decode(&level, reply + Duration::from_millis(1)).unwrap();
            }
        }
        assert_eq!(extra, [5, 36]);
        assert_eq!(s.period, Duration::from_secs(60));
        // A burst of charging frames alone is not a verified steady run.
        for t in 601..605 {
            s.decode(&up, at(t));
            let d = s.decode(&frame(4, &[75, 1, 15, 156]), at(t)).unwrap();
            assert!(d.charging);
            s.reschedule(None);
            assert_eq!(s.period, PERIOD);
        }
        assert_eq!(s.due(at(609)), Some(Request::Link));
        s.decode(&frame(3, &[0]), at(609));
        assert_eq!(s.due(at(709)), None);
        // A fresh connection cannot inherit the preceding stability streak.
        s.decode(&up, at(710));
        s.decode(&level, at(710)).unwrap();
        s.reschedule(timing);
        assert_eq!(s.period, PERIOD);
    }

    #[test]
    fn charging_watchdog_yields_to_verified_plateaus_on_cable_and_receiver() {
        let start = Instant::now();
        let secs = Duration::from_secs;
        let at = |t| start + secs(t);
        let receiver = sample_stream();
        let cable =
            Stream::new(Plan::load((0x3554, 0xfb55), (0xff02, 2), 1, (17, 17, 0), "").unwrap());
        assert!(receiver.plan.requires_link() && !cable.plan.requires_link());
        for mut s in [receiver, cable] {
            let up = frame(3, &[1]);
            let grant = |seconds| Some((secs(seconds), Duration::ZERO));
            // Let actual battery reports cover the first two quick checks.
            // A small voltage ripple must not hide a steady 100% reading.
            for (t, timing, expected) in [
                (0, None, 5),
                (5, None, 5),
                (10, grant(15), 15),
                (25, grant(15), 15),
                (40, grant(30), 30),
                (70, grant(60), 60),
                (130, grant(60), 60),
            ] {
                let now = at(t);
                s.ingest(&up, now);
                let packet = frame(4, &[100, 1, 15, 155 + (t % 2) as u8]);
                let d = s.ingest(&packet, now).0.unwrap();
                assert!(d.charging && d.percent == 100);
                s.reschedule(timing);
                assert_eq!(s.period, secs(expected));
                assert_eq!(s.due(now + s.period - Duration::from_millis(1)), None);
            }
            // A permission from the previous monitor tick cannot delay a
            // changed percentage, unplug, or the start of another charge.
            for (t, percent, charging) in [(190, 99, true), (191, 99, false), (192, 99, true)] {
                s.ingest(&up, at(t));
                let packet = frame(4, &[percent, u8::from(charging), 15, 155]);
                let d = s.ingest(&packet, at(t)).0.unwrap();
                assert_eq!((d.percent, d.charging), (percent, charging));
                s.reschedule(grant(60));
                assert_eq!(s.period, PERIOD);
            }
            let command = if s.plan.requires_link() {
                Request::Link
            } else {
                Request::Battery
            };
            assert_eq!(s.due(at(197)), Some(command));
            assert_eq!(s.due(at(300)), None);
            assert_eq!(s.due(at(600)), None);
        }
    }

    #[test]
    fn independent_charge_hint_does_not_resurrect_a_skipped_idle_probe() {
        for after_skip in [false, true] {
            let mut s = sample_stream();
            let start = Instant::now();
            let at = |t| start + Duration::from_secs(t);
            s.link = Some((start, true));
            s.record_gauge(Reading::new(75, false).unwrap(), start);
            if !after_skip {
                s.note_status(true);
            }
            assert!(s.skip(at(6)));
            if after_skip {
                s.note_status(true);
            }
            assert_eq!(s.due(at(7)), None);
            assert_eq!(s.due(at(60)), None);
            assert_eq!(s.battery.unwrap().0, start);
            s.record_gauge(Reading::new(76, true).unwrap(), at(61));
            assert_eq!(s.due(at(65)), None);
            assert_eq!(s.due(at(66)), Some(Request::Link));
        }
    }

    #[test]
    fn status_and_alarm_changes_break_a_charging_run_without_rearming_it() {
        let mut s = sample_stream();
        let start = Instant::now();
        let at = |t| start + Duration::from_secs(t);
        let grant = Some((Duration::from_secs(60), Duration::ZERO));
        let mut gauge = Reading::new(100, true).unwrap();
        for t in [0, 5, 10] {
            s.record_gauge(gauge, at(t));
        }
        s.link = Some((at(10), true));
        s.reschedule(grant);
        let previous = s.battery;
        s.note_status(false);
        s.reschedule(None);
        assert_eq!(s.battery, previous);
        assert_eq!(s.period, Duration::from_secs(60));
        assert_eq!(s.due(at(69)), None);
        // A change back is still a new charging run.
        s.record_gauge(gauge, at(70));
        s.reschedule(grant);
        assert_eq!(s.period, PERIOD);
        for t in [75, 80] {
            s.record_gauge(gauge, at(t));
        }
        s.reschedule(grant);
        assert_eq!(s.period, Duration::from_secs(60));
        gauge.full = Some(true);
        s.record_gauge(gauge, at(81));
        s.reschedule(grant);
        assert_eq!(s.period, PERIOD);
        gauge.low = true;
        for t in [82, 83, 84] {
            s.record_gauge(gauge, at(t));
            s.reschedule(grant);
            assert_eq!(s.period, PERIOD);
        }
        assert_eq!(s.due(at(89)), Some(Request::Link));
        s.note_status(false);
        assert_eq!(s.due(at(150)), None);
        assert_eq!(s.due(at(200)), None);
    }

    #[test]
    fn status_bit_cannot_be_invented_from_the_online_byte_or_an_unknown_frame() {
        let s = sample_stream();
        let plain = s.plan.route.link.as_ref().unwrap();
        let up = frame(3, &[1, 1]);
        assert_eq!(plain.charge_status(&up), None);
        let make = |tests| {
            let mut spec = serde_json::to_value(plain).unwrap();
            spec["frame"]["charging"] = tests;
            serde_json::from_value::<super::super::vgn::Link>(spec).unwrap()
        };
        use serde_json::json;
        for bad in [
            json!([[6, 1]]),
            json!([[16, 1, 1, 1]]),
            json!([[7, 2, 2, 1]]),
            json!([[7, 0, 255]]),
            json!([[17, 1]]),
            json!([[7, 1, 1, 0]]),
            json!([[7, 1], [7, 0]]),
            json!([[0, 8]]),
        ] {
            assert!(!make(bad).valid());
        }
        let link = make(json!([[7, 1, 1, 1]]));
        assert!(link.valid());
        assert_eq!(link.charge_status(&up), Some(true));
        assert_eq!(link.charge_status(&frame(3, &[1, 2])), Some(false));
        assert_eq!(link.charge_status(&frame(3, &[0, 1])), None);
        assert_eq!(link.charge_status(&frame(4, &[1, 1])), None);
        let mut corrupt = up;
        corrupt[16] ^= 1;
        assert_eq!(link.charge_status(&corrupt), None);
    }

    #[test]
    fn status_only_transition_keeps_the_measurement_and_its_clock() {
        let mut m = crate::monitor::Monitor::default();
        let start = 1_790_000_000;
        let d = Device {
            key: "signal-test".into(),
            kind: "headset".into(),
            percent: 57,
            grace_sec: 600,
            input_id: Some((0x1234, 0x4321)),
            ..Default::default()
        };
        let raw = raw_report(&d).unwrap();
        m.accept(vec![d], start);
        for (sec, charging) in [(11, true), (21, false), (24, true)] {
            let row = charge_patch(&m.devices[0], raw, start, charging, start + sec).unwrap();
            assert!(row.status_only());
            m.receive_power(vec![row], start + sec);
            let d = &m.devices[0];
            assert_eq!((d.percent, d.charging), (57, charging));
            assert!(d.status_only());
            assert_eq!(m.history.last_sample(&d.key).unwrap().time, start);
            assert_eq!(m.status()["devices"][0]["lastReadingAt"], start);
            assert!(charge_patch(d, raw, start, charging, start + sec + 1).is_none());
        }
        let previous = &m.devices[0];
        for stale in [
            Device {
                replayed: true,
                ..previous.clone()
            },
            Device {
                asleep: true,
                ..previous.clone()
            },
            Device {
                cached_at: Some(start),
                ..previous.clone()
            },
            Device {
                poll_deferred: true,
                ..previous.clone()
            },
        ] {
            assert!(charge_patch(&stale, raw, start, false, start + 26).is_none());
        }
        let mut next = raw;
        next.percent = 56;
        m.receive_power(vec![refresh(previous, next)], start + 40);
        assert!(!m.devices[0].status_only());
        // The history chart intentionally samples less often than readings.
        assert_eq!(m.status()["devices"][0]["lastReadingAt"], start + 40);
    }

    #[test]
    fn charge_event_is_single_use_and_cannot_cross_owners_or_refresh_a_dead_peer() {
        let id = (0x1234, 0x4321);
        let ch = Arc::new(test_channel());
        let row = Device {
            percent: 42,
            input_id: Some(id),
            key: "single".into(),
            ..Default::default()
        };
        Scan::start(ch.clone(), true)
            .unwrap()
            .identify(&row, "rule");
        let queue = || {
            let mut t = ch.traffic.lock().unwrap();
            t.finished = Some(Instant::now() - Duration::from_secs(1));
            t.charge = Some((Instant::now(), true));
        };
        queue();
        assert!(ch.event(id, &[row.clone(), row.clone()]).is_none());
        assert!(ch.event(id, std::slice::from_ref(&row)).is_none());
        queue();
        let changed = ch.event(id, std::slice::from_ref(&row)).unwrap();
        assert!(changed.status_only() && changed.charging);
        queue();
        ch.invalidate_link();
        assert!(ch.event(id, std::slice::from_ref(&row)).is_none());
        queue();
        Scan::start(ch.clone(), false)
            .unwrap()
            .identify(&row, "other");
        assert!(ch.event(id, &[row]).is_none());
    }

    #[test]
    fn queued_status_can_only_supersede_an_older_gauge() {
        let id = (0x1234, 0x4321);
        let row = Device {
            key: "single".into(),
            percent: 42,
            input_id: Some(id),
            ..Default::default()
        };
        for newer in [false, true] {
            let ch = Arc::new(test_channel());
            Scan::start(ch.clone(), true)
                .unwrap()
                .identify(&row, "rule");
            let at = Instant::now() - Duration::from_millis(30);
            let later = at + Duration::from_millis(10);
            {
                let mut t = ch.traffic.lock().unwrap();
                t.finished = Some(at - Duration::from_secs(1));
                t.charge = Some((if newer { later } else { at }, true));
            }
            let mut measurement = raw_report(&row).unwrap();
            measurement.percent = 41;
            *ch.sample.lock().unwrap() = Some((if newer { at } else { later }, measurement));
            let d = ch.event(id, std::slice::from_ref(&row)).unwrap();
            assert_eq!((d.percent, d.charging, d.status_only()), (41, false, false));
            let patch = ch.event(id, std::slice::from_ref(&d));
            assert_eq!(
                patch.map(|p| (p.percent, p.charging, p.status_only())),
                newer.then_some((41, true, true))
            );
            assert!(ch.event(id, std::slice::from_ref(&d)).is_none());
        }
    }

    #[test]
    fn reversed_charge_reports_are_status_only_and_never_advance_the_deadline() {
        let start = Instant::now();
        let at = |t| start + Duration::from_millis(t);
        for scheduled in [true, false] {
            let mut s = sample_stream();
            if scheduled {
                s.plan.policy.charge_watch = crate::energy::ChargeWatch::Scheduled;
            }
            let up = frame(3, &[1]);
            let timing = Some((Duration::from_secs(60), Duration::ZERO));
            for t in [0, 5000, 35000] {
                s.ingest(&up, at(t));
                s.ingest(&frame(4, &[30, 0, 14, 97]), at(t)).0.unwrap();
                s.reschedule(timing);
            }
            let traffic = Traffic {
                key: Some("a".into()),
                gauge_at: Some(at(35000)),
                finished: Some(at(35000)),
                ..Default::default()
            };
            let charging = frame(4, &[99, 1, 15, 196]);
            assert_eq!(s.ingest(&charging, at(48000)), (None, None));
            assert_eq!(s.due(at(48000)), None);
            assert_eq!(
                s.ingest(&up, at(48040)),
                (None, (!scheduled).then_some((at(48000), true)))
            );
            assert_eq!(s.ingest(&up, at(48041)), (None, None));
            assert_eq!(
                s.battery.map(|(at, r)| (at, r.charging)),
                Some((at(35000), false))
            );
            s.reschedule(timing);
            assert_eq!(s.period, Duration::from_secs(60));
            assert_eq!(s.due(at(48300)), None);
            assert!(s.scan_covers(&traffic, at(95000)));
            let verified = s.ingest(&frame(4, &[31, 1, 15, 196]), at(48303)).0.unwrap();
            assert_eq!((verified.percent, verified.charging), (31, true));
        }
    }

    #[test]
    fn isolated_corrupt_or_late_charge_hints_never_cause_writes() {
        let mut s = sample_stream();
        let start = Instant::now();
        let at = |t| start + Duration::from_millis(t);
        let up = frame(3, &[1]);
        let level = frame(4, &[30, 0, 14, 97]);
        let charging = frame(4, &[85, 1, 15, 196]);
        let timing = Some((Duration::from_secs(60), Duration::ZERO));
        for t in [0, 5000, 35000] {
            s.ingest(&up, at(t));
            s.ingest(&level, at(t)).0.unwrap();
            s.reschedule(timing);
        }
        let mut corrupt = charging;
        corrupt[16] ^= 1;
        assert_eq!(s.ingest(&corrupt, at(43000)), (None, None));
        assert!(s.charge_hint.is_none());
        for t in (44000..90000).step_by(200) {
            assert_eq!(s.ingest(&charging, at(t)), (None, None));
            s.reschedule(timing);
            assert!(!s.skip(at(t)));
            assert_eq!(s.due(at(t)), None);
        }
        assert_eq!(s.link, Some((at(35000), true)));
        assert_eq!(
            s.battery.map(|(at, r)| (at, r.charging)),
            Some((at(35000), false))
        );
        assert_eq!(s.ingest(&up, at(90600)), (None, None));
        s.ingest(&charging, at(93000));
        assert_eq!(s.ingest(&corrupt, at(93001)), (None, None));
        assert_eq!(s.ingest(&up, at(93002)), (None, None));
        assert_eq!(s.due(at(94999)), None);
        assert_eq!(s.due(at(95000)), Some(Request::Link));
        s.ingest(&frame(3, &[0]), at(95001));
        assert_eq!(s.ingest(&charging, at(96000)), (None, None));
        assert!(s.charge_hint.is_none());
        assert_eq!(s.due(at(130000)), None);
    }

    #[test]
    fn stream_watchdog_only_falls_back_once_when_inventory_stops() {
        let mut s = sample_stream();
        let now = Instant::now();
        let at = |seconds| now + Duration::from_secs(seconds);
        for t in [0, 5, 35] {
            s.decode(&frame(3, &[1]), at(t));
            s.decode(&frame(4, &[60, 0, 15, 155]), at(t)).unwrap();
        }
        s.reschedule(Some((Duration::from_secs(60), Duration::ZERO)));
        assert_eq!(s.due(at(94)), None);
        assert_eq!(s.due(at(95)), Some(Request::Link));
        for t in [100, 155, 250, 3600] {
            assert_eq!(s.due(at(t)), None);
        }
    }
    #[test]
    fn skipped_supplements_require_fresh_evidence_and_count_once() {
        let mut stream = sample_stream();
        let t = Instant::now();
        let up = frame(3, &[1]);
        let down = frame(3, &[0]);
        let value = frame(4, &[75, 0, 15, 155]);
        assert!(!stream.skip(t));
        stream.decode(&up, t);
        stream.decode(&value, t).unwrap();
        assert!(!stream.skip(t + PERIOD / 2));
        assert!(stream.skip(t + PERIOD));
        assert!(!stream.skip(t + PERIOD * 3));
        assert_eq!(stream.due(t + PERIOD * 4), Some(Request::Link));
        assert!(!stream.skip(t + PERIOD * 5));
        stream.decode(&up, t + PERIOD * 6);
        stream.decode(&value, t + PERIOD * 6).unwrap();
        assert!(stream.skip(t + PERIOD * 7));
        stream.decode(&down, t + PERIOD * 8);
        assert!(!stream.skip(t + PERIOD * 9));
    }
    fn test_channel() -> Channel {
        Channel {
            plan: sample_stream().plan,
            attachment: Default::default(),
            identity: None,
            path: String::new(),
            passive: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            sample: Mutex::default(),
            traffic: Mutex::default(),
        }
    }

    #[test]
    fn only_a_live_scan_from_the_same_reader_can_cover_a_stable_stream_deadline() {
        let ch = Arc::new(test_channel());
        let mut s = sample_stream();
        let d = Device {
            key: "stream".into(),
            percent: 75,
            ..Default::default()
        };
        let scan = |same, d: &Device| {
            Scan::start(ch.clone(), same).unwrap().identify(d, "rule");
        };
        let covers = |s: &Stream, t| s.scan_covers(&ch.traffic.lock().unwrap(), t);
        let period = Duration::from_secs(60);
        let now = Instant::now();
        s.period = period;
        let sample = (now, raw_report(&d).unwrap());
        s.battery = Some(sample);
        s.link = Some((now, true));
        scan(true, &d);
        let verified = ch.traffic.lock().unwrap().gauge_at.unwrap();
        // Even if no copy of the reply arrives on the other HID handle,
        // a fresh inventory reading prevents a duplicate extra exchange.
        assert!(covers(&s, verified + PERIOD));
        let boundary = verified + period;
        assert!(s.ready(boundary));
        assert!(covers(&s, boundary + Duration::from_millis(200)));
        assert!(!covers(&s, boundary + Duration::from_secs(2)));
        assert_eq!(s.battery, Some(sample));
        s.waiting = Some(boundary);
        assert!(!covers(&s, boundary));
        s.waiting = None;
        s.reschedule(None);
        assert!(!covers(&s, verified + PERIOD));
        s.period = period;
        ch.invalidate_link();
        assert!(!covers(&s, boundary));
        for bad in [
            Device {
                cached_at: Some(42),
                ..d.clone()
            },
            Device {
                replayed: true,
                ..d.clone()
            },
            Device {
                radio_silent: true,
                ..d.clone()
            },
            Device {
                key: "other".into(),
                ..d.clone()
            },
        ] {
            scan(true, &bad);
            assert!(!covers(&s, boundary));
        }
        scan(false, &d);
        assert!(!covers(&s, boundary));
    }

    #[test]
    fn first_positive_stream_frame_after_a_quiet_scan_is_not_a_query_echo() {
        let channel = Arc::new(test_channel());
        let mut row = Device {
            key: "wireless".into(),
            radio_silent: true,
            connected: false,
            percent: -1,
            ..Default::default()
        };
        let peer = || channel.traffic.lock().unwrap().note_peer();
        assert!(!peer());
        let scan = Scan::start(channel.clone(), true).unwrap();
        scan.identify(&row, "rule");
        assert!(channel.independent(Instant::now()).is_none());
        assert!(peer());
        drop(scan);
        assert!(!peer());
        // A new transaction, another reader or an online reply cannot
        // authorize a second wake from a stale link verdict.
        Scan::start(channel.clone(), true)
            .unwrap()
            .identify(&row, "rule");
        let in_flight = Scan::start(channel.clone(), true).unwrap();
        assert!(!peer());
        in_flight.identify(&row, "rule");
        drop(in_flight);
        assert!(!peer());
        Scan::start(channel.clone(), false)
            .unwrap()
            .identify(&row, "rule");
        assert!(!peer());
        row.radio_silent = false;
        row.connected = true;
        Scan::start(channel.clone(), true)
            .unwrap()
            .identify(&row, "rule");
        assert!(!peer());
    }

    #[test]
    fn short_silence_gap_or_a_changed_owner_cannot_cut_a_confirmation() {
        let mut ch = test_channel();
        ch.plan.adaptive = true;
        ch.passive.store(true, Ordering::Release);
        let channel = Arc::new(ch);
        let off = Device {
            key: "wireless".into(),
            radio_silent: true,
            connected: false,
            ..Default::default()
        };
        let start = Instant::now();
        let scan_at = |seconds, owner| {
            let mut scan = Scan::start(channel.clone(), owner).unwrap();
            scan.started = start + Duration::from_secs(seconds);
            scan
        };
        let can_skip = |s: &Scan| s.quiet_owner(&off.key, "rule", s.started);
        scan_at(0, true).identify(&off, "rule");
        let early = scan_at(30, true);
        assert!(!can_skip(&early));
        early.identify(&off, "rule");
        drop(early);
        let second = scan_at(60, true);
        assert!(!can_skip(&second));
        second.identify(&off, "rule");
        drop(second);
        let rest = scan_at(120, true);
        assert!(can_skip(&rest));
        assert!(!rest.quiet_owner("new", "rule", rest.started));
        assert!(!rest.quiet_owner(&off.key, "edited", rest.started));
        assert!(!rest.quiet_owner(&off.key, "rule", rest.started + Duration::from_secs(130)));
        channel.passive.store(false, Ordering::Release);
        assert!(!can_skip(&rest));
        channel.passive.store(true, Ordering::Release);
        channel.traffic.lock().unwrap().note_peer();
        assert!(!can_skip(&rest));
        rest.identify(&off, "rule");
        drop(rest);
        assert!(!can_skip(&scan_at(180, true)));
        for changed in [
            Device {
                cached_at: Some(42),
                ..off.clone()
            },
            Device {
                replayed: true,
                ..off.clone()
            },
            Device {
                connected: true,
                ..off.clone()
            },
            Device {
                radio_silent: false,
                ..off.clone()
            },
        ] {
            scan_at(240, true).identify(&off, "rule");
            scan_at(300, true).identify(&changed, "rule");
            assert!(!can_skip(&scan_at(360, true)));
        }
        scan_at(420, true).identify(&off, "rule");
        scan_at(480, true).identify(&off, "rule");
        assert!(!can_skip(&scan_at(540, false)));
        assert!(!can_skip(&scan_at(600, true)));
    }

    #[test]
    fn supplements_and_reports_follow_the_reader_that_won_the_scan() {
        let mut ch = test_channel();
        ch.plan.require_owner = true;
        let channel = Arc::new(ch);
        let id = (0xda3c, 0xe113);
        let row = Device {
            key: "multi:shared".into(),
            input_id: Some(id),
            percent: 65,
            ..Default::default()
        };
        let deliver = || {
            *channel.sample.lock().unwrap() =
                Some((Instant::now(), Reading::new(62, false).unwrap()));
            channel
                .event(id, std::slice::from_ref(&row))
                .map(|d| d.percent)
        };
        let owner = || channel.independent(Instant::now() + Duration::from_secs(1));
        let route = &channel.plan.route;
        let wire = &channel.plan.wire;
        let mut other = route.clone();
        other.report.push_str("-alt");
        let mut edited = wire.clone();
        edited.request[0] ^= 1;
        assert!(channel.plan.selects(route, wire));
        assert!(!channel.plan.selects(&other, wire));
        assert!(!channel.plan.selects(route, &edited));
        assert_eq!(deliver(), None);
        for _ in 0..3 {
            let first = Scan::start(channel.clone(), true).unwrap();
            first.identify(&row, "rule");
            assert_eq!(owner(), None);
            drop(first);
            assert_eq!(owner().as_ref(), Some(&row.key));
            assert_eq!(deliver(), Some(62));
            // An attempt alone is not evidence of a reader change.
            drop(Scan::start(channel.clone(), false).unwrap());
            assert_eq!(owner().as_ref(), Some(&row.key));
            let next = Scan::start(channel.clone(), false).unwrap();
            assert_eq!(deliver(), None);
            next.identify(&row, "rule");
            drop(next);
            assert!(channel.take_report().is_none());
            assert_eq!(owner(), None);
            assert_eq!(deliver(), None);
            assert!(channel.recent("rule", &row.key, Instant::now()).is_none());
        }
    }

    #[test]
    fn multiple_readers_do_not_activate_a_stream_by_product_number_alone() {
        let pair = (0x33e4, 0x1619);
        let _ = custom::blocks_auxiliary(pair);
        let usage = (0xff02, 2);
        let plan = Plan::load(pair, usage, 1, (17, 17, 65), "").unwrap();
        assert!(plan.require_owner);
        let routes = engine::config(&engine::key(pair)).wireless.unwrap().routes;
        let other = routes.iter().find(|r| r.feature.is_some()).unwrap();
        assert!(!plan.selects(other, &plan.wire));
        assert!(Plan::load(pair, usage, 1, (0, 0, 65), "").is_none());
        assert!(Plan::load(pair, (0xff02, 3), 1, (17, 17, 65), "").is_none());
    }

    #[test]
    fn a_pending_receiver_does_not_force_another_stream_to_query_again() {
        assert!(!can_share("other"));
        regular_inventory(HashSet::from(["retry".to_owned(), "confirm".to_owned()]));
        assert!(!can_share("retry"));
        assert!(!can_share("confirm"));
        assert!(can_share("other"));
        assert!(!thread::spawn(|| can_share("other")).join().unwrap());
        RECHECKS.replace(None);
        assert!(!can_share("other"));
    }

    #[test]
    fn a_stream_can_cover_one_timer_without_inventing_a_second_measurement() {
        let channel = test_channel();
        let id = (0xda3c, 0xe107);
        let key = "local-hid:DA3C:E107:rx:receiver";
        let mut m = crate::monitor::Monitor::default();
        let device = Device {
            key: key.into(),
            name: "Receiver".into(),
            kind: "mouse".into(),
            input_id: Some(id),
            percent: 67,
            ..Default::default()
        };
        m.accept(vec![device.clone()], 100);
        let now = Instant::now();
        let rule = "DA3C:E107";
        *channel.traffic.lock().unwrap() = Traffic {
            key: Some(key.into()),
            rule: rule.into(),
            ..Default::default()
        };
        let put = |at, v| *channel.sample.lock().unwrap() = Some((at, v));
        let fresh = Reading::new(64, false).unwrap();
        put(now, fresh);
        let event = channel.event(id, &m.devices).unwrap();
        assert!(!event.replayed);
        assert!(m.receive_power(vec![event], 110).is_empty());
        assert_eq!(m.devices[0].percent, 64);
        assert!(channel.recent(rule, "rx:receiver", now).is_none());
        assert!(channel.recent("old", key, now).is_none());
        let mut same = channel.recent(rule, key, now).unwrap();
        assert!(same.replayed);
        same.key = key.into();
        same.name = device.name.clone();
        assert!(m.accept(vec![same], 111).is_empty());
        assert_eq!(m.status()["devices"][0]["lastReadingAt"], 110);
        assert!(m.devices[0].live());
        assert!(channel.recent(rule, key, now).is_none());
        // A newer frame in the mailbox supersedes a previously delivered one.
        put(now, fresh);
        assert!(channel.event(id, &m.devices).is_some());
        put(now, Reading::new(63, true).unwrap().voltage(3890));
        let new = channel.recent(rule, key, now).unwrap();
        assert!(!new.replayed && new.charging);
        assert_eq!((new.percent, new.millivolts), (63, 3890));
        assert!(channel.event(id, &m.devices).is_none());
        assert!(channel.recent(rule, key, now).is_none());
    }

    #[test]
    fn handoff_stops_on_ambiguous_owner_link_loss_echo_or_expiry() {
        let channel = test_channel();
        let id = (0xda3c, 0xe110);
        let key = "local-hid:DA3C:E110:rx:receiver";
        let row = Device {
            key: key.into(),
            input_id: Some(id),
            percent: 88,
            ..Default::default()
        };
        let other = Device {
            key: "rx:receiver".into(),
            ..row.clone()
        };
        let now = Instant::now();
        *channel.traffic.lock().unwrap() = Traffic {
            key: Some(key.into()),
            rule: "new".into(),
            ..Default::default()
        };
        let put =
            |at| *channel.sample.lock().unwrap() = Some((at, Reading::new(88, false).unwrap()));
        let recent = |at| channel.recent("new", key, at);
        put(now);
        assert!(channel.event(id, std::slice::from_ref(&row)).is_some());
        put(now);
        assert!(channel.event(id, &[other.clone(), row.clone()]).is_none());
        assert!(recent(now).is_none());
        put(now);
        assert!(channel.event(id, &[other]).is_none());
        assert!(recent(now).is_none());
        put(now);
        assert!(channel.event(id, &[row]).is_some());
        put(now);
        channel.invalidate_link();
        assert!(recent(now).is_none());
        assert!(channel.take_report().is_none());
        put(now);
        assert!(recent(now + channel.plan.fresh()).is_none());
        assert!(recent(now + Duration::from_secs(2)).is_none());
        assert!(recent(now - Duration::from_millis(1)).is_none());
        channel.traffic.lock().unwrap().scanning = true;
        assert!(recent(now).is_none());
        channel.traffic.lock().unwrap().scanning = false;
        channel.traffic.lock().unwrap().finished = Some(now);
        assert!(recent(now).is_none());
    }

    #[test]
    fn listener_distinguishes_own_query_from_external_report() {
        let channel = Arc::new(test_channel());
        let scan = Scan::start(channel.clone(), true).unwrap();
        let now = scan.started;
        let put =
            |time| *channel.sample.lock().unwrap() = Some((time, Reading::new(70, false).unwrap()));
        put(now - Duration::from_millis(5));
        let mut d = Device {
            key: "final:key".into(),
            percent: 70,
            ..Default::default()
        };
        scan.identify(&d, "test");
        assert!(channel.sample.lock().unwrap().is_none());
        put(now + Duration::from_millis(5));
        scan.identify(&d, "test");
        assert!(channel.take_report().is_none());
        assert!(channel.sample.lock().unwrap().is_some());
        d.key = "next:key".into();
        scan.identify(&d, "test");
        assert!(channel.sample.lock().unwrap().is_none());
        assert!(channel.independent(Instant::now()).is_none());
        drop(scan);
        let t = channel.traffic.lock().unwrap().finished.unwrap();
        assert!(channel.independent(t).is_none());
        put(t);
        assert!(channel.take_report().is_none());
        for changed in [
            Reading::new(70, true).unwrap(),
            Reading::new(70, false).unwrap().voltage(3950),
            Reading::new(69, false).unwrap(),
            Reading::new(70, false).unwrap().completed(),
        ] {
            channel.traffic.lock().unwrap().delivered = raw_report(&d);
            *channel.sample.lock().unwrap() = Some((t, changed));
            assert_eq!(channel.take_report(), Some((t, changed)));
            // A quick change back is not the original echo.
            put(t);
            assert!(channel.take_report().is_some());
        }
        channel.traffic.lock().unwrap().delivered = raw_report(&d);
        put(t + Duration::from_secs(1));
        assert!(channel.take_report().is_some());
        assert_eq!(
            channel.independent(t + Duration::from_secs(66)).as_deref(),
            Some("next:key")
        );
    }
    #[test]
    fn external_reports_suppress_duplicate_queries_and_reject_bad_frames() {
        let mut s = sample_stream();
        let mut t = Instant::now();
        for p in [75, 65] {
            s.decode(&frame(3, &[1]), t);
            let mut report = frame(4, &[p, 0, 15, 155]);
            assert_eq!(s.decode(&report, t).unwrap().percent, p);
            report[6] += 1;
            assert!(s.decode(&report, t).is_none());
            t += Duration::from_secs(4);
            assert_eq!(s.due(t), None);
            assert!(s.decode(&frame(4, &[75, 0, 15, 155]), t).is_none());
        }
    }
}
