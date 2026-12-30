//! Cache by physical device, limiting concurrent sessions and retries. A slow
//! peripheral must never stall the poll worker or prompt another concurrent read.
use super::reception::{Observed, Stamp};
use super::{
    atk_serial,
    bluetooth::{Group, Receivers},
    earbuds::{self, Parts},
    gatt,
    rfcomm::{self, Model},
};
use crate::Device;
use crate::{energy::PowerPolicy, hid::traffic};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
static STOP: AtomicBool = AtomicBool::new(false);
static CACHE: LazyLock<Mutex<BTreeMap<Key, Slot>>> = LazyLock::new(Default::default);
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{LazyLock, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Groups = BTreeMap<String, Group>;
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Classic(String, u64),
    Paired(String, u64),
    Scanned(String),
    Serial(u16, String),
}
impl Key {
    fn bluetooth_key(&self) -> Option<String> {
        match self {
            Self::Classic(id, _) | Self::Paired(id, _) => Some(format!("bt:{id}")),
            Self::Scanned(rule) => Some(crate::hid::system::routes(rule).into_iter().next()?.key),
            Self::Serial(..) => None,
        }
    }
    fn selected(&self, focus: Option<&super::Targets>) -> bool {
        let Some(keys) = focus else { return true };
        match self {
            Self::Serial(pid, _) => crate::hid::system::serial(*pid)
                .is_some_and(|(rule, _)| keys.values().flatten().any(|id| id == &rule)),
            _ => self
                .bluetooth_key()
                .is_some_and(|key| keys.contains_key(&key)),
        }
    }
}
#[derive(Clone, PartialEq)]
enum Job {
    Audio(Model),
    Paired(String, bool),
    Scanned(String),
    Serial(String),
}
use super::spec::Polling;
impl Job {
    fn compatible(&self, next: &Self) -> bool {
        match (self, next) {
            // Receiver attachment only changes the transport label.
            (Self::Paired(old, _), Self::Paired(new, _)) => old == new,
            _ => self == next,
        }
    }
    fn source(&self) -> &'static str {
        match self {
            Self::Audio(m) if m.transport == "accessory" => "AAP",
            Self::Audio(m) if m.transport == "rfcomm" => "RFCOMM",
            Self::Serial(_) => "Serial",
            _ => "GATT",
        }
    }
    fn bluetooth_rule(&self) -> Option<&str> {
        Some(match self {
            Self::Audio(m) => m.rule(),
            Self::Paired(rule, _) | Self::Scanned(rule) => rule,
            Self::Serial(_) => return None,
        })
    }
    fn policy(&self) -> Option<Polling> {
        crate::hid::system::source(self.bluetooth_rule()?)?.polling
    }
    // Use the device key emitted by apply(), never a Bluetooth address.
    fn monitoring(&self, key: &Key) -> Option<(String, PowerPolicy)> {
        let rule = self.bluetooth_rule()?;
        Some((
            key.bluetooth_key()?,
            crate::hid::custom::policy_for_id(rule).unwrap_or_default(),
        ))
    }
    fn run(self, key: Key, feed: &Feed) -> Option<Reading> {
        let _apt = super::Apartment::new();
        match (self, key) {
            (Self::Audio(m), Key::Classic(_, addr)) => {
                if !rfcomm::paired(addr) {
                    feed.status("disconnected", None);
                    return None;
                }
                rfcomm::read(addr, m, feed).map(|p| Reading::Split(Box::new(feed.observe(p))))
            }
            (Self::Paired(rule, _), Key::Paired(id, addr)) => {
                let mut d = gatt::paired_notify(&rule, addr, feed)?;
                d.key = format!("bt:{id}");
                d.library_id = Some(rule);
                Some(Reading::Whole(Box::new(d)))
            }
            (Self::Scanned(rule), Key::Scanned(_)) => {
                let mut d = crate::hid::system::decode(&rule, &[gatt::scan_battery(&rule, feed)?])?;
                d.library_id = Some(rule);
                Some(Reading::Whole(Box::new(d)))
            }
            (Self::Serial(path), Key::Serial(pid, _)) => atk_serial::read(pid, &path)
                .map(Box::new)
                .map(Reading::Whole),
            _ => None,
        }
    }
}
impl Polling {
    fn gap(&self, failures: u8) -> Duration {
        let seconds = if failures == 0 {
            self.interval
        } else {
            self.retry
                .get(failures as usize - 1)
                .or_else(|| self.retry.last())
                .copied()
                .unwrap_or(self.interval)
        };
        Duration::from_secs(seconds.into())
    }
    fn expiry(&self) -> Duration {
        Duration::from_secs(self.expiry.into())
    }
}

enum Reading {
    Split(Box<Observed>),
    Whole(Box<Device>),
}
impl Reading {
    fn outcome(&self) -> traffic::Report {
        match self {
            Self::Whole(d) => traffic::Report::device(d),
            Self::Split(p) if p.value.levels.iter().any(Option::is_some) => traffic::Report::Gauge,
            Self::Split(_) => traffic::Report::Status,
        }
    }
}
// One bounded mailbox per physical endpoint. A notification never waits for
// the global scan lock. Partial packets only refresh the fields they carry.
#[derive(Default)]
struct Mail {
    pending: Option<(Instant, Reading)>,
    bridge: Option<&'static str>,
    state: &'static str,
    published: bool,
    answered: bool,
    deferred: bool,
}
pub(super) struct Feed {
    session: u64,
    revision: u64,
    pub listen: bool,
    pub idle: Duration,
    cancelled: AtomicBool,
    mail: Mutex<Mail>,
    source: &'static str,
    energy_key: Option<String>,
    attempted: AtomicBool,
    retry: bool,
}
impl Feed {
    fn new(revision: u64, policy: &Polling, source: &'static str) -> Self {
        Self {
            revision,
            session: crate::screen::epoch(),
            listen: policy.listen,
            idle: Duration::from_secs(policy.interval.min(policy.expiry).into()),
            cancelled: AtomicBool::new(false),
            mail: Mutex::new(Mail::default()),
            source,
            energy_key: None,
            attempted: AtomicBool::new(false),
            retry: false,
        }
    }
    pub(super) fn suspended(&self) -> bool {
        crate::screen::paused() || self.session != crate::screen::epoch()
    }
    pub(super) fn query(&self, write: bool) -> Option<()> {
        if self.suspended() {
            self.mail.lock().unwrap_or_else(|e| e.into_inner()).deferred = true;
            return None;
        }
        if self.stopped() {
            return None;
        }
        if let Some(k) = &self.energy_key {
            if !traffic::io(write) {
                self.mail.lock().unwrap_or_else(|e| e.into_inner()).deferred = true;
                return None;
            }
            if !self.attempted.swap(true, Ordering::Relaxed) {
                // A scheduled retry counts once, even when it takes several
                // handshake writes. Failed discovery alone is not a retry.
                if self.retry {
                    traffic::retry();
                }
                crate::energy::observe(k, crate::energy::Event::Query);
            }
        }
        Some(())
    }
    /// Do not reopen a second service, bridge or address after this worker's
    /// request was deferred. Explicit probes have no monitoring scope.
    pub(super) fn can_attempt(&self) -> bool {
        !self.suspended() && !self.stopped() && (self.energy_key.is_none() || !traffic::denied())
    }
    pub fn stopped(&self) -> bool {
        STOP.load(Ordering::Acquire)
            || self.cancelled.load(Ordering::Acquire)
            || self.revision != crate::hid::system::revision()
    }
    pub fn published(&self) -> bool {
        self.mail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .published
    }
    pub fn status(&self, state: &'static str, bridge: Option<&'static str>) {
        let mut m = self.mail.lock().unwrap_or_else(|e| e.into_inner());
        m.state = state;
        m.bridge = bridge;
    }
    fn observe(&self, p: Parts) -> Observed {
        Observed::new(
            p,
            Instant::now(),
            self.source,
            (self.source == "AAP").then_some(1),
        )
    }
    pub fn split(&self, p: Parts) {
        self.post(Reading::Split(Box::new(self.observe(p))))
    }
    pub fn whole(&self, mut d: Device, rule: &str) {
        d.library_id = Some(rule.to_owned());
        self.post(Reading::Whole(Box::new(d)))
    }
    fn post(&self, mut result: Reading) {
        if self.stopped() {
            return;
        }
        let mut m = self.mail.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(key) = &self.energy_key {
            if m.answered || !self.attempted.load(Ordering::Relaxed) {
                crate::energy::observe(key, crate::energy::Event::Passive);
            } else {
                // End the transaction on the first reply, before the long-lived
                // notification loop. Listening time is not response latency.
                traffic::finish(Some(key), result.outcome());
                m.answered = true;
            }
        }
        if let (Some((_, Reading::Split(previous))), Reading::Split(value)) =
            (&m.pending, &mut result)
        {
            **value = value.combine(**previous, Duration::ZERO);
        }

        m.pending = Some((Instant::now(), result));
        m.published = true;
        m.state = "listening";
    }
}
pub(super) fn stopping() -> bool {
    STOP.load(Ordering::Acquire)
}
pub fn shutdown() {
    STOP.store(true, Ordering::Release);
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        let released = earbuds::shutdown();
        if let Ok(mut cache) = CACHE.try_lock() {
            cache.retain(|_, s| {
                s.ready();
                s.pending.is_some()
            });
            if released && cache.is_empty() {
                break;
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
}
#[derive(Default)]
struct Trend {
    raw: VecDeque<i32>,
    smooth: VecDeque<i32>,
}
impl Trend {
    #[cfg(test)]
    fn update(&mut self, pct: i32) -> (i32, bool) {
        self.sample(
            pct,
            Job::Scanned("armorx".into())
                .policy()
                .unwrap()
                .trend
                .unwrap(),
        )
    }
    fn sample(&mut self, pct: i32, [samples, window, rise, ceiling]: [u8; 4]) -> (i32, bool) {
        if self.raw.len() >= usize::from(samples) {
            self.raw.pop_front();
        }
        self.raw.push_back(pct);
        let mut sorted = self.raw.clone().into_iter().collect::<Vec<_>>();
        sorted.sort_unstable();
        let n = sorted.len();
        let level = (sorted[n / 2] + sorted[(n - 1) / 2] + 1) / 2;
        if self.smooth.len() == usize::from(window) {
            self.smooth.pop_front();
        }
        self.smooth.push_back(level);
        (
            level,
            level < i32::from(ceiling)
                && self.smooth.len() == usize::from(window)
                && level - self.smooth[0] >= i32::from(rise),
        )
    }
}

struct Slot {
    revision: u64,
    pending: Option<JoinHandle<(Instant, Option<Reading>)>>,
    last: Option<(Instant, Reading)>,
    next: Instant,
    failures: u8,
    trend: Trend,
    feed: Option<Arc<Feed>>,
    unread: bool,
    binding: Option<Job>,
    context: Option<Group>,
    latest: [Option<Instant>; 3],
    policy: Polling,
}
impl Slot {
    fn new(policy: Polling, revision: u64) -> Self {
        Self {
            revision,
            pending: None,
            last: None,
            next: Instant::now(),
            failures: 0,
            trend: Trend::default(),
            feed: None,
            unread: false,
            binding: None,
            context: None,
            latest: [None; 3],
            policy,
        }
    }
    fn has_notification(&self) -> bool {
        if self.feed.as_ref().is_some_and(|f| f.stopped()) {
            return false;
        }
        self.unread
            || self.feed.as_ref().is_some_and(|f| {
                f.mail
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .pending
                    .is_some()
            })
    }
    fn update_inventory(&mut self, key: &Key, job: &Job, groups: &Groups) {
        if self.feed.as_ref().is_some_and(|f| f.stopped()) {
            return;
        }
        // Transport reflects the current inventory, not the attachment
        // state captured when a long-lived notification worker started.
        self.binding = Some(job.clone());
        if let (Key::Classic(id, _), Job::Audio(_)) = (key, job) {
            self.context = groups.get(id).cloned();
        }
    }
    fn retain_session(&mut self, revision: u64, job: Option<&Job>) -> bool {
        self.ready();
        if self.revision == revision
            && self
                .binding
                .as_ref()
                .zip(job)
                .is_some_and(|(old, next)| old.compatible(next))
            && self.feed.as_ref().is_none_or(|f| !f.stopped())
        {
            return true;
        }
        if let Some(feed) = &self.feed {
            feed.cancelled.store(true, Ordering::Release)
        }
        self.last = None;
        self.binding = None;
        self.context = None;
        self.unread = false;
        // A retiring worker still counts toward the concurrency limit. It
        // cannot be rebound even if the same address reappears immediately.
        self.pending.is_some()
    }
    fn ready(&mut self) {
        let done = self.pending.as_ref().is_some_and(|j| j.is_finished());
        let mut answer = done.then(|| {
            self.pending
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| (Instant::now(), None))
        });
        if let Some(feed) = &self.feed {
            if feed.stopped() {
                self.trend = Trend::default();
                self.last = None;
                self.unread = false;
                return;
            }
            let mut mail = feed.mail.lock().unwrap_or_else(|e| e.into_inner());
            if done && mail.deferred && !mail.published {
                // No request went out. Preserve the original sample time and
                // failure count even on routes configured to clear on failure.
                // Admission rechecks the remaining delay on the next poll.
                self.next = Instant::now();
                mail.state = "deferred";
                return;
            }
            if let Some((time, value)) = mail.pending.take() {
                answer = Some((time, Some(value)));
                self.unread = true;
            }
            if done && mail.published {
                mail.state = "received";
                if answer.as_ref().is_some_and(|(_, v)| v.is_none()) {
                    // Silence after one successful subscription should not double
                    // the interval; rapid link failures still respect retry backoff.
                    if self
                        .last
                        .as_ref()
                        .is_none_or(|(t, _)| t.elapsed() < feed.idle)
                    {
                        self.next = Instant::now() + self.policy.gap(1);
                    }
                    return;
                }
            } else if done && mail.state == "waiting" {
                mail.state = if answer.as_ref().is_some_and(|(_, v)| v.is_some()) {
                    "received"
                } else {
                    "unavailable"
                };
            }
        }
        let Some((at, answer)) = answer else { return };
        if let Some(mut result) = answer {
            if let (Reading::Split(current), Some((_, Reading::Split(previous)))) =
                (&mut result, &self.last)
            {
                **current = current.combine(**previous, Duration::ZERO);
            }
            if let Some(trend) = self.policy.trend
                && let Reading::Whole(device) = &mut result
            {
                // The median and the charging inference are one continuous
                // observation window. An explicit hardware state wins outright.
                let continuous = self.last.as_ref().is_some_and(|(prev, sample)| {
                    matches!(sample, Reading::Whole(d) if d.library_id==device.library_id && d.key == device.key)
                    && at.checked_duration_since(*prev).is_some_and(|gap|gap < self.policy.expiry())
                });
                let eligible = device.live()
                    && !device.replayed
                    && !device.status_only()
                    && device.level.is_empty()
                    && device.batteries.is_empty()
                    && !device.charging
                    && !device.low_signal
                    && !device.full
                    && !device.inferred_full;
                if !continuous || !eligible {
                    self.trend = Trend::default();
                }
                if eligible {
                    (device.percent, device.charging) = self.trend.sample(device.percent, trend);
                    if device.charging {
                        device.detail = "Charging inferred from trend".into()
                    }
                }
            }
            self.failures = 0;
            self.last = Some((at, result));
        } else {
            self.failures = self.failures.saturating_add(1);
            if self.policy.clear_on_failure {
                self.trend = Trend::default();
                self.last = None
            }
        }
        self.next = at + self.policy.gap(self.failures);
    }
    fn audio_parts(&mut self, passive: Option<Observed>, now: Instant) -> Option<Observed> {
        let ttl = self.policy.expiry();
        let active = match &self.last {
            Some((_, Reading::Split(parts))) => parts.expire(now, ttl),
            _ => None,
        };
        let passive = passive.and_then(|parts| parts.expire(now, ttl));
        let parts = match (active, passive) {
            (Some(active), Some(passive)) => {
                let hold = self
                    .policy
                    .freshness_sec
                    .unwrap_or(10)
                    .min(self.policy.expiry);
                active.combine_at(passive, Duration::from_secs(hold.into()), now)
            }
            _ => active.or(passive)?,
        };
        parts.monotonic(&mut self.latest)
    }
    fn apply(
        &mut self,
        key: &Key,
        groups: &mut Groups,
        devices: &mut Vec<Device>,
        revision: u64,
        focus: Option<&super::Targets>,
    ) {
        // A pending worker from before a rule edit can finish during this poll.
        if self.revision != revision || self.feed.as_ref().is_some_and(|f| f.stopped()) {
            return;
        }
        // A focused check drains all worker mail to keep the bounded cache
        // current. Its output filter will hide unselected rows, so retain
        // one delivery for the next notification pass.
        if self.unread && key.selected(focus) {
            self.unread = false;
        }
        let mut report = super::Reception::default();
        if let Some(feed) = &self.feed {
            let m = feed.mail.lock().unwrap_or_else(|e| e.into_inner());
            report.state = m.state.into();
            report.bridge = m.bridge.map(String::from);
        }
        if let Key::Classic(id, addr) = key {
            if let Some(g) = groups.get_mut(id)
                && g.classic_addr() == Some(*addr)
            {
                g.reception = report;
                g.parts = self.audio_parts(g.parts, Instant::now());
            }
            return;
        }
        let Some((at, Reading::Whole(d))) = &self.last else {
            return;
        };
        if at.elapsed() >= self.policy.expiry() {
            return;
        }
        let mut device = d.as_ref().clone();
        if let Key::Paired(id, _) = key {
            groups.remove(id);
            device.key = format!("bt:{id}");
            if matches!(self.binding, Some(Job::Paired(_, true))) {
                device.via = crate::hid::WIRELESS.into()
            }
        }
        let source = if matches!(key, Key::Serial(..)) {
            "Serial"
        } else {
            "GATT"
        };
        let stamp = Stamp {
            time: *at,
            source,
            step: None,
        };
        if device.batteries.is_empty() {
            report
                .samples
                .push(stamp.sample(String::new(), None, device.percent, device.charging));
        } else {
            report.samples.extend(
                device
                    .batteries
                    .iter()
                    .filter(|b| b.reporting())
                    .map(|b| stamp.sample(b.name.clone(), None, b.percent, b.charging)),
            );
        }
        device.reception = Some(report);
        devices.push(device)
    }
}
impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(feed) = &self.feed {
            feed.cancelled.store(true, Ordering::Release)
        }
    }
}
// An unpaired LE service is eligible only with one connected Classic host.
// Don't attribute a nearby controller to a generic Switch or DS4 by PID alone.
fn g8_host(groups: &Groups) -> Option<&String> {
    let mut hosts = groups.iter().filter(|(_, g)| {
        g.classic_endpoint().is_some_and(|(a, name)| {
            a >> 32 == 0xa05a || name.to_ascii_lowercase().starts_with("gamesir-g8+")
        })
    });
    let (id, host) = hosts.next()?;
    // An offline or ambiguous LE pairing does not turn into permission
    // to scan for and query a nearby namesake.
    (hosts.next().is_none() && !host.has_le_peer()).then_some(id)
}
fn targets(groups: &Groups, receivers: &Receivers) -> BTreeMap<Key, Job> {
    let mut jobs = bluetooth_targets(groups, receivers);
    for r in &receivers.devices {
        if r.present && r.src.transport == "batteryService" {
            jobs.insert(Key::Scanned(r.id.clone()), Job::Scanned(r.id.clone()));
        }
    }
    let ports = atk_serial::enumerate();
    for (pid, path) in &ports {
        let pid = *pid;
        // A PID-only rule cannot disambiguate two serial endpoints.
        if ports.iter().filter(|(id, _)| *id == pid).count() != 1 {
            continue;
        }
        if let Some((driver, _)) = crate::hid::system::serial(pid)
            && !crate::hid::custom::native::deleted(&driver)
        {
            jobs.insert(
                Key::Serial(pid, super::opaque_id(path)),
                Job::Serial(path.clone()),
            );
        }
    }
    jobs
}

fn bluetooth_targets(groups: &Groups, receivers: &Receivers) -> BTreeMap<Key, Job> {
    let mut jobs = BTreeMap::new();
    for (id, group) in groups {
        if group.connected() == Some(false) {
            continue;
        }
        if let Some(addr) = group.classic_addr()
            && let Some(model) = rfcomm::identify(group)
            && !crate::hid::custom::native::deleted(model.rule())
        {
            jobs.insert(Key::Classic(id.clone(), addr), Job::Audio(model));
        }
        if let Some((addr, rule, present)) = receivers.paired(group) {
            jobs.insert(Key::Paired(id.clone(), addr), Job::Paired(rule, present));
        }
    }
    if let Some(r) = receivers.devices.iter().find(|r| r.id == "gamesir-g8")
        && !jobs
            .values()
            .any(|j| matches!(j, Job::Paired(rule,_) if *rule==r.id))
        && let Some(host) = g8_host(groups)
    {
        // Zero is never a Bluetooth address. It requests a fresh, unique advertisement.
        jobs.insert(
            Key::Paired(host.clone(), 0),
            Job::Paired(r.id.clone(), false),
        );
    }
    jobs
}
/// AI diagnostics resolve a single installed route. No candidate packets,
/// arbitrary addresses, path strings or identifiers cross the interface.
pub(super) fn probe(rule: &str) -> Result<serde_json::Value, String> {
    let _apt = super::Apartment::new().ok_or("Windows runtime unavailable")?;
    let mut receivers = Receivers::default();
    let mut groups =
        super::bluetooth::enumerate(&mut receivers).ok_or("Windows PnP unavailable")?;
    let jobs: Vec<_> = targets(&groups, &receivers)
        .into_iter()
        .filter(|(k, j)| match (j, k) {
            (Job::Audio(m), _) => m.rule() == rule,
            (Job::Paired(id, _) | Job::Scanned(id), _) => id == rule,
            (Job::Serial(_), Key::Serial(pid, _)) => {
                crate::hid::system::serial(*pid).is_some_and(|(id, _)| id == rule)
            }
            _ => false,
        })
        .collect();
    if jobs.len() > 1 {
        return Err("Multiple matching endpoints".into());
    }
    let Some((key, job)) = jobs.into_iter().next() else {
        return Ok(serde_json::json!([]));
    };
    let revision = crate::hid::system::revision();
    let mut policy = match key {
        Key::Serial(pid, _) => {
            crate::hid::system::serial(pid).and_then(|(_, f)| f.source()?.polling.clone())
        }
        _ => job.policy(),
    }
    .ok_or("Missing policy")?;
    policy.listen = false;
    let feed = Feed::new(revision, &policy, job.source());
    feed.status("waiting", None);
    let read = job.run(key.clone(), &feed);
    let mut report = super::Reception::default();
    {
        let mail = feed.mail.lock().unwrap_or_else(|e| e.into_inner());
        report.state = if mail.state != "waiting" {
            mail.state
        } else if read.is_some() {
            "received"
        } else {
            "unavailable"
        }
        .into();
        report.bridge = mail.bridge.map(String::from);
    }
    let mut sample = None;
    match read {
        Some(Reading::Split(v)) => sample = Some(*v),
        Some(Reading::Whole(v)) => {
            if v.live() {
                report.samples.push(
                    Stamp {
                        time: Instant::now(),
                        source: feed.source,
                        step: None,
                    }
                    .sample(String::new(), None, v.percent, v.charging),
                );
            }
            return Ok(
                serde_json::json!([{"state":report.state,"samples":report.samples,"percent":v.percent,"charging":v.charging}]),
            );
        }
        None => {}
    }
    if let Key::Classic(id, _) = key
        && sample.is_none()
    {
        earbuds::read(
            &mut groups,
            Instant::now() + Duration::from_secs(3),
            Some(&super::Targets::new()),
        );
        sample = groups.get(&id).and_then(|g| g.parts);
    }
    let mut cells = Vec::new();
    if let Some(p) = sample {
        p.describe(rule, &mut report);
        for cell in p.value.levels.iter().flatten() {
            cells.push(serde_json::json!({"percent":cell.percent,"charging":cell.charging}));
        }
    }
    Ok(
        serde_json::json!([{"state":report.state,"bridge":report.bridge,"samples":report.samples,"readings":cells}]),
    )
}
// Only the workers started for this pass may prolong it. An unrelated
// outstanding request must not consume another device's wait budget.
fn waiting_for_first(cache: &BTreeMap<Key, Slot>, requested: &[&Key]) -> bool {
    requested.iter().any(|key| {
        cache
            .get(*key)
            .is_some_and(|slot| slot.pending.is_some() && slot.last.is_none())
    })
}
pub fn collect(
    groups: &mut Groups,
    devices: &mut Vec<Device>,
    stop: Instant,
    receivers: &Receivers,
    focus: Option<&super::Targets>,
) {
    if stopping() {
        return;
    }
    let revision = crate::hid::system::revision();
    for g in groups
        .values_mut()
        .filter(|g| g.connected() == Some(false) && g.broadcast_model.is_some())
    {
        g.reception.state = "disconnected".into();
    }
    let jobs = targets(groups, receivers);
    // This is only called by the single guarded poll thread. A worker never
    // needs to take CACHE, even if its result arrives after this poll ends.
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|k, slot| slot.retain_session(revision, jobs.get(k)));
    let mut active = cache.values().filter(|s| s.pending.is_some()).count();
    let mut listening = cache
        .values()
        .filter(|s| s.pending.is_some() && s.feed.as_ref().is_some_and(|f| f.listen))
        .count();
    let mut waiting = Vec::new();
    for (key, job) in &jobs {
        // Preserve the full job list for subscription lifetimes. The filter
        // only controls which new transfers the current check may start.
        if !key.selected(focus) || stopping() {
            continue;
        }
        let slot = match cache.entry(key.clone()) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let policy = if let Key::Serial(pid, _) = key {
                    crate::hid::system::serial(*pid).and_then(|(_, f)| f.source()?.polling.clone())
                } else {
                    job.policy()
                };
                let Some(policy) = policy else { continue };
                e.insert(Slot::new(policy, revision))
            }
        };
        if crate::screen::paused()
            || slot.pending.is_some()
            || slot.next > Instant::now()
            || active >= 8
            || slot.revision != revision
        {
            continue;
        }
        let target = key.clone();
        let request = job.clone();
        let source = job.source();
        let mut stream = Feed::new(revision, &slot.policy, source);
        // Always reserve half the workers for devices requiring one-shot reads.
        stream.listen &= listening < 4;
        let mut power = PowerPolicy::default();
        if let Some((id, policy)) = job.monitoring(&target) {
            if traffic::paused(&id, policy) || traffic::backing_off(&id) {
                // Leave any existing notification subscription and cached
                // stamps intact. Never start an active session just to listen.
                crate::energy::deferred(&id, slot.policy.gap(0));
                continue;
            }
            power = policy;
            stream.energy_key = Some(id);
            stream.retry = slot.failures > 0
                && slot
                    .feed
                    .as_ref()
                    .is_some_and(|old| old.retry || old.attempted.load(Ordering::Relaxed));
        }
        stream.status("waiting", None);
        let stream = Arc::new(stream);
        let worker = stream.clone();
        let handle = thread::Builder::new()
            .name("battery-device".into())
            .spawn(move || {
                let _scope = worker
                    .energy_key
                    .as_deref()
                    .map(|k| traffic::named(k, power));
                let result = if worker.suspended() {
                    None
                } else {
                    request.run(target, &worker)
                };
                if worker.suspended() {
                    worker
                        .mail
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .deferred = true;
                    return (Instant::now(), None);
                }
                if let Some(k) = &worker.energy_key
                    && worker.attempted.load(Ordering::Relaxed)
                    && !worker
                        .mail
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .answered
                {
                    let report = result
                        .as_ref()
                        .map_or(traffic::Report::Missing, Reading::outcome);
                    traffic::finish(Some(k), report);
                    if !worker.stopped() && report == traffic::Report::Missing {
                        crate::energy::observe(k, crate::energy::Event::Failed);
                    }
                } else if worker.energy_key.is_none()
                    && let Some(Reading::Whole(d)) = &result
                {
                    crate::energy::observe(&d.key, crate::energy::Event::Query);
                }
                (Instant::now(), result)
            });
        if let Ok(handle) = handle {
            if stream.listen {
                listening += 1;
            }
            slot.feed = Some(stream);
            slot.pending = Some(handle);
            active += 1;
            if slot.last.is_none() && (slot.failures == 0 || matches!(key, Key::Serial(..))) {
                waiting.push(key);
            }
        }
    }
    earbuds::read(groups, stop, focus);
    loop {
        for slot in cache.values_mut() {
            slot.ready()
        }
        if stopping() || Instant::now() >= stop || !waiting_for_first(&cache, &waiting) {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    let current = crate::hid::system::revision();
    for (key, job) in &jobs {
        if let Some(slot) = cache.get_mut(key) {
            slot.update_inventory(key, job, groups);
            slot.apply(key, groups, devices, current, focus)
        }
    }
}

/// Drain only notification mail. A Bluetooth update must never cause
/// unrelated HID devices to be queried or wake sleeping receivers.
pub fn pending_events() -> Vec<Device> {
    let mut rows = vec![];
    if stopping() {
        return rows;
    }
    let Ok(mut cache) = CACHE.try_lock() else {
        return rows;
    };
    let revision = crate::hid::system::revision();
    drain_notifications(&mut cache, earbuds::updates(), revision, &mut rows);
    for d in &mut rows {
        crate::hid::custom::native::apply(d)
    }
    rows
}
fn drain_notifications(
    cache: &mut BTreeMap<Key, Slot>,
    mut updates: Groups,
    revision: u64,
    rows: &mut Vec<Device>,
) {
    for (key, slot) in cache.iter_mut() {
        if slot.revision != revision || slot.feed.as_ref().is_none_or(|f| f.stopped()) {
            continue;
        }
        let passive = if let Key::Classic(id, _) = key {
            updates.remove(id)
        } else {
            None
        };
        if passive.is_none() && !slot.has_notification() {
            continue;
        }
        slot.ready();
        let mut groups = Groups::new();
        if let (Key::Classic(id, _), Some(g)) = (key, &slot.context) {
            let group = passive.unwrap_or_else(|| {
                let mut group = g.clone();
                group.parts = earbuds::cached(id, g, revision);
                group
            });
            groups.insert(id.clone(), group);
        }
        slot.apply(key, &mut groups, rows, revision, None);
        // The stored PnP value is inventory context, not a new callback.
        // If expiry or a newer observation removed all parts, emit nothing.
        if let (Some(Job::Audio(model)), Some((id, g))) = (&slot.binding, groups.pop_first())
            && g.parts.is_some()
            && let Some(d) = super::audio_device(id, g, Some(model.rule()))
        {
            rows.push(d);
        }
    }
    for (id, g) in updates {
        let model = rfcomm::identify(&g);
        if let Some(d) = super::audio_device(id, g, model.as_ref().map(|m| m.rule())) {
            rows.push(d);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::super::parts::Level;
    use super::super::test_revision;
    use super::*;

    fn audio_slot() -> (Key, Slot, Arc<Feed>) {
        let revision = test_revision();
        let group = Group::audio_fixture("Galaxy Buds", 42, 6);
        let job = Job::Audio(rfcomm::identify(&group).unwrap());
        let key = Key::Classic("ear".into(), 42);
        let mut slot = Slot::new(job.policy().unwrap(), revision);
        let feed = Arc::new(Feed::new(revision, &slot.policy, job.source()));
        slot.feed = Some(feed.clone());
        slot.update_inventory(&key, &job, &Groups::from([("ear".into(), group)]));
        (key, slot, feed)
    }

    #[test]
    fn expired_audio_callback_cannot_republish_an_old_system_property() {
        let (key, mut slot, _) = audio_slot();
        let revision = slot.revision;
        let expired = Instant::now() - slot.policy.expiry();
        let p = Parts::buds([Level::new(88, false), None, None]).unwrap();
        slot.last = Some((
            expired,
            Reading::Split(Box::new(Observed::new(p, expired, "RFCOMM", None))),
        ));
        slot.unread = true;
        let mut rows = vec![];
        let mut cache = BTreeMap::from([(key, slot)]);
        drain_notifications(&mut cache, Groups::new(), revision, &mut rows);
        assert!(rows.is_empty(), "{rows:?}");
    }

    #[test]
    fn superseded_passive_sample_does_not_fall_back_to_a_cached_pnp_percentage() {
        let (key, mut slot, _) = audio_slot();
        let revision = slot.revision;
        let now = Instant::now();
        slot.latest[0] = Some(now);
        let p = Parts::buds([Level::new(12, false), None, None]).unwrap();
        let mut g = Group::audio_fixture("Galaxy Buds", 42, 6);
        g.parts = Some(Observed::new(
            p,
            now - Duration::from_secs(2),
            "BLE",
            Some(10),
        ));
        let mut rows = vec![];
        let mut cache = BTreeMap::from([(key, slot)]);
        drain_notifications(
            &mut cache,
            Groups::from([("ear".into(), g)]),
            revision,
            &mut rows,
        );
        assert!(rows.is_empty(), "{rows:?}");
    }

    #[test]
    fn same_address_rule_handoff_cancels_the_old_decoder_before_rebinding() {
        let (key, mut slot, feed) = audio_slot();
        let revision = slot.revision;
        feed.split(Parts::buds([Level::new(13, false), None, None]).unwrap());
        let other = Group::audio_fixture("Nothing Ear", 42, 76);
        let new = Job::Audio(rfcomm::identify(&other).unwrap());
        assert!(!slot.retain_session(revision, Some(&new)));
        assert!(feed.stopped() && slot.last.is_none() && slot.context.is_none());
        let mut groups = Groups::from([("ear".into(), other)]);
        slot.apply(&key, &mut groups, &mut vec![], revision, None);
        assert!(groups["ear"].parts.is_none());
    }

    #[test]
    fn accessory_product_change_on_the_same_profile_requires_new_decoder() {
        let revision = test_revision();
        let mut g = Group::audio_fixture("Headphones", 42, 50);
        let key = Key::Classic("ear".into(), 42);
        g.broadcast_model = Some(0x2014);
        let job = Job::Audio(rfcomm::identify(&g).unwrap());
        let mut slot = Slot::new(job.policy().unwrap(), revision);
        let feed = Arc::new(Feed::new(revision, &slot.policy, job.source()));
        slot.feed = Some(feed.clone());
        slot.update_inventory(&key, &job, &Groups::from([("ear".into(), g.clone())]));
        g.broadcast_model = Some(0x200a);
        let other = Job::Audio(rfcomm::identify(&g).unwrap());
        assert_eq!(job.bluetooth_rule(), other.bluetooth_rule());
        assert!(!slot.retain_session(revision, Some(&other)));
        assert!(feed.stopped());
    }

    #[test]
    fn cancelled_feed_cannot_claim_unread_mail_even_before_cache_pruning() {
        let (_, slot, feed) = audio_slot();
        feed.split(Parts::buds([None, Level::new(90, false), None]).unwrap());
        assert!(slot.has_notification());
        feed.cancelled.store(true, Ordering::Release);
        assert!(!slot.has_notification());
    }

    #[test]
    fn same_decoder_rename_keeps_the_subscription_and_uses_the_latest_name() {
        let (key, mut slot, feed) = audio_slot();
        let revision = slot.revision;
        let other = Group::audio_fixture("Galaxy Buds Pro", 42, 6);
        let new = Job::Audio(rfcomm::identify(&other).unwrap());
        assert!(slot.retain_session(revision, Some(&new)));
        slot.update_inventory(&key, &new, &Groups::from([("ear".into(), other)]));
        feed.split(Parts::buds([Level::new(74, false), None, None]).unwrap());
        let mut cache = BTreeMap::from([(key, slot)]);
        let mut rows = vec![];
        drain_notifications(&mut cache, Groups::new(), revision, &mut rows);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].name.as_str(), rows[0].percent),
            ("Galaxy Buds Pro", 74)
        );
        assert!(!feed.stopped());
    }

    fn scaled_slot(name: &str, services: &[u128]) -> (Slot, Arc<Feed>) {
        let revision = test_revision();
        let mut group = Group::audio_fixture(name, 42, 50);
        group.services.extend(services);
        let job = Job::Audio(rfcomm::identify(&group).unwrap());
        assert_eq!(job.bluetooth_rule(), Some("soundcore"));
        let mut slot = Slot::new(job.policy().unwrap(), revision);
        let feed = Arc::new(Feed::new(revision, &slot.policy, job.source()));
        slot.feed = Some(feed.clone());
        slot.update_inventory(
            &Key::Classic("ear".into(), 42),
            &job,
            &Groups::from([("ear".into(), group)]),
        );
        (slot, feed)
    }

    #[test]
    fn masked_service_order_does_not_restart_a_live_subscription() {
        let base = 0x0cf12d31fac34553bd80d6832e700000_u128;
        let services = |n: u128| (1..=n).map(|i| base + i).collect::<Vec<_>>();
        for count in [2, 5] {
            let ids = services(count);
            let (mut slot, feed) = scaled_slot("Soundcore", &ids);
            let mut g = Group::audio_fixture("Soundcore", 42, 50);
            g.services.extend(ids.iter().rev());
            let next = Job::Audio(rfcomm::identify(&g).unwrap());
            assert!(slot.retain_session(slot.revision, Some(&next)));
            assert!(!feed.stopped());
            g.services = vec![base + 9];
            let replacement = Job::Audio(rfcomm::identify(&g).unwrap());
            assert!(!slot.retain_session(slot.revision, Some(&replacement)));
            assert!(feed.stopped());
        }
    }

    #[test]
    fn scaled_name_changes_only_restart_when_fallback_conversion_differs() {
        let (mut slot, feed) = scaled_slot("Soundcore Liberty 5", &[]);
        for name in ["My Soundcore Liberty 5", "Soundcore AeroClip"] {
            let g = Group::audio_fixture(name, 42, 50);
            let next = Job::Audio(rfcomm::identify(&g).unwrap());
            assert!(slot.retain_session(slot.revision, Some(&next)));
            assert!(!feed.stopped());
        }
        let g = Group::audio_fixture("Soundcore Liberty 4 Pro", 42, 50);
        let replacement = Job::Audio(rfcomm::identify(&g).unwrap());
        assert!(!slot.retain_session(slot.revision, Some(&replacement)));
        assert!(feed.stopped());
    }

    #[test]
    fn dropped_audio_route_rejects_late_posts_and_clears_unread_state() {
        let (_, mut slot, feed) = audio_slot();
        let p = Parts::buds([Level::new(10, true), None, None]).unwrap();
        feed.split(p);
        assert!(!slot.retain_session(slot.revision, None));
        feed.split(p);
        assert!(feed.stopped());
        assert!(!slot.has_notification());
        assert!(slot.last.is_none() && slot.context.is_none());
    }

    #[test]
    fn paired_handoff_retires_old_mail_but_keeps_receiver_only_changes() {
        let revision = test_revision();
        let job = Job::Paired("gamesir".into(), false);
        let key = Key::Paired("same-device".into(), 42);
        let mut slot = Slot::new(job.policy().unwrap(), revision);
        let feed = Arc::new(Feed::new(revision, &slot.policy, job.source()));
        slot.feed = Some(feed.clone());
        slot.update_inventory(&key, &job, &Groups::new());
        feed.whole(
            Device {
                percent: 33,
                ..Default::default()
            },
            "gamesir",
        );
        assert!(slot.retain_session(revision, Some(&Job::Paired("gamesir".into(), true))));
        assert!(slot.has_notification() && !feed.stopped());
        assert!(!slot.retain_session(revision, Some(&Job::Paired("replacement".into(), true))));
        assert!(!slot.has_notification() && feed.stopped());
        assert!(slot.last.is_none());
    }

    #[test]
    fn cancelled_worker_reserves_its_slot_until_exit_without_rebinding() {
        let (key, mut slot, feed) = audio_slot();
        let revision = slot.revision;
        let (release, wait) = std::sync::mpsc::channel();
        slot.pending = Some(thread::spawn(move || {
            let _ = wait.recv_timeout(Duration::from_secs(3));
            (Instant::now(), None)
        }));
        let other = Group::audio_fixture("Nothing Ear", 42, 16);
        let new = Job::Audio(rfcomm::identify(&other).unwrap());
        assert!(slot.retain_session(revision, Some(&new)));
        slot.update_inventory(&key, &new, &Groups::from([("ear".into(), other)]));
        let unbound = feed.stopped() && slot.context.is_none();
        release.send(()).unwrap();
        slot.pending.take().unwrap().join().unwrap();
        assert!(unbound);
        assert!(!slot.retain_session(revision, Some(&new)));
    }

    #[test]
    fn expired_gatt_event_preserves_other_devices_and_fresh_recovery() {
        let revision = test_revision();
        let job = Job::Paired("gamesir".into(), false);
        let key = Key::Paired("same-device".into(), 42);
        let mut slot = Slot::new(job.policy().unwrap(), revision);
        let feed = Arc::new(Feed::new(revision, &slot.policy, job.source()));
        slot.feed = Some(feed.clone());
        slot.update_inventory(&key, &job, &Groups::new());
        let stale = Instant::now() - slot.policy.expiry();
        slot.last = Some((
            stale,
            Reading::Whole(Box::new(Device {
                percent: 5,
                ..Default::default()
            })),
        ));
        slot.unread = true;
        let mut cache = BTreeMap::from([(key, slot)]);
        let mut rows = vec![Device {
            key: "other".into(),
            percent: 20,
            ..Default::default()
        }];
        drain_notifications(&mut cache, Groups::new(), revision, &mut rows);
        assert_eq!(rows.len(), 1);
        feed.whole(
            Device {
                percent: 82,
                ..Default::default()
            },
            "gamesir",
        );
        for _ in 0..2 {
            drain_notifications(&mut cache, Groups::new(), revision, &mut rows);
        }
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].key.as_str(), rows[0].percent), ("other", 20));
        assert_eq!(
            (rows[1].key.as_str(), rows[1].percent),
            ("bt:same-device", 82)
        );
    }

    #[test]
    fn already_pending_sibling_cannot_delay_the_requested_inventory() {
        let revision = test_revision();
        let key = Key::Paired("selected".into(), 123);
        let sibling = Key::Paired("other".into(), 321);
        let slot = || {
            let mut s = Slot::new(
                Job::Paired("gamesir".into(), false).policy().unwrap(),
                revision,
            );
            s.pending = Some(thread::spawn(|| (Instant::now(), None)));
            s
        };
        let mut cache = BTreeMap::from([(key.clone(), slot()), (sibling.clone(), slot())]);
        assert!(waiting_for_first(&cache, &[&key]));
        cache.get_mut(&key).unwrap().last = Some((Instant::now(), Reading::Whole(Box::default())));
        assert!(!waiting_for_first(&cache, &[&key]));
        assert!(waiting_for_first(&cache, &[&key, &sibling]));
        for s in cache.values_mut() {
            s.pending.take().unwrap().join().unwrap();
        }
        assert!(!waiting_for_first(&cache, &[&key, &sibling]));
    }

    #[test]
    fn focused_check_leaves_an_unrelated_notification_for_exactly_one_delivery() {
        let revision = test_revision();
        let key = Key::Paired("game".into(), 321);
        let mut slot = Slot::new(
            Job::Paired("gamesir".into(), false).policy().unwrap(),
            revision,
        );
        let feed = Arc::new(Feed::new(revision, &slot.policy, "GATT"));
        slot.feed = Some(feed.clone());
        feed.whole(
            Device {
                percent: 32,
                ..Default::default()
            },
            "gamesir",
        );
        assert!(slot.has_notification());
        let mut targets =
            super::super::Targets::from([("bt:other".into(), Some("gamesir".into()))]);
        let mut rows = vec![];
        for _ in 0..2 {
            slot.ready();
            slot.apply(
                &key,
                &mut Groups::new(),
                &mut rows,
                revision,
                Some(&targets),
            );
            rows.retain(|d| targets.contains_key(&d.key));
            assert!(rows.is_empty());
            assert!(slot.has_notification());
        }
        let first_at = slot.last.as_ref().unwrap().0;
        slot.ready();
        slot.apply(&key, &mut Groups::new(), &mut rows, revision, None);
        assert_eq!((rows[0].key.as_str(), rows[0].percent), ("bt:game", 32));
        assert_eq!(slot.last.as_ref().unwrap().0, first_at);
        assert!(!slot.has_notification());
        feed.whole(
            Device {
                percent: 25,
                ..Default::default()
            },
            "gamesir",
        );
        targets.insert("bt:game".into(), None);
        slot.ready();
        slot.apply(
            &key,
            &mut Groups::new(),
            &mut rows,
            revision,
            Some(&targets),
        );
        assert_eq!(rows[1].percent, 25);
        assert!(!slot.has_notification());
    }

    #[test]
    fn receiver_attachment_changes_transport_without_restarting_or_restamping() {
        let revision = test_revision();
        let key = Key::Paired("transport".into(), 123);
        let mut slot = Slot::new(
            Job::Paired("gamesir".into(), false).policy().unwrap(),
            revision,
        );
        let at = Instant::now();
        let device = Device {
            via: "Bluetooth LE".into(),
            percent: 61,
            ..Default::default()
        };
        slot.last = Some((at, Reading::Whole(Box::new(device))));
        let mut rows = vec![];
        for attached in [false, true, false] {
            slot.update_inventory(
                &key,
                &Job::Paired("gamesir".into(), attached),
                &Groups::new(),
            );
            slot.apply(&key, &mut Groups::new(), &mut rows, revision, None);
            let d = rows.last().unwrap();
            assert_eq!(
                d.via,
                if attached {
                    crate::hid::WIRELESS
                } else {
                    "Bluetooth LE"
                }
            );
            assert_eq!(slot.last.as_ref().unwrap().0, at);
            assert_eq!(d.key, "bt:transport");
            assert_eq!(d.reception, rows[0].reception);
        }
    }

    #[test]
    fn unpaired_g8_requires_one_eligible_connected_host() {
        let mut groups = Groups::new();
        let host = |addr| Group::audio_fixture("Pad", addr, 0);
        groups.insert("other".into(), host(0x1234abcd0000));
        assert_eq!(g8_host(&groups), None);
        groups.insert("host".into(), host(0xa05aabcd0000));
        assert_eq!(g8_host(&groups).map(String::as_str), Some("host"));
        groups.insert("second".into(), host(0xa05aabcd0001));
        assert!(g8_host(&groups).is_none());
    }
    #[test]
    fn paired_link_cannot_turn_into_an_unpaired_scan_after_disconnect() {
        let id = "gamesir-g8";
        let src = crate::hid::system::source(id).unwrap();
        let host = Group::audio_fixture(&src.prefix, 7, 0);
        let le = |online| host.clone().with_le_peer(&src.prefix, 8, online);
        let receivers = Receivers {
            devices: vec![super::super::bluetooth::Receiver {
                id: id.to_owned(),
                src: src.clone(),
                present: false,
            }],
        };
        let keys = |group| {
            bluetooth_targets(&Groups::from([("host".into(), group)]), &receivers)
                .into_keys()
                .filter_map(|k| {
                    if let Key::Paired(_, addr) = k {
                        Some(addr)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(keys(host.clone()), [0]);
        assert_eq!(keys(le(true)), [8]);
        assert!(keys(le(false)).is_empty());
        assert_eq!(keys(le(true)), [8]);
        assert!(keys(le(true).with_le_peer(&src.prefix, 9, true)).is_empty());
    }

    #[test]
    fn monitoring_uses_emitted_device_keys_without_serial_or_address_fallbacks() {
        let paired = Job::Paired("gamesir".into(), false);
        assert_eq!(
            paired
                .monitoring(&Key::Paired("group".into(), 123))
                .unwrap()
                .0,
            "bt:group"
        );
        let scanned = Job::Scanned("armorx".into());
        let decoded = crate::hid::system::decode("armorx", &[50]).unwrap();
        assert_eq!(
            scanned
                .monitoring(&Key::Scanned("armorx".into()))
                .unwrap()
                .0,
            decoded.key
        );
        assert!(
            Job::Serial("port".into())
                .monitoring(&Key::Serial(1, "hash".into()))
                .is_none()
        );
    }

    #[test]
    fn paused_bluetooth_does_not_query_clear_or_restamp_a_cached_reading() {
        let revision = test_revision();
        let mut slot = Slot::new(Job::Scanned("armorx".into()).policy().unwrap(), revision);
        slot.policy.clear_on_failure = true;
        let key = "bt:paused-session-test";
        let mut feed = Feed::new(revision, &slot.policy, "GATT");
        feed.energy_key = Some(key.into());
        let paused = PowerPolicy {
            interaction: crate::energy::Interaction::Passive,
            ..Default::default()
        };
        assert!(traffic::paused(key, paused));
        {
            let _scope = traffic::named(key, paused);
            assert!(feed.query(true).is_none());
            assert!(feed.query(false).is_none());
            assert!(!feed.attempted.load(Ordering::Relaxed));
            assert!(!feed.can_attempt());
            // One-shot probes do not participate in the background policy.
            assert!(
                Feed::new(revision, &slot.policy, "GATT")
                    .query(true)
                    .is_some()
            );
        }
        let previous = Instant::now() - Duration::from_secs(5);
        slot.last = Some((previous, Reading::Whole(Box::default())));
        slot.feed = Some(Arc::new(feed));
        slot.pending = Some(thread::spawn(|| (Instant::now(), None)));
        while slot.pending.is_some() {
            slot.ready();
            thread::yield_now();
        }
        assert_eq!(slot.failures, 0);
        assert!(slot.next <= Instant::now());
        assert_eq!(slot.last.as_ref().unwrap().0, previous);
        let mut rows = Vec::new();
        let id = Key::Paired("paused-session-test".into(), 0);
        slot.apply(&id, &mut Groups::new(), &mut rows, revision, None);
        slot.apply(&id, &mut Groups::new(), &mut rows, revision, None);
        assert_eq!(rows.len(), 2);
        let mut repeated = rows[1].reception.clone().unwrap();
        assert!(repeated.mark_repeats(rows[0].reception.as_ref().unwrap()));
        slot.last.as_mut().unwrap().0 = Instant::now() - slot.policy.expiry();
        slot.apply(&id, &mut Groups::new(), &mut rows, revision, None);
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn bluetooth_backoff_holds_reconnects_until_urgent_or_disabled() {
        let key = "bt:backoff-session-test";
        let policy = PowerPolicy::default();
        for _ in 0..2 {
            let _scope = traffic::named(key, policy);
            assert!(traffic::io(false));
            traffic::finish(Some(key), traffic::Report::Missing);
        }
        assert!(traffic::backing_off(key));
        assert!(!traffic::backing_off("bt:other-session-test"));
        traffic::priority(key, true, false, policy, None);
        assert!(!traffic::backing_off(key));
        traffic::priority(key, false, false, policy, None);
        {
            let _scope = traffic::named(key, policy);
            assert!(traffic::io(false));
            traffic::finish(Some(key), traffic::Report::Missing);
        }
        assert!(traffic::backing_off(key));
        assert!(!traffic::paused(
            key,
            PowerPolicy {
                backoff_sec: 0,
                ..policy
            }
        ));
        assert!(!traffic::backing_off(key));
        traffic::forget(Some(key));
    }

    #[test]
    fn only_the_first_post_after_a_query_can_end_it() {
        let revision = test_revision();
        let policy = Job::Scanned("armorx".into()).policy().unwrap();
        let key = "bt:passive-before-query";
        let mut feed = Feed::new(revision, &policy, "GATT");
        feed.energy_key = Some(key.into());
        let _scope = traffic::named(key, PowerPolicy::default());
        let publish = |percent| {
            feed.whole(
                Device {
                    percent,
                    ..Default::default()
                },
                "test",
            )
        };
        publish(61);
        assert!(feed.published());
        assert!(!feed.mail.lock().unwrap().answered);
        feed.query(true).unwrap();
        feed.whole(
            Device {
                connected: false,
                ..Default::default()
            },
            "test",
        );
        assert!(feed.mail.lock().unwrap().answered);
        publish(60);
        let log = serde_json::json!(traffic::snapshot(key).unwrap());
        assert_eq!(log["sends"], 1);
        assert_eq!(log["failures"], 0);
        assert!(log["lastSuccessMs"].is_null());
        assert!(
            log["recent"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "status")
        );
        assert!(
            !log["recent"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "success")
        );
        traffic::forget(Some(key));
    }

    #[test]
    fn listening_after_a_bluetooth_query_preserves_passive_notifications() {
        let revision = test_revision();
        let mut slot = Slot::new(Job::Scanned("armorx".into()).policy().unwrap(), revision);
        slot.policy.trend = None;
        let key = "bt:notification-session-test";
        let mut feed = Feed::new(revision, &slot.policy, "GATT");
        feed.energy_key = Some(key.into());
        feed.retry = true;
        let feed = Arc::new(feed);
        slot.feed = Some(feed.clone());
        let _scope = traffic::named(key, PowerPolicy::default());
        feed.query(true).unwrap();
        feed.query(false).unwrap();
        feed.whole(
            Device {
                percent: 51,
                ..Default::default()
            },
            "gamesir",
        );
        slot.ready();
        let first = serde_json::json!(traffic::snapshot(key).unwrap());
        assert_eq!(first["bluetooth"], true);
        assert_eq!(first["sends"], 1);
        assert_eq!(first["retries"], 1);
        assert!(first["lastDurationMs"].is_u64());
        assert!(traffic::paused(
            key,
            PowerPolicy {
                interaction: crate::energy::Interaction::Passive,
                ..Default::default()
            }
        ));
        feed.whole(
            Device {
                percent: 49,
                ..Default::default()
            },
            "gamesir",
        );
        slot.ready();
        let (_, Reading::Whole(d)) = slot.last.as_ref().unwrap() else {
            panic!()
        };
        assert_eq!(d.percent, 49);
        let next = serde_json::json!(traffic::snapshot(key).unwrap());
        assert_eq!(next["sends"], 1);
        assert_eq!(next["lastDurationMs"], first["lastDurationMs"]);
        assert_eq!(next["paused"], true);
    }

    #[test]
    fn partial_aap_updates_cannot_revive_superseded_case_readings() {
        let mut policy = crate::hid::system::source("apple")
            .unwrap()
            .polling
            .unwrap();
        policy.expiry = 360;
        let mut slot = Slot::new(policy, 1);
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let sample = |levels, time, source, step| {
            Observed::new(Parts::buds(levels).unwrap(), at(time), source, Some(step))
        };
        let old = sample([None, None, Level::new(5, false)], 0, "AAP", 1);
        slot.last = Some((at(0), Reading::Split(Box::new(old))));
        assert_eq!(slot.audio_parts(None, at(0)).unwrap().value, old.value);

        let charged = sample([None, None, Level::new(90, true)], 20, "BLE", 10);
        let latest = slot.audio_parts(Some(charged), at(20)).unwrap();
        assert_eq!(latest.value, charged.value);
        let left = sample([Level::new(71, false), None, None], 40, "AAP", 1);
        slot.last = Some((
            at(40),
            Reading::Split(Box::new(left.combine(old, Duration::ZERO))),
        ));
        let both = slot.audio_parts(Some(charged), at(40)).unwrap();
        assert_eq!(
            both.value.levels,
            [Level::new(71, false), None, Level::new(90, true)]
        );
        assert_eq!(both.stamps[2].unwrap().time, at(20));

        // BLE can disappear early if the case closes or the broadcaster rotates.
        // Even after the BLE cache expires, the original AAP case must stay gone.
        for t in [41, 321, 360] {
            assert_eq!(slot.audio_parts(None, at(t)).unwrap().value, left.value);
        }
        assert!(slot.audio_parts(None, at(400)).is_none());
        let fresh = sample([None, None, Level::new(5, false)], 401, "AAP", 1);
        slot.last = Some((at(401), Reading::Split(Box::new(fresh))));
        assert_eq!(slot.audio_parts(None, at(401)).unwrap().value, fresh.value);
    }

    #[test]
    fn shared_expiry_and_newer_charge_flag_apply_in_both_directions() {
        let mut policy = crate::hid::system::source("apple")
            .unwrap()
            .polling
            .unwrap();
        policy.expiry = 30;
        policy.freshness_sec = Some(10);
        let mut slot = Slot::new(policy, 1);
        let at = Instant::now();
        let later = at + Duration::from_secs(2);
        let battery = |level, charge| Parts::single(Level::new(level, charge).unwrap(), false);
        let fine = Observed::new(battery(76, false), at, "AAP", Some(1));
        let coarse = Observed::new(battery(80, true), later, "BLE", Some(10));
        slot.last = Some((at, Reading::Split(Box::new(fine))));
        let merged = slot.audio_parts(Some(coarse), later).unwrap();
        assert_eq!(merged.value, battery(76, true));
        assert!(slot.audio_parts(None, later).is_none());
        assert_eq!(
            slot.audio_parts(Some(coarse), later).unwrap().value,
            merged.value
        );
        let after_hold = at + Duration::from_secs(11);
        assert_eq!(
            slot.audio_parts(Some(coarse), after_hold).unwrap().value,
            coarse.value
        );
        let next = after_hold + Duration::from_secs(1);
        let newer = Observed::new(battery(75, false), next, "AAP", Some(1));
        slot.last = Some((next, Reading::Split(Box::new(newer))));
        assert_eq!(
            slot.audio_parts(Some(coarse), next).unwrap().value,
            newer.value
        );
        slot.last = None;
        assert!(slot.audio_parts(Some(coarse), next).is_none());
        let mut empty = Slot::new(slot.policy.clone(), 1);
        assert!(
            empty
                .audio_parts(Some(coarse), later + Duration::from_secs(30))
                .is_none()
        );
    }

    #[test]
    fn endpoint_mailbox_retains_only_latest_parts_and_discards_cancelled_reads() {
        let rev = test_revision();
        let mut slot = Slot::new(Job::Scanned("armorx".into()).policy().unwrap(), rev);
        slot.policy.trend = None;
        let feed = Arc::new(Feed::new(rev, &slot.policy, "GATT"));
        slot.feed = Some(feed.clone());
        feed.split(Parts::buds([Level::new(10, true), None, None]).unwrap());
        feed.split(Parts::buds([None, Level::new(50, false), None]).unwrap());
        slot.ready();
        let Some((t, Reading::Split(data))) = &slot.last else {
            panic!()
        };
        assert_eq!(
            data.value.levels,
            [Level::new(10, true), Level::new(50, false), None]
        );
        let previous = *t;
        slot.ready();
        assert_eq!(slot.last.as_ref().unwrap().0, previous);
        feed.split(Parts::buds([Level::new(11, true), None, None]).unwrap());
        feed.cancelled.store(true, Ordering::Release);
        slot.ready();
        assert!(slot.last.is_none());
    }
    #[test]
    fn late_results_do_not_cross_library_revisions() {
        let mut slot = Slot::new(Job::Scanned("armorx".into()).policy().unwrap(), 12);
        slot.last = Some((Instant::now(), Reading::Whole(Box::default())));
        let mut devices = Vec::new();
        let mut groups = Groups::new();
        let key = Key::Scanned("armorx".into());
        slot.apply(&key, &mut groups, &mut devices, 13, None);
        assert!(devices.is_empty());
        slot.apply(&key, &mut groups, &mut devices, 12, None);
        assert_eq!(devices.len(), 1);
    }
    #[test]
    fn session_rate_limit() {
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 255].map(|n| crate::hid::system::source("galaxy")
                .unwrap()
                .polling
                .unwrap()
                .gap(n)
                .as_secs()),
            [300, 300, 600, 1200, 1800, 1800, 1800]
        );
    }
    #[test]
    fn trend_window_cannot_cross_expiry_invalid_readings_or_source_changes() {
        let revision = test_revision();
        for boundary in 0..4 {
            let mut slot = Slot::new(Job::Scanned("armorx".into()).policy().unwrap(), revision);
            let feed = Arc::new(Feed::new(revision, &slot.policy, "GATT"));
            slot.feed = Some(feed.clone());
            let publish = |slot: &mut Slot, pct, rule| {
                feed.whole(
                    Device {
                        percent: pct,
                        ..Default::default()
                    },
                    rule,
                );
                slot.ready();
            };
            for _ in 0..5 {
                publish(&mut slot, 21, "one");
            }
            match boundary {
                0 => slot.last.as_mut().unwrap().0 = Instant::now() - slot.policy.expiry(),
                1 => publish(&mut slot, -1, "one"),
                2 => publish(&mut slot, 255, "one"),
                _ => (),
            }
            publish(&mut slot, 86, if boundary == 3 { "other" } else { "one" });
            let Some((_, Reading::Whole(d))) = &slot.last else {
                panic!()
            };
            assert_eq!((d.percent, d.charging), (86, false), "boundary {boundary}");
            assert_eq!(slot.trend.raw.len(), 1);
        }
    }
    #[test]
    fn explicit_charge_and_low_status_are_not_replaced_by_trend_inference() {
        let revision = test_revision();
        let mut slot = Slot::new(Job::Scanned("armorx".into()).policy().unwrap(), revision);
        let feed = Arc::new(Feed::new(revision, &slot.policy, "GATT"));
        slot.feed = Some(feed.clone());
        for i in 0..6 {
            feed.whole(
                Device {
                    percent: 41,
                    charging: i == 5,
                    ..Default::default()
                },
                "one",
            );
            slot.ready();
        }
        let Some((_, Reading::Whole(d))) = &slot.last else {
            panic!()
        };
        assert!(d.charging);
        feed.whole(
            Device {
                percent: 3,
                low_signal: true,
                ..Default::default()
            },
            "one",
        );
        slot.ready();
        let Some((_, Reading::Whole(d))) = &slot.last else {
            panic!()
        };
        assert_eq!((d.percent, d.charging), (3, false));
    }
    #[test]
    fn controller_trend_requires_a_rise_across_four_medians() {
        let mut t = Trend::default();
        assert_eq!(t.update(30), (30, false));
        assert_eq!(t.update(31), (31, false));
        assert_eq!(t.update(95), (31, false));
        assert_eq!(t.update(32), (32, true));
        assert_eq!(t.update(33), (32, false));
        for _ in 0..6 {
            t.update(99);
        }
        assert_eq!(t.update(100), (99, false));
    }
}
