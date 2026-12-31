//! Stabilize live measurements before the cache, history, alerts and tray.
//! One session per device, and one independent reading per named battery.
pub(crate) mod calibration;
#[cfg(test)]
mod charging_tests;
#[cfg(test)]
mod continuity_tests;
#[cfg(test)]
mod curve_tests;
#[cfg(test)]
mod evidence_tests;
mod learning;
pub(crate) mod options;
#[cfg(test)]
mod smoothing_tests;
#[cfg(test)]
mod tests;
use crate::{Component, Device};
pub(crate) use learning::Study;
use learning::{Policy, Reason, Sample, Stats};
use std::collections::BTreeMap;

const SESSION: i64 = 1800;
// Display policy, not a battery chemistry model. A small shift needs more
// evidence than a changed bar, a replacement or a large correction.
const CONFIRM_SEC: i64 = 30;
const SMALL_SHIFT_SEC: i64 = 600;
const LARGE_SHIFT: i32 = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BatterySummary {
    #[default]
    Lowest,
    FirstLowest,
    Buds,
    DischargingBuds,
    Pair,
}

impl BatterySummary {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
impl Device {
    /// Reuse the source's selection policy after stabilizing each cell. A
    /// different active cell is allowed to raise the displayed aggregate.
    pub(crate) fn summarize_batteries(&mut self) {
        use BatterySummary::*;
        let valid = || self.batteries.iter().filter(|c| c.reporting());
        let display = |c: &crate::Component| {
            if c.level.is_empty() {
                format!("{}%", c.percent)
            } else {
                c.level.clone()
            }
        };
        let selected = match self.battery_summary {
            Lowest => valid().min_by_key(|c| (c.percent, c.charging)),
            FirstLowest | Pair => valid().min_by_key(|c| c.percent),
            Buds => valid()
                .filter(|c| c.name != "Case")
                .min_by_key(|c| c.percent),
            DischargingBuds => valid().min_by_key(|c| (c.name == "Case", c.charging, c.percent)),
        };
        self.percent = selected.map_or(-1, |c| c.percent);
        self.level = selected.map_or_else(String::new, |c| c.level.clone());
        self.charging = selected.is_some_and(|c| c.charging);
        self.inferred_full = self
            .batteries
            .iter()
            .any(|c| self.contributes(c) && c.inferred_full)
            && self
                .batteries
                .iter()
                .filter(|c| self.contributes(c))
                .all(|c| c.full || c.inferred_full);
        self.full = self.reported_full() == Some(true);
        self.low_signal = selected.is_some_and(|c| c.low_signal);
        match self.battery_summary {
            Buds | Pair => {
                self.detail = valid()
                    .map(|c| format!("{} {}", c.name, display(c)))
                    .collect::<Vec<_>>()
                    .join(" · ")
            }
            DischargingBuds => {
                self.detail = valid()
                    .map(|c| {
                        let label = match c.name.as_str() {
                            "Left" => "L",
                            "Right" => "R",
                            "Case" => "case",
                            other => other,
                        };
                        format!(
                            "{label} {}{}",
                            display(c),
                            if c.charging { " ⚡" } else { "" }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            }
            _ => {}
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Unit {
    Percent,
    Estimate,
    Bars(u16),
    State,
}
fn unit(label: &str) -> Unit {
    if label.is_empty() {
        Unit::Percent
    } else if label.starts_with('~') && label.ends_with('%') {
        Unit::Estimate
    } else if let Some(n) = label.split_once('/').and_then(|(_, n)| n.parse().ok()) {
        Unit::Bars(n)
    } else {
        Unit::State
    }
}

// Never average different scales or invent a value between two hardware
// states. Only hold the level. Charge flags must always come from the live report.
struct Value {
    percent: i32,
    level: String,
}
impl Value {
    fn read(cell: &Component) -> Self {
        Self {
            percent: cell.percent,
            level: cell.level.clone(),
        }
    }
    fn apply(&self, cell: &mut Component) {
        cell.percent = self.percent;
        cell.level.clone_from(&self.level);
    }
}

struct Rise {
    start: i64,
    last: i64,
    count: u8,
    bursts: u8,
    floor: Value,
}

impl Rise {
    /// Only the common increase is supported by all observations. A spike
    /// in the final packet must not be promoted on confirmation.
    fn observe(
        slot: &mut Option<Self>,
        cell: &Component,
        now: i64,
        delay: i64,
        gap: bool,
    ) -> Option<Value> {
        let rise = slot.get_or_insert_with(|| Self {
            start: now,
            last: now,
            count: 1,
            bursts: 1,
            floor: Value::read(cell),
        });
        if now > rise.last {
            // A lone late packet must not confirm a brief cluster. Compare
            // with the cluster's span to allow genuinely slow periodic gauges.
            let late = rise.count >= 2 && now - rise.last > ((rise.last - rise.start) * 3).max(60);
            if gap || late {
                rise.bursts = rise.bursts.saturating_add(1);
                if rise.bursts < INDEPENDENT_BURSTS {
                    if gap && late {
                        rise.start = now;
                        rise.count = 0;
                        rise.floor = Value::read(cell);
                    } else {
                        rise.count = 1;
                    }
                }
            }
            rise.count = rise.count.saturating_add(1);
            rise.last = now;
        }
        if cell.percent < rise.floor.percent {
            rise.floor = Value::read(cell);
        }
        if rise.count >= 3 && now - rise.start >= delay {
            slot.take().map(|r| r.floor)
        } else {
            None
        }
    }
}

const INDEPENDENT_BURSTS: u8 = 12;

// Collect independent observations across short wakes. Sleeping contributes
// no seconds. A slowly polled device may instead establish a repeated floor
// through a bounded number of distinct reports, never a single late packet.
#[derive(Clone, Copy)]
struct ObservationWindow {
    last: i64,
    observed: i64,
    reports: u8,
    bursts: u8,
}
impl ObservationWindow {
    fn start(now: i64) -> Self {
        Self {
            last: now,
            observed: 0,
            reports: 1,
            bursts: 1,
        }
    }

    fn advance(&mut self, now: i64, continuous: bool) -> bool {
        if now <= self.last {
            return false;
        }
        self.reports = self.reports.saturating_add(1);
        if continuous {
            self.observed = self.observed.saturating_add(now.saturating_sub(self.last));
        } else {
            self.bursts = self.bursts.saturating_add(1);
        }
        self.last = now;
        true
    }

    fn enough(&self, delay: i64) -> bool {
        self.observed >= delay
            || (self.bursts >= 4 && self.observed >= delay.min(90))
            || self.bursts >= INDEPENDENT_BURSTS
    }
}

struct Recovery {
    floor: Value,
    window: ObservationWindow,
    raw: i32,
}
impl Recovery {
    fn observe(
        slot: &mut Option<Self>,
        cell: &Component,
        s: Sample,
        continuous: bool,
        delay: i64,
    ) -> Option<Value> {
        if slot.as_ref().is_some_and(|r| r.raw != s.raw) {
            *slot = None;
        }
        let r = slot.get_or_insert_with(|| Self {
            floor: Value::read(cell),
            window: ObservationWindow::start(s.time),
            raw: s.raw,
        });
        if !r.window.advance(s.time, continuous) {
            return None;
        }
        if cell.percent < r.floor.percent {
            r.floor = Value::read(cell);
        }
        if r.window.reports >= 3 && r.window.enough(delay) {
            return slot.take().map(|r| r.floor);
        }
        None
    }
}

#[derive(Default)]
struct Pending {
    after_gap: bool,
    charge_tail: bool,
    drop: Option<(Sample, ObservationWindow)>,
    recovery: Option<Recovery>,
    plug: Option<i64>,
    top: Option<Rise>,
    direct_rise: Option<(i32, i64, ObservationWindow)>,
    sustained: Option<Rise>,
    large: Option<Rise>,
}

struct Reading {
    time: i64,
    value: Value,
    pending: Pending,
    previous: Option<Sample>,
    // Raw evidence for the accepted value, independent of pending samples.
    accepted: Option<Sample>,
    peak: i32,
    restored: bool,
    saw_charging: bool,
    asleep: bool,
}

impl Reading {
    fn interrupt(&mut self, keep_trend: bool) {
        if keep_trend {
            self.pending.top = None;
            self.pending.plug = None;
            self.pending.charge_tail = false;
        } else {
            self.pending = Pending::default();
        }
        self.pending.after_gap = true;
        self.peak = 0;
    }

    fn initial(value: Value, time: i64) -> Self {
        Self {
            time,
            value,
            previous: None,
            accepted: None,
            pending: Pending::default(),
            peak: 0,
            restored: true,
            saw_charging: false,
            asleep: false,
        }
    }
    fn decide(&mut self, cell: &mut Component, s: Sample, policy: Policy, limit: i32) -> Reason {
        use Reason::*;
        let prev = self.previous;
        let change = cell.percent - self.value.percent;
        let coarse = matches!(unit(&cell.level), Unit::Bars(_) | Unit::State);
        let low = s.raw <= limit || s.hardware_low;
        let normal = if !s.calibrated || s.candidate == s.raw {
            Report
        } else {
            Calibration
        };
        let wake = std::mem::take(&mut self.asleep);
        let gap = std::mem::take(&mut self.pending.after_gap);
        let elapsed = s.time.saturating_sub(self.time);
        let fresh = elapsed <= (policy.cadence * 3).clamp(60, 600);
        // A repeated, exact hardware percentage can correct a small rebound
        // earlier than a noisy voltage curve. Never make a skipped poll a
        // vote, or let one late packet validate a short cluster.
        let direct = (1..=2).contains(&change)
            && policy.exact_percentage
            && change > policy.noise
            && !s.calibrated
            && !s.voltage_only
            && !cell.charging
            && !cell.full
            && !cell.full_signal
            && !low
            && cell.percent < 100
            && cell.percent == s.raw
            && self.accepted.is_some_and(|base| {
                !base.charging
                    && !base.calibrated
                    && !base.voltage_only
                    && base.raw == self.value.percent
            });
        if !direct
            || wake
            || self
                .pending
                .direct_rise
                .is_some_and(|(raw, ..)| raw != s.raw)
        {
            self.pending.direct_rise = None;
        }
        // Retain only compatible voltage evidence across a sleep. A stale
        // plug transition or charging plateau cannot confirm a new one.
        if wake || !fresh {
            let recovery = self.pending.recovery.take();
            let drop = self.pending.drop.filter(|(first, _)| {
                first.calibrated
                    && !first.charging
                    && first.raw == s.raw
                    && !s.charging
                    && s.calibrated
            });
            if wake || cell.charging {
                self.pending = Pending::default();
            }
            self.pending.drop = drop;
            self.pending.recovery = recovery;
        }
        // A held display may have an older raw gauge than the last
        // independent report. Compare both: a previously observed step
        // must not corroborate an unrelated voltage dip after a gap.
        let unchanged_gauge = prev.is_some_and(|p| p.calibrated && !p.charging && p.raw == s.raw);
        let check_voltage = s.calibrated
            && !s.voltage_only
            && !s.charging
            && !low
            && self.accepted.is_some_and(|p| {
                p.calibrated
                    && !p.charging
                    && (p.raw == s.raw || unchanged_gauge)
                    && p.mv > s.mv
                    && -change >= LARGE_SHIFT
            });
        self.saw_charging |= cell.charging;
        let accept = |this: &mut Self, c: &Component, why| {
            this.value = Value::read(c);
            this.pending = Pending::default();
            why
        };
        if cell.full {
            return accept(self, cell, ExplicitFull);
        }
        if self.restored
            && !check_voltage
            && change.abs() > LARGE_SHIFT
            && !cell.charging
            && !self
                .accepted
                .is_some_and(|base| fresh && (0..=120).contains(&s.time.saturating_sub(base.time)))
        {
            return accept(self, cell, Reacquired);
        }
        if change <= 0 {
            if !low
                && change < 0
                && !coarse
                && (fresh || check_voltage)
                && let Some(base) = self.accepted
                && let Some(why) = if check_voltage {
                    Some(ConfirmDip)
                } else {
                    policy.check_drop(base, s, elapsed)
                }
            {
                // Independent reports must agree on the source and support
                // the size of the drop. Do not let a new dip confirm itself.
                // A load-induced sag can span several polls. A large fall from
                // voltage alone needs sustained evidence while the gauge holds.
                // Do not delay a low warning or a real change of the raw gauge.
                let sag = why == ConfirmDip
                    && !s.voltage_only
                    && (s.raw == base.raw || unchanged_gauge)
                    && -change >= LARGE_SHIFT
                    && s.candidate > limit;
                // A change of direction invalidates an earlier recovery vote.
                self.pending.recovery = None;
                let mut first = self.pending.drop.filter(|(first, _)| {
                    first.charging == s.charging
                        && first.calibrated == s.calibrated
                        && first.voltage_only == s.voltage_only
                });
                let continuing_sag = sag
                    && first.is_some_and(|(first, _)| {
                        first.raw == s.raw
                            && base.display - first.candidate >= LARGE_SHIFT
                            && first.candidate > limit
                    });
                if continuing_sag && let Some((_, window)) = first.as_mut() {
                    // Before we know the cadence, a normal one-minute poll plus
                    // scheduler jitter can exceed the generic freshness window.
                    // Allow at most two default polls between agreeing live dips.
                    // A known interruption still contributes no observed time.
                    let startup_poll = policy.cadence == 0 && elapsed <= 120;
                    window.advance(s.time, (fresh || startup_poll) && !wake && !gap);
                }
                let confirmed = first.is_some_and(|(first, window)| {
                    let age = s.time.saturating_sub(first.time);
                    if sag {
                        // A noisy but consistently depressed voltage must not
                        // leave the old value on screen indefinitely.
                        continuing_sag
                            && ((window.enough(60) && first.candidate - s.candidate < LARGE_SHIFT)
                                || (window.enough(
                                    (policy.cadence * 4)
                                        .clamp(20, 60)
                                        .max(policy.sag_delay.unwrap_or_default()),
                                ) && first.candidate.abs_diff(s.candidate) <= 2))
                    } else {
                        age > 0
                            && (first.candidate - s.candidate < policy.step.max(5) || elapsed >= 30)
                    }
                });
                if !confirmed
                    && continuing_sag
                    && first.is_some_and(|(v, _)| v.candidate - s.candidate < LARGE_SHIFT)
                {
                    self.pending.drop = first;
                    self.value.apply(cell);
                    return why;
                }
                if !confirmed {
                    self.pending = Pending {
                        drop: Some((s, ObservationWindow::start(s.time))),
                        ..Default::default()
                    };
                    self.value.apply(cell);
                    return why;
                }
            }
            return accept(self, cell, normal);
        }
        self.pending.drop = None;
        if cell.charging {
            self.pending.recovery = None;
            self.pending.large = None;
            self.pending.sustained = None;
            self.pending.charge_tail = false;
        }
        // A gauge can briefly saturate during charging (e.g. 75, 100, 95).
        // Confirm the numeric endpoint separately from charge completion.
        // A cable transition, a lower reading or sleep breaks the streak.
        if cell.charging && cell.percent == 100 && !coarse {
            self.pending.plug = None;
            if Rise::observe(&mut self.pending.top, cell, s.time, policy.top_delay, gap).is_none() {
                self.value.apply(cell);
                return ConfirmRise;
            }
            return accept(self, cell, normal);
        }
        self.pending.top = None;
        if cell.charging {
            // A charge flag changes immediately, but a voltage surge at the
            // same instant cannot supply a large increase in stored charge.
            let jump = if policy.plug_jump > 0 {
                policy.plug_jump.clamp(5, 15)
            } else {
                10
            };
            let edge = prev.is_some_and(|o| {
                !o.charging
                    && ((s.mv > 0 && o.mv > 0 && s.mv - o.mv > policy.voltage_noise.max(40))
                        || (!wake && fresh && elapsed < 30 && (o.mv == 0 || s.mv == 0)))
            }) || self.restored;
            // Use the time normally required for a step to distinguish a
            // spike from a legitimate change after a slow polling interval.
            let atypical = policy.abrupt_charge(change, elapsed);
            if !coarse && ((change >= jump && (edge || self.pending.plug.is_some())) || atypical) {
                let start = *self.pending.plug.get_or_insert(s.time);
                let delay = if atypical {
                    policy.step_seconds.clamp(5, 30)
                } else {
                    (policy.cadence * 2).clamp(5, 30)
                };
                if s.time - start < delay {
                    self.value.apply(cell);
                    return PlugTransition;
                }
            }
            return accept(self, cell, normal);
        }
        self.pending.plug = None;
        // A recovering voltage is weak evidence while the gauge is unchanged.
        // Require a sustained observed floor, even at 100%. Never lock a
        // previously depressed reading indefinitely on a coarse gauge.
        if s.calibrated
            && !s.voltage_only
            && self
                .accepted
                .is_some_and(|p| p.calibrated && !p.charging && s.raw <= p.raw)
            && prev.is_some_and(|p| !p.charging)
        {
            self.pending.large = None;
            self.pending.sustained = None;
            self.pending.charge_tail = false;
            // A falling gauge opposes a voltage rise. Use the per-cell
            // discharge record to grade the evidence, never to invent a level.
            let opposed = self.accepted.is_some_and(|base| s.raw < base.raw);
            let delay = if !opposed && change >= LARGE_SHIFT && policy.recovered {
                // An independently observed return to the pre-dip voltage.
                // Still require three real reports with a common floor.
                (policy.cadence * 2).clamp(10, 30)
            } else if change <= policy.noise.max(3) || opposed {
                SESSION
            } else if policy.trusted_direction {
                SMALL_SHIFT_SEC / 2
            } else {
                SMALL_SHIFT_SEC
            };
            if let Some(value) = Recovery::observe(
                &mut self.pending.recovery,
                cell,
                s,
                fresh && !wake && !gap,
                delay,
            ) {
                value.apply(cell);
                return accept(self, cell, Reacquired);
            }
            self.value.apply(cell);
            return VoltageRecovery;
        }
        self.pending.recovery = None;
        if direct && !wake {
            let (_, start, votes) = self
                .pending
                .direct_rise
                .get_or_insert_with(|| (s.raw, s.time, ObservationWindow::start(s.time)));
            // Keep this stricter than the short, confirmed post-charge
            // tail. Three complete one-minute intervals or five separate
            // reports across several bursts must agree on the same level.
            // A burst of fast notifications followed by one much later
            // packet is not a continuously observed increase, even when
            // this device normally polls slowly.
            let late =
                votes.reports >= 2 && s.time - votes.last > ((votes.last - *start) * 3).max(60);
            if votes.advance(s.time, fresh && !gap && !late)
                && !late
                && ((votes.reports >= 4 && votes.observed >= 180)
                    || (votes.reports >= 5
                        && votes.bursts >= 3
                        && s.time.saturating_sub(*start) >= 300))
            {
                return accept(self, cell, Reacquired);
            }
        }
        let noise = policy.noise.max(if wake { 1 } else { 0 });
        let large = coarse
            || cell.percent == 100
            || change >= LARGE_SHIFT.max(noise + 1)
            || (policy.step > 1 && change >= policy.step && change > noise);
        let short = if policy.cadence > 0 {
            (policy.cadence * 2).clamp(10, CONFIRM_SEC)
        } else {
            CONFIRM_SEC
        };
        // Some gauges clear the charge bit before publishing their last
        // step. Only a contiguous, direct numeric rise beyond normal noise
        // can use this shorter window. Never extrapolate the missing step.
        self.pending.charge_tail = (self.pending.charge_tail || prev.is_some_and(|p| p.charging))
            && !gap
            && !wake
            && fresh
            && !large
            && !low
            && change > noise.max(1)
            && !s.calibrated
            && !s.voltage_only
            && s.raw == cell.percent
            && self.accepted.is_some_and(|base| {
                base.charging
                    && !base.calibrated
                    && base.raw == self.value.percent
                    && (base.mv == 0 || s.mv == 0 || base.mv - s.mv <= policy.voltage_noise)
            });
        // An upward correction is allowed even with a missing charge flag.
        // No time-based extrapolation. Only return a level actually observed.
        let confirmed = if large {
            Rise::observe(&mut self.pending.large, cell, s.time, short, gap)
        } else {
            self.pending.large = None;
            None
        };
        let confirmed = confirmed.or_else(|| {
            let slow = if self.pending.charge_tail {
                (policy.cadence * 2).clamp(120, SMALL_SHIFT_SEC)
            } else if self.saw_charging || policy.has_signal || cell.status == "normal" {
                1200
            } else if policy.cadence > 0 && change > noise {
                (policy.cadence * 6).clamp(120, SMALL_SHIFT_SEC)
            } else {
                SMALL_SHIFT_SEC
            };
            Rise::observe(&mut self.pending.sustained, cell, s.time, slow, gap)
        });
        if let Some(value) = confirmed {
            self.value = value;
            self.pending = Pending::default();
            self.value.apply(cell);
            return Reacquired;
        }
        self.value.apply(cell);
        ConfirmRise
    }
}

struct Source<'a> {
    now: i64,
    mv: i32,
    voltage_only: bool,
    profile: &'a calibration::Profile,
    low: i32,
}

impl Source<'_> {
    fn process(&self, r: &mut Option<Reading>, cell: &mut Component, stats: &mut Stats) {
        let now = self.now;
        let changed = stats.change_source(self.voltage_only, self.profile);
        if changed
            || r.as_ref().is_some_and(|o| {
                unit(&o.value.level) != unit(&cell.level)
                    || !(0..SESSION).contains(&now.saturating_sub(o.time))
            })
        {
            *r = None;
        }
        let raw = cell.percent;
        let raw_level = cell.level.clone();
        let mut calibrated = false;
        let peak = if cell.charging {
            self.mv.max(r.as_ref().map_or(0, |o| o.peak))
        } else {
            0
        };
        if !cell.full
            && cell.level.is_empty()
            && self.mv > 0
            && !matches!(
                self.profile.settings.reported_level,
                options::GaugeKind::StatusOnly | options::GaugeKind::Bars
            )
        {
            let estimate = if cell.charging {
                if self.voltage_only {
                    self.profile.charging(self.mv, peak)
                } else {
                    None
                }
            } else if raw > self.low
                && self.profile.near_maximum(self.mv)
                && r.as_ref().and_then(|o| o.accepted).is_some_and(|p| {
                    !p.charging
                        && p.raw == raw
                        && p.calibrated
                        && p.display >= 95
                        && p.candidate >= 95
                })
            {
                Some(100)
            } else if raw > self.low {
                self.profile.estimate(self.mv)
            } else {
                None
            };
            // An explicit low flag rules out a voltage-based upward correction.
            // Do not synthesize a percentage for the alarm threshold.
            if let Some(p) = estimate.filter(|p| !cell.low_signal || *p <= raw) {
                calibrated = true;
                cell.percent = p;
            }
        }
        let mut sample = Sample {
            time: now,
            raw,
            mv: self.mv,
            charging: cell.charging,
            rejected_curve: None,
            base_curve: None,
            local_delta: None,
            hardware_low: cell.low_signal,
            rebased: changed,
            candidate: cell.percent,
            display: cell.percent,
            reason: Reason::Initial,
            calibrated,
            voltage_only: self.voltage_only,
            phase: Default::default(),
        };
        if r.as_ref()
            .is_some_and(|state| state.restored && state.accepted.is_some_and(|x| x.calibrated))
            && !stats.same_calibration(self.profile)
        {
            *r = None;
        }
        if calibrated
            && !cell.charging
            && !self.voltage_only
            && !cell.low_signal
            && raw > self.low
            && r.as_ref()
                .is_none_or(|state| state.restored && state.accepted.is_none())
            && let Some(old) = stats.wake_baseline(self.profile, now, raw, cell.percent)
        {
            let mut prior = Reading::initial(
                Value {
                    percent: old.display,
                    level: String::new(),
                },
                old.time,
            );
            prior.accepted = Some(old);
            prior.previous = Some(old);
            *r = Some(prior);
        }
        if stats.observe_voltage(
            sample,
            self.profile,
            !cell.full && raw > self.low,
            cell.full && cell.full_signal,
        ) && calibrated
            && !self.voltage_only
            && !cell.charging
        {
            sample.rejected_curve = Some(sample.candidate);
            sample.calibrated = false;
            sample.candidate = raw;
            sample.display = raw;
            cell.percent = raw;
        }
        sample.phase = stats.observe_charge(
            sample,
            cell.full,
            cell.full_signal,
            !self.voltage_only && stats.numeric(),
        );
        stats.adapt(
            &mut sample,
            self.profile,
            self.low,
            cell.full,
            cell.full_signal,
        );
        if stats.baseline_changed(now) {
            *r = None;
        }
        cell.percent = sample.candidate;
        cell.inferred_full = sample.phase == learning::Phase::Likely;
        let state = if let Some(o) = r {
            sample.reason = o.decide(cell, sample, stats.policy(self.profile), self.low);
            o
        } else {
            r.insert(Reading::initial(Value::read(cell), now))
        };
        sample.display = cell.percent;
        if cell.inferred_full && cell.percent != 100 {
            cell.inferred_full = false;
            sample.phase = learning::Phase::Settling;
        }
        if sample.display == sample.candidate || sample.reason == Reason::Reacquired {
            sample.rebased |= state.accepted.is_some_and(|base| {
                !sample.charging
                    && !base.charging
                    && !cell.full
                    && base.display != sample.display
                    && (base.calibrated != sample.calibrated
                        || (sample.calibrated
                            && !sample.voltage_only
                            && (base.raw == sample.raw
                                || state.previous.is_some_and(|p| {
                                    p.calibrated && !p.charging && p.raw == sample.raw
                                })
                                || (base.raw > sample.raw && sample.display > base.display))
                            && base.display.abs_diff(sample.display) >= LARGE_SHIFT as u32))
            });
            state.accepted = Some(sample);
        }
        state.previous = Some(sample);
        state.peak = peak;
        state.time = now;
        state.restored = false;
        state.saw_charging |= sample.charging;
        stats.record(sample, raw_level, cell.level.clone());
    }
}

#[derive(Default)]
struct DeviceState {
    bluetooth_route: Option<(&'static str, bool)>,
    parts: BTreeMap<String, Option<Reading>>,
    profile: Option<std::sync::Arc<calibration::Profile>>,
}

#[derive(Default)]
pub(crate) struct Tracker {
    sessions: BTreeMap<String, DeviceState>,
    pub study: Study,
}

impl Tracker {
    pub fn restore(&mut self, key: &str, percent: i32, seen: i64) {
        if (0..=100).contains(&percent) {
            let mut r = Reading::initial(
                Value {
                    percent,
                    level: String::new(),
                },
                seen,
            );
            r.accepted = self.study.accepted_before_restart(key, percent, seen);
            r.previous = r.accepted;
            self.sessions
                .entry(key.into())
                .or_default()
                .parts
                .insert(String::new(), Some(r));
        }
    }
    pub(crate) fn reset_sessions(&mut self, key: Option<&str>) {
        self.study.clear(key);
        for (_, session) in self
            .sessions
            .iter_mut()
            .filter(|(k, _)| key.is_none_or(|wanted| wanted == k.as_str()))
        {
            for part in session.parts.values_mut().flatten() {
                part.pending = Pending::default();
                part.previous = None;
                part.accepted = None;
                part.peak = 0;
                part.saw_charging = false;
            }
        }
    }
    pub fn forget(&mut self, key: &str) {
        self.sessions.remove(key);
        self.study.pause(key, false);
    }
    pub fn prune(&mut self, now: i64) {
        self.sessions.retain(|_, s| {
            s.parts.retain(|_, r| {
                r.as_ref()
                    .is_some_and(|v| (0..SESSION).contains(&now.saturating_sub(v.time)))
            });
            !s.parts.is_empty()
        });
    }
    pub(crate) fn interrupt(&mut self, d: &Device) {
        let sleeping = d.asleep || d.radio_silent;
        if d.connected && !sleeping {
            // A missing or cached gauge alone cannot establish a disconnect.
            self.study.missing_level(&d.key);
        } else {
            self.study.pause(&d.key, sleeping);
        }
        if let Some(s) = self.sessions.get_mut(&d.key) {
            for part in s.parts.values_mut().flatten() {
                part.asleep |= sleeping;
                part.interrupt(d.connected || sleeping);
            }
        }
    }
    fn record_system_gauge(&mut self, d: &Device, now: i64) {
        // Windows aggregates the computer's packs. Record the exact gauge for
        // analysis, skipping the peripheral calibration and smoothing pipeline.
        let idle = d.discharge_unconfirmed();
        if idle {
            self.study.pause(&d.key, false);
        }
        let sample = Sample {
            time: now,
            raw: d.percent,
            mv: 0,
            charging: d.charging,
            rejected_curve: None,
            base_curve: None,
            local_delta: None,
            hardware_low: false,
            rebased: false,
            candidate: d.percent,
            display: d.percent,
            reason: Reason::Report,
            phase: if d.charging {
                learning::Phase::Charging
            } else {
                learning::Phase::Idle
            },
            calibrated: false,
            voltage_only: false,
        };
        self.study
            .stats(&d.key, "", "Percent", now)
            .record(sample, String::new(), String::new());
        // Do not include time spent on AC at a charge limit in discharge rates.
        if idle {
            self.study.pause(&d.key, false);
        }
    }

    pub fn adjust(&mut self, d: &mut Device, now: i64) {
        if d.key.is_empty() {
            return;
        }
        if !d.live() {
            if !d.replayed {
                self.interrupt(d);
            }
            return;
        }
        if d.key == crate::windows_devices::host::KEY {
            if !d.replayed {
                self.record_system_gauge(d, now);
            }
            return;
        }
        let profile = crate::hid::models::device_power(d);
        if !d.replayed && profile.settings.reported_level == options::GaugeKind::VoltageOnly {
            // Never compare a percentage derived from mV to the same voltage.
            // Existing voltage-only decoders may use an irregular table.
            let from_mv = |mv| {
                profile
                    .estimate(mv)
                    .or_else(|| profile.voltage(mv))
                    .unwrap_or(-1)
            };
            if d.batteries.is_empty() {
                if d.level.is_empty() && (!d.voltage_only || profile.settings.curve.is_some()) {
                    d.percent = from_mv(d.millivolts);
                }
            } else {
                for c in &mut d.batteries {
                    if c.reporting() && c.level.is_empty() {
                        c.percent = from_mv(c.millivolts);
                    }
                }
                d.summarize_batteries();
            }
            d.voltage_only = true;
            if !d.live() {
                self.interrupt(d);
                return;
            }
        }
        let key = &d.key;
        let state = self.sessions.entry(key.clone()).or_default();
        // Do not debounce one transport against the last sample of another.
        // Retain long-term calibration, but break the short-term trend.
        let route = d.bluetooth_sources.as_ref().and_then(|s| s.route());
        if state.bluetooth_route != route
            || state.profile.as_ref().is_some_and(|old| **old != *profile)
        {
            state.parts.clear();
            self.study.pause(key, true);
        }
        state.bluetooth_route = route;
        state.profile = Some(profile.clone());
        // Protect near-empty gauge values even without a low bit. This is a
        // measurement safeguard, independent of the user's notification levels.
        let low = i32::from(profile.settings.low_at.unwrap_or(20));
        let single = d.batteries.is_empty();
        let source = Source {
            now,
            mv: if single { d.millivolts } else { 0 },
            voltage_only: d.voltage_only,
            profile: &profile,
            low,
        };
        if !d.replayed {
            state.parts.retain(|name, _| {
                let keep = if single {
                    name.is_empty()
                } else {
                    d.batteries.iter().any(|c| c.name == *name)
                };
                if !keep {
                    self.study.reset_part(key, name, false);
                }
                keep
            });
        }
        let mut process = |c: &mut Component| {
            if !c.reporting() || !(0..=100).contains(&c.percent) {
                if !d.replayed {
                    state.parts.remove(&c.name);
                    self.study
                        .reset_part(key, &c.name, !c.online && c.status != "sleeping");
                }
                return;
            }
            if d.replayed || d.reception.as_ref().is_some_and(|r| r.repeated(&c.name)) {
                if let Some(Some(r)) = state.parts.get_mut(&c.name) {
                    if !d.replayed {
                        let interrupted = r.previous.is_some_and(|s| {
                            s.charging != c.charging
                                || s.hardware_low != c.low_signal
                                || (s.phase == learning::Phase::Confirmed) != c.full
                        });
                        // Fresh status alone can contradict a charge run. It
                        // supplies no new percentage, time or discharge step.
                        if interrupted {
                            r.interrupt(false);
                        }
                        self.study.status_only(key, c, interrupted);
                    }
                    r.value.apply(c);
                }
                return;
            }
            let stats = self
                .study
                .stats(key, &c.name, &format!("{:?}", unit(&c.level)), now);
            if stats.identify(d.battery_identity.as_deref(), now) {
                state.parts.remove(&c.name);
            }
            if let Some(id) = d.input_id.or(d.usb_id) {
                if stats.hardware.is_some_and(|prior| prior != id) {
                    state.parts.remove(&c.name);
                }
                stats.set_hardware(id, now);
            }
            let part_source = Source {
                mv: if single { source.mv } else { c.millivolts },
                ..source
            };
            part_source.process(state.parts.entry(c.name.clone()).or_default(), c, stats);
        };
        if single {
            let mut cell = Component {
                percent: d.percent,
                charging: d.charging,
                full: d.full,
                full_signal: d.full_signal,
                low_signal: d.low_signal,
                level: std::mem::take(&mut d.level),
                ..Default::default()
            };
            process(&mut cell);
            d.inferred_full = cell.inferred_full;
            d.percent = cell.percent;
            d.level = cell.level;
        } else {
            d.batteries.iter_mut().for_each(process);
            d.summarize_batteries();
        }
    }
}
