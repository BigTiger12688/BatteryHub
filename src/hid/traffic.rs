//! Admission and accounting for background HID transactions. An active route
//! can reserve before opening its handle. Only transfers count as I/O.
//! Interrupt input remains passive. No report contents or names are retained.
use super::{DeviceInfo, custom, identity};
mod directory;
mod rest;
mod watch;
pub(crate) use rest::{
    cancel_rest, configure_rest, idle_guarded, rested, take_input_wakes, take_session_wakes,
};
pub use watch::prepare_startup;
pub(crate) use watch::{Checkpoint, checkpoint, forget_hints, restore_hint, take_due_reads};
mod stages;
use crate::{
    energy::{Interaction, PowerPolicy},
    idle::GamePerformance,
    monitor::Settings,
};
pub(super) use directory::{Directory, directory};
use serde::{Deserialize, Serialize};
pub(super) use stages::{
    Stage, stage, stage_command, stage_extra, stage_gap, stage_reply, stage_rollback,
    unmatched_frame,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

type Product = (u16, u16);
type Map<T> = BTreeMap<String, T>;
const LIMIT: usize = 512;
const MIN_SLOW: Duration = Duration::from_millis(500);
const TIMELINE: usize = 12;
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Success,
    Status,
    Pending,
    Timeout,
    Backoff,
    Busy,
    Pause,
    Defer,
    Passive,
    Failed,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    at: i64,
    kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
}

#[derive(Default)]
struct Stats {
    rest: rest::Rest,
    watch: watch::Watch,
    stages: stages::Totals,
    cadence_samples: super::session::Stability<super::scheduled::Levels>,
    sample_revision: (u64, u64),
    policy: PowerPolicy,
    last: Option<Duration>,
    last_success: Option<Duration>,
    samples: [Duration; 9],
    successes: usize,
    timeouts: u64,
    pending: u64,
    events: std::collections::VecDeque<Record>,
    sends: u64,
    retries: u64,
    late_replies: u64,
    suppressed_retries: u64,
    retried_reads: u64,
    recovered_reads: u64,
    long_reads: u64,
    deferred: u64,
    conflicts: u64,
    slow: u64,
    failures: u64,
    cadence: Option<Duration>,
    bad: u32,
    until: Option<Instant>,
    last_attempt: Option<Instant>,
    // One successful targeted read may overlap the next ordinary inventory.
    // The route includes the physical collection and slot, not just its PID.
    targeted_gauge: Option<(String, super::discovery::ReadStamp, u64)>,
    // Only schedule, never route, on this evidence. Two independent slow
    // rounds are required and a faster round clears it immediately.
    slow_source: Option<(Product, (u64, u64))>,
    slow_run: u8,
    urgent: bool,
    // Only the optional HID stream can use this allowance. A charging
    // device retains priority for inventory, retries and other transports.
    steady_charge: Option<Duration>,
    game: Option<GamePerformance>,
    recent: bool,
    skipped: bool,
    observed: bool,
    bluetooth: bool,
}
impl Stats {
    fn covers_inventory(&mut self, batch: &Batch, now: Instant, adaptive: bool) -> bool {
        // The wake timer and regular inventory run on separate deadlines.
        // Allow a little scheduling skew, bounded to 5% of the device's
        // actual interval and never more than three seconds.
        let mut overlap = self.cadence.map_or(Duration::from_secs(1), |period| {
            (period / 20).min(Duration::from_secs(3))
        });
        let deadline = self
            .watch
            .next_due(batch, self.cadence.filter(|_| adaptive));
        if deadline.is_some_and(|next| next <= now) {
            return false;
        }
        if let Some(next) = deadline
            && let Some(last) = self.last_attempt
        {
            overlap = next.saturating_duration_since(last);
        }
        if self.skipped
            || overlap.is_zero()
            || self.urgent
            || self.game.is_some()
            || batch.remote
            || batch.supplement
            || batch.directory.is_some()
            || self
                .last_attempt
                .is_none_or(|last| now.saturating_duration_since(last) > overlap)
        {
            return false;
        }
        let Some((route, stamp, session)) = &self.targeted_gauge else {
            return false;
        };
        if route != &batch.route || *session != batch.session || !stamp.current() {
            return false;
        }
        self.targeted_gauge = None;
        self.watch.due = deadline.filter(|&at| at > now);
        true
    }

    fn defer_ms(&self, mode: Interaction, policy: PowerPolicy) -> u32 {
        match mode {
            Interaction::Passive => 0,
            Interaction::Gentle => policy.max_deferral_ms,
            Interaction::Normal => self
                .game
                .map_or(0, GamePerformance::defer_ms)
                .min(policy.max_deferral_ms),
        }
    }
    fn can_delay(&self, now: Instant, manual: Option<Instant>) -> bool {
        !self.urgent && !manual_active(now, manual)
    }
    fn record(&mut self, kind: Kind, duration: Option<Duration>) {
        if self.events.len() == TIMELINE {
            self.events.pop_front();
        }
        self.events.push_back(Record {
            at: chrono::Utc::now().timestamp(),
            kind,
            duration_ms: duration.map(|v| v.as_millis() as u64),
        });
    }
    fn record_route(&mut self, pair: Product, elapsed: Duration, revision: (u64, u64)) {
        let source = (pair, revision);
        if self.slow_source != Some(source) {
            self.slow_source = Some(source);
            self.slow_run = 0;
        }
        self.slow_run = if elapsed >= Duration::from_secs(1) {
            self.slow_run.saturating_add(1)
        } else {
            0
        };
    }
    fn complete(&mut self, elapsed: Duration, outcome: Kind, now: Instant) {
        // Timing is diagnostic only. A slow valid report is still a success.
        // Compare against this logical route's median, not another interface.
        self.record(outcome, Some(elapsed));
        self.long_reads += u64::from(elapsed >= Duration::from_secs(1));
        let success = matches!(outcome, Kind::Success | Kind::Pending | Kind::Status);
        if matches!(outcome, Kind::Pending) {
            self.pending += 1;
        } else if matches!(outcome, Kind::Success) {
            let mut samples = self.samples;
            let n = self.successes.min(samples.len());
            if n >= 3 {
                samples[..n].sort_unstable();
                self.slow += u64::from(elapsed > MIN_SLOW.max(samples[n / 2].saturating_mul(2)));
            }
            self.samples[self.successes % samples.len()] = elapsed;
            self.successes = self.successes.wrapping_add(1);
            self.last_success = Some(elapsed);
        }
        self.last_attempt = Some(now);
        self.last = Some(elapsed);
        self.failures += u64::from(!success);
        self.bad = if success {
            0
        } else {
            self.bad.saturating_add(1)
        };
        // One delay is not a pattern. Never shift the timer on a skip.
        self.until = if self.bad >= 2 && self.policy.backoff_sec != 0 {
            let seconds = (1u32 << (self.bad - 2).min(7)).min(self.policy.backoff_sec);
            Some(now + Duration::from_secs(seconds.into()))
        } else {
            None
        };
    }
    // A skipped pass cannot move the next regular poll beyond the cap.
    // Unknown or sparse schedules keep their normal inventory pass.
    fn can_skip(&self, now: Instant) -> bool {
        !self.waiting(now).is_zero()
            && self
                .cadence
                .zip(self.last_attempt)
                .is_some_and(|(gap, last)| {
                    now.saturating_duration_since(last) + gap
                        <= Duration::from_secs(self.policy.backoff_sec.into())
                })
    }
    fn waiting(&self, now: Instant) -> Duration {
        self.until
            .map_or(Duration::ZERO, |t| t.saturating_duration_since(now))
            .min(Duration::from_secs(self.policy.backoff_sec.into()))
    }
}
#[derive(Default)]
struct State {
    stats: Map<Stats>,
    hints: Map<Checkpoint>,
    startup: Map<watch::Startup>,
    prefs: Map<Interaction>,
    routes: Map<String>,
    directories: Map<directory::Members>,
    // A product-wide exclusion is conservative for two identical receivers.
    // Only the lease is shared. Policy, failure counters and device identity
    // always belong to an endpoint/slot or the final logical key.
    in_flight: BTreeSet<(bool, Product)>,
    manual: Option<Instant>,
    adaptive: Option<u64>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}
fn effective(rule: Interaction, pref: Interaction) -> Interaction {
    match (rule, pref) {
        (Interaction::Passive, _) | (_, Interaction::Passive) => Interaction::Passive,
        (Interaction::Gentle, _) | (_, Interaction::Gentle) => Interaction::Gentle,
        _ => Interaction::Normal,
    }
}
pub(crate) fn has_preference(key: &str) -> bool {
    state().prefs.contains_key(key)
}
pub fn configure(s: &Settings) {
    let mut st = state();
    let changed = st.adaptive != Some(s.interval);
    st.startup.retain(|key, v| v.reconfigure(key, s, changed));
    st.adaptive = s.adaptive_poll.then_some(s.interval);
    // Saving an unrelated preference (for example a theme) must not
    // discard a pending wake. Mode changes still take effect immediately.
    let old = std::mem::take(&mut st.prefs);
    for (key, p) in &s.devices {
        if p.query_mode != Interaction::Normal {
            st.prefs.insert(key.clone(), p.query_mode);
            for route in p.query_routes.iter().take(16) {
                if st.routes.len() < LIMIT * 8 {
                    st.routes.insert(route.clone(), key.clone());
                }
            }
        }
    }
    let State { stats, prefs, .. } = &mut *st;
    for (key, m) in stats {
        if changed || !s.adaptive_poll || old.get(key) != prefs.get(key) {
            m.watch.due = None;
            m.rest.cancel();
        }
    }
}
pub fn routes(key: &str) -> Vec<String> {
    let st = state();
    st.routes
        .iter()
        .filter(|(_, k)| k.as_str() == key)
        .take(16)
        .map(|(r, _)| r.clone())
        .collect()
}
pub(crate) fn cadence(key: &str, d: Duration) {
    if let Some(m) = state().meter(key) {
        m.cadence = Some(d);
    }
}
fn manual_active(now: Instant, last: Option<Instant>) -> bool {
    last.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(2))
}
pub(crate) fn manual_pending(now: Instant) -> bool {
    manual_active(now, state().manual)
}
pub fn manual_refresh() {
    state().manual = Some(Instant::now());
}
pub(super) const STABLE_LIMIT: Duration = Duration::from_secs(15);
// A listener keeps consuming input while the inventory clock is running.
// Its *extra* writes can yield to that clock. Keep a bounded watchdog even
// when the user has selected a very long interval (reported as u16 ms).
const STREAM_WATCHDOG: Duration = Duration::from_secs(60);
/// User, warning, charging and confirmation priorities supersede a stable run.
pub(super) fn adaptive_limit(key: &str, policy: PowerPolicy) -> Option<Duration> {
    state().limit(key, policy, Instant::now(), STABLE_LIMIT.as_secs())
}
impl State {
    fn timing(&self, key: &str, policy: PowerPolicy, now: Instant) -> Option<(Duration, Duration)> {
        let normal = self
            .adaptive_interval(key, policy, now)?
            .min(STREAM_WATCHDOG);
        let game = self
            .stats
            .get(key)
            .and_then(|m| m.game)
            .map_or(0, GamePerformance::query_seconds);
        Some((normal, Duration::from_secs(game)))
    }

    fn stream_timing(
        &self,
        key: &str,
        policy: PowerPolicy,
        now: Instant,
        reading: super::Reading,
    ) -> Option<(Duration, Duration)> {
        if reading.low {
            return None;
        }
        if !reading.charging {
            return self.timing(key, policy, now);
        }
        // The listener can receive a new charge bit before the next budget
        // tick. Require positive evidence even if priority is still unset.
        let allowance = self.stats.get(key)?.steady_charge?;
        let period = self.configured_interval(policy, now)?;
        Some((period.min(allowance).min(STREAM_WATCHDOG), Duration::ZERO))
    }

    fn limit(
        &self,
        key: &str,
        policy: PowerPolicy,
        now: Instant,
        ceiling: u64,
    ) -> Option<Duration> {
        let interval = self.adaptive_interval(key, policy, now)?;
        Some(interval.min(Duration::from_secs(
            ceiling.min(policy.idle_interval_sec.into()),
        )))
    }

    fn configured_interval(&self, policy: PowerPolicy, now: Instant) -> Option<Duration> {
        if policy.mode != crate::energy::Mode::Adaptive || manual_active(now, self.manual) {
            return None;
        }
        self.adaptive.map(Duration::from_secs)
    }

    fn adaptive_interval(&self, key: &str, policy: PowerPolicy, now: Instant) -> Option<Duration> {
        // A fresh attachment or a statistics reset can leave no meter yet.
        if self.stats.get(key).is_some_and(|m| m.urgent) {
            return None;
        }
        self.configured_interval(policy, now)
    }
}
pub(super) fn offline_limit(key: &str, policy: PowerPolicy) -> Option<Duration> {
    state().limit(key, policy, Instant::now(), 30)
}
pub(super) fn stream_timing(
    key: &str,
    policy: PowerPolicy,
    reading: super::Reading,
) -> Option<(Duration, Duration)> {
    state().stream_timing(key, policy, Instant::now(), reading)
}
#[cfg(test)]
pub(crate) fn priority(
    key: &str,
    urgent: bool,
    recent: bool,
    policy: PowerPolicy,
    game: Option<GamePerformance>,
) {
    priority_with_charge(key, urgent, recent, policy, game, None);
}
pub(crate) fn priority_with_charge(
    key: &str,
    urgent: bool,
    recent: bool,
    policy: PowerPolicy,
    game: Option<GamePerformance>,
    steady: Option<Duration>,
) {
    if let Some(m) = state().stats.get_mut(key) {
        m.urgent = urgent;
        m.steady_charge = steady;
        m.game = game;
        m.recent = recent;
        m.policy = policy;
        if urgent || policy.backoff_sec == 0 {
            m.until = None
        }
    }
}
pub(crate) fn clear_stats(key: Option<&str>) {
    let mut st = state();
    st.stats.retain(|k, _| key.is_some_and(|v| k != v));
}
fn revision() -> (u64, u64) {
    (super::discovery::generation(), custom::native::revision())
}
pub(super) fn observe_profile(key: &str, sample: Option<&crate::Device>) {
    let mut st = state();
    let Some(m) = st.meter(key) else { return };
    let revision = revision();
    if m.sample_revision != revision {
        m.cadence_samples = Default::default();
        m.sample_revision = revision;
    }
    if let Some(d) = sample.filter(|d| !d.replayed && (d.live() || !d.batteries.is_empty())) {
        let stats = super::scheduled::levels(d);
        let urgent = super::scheduled::urgent(&stats);
        m.cadence_samples.observe(stats, urgent);
    } else {
        m.cadence_samples = Default::default();
    }
}
pub(super) fn profile_gap(key: &str, base: Duration, policy: PowerPolicy) -> Duration {
    let st = state();
    let Some(m) = st
        .stats
        .get(key)
        .filter(|m| m.sample_revision == revision())
    else {
        return base;
    };
    // Custom readers have their own clock. Allow only stable, active
    // exchanges to relax their ceiling. Wake restores the original cadence
    // at the next scheduler tick, without forcing a full refresh.
    let ceiling =
        if policy.prefer_activity && !m.recent && m.game.is_none() && m.rest.quiet_custom() {
            30
        } else {
            STABLE_LIMIT.as_secs()
        };
    m.cadence_samples
        .gap(base, st.limit(key, policy, Instant::now(), ceiling))
}
pub(crate) fn forget(key: Option<&str>) {
    let mut st = state();
    if key.is_none() {
        st.directories.clear();
    }
    st.stats.retain(|k, _| key.is_some_and(|v| k != v));
    st.routes.retain(|_, k| key.is_some_and(|v| k != v));
}
/// An explicit allowlist is also used for the disk checkpoint consumed by MCP.
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Diagnostic {
    #[serde(skip_serializing_if = "Option::is_none")]
    idle_stats: Option<watch::Counters>,
    #[serde(skip_serializing_if = "stages::Totals::is_empty")]
    stages: stages::Totals,
    bluetooth: bool,
    interaction: Interaction,
    paused: bool,
    last_duration_ms: Option<u64>,
    sends: u64,
    retries: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    late_replies: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suppressed_retries: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retried_reads: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recovered_reads: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    long_reads: Option<u64>,
    deferred: u64,
    conflicts: u64,
    slow: u64,
    failures: u64,
    backoff_ms: u64,
    last_success_ms: Option<u64>,
    timeouts: u64,
    pending: u64,
    recent: Vec<Record>,
}
pub(crate) fn snapshot(key: &str) -> Option<Diagnostic> {
    let st = state();
    let m = st.stats.get(key)?;
    if !m.observed {
        return None;
    }
    let mode = effective(
        m.policy.interaction,
        st.prefs.get(key).copied().unwrap_or_default(),
    );
    Some(Diagnostic {
        idle_stats: m.watch.counters.snapshot(
            m.rest.event_wait(revision()) || st.startup.get(key).is_some_and(|s| s.waiting()),
        ),
        stages: m.stages.clone(),
        bluetooth: m.bluetooth,
        interaction: m.policy.interaction,
        paused: mode == Interaction::Passive,
        last_duration_ms: m.last.map(|v| v.as_millis() as u64),
        sends: m.sends,
        retries: m.retries,
        late_replies: Some(m.late_replies),
        suppressed_retries: Some(m.suppressed_retries),
        retried_reads: Some(m.retried_reads),
        recovered_reads: Some(m.recovered_reads),
        long_reads: Some(m.long_reads),
        deferred: m.deferred,
        conflicts: m.conflicts,
        slow: m.slow,
        failures: m.failures,
        last_success_ms: m.last_success.map(|v| v.as_millis() as u64),
        timeouts: m.timeouts,
        pending: m.pending,
        recent: m.events.iter().rev().cloned().collect(),
        backoff_ms: m.waiting(Instant::now()).as_millis() as u64,
    })
}
pub(crate) fn skipped(key: &str) -> bool {
    state()
        .stats
        .get_mut(key)
        .is_some_and(|m| std::mem::take(&mut m.skipped))
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Admission {
    Ready,
    NotDue,
    Hold,
    Busy,
    Pause,
}
struct Batch {
    reason: watch::Reason,
    stages: stages::Recorder,
    pair: Product,
    remote: bool,
    supplement: bool,
    route: String,
    endpoint: Option<(String, u8)>,
    directory: Option<Directory>,
    key: Option<String>,
    policy: PowerPolicy,
    started: Option<Instant>,
    session: u64,
    targeted_at: Option<super::discovery::ReadStamp>,
    transferred: bool,
    retry_pending: bool,
    decision: Option<Admission>,
    retries: u64,
    late_replies: u64,
    suppressed_retries: u64,
    sends: u64,
    done: bool,
    timeouts: u64,
}
impl Batch {
    fn new(pair: Product, route: String, key: Option<&str>, policy: PowerPolicy) -> Self {
        let key = key
            .map(str::to_owned)
            .or_else(|| state().routes.get(&route).cloned());
        Self {
            stages: stages::Recorder::default(),
            reason: watch::Reason::Timer,
            pair,
            remote: false,
            supplement: false,
            route,
            endpoint: None,
            directory: None,
            key,
            policy,
            started: None,
            session: crate::screen::epoch(),
            targeted_at: (!refresh_inventory()).then(super::discovery::ReadStamp::capture),
            transferred: false,
            retry_pending: false,
            decision: None,
            retries: 0,
            late_replies: 0,
            suppressed_retries: 0,
            sends: 0,
            done: false,
            timeouts: 0,
        }
    }
    fn enter(&mut self, st: &mut State, now: Instant) -> (Admission, u32) {
        if let Some(directory) = &self.directory
            && let Some(decision) = directory.blocked(st, self.pair, self.policy)
        {
            return (decision, 0);
        }
        let k = self.key.as_deref().unwrap_or("");
        let pref = st.prefs.get(k).copied().unwrap_or_default();
        let mode = effective(self.policy.interaction, pref);
        if !self.remote && !self.supplement && !due(self.pair, k) {
            return (Admission::NotDue, 0);
        }
        if mode == Interaction::Passive {
            return (Admission::Pause, 0);
        }
        self.reason = self.read_reason(st, now);
        if !self.remote
            && !self.supplement
            && !st.startup.is_empty()
            && watch::hold_startup(st, self, now)
        {
            return (Admission::Hold, 0);
        }
        let mut wait = 0;
        if let Some(m) = st.stats.get_mut(k) {
            // The idle wait needs to arm its wake and retire the old
            // reading even if a recent targeted read also covers the timer.
            if !self.remote
                && self.directory.is_none()
                && m.idle_hold(
                    self.pair,
                    k,
                    self.policy,
                    now,
                    st.manual,
                    st.adaptive,
                    self.supplement,
                )
            {
                if !self.supplement {
                    m.watch.due = None;
                    m.targeted_gauge = None;
                }
                m.watch.counters.idle_holds += 1;
                return (Admission::Hold, 0);
            }
            if m.targeted_gauge.is_some()
                && !manual_active(now, st.manual)
                && INVENTORY.with_borrow_mut(|pass| {
                    if pass.live.get(k) == Some(&self.pair)
                        && m.covers_inventory(self, now, st.adaptive.is_some())
                    {
                        pass.covered.insert(k.to_owned());
                        m.watch.counters.covered_polls += 1;
                        return true;
                    }
                    false
                })
            {
                return (Admission::NotDue, 0);
            }
            m.policy = self.policy;
            if m.can_delay(now, st.manual) {
                if (self.remote || self.supplement) && !m.waiting(now).is_zero() || m.can_skip(now)
                {
                    return (Admission::Hold, 0);
                }
                if !self.remote && !self.supplement && m.recent {
                    wait = m.defer_ms(mode, self.policy);
                }
            }
        }
        if !manual_active(now, st.manual)
            && !st.stats.get(k).is_some_and(|m| m.urgent)
            && crate::screen::defer(k, (!self.remote).then_some(self.pair))
        {
            return (Admission::Hold, 0);
        }
        if !st.in_flight.insert((self.remote, self.pair)) {
            return (Admission::Busy, 0);
        }
        (Admission::Ready, wait)
    }
    // A lease can precede a slow open or an input-aware wait. Respect a
    // pause selected during that gap. Once an exchange has started, allow
    // its reply and protocol cleanup to finish as one transaction.
    fn cancelled_before_io(&mut self, waited: bool) -> bool {
        if !inventory_live() && !self.allow_completion() {
            return true;
        }
        if self.transferred || (self.key.is_none() && self.directory.is_none()) {
            return false;
        }
        let cancelled = self.recheck(&mut state(), waited);
        if cancelled && let Some(key) = self.key.as_deref() {
            crate::energy::observe(key, crate::energy::Event::Skipped);
        }
        cancelled
    }
    // The consumer has already returned. A reply or mandatory cleanup of
    // a started exchange may finish, but a reservation is not a transfer.
    // Give the lease back without treating cancellation as a device failure.
    fn allow_completion(&mut self) -> bool {
        if self.transferred || self.remote || self.supplement {
            return true;
        }
        if self.decision == Some(Admission::Ready) {
            state().in_flight.remove(&(self.remote, self.pair));
        }
        self.decision = Some(Admission::NotDue);
        self.started = None;
        false
    }
    fn recheck(&mut self, st: &mut State, waited: bool) -> bool {
        if let Some(directory) = &self.directory
            && let Some(decision) = directory.blocked(st, self.pair, self.policy)
        {
            st.in_flight.remove(&(self.remote, self.pair));
            self.decision = Some(decision);
            self.started = None;
            return true;
        }
        let Some(key) = self.key.as_deref() else {
            return false;
        };
        if st.prefs.get(key) == Some(&Interaction::Passive) {
            st.in_flight.remove(&(self.remote, self.pair));
            self.decision = Some(Admission::Pause);
            self.started = None;
            if let Some(m) = st.meter(key) {
                m.observed = true;
                m.policy = self.policy;
                m.bluetooth = self.remote;
                m.skipped |= !self.supplement;
                m.record(Kind::Pause, None);
                m.deferred += 1;
            }
            return true;
        }
        if waited && let Some(m) = st.stats.get_mut(key) {
            m.record(Kind::Defer, None);
            m.deferred += 1;
        }
        false
    }
    fn io(&mut self, transfer: Option<bool>) -> bool {
        if !self.current_session() {
            return false;
        }
        let reserved = self.decision == Some(Admission::Ready);
        if self.decision.is_none() {
            let (decision, wait) = self.enter(&mut state(), Instant::now());
            self.decision = Some(decision);
            if decision == Admission::NotDue {
                return false;
            }
            if decision != Admission::Ready {
                if let Some(key) = self.key.as_deref() {
                    {
                        let mut st = state();
                        if let Some(m) = st.meter(key) {
                            m.policy = self.policy;
                            m.observed = true;
                            m.bluetooth = self.remote;
                            if !self.supplement {
                                m.skipped = true;
                            }
                            m.record(
                                match decision {
                                    Admission::Pause => Kind::Pause,
                                    Admission::Busy => Kind::Busy,
                                    Admission::Hold => Kind::Backoff,
                                    Admission::Ready | Admission::NotDue => unreachable!(),
                                },
                                None,
                            );
                            m.conflicts += u64::from(decision == Admission::Busy);
                            m.deferred += 1;
                        }
                    }
                    crate::energy::observe(key, crate::energy::Event::Skipped);
                }
                return false;
            }
            if wait > 0
                && let Some(k) = self.key.as_ref()
            {
                let waited = wait_for_input(self.pair, wait, k);
                if self.cancelled_before_io(waited) {
                    return false;
                }
            }
            self.started = Some(Instant::now());
        }
        if self.decision != Some(Admission::Ready) {
            return false;
        }
        if let Some(write) = transfer {
            if reserved && self.cancelled_before_io(false) {
                return false;
            }
            if !self.current_session() {
                return false;
            }
            if !self.transferred {
                crate::screen::begin(self.key.as_deref().unwrap_or(""));
            }
            self.transferred = true;
            self.retries += u64::from(std::mem::take(&mut self.retry_pending));
            self.sends += u64::from(write);
        }
        true
    }
    fn account_io(&self, m: &mut Stats) {
        self.stages.account(&mut m.stages);
        if self.sends > 0 && !self.remote {
            m.watch.counters.read(self.reason);
        }
        m.sends += self.sends;
        m.retries += self.retries;
        m.late_replies += self.late_replies;
        m.suppressed_retries += self.suppressed_retries;
        m.timeouts += self.timeouts;
    }
    fn current_session(&mut self) -> bool {
        if !crate::screen::paused() && self.session == crate::screen::epoch() {
            return true;
        }
        if self.decision == Some(Admission::Ready) {
            let mut st = state();
            st.in_flight.remove(&(self.remote, self.pair));
            if !self.done
                && let Some(m) = self.key.as_deref().and_then(|key| st.meter(key))
            {
                self.account_io(m);
                m.deferred += 1;
                m.record(Kind::Pause, None);
            }
        }
        self.decision = Some(Admission::Pause);
        self.started = None;
        false
    }
    fn cancel_supplement(&mut self, st: &mut State) {
        if !self.supplement || self.started.is_none() || self.done {
            return;
        }
        // Keep real send counts. A discontinued stream supplies no timing,
        // success or failure evidence for the next normal reading.
        self.done = true;
        if let Some(m) = self.key.as_deref().and_then(|key| st.meter(key)) {
            m.observed = true;
            m.policy = self.policy;
            self.account_io(m);
            m.deferred += 1;
            m.record(Kind::Defer, None);
        }
    }
    fn finish(&mut self, key: Option<&str>, report: Report) {
        if !self.current_session() {
            return;
        }
        let Some(start) = self.started else { return };
        if self.done {
            return;
        }
        let Some(k) = self
            .key
            .as_deref()
            .filter(|_| self.route.is_empty())
            .or(key)
            .or(self.key.as_deref())
            .filter(|k| !k.is_empty())
        else {
            return;
        };
        self.done = true;
        if self.transferred && matches!(report, Report::Gauge | Report::Status) {
            crate::screen::completed(k, start.elapsed().as_millis());
        }
        let mut st = state();
        if !self.route.is_empty() && st.routes.len() < LIMIT * 8 {
            st.routes.insert(self.route.clone(), k.to_owned());
        }
        if let Some(m) = st.meter(k) {
            m.observed = true;
            m.bluetooth = self.remote;
            m.policy = self.policy;
            self.account_io(m);
            if !self.supplement {
                m.skipped = false;
            }
            if self.retries > 0 {
                m.retried_reads += 1;
                m.recovered_reads += u64::from(report == Report::Gauge);
            }
            let outcome = match report {
                Report::Gauge => Kind::Success,
                Report::Status => Kind::Status,
                Report::Pending => Kind::Pending,
                Report::Missing if self.timeouts > 0 => Kind::Timeout,
                Report::Missing => Kind::Failed,
            };
            let elapsed = start.elapsed();
            // A late result cannot establish coverage for a reattached unit
            // or a new rule, even if Windows reused the collection path.
            m.targeted_gauge = self
                .targeted_at
                .filter(|stamp| {
                    report == Report::Gauge
                        && !self.remote
                        && !self.supplement
                        && self.transferred
                        && self.directory.is_none()
                        && !self.route.is_empty()
                        && stamp.current()
                })
                .map(|stamp| (self.route.clone(), stamp, self.session));
            if !self.remote && !self.supplement && self.transferred {
                let stamp = revision();
                m.watch.measured(self, report, stamp);
                m.rest.finish(
                    self.pair,
                    stamp,
                    report == Report::Gauge && self.stages.measurement_retried(),
                );
                m.record_route(self.pair, elapsed, stamp);
            }
            m.complete(elapsed, outcome, Instant::now());
        }
    }
}
impl State {
    fn slow_groups(&self, now: Instant, revision: (u64, u64)) -> BTreeSet<Product> {
        let mut later = BTreeSet::new();
        if manual_active(now, self.manual) {
            return later;
        }
        let mut protected = BTreeSet::new();
        for m in self.stats.values() {
            let Some((pair, stamp)) = m.slow_source else {
                continue;
            };
            if stamp != revision {
                continue;
            }
            // Keep every interface of one receiver together. A stale group
            // (e.g. skipped at the previous deadline) regains normal priority.
            let cadence = m.cadence.unwrap_or(Duration::from_secs(60));
            if m.urgent
                || m.game.is_some()
                || m.last_attempt.is_none_or(|last| {
                    now.saturating_duration_since(last)
                        > cadence + (cadence / 2).max(Duration::from_secs(5))
                })
            {
                protected.insert(pair);
            } else if m.slow_run >= 2 {
                later.insert(pair);
            }
        }
        later.retain(|id| !protected.contains(id));
        later
    }
    fn meter(&mut self, k: &str) -> Option<&mut Stats> {
        if k.len() > 1024
            || k.is_empty()
            || (self.stats.len() >= LIMIT && !self.stats.contains_key(k))
        {
            return None;
        }
        Some(self.stats.entry(k.to_owned()).or_default())
    }
}
impl Drop for Batch {
    fn drop(&mut self) {
        if self.started.is_some() {
            self.finish(None, Report::Missing);
        }
        if self.decision == Some(Admission::Ready) {
            state().in_flight.remove(&(self.remote, self.pair));
        }
    }
}
// Inventory polls run on a dedicated worker. Share the deferral budget
// across its devices and leave room for peers before the outer scan timeout.
pub(super) fn inventory(deadline: Instant, reserve: Duration) {
    SCAN_END.set(Some(deadline));
    GAP_BUDGET.set(Some((
        deadline.checked_sub(reserve).unwrap_or_else(Instant::now),
        Duration::from_secs(3),
    )));
}
pub(super) fn inventory_live() -> bool {
    SCAN_END.get().is_none_or(|end| Instant::now() < end)
}
pub(super) fn check_deadline() -> Option<()> {
    inventory_live().then_some(())
}
#[cfg(test)]
pub(super) fn test_expiry(run: impl FnOnce(fn())) {
    let previous = SCAN_END.replace(None);
    run(|| SCAN_END.set(Some(Instant::now())));
    SCAN_END.set(previous);
}
pub(super) fn inventory_wait(requested: Duration) -> Duration {
    SCAN_END.get().map_or(requested, |end| {
        requested.min(end.saturating_duration_since(Instant::now()))
    })
}
// Only for optional follow-ups. Never shorten an enter/leave pair or the
// draining of a request already submitted to the device.
pub(super) fn wait_for_retry(ms: u64) -> Option<()> {
    let delay = inventory_wait(Duration::from_millis(ms));
    if !delay.is_zero() {
        std::thread::sleep(delay);
    }
    check_deadline()
}
pub(super) fn may_transfer() -> bool {
    if crate::screen::paused()
        || CURRENT.with_borrow(|b| {
            b.as_ref()
                .is_some_and(|b| b.session != crate::screen::epoch())
        })
    {
        return false;
    }
    inventory_live() || CURRENT.with_borrow_mut(|b| b.as_mut().is_some_and(Batch::allow_completion))
}
fn available_gap(limit: u32, start: Instant) -> Duration {
    let requested = Duration::from_millis(limit.into());
    GAP_BUDGET.get().map_or(requested, |(deadline, budget)| {
        requested
            .min(budget)
            .min(deadline.saturating_duration_since(start))
    })
}
fn wait_for_input(pair: Product, limit: u32, key: &str) -> bool {
    let start = Instant::now();
    let duration = available_gap(limit, start);
    let mut waited = false;
    while let Some(left) = duration.checked_sub(start.elapsed()) {
        if left.is_zero() || !crate::activity::busy(pair) {
            break;
        }
        {
            let st = state();
            if st.prefs.get(key) == Some(&Interaction::Passive)
                || !st
                    .stats
                    .get(key)
                    .is_some_and(|m| m.can_delay(Instant::now(), st.manual))
            {
                break;
            }
        }
        waited = true;
        std::thread::sleep(left.min(Duration::from_millis(20)));
    }
    if let Some((deadline, budget)) = GAP_BUDGET.get() {
        GAP_BUDGET.set(Some((deadline, budget.saturating_sub(start.elapsed()))));
    }
    waited
}
// Only installed on the synchronous HID inventory thread, never on listeners,
// manual probes or independently scheduled rules. Directory commands have no key.
#[derive(Default)]
pub(crate) struct Focus {
    pub pairs: BTreeSet<Product>,
    pub untouched: BTreeSet<String>,
    pub inventory: bool,
}
pub(crate) fn protect_idle(exempt: std::collections::HashSet<String>) {
    IDLE_EXEMPT.replace(Some(exempt));
}
pub(super) fn focused() -> bool {
    FOCUS.with_borrow(Option::is_some)
}
pub(super) fn refresh_inventory() -> bool {
    FOCUS.with_borrow(|f| f.as_ref().is_none_or(|f| f.inventory))
}
pub(super) fn focus(target: Option<Focus>) {
    FOCUS.replace(target);
}
pub(super) fn order_inventory(targets: &mut [&DeviceInfo]) {
    if targets.len() < 2 || focused() {
        return;
    }
    let later = state().slow_groups(Instant::now(), revision());
    if !later.is_empty() {
        targets.sort_by_key(|d| later.contains(&(d.vendor_id(), d.product_id())));
    }
}
pub(super) fn targeted(pair: Product) -> bool {
    FOCUS.with_borrow(|f| f.as_ref().is_none_or(|f| f.pairs.contains(&pair)))
}
pub(super) fn due(pair: Product, key: &str) -> bool {
    FOCUS.with_borrow(|f| {
        f.as_ref()
            .is_none_or(|f| f.pairs.contains(&pair) && !f.untouched.contains(key))
    })
}
// Installed only on the short-lived worker for a routine timer. A missing
// endpoint never enters admission and therefore cannot be covered.
#[derive(Default)]
struct Inventory {
    live: Map<Product>,
    covered: BTreeSet<String>,
}
pub(super) fn live_routes(routes: Map<Product>) {
    INVENTORY.with_borrow_mut(|pass| pass.live = routes);
}
pub(super) fn covered_routes() -> BTreeSet<String> {
    INVENTORY.take().covered
}
thread_local! {
    pub(super) static STARTUP_SCAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static INVENTORY: RefCell<Inventory> = RefCell::new(Inventory::default());
    // Set only on the short-lived custom poll worker, never on editor probes.
    pub(super) static IDLE_CUSTOM: std::cell::Cell<Option<Product>> = const { std::cell::Cell::new(None) };
    static IDLE_EXEMPT: RefCell<Option<std::collections::HashSet<String>>> = const { RefCell::new(None) };
    static FOCUS: RefCell<Option<Focus>>=const{RefCell::new(None)};
    static SCAN_END:std::cell::Cell<Option<Instant>>=const{std::cell::Cell::new(None)};
    static GAP_BUDGET:std::cell::Cell<Option<(Instant,Duration)>>=const{std::cell::Cell::new(None)};
    static CURRENT:RefCell<Option<Batch>>=const{RefCell::new(None)};
}
#[must_use]
pub(crate) struct Guard(Option<Batch>, std::marker::PhantomData<std::rc::Rc<()>>);
impl Drop for Guard {
    fn drop(&mut self) {
        drop(CURRENT.replace(self.0.take()))
    }
}
fn scope(batch: Batch) -> Guard {
    Guard(CURRENT.replace(Some(batch)), std::marker::PhantomData)
}
pub(super) fn begin(info: &DeviceInfo, slot: u8, key: Option<&str>, rule: Option<&str>) -> Guard {
    let pair = (info.vendor_id(), info.product_id());
    let endpoint = identity::cache_key(info);
    let route = format!("{}:{slot}", super::opaque(endpoint.as_bytes()));
    let id = rule
        .map(str::to_owned)
        .unwrap_or_else(|| custom::native::binding(pair));
    let policy = custom::policy_for_id(&id).unwrap_or_default();
    let mut batch = Batch::new(pair, route, key, policy);
    batch.endpoint = Some((endpoint, slot));
    scope(batch)
}
pub(super) fn current_endpoint() -> Option<(String, u8)> {
    CURRENT.with_borrow(|batch| batch.as_ref()?.endpoint.clone())
}
pub(super) fn input_activity() -> Option<bool> {
    let pair = CURRENT.with_borrow(|b| b.as_ref().filter(|b| !b.remote).map(|b| b.pair))?;
    crate::activity::recent_activity(pair)
}
/// Skip opening a Bluetooth connection during backoff. Do not advance the
/// deadline: the next eligible scan, urgent read or manual refresh can run.
pub(crate) fn backing_off(key: &str) -> bool {
    let st = state();
    let now = Instant::now();
    st.stats.get(key).is_some_and(|m| {
        m.can_delay(now, st.manual)
            && (!m.waiting(now).is_zero() || crate::screen::defer(key, None))
    })
}
pub(super) fn is_passive(key: &str, policy: PowerPolicy) -> bool {
    effective(
        policy.interaction,
        state().prefs.get(key).copied().unwrap_or_default(),
    ) == Interaction::Passive
}
fn active_sibling<'a>(
    pair: Product,
    st: &State,
    keys: &'a [String],
    policy: PowerPolicy,
) -> Option<&'a str> {
    keys.iter()
        .find(|k| {
            due(pair, k)
                && effective(
                    policy.interaction,
                    st.prefs.get(k.as_str()).copied().unwrap_or_default(),
                ) != Interaction::Passive
        })
        .map(String::as_str)
}
pub(super) fn shared_key(pair: Product, keys: &[String], policy: PowerPolicy) -> Option<&str> {
    let mut st = state();
    if let Some(key) = active_sibling(pair, &st, keys, policy) {
        return Some(key);
    }
    for key in keys.iter().filter(|key| due(pair, key)) {
        if let Some(m) = st.meter(key) {
            m.skipped = true;
            m.observed = true;
            m.policy = policy;
            m.deferred += 1;
        }
    }
    None
}
pub(crate) fn paused(key: &str, policy: PowerPolicy) -> bool {
    let mut st = state();
    let paused = effective(
        policy.interaction,
        st.prefs.get(key).copied().unwrap_or_default(),
    ) == Interaction::Passive;
    if let Some(m) = st.meter(key) {
        m.policy = policy;
        if paused {
            m.observed = true;
            m.bluetooth = true;
        }
    }
    paused
}
pub(crate) fn named(key: &str, policy: PowerPolicy) -> Guard {
    let id = super::opaque(key.as_bytes());
    let n = u32::from_str_radix(&id[..8], 16).unwrap_or_default();
    let mut batch = Batch::new(
        ((n >> 16) as u16, n as u16),
        String::new(),
        Some(key),
        policy,
    );
    batch.remote = true;
    scope(batch)
}
// A listener must never sleep through passive reports. Re-evaluate on
// each read tick until input goes quiet or the configured deadline elapses.
pub(super) fn supplemental_gap(key: &str, policy: PowerPolicy) -> Duration {
    let st = state();
    let mode = effective(
        policy.interaction,
        st.prefs.get(key).copied().unwrap_or_default(),
    );
    st.stats
        .get(key)
        .filter(|m| m.can_delay(Instant::now(), st.manual))
        .map_or(Duration::ZERO, |m| {
            Duration::from_millis(m.defer_ms(mode, policy).into())
        })
}
pub(super) fn supplement(pair: Product, key: &str, policy: PowerPolicy) -> Guard {
    let mut b = Batch::new(pair, String::new(), Some(key), policy);
    b.supplement = true;
    scope(b)
}
pub(super) fn cancel_supplement() {
    CURRENT.with_borrow_mut(|batch| {
        if let Some(b) = batch {
            b.cancel_supplement(&mut state());
        }
    });
}
pub(crate) fn known(pair: Product, key: &str, policy: PowerPolicy) -> Guard {
    scope(Batch::new(pair, String::new(), Some(key), policy))
}
/// Timed flows with an explicit identity can apply user preferences even
/// before the first successful reply on a different collection.
pub(super) fn identify(key: &str) {
    CURRENT.with_borrow_mut(|b| {
        if let Some(x) = b
            && x.decision.is_none()
            && x.key.is_none()
            && !key.is_empty()
        {
            x.key = Some(key.to_owned());
        }
    });
}
/// Acquire the transaction lease without recording a hardware read.
pub(super) fn reserve() -> bool {
    admit(None)
}
pub(crate) fn io(write: bool) -> bool {
    admit(Some(write))
}
fn admit(transfer: Option<bool>) -> bool {
    let write = transfer.unwrap_or(false);
    if !may_transfer() || !super::access::still_allowed() {
        return false;
    }
    CURRENT.with_borrow_mut(|b| {
        b.as_mut().is_none_or(|x| {
            let retry = x.retry_pending;
            if !x.io(transfer) || !super::access::still_allowed() {
                return false;
            }
            if !x.remote && transfer.is_some() {
                super::access::admitted(x.pair, write);
                if write {
                    x.stages
                        .write(retry, || crate::activity::recent_activity(x.pair));
                }
            }
            true
        })
    })
}
pub(crate) fn denied() -> bool {
    crate::screen::paused()
        || CURRENT.with_borrow(|b| {
            b.as_ref().is_some_and(|x| {
                x.session != crate::screen::epoch()
                    || x.decision.is_some_and(|v| v != Admission::Ready)
            })
        })
}
/// The flag protects explicit/urgent reads from speculative adjustments.
/// Resolve it again before retrying in case a user refresh arrived mid-read.
pub(super) fn retry_policy() -> (PowerPolicy, bool) {
    CURRENT.with_borrow(|b| {
        let Some(batch) = b else {
            return (PowerPolicy::default(), true);
        };
        let st = state();
        let meter = batch.key.as_ref().and_then(|key| st.stats.get(key));
        let protected = super::access::probing()
            || manual_active(Instant::now(), st.manual)
            || meter.is_some_and(|m| m.urgent || m.game.is_some())
            || batch.session != crate::screen::epoch();
        (batch.policy, protected)
    })
}
/// An explicit policy on the resolved profile can tune its commands without
/// changing the receiver lease, access mode, or any other slot's schedule.
pub(super) fn child_retry_policy(id: &str) -> (PowerPolicy, bool) {
    let (parent, protected) = retry_policy();
    (custom::policy_for_id(id).unwrap_or(parent), protected)
}
pub(super) fn late_reply() {
    CURRENT.with_borrow_mut(|b| {
        if let Some(x) = b
            && x.started.is_some()
        {
            x.late_replies += 1;
            x.stages.reply(true);
        }
    });
}
pub(super) fn suppressed_retry() {
    CURRENT.with_borrow_mut(|b| {
        if let Some(x) = b
            && x.started.is_some()
        {
            x.suppressed_retries += 1;
            x.stages.suppressed_retry();
        }
    });
}
pub(super) fn timeout() {
    super::access::abnormal();
    CURRENT.with_borrow_mut(|b| {
        if let Some(x) = b
            && x.started.is_some()
        {
            x.timeouts += 1;
            x.stages.timeout();
        }
    });
}
/// A successful transfer can carry only link state or a pending gauge.
/// Keep it out of battery-read latency samples without penalizing the route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Report {
    Gauge,
    Status,
    Pending,
    Missing,
}
impl Report {
    pub(crate) fn device(d: &crate::Device) -> Self {
        if d.no_response {
            Self::Missing
        } else if d.replayed || d.cached_property || d.poll_deferred || d.status_only() {
            Self::Status
        } else if d.live() {
            Self::Gauge
        } else if d.awaiting_level() {
            Self::Pending
        } else {
            Self::Status
        }
    }
}
pub(crate) fn passive(key: &str, bluetooth: bool) {
    if let Some(m) = state().meter(key) {
        if !m.observed {
            m.observed = true;
            m.bluetooth = bluetooth;
        }
        m.watch.counters.passive_reports += 1;
        m.record(Kind::Passive, None);
    }
}
// A decoder can revisit buffered input without touching the device. Count
// one retry only when the attempt actually reached a monitored HID call.
// Nested framing retries and multi-command handshakes must not count twice.
pub(super) fn attempt<T>(repeated: bool, call: impl FnOnce() -> T) -> T {
    if !repeated {
        return call();
    }
    struct Pending(bool);
    impl Drop for Pending {
        fn drop(&mut self) {
            CURRENT.with_borrow_mut(|b| {
                if let Some(x) = b {
                    // Restore an outer retry only if neither scope used it.
                    x.retry_pending &= self.0;
                }
            });
        }
    }
    let _pending = CURRENT.with_borrow_mut(|b| {
        b.as_mut()
            .map(|x| Pending(std::mem::replace(&mut x.retry_pending, true)))
    });
    call()
}
pub(crate) fn retry() {
    CURRENT.with_borrow_mut(|b| {
        if let Some(x) = b
            && x.started.is_some()
        {
            x.retries += 1;
        }
    })
}
pub(crate) fn finish_device(key: Option<&str>, reply: Option<&crate::Device>) {
    finish(key, reply.map_or(Report::Missing, Report::device))
}
pub(crate) fn finish(key: Option<&str>, report: Report) {
    CURRENT.with_borrow_mut(|b| {
        if let Some(x) = b {
            x.finish(key, report)
        }
    })
}

// Only background readers import these methods. A manual send, probe or
// diagnostic capture outside a batch is never throttled or counted.
pub(super) trait MonitorIo {
    fn monitor_write(&self, q: &[u8]) -> hidapi::HidResult<usize>;
    fn monitor_set(&self, q: &[u8]) -> hidapi::HidResult<()>;
    fn monitor_get(&self, b: &mut [u8]) -> hidapi::HidResult<usize>;
}
fn permission(send: bool) -> hidapi::HidResult<()> {
    io(send)
        .then_some(())
        .ok_or(hidapi::HidError::HidApiErrorEmpty)
}
impl MonitorIo for hidapi::HidDevice {
    fn monitor_write(&self, q: &[u8]) -> hidapi::HidResult<usize> {
        permission(true)?;
        self.write(q)
    }
    fn monitor_set(&self, q: &[u8]) -> hidapi::HidResult<()> {
        permission(true)?;
        self.send_feature_report(q)
    }
    fn monitor_get(&self, b: &mut [u8]) -> hidapi::HidResult<usize> {
        permission(false)?;
        self.get_feature_report(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_supplement_counts_only_the_command_already_sent() {
        let mut st = State::default();
        let mut b = Batch::new((10, 52), String::new(), Some("stream"), Default::default());
        b.supplement = true;
        b.started = Some(Instant::now());
        b.sends = 2;
        b.retries = 1;
        b.cancel_supplement(&mut st);
        b.cancel_supplement(&mut st);
        let meter = &st.stats["stream"];
        assert!(b.done);
        assert_eq!((meter.sends, meter.retries, meter.deferred), (2, 1, 1));
        assert_eq!((meter.bad, meter.successes, meter.failures), (0, 0, 0));
        assert!(meter.last_attempt.is_none() && !meter.skipped);
    }

    #[test]
    fn pausing_between_reservation_and_transfer_releases_the_receiver_without_a_failure() {
        for waited in [false, true] {
            let mut st = State::default();
            let pair = (0xEA11, 0xC010);
            let mut pending = Batch::new(pair, String::new(), Some("pending"), Default::default());
            let mut sibling = Batch::new(pair, String::new(), Some("sibling"), Default::default());
            let now = Instant::now();
            let (decision, _) = pending.enter(&mut st, now);
            assert!(matches!(decision, Admission::Ready));
            pending.decision = Some(decision);
            pending.started = Some(now);
            assert!(matches!(sibling.enter(&mut st, now).0, Admission::Busy));
            st.prefs.insert("pending".into(), Interaction::Passive);
            assert!(pending.recheck(&mut st, waited));
            assert!(pending.started.is_none());
            assert!(!pending.io(Some(true)));
            let m = &st.stats["pending"];
            assert!(m.skipped);
            assert_eq!((m.failures, m.sends, m.deferred, m.bad), (0, 0, 1, 0));
            assert!(matches!(sibling.enter(&mut st, now).0, Admission::Ready));
        }
    }

    #[test]
    fn adjacent_timer_reuses_one_targeted_read_only_on_its_original_route() {
        let now = Instant::now();
        let key = "targeted-route-overlap";
        let pair = (0xee10, 0x1111);
        let mut b = Batch::new(pair, "endpoint:1".into(), Some(key), Default::default());
        let mut st = State::default();
        let stamp = super::super::discovery::ReadStamp::capture();
        let entry = (b.route.clone(), stamp, b.session);
        let m = st.meter(key).unwrap();
        m.last_attempt = Some(now);
        m.targeted_gauge = Some(entry.clone());
        // A first scan, manual refresh or event has no timer coverage.
        assert!(matches!(b.enter(&mut st, now).0, Admission::Ready));
        st.in_flight.clear();
        live_routes([(key.into(), pair)].into());
        b.route = "endpoint:2".into();
        assert!(matches!(b.enter(&mut st, now).0, Admission::Ready));
        st.in_flight.clear();
        b.route = entry.0.clone();
        b.session = entry.2.wrapping_add(1);
        assert!(matches!(b.enter(&mut st, now).0, Admission::Ready));
        st.in_flight.clear();
        b.session = entry.2;
        st.manual = Some(now);
        assert!(matches!(b.enter(&mut st, now).0, Admission::Ready));
        st.in_flight.clear();
        st.manual = None;
        st.meter(key).unwrap().urgent = true;
        assert!(matches!(b.enter(&mut st, now).0, Admission::Ready));
        st.in_flight.clear();
        st.meter(key).unwrap().urgent = false;
        assert!(matches!(b.enter(&mut st, now).0, Admission::NotDue));
        assert_eq!(covered_routes(), [key.to_owned()].into());
        assert!(!st.stats[key].skipped && st.in_flight.is_empty());
        live_routes([(key.into(), pair)].into());
        assert!(matches!(b.enter(&mut st, now).0, Admission::Ready));
        st.in_flight.clear();
        st.meter(key).unwrap().targeted_gauge = Some(entry.clone());
        assert!(matches!(
            b.enter(&mut st, now + Duration::from_secs(2)).0,
            Admission::Ready
        ));
        assert!(covered_routes().is_empty());
        st.in_flight.clear();
        for (secs, age_ms, covered) in [
            (60, 2100, true),
            (60, 3001, false),
            (300, 3100, false),
            (5, 251, false),
            (5, 240, true),
        ] {
            let m = st.meter(key).unwrap();
            m.cadence = Some(Duration::from_secs(secs));
            m.targeted_gauge = Some(entry.clone());
            live_routes([(key.into(), pair)].into());
            let decision = b.enter(&mut st, now + Duration::from_millis(age_ms)).0;
            assert_eq!(decision == Admission::NotDue, covered);
            assert_eq!(covered_routes().contains(key), covered);
            st.in_flight.clear();
        }
    }

    #[test]
    fn follow_up_filters_unrelated_routes_before_sending() {
        let mut f = Focus::default();
        f.pairs.insert((10, 20));
        f.untouched.insert("sibling".into());
        focus(Some(f));
        assert!(!refresh_inventory());
        assert!(targeted((10, 20)));
        assert!(!targeted((11, 20)));
        assert!(!targeted((10, 21)));
        let keys = ["sibling".to_owned(), "target".to_owned()];
        assert_eq!(
            shared_key((10, 20), &keys, Default::default()),
            Some("target")
        );
        assert_eq!(shared_key((11, 20), &keys, Default::default()), None);
        assert!(!skipped("sibling"));
        for (p, k, expected) in [
            ((11, 20), "other", false),
            ((10, 20), "sibling", false),
            ((10, 20), "", true),
            ((10, 20), "target", true),
        ] {
            let _scope = known(p, k, PowerPolicy::default());
            assert_eq!(io(true), expected);
            assert_eq!(denied(), !expected);
            finish(None, Report::Gauge);
        }
        focus(Some(Focus {
            pairs: [(10, 20)].into(),
            inventory: true,
            ..Default::default()
        }));
        assert!(focused() && refresh_inventory());
        assert!(targeted((10, 20)));
        assert!(!targeted((11, 20)));
        focus(None);
        assert!(refresh_inventory());
        assert!(due((11, 20), "other"));
        assert!(targeted((11, 20)));
    }
    #[test]
    fn valid_multi_step_queries_are_not_backoff_evidence() {
        let mut m = Stats::default();
        let now = Instant::now();
        for i in 0..24 {
            m.complete(Duration::from_millis(1300 + i), Kind::Success, now);
        }
        assert_eq!((m.slow, m.bad, m.events.len()), (0, 0, TIMELINE));
        m.complete(Duration::from_secs(4), Kind::Success, now);
        m.complete(Duration::from_secs(3), Kind::Pending, now);
        assert_eq!((m.pending, m.slow, m.failures, m.bad), (1, 1, 0, 0));
        assert_eq!(m.last_success, Some(Duration::from_secs(4)));
        assert!(m.until.is_none());
    }
    #[test]
    fn retries_require_a_transfer_and_count_nested_handshakes_once() {
        let key = "test:traffic:handshake-retries";
        let _guard = known((84, 953), key, Default::default());
        assert!(io(true));
        attempt(true, || assert!(reserve()));
        attempt(true, || ());
        attempt(false, || assert!(io(true)));
        attempt(true, || {
            attempt(true, || assert!(io(true)));
            assert!(io(false));
        });
        attempt(true, || assert!(io(false)));
        attempt(true, || {
            attempt(true, || ());
            assert!(io(true));
            attempt(true, || assert!(io(true)));
        });
        finish(Some(key), Report::Gauge);
        let d = snapshot(key).unwrap();
        assert_eq!((d.sends, d.retries), (5, 4));
        forget(Some(key));
    }

    #[test]
    fn policy_precedence_and_handshake_accounting() {
        use Interaction::*;
        assert_eq!(effective(Passive, Gentle), Passive);
        assert_eq!(effective(Gentle, Passive), Passive);
        assert_eq!(effective(Gentle, Normal), Gentle);
        let key = "test:traffic:isolated";
        {
            let _guard = known((41, 11), key, PowerPolicy::default());
            assert!(io(true));
            assert!(io(false));
            retry();
            assert!(io(true));
            finish(Some(key), Report::Gauge);
        }
        let sample = snapshot(key).unwrap();
        assert_eq!((sample.sends, sample.retries, sample.failures), (2, 1, 0));
        {
            let _guard = known(
                (41, 11),
                key,
                PowerPolicy {
                    interaction: Passive,
                    ..Default::default()
                },
            );
            assert!(!io(true));
            assert!(!io(false));
            assert!(denied());
            finish(Some(key), Report::Missing);
        }
        let paused = snapshot(key).unwrap();
        assert!(paused.paused);
        assert_eq!((paused.sends, paused.deferred, paused.failures), (2, 1, 0));
        assert!(io(true), "manual operation after monitor scope");
        assert!(skipped(key));
        assert!(!skipped(key));
        forget(Some(key));
    }
    #[test]
    fn receiver_serializes_entire_exchange_but_never_blocks_another_receiver() {
        let key = "test:traffic:conflict";
        let original = known((32, 40), key, Default::default());
        assert!(io(true));
        std::thread::spawn(|| {
            {
                let _guard = known((32, 40), "test:traffic:blocked", Default::default());
                assert!(!io(false));
            }
            let _other = known((32, 41), "test:traffic:free", Default::default());
            assert!(io(true));
            finish(None, Report::Gauge);
        })
        .join()
        .unwrap();
        assert_eq!(snapshot("test:traffic:blocked").unwrap().conflicts, 1);
        assert!(io(true), "the original completion must still be sent");
        finish(None, Report::Gauge);
        drop(original);
        let _guard = known((32, 40), key, Default::default());
        assert!(io(true));
        finish(None, Report::Gauge);
    }
    #[test]
    fn failure_backoff_is_bounded_and_never_slides_or_masks_urgent_samples() {
        let now = Instant::now();
        let mut st = State::default();
        let mut b = Batch::new(
            (7, 8),
            String::new(),
            Some("sample"),
            PowerPolicy {
                backoff_sec: 4,
                ..Default::default()
            },
        );
        let m = st.meter("sample").unwrap();
        m.policy = b.policy;
        m.cadence = Some(Duration::from_secs(3));
        m.complete(Duration::from_millis(3), Kind::Failed, now);
        assert!(m.waiting(now).is_zero());
        for _ in 0..10 {
            m.complete(MIN_SLOW, Kind::Timeout, now);
        }
        assert_eq!(m.waiting(now), Duration::from_secs(4));
        m.cadence = Some(Duration::from_secs(60));
        assert!(!m.can_skip(now));
        m.cadence = Some(Duration::from_secs(3));
        assert!(matches!(b.enter(&mut st, now).0, Admission::Hold));
        assert!(
            matches!(
                b.enter(&mut st, now + Duration::from_secs(3)).0,
                Admission::Ready
            ),
            "skipping the three-second pass would delay the next attempt until six"
        );
        st.in_flight.clear();
        assert!(matches!(
            b.enter(&mut st, now + Duration::from_secs(4)).0,
            Admission::Ready
        ));
        st.in_flight.clear();
        st.meter("sample").unwrap().urgent = true;
        assert!(matches!(b.enter(&mut st, now).0, Admission::Ready));
        st.in_flight.clear();
        st.meter("sample").unwrap().urgent = false;
        st.manual = Some(now);
        assert!(matches!(b.enter(&mut st, now).0, Admission::Ready));
        st.in_flight.clear();
        st.prefs.insert("sample".into(), Interaction::Passive);
        assert!(matches!(b.enter(&mut st, now).0, Admission::Pause));
        let m = st.meter("sample").unwrap();
        m.complete(Duration::from_millis(2), Kind::Success, now);
        assert_eq!(m.bad, 0);
        assert!(m.until.is_none());
    }
    #[test]
    fn proven_reconnects_still_obey_user_intervals_and_priority() {
        let mut state = State {
            adaptive: Some(60),
            ..Default::default()
        };
        let now = Instant::now();
        let mut policy = PowerPolicy::default();
        let cap = |s: &State, p| s.limit("receiver", p, now, 30).map(|d| d.as_secs());
        assert_eq!(cap(&state, policy), Some(30));
        assert_eq!(
            state.timing("receiver", policy, now).unwrap().0,
            STREAM_WATCHDOG
        );
        assert_eq!(state.limit("receiver", policy, now, 15), Some(STABLE_LIMIT));
        state.adaptive = Some(9);
        assert_eq!(cap(&state, policy), Some(9));
        assert_eq!(
            state.timing("receiver", policy, now).unwrap().0.as_secs(),
            9
        );
        state.adaptive = Some(120);
        policy.idle_interval_sec = 20;
        assert_eq!(cap(&state, policy), Some(20));
        assert_eq!(
            state.timing("receiver", policy, now).unwrap().0,
            STREAM_WATCHDOG
        );
        state.manual = Some(now);
        assert_eq!(cap(&state, policy), None);
        assert!(
            state
                .timing("new", policy, now + Duration::from_millis(1999))
                .is_none()
        );
        assert!(
            state
                .timing("new", policy, now + Duration::from_secs(2))
                .is_some()
        );
        state.meter("known").unwrap();
        assert!(state.timing("known", policy, now).is_none());
        state.stats.clear();
        assert!(state.timing("known", policy, now).is_none());
        state.manual = None;
        state.meter("receiver").unwrap().urgent = true;
        assert_eq!(cap(&state, policy), None);
        state.meter("receiver").unwrap().urgent = false;
        for mode in [crate::energy::Mode::Normal, crate::energy::Mode::Fixed] {
            policy.mode = mode;
            assert_eq!(cap(&state, policy), None);
        }
        state.adaptive = None;
        assert_eq!(cap(&state, PowerPolicy::default()), None);
    }

    #[test]
    fn stable_streams_honor_game_minima_without_slowing_changes_or_urgent_readings() {
        use super::super::session::Stability;
        use GamePerformance::*;
        let mut st = State {
            adaptive: Some(60),
            ..Default::default()
        };
        let now = Instant::now();
        let seconds = Duration::from_secs;
        let mut policy = PowerPolicy::default();
        let mut stable = Stability::default();
        let period = |st: &State, state: &Stability<i32>, policy| {
            state.stream_gap(seconds(5), st.timing("stream", policy, now))
        };
        st.meter("stream").unwrap().game = Some(Quiet);
        for expected in [5, 30, 60, 60, 60] {
            stable.observe(80, false);
            assert_eq!(period(&st, &stable, policy), seconds(expected));
        }
        st.adaptive = Some(15);
        for (mode, expected) in [(Some(Balanced), 15), (None, 15), (Some(Quiet), 30)] {
            st.meter("stream").unwrap().game = mode;
            assert_eq!(period(&st, &stable, policy), seconds(expected));
        }
        st.meter("stream").unwrap().urgent = true;
        assert_eq!(period(&st, &stable, policy), seconds(5));
        st.meter("stream").unwrap().urgent = false;
        st.manual = Some(now);
        assert_eq!(period(&st, &stable, policy), seconds(5));
        st.manual = None;
        policy.mode = crate::energy::Mode::Normal;
        assert_eq!(period(&st, &stable, policy), seconds(5));
        policy.mode = crate::energy::Mode::Fixed;
        assert_eq!(period(&st, &stable, policy), seconds(5));
        policy.mode = crate::energy::Mode::Adaptive;
        assert_eq!(
            stable.stream_gap(seconds(75), st.timing("stream", policy, now)),
            seconds(75)
        );
        stable.observe(79, false);
        assert_eq!(period(&st, &stable, policy), seconds(5));
        for _ in 0..6 {
            stable.observe(79, true);
        }
        assert_eq!(period(&st, &stable, policy), seconds(5));
        st.adaptive = None;
        assert!(st.timing("stream", policy, now).is_none());
    }

    #[test]
    fn only_live_charging_streams_can_use_the_bounded_charge_allowance() {
        use super::super::Reading;
        let mut st = State {
            adaptive: Some(120),
            ..Default::default()
        };
        let now = Instant::now();
        let secs = Duration::from_secs;
        let policy = PowerPolicy::default();
        let charging = Reading::new(100, true).unwrap();
        let timing = |s: &State, r| s.stream_timing("stream", policy, now, r);
        assert_eq!(timing(&st, charging), None);
        let m = st.meter("stream").unwrap();
        m.urgent = true;
        m.game = Some(GamePerformance::Quiet);
        assert_eq!(timing(&st, charging), None);
        for (allowance, limit) in [(15, 15), (30, 30), (60, 60), (120, 60)] {
            st.meter("stream").unwrap().steady_charge = Some(secs(allowance));
            assert_eq!(timing(&st, charging), Some((secs(limit), Duration::ZERO)));
        }
        st.adaptive = Some(9);
        assert_eq!(timing(&st, charging), Some((secs(9), Duration::ZERO)));
        // Other paths and other readings still see an urgent device.
        assert_eq!(st.limit("stream", policy, now, 30), None);
        assert_eq!(timing(&st, Reading::new(100, false).unwrap()), None);
        assert_eq!(
            timing(
                &st,
                Reading {
                    low: true,
                    ..charging
                }
            ),
            None
        );
        for mode in [crate::energy::Mode::Normal, crate::energy::Mode::Fixed] {
            let fixed = PowerPolicy { mode, ..policy };
            assert_eq!(st.stream_timing("stream", fixed, now, charging), None);
        }
        st.manual = Some(now);
        assert_eq!(timing(&st, charging), None);
        st.manual = None;
        st.adaptive = None;
        assert_eq!(timing(&st, charging), None);
        st.adaptive = Some(60);
        st.meter("stream").unwrap().steady_charge = None;
        assert_eq!(timing(&st, charging), None);
    }

    #[test]
    fn game_deferral_never_overrides_passive_mode_manual_refresh_or_a_smaller_cap() {
        let mut meter = Stats {
            game: Some(GamePerformance::Quiet),
            ..Default::default()
        };
        let mut policy = PowerPolicy::default();
        assert_eq!(meter.defer_ms(Interaction::Normal, policy), 600);
        assert_eq!(meter.defer_ms(Interaction::Passive, policy), 0);
        assert_eq!(
            meter.defer_ms(Interaction::Gentle, policy),
            policy.max_deferral_ms
        );
        policy.max_deferral_ms = 150;
        assert_eq!(meter.defer_ms(Interaction::Normal, policy), 150);
        let now = Instant::now();
        assert!(!meter.can_delay(now, Some(now)));
        meter.urgent = true;
        assert!(!meter.can_delay(now, None));
    }

    #[test]
    fn shared_frame_preserves_active_siblings_and_stops_for_a_paused_receiver() {
        let keys = [
            "test:traffic:shared:one".to_string(),
            "test:traffic:shared:two".to_string(),
        ];
        let rule = PowerPolicy {
            interaction: Interaction::Passive,
            ..Default::default()
        };
        assert_eq!(shared_key((1, 2), &keys, rule), None);
        for k in &keys {
            assert!(skipped(k));
            forget(Some(k));
        }
        let mut st = State::default();
        st.prefs.insert(keys[0].clone(), Interaction::Passive);
        assert_eq!(
            active_sibling((1, 2), &st, &keys, Default::default()),
            Some(keys[1].as_str())
        );
    }
    #[test]
    fn deferral_reserves_reply_time_for_long_custom_handshakes() {
        let start = Instant::now();
        inventory(
            start + Duration::from_millis(1750),
            Duration::from_millis(1500),
        );
        assert_eq!(available_gap(3000, start), Duration::from_millis(250));
        assert_eq!(available_gap(100, start), Duration::from_millis(100));
        assert_eq!(
            available_gap(1200, start + Duration::from_millis(300)),
            Duration::ZERO
        );
        GAP_BUDGET.set(None);
        SCAN_END.set(None);
    }
    #[test]
    fn expired_inventory_cannot_start_a_contact_or_report_a_failed_open() {
        let key = "test:expired-inventory-no-contact";
        let pair = (0xab01, 0xcd01);
        let arm = || inventory(Instant::now() + Duration::from_secs(5), Duration::ZERO);
        let expire = || inventory(Instant::now(), Duration::ZERO);
        arm();
        {
            let _batch = known(pair, key, Default::default());
            assert!(reserve());
            expire();
            assert!(!io(true));
            assert!(denied());
            assert!(!state().in_flight.contains(&(false, pair)));
        }
        assert!(
            super::super::access::opening(pair, || panic!("late open"), |_: &()| false).is_none()
        );
        assert_eq!(inventory_wait(Duration::from_secs(5)), Duration::ZERO);
        assert!(wait_for_retry(0).is_none() && wait_for_retry(1000).is_none());
        assert!(
            super::super::endpoints::retry_window::<u8>(
                300,
                true,
                |_| panic!("late wait"),
                |_| panic!("late resend")
            )
            .is_none()
        );
        assert!(snapshot(key).is_none_or(|m| m.sends == 0 && m.failures == 0));
        arm();
        {
            let _batch = known(pair, key, Default::default());
            assert!(io(true));
            expire();
            assert!(io(false)); // Finish reading this transaction.
            finish(Some(key), Report::Gauge);
        }
        {
            let _batch = known(pair, key, Default::default());
            assert!(!reserve() && !io(true));
        }
        GAP_BUDGET.set(None);
        SCAN_END.set(None);
        assert!(inventory_live());
        assert!(wait_for_retry(0).is_some());
        let meter = snapshot(key).unwrap();
        assert_eq!((meter.sends, meter.failures), (1, 0));
        forget(Some(key));
    }

    #[test]
    fn status_and_cache_are_neither_battery_latency_samples_nor_failures() {
        use crate::Device;
        let key = "test:telemetry:status-only";
        let sample = Device {
            percent: 0,
            ..Default::default()
        };
        let record = |reply: &Device| {
            let _scope = known((0x10, 0x28), key, PowerPolicy::default());
            assert!(io(true));
            finish_device(Some(key), Some(reply));
        };
        record(&sample);
        let elapsed = state().stats[key].last_success.unwrap();
        for reply in [
            Device {
                connected: false,
                ..sample.clone()
            },
            Device {
                cached_at: Some(42),
                ..sample.clone()
            },
            Device {
                cached_property: true,
                ..sample.clone()
            },
            Device {
                replayed: true,
                ..sample.clone()
            },
            Device {
                radio_silent: true,
                ..sample.clone()
            },
            Device {
                asleep: true,
                ..sample.clone()
            },
            Device {
                poll_deferred: true,
                ..sample.clone()
            },
            Device {
                charging: true,
                ..Default::default()
            },
        ] {
            record(&reply);
            let m = &state().stats[key];
            assert!(matches!(m.events.back().unwrap().kind, Kind::Status));
            assert_eq!((m.successes, m.failures, m.bad, m.slow), (1, 0, 0, 0));
            assert_eq!(m.last_success, Some(elapsed));
        }
        assert_eq!(snapshot(key).unwrap().sends, 9);
        record(&Device {
            no_response: true,
            ..sample
        });
        let diag = snapshot(key).unwrap();
        assert_eq!(diag.failures, 1);
        assert!(matches!(diag.recent[0].kind, Kind::Failed));
        forget(Some(key));
    }

    #[test]
    fn pending_and_per_attempt_timeout_remain_distinct() {
        let key = "test:pending:diagnostic";
        for missing in [false, true] {
            let _batch = known((0x10, 0x26), key, Default::default());
            assert!(io(true));
            timeout();
            if !missing {
                retry();
                assert!(io(true));
            }
            let reply = crate::Device {
                percent: if missing { -1 } else { 0 },
                ..Default::default()
            };
            finish_device(Some(key), Some(&reply));
        }
        passive(key, false);
        let d = snapshot(key).unwrap();
        assert_eq!(
            (d.timeouts, d.pending, d.retries, d.sends, d.failures),
            (2, 1, 1, 3, 0)
        );
        assert_eq!(d.backoff_ms, 0);
        assert!(matches!(d.recent[0].kind, Kind::Passive));
        assert!(matches!(d.recent[1].kind, Kind::Pending));
        assert!(matches!(d.recent[2].kind, Kind::Success));
        forget(Some(key));
    }
    #[test]
    fn completed_retries_and_long_reads_count_rounds_not_attempts() {
        let key = "test:traffic:retry-rounds";
        for report in [Report::Gauge, Report::Status, Report::Missing] {
            let _guard = known((41, 27), key, Default::default());
            assert!(io(true));
            attempt(true, || assert!(io(true)));
            attempt(true, || assert!(io(true)));
            finish(None, report);
        }
        {
            let _guard = known((41, 27), key, Default::default());
            assert!(io(true));
            timeout();
            late_reply();
            finish(None, Report::Gauge);
        }
        let s = snapshot(key).unwrap();
        assert_eq!((s.sends, s.retries, s.failures), (10, 6, 1));
        assert_eq!(
            (s.retried_reads, s.recovered_reads, s.late_replies),
            (Some(3), Some(1), Some(1))
        );
        forget(Some(key));
        let mut m = Stats::default();
        for ms in [0, 999, 1000, 1234] {
            m.complete(Duration::from_millis(ms), Kind::Success, Instant::now());
        }
        assert_eq!(m.long_reads, 2);
    }
    #[test]
    fn slow_order_is_local_bounded_and_protects_all_slots_of_an_urgent_receiver() {
        let mut st = State::default();
        let now = Instant::now();
        let rev = (2, 9);
        let id = (2, 3);
        let sample = |st: &mut State, key: &str, secs| {
            let m = st.meter(key).unwrap();
            m.record_route(id, Duration::from_secs(secs), rev);
            m.last_attempt = Some(now);
        };
        sample(&mut st, "a", 1);
        assert!(st.slow_groups(now, rev).is_empty());
        sample(&mut st, "a", 2);
        assert_eq!(st.slow_groups(now, rev), BTreeSet::from([id]));
        assert!(st.slow_groups(now, (2, 10)).is_empty());
        assert!(
            st.slow_groups(now + Duration::from_secs(91), rev)
                .is_empty()
        );
        st.manual = Some(now);
        assert!(st.slow_groups(now, rev).is_empty());
        st.manual = None;
        sample(&mut st, "b", 0);
        st.meter("b").unwrap().urgent = true;
        assert!(st.slow_groups(now, rev).is_empty());
        st.meter("b").unwrap().urgent = false;
        sample(&mut st, "a", 0);
        assert!(st.slow_groups(now, rev).is_empty());
    }
    #[test]
    fn diagnostic_is_typed_and_contains_no_payload() {
        let d: Diagnostic =
            serde_json::from_value(serde_json::json!({"sends":4,"path":"private","bytes":[1,2,3]}))
                .unwrap();
        let v = serde_json::to_value(d).unwrap();
        assert_eq!(v["sends"], 4);
        assert!(v.get("longReads").is_none() && v.get("lateReplies").is_none());
        assert!(v.get("path").is_none() && v.get("bytes").is_none());
    }
    #[test]
    fn monitor_never_renews_or_alarms_on_a_suppressed_read() {
        use crate::{
            Device,
            monitor::{Feed, Monitor},
        };
        let key = "test:traffic:freshness";
        let mut monitor = Monitor::default();
        let d = Device {
            key: key.into(),
            connected: true,
            percent: 50,
            charging: true,
            ..Default::default()
        };
        monitor.receive(Feed::Standard, vec![d.clone()], 100);
        {
            let _batch = known(
                (31, 37),
                key,
                PowerPolicy {
                    interaction: Interaction::Passive,
                    ..Default::default()
                },
            );
            assert!(!io(true));
        }
        assert!(monitor.receive(Feed::Standard, vec![], 105).is_empty());
        let old = &monitor.devices[0];
        assert_eq!(old.cached_at, Some(100));
        assert!(!old.live() && !old.charging);
        let fresh = Device {
            percent: 49,
            charging: false,
            ..d
        };
        monitor.receive(Feed::Standard, vec![fresh], 106);
        assert!(monitor.devices[0].live());
        assert_eq!(monitor.devices[0].percent, 49);
    }

    #[test]
    #[ignore = "Needs connected supported HID devices. Run alone in an isolated data directory."]
    fn attached_pause_resume() {
        use crate::monitor::Settings;
        let first = crate::hid::scan();
        let mut settings = Settings::default();
        let mut monitored = Vec::new();
        for d in &first {
            let Some(stats) = snapshot(&d.key) else {
                continue;
            };
            let paths = routes(&d.key);
            if paths.is_empty() || !d.live() || stats.sends == 0 {
                continue;
            }
            println!(
                "{} live={} level={} sends={} retries={} duration_ms={:?}",
                d.kind,
                d.live(),
                d.percent,
                stats.sends,
                stats.retries,
                stats.last_duration_ms
            );
            let pref = settings.edit(&d.key);
            pref.query_mode = Interaction::Passive;
            pref.query_routes = paths;
            monitored.push((d.key.clone(), d.kind.clone()));
        }
        assert!(
            !monitored.is_empty(),
            "No active monitoring route available"
        );
        // Simulate a link confirmation on a different, absent receiver.
        // Reuse the real inventory, not synthetic device replies.
        let mut focus = Focus::default();
        let baseline: Vec<_> = monitored
            .iter()
            .map(|(k, _)| snapshot(k).unwrap())
            .collect();
        focus.pairs.insert((0, 0));
        focus
            .untouched
            .extend(monitored.iter().map(|(k, _)| k.clone()));
        let _ = crate::hid::scan_focused(Some(focus));
        for ((k, kind), prior) in monitored.iter().zip(baseline) {
            let m = snapshot(k).unwrap();
            println!(
                "other receiver follow-up: {kind} writes={} deferred={}",
                m.sends - prior.sends,
                m.deferred - prior.deferred
            );
            assert_eq!((m.sends, m.deferred), (prior.sends, prior.deferred));
        }
        for (k, _) in &monitored {
            forget(Some(k));
        }
        configure(&settings);
        let _ = crate::hid::scan();
        for (k, _) in &monitored {
            let m = snapshot(k).expect("saved binding not recognized");
            println!(
                "pause: sends={} deferred={} failures={}",
                m.sends, m.deferred, m.failures
            );
            assert!(m.paused && m.sends == 0 && m.deferred > 0 && m.failures == 0);
        }
        configure(&Settings::default());
        let last = crate::hid::scan();
        assert!(monitored.iter().all(|(k, kind)| {
            let m = snapshot(k).unwrap();
            let live = last.iter().any(|d| &d.key == k && d.live());
            println!("resume {kind}: sends={} live={live}", m.sends);
            live && !m.paused && m.sends > 0
        }));
    }
}
