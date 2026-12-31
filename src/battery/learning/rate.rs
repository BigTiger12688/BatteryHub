//! Seconds per percentage point from independently confirmed raw readings.
use super::{Phase, Sample, Window};
use serde::{Deserialize, Serialize};

// A step is confirmed by the following sample. Measure the whole span,
// including plateaus, rather than pooling fast ticks from unrelated runs.
struct Discharge {
    start: (i64, i32),
    first: Option<(i64, i32)>,
    last: (i64, i32),
    drops: i64,
    largest: i32,
}

impl Discharge {
    fn new(prev: Sample) -> Self {
        let start = (prev.time, prev.raw);
        Self {
            start,
            first: None,
            last: start,
            drops: 0,
            largest: 0,
        }
    }
    fn confirm(&mut self, point: (i64, i32)) -> Option<u16> {
        let step = self.last.1 - point.1;
        if step <= 0 {
            return None;
        }
        self.first.get_or_insert(point);
        self.last = point;
        self.drops += 1;
        self.largest = self.largest.max(step);
        Some(step as u16)
    }
    fn seconds(&self, now: i64) -> Option<u32> {
        let first = self.first?;
        let (at, low) = self.last;
        let drop = self.start.1 - low;
        // Require three complete intervals after the first transition and
        // reject a single correction accounting for most of the decline.
        if self.drops < 4 || self.largest * 2 > drop {
            return None;
        }
        let interval = (at - first.0) / (self.drops - 1);
        let tail = now - at;
        // One unfinished step is normal. Several missing steps contradict
        // the rate. A later confirmed low will include this entire plateau.
        if tail > interval * 3 {
            return None;
        }
        let extra = (tail - interval).max(0);
        let pace = |(time, high): (i64, i32)| {
            let points = i64::from(high - low);
            (at - time + extra + points / 2) / points
        };
        // The first step may already have been partly spent at startup.
        // Never let it speed up the estimate, but retain a long initial flat.
        u32::try_from(pace(first).max(pace(self.start)))
            .ok()
            .filter(|s| *s > 0)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Rates {
    // Legacy "drain" windows lack elapsed times and cannot be migrated.
    // Persist only a completed hint. A restart starts a new segment.
    #[serde(skip_serializing_if = "Option::is_none")]
    drain_hint: Option<u32>,
    #[serde(skip)]
    discharge: Option<Discharge>,
    #[serde(skip)]
    rebound_floor: Option<i32>,
    charge: Window,
    #[serde(skip)]
    anchor: Option<(i64, i32)>,
    #[serde(skip)]
    pending: Option<(i64, i32)>,
}

impl Rates {
    pub fn drain_seconds(&self) -> Option<i64> {
        self.drain_hint.filter(|s| *s > 0).map(i64::from)
    }
    // A saved value is useful for diagnostics, but there is no live
    // discharge segment until we have new evidence after a restart.
    pub fn live_drain_seconds(&self) -> Option<i64> {
        self.discharge.as_ref()?;
        self.drain_seconds()
    }
    pub fn charge_seconds(&self) -> Option<i64> {
        self.charge.median(3)
    }
    pub fn pause(&mut self) {
        self.anchor = None;
        self.pending = None;
        self.discharge = None;
        self.rebound_floor = None;
        self.drain_hint = None;
    }
    // Learn the gauge resolution from the same confirmed transitions as
    // the clock. An isolated dip or a retraced rebound provides neither.
    pub fn observe(
        &mut self,
        old: Option<Sample>,
        s: Sample,
        wake: bool,
        numeric: bool,
        cadence: Option<i64>,
    ) -> Option<u16> {
        let Some(prev) = old else {
            self.pause();
            return None;
        };
        let gap = s.time.saturating_sub(prev.time);
        if wake
            || !numeric
            || s.voltage_only
            || prev.voltage_only
            || !matches!(s.phase, Phase::Idle | Phase::Charging)
            || !matches!(prev.phase, Phase::Idle | Phase::Charging)
            || s.charging != prev.charging
            || s.rebased
            || s.calibrated != prev.calibrated
            || !(1..=100).contains(&prev.raw)
            || !(1..=100).contains(&s.raw)
            || (s.charging && s.raw == 100)
            || !(1..=cadence.unwrap_or(60).saturating_mul(4).clamp(90, 1200)).contains(&gap)
        {
            self.pause();
            return None;
        }
        if !s.charging {
            if s.raw > prev.raw {
                // Reject the previous rate immediately. Re-traversing the
                // same levels after a rebound cannot teach another descent.
                let prior = self.discharge.take().map_or(prev.raw, |run| run.last.1);
                self.rebound_floor = Some(self.rebound_floor.map_or(prior, |v| v.min(prior)));
                self.pending = None;
                self.drain_hint = None;
                return None;
            }
            if self.rebound_floor.is_some_and(|floor| prev.raw > floor) {
                return None;
            }
            if prev.raw - s.raw > 20 {
                self.pause();
                return None;
            }
            self.rebound_floor = None;
            let run = self.discharge.get_or_insert_with(|| Discharge::new(prev));
            let confirmed = self.pending.take().and_then(|point| run.confirm(point));
            self.pending = (s.raw < prev.raw).then_some((s.time, s.raw));
            self.drain_hint = run.seconds(s.time);
            return confirmed;
        }
        let step = s.raw - prev.raw;
        if !(0..=20).contains(&step) {
            self.pause();
            return None;
        }
        if let Some((time, level)) = self.pending.take() {
            if let Some((at, base)) = self.anchor {
                let delta = i64::from(level - base);
                let seconds = time.saturating_sub(at);
                if delta > 0
                    && seconds >= 10 * delta
                    && let Ok(sec) = u16::try_from((seconds + delta / 2) / delta)
                {
                    self.charge.push(sec)
                }
            }
            self.anchor = Some((time, level));
        }
        if step > 0 {
            self.pending = Some((s.time, s.raw));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::learning::Reason;

    fn sample(time: i64, raw: i32) -> Sample {
        Sample {
            time,
            raw,
            mv: 0,
            charging: false,
            rejected_curve: None,
            base_curve: None,
            local_delta: None,
            hardware_low: false,
            rebased: false,
            candidate: raw,
            display: raw,
            reason: Reason::Report,
            phase: Phase::Idle,
            calibrated: false,
            voltage_only: false,
        }
    }

    #[derive(Default)]
    struct Trace {
        rates: Rates,
        prev: Option<Sample>,
    }
    impl Trace {
        fn read(&mut self, s: Sample, wake: bool) -> Option<i64> {
            let old = self.prev.replace(s);
            self.rates.observe(old, s, wake, true, Some(60));
            self.rates.drain_seconds()
        }
        fn at(&mut self, time: i64, raw: i32) -> Option<i64> {
            self.read(sample(time, raw), false)
        }
    }

    #[test]
    fn legacy_ticks_are_ignored_without_losing_charge_history() {
        let legacy = serde_json::json!({"drain":[123,124,125], "charge":[90,100,110]});
        let rates: Rates = serde_json::from_value(legacy).unwrap();
        assert_eq!(rates.drain_seconds(), None);
        assert_eq!(rates.charge_seconds(), Some(100));
        assert!(serde_json::to_value(rates).unwrap().get("drain").is_none());
    }

    #[test]
    fn rebound_invalidates_the_run_and_retracing_old_lows_does_not_count() {
        let mut trace = Trace::default();
        for i in 0..=4 {
            assert_eq!(trace.at(i * 120, 80 - i as i32), None);
        }
        assert_eq!(trace.at(490, 76), Some(120));
        for (i, level) in [80, 79, 78, 77, 76, 76, 80, 79, 78, 77, 76, 76]
            .into_iter()
            .enumerate()
        {
            assert_eq!(trace.at(500 + i as i64 * 120, level), None);
        }
        for i in 1..=4 {
            assert_eq!(trace.at(1820 + i * 120, 76 - i as i32), None);
        }
        // Count the plateau at 76 from t=1700, not the repeated drop to it.
        assert_eq!(trace.at(2310, 72), Some(150));
    }

    #[test]
    fn slow_run_includes_flats_and_expires_on_an_overdue_step() {
        let mut trace = Trace::default();
        for i in 0..=4 {
            trace.at(i * 120, 80 - i as i32);
        }
        assert_eq!(trace.at(500, 76), Some(120));
        assert!(trace.at(720, 76).unwrap() > 120);
        assert_eq!(trace.at(900, 76), None);
        for time in (960..=2400).step_by(120) {
            assert_eq!(trace.at(time, 76), None);
        }
        trace.at(2520, 75);
        assert_eq!(trace.at(2530, 75), Some(600));
    }

    #[test]
    fn timestamps_do_not_limit_the_rate_to_u16_or_cap_fast_devices() {
        for seconds in [5, 90, 100, 72_000] {
            let mut trace = Trace::default();
            let poll = seconds.min(120);
            for time in (0..=4 * seconds).step_by(poll as usize) {
                trace.at(time, 80 - (time / seconds) as i32);
            }
            assert_eq!(trace.at(4 * seconds + 1, 76), Some(seconds));
        }
    }

    #[test]
    fn gaps_clock_regressions_and_power_or_source_changes_break_the_segment() {
        for (s, wake) in [
            (sample(800, 75), false),
            (sample(490, 75), false),
            (sample(480, 75), false),
            (sample(500, 75), true),
            (
                Sample {
                    charging: true,
                    ..sample(500, 75)
                },
                false,
            ),
            (
                Sample {
                    rebased: true,
                    ..sample(500, 75)
                },
                false,
            ),
            (
                Sample {
                    calibrated: true,
                    ..sample(500, 75)
                },
                false,
            ),
            (
                Sample {
                    voltage_only: true,
                    ..sample(500, 75)
                },
                false,
            ),
        ] {
            let mut trace = Trace::default();
            for i in 0..=4 {
                trace.at(i * 120, 80 - i as i32);
            }
            assert_eq!(trace.at(490, 76), Some(120));
            assert_eq!(trace.read(s, wake), None);
            for i in 1..=3 {
                assert_eq!(trace.at(s.time + i * 120, 75 - i as i32), None);
            }
            assert_eq!(trace.at(s.time + 370, 72), None);
        }
    }
}
