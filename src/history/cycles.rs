//! Evidence for a particular battery. Keep three elapsed durations and
//! a running summary, not a second copy of the rolling 30-day chart.
use super::*;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Cycle {
    #[serde(default)]
    checks: [Option<Outcome>; 2],
    seconds: u32,
    #[serde(default)]
    recorded: i64,
    end: u8,
    step: u8,
    #[serde(default)]
    top: u8,
    #[serde(default)]
    bands: [u32; 10],
}

impl Cycle {
    fn usable(&self, now: i64) -> bool {
        (1800..=MODEL_WINDOW).contains(&i64::from(self.seconds))
            && (1..=12).contains(&self.step)
            && self.end < 100
            && (0..=MODEL_WINDOW).contains(&now.saturating_sub(self.recorded))
            && self.top > self.end
            && self.top <= 100
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Cycles {
    recent: [Cycle; 3],
    trace: Option<Trace>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Trace {
    #[serde(default)]
    pending: [Option<Prediction>; 2],
    start: i64,
    top: i32,
    low: i32,
    steps: u8,
    largest: u8,
    offline: Option<i64>,
    #[serde(default)]
    bands: [u32; 10],
    #[serde(default)]
    last_drop: i64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Prediction {
    time: i64,
    endpoint: u8,
    low: u32,
    expected: u32,
    high: u32,
}

impl Prediction {
    fn valid(&self) -> bool {
        valid_time(self.time)
            && self.endpoint < 100
            && self.low > 0
            && self.low <= self.expected
            && self.expected <= self.high
            && i64::from(self.high) <= MODEL_WINDOW
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Outcome {
    forecast: Prediction,
    actual: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    pub comparisons: usize,
    pub cycles: usize,
    pub absolute_error_hours: Option<f64>,
    pub bias_hours: Option<f64>,
    pub coverage: Option<f64>,
    pub withheld: bool,
}

// Discount old evidence at the time scale of the actual battery. A device
// needing months to discharge should still benefit from its previous cycle.
fn weight(now: i64, c: &Cycle) -> f64 {
    let scale = (2 * i64::from(c.seconds)).max(30 * DAY);
    1. / (1. + now.saturating_sub(c.recorded).max(0) as f64 / scale as f64)
}

impl Cycles {
    // One independent checkpoint in each middle quarter of the discharge.
    // Repeated identical polls cannot inflate confidence.
    pub(super) fn checkpoint(&self, pct: i32, now: i64) -> Option<usize> {
        let trace = self.trace.as_ref()?;
        if trace.last_drop != now || trace.low != pct {
            return None;
        }
        let (_, _, end) = self.baseline(now)?;
        let span = trace.top - i32::from(end);
        if span <= 0 {
            return None;
        }
        let quarter = 4 * (trace.top - pct) / span;
        let slot = match quarter {
            1 => 0,
            2 => 1,
            _ => return None,
        };
        trace.pending[slot].is_none().then_some(slot)
    }

    pub(super) fn freeze(&mut self, slot: usize, f: &Forecast, now: i64) {
        let (Some(t), Some(lo), Some(center), Some(hi)) =
            (&mut self.trace, f.low_hours, f.hours, f.high_hours)
        else {
            return;
        };
        let seconds = |h: f64| (h * 3600.).round() as u32;
        let prediction = Prediction {
            time: now,
            endpoint: f.endpoint,
            low: seconds(lo),
            expected: seconds(center),
            high: seconds(hi),
        };
        if prediction.valid() {
            t.pending[slot] = Some(prediction);
        }
    }

    pub(super) fn review(&self, f: &mut Forecast, now: i64) {
        let v = &mut f.runtime_checks;
        let mut total = 0.;
        let mut absolute = 0.;
        let mut bias = 0.;
        let mut covered = 0;
        let mut missed = 0;

        for c in self.recent.iter().rev() {
            let mut worst: f64 = 0.;
            let mut scored = false;
            for outcome in c.checks.iter().flatten() {
                let p = outcome.forecast;
                if !p.valid()
                    || !(0..=MODEL_WINDOW).contains(&now.saturating_sub(c.recorded))
                    || outcome.actual == 0
                    || outcome.actual > c.seconds
                    || p.time.saturating_add(i64::from(outcome.actual)) > c.recorded
                {
                    continue;
                }
                let delta = f64::from(p.expected) - f64::from(outcome.actual);
                let relative = delta / f64::from(outcome.actual);
                if relative.abs() > worst.abs() {
                    worst = relative;
                }
                scored = true;
                let w = weight(now, c);
                total += w;
                absolute += w * delta.abs();
                bias += w * delta;
                covered += usize::from((p.low..=p.high).contains(&outcome.actual));
                v.comparisons += 1;
            }
            if scored {
                v.cycles += 1;
                // Count independent cycles, not two correlated predictions.
                if v.cycles <= 2 && worst.abs() > 0.15 {
                    missed += 1;
                }
                if v.cycles == 1 && worst.abs() > 0.25 {
                    v.withheld = true;
                }
            }
        }
        if total == 0. {
            return;
        }
        v.absolute_error_hours = Some(absolute / total / 3600.);
        v.bias_hours = Some(bias / total / 3600.);
        v.coverage = Some(covered as f64 * 100. / v.comparisons as f64);
        v.withheld |= missed == 2;
        if v.withheld {
            if f.hours.is_some() || !f.charging {
                f.reason = "changed";
            }
            f.hours = None;
            f.low_hours = None;
            f.high_hours = None;
            f.full_hours = None;
            f.full_low_hours = None;
            f.full_high_hours = None;
            f.confidence = 0;
        } else if f.hours.is_some() && (missed != 0 || covered < v.comparisons) {
            f.confidence = f.confidence.min(1);
        }
    }

    pub(super) fn break_trace(&mut self) {
        self.trace = None;
    }

    // An active cycle can survive an unchanged reading after a pause. If
    // the first reading changed, its unseen step cannot train a time band
    // or validate a checkpoint. Never erase completed cycles here.
    pub(super) fn resume_discharge(&mut self, pct: i32) {
        if self.trace.as_ref().is_some_and(|trace| trace.low != pct) {
            self.break_trace();
        }
    }

    pub(super) fn expire(&mut self, now: i64) {
        for c in &mut self.recent {
            if c.seconds > 0
                && (c.recorded == 0
                    || !(0..=MODEL_WINDOW).contains(&now.saturating_sub(c.recorded)))
            {
                *c = Cycle::default();
            }
        }
        if self
            .trace
            .as_ref()
            .is_some_and(|t| now.saturating_sub(t.start) > MODEL_WINDOW)
        {
            self.trace = None;
        }
    }
    pub(super) fn empty(&self) -> bool {
        self == &Self::default()
    }

    pub(super) fn disconnect(&mut self, last: Option<Point>, now: i64) -> bool {
        if let Some(t) = self.trace.as_mut()
            && t.offline.is_none()
            && let Some(p) = last
            && !p.charging
            && p.percent == t.low
            && (0..=HOUR).contains(&now.saturating_sub(p.time))
        {
            t.offline = Some(p.time);
            return true;
        }
        false
    }

    // End a cycle only when charging resumes. Sleep followed by ordinary
    // use, or plugging in while still online, cannot teach a nonzero cutoff.
    fn finish(&mut self, previous: Option<Point>, now: i64) {
        let (Some(t), Some(p)) = (self.trace.take(), previous) else {
            return;
        };
        if !(1..=100).contains(&t.top)
            || !(0..t.top).contains(&t.low)
            || t.steps < 8
            || i32::from(t.largest) * 4 > t.top - t.low
        {
            return;
        }
        let end = match t.offline {
            Some(time) => time,
            None if !p.charging && p.percent == 0 && t.low == 0 => p.time,
            None => return,
        };
        let elapsed = end.saturating_sub(t.start);
        if !(1800..=MODEL_WINDOW).contains(&elapsed)
            || !(0..=DAY).contains(&now.saturating_sub(end))
        {
            return;
        }
        let step = ((t.top - t.low) / i32::from(t.steps)).max(1);
        let checks = t.pending.map(|pending| {
            let forecast = pending?;
            let actual = end.saturating_sub(forecast.time);
            if !forecast.valid()
                || forecast.time <= t.start
                || actual <= 0
                || actual > elapsed
                || (t.low - i32::from(forecast.endpoint)).abs() > step
            {
                return None;
            }
            Some(Outcome {
                forecast,
                actual: actual as u32,
            })
        });
        self.recent.rotate_left(1);
        self.recent[2] = Cycle {
            checks,
            seconds: elapsed as u32,
            recorded: now,
            end: t.low as u8,
            step: step as u8,
            top: t.top as u8,
            bands: t.bands,
        };
    }

    pub(super) fn observe(
        &mut self,
        device: &Device,
        previous: Option<Point>,
        charge: Option<Session>,
        now: i64,
    ) -> bool {
        let before = self.clone();
        let pct = device.percent;
        if device.charging {
            self.finish(previous, now);
        } else if let Some(t) = &mut self.trace {
            // A disconnect followed by activity is not a measured drain.
            // Only a disconnect followed by recharge can close that endpoint.
            if t.offline.take().is_some()
                || previous.is_none_or(|p| now.saturating_sub(p.time) > MAX_GAP)
            {
                t.pending = Default::default();
            }
            if !(0..=MODEL_WINDOW).contains(&now.saturating_sub(t.start))
                || !(1..=100).contains(&t.top)
                || !(0..=t.top).contains(&t.low)
                || !(0..=100).contains(&pct)
                || pct > t.low + 2
                || previous.is_none_or(|p| {
                    now.saturating_sub(p.time) > DAY
                        || (now.saturating_sub(p.time) > MAX_GAP && (p.percent - pct).abs() > 2)
                })
            {
                self.trace = None;
            } else if pct < t.low {
                t.largest = t.largest.max((t.low - pct) as u8);
                t.steps = t.steps.saturating_add(1);
                if (t.start..now).contains(&t.last_drop) {
                    habits::add_drop(&mut t.bands, t.low, pct, (now - t.last_drop) as u32);
                }
                t.last_drop = now;
                t.low = pct;
            }
        } else if let Some(s) = charge
            && (s.completed || device.full || device.inferred_full)
            && (0..=MAX_GAP).contains(&now.saturating_sub(s.end))
            && now.saturating_sub(s.start) >= 60
            && (s.active || device.full || device.inferred_full)
            && (1..=100).contains(&pct)
            && pct - s.from >= 5
        {
            // The full signal may arrive a few polls after the cable is removed.
            self.trace = Some(Trace {
                pending: Default::default(),
                start: now,
                top: pct,
                low: pct,
                steps: 0,
                largest: 0,
                offline: None,
                bands: [0; 10],
                last_drop: now,
            });
        }
        // Evidence of operation below an inferred endpoint invalidates it.
        if !device.charging
            && self.recent[2].seconds > 0
            && self
                .recent
                .iter()
                .filter(|c| c.seconds > 0)
                .all(|c| pct < i32::from(c.end))
        {
            self.recent = Default::default();
        }
        *self != before
    }

    // Before the first endpoint we cannot know whether this gauge reaches
    // zero. The first real endpoint then selects the current evidence target.
    pub(super) fn required(&self, now: i64) -> Option<usize> {
        if !self.recent[2].usable(now) {
            None
        } else if self.recent[2].end == 0
            && (self.recent[1].end == 0 || !self.recent[1].usable(now))
        {
            Some(2)
        } else {
            Some(3)
        }
    }

    // Even one observed disconnect followed by recharge is a reason not
    // to promise a lower milestone. It cannot establish a shutdown ETA.
    pub(super) fn above_recent_endpoints(&self, target: i32, now: i64) -> bool {
        self.recent
            .iter()
            .filter(|c| c.usable(now))
            .all(|c| target > i32::from(c.end))
    }

    fn baseline(&self, now: i64) -> Option<(f64, f64, u8)> {
        let n = self.required(now)?;
        let sample = &self.recent[3 - n..];
        if sample.iter().any(|c| !c.usable(now)) {
            return None;
        }
        let fast = sample.iter().map(|c| c.seconds).min()?;
        let slow = sample.iter().map(|c| c.seconds).max()?;
        let high = sample.iter().map(|c| c.end).max()?;
        let low = sample.iter().map(|c| c.end).min()?;
        // Agreement depends on the observed gauge resolution, never on a
        // global shutdown percentage. A nonzero endpoint is labelled as a
        // disconnect, not proof that the battery was physically empty.
        if slow * 4 > fast * 5 || high - low > sample.iter().map(|c| c.step).min()? {
            return None;
        }
        Some((f64::from(fast) / 3600., f64::from(slow) / 3600., high))
    }

    fn remaining(&self, pct: i32, rate: f64, end: u8, now: i64) -> Option<(f64, f64, f64)> {
        let n = if end == 0 { 2 } else { 3 };
        let mut low = f64::INFINITY;
        let mut high = 0_f64;
        let mut sum = 0.;
        let mut total = 0.;
        for c in &self.recent[3 - n..] {
            let (floor, top) = (i32::from(c.end), i32::from(c.top));
            let from = (pct + 10).min(top);
            if top > 100 || from <= pct || pct <= i32::from(end) || pct - floor < i32::from(c.step)
            {
                return None;
            }
            let observed = habits::integrate(&c.bands, floor, top, pct, from)?;
            let ratio = rate * observed / 3600. / f64::from(from - pct);
            if !(0.75..=1.3).contains(&ratio) {
                return None;
            }
            let measured = habits::integrate(&c.bands, floor, top, floor, top)?;
            let tail = f64::from(c.seconds) - measured;
            let left = habits::integrate(&c.bands, floor, top, floor, pct)?;
            if tail < 0. || tail > left * 0.25 {
                return None;
            }
            let w = weight(now, c);
            sum += w * (left + tail * 0.5) / 3600.;
            total += w;
            low = low.min(left / 3600.);
            high = high.max((left + tail) / 3600.);
        }
        (high <= low * 1.35).then_some((low, sum / total, high))
    }

    pub(super) fn qualify(&self, f: &mut Forecast, pct: i32, now: i64) {
        // Only consecutive usable cycles from the selected window can
        // populate the baseline. The chart can outlive older model data.
        f.cycles = self
            .recent
            .iter()
            .rev()
            .take(self.required(now).unwrap_or(0))
            .take_while(|c| c.usable(now))
            .count();
        if let Some((fast, slow, end)) = self.baseline(now) {
            f.endpoint = end;
            let n = if end == 0 { 2 } else { 3 };
            let sample = &self.recent[3 - n..];
            let center = sample
                .iter()
                .map(|c| f64::from(c.seconds) * weight(now, c))
                .sum::<f64>()
                / sample.iter().map(|c| weight(now, c)).sum::<f64>()
                / 3600.;
            f.full_hours = Some(center.clamp(fast, slow));
            f.full_low_hours = Some(fast);
            f.full_high_hours = Some(slow);
            // A short recent slope is a consistency check, not a license
            // to extrapolate through the unobserved lower part of the gauge.
            if f.hours.is_none() {
                return;
            }
            if f.reason != "changed"
                && let Some(rate) = f.rate
                && let Some((low, center, high)) = self.remaining(pct, rate, end, now)
            {
                f.hours = Some(center.clamp(low, high));
                f.low_hours = Some(low);
                f.high_hours = Some(high);
                return;
            }
        }
        if f.hours.take().is_some() {
            if f.reason != "changed" {
                f.reason = "samples";
            }
            f.low_hours = None;
            f.high_hours = None;
            f.confidence = 0;
        }
    }
}
