//! Compare a configured discharge curve with independent gauge readings.
//! Neither is ground truth. Keep the two inputs independent of display holds.
use super::{Profile, Sample, Stats, Window};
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
        self.stable_since = None;
        self.pending.clear();
        self.quiet_now = false;
        self.settling = None;
    }

    pub(super) fn prune(&mut self, now: i64) {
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
        self.levels.push_back(point);
        if self.levels.len() > LEVELS {
            self.levels.pop_front();
        }
        self.evaluate(hint);
    }
}

impl Stats {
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
        let prefer_raw = self.anchors.prefer_raw(profile, step);
        if !profile.settings.learning {
            return prefer_raw;
        }
        if s.mv <= 0 && profile.discharge.is_none() && self.voltage.curve.is_none() {
            self.voltage.pause();
            return false;
        }

        let v = &mut self.voltage;
        v.prune(s.time);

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
        let Some(estimate) = profile.estimate(s.mv).filter(|_| {
            curve.is_some()
                && eligible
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
