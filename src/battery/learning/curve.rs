//! Compare a configured discharge curve with independent gauge readings.
//! Neither is ground truth. Keep the two inputs independent of display holds.
use super::{Profile, Sample, Stats, Window};
use crate::battery::options::{GaugeKind, Origin, Preferred};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

const MAX_AGE: i64 = 30 * 86400;
const LEVELS: usize = 12;

#[derive(Clone, Copy, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Fit {
    #[default]
    Learning,
    Consistent,
    #[serde(alias = "fallback")]
    Divergent,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Voltage {
    // Typical successive changes while the gauge is steady, in mV.
    pub(super) charging: Window,
    pub(super) discharging: Window,
    quiet: Window,
    recoveries: VecDeque<(i64, u16, u16)>,
    comparisons: VecDeque<Comparison>,
    #[serde(skip)]
    sag: Option<(i64, i32, i32)>,
    #[serde(skip)]
    returned: Option<(i32, i64)>,
    #[serde(skip)]
    start: Option<Pair>,
    curve: Option<[u16; 21]>,
    levels: VecDeque<Pair>,
    fit: Fit,
    assessed_at: i64,
    #[serde(skip)]
    stable_since: Option<(i64, i32)>,
    #[serde(skip)]
    settling: Option<i64>,
    #[serde(skip)]
    pending: Vec<Pair>,
    #[serde(skip)]
    quiet_now: bool,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Comparison {
    at: i64,
    raw_drop: i32,
    curve_drop: i32,
    bias: i32,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Pair {
    at: i64,
    raw: u8,
    estimate: u8,
    spread: u8,
}

impl Pair {
    fn bias(self) -> i32 {
        i32::from(self.estimate) - i32::from(self.raw)
    }
}

fn median(mut values: Vec<i32>) -> Option<i32> {
    let n = values.len();
    if n == 0 {
        return None;
    }
    values.sort_unstable();
    Some((values[(n - 1) / 2] + values[n / 2]) / 2)
}

impl Voltage {
    pub(super) fn retire(&self) -> Self {
        Self {
            curve: self.curve,
            ..Default::default()
        }
    }
    pub(super) fn pause(&mut self) {
        self.sag = None;
        self.returned = None;
        self.start = None;
        self.stable_since = None;
        self.pending.clear();
        self.quiet_now = false;
        self.settling = None;
    }

    pub(super) fn prune(&mut self, now: i64) {
        self.comparisons
            .retain(|p| (0..365 * 86400).contains(&now.saturating_sub(p.at)));
        self.recoveries
            .retain(|p| (0..MAX_AGE).contains(&now.saturating_sub(p.0)));
        self.levels.retain(|p| {
            (0..MAX_AGE).contains(&now.saturating_sub(p.at))
                && p.raw <= 100
                && p.estimate <= 100
                && p.spread <= 100
        });
        while self.levels.len() > LEVELS {
            self.levels.pop_front();
        }
        if self.levels.len() < 6 || !(0..MAX_AGE).contains(&now.saturating_sub(self.assessed_at)) {
            self.fit = Fit::Learning;
        }
    }

    pub(super) fn report(&self) -> serde_json::Value {
        serde_json::json!({
            "chargingMv":self.charging.median(4),
            "dischargingMv":self.discharging.median(4),
            "quietMv":self.quiet.median(4),
            "quiet":self.quiet_now,
            "recoveryCount":self.recoveries.len(),
            "typicalSagMv":median(self.recoveries.iter().map(|x|i32::from(x.2)).collect()),
            "sagConfirmationSec":self.sag_delay(),
            "fit":self.curve.map(|_| self.fit),
            "levels":self.levels.len(),
            "bias":median(self.levels.iter().map(|p| p.bias()).collect()),
        })
    }

    // Only repeated, closely spaced gauge steps can corroborate a mismatch.
    // A gauge parked on one code or alternating between two codes gets no vote.
    fn evaluate(&mut self, hint: Option<u8>) {
        let mut steps = Vec::new();
        for (a, b) in self.levels.iter().zip(self.levels.iter().skip(1)) {
            if a.raw <= b.raw {
                steps.clear();
            } else {
                steps.push(i32::from(a.raw - b.raw));
            }
        }
        let n = steps.len() + 1;
        if n < 6 {
            return;
        }
        let first = self.levels.len() - n;
        let start = self.levels[first];
        let end = self.levels[self.levels.len() - 1];
        if end.at.saturating_sub(start.at) < 1800 {
            return;
        }
        let step = median(steps).unwrap().max(i32::from(hint.unwrap_or(1)));
        let span = i32::from(start.raw - end.raw);
        if step > 5 || span < 5 * step || span > 2 * (n as i32 - 1) * step {
            return;
        }
        let points = || self.levels.iter().skip(first);
        let spread = median(points().map(|p| i32::from(p.spread)).collect()).unwrap();
        let band = (step + 2 * spread).max(3);
        let large = (band * 2).max(8);
        let above = points().filter(|p| p.bias() >= large).count();
        let below = points().filter(|p| p.bias() <= -large).count();
        let close = points().filter(|p| p.bias().abs() <= band).count();
        // Use separate entry / exit bands. Agreement is evidence of consistency,
        // never a claim about the cell's true remaining capacity.
        if (above * 5 >= n * 4 && end.bias() >= large)
            || (below * 5 >= n * 4 && end.bias() <= -large)
        {
            self.fit = Fit::Divergent;
            self.assessed_at = end.at;
        } else if close * 5 >= n * 4 && end.bias().abs() <= band {
            self.fit = Fit::Consistent;
            self.assessed_at = end.at;
        } else if self.fit == Fit::Consistent {
            self.fit = Fit::Learning;
        }
    }

    // Corroborate only the same observed return, not any past recovery.
    pub(super) fn recovered(&self, previous: i64) -> bool {
        self.returned
            .is_some_and(|(_, at)| (0..=60).contains(&previous.saturating_sub(at)))
    }
    pub(super) fn sag_delay(&self) -> Option<i64> {
        if self.recoveries.len() < 3 {
            return None;
        }
        let sec = median(self.recoveries.iter().map(|x| i32::from(x.1)).collect())?;
        Some(i64::from(sec.clamp(20, 60)))
    }

    // Infer a temporary voltage sag only after the voltage actually returns.
    // No extrapolation, no application to charging, low flags or a moving gauge.
    fn transient(&mut self, old: Sample, s: Sample, tolerance: i32) {
        if s.charging
            || s.hardware_low
            || old.hardware_low
            || s.raw != old.raw
            || s.voltage_only
            || !s.calibrated
            || !old.calibrated
            || s.time - old.time > 60
        {
            self.sag = None;
            self.returned = None;
            return;
        }
        if self.returned.is_some_and(|(mv, at)| {
            s.mv.abs_diff(mv) > tolerance as u32 || s.time.saturating_sub(at) > 60
        }) {
            self.returned = None;
        }
        if let Some((at, base, min)) = self.sag {
            let dt = s.time.saturating_sub(at);
            if !(1..=90).contains(&dt) {
                self.sag = None;
            } else if s.mv >= base - tolerance {
                if s.mv <= base + tolerance && dt >= 2 {
                    if self.recoveries.len() >= 12 {
                        self.recoveries.pop_front();
                    }
                    self.returned = Some((base, s.time));
                    self.recoveries.push_back((
                        s.time,
                        dt as u16,
                        (base - min).clamp(0, 65535) as u16,
                    ));
                }
                self.sag = None;
            } else {
                self.sag = Some((at, base, min.min(s.mv)))
            }
        } else if old.mv - s.mv > tolerance * 2 && old.candidate - s.candidate >= 5 {
            self.returned = None;
            self.sag = Some((s.time, old.mv, s.mv))
        }
    }
    // One vote per non-overlapping, stable discharge interval. A persistent
    // offset alone cannot decide which input is correct. Record direction and
    // scale independently; reversed movement is stronger evidence than offset.
    fn compare(&mut self, p: Pair, hint: Option<u8>) {
        let start = *self.start.get_or_insert(p);
        let elapsed = p.at.saturating_sub(start.at);
        let drop = i32::from(start.raw) - i32::from(p.raw);
        if !(0..=14 * 86400).contains(&elapsed) || drop < 0 {
            self.start = Some(p);
        } else if drop >= 10.max(3 * i32::from(hint.unwrap_or(1))) && elapsed >= 1800 {
            let valid = self
                .levels
                .iter()
                .rev()
                .take_while(|x| x.at >= start.at)
                .collect::<Vec<_>>();
            if valid.len() >= 4
                && valid.windows(2).all(|w| w[0].raw < w[1].raw)
                && self.comparisons.back().is_none_or(|c| c.at < p.at)
            {
                if self.comparisons.len() >= 12 {
                    self.comparisons.pop_front();
                }
                self.comparisons.push_back(Comparison {
                    at: p.at,
                    raw_drop: drop,
                    curve_drop: i32::from(start.estimate) - i32::from(p.estimate),
                    bias: p.bias(),
                });
            }
            self.start = Some(p);
        }
    }
    fn reversed(&self) -> bool {
        self.comparisons.len() >= 3
            && self
                .comparisons
                .iter()
                .rev()
                .take(3)
                .all(|c| c.curve_drop <= -5 && c.raw_drop >= 10)
    }
    fn push(&mut self, mut point: Pair, hint: Option<u8>) {
        if self
            .pending
            .last()
            .is_some_and(|p| point.at.saturating_sub(p.at) < 60)
        {
            return;
        }
        self.pending.push(point);
        if self.pending.len() < 3 {
            return;
        }
        self.pending.sort_by_key(|p| p.estimate);
        point.estimate = self.pending[1].estimate;
        point.spread = self
            .pending
            .iter()
            .map(|p| p.spread)
            .max()
            .unwrap_or(0)
            .max(self.pending[2].estimate - self.pending[0].estimate);
        self.pending.clear();
        if point.spread > 3 {
            return;
        }
        if let Some(last) = self.levels.back_mut() {
            if last.raw == point.raw {
                // Refresh a slow gauge without giving a long plateau extra votes.
                *last = point;
                return;
            }
            if point.at <= last.at {
                return;
            }
        }
        self.compare(point, hint);
        self.levels.push_back(point);
        if self.levels.len() > LEVELS {
            self.levels.pop_front();
        }
        self.evaluate(hint);
    }
}

impl Stats {
    // This is a confidence check on direction, not a reference for absolute
    // capacity. Require independent, non-overlapping discharge intervals.
    pub(super) fn trusted_direction(&self) -> bool {
        self.anchors.winner(self.resolution()) == Some(false)
            || (self.voltage.comparisons.len() >= 3
                && self.voltage.comparisons.iter().rev().take(3).all(|c| {
                    c.raw_drop >= 10
                        && c.curve_drop > 0
                        && c.raw_drop.abs_diff(c.curve_drop) <= (c.raw_drop / 2) as u32
                }))
    }
    pub(in crate::battery) fn same_calibration(&self, p: &Profile) -> bool {
        self.configured == p.settings && self.voltage.curve == p.discharge
    }
    pub(super) fn unresolved(&self) -> bool {
        let Some(s) = self.recent.back().map(|e| e.sample) else {
            return false;
        };
        if (!s.calibrated && s.reason != super::Reason::SourceChange)
            || s.voltage_only
            || s.charging
            || !self.numeric()
            || self.configured.preferred_source != Preferred::Auto
            || self.anchors.winner(self.resolution()).is_some()
        {
            return false;
        }
        // A transient candidate closer to the gauge does not resolve a
        // conflict while the display is still holding the old measurement.
        let gap = s.raw.abs_diff(s.candidate).max(s.raw.abs_diff(s.display));
        // A weakly sourced table needs positive support even at a smaller
        // difference. No provenance alone can settle a large contradiction.
        let large = match self.configured.curve_source {
            Origin::Generic | Origin::Community | Origin::Unknown | Origin::Learned => 10,
            _ => 15,
        };
        gap >= self.resolution().clamp(4, 10) as u32 * 2
            && (self.voltage.fit == Fit::Divergent || gap >= large || self.voltage.reversed())
    }
    pub(super) fn curve_assessment(&self) -> serde_json::Value {
        let v = &self.voltage;
        let step = self.resolution();
        let scope = match self.configured.curve_source {
            Origin::ManufacturerReference | Origin::Generic => "reference",
            Origin::Manufacturer | Origin::Measured => "declared",
            Origin::Learned => "local",
            _ => "unverified",
        };
        let applicable = self.recent.back().is_some_and(|e| {
            let s = e.sample;
            v.curve
                .is_some_and(|c| (i32::from(c[0])..=i32::from(c[20])).contains(&s.mv))
                && self.numeric()
                && !s.voltage_only
                && !s.charging
                && !s.hardware_low
                && s.reason != super::Reason::ExplicitFull
        });
        let evidence = if v.curve.is_none() {
            "unavailable"
        } else if self.anchors.winner(step).is_some() {
            "hardwareEvents"
        } else if v.reversed() {
            "contradicted"
        } else if self.unresolved() {
            "conflict"
        } else if v.fit == Fit::Consistent {
            "consistent"
        } else {
            "unconfirmed"
        };
        serde_json::json!({"applicable":applicable,"scope":scope,"source":self.configured.curve_source,
            "matchingBindings":v.curve.as_ref().map(crate::hid::models::curve_bindings),
            "rangeMv":v.curve.map(|c|[c[0],c[20]]),"evidence":evidence,
            "comparisons":v.comparisons,"directionSupported":self.trusted_direction(),"uncertain":self.unresolved()})
    }
    pub(in crate::battery) fn observe_voltage(
        &mut self,
        s: Sample,
        profile: &Profile,
        eligible: bool,
        hardware_full: bool,
    ) -> bool {
        let curve = (!s.voltage_only).then_some(profile.discharge).flatten();
        if self.configured != profile.settings
            || self.voltage_source != s.voltage_only
            || self.voltage.curve != curve
        {
            if self.voltage.curve != curve
                || self.configured.reported_level != profile.settings.reported_level
                || self.voltage_source != s.voltage_only
                || self.configured.resolution != profile.settings.resolution
                || !profile.settings.learning
            {
                self.adaptive = Default::default();
            }
            self.configured = profile.settings.clone();
            self.voltage_source = s.voltage_only;
            self.anchors = Default::default();
            self.voltage = Voltage {
                curve,
                ..Default::default()
            };
        }
        let step = self
            .resolution()
            .max(i32::from(profile.step_percent.unwrap_or(1)));
        self.voltage.prune(s.time);
        if profile.settings.learning
            && matches!(self.scale.as_str(), "" | "Percent")
            && !matches!(
                profile.settings.reported_level,
                crate::battery::options::GaugeKind::Bars
                    | crate::battery::options::GaugeKind::StatusOnly
            )
        {
            self.anchors.prune(s.time);
            self.anchors
                .observe(s, profile, hardware_full, s.hardware_low, step);
        }
        // A signed reference table is still a hypothesis. Repeated contrary
        // direction excludes it in Auto, unless independent endpoints endorse it.
        let prefer_raw = self.anchors.prefer_raw(profile, step)
            || (profile.settings.learning
                && profile.settings.preferred_source == Preferred::Auto
                && self.anchors.winner(step).is_none()
                && self.voltage.reversed()
                && !matches!(
                    profile.settings.reported_level,
                    GaugeKind::CoarsePercentage | GaugeKind::VoltageOnly
                ));
        if !profile.settings.learning {
            return prefer_raw;
        }
        if s.mv <= 0 && profile.discharge.is_none() && self.voltage.curve.is_none() {
            self.voltage.pause();
            return false;
        }

        let v = &mut self.voltage;

        if s.mv <= 0 || self.scale != "Percent" {
            v.pause();
            return prefer_raw;
        }
        let max_gap = (self.intervals.median(5).unwrap_or(60) * 4).clamp(180, 1200);
        if self.previous.is_some_and(|o| o.time == s.time) {
            return prefer_raw;
        }
        let prev = self.previous.filter(|o| {
            !self.asleep
                && o.mv > 0
                && o.voltage_only == s.voltage_only
                && o.charging == s.charging
                && (1..=max_gap).contains(&s.time.saturating_sub(o.time))
        });
        let Some(o) = prev else {
            v.pause();
            v.settling = Some(s.time);
            return prefer_raw;
        };
        let change = o.mv.abs_diff(s.mv).min(500) as u16;
        let steady = s.raw == o.raw;
        let typical = v.discharging.median(4).unwrap_or(0).clamp(0, 50);
        // Never let persistent oscillation train itself into a quiet signal.
        // Bound both the step and the accumulated drift from the starting voltage.
        let baseline = v.quiet.median(4).unwrap_or(typical);
        let tolerance =
            (baseline * 3).clamp(i64::from(s.mv / 1000).max(1), i64::from(s.mv / 250).max(1));
        v.transient(o, s, tolerance as i32);
        let calm = i64::from(change) <= tolerance;
        if !steady || !calm {
            v.stable_since = None;
            v.pending.clear();
        }
        if v.stable_since
            .is_some_and(|(_, mv)| i64::from(s.mv.abs_diff(mv)) > 2 * tolerance)
        {
            v.stable_since = None;
            v.pending.clear();
        }
        // Quiet means a stable signal. No inference about physical inactivity.
        v.quiet_now = !s.charging
            && steady
            && calm
            && s.time
                .saturating_sub(v.stable_since.get_or_insert((s.time, s.mv)).0)
                >= 300;
        if steady {
            if s.charging {
                v.charging.push(change);
            } else if v.quiet_now {
                v.quiet.push(change);
            } else {
                v.discharging.push(change);
            }
        }
        if s.charging || s.hardware_low || hardware_full || !eligible {
            v.start = None;
            v.sag = None;
        }
        let Some(estimate) = profile.estimate(s.mv).filter(|_| {
            curve.is_some()
                && eligible
                && !s.hardware_low
                && !s.charging
                && steady
                && calm
                && (1..100).contains(&s.raw)
                && v.settling.is_none_or(|at| s.time.saturating_sub(at) >= 120)
        }) else {
            v.pending.clear();
            return prefer_raw;
        };
        // Convert measured voltage jitter using the local slope of this table.
        let noise = if v.quiet_now {
            v.quiet.median(4).unwrap_or(typical)
        } else {
            typical
        };
        let noise = noise.clamp(0, 50) as i32;
        let spread = [s.mv - noise, s.mv + noise]
            .into_iter()
            .filter_map(|mv| profile.estimate(mv))
            .map(|p| p.abs_diff(estimate))
            .max()
            .unwrap_or(0);
        v.push(
            Pair {
                at: s.time,
                raw: s.raw as u8,
                estimate: estimate as u8,
                spread: spread as u8,
            },
            profile.step_percent,
        );
        prefer_raw
    }
}
