//! Per-cell evidence independent of both charge events and chart retention.
//! One pending forecast per horizon. Score it before admitting its outcome.
use super::*;
const HORIZONS: [i64; 4] = [1, 3, 7, 14];
const MAX_DAYS: usize = 730;
const MIN_INTERVALS: usize = 5;
const MIN_SPAN: i32 = 8;
const MIN_DAYS: usize = 5;
const MIN_CHECKS: usize = 3;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
struct Day {
    day: i64,
    elapsed: u32,
    online: u32,
    points: u16,
    drops: u16,
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
struct Test {
    pending: Option<(i64, i32, f64)>,
    // Absolute percentage point error and signed bias come from these
    // untouched predictions, not a regression over the fitted data.
    errors: VecDeque<(i64, f64)>,
}
impl Test {
    fn score(&mut self, now: i64, error: f64) {
        self.errors.push_back((now, error));
        if self.errors.len() > 24 {
            self.errors.pop_front();
        }
    }
    fn result(&self) -> (usize, Option<f64>) {
        let n = self.errors.len();
        (
            n,
            (n > 0).then(|| self.errors.iter().map(|v| v.1.abs()).sum::<f64>() / n as f64),
        )
    }
    fn trusted(&self, limit: f64) -> bool {
        let (n, mean) = self.result();
        n >= MIN_CHECKS
            && mean.is_some_and(|e| e <= limit)
            && self
                .errors
                .iter()
                .rev()
                .take(3)
                .all(|v| v.1.abs() <= limit * 1.5)
            && self.errors.iter().map(|v| v.1).sum::<f64>().abs() <= limit * 0.8 * n as f64
    }
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub(super) struct Trend {
    daily: VecDeque<Day>,
    last: Option<(i64, i32)>,
    low: i32,
    high: i32,
    anchor: Option<i64>,
    steps: VecDeque<(i64, i32, i64)>,
    checks: [Test; 4],
    tick: Test,
    sleeping: bool,
    // A transient loss of the gauge cannot establish overnight sleep.
    // Keep this with the model so a restart cannot upgrade the evidence.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    uncertain_pause: bool,
    changed: bool,
    #[serde(default)]
    unplugged: Option<i32>,
    #[serde(default)]
    jump: Option<(i64, i32)>,
    // For ordinal or status-only gauges only transitions are meaningful.
    level: Option<(String, i64, i64, bool)>,
    dwell: VecDeque<(String, i64, i64)>,
}

#[derive(Default, Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub intervals: usize,
    pub min_intervals: usize,
    pub span: i32,
    pub min_span: i32,
    pub min_days: usize,
    pub min_checks: usize,
    pub eligible_checks: Option<usize>,
    pub validation_failed: bool,
    pub days: usize,
    pub discharge_days: usize,
    pub drops: u32,
    pub points: u32,
    pub online_hours: f64,
    pub elapsed_hours: f64,
    pub week: Option<f64>,
    pub month: Option<f64>,
    pub checks: [(usize, Option<f64>); 4],
    pub tick: (usize, Option<f64>),
    pub projection: Option<(i64, i32, i32)>,
    pub stage: &'static str,
    pub dwell: Vec<(String, f64, usize)>,
}

impl Trend {
    pub(super) fn seen(&self) -> i64 {
        self.level
            .as_ref()
            .map_or_else(|| self.daily.back().map_or(0, |d| d.day * DAY), |l| l.2)
    }
    pub(super) fn empty(&self) -> bool {
        self.daily.is_empty() && !self.is_ordinal()
    }
    pub(super) fn ordinal_at(&self) -> Option<i64> {
        self.level
            .as_ref()
            .map(|v| v.2)
            .or_else(|| self.dwell.back().map(|v| v.1))
    }
    pub(super) fn last_reading(&self) -> i64 {
        self.last
            .map_or(0, |v| v.0)
            .max(self.ordinal_at().unwrap_or(0))
    }
    pub(super) fn is_ordinal(&self) -> bool {
        self.level.is_some() || !self.dwell.is_empty()
    }

    pub(super) fn sanitize(&mut self, now: i64) {
        let cutoff = now.saturating_sub(MODEL_WINDOW);
        self.daily.retain(|d| {
            (cutoff / DAY..=now / DAY).contains(&d.day)
                && d.online <= d.elapsed
                && d.elapsed <= DAY as u32
        });
        self.daily.truncate(MAX_DAYS);
        if self
            .jump
            .is_some_and(|(time, p)| !(cutoff..=now).contains(&time) || !(0..=100).contains(&p))
        {
            self.jump = None;
        }
        if self.unplugged.is_some_and(|p| !(0..=100).contains(&p)) {
            self.unplugged = None;
        }
        self.steps.retain(|&(t, n, s)| {
            (cutoff..=now).contains(&t) && (1..=100).contains(&n) && (1..=MODEL_WINDOW).contains(&s)
        });
        self.steps.truncate(32);
        self.dwell.retain(|(name, t, s)| {
            name.len() <= 128 && (cutoff..=now).contains(t) && (1..=MODEL_WINDOW).contains(s)
        });
        self.dwell.truncate(32);
        for check in self.checks.iter_mut().chain([&mut self.tick]) {
            check
                .errors
                .retain(|(t, v)| (cutoff..=now).contains(t) && v.is_finite());
            check.errors.truncate(24);
            if check.pending.is_some_and(|(t, n, x)| {
                !(cutoff..=now).contains(&t) || !(0..=100).contains(&n) || !x.is_finite() || x <= 0.
            }) {
                check.pending = None;
            }
        }
        if self
            .last
            .is_some_and(|(t, n)| !(cutoff..=now).contains(&t) || !(0..=100).contains(&n))
            || !(0..=100).contains(&self.low)
            || !(0..=100).contains(&self.high)
            || self.anchor.is_some_and(|t| !(cutoff..=now).contains(&t))
        {
            self.pause(false);
        }
        if self.level.as_ref().is_some_and(|(name, start, t, _)| {
            name.len() > 128 || !(cutoff..=now).contains(start) || !(*start..=now).contains(t)
        }) {
            self.level = None;
        }
    }
    pub(super) fn pause(&mut self, sleep: bool) -> bool {
        let changed =
            self.level.take().is_some() || (self.last.is_some() && (!sleep || !self.sleeping));
        self.sleeping = sleep;
        if !sleep {
            self.uncertain_pause = false;
            self.last = None;
            self.anchor = None;
            for check in self.checks.iter_mut().chain([&mut self.tick]) {
                check.pending = None;
            }
        }
        changed
    }
    pub(super) fn suspend_gauge(&mut self) -> bool {
        let changed = self.pause(true);
        let first = self.last.is_some() && !self.uncertain_pause;
        self.uncertain_pause |= first;
        changed || first
    }
    pub(super) fn paused_gauge(&self) -> Option<(i64, i32, bool)> {
        self.last
            .filter(|_| self.sleeping)
            .map(|(at, pct)| (at, pct, self.uncertain_pause))
    }
    pub(super) fn ordinal(&mut self, name: &str, now: i64) -> bool {
        if name.len() > 128 || name.is_empty() {
            self.level = None;
            return false;
        }
        if self.ordinal_at().is_some_and(|last| now < last) {
            return false;
        }
        let mut known_start = false;
        if let Some((old, start, t, known)) = &mut self.level
            && (0..=HOUR).contains(&now.saturating_sub(*t))
        {
            if name == old {
                *t = now;
                return false;
            }
            known_start = true;
            if *known && now.saturating_sub(*start) >= 60 {
                self.dwell
                    .push_back((old.clone(), now, now.saturating_sub(*start)));
                if self.dwell.len() > 32 {
                    self.dwell.pop_front();
                }
            }
        }
        self.level = Some((name.to_string(), now, now, known_start));
        true
    }
    fn rate(&self, now: i64) -> Option<(f64, f64)> {
        if self.steps.len() < MIN_INTERVALS {
            return None;
        }
        let mut v = Vec::new();
        let mut weight = 0.;
        let mut sum = 0.;
        let mut resolution = 0.;
        for &(time, step, seconds) in self.steps.iter().rev().take(16) {
            let unit = seconds as f64 / f64::from(step);
            let w = 1. / (1. + now.saturating_sub(time).max(0) as f64 / (30. * DAY as f64));
            v.push(unit);
            sum += w * unit;
            weight += w;
            resolution += w * f64::from(step);
        }
        let center = habits::middle(v.clone());
        if v.iter()
            .take(3)
            .any(|u| !(0.6..=1.6).contains(&(u / center)))
            || v.iter()
                .filter(|&&u| (0.65..=1.5).contains(&(u / center)))
                .count()
                * 4
                < v.len() * 3
            || !(0.85..=1.15).contains(&(sum / weight / center))
        {
            return None;
        }
        Some((DAY as f64 / (sum / weight), resolution / weight))
    }
    fn reset_pace(&mut self, changed: bool) {
        self.steps.clear();
        self.tick = Test::default();
        self.checks = Default::default();
        self.changed = changed;
        self.anchor = None;
    }
    // Percentage steps on either side of a gauge change are not comparable.
    // Pause alone leaves the old validation lock and pace in place. Keep
    // historical daily counters, but train and validate the new scale afresh.
    pub(super) fn new_source(&mut self) {
        self.pause(false);
        self.reset_pace(false);
        self.unplugged = None;
        self.jump = None;
    }

    pub(super) fn isolate_legacy_source(&mut self, at: i64) {
        if self.is_ordinal() || !self.steps.iter().any(|&(time, ..)| time < at) {
            return;
        }
        // Older files kept intervals from the previous source. Do not
        // discard independent, newer observations or bridge the boundary.
        self.steps.retain(|&(time, ..)| time >= at);
        self.checks = Default::default();
        self.tick = Test::default();
        self.changed = false;
        if self.last.is_none_or(|(time, _)| time < at) {
            self.new_source();
        } else if self.anchor.is_some_and(|t| t < at) {
            self.anchor = None;
        }
    }
    // A sustained upward discontinuity without a reported charge can
    // indicate a battery swap. A single rebound never discards the model.
    pub(super) fn replacement(&mut self, pct: i32, charging: bool, now: i64) -> bool {
        // A gap can hide an ordinary recharge. Don't infer a new cell from it.
        if self
            .last
            .is_none_or(|(at, _)| !(0..=HOUR).contains(&now.saturating_sub(at)))
        {
            self.unplugged = None;
            self.jump = None;
        }
        if charging {
            self.unplugged = None;
            self.jump = None;
            return false;
        }
        let step = self.steps.back().map_or(1, |s| s.1);
        if let Some(old) = self.unplugged
            && pct.saturating_sub(old) > 15.max(3 * step)
        {
            if let Some((at, value)) = self.jump
                && (pct - value).abs() <= step.max(2)
            {
                if now.saturating_sub(at) >= 60 {
                    *self = Self::default();
                    self.unplugged = Some(pct);
                    return true;
                }
            } else {
                self.jump = Some((now, pct));
            }
        } else {
            self.jump = None;
            self.unplugged = Some(pct);
        }
        false
    }
    pub(super) fn feed(&mut self, pct: i32, charging: bool, now: i64) {
        if charging || !(0..=100).contains(&pct) {
            self.pause(false);
            return;
        }
        if self.daily.back().is_none_or(|d| d.day < now / DAY) {
            self.sanitize(now);
            self.daily.push_back(Day {
                day: now / DAY,
                ..Default::default()
            });
            if self.daily.len() > MAX_DAYS {
                self.daily.pop_front();
            }
        }
        let previous = self.last;
        let sleep = self.sleeping;
        self.sleeping = false;
        self.uncertain_pause = false;
        self.last = Some((now, pct));
        let Some((time, old)) = previous else {
            self.low = pct;
            self.high = pct;
            return;
        };
        let dt = now.saturating_sub(time);
        let gap = dt > HOUR || sleep;
        if !(0..=DAY).contains(&dt)
            || (!sleep && dt > MAX_GAP)
            || (gap && old != pct)
            || pct > self.low + 2
            || self.low - pct > 20
        {
            self.pause(false);
            self.last = Some((now, pct));
            self.low = pct;
            self.high = pct;
            return;
        }
        let drop = (self.low - pct).max(0);
        // Count each elapsed second once, including midnight crossings.
        for d in self.daily.iter_mut().rev().take(2) {
            let span = (now.min((d.day + 1) * DAY) - time.max(d.day * DAY)).max(0) as u32;
            d.elapsed += span;
            if !gap {
                d.online += span;
            }
        }
        for (i, c) in self.checks.iter_mut().enumerate() {
            if let Some((start, base, expect)) = c.pending {
                let late = now - start - HORIZONS[i] * DAY;
                if late >= 0 {
                    if late <= HOUR && pct <= base {
                        c.score(now, f64::from(base - pct) - expect);
                    }
                    c.pending = None;
                }
            }
        }
        if drop > 0 {
            let day = self.daily.back_mut().unwrap();
            day.points = day.points.saturating_add(drop as u16);
            day.drops = day.drops.saturating_add(1);
            if let Some(start) = self.anchor
                && now > start
            {
                let span = now - start;
                if let Some((at, base, expect)) = self.tick.pending.take()
                    && at == start
                    && base == self.low
                {
                    self.tick.score(now, (expect / span as f64 - 1.) * 100.);
                }
                if self.steps.len() >= MIN_INTERVALS {
                    let baseline = habits::middle(
                        self.steps
                            .iter()
                            .rev()
                            .take(12)
                            .map(|&(_, n, t)| t as f64 / f64::from(n))
                            .collect(),
                    );
                    let ratio = span as f64 / f64::from(drop) / baseline;
                    if !(0.45..=2.2).contains(&ratio) {
                        // A noisy sequence with no reliable baseline cannot
                        // establish a *change* in consumption. Discard the
                        // invalid run without inventing a prior prediction.
                        let had_baseline = self.rate(now).is_some();
                        self.reset_pace(had_baseline);
                    }
                }
                self.steps.push_back((now, drop, span));
                if self.steps.len() > 32 {
                    self.steps.pop_front();
                }
            }
            self.anchor = Some(now);
            self.low = pct;
        }
        if pct != self.low {
            return;
        }
        if (drop > 0 || self.checks.iter().any(|c| c.pending.is_none()))
            && let Some((rate, step)) = self.rate(now)
        {
            if self.tick.trusted(20.) {
                self.changed = false;
            }
            if drop > 0 {
                self.tick.pending = Some((now, pct, step * DAY as f64 / rate));
            }
            for (i, c) in self.checks.iter_mut().enumerate() {
                let delta = rate * HORIZONS[i] as f64;
                if c.pending.is_none() && delta >= 0.75 * step && delta < f64::from(pct) {
                    c.pending = Some((now, pct, delta));
                }
            }
        }
    }
    pub(super) fn report(&self, now: i64, pct: i32, allow: bool) -> Report {
        let mut r = Report {
            stage: "collect",
            intervals: self.steps.len(),
            min_intervals: MIN_INTERVALS,
            span: self.high.saturating_sub(pct).max(0),
            min_span: MIN_SPAN,
            min_days: MIN_DAYS,
            min_checks: MIN_CHECKS,
            checks: self.checks.each_ref().map(Test::result),
            tick: self.tick.result(),
            ..Default::default()
        };
        let mut names = BTreeMap::new();
        for (name, t, s) in &self.dwell {
            if now.saturating_sub(*t) <= MODEL_WINDOW {
                names
                    .entry(name.clone())
                    .or_insert_with(Vec::new)
                    .push(*s as f64 / 3600.);
            }
        }
        for (name, times) in names {
            let n = times.len();
            if n >= 2 {
                r.dwell.push((name, habits::middle(times), n));
            }
        }
        let mut days = [(0., 0.); 2];
        for d in self
            .daily
            .iter()
            .rev()
            .take_while(|d| now / DAY - d.day < MAX_DAYS as i64)
        {
            r.days += 1;
            r.discharge_days += usize::from(d.points > 0);
            r.drops += u32::from(d.drops);
            r.points += u32::from(d.points);
            r.online_hours += f64::from(d.online) / 3600.;
            r.elapsed_hours += f64::from(d.elapsed) / 3600.;
            for (index, limit) in [7, 30].into_iter().enumerate() {
                if now / DAY - d.day < limit {
                    days[index].0 += f64::from(d.points);
                    days[index].1 += f64::from(d.elapsed);
                }
            }
        }
        [r.week, r.month] = days.map(|(points, seconds)| {
            if seconds >= DAY as f64 && points >= 2. {
                Some(points * DAY as f64 / seconds)
            } else {
                None
            }
        });
        if self.changed || self.jump.is_some() {
            r.stage = "changed";
            return r;
        }
        if self.steps.len() >= MIN_INTERVALS {
            r.stage = "verify";
        }
        if !allow
            || self.sleeping
            || self.low != pct
            || self
                .last
                .is_none_or(|(t, _)| !(0..=HOUR).contains(&now.saturating_sub(t)))
        {
            return r;
        }
        let Some((rate, step)) = self.rate(now) else {
            return r;
        };
        let Some(at) = self.anchor else {
            return r;
        };
        if (now - at) as f64 * rate > 1.6 * step * DAY as f64 {
            r.stage = "changed";
            return r;
        }
        // Short forecasts never stand in for a battery lifetime. Require
        // matching time AND level evidence plus a meaningful gauge range.
        let tick_ok = self.tick.trusted(20.);
        r.validation_failed = !tick_ok && r.tick.0 >= MIN_CHECKS;
        if !tick_ok || r.span < MIN_SPAN || r.discharge_days < MIN_DAYS {
            return r;
        }
        for (i, c) in self.checks.iter().enumerate().rev() {
            let delta = HORIZONS[i] as f64 * rate;
            if delta < step * 2.
                || delta > f64::from(self.high - pct) / 2.
                || delta + step >= f64::from(pct)
            {
                continue;
            }
            // A frequently backtested short horizon may be below one gauge
            // step. It cannot satisfy the checks for a longer horizon.
            r.eligible_checks = Some(r.eligible_checks.unwrap_or(0).max(r.checks[i].0));
            if !c.trusted((delta * 0.18).max(step * 0.5)) {
                r.validation_failed |= r.checks[i].0 >= MIN_CHECKS;
                continue;
            }
            let margin = c.errors.iter().map(|v| v.1.abs()).fold(step, f64::max);
            let lo = (delta - margin).floor().max(0.) as i32;
            let hi = (delta + margin).ceil() as i32;
            if lo > 0 && hi < pct {
                r.eligible_checks = Some(r.checks[i].0);
                r.validation_failed = false;
                r.projection = Some((HORIZONS[i], lo, hi));
                r.stage = "validated";
                break;
            }
        }
        r
    }
}
