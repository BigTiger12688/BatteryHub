//! Observed samples and estimates based on BatteryHub's history_model.h,
//! runtime_estimate.h, charge_estimate.h and battery_intelligence.cpp.
//! Timestamps are UTC Unix seconds. No device polling or disk I/O occurs here.

use crate::Device;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

mod chart;
pub use chart::{CHART_LIMIT, CHART_WINDOWS, ChartPoint};
mod cycles;
mod forecast;
mod habits;
mod trend;
const MODEL_WINDOW: i64 = 730 * DAY;
pub use forecast::Forecast;
const HOUR: i64 = 3_600;
const DAY: i64 = 24 * HOUR;
const RETENTION: i64 = 30 * DAY;
const MAX_GAP: i64 = 4 * HOUR;
const MAX_AGE: i64 = 3 * HOUR;
const MIN_CHARGE_POINTS: usize = 3;
const MIN_CHARGE_MINUTES: i64 = 10;
const MIN_CHARGE_RISE: i32 = 3;
const MAX_CHARGE_POINT_AGE: i64 = 1800;
const MAX_SAMPLES: usize = 16_000;
const MAX_SESSIONS: usize = 500;
// Cap JSON keys and the number of per-battery summaries as well.
const MAX_DEVICES: usize = 256;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct History {
    series: BTreeMap<String, Series>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Series {
    // Samples belong to the user's chart even after a battery change. Never
    // feed an older cell's chart back into a new cell's short term baseline.
    #[serde(default)]
    model_start: i64,
    // The chart outlives the model. Never reuse an old unit's last point.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    awaiting_sample: bool,
    #[serde(default)]
    unresolved_curve: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trend: Option<trend::Trend>,
    #[serde(default, skip_serializing_if = "cycles::Cycles::empty")]
    cycles: cycles::Cycles,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    habits: Option<habits::Habits>,
    #[serde(default)]
    samples: VecDeque<Point>,
    #[serde(default)]
    sessions: VecDeque<Session>,
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    capacity: VecDeque<Capacity>,
    #[serde(skip)]
    charge_points: VecDeque<(i64, i32)>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    interrupted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending_gap: Option<GapReason>,
    #[serde(skip)]
    last_observed: Option<Point>,
    #[serde(skip)]
    learned: (Option<i64>, Option<i64>),
}

/// The most restrictive boundary since the last saved observation. A radio
/// interruption must never hide evidence of a cable, cell or source change.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum GapReason {
    Cached,
    RadioSilent,
    Sleeping,
    Timeout,
    Offline,
    MissingPart,
    Charge,
    Source,
    Replacement,
    Paused,
    SystemPause,
    LongGap,
    Correction,
    #[serde(other)]
    Unknown,
}

impl GapReason {
    fn soft(self) -> bool {
        self.priority() <= Self::RadioSilent.priority()
    }

    // A sequence of status reports before the next real sample is one gap.
    // Do not upgrade an uncertain timeout to a confirmed sleep, or allow
    // retries to oscillate between reasons and continually dirty the file.
    fn priority(self) -> u8 {
        match self {
            Self::Sleeping => 0,
            Self::Cached => 1,
            Self::RadioSilent | Self::Timeout => 2,
            Self::Offline
            | Self::MissingPart
            | Self::Paused
            | Self::SystemPause
            | Self::LongGap
            | Self::Unknown => 3,
            Self::Charge | Self::Source | Self::Correction => 4,
            Self::Replacement => 5,
        }
    }
}

#[derive(Debug, Default, Copy, Clone, Serialize, Deserialize)]
pub struct Point {
    pub time: i64,
    pub percent: i32,
    pub charging: bool,
    /// Break the line immediately before this point.
    pub gap: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gap_reason: Option<GapReason>,
    /// Set on a copy for rendering only. Never trust a stored bridge flag
    /// and never use a guide line to train a model or infer a measurement.
    #[serde(skip_deserializing, skip_serializing_if = "std::ops::Not::not")]
    pub bridge: bool,
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize)]
pub struct Session {
    pub start: i64,
    pub end: i64,
    pub from: i32,
    pub to: i32,
    pub completed: bool,
    pub active: bool,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Summary {
    pub forecast: Forecast,
    pub points: Vec<Point>,
    pub count: usize,
    pub min: Option<i32>,
    pub max: Option<i32>,
    pub latest: Option<i32>,
    pub change: Option<i32>,
    pub percent_per_hour: Option<f64>,
    pub remaining_hours: Option<f64>,
    /// Average extrapolated runtime of a full battery, not time until full.
    pub full_hours: Option<f64>,
    pub minutes_to_full: Option<i32>,
    /// Most recent first.
    pub sessions: Vec<Session>,
    pub capacity: Vec<Capacity>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Capacity {
    pub time: i64,
    pub design: u32,
    pub full: u32,
    pub health: u32,
}

fn valid_key(key: &str) -> bool {
    !key.is_empty() && !key.contains('\0') && key.encode_utf16().count() <= 256
}

fn valid_time(time: i64) -> bool {
    (946_684_800..=4_102_444_800).contains(&time)
}

// Use the same upper bound as the time-to-full fit (five points/minute).
// A discontinuity is still a real observation, never a charging slope.
fn abrupt_charge_rise(points: i32, seconds: i64) -> bool {
    points > 1 && i64::from(points) * 12 > seconds
}

fn charging_session(d: &Device) -> bool {
    if d.batteries.is_empty() {
        d.charging
    } else {
        d.batteries
            .iter()
            .any(|c| d.contributes(c) && c.charging && !c.full)
    }
}

impl Series {
    fn mark_gap(&mut self, reason: GapReason) -> bool {
        if self
            .pending_gap
            .is_some_and(|old| old.priority() >= reason.priority())
        {
            return false;
        }
        self.pending_gap = Some(reason);
        true
    }

    /// Track the endpoints at poll resolution, even if a chart sample isn't due.
    /// Do not force a disk write for every poll during a long charge.
    fn observe_charge(&mut self, d: &Device, now: i64) -> bool {
        // The same independent completion signal drives alerts and history.
        // Stopping near the upper end of a gauge does not prove completion.
        let completed = crate::alerts::fully_charged(d);
        let charging = charging_session(d);
        let mut changed = false;
        if let Some(last) = self.sessions.back_mut().filter(|s| s.active) {
            if now - last.end > MAX_GAP {
                last.active = false;
                self.charge_points.clear();
                changed = true;
            } else {
                if d.percent < last.to || now - last.end > MAX_CHARGE_POINT_AGE {
                    self.charge_points.clear();
                }
                last.end = now;
                last.to = d.percent;
                last.completed |= completed;
                last.active = charging;
                changed = !charging;
            }
            if !last.active && last.end - last.start < 60 {
                self.sessions.pop_back();
            }
        }
        if !charging {
            self.charge_points.clear();
        } else if !self.sessions.back().is_some_and(|s| s.active) {
            self.charge_points.clear();
            self.sessions.push_back(Session {
                start: now,
                end: now,
                from: d.percent,
                to: d.percent,
                completed,
                active: true,
            });
            changed = true;
        }
        if charging && d.batteries.is_empty() {
            let points = &mut self.charge_points;
            if let Some(&(at, last)) = points.back() {
                // Repeated reports are not independent increases. A plug spike
                // or a long plateau cannot supply the rate for the next rise.
                if now - at > MAX_CHARGE_POINT_AGE || abrupt_charge_rise(d.percent - last, now - at)
                {
                    points.clear();
                } else if d.percent == last {
                    return changed;
                } else if now == at {
                    points.pop_back();
                }
            }
            points.push_back((now, d.percent));
            if points.len() > 32 {
                points.pop_front();
            }
        }
        changed
    }

    fn current_charge(&self, now: i64, pct: i32) -> Option<&Session> {
        self.sessions
            .back()
            .filter(|s| s.active && (0..=MAX_AGE).contains(&(now - s.end)) && s.to == pct)
    }

    fn minutes_to_full(&self, now: i64) -> Option<i32> {
        let session = self.sessions.back().filter(|s| s.active)?;
        let points = &self.charge_points;
        let &(time, level) = points.front()?;
        let &(at, _) = points.back()?;
        let elapsed = session.end - time;
        let rise = session.to - level;
        if session.to >= 100
            || points.len() < MIN_CHARGE_POINTS
            || elapsed < MIN_CHARGE_MINUTES * 60
            || rise < MIN_CHARGE_RISE
            || !(0..=MAX_CHARGE_POINT_AGE).contains(&now.saturating_sub(at))
        {
            return None;
        }
        // The first and second half must independently support the slope.
        // Ignore sub-percent rounding, but abstain on a plateau or taper.
        let (middle, value) = points[points.len() / 2];
        let fraction = (middle - time) as f64 / elapsed as f64;
        let expected = f64::from(rise) * fraction;
        if !(0.15..=0.85).contains(&fraction)
            || (f64::from(value - level) - expected).abs() > (f64::from(rise) * 0.2).max(1.)
        {
            return None;
        }
        let rate = f64::from(rise) * 60.0 / elapsed as f64;
        let minutes = (f64::from(100 - session.to) / rate).round() as i32;
        ((0.1..=5.0).contains(&rate) && minutes <= 1440).then_some(minutes)
    }

    fn last_seen(&self) -> i64 {
        self.samples
            .back()
            .map_or(0, |p| p.time)
            .max(self.sessions.back().map_or(0, |s| s.end))
    }

    // The model can contain polls newer than the last point written to the
    // chart, including after a restart when last_observed is unavailable.
    fn last_reading(&self) -> i64 {
        self.last_seen()
            .max(self.last_observed.map_or(0, |p| p.time))
            .max(self.trend.as_ref().map_or(0, trend::Trend::last_reading))
    }
}

impl History {
    pub(crate) fn distinct_lifetimes(&self, old: &str, new: &str) -> bool {
        let last = self
            .series
            .iter()
            .filter(|(k, _)| forecast::owner(k) == old)
            .filter_map(|(_, s)| s.samples.back().map(|p| p.time))
            .max();
        let first = self
            .series
            .iter()
            .filter(|(k, _)| forecast::owner(k) == new)
            .filter_map(|(_, s)| s.samples.front().map(|p| p.time))
            .min();
        last.zip(first).is_none_or(|(a, b)| a < b)
    }

    /// A re-pair is an observation gap, not a discharge, charge or cell
    /// replacement. Keep the longitudinal model and the chart of every part.
    pub(crate) fn reconnect(&mut self, old: &str, new: &str) -> bool {
        let keys: Vec<_> = self
            .series
            .keys()
            .filter(|k| forecast::owner(k) == old)
            .cloned()
            .collect();
        if keys.is_empty() || old == new {
            return false;
        }
        self.pause_device(old);
        self.pause_device(new);
        for key in keys {
            let Some(mut past) = self.series.remove(&key) else {
                continue;
            };
            let target = format!("{new}{}", &key[old.len()..]);
            if let Some(mut recent) = self.series.remove(&target) {
                if let Some(first) = recent.samples.front_mut() {
                    first.gap = true;
                    first.gap_reason = Some(GapReason::Offline);
                }
                // Device changes and restarts must not invent samples.
                past.samples.append(&mut recent.samples);
                past.samples.make_contiguous().sort_by_key(|p| p.time);
                past.sessions.append(&mut recent.sessions);
                past.sessions.make_contiguous().sort_by_key(|p| p.start);
                past.capacity.append(&mut recent.capacity);
                past.capacity.make_contiguous().sort_by_key(|p| p.time);
                if past.model_start == 0
                    && past.trend.is_none()
                    && past.cycles.empty()
                    && past.habits.is_none()
                {
                    past.model_start = recent.model_start;
                    past.cycles = recent.cycles;
                    past.trend = recent.trend;
                    past.habits = recent.habits;
                    past.unresolved_curve = recent.unresolved_curve;
                }
            }
            self.series.insert(target, past);
        }
        true
    }
    // The chart and the longitudinal model have separate retention policies.
    // Use borrowed snapshots to avoid copying a month's samples at each save.
    pub(crate) fn snapshots(&self) -> (impl Serialize + '_, impl Serialize + '_) {
        #[derive(Serialize)]
        struct File<T> {
            series: BTreeMap<String, T>,
        }
        #[derive(Serialize)]
        struct Chart<'a> {
            model_start: i64,
            samples: &'a VecDeque<Point>,
            sessions: &'a VecDeque<Session>,
            capacity: &'a VecDeque<Capacity>,
            interrupted: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            pending_gap: Option<GapReason>,
            awaiting_sample: bool,
        }
        #[derive(Serialize)]
        struct Model<'a> {
            model_start: i64,
            awaiting_sample: bool,
            unresolved_curve: bool,
            cycles: &'a cycles::Cycles,
            habits: &'a Option<habits::Habits>,
            trend: &'a Option<trend::Trend>,
        }
        let mut chart = BTreeMap::new();
        let mut models = BTreeMap::new();
        for (key, s) in &self.series {
            if !s.samples.is_empty() || !s.sessions.is_empty() || !s.capacity.is_empty() {
                chart.insert(
                    key.clone(),
                    Chart {
                        model_start: s.model_start,
                        samples: &s.samples,
                        sessions: &s.sessions,
                        capacity: &s.capacity,
                        interrupted: s.interrupted,
                        pending_gap: s.pending_gap,
                        awaiting_sample: s.awaiting_sample,
                    },
                );
            }
            if s.trend.is_some() || s.habits.is_some() || !s.cycles.empty() {
                models.insert(
                    key.clone(),
                    Model {
                        model_start: s.model_start,
                        awaiting_sample: s.awaiting_sample,
                        unresolved_curve: s.unresolved_curve,
                        cycles: &s.cycles,
                        habits: &s.habits,
                        trend: &s.trend,
                    },
                );
            }
        }
        (File { series: chart }, File { series: models })
    }
    pub(crate) fn restore_models(&mut self, models: Self) {
        for (key, data) in models.series {
            let s = self.series.entry(key).or_default();
            // A replacement that reports bars may never supply a numeric chart
            // point. Older model files lack awaiting_sample, so also accept
            // ordinal evidence strictly newer than the replacement itself.
            if data.model_start < s.model_start
                || (s.awaiting_sample
                    && !data.awaiting_sample
                    && data.model_start == s.model_start
                    && data
                        .trend
                        .as_ref()
                        .and_then(trend::Trend::ordinal_at)
                        .is_none_or(|at| at <= s.model_start))
            {
                continue;
            }
            // The model is saved before the chart. A crash between these
            // writes must not restore a previous unit's gauge or active charge.
            if data.model_start > s.model_start && valid_time(data.model_start) {
                s.pause_for(GapReason::Source);
                s.awaiting_sample = data.awaiting_sample
                    || s.samples.back().is_some_and(|p| p.time < data.model_start);
            }
            s.model_start = data.model_start;
            s.unresolved_curve = data.unresolved_curve;
            s.trend = data.trend;
            s.habits = data.habits;
            s.cycles = data.cycles;
            // Older models retained the previous gauge's pace after switching
            // sources. Inspect the chart once at load, never on each poll.
            if let Some(t) = &mut s.trend
                && let Some(boundary) = s.samples.iter().rev().find(|p| {
                    p.gap
                        && p.gap_reason == Some(GapReason::Source)
                        && valid_time(p.time)
                        && p.time >= s.model_start
                        && (0..=100).contains(&p.percent)
                })
            {
                t.isolate_legacy_source(boundary.time);
            }
        }
    }

    pub(crate) fn last_sample(&self, key: &str) -> Option<Point> {
        let s = self.series.get(key)?;
        s.samples.back().copied().filter(|_| !s.awaiting_sample)
    }

    /// Returns true when a new sample or charge boundary should be saved.
    pub fn record(&mut self, device: &Device, now: i64) -> bool {
        self.record_gauge(device, now, device.percent, None)
    }

    fn record_gauge(
        &mut self,
        device: &Device,
        now: i64,
        gauge: i32,
        study: Option<&crate::battery::Study>,
    ) -> bool {
        if !valid_key(&device.key)
            || !valid_time(now)
            || !device.live()
            || device.replayed
            || device.status_only()
            || !device.level.is_empty()
        {
            return false;
        }
        let changed = self.record_parts(device, now, study);
        if !forecast::fresh_aggregate(device) {
            return changed;
        }
        self.record_one(&device.key, device, now, gauge) || changed
    }

    fn record_one(&mut self, key: &str, device: &Device, now: i64, gauge: i32) -> bool {
        let series = self.series.entry(key.to_owned()).or_default();
        if now < series.last_reading() || now < series.model_start {
            return false;
        }
        series.resolve_silence(device, now);
        if device.discharge_unconfirmed() {
            // Plugged in at a charge ceiling (or unknown AC state) is not
            // measured discharge. Keep chart values but block both the
            // online model and chart replay from counting time on mains.
            let boundary = series.pause_for(GapReason::Charge);
            series.break_measurement();
            let sample = series.samples.back().is_none_or(|p| {
                now > p.time && (boundary || p.percent != device.percent || now - p.time >= 1800)
            });
            if sample {
                series.samples.push_back(Point {
                    time: now,
                    percent: device.percent,
                    charging: false,
                    gap: true,
                    gap_reason: Some(GapReason::Charge),
                    bridge: false,
                });
                self.trim(now);
            }
            return boundary || sample;
        }
        if series
            .last_observed
            .is_some_and(|last| now - last.time > MAX_GAP)
        {
            series.pause_for(GapReason::LongGap);
        }
        let habit_changed = if series.unresolved_curve {
            false
        } else if device.batteries.is_empty() {
            // If a model file is missing, never rebuild a reset model by
            // replaying the previous unit's chart or disputed intervals.
            if (series.model_start > 0 || series.awaiting_sample)
                && series.trend.is_none()
                && series.habits.is_none()
            {
                series.trend = Some(Default::default());
                series.habits = Some(Default::default());
            }
            if series.trend.as_ref().is_some_and(trend::Trend::is_ordinal) {
                series.trend = Some(Default::default());
                series.habits = Some(Default::default());
            }
            let trend = series.trend.get_or_insert_with(|| {
                let mut t = trend::Trend::default();
                for p in &series.samples {
                    if p.gap_reason == Some(GapReason::Source) {
                        t.new_source();
                    } else if p.gap {
                        t.pause(false);
                    }
                    t.feed(p.percent, p.charging, p.time);
                }
                // The last sample predates a still-open gap if the separate
                // model file went missing while the device was unavailable.
                if series.interrupted {
                    t.pause(false);
                }
                t
            });
            let replacement = trend.replacement(gauge, device.charging, now);
            if replacement {
                series.model_start = now;
                series.learned = Default::default();
                series.habits = Some(Default::default());
                series.cycles = Default::default();
                series.interrupted = true;
                series.pending_gap = Some(GapReason::Replacement);
            }
            trend.feed(device.percent, device.charging, now);
            let habits = series.habits.get_or_insert_with(|| {
                let mut h = habits::Habits::replay(&series.samples, &series.sessions);
                if series.interrupted {
                    h.interrupt(false);
                }
                h
            });
            habits.observe(device.percent, device.charging, now) || replacement
        } else {
            series.trend = None;
            series.habits.take().is_some()
        };
        let cycles_changed = !series.unresolved_curve
            && series.cycles.observe(
                device,
                series
                    .last_observed
                    .or_else(|| series.samples.back().copied())
                    .filter(|p| !series.awaiting_sample && p.time >= series.model_start),
                series
                    .sessions
                    .back()
                    .copied()
                    .filter(|s| !series.awaiting_sample && s.start >= series.model_start),
                now,
            );
        series.last_observed = Some(Point {
            time: now,
            percent: device.percent,
            charging: device.charging,
            gap: false,
            ..Point::default()
        });
        let mut capacity_changed = false;
        if let Some(health) = device.health()
            && series
                .capacity
                .back()
                .is_none_or(|last| last.health != health || now.saturating_sub(last.time) >= DAY)
        {
            series.capacity.push_back(Capacity {
                time: now,
                design: device.design_mwh,
                full: device.full_mwh,
                health,
            });
            while series.capacity.len() > 90 {
                series.capacity.pop_front();
            }
            capacity_changed = true;
        }
        // A short charge can start and end between two chart samples.
        // A completed cell can remain the lowest while a second cell
        // finishes. Keep the aggregate session open until that charge ends,
        // without attributing its rate to the selected cell.
        let was_charging = series.sessions.back().is_some_and(|s| s.active);
        // A plug transient may be confirmed between two chart samples.
        // Preserve the new level at its actual timestamp, without drawing
        // a line from the pre-charge level or replacing a known interruption.
        let charge_jump = device.charging
            && device.batteries.is_empty()
            && series.charge_points.back().is_some_and(|&(at, level)| {
                now > at
                    && device.percent - level >= 5
                    && abrupt_charge_rise(device.percent - level, now - at)
            });
        let charge_changed = series.observe_charge(device, now);
        let ended_charge = was_charging && !series.sessions.back().is_some_and(|s| s.active);
        if ended_charge {
            series.interrupted = true;
            series.mark_gap(GapReason::Charge);
        }
        let due = series.samples.back().is_none_or(|last| {
            let elapsed = now - last.time;
            ((series.awaiting_sample || charge_jump) && elapsed > 0)
                || (device.system_power.is_some() && elapsed > 0 && series.interrupted)
                || elapsed >= 1800
                || (!device.charging && elapsed >= 600 && last.percent - device.percent >= 3)
                || (!device.charging && elapsed >= 60 && device.percent - last.percent >= 5)
                || (elapsed >= 60 && (series.interrupted || last.charging != device.charging))
        });
        if due {
            series.awaiting_sample = false;
            let correction = charge_jump
                || !device.charging
                    && series
                        .samples
                        .back()
                        .is_some_and(|last| !last.charging && device.percent - last.percent >= 5);
            if correction && (!charge_jump || series.pending_gap.is_none()) {
                series.mark_gap(GapReason::Correction);
            }
            series.samples.push_back(Point {
                time: now,
                percent: device.percent,
                charging: device.charging,
                // Do not draw a continuous discharge through a correction.
                gap: series.interrupted || correction,
                gap_reason: series.pending_gap.take(),
                bridge: false,
            });
            series.interrupted = false;
            if device.batteries.is_empty()
                && !device.charging
                && !device.full
                && !device.inferred_full
            {
                series.freeze_runtime(now, device.percent);
            }
        }
        if due || habit_changed || charge_changed || capacity_changed || cycles_changed {
            self.trim(now);
            return true;
        }
        false
    }

    /// Validate after loading. A small future-clock tolerance avoids deleting
    /// recent observations when the system clock is corrected backwards.
    pub fn prune(&mut self, now: i64) -> bool {
        let cutoff = now.saturating_sub(RETENTION);
        let upper = now.saturating_add(HOUR);
        let mut changed = false;
        self.series.retain(|key, series| {
            if !forecast::valid_series(key) {
                changed = true;
                return false;
            }
            if !(0..=upper).contains(&series.model_start) {
                series.model_start = now;
                changed = true;
            }
            if let Some(t) = &mut series.trend {
                t.sanitize(now);
            }
            series.cycles.expire(now);
            if let Some(h) = &mut series.habits {
                h.sanitize(now);
            }
            let old = series.capacity.len();
            series.capacity.retain(|c| {
                (cutoff..=upper).contains(&c.time) && c.design > 0 && c.full > 0 && c.health <= 150
            });
            changed |= old != series.capacity.len();
            let mut previous = 0;
            series.samples.retain(|p| {
                let valid = valid_time(p.time)
                    && (cutoff..=upper).contains(&p.time)
                    && p.time > previous
                    && (0..=100).contains(&p.percent);
                if valid {
                    previous = p.time;
                }
                changed |= !valid;
                valid
            });
            previous = 0;
            series.sessions.retain(|s| {
                let valid = valid_time(s.start)
                    && valid_time(s.end)
                    && s.start >= previous
                    && s.end >= s.start
                    && (cutoff..=upper).contains(&s.start)
                    && s.end <= upper
                    && (0..=100).contains(&s.from)
                    && (0..=100).contains(&s.to)
                    && (s.active || s.end - s.start >= 60);
                if valid {
                    previous = s.end;
                }
                changed |= !valid;
                valid
            });
            true
        });
        self.trim(now) || changed
    }

    fn trim(&mut self, now: i64) -> bool {
        let cutoff = now.saturating_sub(RETENTION);
        let mut changed = false;
        for series in self.series.values_mut() {
            while series.samples.front().is_some_and(|p| p.time < cutoff) {
                series.samples.pop_front();
                changed = true;
            }
            while series.sessions.front().is_some_and(|s| s.start < cutoff) {
                series.sessions.pop_front();
                changed = true;
            }
        }
        while self.series.len() > MAX_DEVICES {
            let Some((key, _)) = self.series.iter().min_by_key(|(_, s)| {
                s.last_seen()
                    .max(s.trend.as_ref().map_or(0, trend::Trend::seen))
            }) else {
                break;
            };
            self.series.remove(&key.clone());
            changed = true;
        }
        let samples = self.series.values().map(|s| s.samples.len()).sum::<usize>();
        for _ in MAX_SAMPLES..samples {
            if let Some(series) = self
                .series
                .values_mut()
                .min_by_key(|s| s.samples.front().map_or(i64::MAX, |p| p.time))
            {
                series.samples.pop_front();
                changed = true;
            }
        }
        let sessions = self
            .series
            .values()
            .map(|s| s.sessions.len())
            .sum::<usize>();
        for _ in MAX_SESSIONS..sessions {
            if let Some(series) = self
                .series
                .values_mut()
                .min_by_key(|s| s.sessions.front().map_or(i64::MAX, |item| item.end))
            {
                series.sessions.pop_front();
                changed = true;
            }
        }
        self.series.retain(|_, s| {
            let empty = s.samples.is_empty()
                && s.sessions.is_empty()
                && s.trend.as_ref().is_none_or(trend::Trend::empty)
                && s.cycles.empty()
                && s.habits.as_ref().is_none_or(habits::Habits::empty);
            changed |= empty;
            !empty
        });
        changed
    }

    /// Clear one device, or the entire history when key is absent.
    pub fn clear(&mut self, key: Option<&str>) -> bool {
        if let Some(key) = key {
            let old = self.series.len();
            self.series.retain(|id, _| forecast::owner(id) != key);
            return self.series.len() != old;
        }
        let changed = !self.series.is_empty();
        self.series.clear();
        changed
    }

    pub fn summary(&self, d: &Device, now: i64, days: i64) -> Summary {
        // Per-part history can outlive the aggregate (for example, on mixed
        // numeric and coarse reports or after trimming the oldest charts).
        let empty = Series::default();
        let series = self.series.get(&d.key).unwrap_or(&empty);
        let since = now.saturating_sub(days.clamp(1, 30) * DAY);
        let retained = now.saturating_sub(RETENTION)..=now;
        let points: Vec<Point> = series.chart_points(since, now).collect();
        let mut summary = Summary::default();
        summary.forecast = self.forecast(d, now);
        summary.remaining_hours = summary.forecast.hours;
        summary.full_hours = summary.forecast.full_hours;
        summary.minutes_to_full = summary.forecast.to_full;
        summary.percent_per_hour = summary.forecast.rate;
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            summary.latest = Some(last.percent);
            summary.change = Some(last.percent - first.percent);
            summary.min = points.iter().map(|p| p.percent).min();
            summary.max = points.iter().map(|p| p.percent).max();
        }
        summary.count = points.len();
        summary.points = points;
        if !series.capacity.is_empty() && !d.relative_capacity() {
            summary.capacity = series
                .capacity
                .iter()
                .copied()
                .filter(|c| retained.contains(&c.time))
                .collect();
        }
        summary.sessions = series
            .sessions
            .iter()
            .rev()
            .copied()
            .filter(|s| (since..=now).contains(&s.end))
            .map(|mut s| {
                s.active &= d.live()
                    && d.level.is_empty()
                    && charging_session(d)
                    && now.saturating_sub(s.end) <= MAX_GAP;
                s
            })
            .filter(|s| s.active || s.end.saturating_sub(s.start) >= 60)
            .collect();
        summary
    }

    /// Generate isolated, deterministic charge cycles for the demo window only.
    /// The caller must keep this temporary value out of the user's history file.
    pub fn demo(devices: &[Device], now: i64) -> Self {
        let mut history = History::default();
        for (index, device) in devices.iter().enumerate() {
            if !(0..=100).contains(&device.percent) {
                continue;
            }
            let mut d = device.clone();
            d.connected = true;
            d.asleep = false;
            let cycle = 24 + (index % 4) as i32 * 8;
            for step in 0..=345 {
                let phase = (step + index as i32 % cycle) % cycle;
                d.charging = phase >= cycle - 4;
                d.percent = if d.charging {
                    10 + (phase - cycle + 4) * 25
                } else {
                    100 - phase * 100 / (cycle - 5)
                };
                d.full = phase == 0;
                history.record(&d, now - RETENTION + i64::from(step) * 2 * HOUR);
            }
            // A six-hour gap separates previous cycles from the recent session.
            let low = 20 + (index % 5) as i32 * 4;
            let target = if device.charging {
                (device.percent - 32).max(0)
            } else {
                device.percent
            };
            d.full = false;
            let end = if device.charging { 44 } else { 48 };
            for step in 0..=48 {
                d.charging = (4..12).contains(&step) || (step >= end && device.charging);
                d.percent = match step {
                    0..=3 => low + 4 - step,
                    4..=11 => low + (step - 4) * (100 - low) / 8,
                    _ if step <= end => 100 - (100 - target) * (step - 12) / (end - 12),
                    _ => target + (device.percent - target) * (step - end) / 4,
                };
                history.record(&d, now - DAY + i64::from(step) * 1800);
            }
        }
        history
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_795_000_000;

    fn device(percent: i32, charging: bool) -> Device {
        Device {
            key: "耳机🎧".into(),
            percent,
            charging,
            ..Device::default()
        }
    }

    #[test]
    fn controller_ratios_cannot_claim_mwh_or_battery_health() {
        let mut h = History::default();
        let mut d = device(52, false);
        let provider = crate::hid::system::provider_id("gamingInput").unwrap();
        d.key = format!("{provider}:1234:5678:old");
        d.full_mwh = 1000;
        d.design_mwh = 1000;
        d.library_id = Some(provider.into());
        assert_eq!(d.health(), None);
        h.record(&d, NOW);
        // Earlier builds could persist these placeholders. Do not discard
        // the real percentage history when suppressing bogus capacity.
        let s = h.series.get_mut(&d.key).unwrap();
        s.capacity.push_back(Capacity {
            time: NOW,
            design: 1000,
            full: 1000,
            health: 100,
        });
        for id in [Some(provider.into()), None] {
            d.library_id = id;
            let summary = h.summary(&d, NOW, 7);
            assert_eq!(summary.latest, Some(52));
            assert!(summary.capacity.is_empty());
        }
    }

    #[test]
    fn health_history_tracks_wear_and_preserves_overprovision() {
        let mut h = History::default();
        let mut d = device(50, false);
        assert_eq!(d.health(), None);
        d.full_mwh = 1020;
        d.design_mwh = 1000;
        let now = 1_750_000_000;
        h.record(&d, now);
        h.record(&d, now + 60);
        d.full_mwh = 918;
        h.record(&d, now + 120);
        let saved = serde_json::to_string(&h).unwrap();
        let h: History = serde_json::from_str(&saved).unwrap();
        assert_eq!(
            h.summary(&d, now + 200, 1)
                .capacity
                .iter()
                .map(|x| x.health)
                .collect::<Vec<_>>(),
            [102, 91]
        );
    }
    #[test]
    fn samples_obey_intervals_and_reject_invalid_readings() {
        let mut history = History::default();
        assert!(history.record(&device(88, false), NOW));
        history.record(&device(87, true), NOW + 59);
        assert_eq!(history.summary(&device(87, true), NOW + 59, 1).count, 1);
        assert!(history.record(&device(87, true), NOW + 60));
        assert!(!history.record(&device(88, true), NOW + 1859));
        assert!(history.record(&device(89, true), NOW + 1860));
        assert!(!history.record(&device(-1, false), NOW + 4000));
        assert!(!history.record(&device(101, true), NOW + 4000));
        let mut d = device(80, false);
        d.asleep = true;
        assert!(!history.record(&d, NOW + 4000));
        d.asleep = false;
        d.connected = false;
        assert!(!history.record(&d, NOW + 4000));
        let summary = history.summary(&d, NOW + 4000, 1);
        assert_eq!(summary.count, 3);
        assert_eq!(summary.min, Some(87));
        assert_eq!(summary.max, Some(89));
        assert_eq!(summary.latest, Some(89));
        assert_eq!(summary.change, Some(1));
    }

    #[test]
    fn time_ranges_roundtrip_and_clear_are_per_device() {
        let mut history = History::default();
        let d = device(75, false);
        let other = Device {
            key: "other".into(),
            ..d.clone()
        };
        history.record(&d, NOW - RETENTION - 1);
        history.record(&d, NOW - 2 * DAY);
        history.record(&d, NOW);
        history.record(&other, NOW);
        let bytes = serde_json::to_vec(&history).unwrap();
        let mut restored: History = serde_json::from_slice(&bytes).unwrap();
        assert!(!restored.prune(NOW));
        assert_eq!(restored.summary(&d, NOW, 1).count, 1);
        assert_eq!(restored.summary(&d, NOW, 7).count, 2);
        assert_eq!(restored.summary(&d, NOW, 30).count, 2);
        assert!(restored.clear(Some(&d.key)));
        assert_eq!(restored.summary(&d, NOW, 30).count, 0);
        assert_eq!(restored.summary(&other, NOW, 30).count, 1);
        assert!(restored.clear(None));
        assert!(!restored.clear(None));
    }

    #[test]
    fn estimate_requires_recent_stable_numeric_discharge() {
        let mut history = History::default();
        let mut d = device(68, false);
        for (i, level) in [80, 77, 74, 71, 68].into_iter().enumerate() {
            history.record(&device(level, false), NOW - (8 - 2 * i as i64) * HOUR);
        }
        let summary = history.summary(&d, NOW, 1);
        assert_eq!(summary.percent_per_hour, Some(1.5));
        assert!(summary.remaining_hours.is_none());
        // Eight hours cannot establish a multi-day usage pattern.
        assert_eq!(summary.full_hours, None);
        assert!(
            history
                .summary(&d, NOW + MAX_AGE + 1, 1)
                .remaining_hours
                .is_none()
        );
        d.level = "Medium".into();
        let summary = history.summary(&d, NOW, 1);
        assert!(summary.remaining_hours.is_none() && summary.full_hours.is_none());
        d.level.clear();
        d.charging = true;
        assert!(history.summary(&d, NOW, 1).remaining_hours.is_none());
        d.charging = false;
        d.asleep = true;
        assert!(history.summary(&d, NOW, 1).remaining_hours.is_none());
    }

    #[test]
    fn jumps_and_long_gaps_break_forecasts_and_chart_lines() {
        for (last, gap, broken) in [
            (33, HOUR, true),
            (90, HOUR, true),
            (70, HOUR, false),
            (60, MAX_GAP + 1, true),
        ] {
            let mut history = History::default();
            for i in 0..4 {
                history.record(&device(70 - i, false), NOW - (3 - i as i64) * HOUR);
            }
            let d = device(last, false);
            history.record(&d, NOW + gap);
            let summary = history.summary(&d, NOW + gap, 1);
            assert!(summary.remaining_hours.is_none());
            assert_eq!(summary.points[4].gap, broken);
        }
    }

    #[test]
    fn a_charge_surge_is_recorded_without_becoming_a_slope() {
        let mut history = History::default();
        for (dt, percent) in [(0, 27), (5, 27), (10, 85), (15, 90), (21, 90)] {
            history.record(&device(percent, true), NOW + dt);
        }
        let d = device(90, true);
        let summary = history.summary(&d, NOW + 21, 1);
        assert_eq!(
            summary
                .points
                .iter()
                .map(|p| (p.time - NOW, p.percent))
                .collect::<Vec<_>>(),
            [(0, 27), (10, 85), (15, 90)]
        );
        assert!(
            summary.points[1..]
                .iter()
                .all(|p| p.gap && p.gap_reason == Some(GapReason::Correction))
        );
        assert!(summary.minutes_to_full.is_none());
    }

    #[test]
    fn charge_sessions_track_polls_between_chart_samples() {
        let mut history = History::default();
        history.record(&device(60, true), NOW);
        history.record(&device(65, true), NOW + 300);
        let d = device(70, true);
        history.record(&d, NOW + 600);
        let summary = history.summary(&d, NOW + 600, 1);
        assert_eq!(summary.minutes_to_full, Some(30));
        assert_eq!(summary.count, 1);
        assert!(summary.sessions[0].active);
        history.record(&device(68, true), NOW + 720);
        assert!(history.summary(&d, NOW + 720, 1).minutes_to_full.is_none());
        let d = device(99, false);
        history.record(&d, NOW + 2100);
        let summary = history.summary(&d, NOW + 2100, 1);
        let session = summary.sessions[0];
        assert!(!session.completed && !session.active);
        assert_eq!(session.end - session.start, 2100);
        assert_eq!((session.from, session.to), (60, 99));
    }

    #[test]
    fn explicit_status_overrides_the_legacy_full_threshold_and_zero_minute_eta() {
        let reading = |percent, status: &str| {
            let mut d = device(percent, status == "charging");
            d.batteries = vec![
                crate::Component {
                    name: "Left".into(),
                    percent: 100,
                    status: "full".into(),
                    full: true,
                    ..Default::default()
                },
                crate::Component {
                    name: "Right".into(),
                    percent,
                    status: status.into(),
                    charging: d.charging,
                    full: status == "full",
                    ..Default::default()
                },
            ];
            d
        };
        let mut h = History::default();
        h.record(&reading(98, "charging"), NOW);
        let top = reading(100, "charging");
        h.record(&top, NOW + 600);
        let summary = h.summary(&top, NOW + 600, 1);
        assert!(summary.sessions[0].active && !summary.sessions[0].completed);
        assert_eq!(summary.minutes_to_full, None);
        let unplugged = reading(99, "normal");
        h.record(&unplugged, NOW + 660);
        let ended = h.summary(&unplugged, NOW + 660, 1).sessions[0];
        assert!(!ended.completed && !ended.active);

        h.record(&reading(85, "charging"), NOW + 700);
        let full = reading(97, "full");
        h.record(&full, NOW + 1300);
        let completed = h.summary(&full, NOW + 1300, 1).sessions[0];
        assert!(completed.completed && !completed.active);
        assert_eq!(completed.to, 97);
    }

    #[test]
    fn coarse_readings_never_display_an_older_numeric_session_as_active() {
        let mut h = History::default();
        h.record(&device(65, true), NOW);
        h.record(&device(75, true), NOW + 600);
        let mut coarse = device(50, true);
        coarse.level = "2/4".into();
        assert!(!h.record(&coarse, NOW + 660));
        let summary = h.summary(&coarse, NOW + 660, 1);
        assert_eq!(summary.latest, Some(65));
        assert_eq!(summary.minutes_to_full, None);
        assert!(!summary.sessions[0].active && !summary.sessions[0].completed);
        assert_eq!(summary.sessions[0].to, 75);
    }

    #[test]
    fn demo_matches_current_devices_and_has_visible_cycles() {
        let devices = [
            device(86, false),
            Device {
                key: "other".into(),
                ..device(58, true)
            },
        ];
        let demo = History::demo(&devices, NOW);
        for d in &devices {
            let summary = demo.summary(d, NOW, 1);
            assert_eq!(summary.latest, Some(d.percent));
            assert_eq!(summary.count, 49);
            assert_eq!(summary.sessions[0].active, d.charging);
            assert!(summary.forecast.cycles >= 2);
            assert!(summary.full_hours.is_some());
            assert_eq!(summary.minutes_to_full.is_some(), d.charging);
            assert!(demo.summary(d, NOW, 30).count > 300);
        }
    }

    #[test]
    fn global_caps_keep_newest_samples_and_sessions() {
        let mut history = History::default();
        for i in 0..=MAX_SAMPLES {
            history.record(&device(90, i % 2 == 0), NOW + i as i64 * 60);
        }
        let summary = history.summary(&device(90, true), NOW + MAX_SAMPLES as i64 * 60, 30);
        assert_eq!(summary.count, MAX_SAMPLES);
        assert_eq!(summary.points[0].time, NOW + 60);
        assert_eq!(summary.sessions.len(), MAX_SESSIONS);
        assert!(serde_json::to_vec(&history).unwrap().len() < 2 * 1024 * 1024);
    }
}
