//! Compact, local observations. Decisions never feed back into the input statistics.
mod adaptive;
mod anchors;
mod charge;
mod curve;
mod rate;
use super::{SESSION, calibration::Profile};
use charge::ChargeRun;
pub(super) use charge::Phase;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
struct Window(VecDeque<u16>);
impl Window {
    const LIMIT: usize = 17;
    fn push(&mut self, x: u16) {
        while self.0.len() >= Self::LIMIT {
            self.0.pop_front();
        }
        self.0.push_back(x);
    }
    fn median(&self, min: usize) -> Option<i64> {
        if self.0.len() < min {
            return None;
        }
        let mut data = self.0.clone();
        let mid = data.len() / 2;
        Some(i64::from(
            *data.make_contiguous().select_nth_unstable(mid).1,
        ))
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Sample {
    pub time: i64,
    pub raw: i32,
    pub mv: i32,
    pub charging: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejected_curve: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_curve: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_delta: Option<i32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hardware_low: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rebased: bool,
    pub candidate: i32,
    pub display: i32,
    pub reason: Reason,
    #[serde(default)]
    pub phase: Phase,
    #[serde(default)]
    pub calibrated: bool,
    #[serde(default)]
    pub voltage_only: bool,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(flatten)]
    sample: Sample,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    raw_level: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    level: String,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Reason {
    Initial,
    Report,
    Calibration,
    ConfirmRise,
    ConfirmDip,
    ConfirmDrop,
    SourceChange,
    UnplugTransition,
    VoltageRecovery,
    PlugTransition,
    Reacquired,
    ExplicitFull,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Stats {
    last_seen: i64,
    identity: BTreeMap<String, String>,
    changed_at: Option<i64>,
    pub(super) hardware: Option<(u16, u16)>,
    scale: String,
    intervals: Window,
    steps: Window,
    // A later packet in the same second can invalidate the most recent
    // drop. Keep only the item it displaced, not a copy of the window.
    #[serde(skip)]
    latest_drop: Option<(i64, Option<u16>)>,
    rebounds: Window,
    wake_rises: Window,
    plug_jumps: Window,
    voltage_changes: Window,
    voltage: curve::Voltage,
    anchors: anchors::Anchors,
    adaptive: adaptive::Model,
    configured: crate::battery::options::Options,
    voltage_source: bool,
    samples: u64,
    raw_rises: u64,
    candidate_rises: u64,
    voltage_dips: u64,
    wake_samples: u64,
    correction_count: u64,
    charge_stops: Window,
    displayed_rises: u64,
    charge_edges: u64,
    unplug_edges: u64,
    held: u64,
    max_raw_jump: u8,
    max_display_jump: u8,
    recent: VecDeque<Entry>,
    charge_steps: Window,
    step_times: Window,
    false_tops: Window,
    fallbacks: u64,
    has_full_signal: bool,
    rates: rate::Rates,
    rejected_drops: u64,
    source_holds: u64,
    #[serde(skip)]
    run: Option<ChargeRun>,
    #[serde(skip)]
    previous: Option<Sample>,
    #[serde(skip)]
    before: Option<Sample>,
    #[serde(skip)]
    asleep: bool,
}
#[derive(Default)]
pub(super) struct Policy {
    pub cadence: i64,
    pub exact_percentage: bool,
    pub step: i32,
    pub noise: i32,
    pub voltage_noise: i32,
    pub sag_delay: Option<i64>,
    pub trusted_direction: bool,
    pub recovered: bool,
    pub plug_jump: i32,
    pub has_signal: bool,
    pub charge_step: Option<i32>,
    pub step_seconds: i64,
    pub top_delay: i64,
    pub unplug_jump: i32,
    drain_seconds: Option<i64>,
    charge_seconds: Option<i64>,
}
impl Policy {
    pub fn check_drop(&self, base: Sample, s: Sample, elapsed: i64) -> Option<Reason> {
        let points = base.display - s.candidate;
        if base.charging && !s.charging {
            return (points >= self.unplug_jump).then_some(Reason::UnplugTransition);
        }
        if !s.charging {
            if s.calibrated != base.calibrated || s.voltage_only != base.voltage_only {
                return Some(Reason::SourceChange);
            }
            if (s.calibrated || s.voltage_only)
                && (s.raw == base.raw || s.voltage_only)
                && s.mv > 0
                && base.mv > s.mv
            {
                return Some(Reason::ConfirmDip);
            }
        } else if !base.charging || base.display == 100 {
            // Never retain a false charging plateau.
            return None;
        }
        // For an untrained cell only intercept large discontinuities.
        // A learned step is normal, even for a coarse percentage gauge.
        let unexpected = self.drain_seconds.is_some_and(|sec| {
            points >= (self.step * 2).max(4) && elapsed * 3 < sec * i64::from(points)
        });
        (unexpected || points > self.step.max(9)).then_some(Reason::ConfirmDrop)
    }
    pub fn abrupt_charge(&self, points: i32, elapsed: i64) -> bool {
        self.charge_step.is_some_and(|step| {
            points >= (step * 3).max(6)
                && (elapsed < self.step_seconds
                    || self
                        .charge_seconds
                        .is_some_and(|sec| elapsed * 3 < sec * i64::from(points)))
        })
    }
}
impl Stats {
    // A reported percentage and a converted voltage may use the same
    // transport, label and range. Keep hardware identity, never transfer
    // a learned step size, timing model or a display hold between them.
    pub(super) fn change_source(&mut self, voltage_only: bool, profile: &Profile) -> bool {
        use super::options::GaugeKind::{Bars, StatusOnly};
        let ordinal = |kind| matches!(kind, Bars | StatusOnly);
        if self.samples == 0
            || (self.voltage_source == voltage_only
                && ordinal(self.configured.reported_level)
                    == ordinal(profile.settings.reported_level))
        {
            return false;
        }
        *self = Self {
            hardware: self.hardware,
            identity: std::mem::take(&mut self.identity),
            scale: std::mem::take(&mut self.scale),
            has_full_signal: self.has_full_signal,
            ..Default::default()
        };
        true
    }
    pub(super) fn identify(&mut self, identity: Option<&str>, now: i64) -> bool {
        let Some((domain, token)) = identity.and_then(|v| v.split_once('=')) else {
            return false;
        };
        if domain.is_empty() || token.is_empty() || domain.len() > 24 || token.len() > 64 {
            return false;
        }
        if let Some(prior) = self.identity.get(domain) {
            if prior == token {
                return false;
            }
            // A different instance of the same product must never inherit the
            // preceding cell's learned thresholds, endpoint votes or display holds.
            *self = Self {
                scale: std::mem::take(&mut self.scale),
                changed_at: Some(now),
                ..Default::default()
            };
        }
        if self.identity.len() < 8 {
            self.identity.insert(domain.into(), token.into());
        }
        self.changed_at == Some(now)
    }
    // A prior sample can challenge a single wake dip, never supply a new
    // percentage or extend its own lifetime. Do not cross a curve/scale change.
    pub(super) fn wake_baseline(
        &self,
        p: &Profile,
        now: i64,
        raw: i32,
        candidate: i32,
    ) -> Option<Sample> {
        if !self.same_calibration(p) || self.scale != "Percent" {
            return None;
        }
        let old = self.recent.back()?.sample;
        (old.calibrated
            && !old.voltage_only
            && !old.charging
            && !old.hardware_low
            && old.raw == raw
            && (1..=6 * 3600).contains(&now.saturating_sub(old.time))
            && (0..=100).contains(&old.display)
            && old.display - candidate >= super::LARGE_SHIFT
            && old.display == old.candidate
            && p.estimate(old.mv)
                .is_some_and(|v| v.abs_diff(old.display) <= 3))
        .then_some(old)
    }
    pub(super) fn baseline_changed(&self, now: i64) -> bool {
        self.changed_at == Some(now)
    }
    fn resolution(&self) -> i32 {
        (self.steps.median(4).unwrap_or(1).clamp(1, 50) as i32)
            .max(i32::from(self.configured.resolution.unwrap_or(1)))
    }
    pub fn policy(&self, p: &Profile) -> Policy {
        let estimate = |w: &Window| w.median(4).unwrap_or(0) as i32;
        Policy {
            exact_percentage: self.numeric()
                && !matches!(
                    p.settings.reported_level,
                    super::options::GaugeKind::CoarsePercentage
                        | super::options::GaugeKind::VoltageOnly
                ),
            cadence: self
                .intervals
                .median(5)
                .or(p.sample_seconds.map(i64::from))
                .unwrap_or(0)
                .clamp(0, 600),
            step: self
                .steps
                .median(4)
                .or(p.step_percent.map(i64::from))
                .unwrap_or(1)
                .clamp(1, 50) as i32,
            noise: estimate(&self.rebounds)
                .max(estimate(&self.wake_rises))
                .clamp(0, 4),
            sag_delay: self.voltage.sag_delay(),
            trusted_direction: self.trusted_direction(),
            recovered: self.voltage.recovered(self.last_seen),
            voltage_noise: self
                .voltage
                .discharging
                .median(4)
                .unwrap_or_else(|| i64::from(estimate(&self.voltage_changes)))
                .clamp(0, 50) as i32,
            plug_jump: estimate(&self.plug_jumps).clamp(0, 25),
            unplug_jump: self.charge_stops.median(4).unwrap_or(10).clamp(4, 10) as i32,
            drain_seconds: self.rates.live_drain_seconds(),
            charge_seconds: self.rates.charge_seconds(),
            step_seconds: self.step_times.median(4).unwrap_or(0),
            charge_step: self.charge_steps.median(4).map(|v| v.clamp(1, 20) as i32),
            top_delay: self
                .false_tops
                .0
                .iter()
                .max()
                .map_or(30, |v| (i64::from(*v) + 10).clamp(30, 180)),
            has_signal: p
                .charge_signal
                .unwrap_or(self.charge_edges > 0 && self.unplug_edges > 0),
        }
    }
    fn record_drop(&mut self, at: i64, step: u16) {
        let prior = if self.steps.0.len() >= Window::LIMIT {
            self.steps.0.front().copied()
        } else {
            None
        };
        self.latest_drop = Some((at, prior));
        self.steps.push(step);
    }
    fn count_decision(&mut self, s: Sample, add: bool) {
        let update = |n: &mut u64| {
            *n = if add {
                n.saturating_add(1)
            } else {
                n.saturating_sub(1)
            };
        };
        match s.reason {
            Reason::Reacquired => update(&mut self.correction_count),
            Reason::ConfirmDip => update(&mut self.voltage_dips),
            Reason::SourceChange => update(&mut self.source_holds),
            _ => {}
        }
        if s.display != s.candidate {
            update(&mut self.held);
        }
    }
    pub fn record(&mut self, s: Sample, raw_level: String, level: String) {
        // A missing packet can clear the transition baseline inside the
        // same second. Deduplicate against the recorded gauge itself.
        if let Some(last) = self.recent.back_mut().filter(|e| e.sample.time == s.time) {
            let old = last.sample;
            // A second notification may correct the gauge inside the same
            // timestamp second. Keep one observation and no zero-length step.
            if self.previous.is_none()
                || s.raw != old.raw
                || s.mv != old.mv
                || s.charging != old.charging
                || s.hardware_low != old.hardware_low
                || s.candidate != old.candidate
                || s.display != old.display
                || s.phase != old.phase
                || last.raw_level != raw_level
                || last.level != level
            {
                *last = Entry {
                    sample: s,
                    raw_level,
                    level,
                };
                self.count_decision(old, false);
                self.count_decision(s, true);
                if (old.raw != s.raw || s.charging || s.phase == Phase::Confirmed)
                    && let Some((at, prior)) = self.latest_drop.take()
                    && at == s.time
                {
                    self.steps.0.pop_back();
                    if let Some(value) = prior {
                        self.steps.0.push_front(value);
                    }
                }
                self.previous = Some(s);
                self.before = None;
                self.rates.pause();
                self.adaptive.pause(true);
                self.anchors.pause();
                self.voltage.pause();
            }
            return;
        }
        self.samples = self.samples.saturating_add(1);
        self.last_seen = s.time;
        self.count_decision(s, true);
        let measured = self.numeric() && !s.voltage_only;
        let old = self.previous.replace(s);
        let wake = std::mem::take(&mut self.asleep);
        if let Some(step) = self
            .rates
            .observe(old, s, wake, measured, self.intervals.median(5))
        {
            self.record_drop(s.time, step);
        }
        if let Some(o) = old.filter(|o| (1..SESSION).contains(&s.time.saturating_sub(o.time))) {
            let change = s.raw - o.raw;
            if !wake
                && matches!(
                    o.reason,
                    Reason::ConfirmDrop
                        | Reason::ConfirmDip
                        | Reason::UnplugTransition
                        | Reason::SourceChange
                )
                && s.candidate >= o.display
                && s.charging == o.charging
            {
                self.rejected_drops = self.rejected_drops.saturating_add(1);
            }
            let show = s.display - o.display;
            if wake {
                self.wake_samples = self.wake_samples.saturating_add(1);
                if measured && !o.charging && !s.charging {
                    self.wake_rises.push(change.max(0) as u16);
                }
            } else {
                self.intervals.push((s.time - o.time) as u16);
                if s.charging && !o.charging {
                    self.charge_edges = self.charge_edges.saturating_add(1);
                    if measured {
                        self.plug_jumps.push(change.max(0) as u16);
                    }
                } else if !s.charging && o.charging {
                    self.unplug_edges = self.unplug_edges.saturating_add(1);
                    if measured {
                        self.charge_stops.push(change.unsigned_abs() as u16);
                    }
                } else if !s.charging
                    && measured
                    && s.phase != Phase::Confirmed
                    && o.phase != Phase::Confirmed
                {
                    if s.mv > 0 && o.mv > 0 && change == 0 {
                        self.voltage_changes
                            .push(s.mv.abs_diff(o.mv).min(500) as u16);
                    }
                    if let Some(b) = self.before
                        && !b.charging
                        && o.raw > b.raw
                        && s.raw <= b.raw
                    {
                        self.rebounds.push((o.raw - b.raw) as u16);
                    }
                }
            }
            if measured && !o.charging && !s.charging {
                if change > 0 {
                    self.raw_rises = self.raw_rises.saturating_add(1);
                }
                if s.candidate > o.candidate {
                    self.candidate_rises = self.candidate_rises.saturating_add(1);
                }
                if show > 0 {
                    self.displayed_rises = self.displayed_rises.saturating_add(1);
                }
                self.max_raw_jump = self.max_raw_jump.max(change.unsigned_abs() as u8);
                self.max_display_jump = self.max_display_jump.max(show.unsigned_abs() as u8);
            }
            self.before = if wake { None } else { Some(o) };
        } else {
            self.before = None;
        }
        // Retain the newest eight packets verbatim. Older plateaus have
        // less diagnostic value than the samples either side of a transition.
        self.recent.truncate(32);
        if self.recent.len() == 32 {
            let redundant = (1..24).find(|&i| {
                let a = &self.recent[i - 1];
                let b = &self.recent[i];
                let c = &self.recent[i + 1];
                let same = |x: &Entry| {
                    x.sample.raw == b.sample.raw
                        && x.sample.display == b.sample.display
                        && x.sample.charging == b.sample.charging
                        && x.sample.phase == b.sample.phase
                        && x.level == b.level
                        && x.sample.calibrated == b.sample.calibrated
                        && x.sample.candidate.abs_diff(b.sample.candidate) <= 1
                };
                same(a) && same(c)
            });
            self.recent.remove(redundant.unwrap_or(0));
        }
        self.recent.push_back(Entry {
            sample: s,
            raw_level,
            level,
        });
    }
    fn reset(&mut self, disconnected: bool) {
        self.adaptive.pause(!disconnected);
        self.anchors.pause();
        self.voltage.pause();
        self.rates.pause();
        self.run = None;
        self.previous = None;
        self.before = None;
        self.asleep = false;
    }
}
#[derive(Default, Serialize)]
#[serde(transparent)]
pub(crate) struct Study(BTreeMap<String, BTreeMap<String, Stats>>);

impl<'de> Deserialize<'de> for Study {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut devices = BTreeMap::<String, BTreeMap<String, Stats>>::deserialize(d)?;
        // Older studies used a flat ten-second minimum for the whole step.
        // Recheck paired observations before either median can guide a poll.
        for stats in devices.values_mut().flat_map(BTreeMap::values_mut) {
            let steps = std::mem::take(&mut stats.charge_steps).0;
            let times = std::mem::take(&mut stats.step_times).0;
            if steps.len() != times.len() {
                continue;
            }
            for (step, seconds) in steps.into_iter().zip(times) {
                if charge::valid_step(i64::from(step), i64::from(seconds)) {
                    stats.charge_steps.push(step);
                    stats.step_times.push(seconds);
                }
            }
        }
        Ok(Self(devices))
    }
}

impl Study {
    pub(crate) fn reconnect(&mut self, old: &str, new: &str) {
        if let Some(parts) = self.0.remove(old) {
            let target = self.0.entry(new.to_owned()).or_default();
            for (part, mut stats) in parts {
                // Do not measure a discharge or a step across pairing time.
                stats.reset(true);
                target.insert(part, stats);
            }
        }
    }
    // A product ID or firmware revision alone cannot identify a physical
    // unit across processes. Never expose the local identity in CLI output.
    fn scan_sample(stats: &Stats, d: &crate::Device, now: i64) -> Option<Sample> {
        let (domain, token) = d.battery_identity.as_deref()?.split_once('=')?;
        let e = stats.recent.back()?;
        let s = e.sample;
        (domain.ends_with(":s")
            && !token.is_empty()
            && stats.identity.get(domain).is_some_and(|id| id == token)
            && stats.hardware.is_some()
            && stats.hardware == d.input_id.or(d.usb_id)
            && d.batteries.is_empty()
            && d.level.is_empty()
            && stats.numeric()
            && s.voltage_only == d.voltage_only
            && e.level.is_empty()
            && e.raw_level.is_empty()
            && (0..=100).contains(&s.display)
            && (0..=100).contains(&s.raw)
            && (0..1800).contains(&now.saturating_sub(s.time))
            && stats.same_calibration(&crate::hid::models::device_power(d)))
        .then_some(s)
    }

    pub(crate) fn last_verified(&self, d: &crate::Device, now: i64) -> Option<(i32, i64)> {
        let stats = self.0.get(&d.key)?.get("")?;
        Self::scan_sample(stats, d, now).map(|s| (s.display, s.time))
    }

    pub(crate) fn retain_scan_matches(&mut self, devices: &[crate::Device], now: i64) {
        self.0.retain(|key, parts| {
            let Some(d) = devices.iter().find(|d| &d.key == key) else {
                return false;
            };
            parts.retain(|name, stats| {
                name.is_empty() && Self::scan_sample(stats, d, now).is_some()
            });
            !parts.is_empty()
        });
    }

    // A saved display value alone cannot establish the previous input. Only
    // resume recent evidence from this battery. A held recovery retains its
    // displayed baseline, never the unconfirmed candidate or a running timer.
    pub(super) fn accepted_before_restart(
        &self,
        key: &str,
        display: i32,
        seen: i64,
    ) -> Option<Sample> {
        let stats = self.0.get(key)?.get("")?;
        if !stats.numeric() {
            return None;
        }
        let raw = stats.recent.back()?.sample.raw;
        stats
            .recent
            .iter()
            .rev()
            .take_while(|e| {
                let s = e.sample;
                e.level.is_empty()
                    && e.raw_level.is_empty()
                    && (0..=120).contains(&seen.saturating_sub(s.time))
                    && !s.charging
                    && !s.voltage_only
                    && s.display == display
                    && s.raw == raw
                    && (0..=100).contains(&s.raw)
                    && (0..=65535).contains(&s.mv)
                    && !matches!(s.reason, Reason::ExplicitFull)
            })
            .map(|e| e.sample)
            .find(|s| {
                s.candidate == display
                    || (s.reason == Reason::VoltageRecovery
                        && s.calibrated
                        && s.candidate > display
                        && s.candidate <= 100)
            })
    }
    pub(crate) fn unresolved_curve(&self, key: &str, part: &str) -> bool {
        self.0
            .get(key)
            .and_then(|parts| parts.get(part))
            .is_some_and(Stats::unresolved)
    }
    pub(crate) fn replaced(&self, key: &str, part: &str, now: i64) -> bool {
        self.0
            .get(key)
            .and_then(|parts| parts.get(part))
            .is_some_and(|s| s.changed_at == Some(now))
    }
    pub(crate) fn rebased(&self, key: &str, part: &str, now: i64) -> bool {
        self.0
            .get(key)
            .and_then(|parts| parts.get(part))
            .and_then(|s| s.recent.back())
            .is_some_and(|e| e.sample.time == now && e.sample.rebased)
    }
    pub(crate) fn gauge(&self, key: &str, part: &str, now: i64) -> Option<i32> {
        let stats = self.0.get(key)?.get(part)?;
        let sample = stats.recent.back()?.sample;
        (sample.time == now
            && stats.numeric()
            && !sample.voltage_only
            && (0..=100).contains(&sample.raw))
        .then_some(sample.raw)
    }
    // History uses learned transitions as corroboration, never as new observations.
    pub(crate) fn runtime_hint(&self, key: &str, part: &str) -> (Option<i64>, Option<i64>) {
        self.0
            .get(key)
            .and_then(|parts| parts.get(part))
            .map(|s| (s.rates.live_drain_seconds(), s.steps.median(4)))
            .unwrap_or_default()
    }
    pub fn clear(&mut self, key: Option<&str>) {
        if let Some(k) = key {
            self.0.remove(k);
        } else {
            self.0.clear();
        }
    }
    pub(super) fn status_only(&mut self, key: &str, c: &crate::Component, interrupted: bool) {
        if let Some(stats) = self.0.get_mut(key).and_then(|parts| parts.get_mut(&c.name)) {
            stats.has_full_signal |= c.full_signal || c.full;
            stats.observe_flags(c.charging, c.full && c.full_signal, c.low_signal);
            if interrupted {
                stats.reset(false);
            }
        }
    }
    pub(super) fn missing_level(&mut self, key: &str) {
        if let Some(parts) = self.0.get_mut(key) {
            for stats in parts.values_mut() {
                stats.reset(false);
            }
        }
    }
    pub fn reset_part(&mut self, key: &str, name: &str, disconnected: bool) {
        if let Some(stats) = self.0.get_mut(key).and_then(|parts| parts.get_mut(name)) {
            stats.reset(disconnected);
        }
    }
    pub fn pause(&mut self, key: &str, sleeping: bool) {
        if let Some(parts) = self.0.get_mut(key) {
            for stats in parts.values_mut() {
                if sleeping {
                    stats.rates.pause();
                    stats.adaptive.pause(true);
                    stats.anchors.pause();
                    stats.run = None;
                    stats.asleep = true;
                } else {
                    stats.reset(true);
                }
            }
        }
    }
    pub(super) fn stats(&mut self, key: &str, part: &str, scale: &str, now: i64) -> &mut Stats {
        if self.0.len() >= 512
            && !self.0.contains_key(key)
            && let Some(k) = self
                .0
                .iter()
                .min_by_key(|(_, v)| v.values().map(|s| s.last_seen).max())
                .map(|(k, _)| k.clone())
        {
            self.0.remove(&k);
        }
        let parts = self.0.entry(key.to_owned()).or_default();
        if parts.len() >= 16 && !parts.contains_key(part) {
            parts.clear();
        }
        let stats = parts.entry(part.to_owned()).or_default();
        if stats.scale != scale || !(0..30 * 86400).contains(&now.saturating_sub(stats.last_seen)) {
            let preserve = stats.scale == scale && stats.adaptive.current(now);
            stats.adaptive.pause(true);
            *stats = Stats {
                has_full_signal: stats.has_full_signal
                    && (0..30 * 86400).contains(&now.saturating_sub(stats.last_seen)),
                adaptive: if preserve {
                    std::mem::take(&mut stats.adaptive)
                } else {
                    Default::default()
                },
                hardware: stats.hardware,
                identity: std::mem::take(&mut stats.identity),
                configured: stats.configured.clone(),
                voltage_source: stats.voltage_source,
                voltage: if preserve {
                    stats.voltage.retire()
                } else {
                    Default::default()
                },
                scale: scale.into(),
                ..Default::default()
            };
        }
        stats
    }
    pub fn prune(&mut self, now: i64) {
        self.0.retain(|_, parts| {
            for s in parts.values_mut() {
                s.voltage.prune(now);
                s.anchors.prune(now);
                s.adaptive.prune(now);
                s.recent
                    .retain(|v| (0..30 * 86400).contains(&now.saturating_sub(v.sample.time)));
            }
            parts.retain(|_, s| {
                s.adaptive.current(now)
                    || (0..30 * 86400).contains(&now.saturating_sub(s.last_seen))
            });
            !parts.is_empty()
        });
    }
    pub(crate) fn measurements(&self, pair: (u16, u16)) -> serde_json::Value {
        let mut rows = Vec::new();
        let mut group = 0;
        for (key, parts) in &self.0 {
            if !parts.values().any(|p| p.hardware == Some(pair)) {
                continue;
            }
            group += 1;
            for row in self.select(Some(key))["batteries"]
                .as_array()
                .into_iter()
                .flatten()
            {
                let Some(part) = row["part"].as_str().and_then(|n| parts.get(n)) else {
                    continue;
                };
                if part.hardware != Some(pair) {
                    continue;
                }
                let mut row = row.clone();
                row["group"] = serde_json::json!(group);
                row.as_object_mut().unwrap().remove("device");
                row.as_object_mut().unwrap().remove("part");
                rows.push(row);
                if rows.len() == 16 {
                    break;
                }
            }
            if rows.len() == 16 {
                break;
            }
        }
        serde_json::json!(rows)
    }
    pub(crate) fn replay_inputs(&self, key: &str, now: i64) -> Vec<serde_json::Value> {
        self.0.get(key).into_iter().flat_map(|parts|parts.iter()).filter_map(|(name,stats)|{
            let s=stats.previous.filter(|s|s.time==now)?;
            Some(serde_json::json!({"part":name,"reported":(!s.voltage_only&&stats.numeric()).then_some(s.raw),
                "baseCurve":s.base_curve,"localDelta":s.local_delta.unwrap_or(0),"candidate":s.candidate,"display":s.display,"reason":s.reason}))
        }).collect()
    }
    pub fn report(&self) -> serde_json::Value {
        self.select(None)
    }
    pub fn select(&self, filter: Option<&str>) -> serde_json::Value {
        let mut rows = Vec::new();
        for (key, parts) in &self.0 {
            if filter.is_some_and(|k| k != key) {
                continue;
            }
            for (part, s) in parts {
                if s.recent.is_empty() && s.samples > 0 {
                    continue;
                }
                let step = s.resolution();
                let mut options = serde_json::json!(s.configured);
                options.as_object_mut().unwrap().remove("curve");
                let checks = s.anchors.report(step);
                let gauge = if s.voltage_source {
                    "voltageOnly"
                } else if !s.numeric() {
                    "ordinal"
                } else if checks["winner"] == "reported" {
                    "supported"
                } else if checks["winner"] == "voltageCurve" {
                    "conflict"
                } else if step >= 5
                    || s.configured.reported_level == super::options::GaugeKind::CoarsePercentage
                {
                    "coarse"
                } else if s.rebounds.median(4).is_some_and(|m| m >= 3)
                    || s.plug_jumps.median(4).is_some_and(|m| m >= 10)
                {
                    "unstable"
                } else {
                    "learning"
                };
                rows.push(serde_json::json!({"device":key,"part":part,"scale":s.scale,"samples":s.samples,
                "adaptive":s.adaptive_report(),"voltage":s.voltage.report(),"curveAssessment":s.curve_assessment(),"baselineChangedAt":s.changed_at,"calibration":options,"anchors":checks,"gauge":gauge,
                "medianSampleSec":s.intervals.median(5),"medianDrop":s.steps.median(4),
                "drainSeconds":s.rates.drain_seconds(),"chargeSeconds":s.rates.charge_seconds(),
                "rejectedDrops":s.rejected_drops,"sourceHolds":s.source_holds,
                "medianRebound":s.rebounds.median(4),"medianWakeRise":s.wake_rises.median(4),
                "medianPlugJump":s.plug_jumps.median(4),"medianVoltageChangeMv":s.voltage_changes.median(4),
                "medianUnplugShift":s.charge_stops.median(4),"wakeSamples":s.wake_samples,"reacquired":s.correction_count,"voltageDipsHeld":s.voltage_dips,"lastSeen":s.last_seen,"plugged":s.charge_edges,"unplugged":s.unplug_edges,
                "nonCharging":{"rawRises":s.raw_rises,"candidateRises":s.candidate_rises,"displayedRises":s.displayed_rises,"maxRawJump":s.max_raw_jump,"maxDisplayJump":s.max_display_jump},
                "chargeStep":s.charge_steps.median(4),"stepSeconds":s.step_times.median(4),"plateauSec":s.plateau_secs(),"falseTops":s.fallbacks,"fullSignal":s.has_full_signal,"held":s.held,"recent":s.recent}));
            }
        }
        serde_json::json!({"batteries":rows})
    }
}
