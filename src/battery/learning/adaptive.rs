//! Per-cell, prequential estimates. Clocks and validation targets depend only on
//! fresh sensor observations. Historical time consistency is NOT an SOC label.
use super::{Phase, Profile, Sample, Stats};
use crate::battery::options::{GaugeKind, Preferred};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

const AGE: i64 = 730 * 86400;
fn fresh(now: i64, at: i64) -> bool {
    at > 0 && (0..AGE).contains(&now.saturating_sub(at))
}
fn push<T>(q: &mut VecDeque<T>, v: T, max: usize) {
    while q.len() >= max {
        q.pop_front();
    }
    q.push_back(v);
}
fn median(it: impl Iterator<Item = i64>) -> Option<i64> {
    let mut a: Vec<_> = it.collect();
    a.sort_unstable();
    a.get(a.len() / 2).copied()
}
// Weight recent observations without manufacturing additional validation runs.
// Time is measured relative to the last real reading, never wall-clock replay time.
fn aged_median(items: impl Iterator<Item = (i64, i64)>) -> Option<i64> {
    let mut rows: Vec<_> = items.collect();
    let latest = rows.iter().map(|r| r.0).max()?;
    rows.sort_unstable_by_key(|r| r.1);
    let weight = |at: i64| 1. / (1. + latest.saturating_sub(at) as f64 / (90. * 86400.));
    let half = rows.iter().map(|r| weight(r.0)).sum::<f64>() / 2.;
    let mut sum = 0.;
    for (at, value) in rows {
        sum += weight(at);
        if sum > half {
            return Some(value);
        }
    }
    None
}
fn mean(it: impl Iterator<Item = i64>) -> Option<f64> {
    let (sum, n) = it.fold((0., 0), |(s, n), x| (s + x as f64, n + 1));
    (n > 0).then(|| (sum * 10. / n as f64).round() / 10.)
}

// A prediction is frozen at the previous confirmed transition. Never score
// the initial partial dwell, extrapolate across a gap or count repeated polls.
#[derive(Default, Serialize, Deserialize)]
struct Timing {
    samples: VecDeque<(i64, i64, Option<i64>)>,
}
impl Timing {
    fn predict(&self) -> Option<i64> {
        (self.samples.len() >= 3)
            .then(|| aged_median(self.samples.iter().map(|x| (x.0, x.1))))
            .flatten()
    }
    fn add(&mut self, at: i64, dt: i64, pred: Option<i64>) -> bool {
        push(
            &mut self.samples,
            (at, dt, pred.map(|p| (dt - p).abs())),
            12,
        );
        let n = self.samples.len();
        if n < 9 {
            return false;
        }
        let base = median(self.samples.iter().take(n - 3).map(|x| x.1)).unwrap();
        let recent = self.samples.iter().rev().take(3);
        recent.clone().all(|x| x.1 > base * 3) || recent.clone().all(|x| x.1 * 3 < base)
    }
    fn report(&self) -> Value {
        let errors = self.samples.iter().filter_map(|x| x.2);
        json!({"n":self.samples.len(),"secondsPerPoint":self.predict(),"tests":errors.clone().count(),"maeSeconds":mean(errors)})
    }
}
#[derive(Default)]
struct Clock {
    pending: Option<(i64, i32)>,
    last_level: Option<i32>,
    start: Option<(i64, i32, Option<i64>)>,
    last: VecDeque<i64>,
}
fn bin(v: i32) -> u8 {
    ((v - 1).clamp(0, 99) / 10) as u8
}
impl Clock {
    fn confirm(&mut self, at: i64, v: i32, bands: &mut BTreeMap<u8, Band>, curve: bool) -> bool {
        let Some((t, x)) = self.pending else {
            self.pending = Some((at, v));
            return false;
        };
        if v != x {
            self.pending = Some((at, v))
        }
        if at - t < 10 || v > x || x - v > 2 {
            return false;
        }
        let Some(prev) = self.last_level.replace(x) else {
            return false;
        };
        self.step(t, prev, x, bands, curve)
    }
    fn step(
        &mut self,
        at: i64,
        prev: i32,
        v: i32,
        bands: &mut BTreeMap<u8, Band>,
        curve: bool,
    ) -> bool {
        if v == prev {
            return false;
        }
        if !(1..=10).contains(&(prev - v)) {
            *self = Self {
                last_level: Some(v),
                pending: self.pending,
                ..Default::default()
            };
            return false;
        }
        let mut drift = false;
        if let Some((t, from, pred)) = self.start {
            let dt = (at - t) / (prev - v) as i64;
            if from == prev && bin(prev) == bin(v + 1) && (10..=86400 * 14).contains(&dt) {
                let b = bands.entry(bin(prev)).or_default();
                drift = if curve { &mut b.curve } else { &mut b.raw }.add(at, dt, pred);
                push(&mut self.last, dt, 6);
            } else {
                self.last.clear()
            }
        }
        let pred = bands
            .get(&bin(v))
            .and_then(|b| if curve { &b.curve } else { &b.raw }.predict());
        self.start = Some((at, v, pred));
        drift
    }
    fn accelerated(&self) -> bool {
        self.last.len() == 6
            && median(self.last.iter().take(4).copied())
                .is_some_and(|base| self.last.iter().rev().take(2).all(|x| x * 2 < base))
    }
}

// One observation per complete passage of a local band. The middle is
// evaluated only when the two independently reported edges have arrived.
#[derive(Serialize, Deserialize)]
struct Pass {
    at: i64,
    raw_error: i32,
    curve_error: i32,
    prediction: Option<i32>,
}
#[derive(Default, Serialize, Deserialize)]
struct Band {
    raw: Timing,
    curve: Timing,
    checks: VecDeque<Pass>,
}
impl Band {
    fn proposal(&self) -> Option<i32> {
        if self.checks.len() < 3 {
            return None;
        }
        let d = aged_median(self.checks.iter().map(|x| (x.at, x.curve_error as i64)))? as i32;
        (d != 0
            && d.abs() <= 3
            && self
                .checks
                .iter()
                .rev()
                .take(3)
                .all(|x| x.curve_error.signum() == d.signum() && (x.curve_error - d).abs() <= 1))
        .then_some(d)
    }
    fn correction(&self, n: usize, cap: i32) -> i32 {
        let Some(d) = self.proposal() else { return 0 };
        let ok = self
            .checks
            .iter()
            .rev()
            .take(n)
            .filter(|x| {
                x.prediction == Some(d)
                    && (x.curve_error - d).abs() < x.curve_error.abs()
                    && x.raw_error.abs() <= 1
            })
            .count();
        if ok == n { d.clamp(-cap, cap) } else { 0 }
    }
    fn report(&self, id: u8, n: usize, cap: i32) -> Value {
        let tested = self.checks.iter().filter(|x| x.prediction.is_some());
        json!({"from":id*10,"to":id*10+10,"raw":self.raw.report(),"curve":self.curve.report(),
            "passes":self.checks.len(),"tests":tested.clone().count(),
            "rawMae":mean(tested.clone().map(|x|x.raw_error.abs() as i64)),
            "curveMae":mean(tested.clone().map(|x|x.curve_error.abs() as i64)),
            "adjustedMae":mean(tested.map(|x|(x.curve_error-x.prediction.unwrap()).abs() as i64)),
            "validatedDelta":self.correction(n,cap)})
    }
}

#[derive(Clone, Copy)]
struct Point {
    at: i64,
    raw: i32,
    curve: Option<i32>,
}
#[derive(Default)]
struct Passage {
    start: Option<Point>,
    middle: Option<Point>,
    steps: usize,
    curve_steps: usize,
    prediction: Option<i32>,
}
impl Passage {
    fn observe(&mut self, o: Point, s: Point, bands: &mut BTreeMap<u8, Band>) {
        let (Some(a), Some(b)) = (o.curve, s.curve) else {
            *self = Self::default();
            return;
        };
        if s.raw > o.raw || b > a || o.raw - s.raw > 2 || a - b > 4 || (s.raw - b).abs() > 3 {
            *self = Self::default();
            return;
        }
        self.curve_steps += usize::from(a != b);
        if s.raw == o.raw {
            return;
        }
        self.steps += 1;
        if s.raw % 10 == 5 {
            self.middle = Some(s)
        }
        if s.raw % 10 != 0 {
            return;
        }
        if (s.raw - b).abs() <= 1 {
            if let (Some(start), Some(mid)) = (self.start, self.middle)
                && start.raw - s.raw == 10
                && self.steps >= 7
                && self.curve_steps >= 4
                && s.at - start.at >= 300
                && mid.at > start.at
                && mid.at < s.at
            {
                let reference = start.raw
                    - ((10 * (mid.at - start.at) + (s.at - start.at) / 2) / (s.at - start.at))
                        as i32;
                let band = bands.entry(bin(start.raw)).or_default();
                push(
                    &mut band.checks,
                    Pass {
                        at: s.at,
                        raw_error: reference - mid.raw,
                        curve_error: reference - mid.curve.unwrap(),
                        prediction: self.prediction,
                    },
                    16,
                );
            }
            *self = Self {
                start: Some(s),
                prediction: bands.get(&bin(s.raw)).and_then(Band::proposal),
                ..Default::default()
            };
        } else {
            *self = Self::default()
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Model {
    bands: BTreeMap<u8, Band>,
    // Recorded independently: level on a sustained plateau after unplugging,
    // and last reading before a rapid fall, disconnect and confirmed recharge.
    tops: VecDeque<(i64, i32)>,
    tails: VecDeque<(i64, i32)>,
    span: Option<(i32, i32)>,
    #[serde(skip)]
    span_before: Option<(i64, Option<(i32, i32)>)>,
    voltage: bool,
    charging: bool,
    full: bool,
    low: bool,
    changed: Option<i64>,
    #[serde(skip)]
    live: Live,
}
#[derive(Default)]
struct Live {
    last: Option<Point>,
    pending: Option<Point>,
    raw: Clock,
    curve: Clock,
    pass: Passage,
    tail: Option<Point>,
    charge_start: Option<(i64, i32)>,
    plateau: Option<(i64, i32)>,
    unplug: Option<(i64, i32)>,
    settle_until: i64,
}
fn consensus(q: &VecDeque<(i64, i32)>) -> Option<i32> {
    if q.len() < 3 {
        return None;
    }
    let v = median(q.iter().rev().take(3).map(|x| x.1 as i64))? as i32;
    q.iter()
        .rev()
        .take(3)
        .all(|x| (x.1 - v).abs() <= 2)
        .then_some(v)
}
impl Model {
    pub(super) fn current(&self, now: i64) -> bool {
        self.bands.values().any(|b| {
            b.raw
                .samples
                .iter()
                .chain(&b.curve.samples)
                .any(|x| fresh(now, x.0))
                || b.checks.iter().any(|x| fresh(now, x.at))
        }) || self.tops.iter().chain(&self.tails).any(|x| fresh(now, x.0))
    }
    pub(super) fn prune(&mut self, now: i64) {
        self.tops.retain(|x| fresh(now, x.0));
        self.tails.retain(|x| fresh(now, x.0));
        self.bands.retain(|k, b| {
            b.raw.samples.retain(|x| fresh(now, x.0));
            b.curve.samples.retain(|x| fresh(now, x.0));
            b.checks.retain(|x| fresh(now, x.at));
            *k < 10
                && !(b.raw.samples.is_empty() && b.curve.samples.is_empty() && b.checks.is_empty())
        });
    }
    pub(super) fn pause(&mut self, sleep: bool) {
        let l = &self.live;
        let candidate = if sleep {
            None
        } else {
            l.tail.or_else(|| {
                l.last.filter(|x| {
                    l.raw.accelerated()
                        && self
                            .span
                            .is_some_and(|(lo, hi)| hi - lo >= 20 && x.raw <= lo + 2)
                })
            })
        };
        self.live = Live {
            tail: candidate,
            ..Default::default()
        };
    }
    fn endpoints(&mut self, s: Sample, previous: Option<Sample>) {
        let l = &mut self.live;
        if s.hardware_low {
            // A low warning contradicts a high plateau. Require a new
            // observation period before accepting another top candidate.
            l.charge_start = None;
            l.plateau = None;
            l.unplug = None;
            return;
        }
        if s.charging {
            let (at, v) = *l.charge_start.get_or_insert((s.time, s.raw));
            if let Some(t) = l.tail {
                if at - t.at > 1800 || at < t.at || (v - t.raw).abs() > 5 {
                    l.tail = None
                } else if s.time - at >= 120 && s.raw >= v + 2 {
                    push(&mut self.tails, (s.time, t.raw), 8);
                    l.tail = None;
                }
            }
            l.unplug = None;
            if l.plateau.is_none_or(|(_, r)| r != s.raw) {
                l.plateau = Some((s.time, s.raw))
            }
        } else {
            l.tail = None;
            if let Some((at, v)) = l.charge_start.take()
                && let Some((since, top)) = l.plateau.take()
                // The first unplugged reading cannot establish when charging
                // stopped. Require the last positive reading to cover both spans.
                && let Some(end) = previous.filter(|p| p.charging)
                && end.time - at >= 600
                && end.time - since >= 180
                && top - v >= 5
                && (s.raw - top).abs() <= 2
                && self.span.is_some_and(|(_, hi)| top >= hi - 1)
            {
                l.unplug = Some((s.time, top))
            }
            if let Some((at, v)) = l.unplug {
                if (s.raw - v).abs() > 2 {
                    l.unplug = None
                } else if s.time - at >= 120 {
                    push(&mut self.tops, (s.time, s.raw), 8);
                    l.unplug = None
                }
            }
        }
    }
    fn sample(&mut self, p: Point) {
        let l = &mut self.live;
        let drift = l.raw.confirm(p.at, p.raw, &mut self.bands, false);
        let drift_curve = if let Some(v) = p.curve {
            l.curve.confirm(p.at, v, &mut self.bands, true)
        } else {
            l.curve = Clock::default();
            false
        };
        if drift || drift_curve {
            *self = Self {
                changed: Some(p.at),
                ..Default::default()
            };
            return;
        }
        let Some(next) = l.pending else {
            l.pending = Some(p);
            return;
        };
        if p.raw != next.raw || p.curve != next.curve {
            l.pending = Some(p)
        }
        if p.at - next.at < 10 || p.raw > next.raw || next.raw - p.raw > 2 || p.curve > next.curve {
            return;
        }
        if let Some(prev) = l.last {
            if prev.at >= next.at {
                return;
            }
            l.pass.observe(prev, next, &mut self.bands);
        }
        l.last = Some(next);
    }
}

impl Stats {
    pub(in crate::battery) fn set_hardware(&mut self, id: (u16, u16), now: i64) {
        if self.hardware.is_some_and(|p| p != id) {
            *self = Self {
                scale: std::mem::take(&mut self.scale),
                identity: std::mem::take(&mut self.identity),
                changed_at: Some(now),
                ..Default::default()
            };
        }
        self.hardware = Some(id);
    }
    pub(in crate::battery) fn numeric(&self) -> bool {
        self.scale == "Percent"
            && !matches!(
                self.configured.reported_level,
                GaugeKind::Bars | GaugeKind::StatusOnly
            )
    }
    fn limit(&self) -> (usize, i32) {
        let c = &self.configured;
        let cap = if c.learning
            && c.preferred_source == Preferred::Auto
            && !self.voltage_source
            && self.numeric()
            && self.resolution() <= 2
            && !matches!(
                c.reported_level,
                GaugeKind::FuelGauge | GaugeKind::CoarsePercentage
            )
            && self.anchors.winner(self.resolution()).is_none()
        {
            c.max_correction.unwrap_or(2).min(3)
        } else {
            0
        };
        (
            c.validation_runs.unwrap_or(3).clamp(3, 12) as usize,
            i32::from(cap),
        )
    }
    pub(super) fn observe_flags(&mut self, charging: bool, full: bool, low: bool) {
        if self.configured.learning && self.numeric() {
            self.adaptive.charging |= charging;
            self.adaptive.full |= full;
            self.adaptive.low |= low;
        }
    }
    pub(in crate::battery) fn adapt(
        &mut self,
        s: &mut Sample,
        p: &Profile,
        low: i32,
        full: bool,
        full_signal: bool,
    ) {
        self.observe_flags(s.charging, full_signal && full, s.hardware_low);
        if !self.configured.learning || !self.numeric() {
            return;
        }
        self.adaptive.voltage |= s.mv > 0;
        if s.voltage_only {
            return;
        }
        // Same-second replacements amend the range, never the clocks.
        let model = &mut self.adaptive;
        if let Some((time, span)) = model.span_before
            && time == s.time
        {
            model.span = span;
        } else {
            model.span_before = Some((s.time, model.span));
        }
        let (lo, hi) = model.span.unwrap_or((s.raw, s.raw));
        model.span = Some((lo.min(s.raw), hi.max(s.raw)));
        if self.previous.is_some_and(|o| s.time == o.time) {
            return;
        }
        let (n, cap) = self.limit();
        let gap = (self.intervals.median(5).unwrap_or(60) * 4).clamp(180, 1200);
        let model = &mut self.adaptive;
        if self.previous.is_none() || s.time - self.last_seen >= 86400 {
            model.prune(s.time)
        }
        if self
            .previous
            .is_some_and(|o| !(1..=gap).contains(&s.time.saturating_sub(o.time)))
            || self.asleep
        {
            model.pause(true)
        }
        if self.configured.learn_endpoints != Some(false) {
            model.endpoints(*s, self.previous)
        } else {
            model.tops.clear();
            model.tails.clear();
            model.live.tail = None;
        }
        let l = &mut model.live;
        if s.charging
            || full
            || s.hardware_low
            || matches!(s.phase, Phase::Settling | Phase::Likely)
        {
            l.pending = None;
            l.last = None;
            l.pass = Passage::default();
            l.raw = Clock::default();
            l.curve = Clock::default();
            l.settle_until = s.time + 120;
            return;
        }
        let curve = if s.mv > 0 { p.estimate(s.mv) } else { None };
        s.base_curve = curve;
        if s.time < l.settle_until {
            return;
        }
        model.sample(Point {
            at: s.time,
            raw: s.raw,
            curve,
        });
        if model.changed == Some(s.time) {
            // Three sustained changes in the measured rate invalidate capacity
            // assumptions. No assertion that a physical swap actually happened.
            self.changed_at = Some(s.time);
            self.rates = Default::default();
            self.steps = Default::default();
            self.charge_steps = Default::default();
            self.step_times = Default::default();
            self.anchors = Default::default();
            self.voltage = self.voltage.retire();
            self.plug_jumps = Default::default();
            self.charge_stops = Default::default();
            self.rebounds = Default::default();
            self.false_tops = Default::default();
            self.run = None;
            self.before = None;
            self.previous = None;
            return;
        }
        if let Some(v) = curve
            && cap > 0
            && s.calibrated
            && s.candidate == v
            && v > low
            && s.raw > low
            && (s.raw - v).abs() <= 3
            && let Some(b) = model.bands.get(&bin(v))
        {
            let shift = b.correction(n, cap);
            // Taper to zero at both edges. Only move towards an independent
            // corroborating reading, never past it or into a different band.
            let distance = (v % 10).min(10 - v % 10);
            let diff = s.raw - v;
            if diff.signum() == shift.signum() {
                let delta = shift.signum() * shift.abs().min(distance).min(diff.abs());
                s.local_delta = (delta != 0).then_some(delta);
                s.candidate += delta;
                s.display = s.candidate;
            }
        }
    }
    pub(super) fn adaptive_report(&self) -> Value {
        let m = &self.adaptive;
        let (n, cap) = self.limit();
        let mut changed = m.changed.is_some();
        let mut ready = false;
        let mut bands = Vec::new();
        for (id, b) in &m.bands {
            if *id > 9 {
                continue;
            }
            ready |= b.correction(n, cap) != 0;
            if b.raw.predict().is_some() {
                changed = false
            }
            bands.push(b.report(*id, n, cap));
        }
        let last = self.recent.back().map(|e| e.sample);
        let base = last.and_then(|s| s.base_curve);
        let delta = last.and_then(|s| s.local_delta).unwrap_or(0);
        let disagree = last.is_some_and(|s| s.base_curve.is_some_and(|v| v.abs_diff(s.raw) > 3));
        let state = if !self.configured.learning {
            "off"
        } else if !self.numeric() {
            "ordinal"
        } else if changed {
            "changed"
        } else if disagree {
            "disagreement"
        } else if ready {
            "personalized"
        } else if !bands.is_empty() {
            "partial"
        } else {
            "learning"
        };
        json!({"state":state,"observed":m.span,"changedAt":m.changed,"raw":!self.voltage_source && self.numeric(),
            "voltage":m.voltage,"charging":m.charging,"hardwareFull":m.full,"hardwareLow":m.low,
            "baseCurve":base,"delta":delta,"bands":bands,"validationRuns":n,"allowedCorrection":cap,
            "plateau":consensus(&m.tops),"plateauCount":m.tops.len(),"tail":consensus(&m.tails),"tailCount":m.tails.len(),
            "evidence":"elapsedTimeProxy","suggestedSettings":if ready && !disagree {json!({"validationRuns":n,"maxCorrection":cap})}else{json!({})}})
    }
}

#[test]
fn older_values_contribute_less_without_inflating_evidence_counts() {
    let days = 86400;
    assert_eq!(
        aged_median(
            [
                (days, 10),
                (2 * days, 12),
                (3 * days, 10),
                (365 * days, 50),
                (366 * days, 52)
            ]
            .into_iter()
        ),
        Some(50)
    );
    assert_eq!(
        aged_median([(days, 70), (days, 10), (days, 50)].into_iter()),
        Some(50)
    );
}
