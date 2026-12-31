//! Device communication accounting. Never edits a reading or starts a probe.
//! All measurements refer to logical monitor operations, not individual USB
//! packets, radio transmissions, or coulombs. No payloads are retained.
use crate::Device;
use crate::battery::options::GaugeKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, sync::Mutex, time::Duration};

mod charge;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Adaptive,
    Fixed,
    Normal,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interaction {
    #[default]
    Normal,
    Gentle,
    Passive,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RetryMode {
    #[default]
    Adaptive,
    Configured,
}

/// Optional idle behavior for adaptive rules with per-device activity enabled.
/// Never overrides explicit passive monitoring, a lost listener or urgent reads.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IdleWatch {
    #[default]
    Auto,
    Timed,
    Events,
}

fn automatic_watch(value: &IdleWatch) -> bool {
    *value == IdleWatch::Auto
}

/// Whether a trusted charge hint may bring a planned check forward.
/// Complete unsolicited reports remain usable in both modes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChargeWatch {
    #[default]
    Auto,
    Scheduled,
}

fn automatic_charge_watch(value: &ChargeWatch) -> bool {
    *value == ChargeWatch::Auto
}

fn adaptive_retry(value: &RetryMode) -> bool {
    *value == RetryMode::Adaptive
}
fn default_late_reply() -> u32 {
    125
}
fn standard_late_reply(value: &u32) -> bool {
    *value == default_late_reply()
}
fn zero_ms(value: &u32) -> bool {
    *value == 0
}
fn default_prefer_activity() -> bool {
    true
}
fn prefers_activity(value: &bool) -> bool {
    *value
}

// Keep existing profile exports and revision checks stable when new options
// are left at their defaults.
fn regular(value: &Interaction) -> bool {
    *value == Interaction::Normal
}
fn default_deferral() -> u32 {
    1200
}
fn default_backoff() -> u32 {
    15
}
fn standard_deferral(value: &u32) -> bool {
    *value == default_deferral()
}
fn standard_backoff(value: &u32) -> bool {
    *value == default_backoff()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PowerPolicy {
    #[serde(deserialize_with = "policy_option")]
    pub mode: Mode,
    #[serde(deserialize_with = "idle_interval")]
    pub idle_interval_sec: u32,
    #[serde(
        default,
        skip_serializing_if = "regular",
        deserialize_with = "policy_option"
    )]
    pub interaction: Interaction,
    #[serde(
        default = "default_deferral",
        skip_serializing_if = "standard_deferral",
        deserialize_with = "max_deferral"
    )]
    pub max_deferral_ms: u32,
    #[serde(
        default = "default_backoff",
        skip_serializing_if = "standard_backoff",
        deserialize_with = "backoff"
    )]
    pub backoff_sec: u32,
    #[serde(
        default,
        skip_serializing_if = "adaptive_retry",
        deserialize_with = "policy_option"
    )]
    pub retry_mode: RetryMode,
    #[serde(
        default = "default_late_reply",
        skip_serializing_if = "standard_late_reply",
        deserialize_with = "late_reply"
    )]
    pub late_reply_ms: u32,
    #[serde(
        default,
        skip_serializing_if = "zero_ms",
        deserialize_with = "command_gap"
    )]
    pub command_gap_ms: u32,
    #[serde(
        default = "default_prefer_activity",
        skip_serializing_if = "prefers_activity"
    )]
    pub prefer_activity: bool,
    #[serde(
        default,
        skip_serializing_if = "automatic_watch",
        deserialize_with = "policy_option"
    )]
    pub idle_watch: IdleWatch,
    #[serde(
        default,
        skip_serializing_if = "automatic_charge_watch",
        deserialize_with = "policy_option"
    )]
    pub charge_watch: ChargeWatch,
    #[serde(
        default,
        skip_serializing_if = "zero_ms",
        deserialize_with = "first_reply_extra"
    )]
    pub first_reply_extra_ms: u32,
}
// The public format permits strings only, never externally tagged objects.
fn policy_option<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
) -> Result<T, D::Error> {
    use serde::de::IntoDeserializer;
    T::deserialize(String::deserialize(d)?.into_deserializer())
}
fn max_deferral<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = u32::deserialize(d)?;
    if (100..=3000).contains(&v) {
        Ok(v)
    } else {
        Err(serde::de::Error::custom("maxDeferralMs must be 100..3000"))
    }
}
fn backoff<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = u32::deserialize(d)?;
    if v <= 120 {
        Ok(v)
    } else {
        Err(serde::de::Error::custom("backoffSec must be 0..120"))
    }
}
fn late_reply<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = u32::deserialize(d)?;
    if v > 500 {
        return Err(serde::de::Error::custom("lateReplyMs must be 0..500"));
    }
    Ok(v)
}
fn command_gap<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = u32::deserialize(d)?;
    if v > 250 {
        return Err(serde::de::Error::custom("commandGapMs must be 0..250"));
    }
    Ok(v)
}
fn first_reply_extra<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = u32::deserialize(d)?;
    if v > 1000 {
        return Err(serde::de::Error::custom(
            "firstReplyExtraMs must be 0..1000",
        ));
    }
    Ok(v)
}
fn idle_interval<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = u32::deserialize(d)?;
    if (3..=120).contains(&v) {
        Ok(v)
    } else {
        Err(serde::de::Error::custom("idleIntervalSec must be 3..120"))
    }
}
impl Default for PowerPolicy {
    fn default() -> Self {
        Self {
            mode: Mode::Adaptive,
            idle_interval_sec: 30,
            interaction: Interaction::Normal,
            max_deferral_ms: default_deferral(),
            backoff_sec: default_backoff(),
            retry_mode: RetryMode::default(),
            late_reply_ms: default_late_reply(),
            command_gap_ms: 0,
            prefer_activity: default_prefer_activity(),
            idle_watch: IdleWatch::default(),
            charge_watch: ChargeWatch::default(),
            first_reply_extra_ms: 0,
        }
    }
}
#[derive(Copy, Clone, Debug)]
pub enum Event {
    Query,
    Failed,
    Passive,
    Cached,
    Skipped,
}
const FILE: &str = "communication.json";
const DAY: i64 = 86400;
const BIN: i64 = 300;
const LIMIT: usize = 512;
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Day {
    seconds: [u32; 2],
    loss: [u32; 2],
}
#[derive(Default, Clone)]
struct Trace {
    charging: bool,
    charge_run: Option<charge::Run>,
    start: i64,
    last: i64,
    pct: i32,
    level: String,
    source: GaugeKind,
    stable: u32,
    part: Vec<(String, i32, String)>,
    // Only commit net drops from contiguous runs. A rebound is not
    // evidence of a charge cycle or another full percentage point spent.
    segment: Option<(bool, i64, i32)>,
    // Retain the just-closed segment only until its endpoint can no
    // longer be corrected within this timestamp second.
    closed: Option<(bool, i64, i32, i32)>,
    sleeping: bool,
    probe: Option<i64>,
    changed: Option<i64>,
    // A later one-point step must not hide an ongoing priority window.
    important: Option<i64>,
    // Lower endpoint and time of the last one-point transition. This is
    // transient scheduling evidence, never part of a battery reading.
    adjacent_step: Option<(i32, i64)>,
    last_passive: Option<i64>,
    passive_streak: u32,
    broadcast: Option<std::time::Instant>,
}
impl Trace {
    fn changing(&self, at: i64) -> bool {
        self.changed.is_some_and(|t| (0..120).contains(&(at - t)))
    }
    fn minor_change(&self, at: i64) -> bool {
        self.changing(at)
            && self.adjacent_step.is_some()
            && self.important.is_none_or(|t| at - t >= 120)
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Meter {
    #[serde(skip_serializing_if = "Option::is_none")]
    screen: Option<crate::screen::Summary>,
    bins: BTreeMap<i64, [u32; 6]>,
    days: BTreeMap<i64, Day>,
    query: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transport: Option<crate::hid::traffic::Diagnostic>,
    // Local-only evidence for restarting an idle receiver. Omitted from
    // both the per-device report and the diagnostic export.
    #[serde(
        default,
        deserialize_with = "read_hint",
        skip_serializing_if = "Option::is_none"
    )]
    idle_hint: Option<crate::hid::traffic::Checkpoint>,
    base_interval: Option<u64>,
    interval: Option<u64>,
    conserving: bool,
    supplement: Option<(u16, bool)>,
    rule: Option<String>,
    #[serde(skip)]
    trace: Trace,
    #[serde(skip)]
    deferred: Option<std::time::Instant>,
    #[serde(skip)]
    input_snapshot: bool,
}
// A changed or damaged optional scheduler hint must not invalidate the
// communication history of every device in the same checkpoint.
fn read_hint<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<crate::hid::traffic::Checkpoint>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(input)?).ok())
}
#[derive(Default)]
struct Book {
    meters: BTreeMap<String, Meter>,
    started: bool,
    recording: bool,
    dirty: bool,
    saved: i64,
}
static BOOK: Mutex<Book> = Mutex::new(Book {
    meters: BTreeMap::new(),
    started: false,
    recording: false,
    dirty: false,
    saved: 0,
});
fn book() -> std::sync::MutexGuard<'static, Book> {
    BOOK.lock().unwrap_or_else(|e| e.into_inner())
}
impl Meter {
    fn prune(&mut self, t: i64) {
        let bucket = t / BIN;
        self.bins
            .retain(|&k, _| k <= bucket && k > bucket - DAY / BIN);
        self.days.retain(|&k, _| k <= t / DAY && k > t / DAY - 30);
        if self.query.is_some_and(|q| q > t) {
            self.query = None;
        }
    }
    fn increment(&mut self, t: i64, i: usize) {
        let bucket = t / BIN;
        if self.bins.last_key_value().map(|v| *v.0) != Some(bucket) {
            self.prune(t);
        }
        let n = &mut self.bins.entry(bucket).or_default()[i];
        *n = n.saturating_add(1);
    }
    fn event(&mut self, event: Event, t: i64) {
        let index = match event {
            Event::Query => {
                self.deferred = None;
                self.query = Some(t);
                self.trace.probe = self.trace.sleeping.then_some(t);
                0
            }
            Event::Failed => {
                self.trace.charge_run = None;
                self.trace.probe = None;
                self.trace.segment = None;
                self.trace.passive_streak = 0;
                self.trace.stable = 0;
                self.trace.start = t;
                1
            }
            Event::Passive => {
                self.trace.probe = None;
                let s = &mut self.trace;
                if s.last_passive != Some(t) {
                    s.passive_streak =
                        if s.last_passive.is_some_and(|p| (1..=60).contains(&(t - p))) {
                            s.passive_streak.saturating_add(1)
                        } else {
                            1
                        };
                    s.last_passive = Some(t);
                }
                2
            }
            Event::Cached => 3,
            Event::Skipped => 4,
        };
        self.increment(t, index);
    }
    fn active_status(d: &Device) -> bool {
        d.charging
            || d.low_signal
            || d.full
            || d.inferred_full
            || d.batteries
                .iter()
                .any(|p| p.reporting() && (p.charging || p.low_signal || p.full || p.inferred_full))
    }
    #[cfg(test)]
    fn sample(&mut self, d: &Device, t: i64, record: bool) {
        self.observe_report(d, t, record, source(d));
    }
    #[cfg(test)]
    fn observe_level(&mut self, d: &Device, t: i64, record: bool, source: GaugeKind) {
        self.observe_report(d, t, record, (source, None));
    }
    fn observe_report(
        &mut self,
        d: &Device,
        t: i64,
        record: bool,
        (source, step): (GaugeKind, Option<u8>),
    ) {
        if d.replayed {
            return;
        }
        if !d.live() {
            self.trace = Trace {
                sleeping: d.asleep || d.radio_silent,
                // The same cached broadcast can outlive a link outage.
                broadcast: self.trace.broadcast,
                ..Default::default()
            };
            return;
        }
        let status_only = d.status_only();
        if !status_only
            && self
                .trace
                .probe
                .take()
                .is_some_and(|at| (0..=3).contains(&(t - at)))
        {
            self.increment(t, 5);
        }
        let s = &mut self.trace;
        let gap = t - s.last;
        // Compare live cells by identity, not transport order or residual
        // bytes in unoccupied slots. A disappearing cell is still a change.
        let mut parts: Vec<_> = d
            .batteries
            .iter()
            .filter(|p| p.reporting())
            .map(|p| (p.name.clone(), p.percent, p.level.clone()))
            .collect();
        parts.sort_unstable();
        let charging = d.charging || d.batteries.iter().any(|p| p.reporting() && p.charging);
        let transition = charging != s.charging;
        s.charging = charging;
        charge::observe(&mut s.charge_run, d, source, step, t, charging);
        let valid = !Self::active_status(d);
        let continuous = s.last != 0 && (0..=300).contains(&gap);
        let changed =
            d.percent != s.pct || d.level != s.level || parts != s.part || source != s.source;
        // A wireless gauge can alternate between two neighbouring values
        // while idle. Keep the entire first priority window but do not keep
        // renewing it on reversals across that very same boundary. Always
        // process the actual report below, including its original percent.
        let mut reversal = false;
        let mut single_step = false;
        if !continuous
            || !valid
            || status_only
            || d.via != crate::hid::WIRELESS
            || d.input_id.is_none()
            || !matches!(d.kind.as_str(), "mouse" | "keyboard")
            || !d.batteries.is_empty()
            || !s.part.is_empty()
            || !d.level.is_empty()
            || !s.level.is_empty()
            || source != s.source
            || !matches!(
                source,
                GaugeKind::Percentage | GaugeKind::FuelGauge | GaugeKind::Unknown
            )
            || !(1..100).contains(&d.percent)
            || !(1..100).contains(&s.pct)
        {
            s.adjacent_step = None;
        } else if changed {
            if d.percent.abs_diff(s.pct) == 1 {
                let lower = d.percent.min(s.pct);
                // Crossing another percentage boundary inside the same
                // window could be sustained discharge, even one step at a time.
                single_step = s
                    .adjacent_step
                    .is_none_or(|(prev, at)| t > at && (prev == lower || t - at >= 120));
                reversal = s
                    .adjacent_step
                    .is_some_and(|(prev, at)| prev == lower && (1..=300).contains(&(t - at)));
                s.adjacent_step = Some((lower, t));
            } else {
                s.adjacent_step = None;
            }
        }
        // A charging flag is a state, not a new plug-in on every poll.
        // Record both edges, including an unplug with an unchanged gauge.
        if continuous && (transition || (changed && !reversal)) {
            s.changed = Some(t);
        }
        if !valid || (continuous && changed && !single_step) {
            s.important = Some(t);
        }
        if !continuous || !valid || changed {
            s.stable = 0;
            s.start = t;
        } else if gap > 0 && !status_only {
            s.stable = s.stable.saturating_add(1);
        }
        if status_only {
            if !valid || changed {
                s.segment = None;
            }
            return;
        }
        s.sleeping = false;
        let mut previous_pct = s.pct;
        if let Some((mode, begin, initial, previous)) = s.closed.take()
            && gap == 0
            && s.segment.is_some()
            && let Some(day) = self.days.get_mut(&(t / DAY))
        {
            // Re-evaluate the same endpoint from its previous real sample.
            // A second packet may correct the level or indicate charging.
            let i = mode as usize;
            day.seconds[i] = day.seconds[i].saturating_sub((t - begin) as u32);
            day.loss[i] = day.loss[i].saturating_sub((initial - s.pct) as u32);
            previous_pct = previous;
            s.segment = Some((mode, begin, initial));
        }
        // A changing minimum across cells is not one discharging battery.
        // Exclude categorical levels and voltage-only estimates.
        if !record
            || !valid
            || !d.batteries.is_empty()
            || matches!(
                source,
                GaugeKind::VoltageOnly | GaugeKind::StatusOnly | GaugeKind::Bars
            )
            || !d.level.is_empty()
            || self.query.is_none_or(|q| !(0..=300).contains(&(t - q)))
        {
            s.segment = None;
        } else {
            let mode = self.conserving || self.supplement.is_some_and(|v| v.1);
            let span = if continuous && source == s.source {
                s.segment.filter(|(m, _, _)| *m == mode)
            } else {
                None
            };
            let (_, begin, initial) = span.unwrap_or((mode, t, d.percent));
            let elapsed = t - begin;
            let drop = initial - d.percent;
            s.segment = Some((mode, begin, initial));
            if d.percent > previous_pct || previous_pct - d.percent > 5 || !continuous {
                s.segment = Some((mode, t, d.percent));
            } else if elapsed >= 1800 {
                let day = self.days.entry(t / DAY).or_default();
                let i = mode as usize;
                day.seconds[i] = day.seconds[i].saturating_add(elapsed as u32);
                day.loss[i] = day.loss[i].saturating_add(drop as u32);
                s.closed = Some((mode, begin, initial, previous_pct));
                s.segment = Some((mode, t, d.percent));
            }
        }
        s.last = t;
        s.pct = d.percent;
        s.source = source;
        s.level.clone_from(&d.level);
        s.part = parts;
    }
    fn cadence(&mut self, base: Duration, effective: Duration) {
        self.base_interval = Some(base.as_secs());
        let interval = Some(effective.as_secs());
        let conserving = effective > base;
        if self.interval != interval || self.conserving != conserving {
            self.trace.segment = None;
        }
        self.interval = interval;
        self.conserving = conserving;
    }
    fn learned(&self, t: i64, policy: PowerPolicy) -> u64 {
        let base = u64::from(policy.idle_interval_sec);
        let s = &self.trace;
        if policy.mode != Mode::Adaptive || !(0..=300).contains(&(t - s.last)) {
            return base;
        }
        // Stable percentages alone are not proof that a device will tell
        // us when it starts charging. Only stretch beyond the idle minimum
        // with a recent, continuous, independent stream of battery messages.
        if s.passive_streak < 5 || s.last_passive.is_none_or(|p| !(0..=60).contains(&(t - p))) {
            return base;
        }
        let span = s.last - s.start;
        let factor = if s.stable >= 20 && span >= 3600 {
            4
        } else if s.stable >= 10 && span >= 900 {
            2
        } else {
            1
        };
        (base * factor).min(120)
    }
    fn report(&self, t: i64) -> Option<Value> {
        let mut totals = [0u64; 6];
        for (_, counts) in self.bins.range(t / BIN - DAY / BIN + 1..=t / BIN) {
            for (sum, v) in totals.iter_mut().zip(counts) {
                *sum += u64::from(*v);
            }
        }
        let mut seconds = [0u64; 2];
        let mut loss = [0u64; 2];
        for (_, day) in self.days.range(t / DAY - 29..=t / DAY) {
            for i in 0..2 {
                seconds[i] += u64::from(day.seconds[i]);
                loss[i] += u64::from(day.loss[i]);
            }
        }
        if totals.iter().all(|v| *v == 0) && seconds == [0, 0] {
            return None;
        }
        let hours = seconds.map(|v| v as f64 / 3600.0);
        let rate = |i: usize| (hours[i] >= 6.0 && loss[i] >= 3).then(|| loss[i] as f64 / hours[i]);
        Some(json!({
            "active":totals[0],"failed":totals[1],"passive":totals[2],
            "cached":totals[3],"skipped":totals[4],"wakeRisk":totals[5],
            "lastQuery":self.query.filter(|q| *q <= t),
            "transport":self.transport,"screen":self.screen,
            "baseIntervalSec":self.base_interval.filter(|_|totals[0]>0),
            "intervalSec":self.interval.filter(|_|totals[0]>0),
            "supplementalMs":self.supplement.map(|v|v.0),
            "supplementalPaused":self.supplement.is_some_and(|v|v.1),
            "conserving":self.conserving && totals[0]>0,
            "rule":self.rule,
            "comparison":{"normalHours":hours[0],"idleHours":hours[1],
                          "normalRate":rate(0),"idleRate":rate(1)}
        }))
    }
}
impl Book {
    fn entry(&mut self, key: &str) -> Option<&mut Meter> {
        if key.is_empty()
            || key.len() > 1024
            || (self.meters.len() >= LIMIT && !self.meters.contains_key(key))
        {
            return None;
        }
        self.dirty = true;
        Some(self.meters.entry(key.to_string()).or_default())
    }
}
pub fn observe(key: &str, event: Event) {
    if crate::screen::paused() && matches!(event, Event::Failed | Event::Query) {
        return;
    }
    if matches!(event, Event::Passive) {
        crate::hid::traffic::passive(key, false);
    }
    if let Some(m) = book().entry(key) {
        m.event(event, now())
    }
}
pub(crate) fn remote_event(key: &str) {
    crate::hid::traffic::passive(key, true);
    if let Some(m) = book().entry(key) {
        m.event(Event::Passive, now())
    }
}
pub(crate) fn broadcast(key: &str, at: std::time::Instant) {
    {
        let mut b = book();
        let Some(m) = b.entry(key) else { return };
        if m.trace.broadcast.is_some_and(|old| at <= old) {
            return;
        }
        m.trace.broadcast = Some(at);
        m.event(Event::Passive, now());
    }
    crate::hid::traffic::passive(key, true);
}
fn source(d: &Device) -> (GaugeKind, Option<u8>) {
    if !d.live() || d.replayed {
        (GaugeKind::Unknown, None)
    } else if d.voltage_only {
        (GaugeKind::VoltageOnly, None)
    } else if let Some(options) = &d.calibration {
        (options.reported_level, options.resolution)
    } else {
        let profile = crate::hid::models::device_power(d);
        (profile.settings.reported_level, profile.step_percent)
    }
}
pub(crate) fn sample(d: &Device, t: i64) {
    if d.current_battery_report() && !d.replayed && d.key != crate::windows_devices::host::KEY {
        crate::screen::live(&d.key);
    }
    let rule = crate::hid::custom::power_rule(d);
    let source = source(d);
    let mut b = book();
    let record = b.recording;
    if let Some(m) = b.entry(&d.key) {
        if rule.is_some() {
            if m.rule != rule {
                m.trace.charge_run = None;
            }
            m.rule = rule;
        }
        m.observe_report(d, t, record, source)
    }
}
pub(crate) fn charge_gap(d: &Device, low: i32, target: i32) -> Option<Duration> {
    book()
        .meters
        .get(&d.key)?
        .trace
        .charge_run
        .as_ref()?
        .gap(d, now(), low, target)
}
/// Input collections can be polled via GET_INPUT_REPORT or be entirely
/// interrupt driven. Never slow a passive stream on descriptor type alone.
pub(crate) fn uses_input_snapshot(key: &str) -> bool {
    book().meters.get(key).is_some_and(|m| m.input_snapshot)
}
pub(crate) fn input_snapshot(key: &str, available: bool) {
    let mut b = book();
    if !available && !b.meters.contains_key(key) {
        return;
    }
    if let Some(m) = b.entry(key) {
        if m.input_snapshot && !available {
            m.conserving = false;
            m.interval = None;
            m.trace.segment = None;
        }
        m.input_snapshot = available;
    }
}
pub(crate) fn deferred(key: &str, base: Duration) {
    if let Some(m) = book().entry(key)
        && m.deferred.is_none_or(|at| at.elapsed() >= base)
    {
        m.deferred = Some(std::time::Instant::now());
        m.event(Event::Skipped, now());
    }
}
pub(crate) fn changing(key: &str) -> bool {
    book()
        .meters
        .get(key)
        .is_some_and(|m| m.trace.changing(now()))
}
pub(crate) fn minor_change(key: &str) -> bool {
    book()
        .meters
        .get(key)
        .is_some_and(|m| m.trace.minor_change(now()))
}
pub(crate) fn learned(key: &str, policy: PowerPolicy) -> u64 {
    book()
        .meters
        .get(key)
        .map_or(u64::from(policy.idle_interval_sec), |m| {
            m.learned(now(), policy)
        })
}
/// A scheduled scan and an independent receiver listener can coexist.
/// Changing either schedule ends the current discharge comparison segment.
pub(crate) fn supplement(key: &str, state: Option<(u16, bool)>) {
    let mut b = book();
    if let Some(m) = b.meters.get_mut(key)
        && m.supplement != state
    {
        m.supplement = state;
        m.trace.segment = None;
        b.dirty = true;
    }
}
pub fn cadence(key: &str, base: Duration, effective: Duration) {
    crate::hid::traffic::cadence(key, effective);
    let mut b = book();
    if let Some(m) = b.entry(key) {
        m.cadence(base, effective);
    }
}
pub fn report(key: &str) -> Option<Value> {
    let mut summary = book().meters.get(key)?.report(now())?;
    if let Some(v) = crate::hid::traffic::snapshot(key) {
        summary["transport"] = json!(v);
    }
    summary["screen"] = json!(crate::screen::summary(key));
    Some(summary)
}
fn read(dir: &Path) -> BTreeMap<String, Meter> {
    let file = dir.join(FILE);
    let mut entries: BTreeMap<String, Meter> =
        if file.metadata().is_ok_and(|m| m.len() <= 16 * 1024 * 1024) {
            std::fs::read(file)
                .ok()
                .and_then(|v| serde_json::from_slice(&v).ok())
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };
    let t = now();
    entries.retain(|key, m| {
        m.prune(t);
        key.len() <= 1024 && (!m.bins.is_empty() || !m.days.is_empty())
    });
    entries.into_iter().take(LIMIT).collect()
}
pub fn start(record: bool) {
    let mut b = book();
    if b.started {
        return;
    }
    let mut hints = Vec::new();
    if record {
        b.meters = read(&crate::monitor::data_dir());
        for (key, m) in &mut b.meters {
            if let Some(hint) = m.idle_hint.take() {
                hints.push((key.clone(), hint));
            }
            m.transport = None;
            m.screen = None;
            m.conserving = false;
            m.supplement = None;
            m.interval = None;
        }
    }
    b.started = true;
    b.recording = record;
    // Never hold the energy lock while entering traffic. Counters and
    // physical attachment state belong to the previous process.
    drop(b);
    for (key, hint) in hints {
        crate::hid::traffic::restore_hint(&key, hint);
    }
}
impl Book {
    fn reconnect(&mut self, old: &str, new: &str) {
        let Some(previous) = self.meters.remove(old) else {
            return;
        };
        let current = self.meters.entry(new.to_owned()).or_default();
        // Only persisted counts are additive. A live transport, deferral,
        // input state or idle streak belongs to its current Windows handle.
        fn add<const N: usize>(a: &mut [u32; N], b: [u32; N]) {
            for (v, delta) in a.iter_mut().zip(b) {
                *v = v.saturating_add(delta);
            }
        }
        for (time, counts) in previous.bins {
            add(current.bins.entry(time).or_default(), counts);
        }
        for (date, day) in previous.days {
            let now = current.days.entry(date).or_default();
            add(&mut now.seconds, day.seconds);
            add(&mut now.loss, day.loss);
        }
        current.query = current.query.max(previous.query);
        self.dirty = true;
        self.saved = 0;
    }
}

pub(crate) fn reconnect(old: &str, new: &str) {
    crate::hid::traffic::forget_hints(Some(old));
    book().reconnect(old, new);
}

pub(crate) fn forget(key: Option<&str>) {
    crate::screen::forget(key);
    crate::hid::traffic::forget_hints(key);
    let mut b = book();
    if let Some(k) = key {
        b.meters.remove(k);
    } else {
        b.meters.clear()
    }
    b.saved = 0;
    b.dirty = true;
}
pub(crate) fn persist(dir: &Path, record: bool, force: bool) -> std::io::Result<()> {
    let t = now();
    let data = {
        let mut b = book();
        if !b.started || dir != crate::monitor::data_dir() {
            return Ok(());
        }
        if b.recording != record {
            b.recording = record;
            b.meters.clear();
            b.saved = 0;
            b.dirty = true;
            drop(b);
            crate::hid::traffic::forget_hints(None);
            b = book();
            if b.recording != record {
                return Ok(());
            }
        }
        if !record {
            if force || b.saved == 0 {
                if let Err(e) = std::fs::remove_file(dir.join(FILE))
                    && e.kind() != std::io::ErrorKind::NotFound
                {
                    return Err(e);
                }
                b.saved = t;
            }
            return Ok(());
        }
        if !b.dirty || (!force && (0..60).contains(&(t - b.saved))) {
            return Ok(());
        }
        b.meters.retain(|_, m| {
            m.prune(t);
            !m.bins.is_empty() || !m.days.is_empty() || m.trace.last > 0
        });
        b.dirty = false;
        b.saved = t;
        let mut entries = b.meters.clone();
        drop(b);
        for (k, m) in &mut entries {
            m.transport = crate::hid::traffic::snapshot(k);
            m.idle_hint = crate::hid::traffic::checkpoint(k);
            m.screen = crate::screen::summary(k);
        }
        entries
    };
    let result = crate::monitor::save(&dir.join(FILE), &data);
    if result.is_err() {
        book().dirty = true;
    }
    result
}
/// The local AI process reads the last monitor checkpoint. Omit device paths,
/// addresses, personal aliases and any raw samples from the response.
pub fn all() -> Value {
    let t = now();
    let b = book();
    let from_disk;
    let running = b.started;
    let entries = if b.started {
        &b.meters
    } else {
        drop(b);
        from_disk = read(&crate::monitor::data_dir());
        &from_disk
    };
    let summaries: Vec<_> = entries
        .iter()
        .filter_map(|(k, m)| {
            let mut item = m.report(t)?;
            if running {
                item["screen"] = json!(crate::screen::summary(k));
                item["transport"] = json!(crate::hid::traffic::snapshot(k));
            }
            use sha2::{Digest, Sha256};
            item["device"] = json!(format!("{:x}", Sha256::digest(k.as_bytes()))[..16].to_owned());
            Some(item)
        })
        .collect();
    json!({"devices":summaries,"windowHours":24,"bucketMinutes":5,"comparisonDays":30,"checkpointSeconds":60})
}
#[cfg(test)]
mod tests {
    use super::*;
    fn raw(percent: i32) -> Device {
        Device {
            key: "trace".into(),
            percent,
            ..Default::default()
        }
    }

    #[test]
    fn adjacent_reversals_do_not_keep_an_idle_receiver_urgent_forever() {
        for kind in ["mouse", "keyboard"] {
            let mut meter = Meter::default();
            for (time, pct, since) in [
                (0, 61, None),
                (62, 62, Some(62)),
                (124, 61, Some(62)),
                (186, 62, Some(62)),
                (248, 61, Some(62)),
                (310, 60, Some(310)),
                (372, 61, Some(310)),
                (434, 64, Some(434)),
                (496, 63, Some(496)),
                (746, 63, Some(496)),
                (808, 64, Some(808)),
            ] {
                let d = Device {
                    via: crate::hid::WIRELESS.into(),
                    kind: kind.into(),
                    input_id: Some((1, 2)),
                    ..raw(pct)
                };
                meter.observe_level(&d, DAY + time, true, GaugeKind::Percentage);
                assert_eq!(meter.trace.changed, since.map(|s| DAY + s));
                assert_eq!(meter.trace.pct, pct);
                assert_eq!(meter.trace.last, DAY + time);
            }
        }
    }

    #[test]
    fn idle_hints_are_local_and_an_unreadable_hint_does_not_erase_counters() {
        let mut m = Meter::default();
        m.event(Event::Query, DAY);
        let mut doc = json!(m);
        assert!(doc.get("idle_hint").is_none());
        doc["idle_hint"] = json!({"pair":[1,2],"kind":"mouse","at":DAY,"route":"local-only"});
        let m: Meter = serde_json::from_value(doc.clone()).unwrap();
        assert!(m.idle_hint.is_some());
        let summary = m.report(DAY).unwrap();
        assert_eq!(summary["active"], 1);
        assert!(!summary.to_string().contains("local-only"));
        doc["idle_hint"] = json!({"version":"unsupported"});
        let m: Meter = serde_json::from_value(doc).unwrap();
        assert!(m.idle_hint.is_none());
        assert_eq!(m.report(DAY).unwrap()["active"], 1);
    }

    #[test]
    fn minor_steps_do_not_mask_a_larger_change_or_consecutive_drops() {
        for kind in ["keyboard", "mouse"] {
            let mut m = Meter::default();
            for (second, value, minor) in [
                (0, 60, false),
                (10, 61, true),
                (40, 60, true),
                (50, 59, false),
                (80, 60, false),
                (100, 55, false),
                (120, 56, false),
                (219, 56, false),
                (220, 56, true),
                (240, 56, false),
            ] {
                let d = Device {
                    kind: kind.into(),
                    input_id: Some((1, 2)),
                    via: crate::hid::WIRELESS.into(),
                    ..raw(value)
                };
                m.observe_level(&d, DAY + second, true, GaugeKind::Percentage);
                assert_eq!(
                    m.trace.minor_change(DAY + second),
                    minor,
                    "{kind} at {second}"
                );
                assert_eq!(m.trace.pct, value);
            }
        }
    }

    #[test]
    fn important_changes_and_uncertain_sources_keep_priority_across_a_reversal() {
        for cause in [
            "charging", "low", "source", "part", "unknown", "level", "other",
        ] {
            let mut meter = Meter::default();
            let mut d = Device {
                via: crate::hid::WIRELESS.into(),
                input_id: Some((1, 2)),
                kind: "keyboard".into(),
                ..raw(54)
            };
            meter.observe_level(&d, DAY, true, GaugeKind::Percentage);
            d.percent = 55;
            meter.observe_level(&d, DAY + 60, true, GaugeKind::Percentage);
            d.percent = 54;
            let mut source = GaugeKind::Percentage;
            match cause {
                "charging" => d.charging = true,
                "low" => d.low_signal = true,
                "source" => source = GaugeKind::VoltageOnly,
                "part" => d.batteries.push(crate::Component {
                    percent: 54,
                    ..Default::default()
                }),
                "unknown" => d.input_id = None,
                "level" => d.level = "Low".into(),
                _ => d.kind = "headset".into(),
            }
            meter.observe_level(&d, DAY + 120, true, source);
            assert_eq!(meter.trace.changed, Some(DAY + 120), "{cause}");
            assert!(meter.trace.adjacent_step.is_none());
            assert!(!meter.trace.minor_change(DAY + 120), "{cause}");
            d.charging = false;
            d.low_signal = false;
            d.percent = 55;
            meter.observe_level(&d, DAY + 175, true, source);
            assert!(!meter.trace.minor_change(DAY + 175), "{cause}");
        }
    }

    #[test]
    fn changing_voltage_source_at_an_equal_display_value_breaks_stability() {
        let mut meter = Meter::default();
        for i in 0..=30 {
            let at = DAY + i * 30;
            meter.event(Event::Passive, at);
            meter.sample(&raw(55), at, true);
        }
        assert_eq!(meter.learned(DAY + 900, PowerPolicy::default()), 60);
        let estimate = Device {
            voltage_only: true,
            ..raw(55)
        };
        meter.sample(&estimate, DAY + 930, true);
        assert_eq!(meter.learned(DAY + 930, PowerPolicy::default()), 30);
        assert_eq!(meter.trace.changed, Some(DAY + 930));
        meter.sample(&raw(55), DAY + 960, true);
        assert_eq!(meter.trace.stable, 0);
    }

    #[test]
    fn removing_a_component_on_a_status_only_packet_invalidates_adaptive_cadence() {
        let mut meter = Meter::default();
        let mut d = raw(55);
        for name in ["A", "B"] {
            d.batteries.push(crate::Component {
                name: name.into(),
                percent: 55,
                ..Default::default()
            });
        }
        for i in 0..=30 {
            let at = DAY + i * 30;
            meter.event(Event::Passive, at);
            meter.sample(&d, at, true);
        }
        assert_eq!(meter.learned(DAY + 900, PowerPolicy::default()), 60);
        let mut r: crate::windows_devices::Reception = serde_json::from_value(json!({
            "state":"received",
            "samples":[{"name":"A","source":"BLE","raw":55,"at":DAY+900}]
        }))
        .unwrap();
        assert!(r.mark_repeats(&r.clone()));
        d.reception = Some(r);
        d.batteries.pop();
        meter.sample(&d, DAY + 930, true);
        assert_eq!(meter.learned(DAY + 930, PowerPolicy::default()), 30);
        assert_eq!(meter.trace.last, DAY + 900);
        assert_eq!(meter.trace.changed, Some(DAY + 930));
    }

    #[test]
    fn communication_comparison_excludes_declared_non_percentage_inputs() {
        use crate::battery::options::{GaugeKind, Options};
        for kind in [
            GaugeKind::Bars,
            GaugeKind::StatusOnly,
            GaugeKind::VoltageOnly,
        ] {
            let mut meter = Meter::default();
            let mut d = raw(60);
            d.calibration = Some(
                Options {
                    reported_level: kind,
                    ..Default::default()
                }
                .into(),
            );
            for i in 0..=30 {
                meter.event(Event::Query, DAY + 60 * i);
                meter.sample(&d, DAY + 60 * i, true);
            }
            let report = meter.report(DAY + 1800).unwrap();
            assert_eq!(report["active"], 31);
            assert_eq!(report["comparison"]["normalHours"], 0.0, "{kind:?}");
        }
    }

    #[test]
    fn same_second_correction_replaces_only_the_latest_discharge_endpoint() {
        for charged in [false, true] {
            let mut meter = Meter::default();
            for i in 0..=60 {
                meter.event(Event::Query, DAY + 60 * i);
                meter.sample(
                    &raw(if i < 30 {
                        62
                    } else if i == 60 {
                        57
                    } else {
                        60
                    }),
                    DAY + 60 * i,
                    true,
                );
            }
            assert_eq!(meter.days[&1].loss[0], 5);
            let correction = Device {
                charging: charged,
                ..raw(60)
            };
            for _ in 0..2 {
                meter.sample(&correction, DAY + 3600, true);
                assert_eq!(meter.days[&1].loss[0], 2);
                assert_eq!(meter.days[&1].seconds[0], if charged { 1800 } else { 3600 });
            }
        }
    }

    #[test]
    fn cache_only_window_reports_reuse_without_implying_active_queries() {
        let mut meter = Meter::default();
        meter.event(Event::Query, DAY);
        meter.event(Event::Cached, 2 * DAY);
        meter.event(Event::Cached, 2 * DAY + 1);
        let v = meter.report(2 * DAY + BIN).unwrap();
        assert_eq!(v["cached"], 2);
        assert_eq!(v["active"], 0);
        assert!(v["intervalSec"].is_null() && v["comparison"]["normalRate"].is_null());
        assert!(meter.report(3 * DAY).is_none());
    }

    #[test]
    fn clock_rollback_does_not_publish_a_future_query_in_an_older_window() {
        let mut m = Meter::default();
        m.event(Event::Passive, DAY);
        m.event(Event::Query, DAY + BIN);
        let report = m.report(DAY).unwrap();
        assert_eq!(report["passive"], 1);
        assert_eq!(report["active"], 0);
        assert!(report["lastQuery"].is_null());
        assert_eq!(m.report(DAY + BIN).unwrap()["lastQuery"], DAY + BIN);
    }

    #[test]
    fn sleeping_breaks_the_passive_streak_but_not_broadcast_deduplication() {
        let key = "energy-test-dedup-sleep";
        let at = std::time::Instant::now();
        broadcast(key, at);
        sample(
            &Device {
                key: key.into(),
                asleep: true,
                ..raw(50)
            },
            now(),
        );
        broadcast(key, at);
        assert_eq!(report(key).unwrap()["passive"], 1);
        assert_eq!(book().meters[key].trace.passive_streak, 0);
        broadcast(key, at + Duration::from_millis(1));
        assert_eq!(report(key).unwrap()["passive"], 2);
        let link = serde_json::to_value(crate::hid::traffic::snapshot(key)).unwrap();
        assert_eq!(link["bluetooth"], true);
        assert_eq!(link["idleStats"]["passiveReports"], 2);
        forget(Some(key));
    }

    #[test]
    fn cadence_changes_restart_comparisons_even_inside_the_same_power_mode() {
        for conserving in [true, false] {
            let mut m = Meter::default();
            let cadence_at = |m: &mut Meter, seconds| {
                let base = if conserving { 15 } else { seconds };
                m.cadence(Duration::from_secs(base), Duration::from_secs(seconds));
            };
            cadence_at(&mut m, 30);
            m.event(Event::Query, 1000);
            m.sample(&raw(87), 1000, true);
            cadence_at(&mut m, 30);
            assert!(m.trace.segment.is_some());
            cadence_at(&mut m, 45);
            assert!(m.trace.segment.is_none());
        }
    }

    #[test]
    fn ordinal_changes_break_stability_even_when_the_sorting_weight_is_unchanged() {
        for pair in [false, true] {
            let mut meter = Meter::default();
            let mut d = raw(50);
            if pair {
                d.batteries.push(crate::Component {
                    name: "A".into(),
                    percent: 50,
                    ..Default::default()
                });
            }
            for (at, level) in [(100, "2/4"), (130, "2/4"), (160, "Normal")] {
                if pair {
                    d.batteries[0].level = level.into();
                } else {
                    d.level = level.into();
                }
                meter.sample(&d, at, true);
                assert_eq!(meter.trace.stable, u32::from(at == 130));
            }
            assert_eq!(meter.trace.changed, Some(160));
        }
    }

    #[test]
    fn stable_reports_ignore_part_order_and_unavailable_residue_but_observe_live_cells() {
        let mut m = Meter::default();
        let mut d = raw(60);
        d.batteries = vec![
            crate::Component {
                name: "A".into(),
                percent: 60,
                ..Default::default()
            },
            crate::Component {
                name: "B".into(),
                percent: 70,
                ..Default::default()
            },
            crate::Component {
                name: "C".into(),
                percent: 3,
                online: false,
                charging: true,
                low_signal: true,
                ..Default::default()
            },
        ];
        m.sample(&d, 1000, true);
        d.batteries.swap(0, 1);
        d.batteries[2].percent = 99;
        m.sample(&d, 1030, true);
        assert_eq!(m.trace.changed, None);
        assert_eq!(m.trace.stable, 1);
        d.batteries[0].percent = 69;
        m.sample(&d, 1060, true);
        assert_eq!(m.trace.changed, Some(1060));
        d.batteries[0].full = true;
        m.sample(&d, 1090, true);
        assert_eq!(m.trace.stable, 0);
        d.batteries[0].full = false;
        d.batteries[0].charging = true;
        m.sample(&d, 1120, true);
        assert_eq!(m.trace.changed, Some(1120));
    }

    #[test]
    fn failed_queries_and_full_readings_break_energy_learning_spans() {
        let mut m = Meter::default();
        for t in 1001..1007 {
            m.event(Event::Passive, t);
        }
        m.event(Event::Query, 1010);
        m.sample(&raw(98), 1010, true);
        assert!(m.trace.segment.is_some());
        m.event(Event::Failed, 1011);
        assert!(m.trace.segment.is_none());
        assert_eq!(m.trace.passive_streak, 0);
        for full in [false, true] {
            let mut d = raw(100);
            d.full = full;
            d.inferred_full = !full;
            m.sample(&d, 1020, true);
            m.sample(&d, 1030, true);
            assert_eq!(m.trace.stable, 0);
            assert!(m.trace.segment.is_none());
        }
    }

    #[test]
    fn supplemental_intervals_do_not_replace_the_inventory_cadence() {
        let key = "energy-test-two-clocks";
        observe(key, Event::Query);
        cadence(key, Duration::from_secs(60), Duration::from_secs(60));
        supplement(key, Some((5000, false)));
        let before = report(key).unwrap();
        assert_eq!(before["intervalSec"], 60);
        assert_eq!(before["supplementalMs"], 5000);
        assert_eq!(before["supplementalPaused"], false);
        supplement(key, Some((5000, true)));
        let paused = report(key).unwrap();
        assert_eq!(paused["supplementalPaused"], true);
        assert_eq!(paused["intervalSec"], 60);
        supplement(key, None);
        assert!(report(key).unwrap()["supplementalMs"].is_null());
    }
    #[test]
    fn passive_evidence_and_fresh_stable_reports_are_both_required() {
        let mut m = Meter::default();
        let policy = PowerPolicy::default();
        let t = 100000;
        for i in 0..=120 {
            let at = t + i * 30;
            m.sample(&raw(70), at, true);
        }
        assert_eq!(m.learned(t + 3600, policy), 30, "no independent stream");
        for i in 1..=5 {
            m.event(Event::Passive, t + 3600 + 10 * i);
            m.sample(&raw(70), t + 3600 + 10 * i, true);
        }
        assert_eq!(m.learned(t + 3650, policy), 120);
        assert_eq!(
            m.learned(
                t + 3650,
                PowerPolicy {
                    mode: Mode::Fixed,
                    idle_interval_sec: 48,
                    ..policy
                }
            ),
            48
        );
        assert_eq!(m.learned(t + 3711, policy), 30, "passive reports stopped");
        m.sample(&raw(69), t + 3651, true);
        assert_eq!(m.learned(t + 3651, policy), 30);
        assert_eq!(m.trace.changed, Some(t + 3651));
        assert_eq!(m.trace.pct, 69);
    }
    #[test]
    fn sleeping_then_query_is_only_a_temporal_correlation() {
        let mut m = Meter::default();
        let asleep = Device {
            asleep: true,
            ..raw(50)
        };
        for i in 0..4 {
            let t = 2000 + 10 * i;
            m.sample(&asleep, t, false);
            m.event(Event::Query, t + 1);
            match i {
                1 => m.event(Event::Passive, t + 2),
                2 => m.event(Event::Failed, t + 2),
                _ => {}
            }
            m.sample(&raw(50), t + if i == 3 { 8 } else { 3 }, false);
        }
        let report = m.report(2099).unwrap();
        assert_eq!(report["wakeRisk"], 1);
        assert_eq!(report["active"], 4);
        assert_eq!(report["passive"], 1);
        assert_eq!(report["failed"], 1);
        assert!(m.report(2100 + DAY).is_none());
    }
    #[test]
    fn discharge_segments_never_cross_charging_gaps_or_strategy_changes() {
        let mut m = Meter::default();
        let start = DAY;
        for mode in [false, true] {
            m.conserving = mode;
            for i in 0..=360 {
                let t = start + (mode as i64) * 21660 + i * 60;
                m.event(Event::Query, t);
                m.sample(
                    &raw(95 - (i / 60) as i32 * if mode { 2 } else { 1 }),
                    t,
                    true,
                );
            }
        }
        let end = start + 43260;
        let report = m.report(end).unwrap();
        assert_eq!(report["comparison"]["normalRate"], 1.0);
        assert_eq!(report["comparison"]["idleRate"], 2.0);
        for i in 0..=45 {
            let t = end + i * 60 + 3600;
            m.event(Event::Query, t);
            let mut d = raw(50 - (i / 5) as i32);
            match i % 5 {
                0 => d.charging = true,
                1 => d.cached_at = Some(t - 1),
                2 => d.asleep = true,
                3 => d.replayed = true,
                _ => d.batteries.push(Default::default()),
            }
            m.sample(&d, t, true);
        }
        assert_eq!(
            report["comparison"],
            m.report(end + 6300).unwrap()["comparison"]
        );
        let loaded: Meter = serde_json::from_slice(&serde_json::to_vec(&m).unwrap()).unwrap();
        assert_eq!(loaded.trace.last, 0);
        assert_eq!(
            loaded.report(end + 6300).unwrap()["comparison"],
            report["comparison"]
        );
        assert!(loaded.report(end + 31 * DAY).is_none());
    }
    #[test]
    fn new_state_and_partial_history_cannot_claim_savings() {
        let mut m = Meter::default();
        for i in 0..=60 {
            m.event(Event::Query, 100000 + i * 60);
            m.sample(&raw(90 - (i / 10) as i32), 100000 + i * 60, true);
        }
        let r = m.report(103600).unwrap();
        assert_eq!(r["comparison"]["normalHours"], 1.0);
        assert!(r["comparison"]["normalRate"].is_null());
        assert!(r["comparison"]["idleRate"].is_null());
        for i in 1..60 {
            m.sample(&raw(60), 103600 + i * 60, false);
        }
        assert_eq!(m.report(107200).unwrap()["comparison"], r["comparison"]);
    }
    #[test]
    fn hid_timing_defaults_keep_portable_rules_and_revisions_stable() {
        let legacy = json!({"mode":"adaptive","idleIntervalSec":30});
        let implicit: PowerPolicy = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(implicit, PowerPolicy::default());
        assert!(implicit.prefer_activity);
        assert_eq!(implicit.idle_watch, IdleWatch::Auto);
        assert_eq!(implicit.charge_watch, ChargeWatch::Auto);
        assert_eq!(implicit.first_reply_extra_ms, 0);
        let mut explicit = legacy.clone();
        explicit["preferActivity"] = json!(true);
        explicit["idleWatch"] = json!("auto");
        explicit["chargeWatch"] = json!("auto");
        explicit["firstReplyExtraMs"] = json!(0);
        let policy: PowerPolicy = serde_json::from_value(explicit).unwrap();
        assert_eq!(policy, implicit);
        assert_eq!(json!(policy), legacy);
        let mut configured = legacy;
        configured["preferActivity"] = json!(false);
        configured["chargeWatch"] = json!("scheduled");
        configured["firstReplyExtraMs"] = json!(1000);
        for (name, watch) in [("timed", IdleWatch::Timed), ("events", IdleWatch::Events)] {
            configured["idleWatch"] = json!(name);
            let policy: PowerPolicy = serde_json::from_value(configured.clone()).unwrap();
            assert_eq!(policy.idle_watch, watch);
            assert_eq!(policy.charge_watch, ChargeWatch::Scheduled);
            assert_eq!(json!(policy), configured);
        }
    }
    #[test]
    fn policy_rejects_unknown_modes_out_of_range_and_incomplete_files() {
        for p in [
            json!({"mode":"always","idleIntervalSec":30}),
            json!({"mode":"adaptive","idleIntervalSec":121}),
            json!({"mode":"fixed","idleIntervalSec":2}),
            json!({"mode":"fixed"}),
            json!({"mode":"normal","idleIntervalSec":3,"extra":true}),
            json!({"mode":"adaptive","idleIntervalSec":30,"preferActivity":1}),
            json!({"mode":"adaptive","idleIntervalSec":30,"preferActivity":"false"}),
            json!({"mode":"adaptive","idleIntervalSec":30,"idleWatch":"always"}),
            json!({"mode":"adaptive","idleIntervalSec":30,"idleWatch":null}),
            json!({"mode":"adaptive","idleIntervalSec":30,"idleWatch":{"events":null}}),
            json!({"mode":"adaptive","idleIntervalSec":30,"chargeWatch":"timed"}),
            json!({"mode":"adaptive","idleIntervalSec":30,"chargeWatch":"Scheduled"}),
            json!({"mode":"adaptive","idleIntervalSec":30,"chargeWatch":null}),
            json!({"mode":"adaptive","idleIntervalSec":30,"chargeWatch":true}),
            json!({"mode":"adaptive","idleIntervalSec":30,"chargeWatch":{"scheduled":null}}),
            json!({"mode":"adaptive","idleIntervalSec":30,"firstReplyExtraMs":1001}),
            json!({"mode":"adaptive","idleIntervalSec":30,"firstReplyExtraMs":-1}),
            json!({"mode":"adaptive","idleIntervalSec":30,"firstReplyExtraMs":1.5}),
        ] {
            assert!(serde_json::from_value::<PowerPolicy>(p).is_err());
        }
    }
}
