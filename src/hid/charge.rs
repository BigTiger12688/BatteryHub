//! Interpret voltage only with an explicit product binding. Never infer a
//! cell chemistry from a percentage, or apply a curve to a composite reading.
use super::{Device, models};
use std::collections::BTreeMap;

fn estimate(points: &[u16; 21], mv: i32) -> i32 {
    let i = points.partition_point(|&p| i32::from(p) < mv);
    if i == 0 {
        return 0;
    }
    if i == points.len() {
        return 100;
    }
    let low = i32::from(points[i - 1]);
    let span = i32::from(points[i]) - low;
    (i as i32 - 1) * 5 + ((mv - low) * 5 + span / 2) / span
}

struct Sample {
    restored: bool,
    // Previous unsmoothed estimate, for rejecting a single voltage dip.
    previous_target: Option<i32>,
    seen: i64,
    step: i64,
    full_since: Option<i64>,
    charging: bool,
    percent: i32,
}
#[derive(Default)]
pub(crate) struct Tracker(BTreeMap<String, Sample>);

impl Tracker {
    pub fn forget(&mut self, key: &str) {
        self.0.remove(key);
    }
    pub fn restore(&mut self, key: &str, percent: i32, seen: i64) {
        if (0..=100).contains(&percent) {
            self.0.insert(
                key.into(),
                Sample {
                    restored: true,
                    previous_target: None,
                    seen,
                    step: seen,
                    percent,
                    charging: false,
                    full_since: None,
                },
            );
        }
    }
    pub fn adjust(&mut self, d: &mut Device, now: i64) -> bool {
        if !d.live() || d.replayed || !d.level.is_empty() || !d.batteries.is_empty() {
            return false;
        }
        let Some(curve) = d.input_id.and_then(models::curve) else {
            return false;
        };
        self.0.retain(|_, s| (0..1800).contains(&(now - s.seen)));
        let raw = d.percent;
        if !(2800..=4500).contains(&d.millivolts) {
            self.forget(&d.key);
            return false;
        }
        let previous = self.0.get(&d.key);
        let mut step = now;
        let mut full_since = None;
        let target = estimate(curve, d.millivolts);
        // Charging raises terminal voltage immediately. Bound progress by
        // elapsed time, never by packet count (multiple apps can query).
        if d.charging {
            if raw == 100 {
                full_since = Some(
                    previous
                        .filter(|s| now - s.seen <= 120)
                        .and_then(|s| s.full_since)
                        .unwrap_or(now),
                );
            }
            d.percent = if let Some(old) = previous {
                let start = if old.charging { old.step } else { now };
                let interval = if old.percent >= 85 { 60 } else { 10 };
                let steps = ((now - start) / interval) as i32;
                let ceiling = if old.percent >= 85 { 99 } else { 85 };
                let next = (old.percent + steps)
                    .min(target)
                    .min(ceiling)
                    .max(old.percent.min(99));
                if next < target && next < ceiling {
                    step = start + i64::from((next - old.percent).max(0)) * interval;
                }
                next
            } else {
                raw.min(99)
            };
            if full_since.is_some_and(|since| now - since >= 35)
                || raw == 100 && previous.is_some_and(|s| s.percent == 100)
            {
                d.percent = 100;
            }
        } else {
            // Terminal voltage recovers as load drops. A rebound (including
            // wake-up after a short sleep) is not evidence of added charge.
            // A new session can reacquire after removal, expiry or invalid data.
            let prior = previous.filter(|s| !s.restored || (target - s.percent).abs() <= 5);
            d.percent = if raw <= 15 {
                // Honor low / empty immediately without bouncing up a step.
                prior.map_or(raw, |s| raw.min(s.percent))
            } else if let Some(old) = prior {
                let start = if old.charging { now } else { old.step };
                let steps = ((now - start) / 10) as i32;
                // Require two lower samples. A one-off dip should not pin the
                // rest of a discharge to an anomalously low value.
                let confirmed = target.max(old.previous_target.unwrap_or(old.percent));
                let next = confirmed.clamp(old.percent - steps, old.percent);
                if target < next {
                    step = start + i64::from(old.percent - next) * 10;
                }
                next
            } else {
                target
            };
        }
        self.0.insert(
            d.key.clone(),
            Sample {
                restored: false,
                previous_target: (!d.charging).then_some(target),
                seen: now,
                step,
                charging: d.charging,
                percent: d.percent,
                full_since,
            },
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(t: &mut Tracker, now: i64, p: i32, mv: i32, ch: bool) -> i32 {
        let mut d = Device {
            key: "rx".into(),
            input_id: Some((0x3554, 0xfb56)),
            percent: p,
            charging: ch,
            millivolts: mv,
            ..Default::default()
        };
        t.adjust(&mut d, now);
        assert_eq!(d.charging, ch);
        d.percent
    }
    #[test]
    fn same_voltage_different_firmware_steps() {
        for pair in [(0x3554, 0xfb56), (0x391d, 0x1005), (0x3554, 0xf505)] {
            let c = models::curve(pair).unwrap();
            for (mv, expected) in [
                (3050, 0),
                (3963, 66),
                (3995, 74),
                (4000, 75),
                (4031, 83),
                (4110, 100),
            ] {
                assert_eq!(estimate(c, mv), expected);
            }
        }
        let mut t = Tracker::default();
        assert_eq!(sample(&mut t, 0, 75, 3995, false), 74);
        assert_eq!(sample(&mut t, 60, 65, 3995, false), 74);
        assert_eq!(sample(&mut t, 61, 0, 3995, false), 0);
        assert_eq!(sample(&mut t, 62, 65, 0, false), 65);
    }
    #[test]
    fn voltage_rebound_after_idle_cannot_add_charge() {
        let mut t = Tracker::default();
        assert_eq!(sample(&mut t, 0, 65, 3990, false), 73);
        for (time, mv) in [
            (15, 3995),
            (26, 3990),
            (97, 3995),
            (240, 4000),
            (260, 3550),
            (270, 3995),
        ] {
            assert_eq!(sample(&mut t, time, 65, mv, false), 73);
        }
        assert_eq!(sample(&mut t, 280, 65, 3988, false), 73);
        assert_eq!(sample(&mut t, 290, 65, 3988, false), 72);
        assert_eq!(sample(&mut t, 300, 65, 3995, false), 72);
        assert_eq!(sample(&mut t, 305, 80, 4244, true), 72);
        assert_eq!(sample(&mut t, 315, 80, 4244, true), 73);
        t.forget("rx");
        assert_eq!(sample(&mut t, 330, 95, 4080, false), 95);
        assert_eq!(sample(&mut t, 2200, 100, 4110, false), 100);
    }
    #[test]
    fn no_plug_spike_or_false_full_and_no_delayed_flag() {
        let mut t = Tracker::default();
        assert_eq!(sample(&mut t, 0, 55, 3963, false), 66);
        for _ in 0..20 {
            assert_eq!(sample(&mut t, 20, 80, 4244, true), 66);
        }
        for n in 1..=9 {
            assert_eq!(sample(&mut t, 20 + n * 10, 80, 4244, true), 66 + n as i32);
        }
        assert_eq!(sample(&mut t, 111, 85, 4031, false), 75);
        assert_eq!(sample(&mut t, 120, 65, 3995, false), 75);
        assert_eq!(sample(&mut t, 121, 65, 3995, false), 74);
        for n in 0..7 {
            assert!(sample(&mut t, 130 + n * 5, 100, 4250, true) < 100);
        }
        assert_eq!(sample(&mut t, 165, 100, 4250, true), 100);
        assert_eq!(sample(&mut t, 2000, 55, 3963, false), 66);
    }
    #[test]
    fn startup_uses_history_only_to_avoid_a_charging_spike() {
        let mut t = Tracker::default();
        t.restore("rx", 65, 15);
        assert_eq!(sample(&mut t, 20, 65, 3995, false), 74);
        t.restore("rx", 74, 21);
        assert_eq!(sample(&mut t, 24, 80, 4244, true), 74);
    }
    #[test]
    fn unrelated_devices_and_cached_values_pass_through() {
        for mut d in [
            Device {
                input_id: Some((0x3434, 0x1234)),
                ..Default::default()
            },
            Device {
                input_id: Some((0x3554, 0xfb56)),
                cached_at: Some(1),
                ..Default::default()
            },
            Device {
                input_id: Some((0x3554, 0xfb56)),
                level: "low".into(),
                ..Default::default()
            },
        ] {
            d.millivolts = 3995;
            d.percent = 65;
            Tracker::default().adjust(&mut d, 10);
            assert_eq!(d.percent, 65);
        }
    }
}
