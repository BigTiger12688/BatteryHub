//! Seconds per percentage point between confirmed raw gauge transitions.
//! Do not measure a partial first step, gaps or the smoothing policy itself.
use super::{Phase, Sample, Window};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Rates {
    drain: Window,
    charge: Window,
    #[serde(skip)]
    anchor: Option<(i64, i32)>,
    #[serde(skip)]
    pending: Option<(i64, i32)>,
}

impl Rates {
    pub fn drain_seconds(&self) -> Option<i64> {
        self.drain.median(3)
    }
    pub fn charge_seconds(&self) -> Option<i64> {
        self.charge.median(3)
    }
    pub fn pause(&mut self) {
        self.anchor = None;
        self.pending = None;
    }
    pub fn observe(
        &mut self,
        old: Option<Sample>,
        s: Sample,
        wake: bool,
        numeric: bool,
        cadence: Option<i64>,
    ) {
        let Some(prev) = old else { return self.pause() };
        let gap = s.time.saturating_sub(prev.time);
        let direction = if s.charging { 1 } else { -1 };
        let step = direction * (s.raw - prev.raw);
        if wake
            || !numeric
            || s.voltage_only
            || prev.voltage_only
            || s.phase == Phase::Confirmed
            || prev.phase == Phase::Confirmed
            || s.charging != prev.charging
            || !(1..=99).contains(&s.raw)
            || !(1..=(cadence.unwrap_or(60) * 4).clamp(90, 1200)).contains(&gap)
            || !(0..=20).contains(&step)
        {
            return self.pause();
        }
        if let Some((time, level)) = self.pending.take() {
            if let Some((at, base)) = self.anchor {
                let delta = i64::from(direction * (level - base));
                let seconds = time.saturating_sub(at);
                if delta > 0
                    && seconds >= 10 * delta
                    && let Ok(sec) = u16::try_from((seconds + delta / 2) / delta)
                {
                    if s.charging {
                        self.charge.push(sec)
                    } else {
                        self.drain.push(sec)
                    }
                }
            }
            self.anchor = Some((time, level));
        }
        if step > 0 {
            self.pending = Some((s.time, s.raw));
        }
    }
}
