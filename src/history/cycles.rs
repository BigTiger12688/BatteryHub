//! Evidence for a particular battery. Keep three elapsed durations and
//! a running summary, not a second copy of the rolling 30-day chart.
use super::*;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Cycle {
    seconds: u32,
    end: u8,
    step: u8,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Cycles {
    recent: [Cycle; 3],
    trace: Option<Trace>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Trace {
    start: i64,
    top: i32,
    low: i32,
    steps: u8,
    largest: u8,
    offline: Option<i64>,
}

impl Cycles {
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
        if !(1800..=180 * DAY).contains(&elapsed) || !(0..=DAY).contains(&now.saturating_sub(end)) {
            return;
        }
        let step = ((t.top - t.low) / i32::from(t.steps)).max(1);
        self.recent.rotate_left(1);
        self.recent[2] = Cycle {
            seconds: elapsed as u32,
            end: t.low as u8,
            step: step as u8,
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
            t.offline = None;
            if !(0..=180 * DAY).contains(&now.saturating_sub(t.start))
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
                start: now,
                top: pct,
                low: pct,
                steps: 0,
                largest: 0,
                offline: None,
            });
        }
        // Evidence of operation below an inferred endpoint invalidates it.
        if !device.charging
            && self.recent[0].seconds > 0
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

    fn baseline(&self) -> Option<(f64, f64, u8)> {
        let n = if self.recent[1].end == 0 && self.recent[2].end == 0 {
            2
        } else {
            3
        };
        let sample = &self.recent[3 - n..];
        if sample.iter().any(|c| {
            !(1800..=180 * DAY).contains(&i64::from(c.seconds))
                || !(1..=12).contains(&c.step)
                || c.end >= 100
        }) {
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

    pub(super) fn qualify(&self, f: &mut Forecast, pct: i32) {
        f.cycles = self.recent.iter().filter(|c| c.seconds > 0).count();
        if let Some((fast, slow, end)) = self.baseline() {
            f.endpoint = end;
            f.full_hours = Some((fast + slow) / 2.);
            f.full_low_hours = Some(fast);
            f.full_high_hours = Some(slow);
            let usable = f64::from(pct - i32::from(end));
            if f.hours.is_none() {
                return;
            }
            if usable > 0. && pct > 0 {
                let scale = usable / f64::from(pct);
                let left = usable / f64::from(100 - end);
                if f.hours.is_some_and(|h| {
                    (0.8 * fast * left..=1.25 * slow * left).contains(&(h * scale))
                }) {
                    for value in [&mut f.hours, &mut f.low_hours, &mut f.high_hours]
                        .into_iter()
                        .flatten()
                    {
                        *value *= scale;
                    }
                    return;
                }
            }
        }
        if f.hours.take().is_some() {
            f.reason = "samples";
            f.low_hours = None;
            f.high_hours = None;
            f.confidence = 0;
        }
    }
}
