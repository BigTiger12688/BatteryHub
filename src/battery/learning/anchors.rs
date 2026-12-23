//! Compare the two *inputs* at independent hardware events, never the display.
//! These checks measure consistency at known landmarks, not true cell capacity.
use super::{Profile, Sample};
use crate::battery::options::{GaugeKind, Preferred};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Anchors {
    checks: VecDeque<Check>,
    full_seen: bool,
    low_seen: bool,
    #[serde(skip)]
    pending: Option<Check>,
    #[serde(skip)]
    previous_low: Option<bool>,
    #[serde(skip)]
    charging_since: Option<i64>,
    #[serde(skip)]
    discharging_since: Option<i64>,
    #[serde(skip)]
    last: i64,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Check {
    at: i64,
    full: bool,
    reference: Option<u8>,
    raw: Option<u8>,
    curve: Option<u8>,
    // Freeze the prior choice before observing this event's result.
    selected_raw: bool,
}

impl Anchors {
    pub(super) fn pause(&mut self) {
        self.pending = None;
        self.previous_low = None;
        self.charging_since = None;
        self.discharging_since = None;
        self.last = 0;
    }
    pub(super) fn prune(&mut self, now: i64) {
        self.checks
            .retain(|a| (0..365 * 86400).contains(&now.saturating_sub(a.at)));
        while self.checks.len() > 24 {
            self.checks.pop_front();
        }
    }
    fn paired(&self) -> impl Iterator<Item = (bool, i32, i32, bool)> + '_ {
        self.checks.iter().filter_map(|a| {
            let target = a.reference?;
            Some((
                a.full,
                i32::from(a.raw?.abs_diff(target)),
                i32::from(a.curve?.abs_diff(target)),
                a.selected_raw,
            ))
        })
    }
    // Require replication at both ends. A low threshold alone says nothing
    // about the top of the range and a full flag alone says nothing about drain.
    pub(super) fn winner(&self, step: i32) -> Option<bool> {
        let mut wins = [[0; 2]; 2];
        let mut totals = [0; 2];
        for (full, raw, curve, _) in self.paired() {
            let i = usize::from(full);
            totals[i] += 1;
            let band = step.max(3);
            if raw.min(curve) <= band && (raw - curve).abs() >= 8.max(2 * band) {
                wins[usize::from(raw < curve)][i] += 1;
            }
        }
        [true, false].into_iter().find(|&raw| {
            (0..2).all(|i| {
                let n = wins[usize::from(raw)][i];
                n >= 2 && n * 5 >= totals[i] * 4
            })
        })
    }
    pub(super) fn prefer_raw(&self, p: &Profile, step: i32) -> bool {
        let opt = &p.settings;
        match opt.preferred_source {
            Preferred::Reported => true,
            Preferred::VoltageCurve => false,
            Preferred::Auto => {
                let default = opt.reported_level == GaugeKind::FuelGauge;
                if opt.learning {
                    self.winner(step).unwrap_or(default)
                } else {
                    default
                }
            }
        }
    }
    pub(super) fn report(&self, step: i32) -> serde_json::Value {
        let mut n = 0;
        let (mut raw, mut curve, mut selected) = (0, 0, 0);
        for (_, r, c, s) in self.paired() {
            n += 1;
            raw += r;
            curve += c;
            selected += if s { r } else { c };
        }
        let mean = |x: i32| (n > 0).then(|| (f64::from(x) * 10. / f64::from(n)).round() / 10.);
        let full = self.checks.iter().filter(|a| a.full).count();
        serde_json::json!({"full":full,"low":self.checks.len()-full,"paired":n,
            "rawError":mean(raw),"curveError":mean(curve),"priorError":mean(selected),
            "winner":self.winner(step).map(|raw|if raw {"reported"} else {"voltageCurve"}),"events":self.checks})
    }
    pub(super) fn observe(&mut self, s: Sample, p: &Profile, full: bool, low: bool, step: i32) {
        if self.last == s.time {
            return;
        }
        if !(1..=180).contains(&s.time.saturating_sub(self.last)) {
            self.pause();
        }
        self.last = s.time;
        let edge = self.previous_low.replace(low) == Some(false);
        if s.charging {
            self.discharging_since = None;
            if s.time - *self.charging_since.get_or_insert(s.time) >= 120 {
                self.low_seen = false;
                self.full_seen = false;
            }
            self.pending = None;
            return;
        }
        self.charging_since = None;
        let stable = s.time - *self.discharging_since.get_or_insert(s.time) >= 120;

        if full == low || !stable || (full && self.full_seen) || (low && self.low_seen) {
            self.pending = None;
            return;
        }
        let curve = p.estimate(s.mv);
        if let Some(a) = self.pending.filter(|a| a.full == full) {
            if s.time - a.at < 10 {
                return;
            }
            self.pending = None;
            if a.raw.is_some_and(|r| s.raw.abs_diff(i32::from(r)) > 2)
                || a.curve
                    .is_some_and(|c| curve.is_none_or(|v| v.abs_diff(i32::from(c)) > 2))
            {
                return;
            }
            if full {
                self.full_seen = true;
            } else {
                self.low_seen = true;
            }
            self.checks.push_back(a);
            self.prune(s.time);
        } else if full || edge {
            self.pending = Some(Check {
                at: s.time,
                full,
                reference: if full { Some(100) } else { p.settings.low_at },
                raw: (!s.voltage_only).then_some(s.raw as u8),
                curve: curve.map(|v| v as u8),
                selected_raw: self.prefer_raw(p, step),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_inference_from_one_end_unknown_threshold_or_expired_checks() {
        let mut a = Anchors::default();
        let high = Check {
            at: 100,
            full: true,
            reference: Some(100),
            raw: Some(100),
            curve: Some(79),
            selected_raw: false,
        };
        let low = Check {
            at: 200,
            full: false,
            reference: None,
            raw: Some(10),
            curve: Some(37),
            selected_raw: false,
        };
        a.checks.extend([high, high, low, low]);
        assert_eq!(a.winner(1), None);
        assert_eq!(a.report(1)["paired"], 2);
        let known = Check {
            reference: Some(10),
            ..low
        };
        a.checks.extend([known, known]);
        assert_eq!(a.winner(1), Some(true));
        assert_eq!(a.report(1)["priorError"], 24.);
        assert_eq!(a.winner(15), None);
        a.checks.push_back(Check {
            raw: Some(32),
            curve: Some(10),
            ..known
        });
        assert_eq!(a.winner(1), None);
        a.prune(365 * 86400 + 201);
        assert!(a.checks.is_empty());
    }
}
