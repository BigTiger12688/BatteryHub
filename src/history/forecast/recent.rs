//! Calendar time to a nearby gauge milestone, not time to shutdown.
//! Recompute from the bounded, real chart points so old histories work too.
//! No gap contributes a measured drop, online time, or a synthetic sample.
use super::*;

const MIN_DAYS: usize = 5;
const MIN_DROP: i32 = 4;
const WINDOW: i64 = 14 * DAY;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recent {
    pub days: usize,
    pub min_days: usize,
    pub drop: i32,
    pub min_drop: i32,
    pub estimate: Option<Milestone>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Milestone {
    pub target: i32,
    pub low_hours: f64,
    pub high_hours: f64,
}

#[derive(Clone, Copy)]
struct Reading {
    at: i64,
    level: f64,
}

fn boundary(a: Point, b: Point) -> bool {
    let delta = a.percent - b.percent;
    let dt = b.time - a.time;
    a.charging
        || !(-2..=4).contains(&delta)
        || !(1..=DAY).contains(&dt)
        || ((b.gap || dt > HOUR) && delta.abs() > 1)
        || matches!(
            b.gap_reason,
            Some(
                GapReason::Charge
                    | GapReason::Source
                    | GapReason::Correction
                    | GapReason::Replacement
                    | GapReason::Unknown
            )
        )
}

// One vote per hour and then one per day. Busy receivers may report
// thousands of times while a sleeping one only reports a few times.
fn daily(points: &[Point]) -> Vec<Reading> {
    let mut days = Vec::new();
    let mut levels = Vec::new();
    let mut hours = Vec::new();
    let mut values = Vec::new();
    for group in points.chunk_by(|a, b| a.time / DAY == b.time / DAY) {
        levels.clear();
        hours.clear();
        for bucket in group.chunk_by(|a, b| a.time / HOUR == b.time / HOUR) {
            values.clear();
            values.extend(bucket.iter().map(|p| f64::from(p.percent)));
            levels.push(median(&mut values).unwrap());
            hours.push(bucket[bucket.len() / 2].time);
        }
        if hours.len() >= 3 && hours[hours.len() - 1] - hours[0] >= 2 * HOUR {
            days.push(Reading {
                at: (hours[(hours.len() - 1) / 2] + hours[hours.len() / 2]) / 2,
                level: median(&mut levels).unwrap(),
            });
        }
    }
    days
}

fn destination(pct: i32, budget: i32, min_drop: i32, unit: i32) -> Option<i32> {
    [10, 5, 1].into_iter().find_map(|step| {
        let level = (pct - min_drop) / step * step;
        (level > 0 && pct - level <= budget && (pct - level) % unit == 0).then_some(level)
    })
}

// For a device used continuously, measure complete gauge intervals instead
// of waiting for whole days. Ignore the first, left-censored interval.
fn continuous(points: &[Point], now: i64) -> Option<Milestone> {
    let last = points.last()?;
    let mut intervals = Vec::new();
    let mut end = None;
    let mut last_drop = None;
    let mut span = 0;
    let mut step = 0;
    let mut unit = 2;
    for pair in points.windows(2).rev() {
        let (a, b) = (pair[0], pair[1]);
        let drop = a.percent - b.percent;
        if b.gap || b.time - a.time > HOUR || !(0..=2).contains(&drop) || last.time - a.time > DAY {
            break;
        }
        if drop == 0 {
            continue;
        }
        last_drop.get_or_insert(b.time);
        if let Some((at, size)) = end {
            intervals.push((at - b.time) as f64 / f64::from(size));
            span += size;
            step = step.max(size);
            unit = unit.min(size);
        }
        end = Some((b.time, drop));
        if intervals.len() == 16 {
            break;
        }
    }
    if intervals.len() < 8 || last_drop? - end?.0 < 2 * HOUR {
        return None;
    }
    // Newest first. Each of the last three changes must independently
    // agree with an estimate made using only changes preceding it.
    for i in 0..3 {
        let prior = habits::middle(intervals[i + 1..].to_vec());
        if !(0.8..=1.25).contains(&(intervals[i] / prior)) {
            return None;
        }
    }
    intervals.sort_unstable_by(f64::total_cmp);
    let (fast, slow) = (*intervals.first()?, *intervals.last()?);
    let age = (last.time - last_drop?) as f64;
    // A silent gauge cannot confirm that a further tick is still pending.
    // Expire the estimate without crediting wall time as observed usage.
    let margin = f64::from(step);
    if fast < 60. || slow > fast * 1.5 || (now - last_drop?) as f64 > slow * margin {
        return None;
    }
    let target = destination(last.percent, span / 2, 3 * step, unit)?;
    let delta = f64::from(last.percent - target);
    Some(Milestone {
        target,
        low_hours: ((delta - margin) * fast - age) / HOUR as f64,
        high_hours: ((delta + margin) * slow - age) / HOUR as f64,
    })
}

fn rates(days: &[Reading]) -> Vec<f64> {
    let mut slopes = Vec::new();
    for (i, a) in days.iter().enumerate() {
        for b in days.iter().skip(i + 2) {
            let dt = b.at - a.at;
            if dt >= DAY {
                slopes.push((a.level - b.level) * DAY as f64 / dt as f64);
            }
        }
    }
    slopes
}

struct DailyPace {
    rate: f64,
    span: f64,
    margin: f64,
    slow: f64,
    fast: f64,
}

// The retrospective rate and the nearby milestone must be supported by
// the same evidence. The former does not imply a known empty endpoint.
fn daily_pace(days: &[Reading], actual: Point) -> Option<DailyPace> {
    let first = days.first()?;
    let last = days.last()?;
    let span = first.level - last.level;
    if days.len() < MIN_DAYS
        || span < f64::from(MIN_DROP)
        || last.at - first.at < 3 * DAY
        || actual.time - last.at > DAY
        || days.windows(2).any(|w| {
            w[1].at - w[0].at > 2 * DAY
                || w[1].level > w[0].level + 1.
                || w[0].level - w[1].level > span / 2.
        })
    {
        return None;
    }

    // Fit only on earlier days, then test against two unseen daily medians.
    // A plateau or a recent change in workload must revoke a stale forecast.
    let mut measured = rates(days);
    let rate = median(&mut measured)?;
    if rate <= 0. {
        return None;
    }
    let mut margin = 1_f64;
    for split in days.len() - 2..days.len() {
        let prior = median(&mut rates(&days[..split]))?;
        let prev = days[split - 1];
        let sample = days[split];
        let expected = prior * (sample.at - prev.at) as f64 / DAY as f64;
        let error = (prev.level - sample.level - expected).abs();
        if !(0.55..=1.65).contains(&(prior / rate)) || error > (expected * 0.3).max(1.5) {
            return None;
        }
        margin = margin.max(error);
    }
    let prev = days[days.len() - 3];
    let recent = (last.level - f64::from(actual.percent))
        - rate * (actual.time - last.at) as f64 / DAY as f64;
    let tail = (prev.level - last.level) * DAY as f64 / (last.at - prev.at) as f64;
    if recent.abs() > (rate * 0.35).max(1.5) || !(0.5..=1.7).contains(&(tail / rate)) {
        return None;
    }

    let slow = measured[measured.len() / 4];
    let fast = measured[measured.len() * 3 / 4];
    if slow <= 0. || fast > slow * 1.7 {
        return None;
    }
    Some(DailyPace {
        rate,
        span,
        margin,
        slow,
        fast,
    })
}

fn project(days: &[Reading], actual: Point, unit: i32) -> Option<Milestone> {
    let DailyPace {
        rate,
        span,
        margin,
        slow,
        fast,
    } = daily_pace(days, actual)?;
    // Prefer a round, nearby percentage. Never advertise an unobserved
    // cutoff, and never project farther than the measured discharge.
    let budget = (span * 0.75).floor().min(rate * 7.).min(20.) as i32;
    let pct = actual.percent;
    let target = destination(pct, budget, 3 * unit, unit)?;
    let margin = margin.max(f64::from(unit));
    let delta = f64::from(pct - target);
    if margin * 2. >= delta {
        return None;
    }
    Some(Milestone {
        target,
        low_hours: (delta - margin) * 24. / fast,
        high_hours: (delta + margin) * 24. / slow,
    })
}

fn segment(s: &Series, actual: Point) -> Option<Vec<Point>> {
    let start = (actual.time - WINDOW)
        .max(s.model_start)
        .max(s.sessions.back().map_or(0, |c| c.end.saturating_add(1)));
    let mut points = vec![actual];
    for &p in s.samples.iter().rev() {
        if p.time < start {
            break;
        }
        if p.time == actual.time {
            if p.percent != actual.percent || p.charging != actual.charging {
                return None;
            }
            // Preserve the boundary recorded on the stored chart point.
            points[0] = p;
            continue;
        }
        if boundary(p, *points.last()?) {
            break;
        }
        points.push(p);
    }
    points.reverse();
    Some(points)
}

fn decline_step(points: &[Point], actual: Point) -> Option<i32> {
    // Check that decline was also observed within sessions. A succession
    // of lower readings only on reconnect cannot establish a discharge.
    let mut seen = 0;
    let mut latest = None;
    let mut unit = None;
    let mut low = points.first()?.percent;
    for pair in points.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        if b.percent < low && !b.gap && b.time - a.time <= HOUR {
            seen += 1;
            latest = Some(b.time);
            // Preserve a consistent coarse step. Irregular chart sampling
            // can combine several gauge changes into one observation.
            let drop = a.percent - b.percent;
            unit = Some(match unit {
                Some(previous) if previous != drop => 1,
                _ => drop,
            });
        }
        low = low.min(b.percent);
    }
    // The recent two-day pace check also needs a witnessed new low.
    if seen < 3 || actual.percent > low + 1 || actual.time - latest? > 2 * DAY {
        return None;
    }
    unit
}

impl History {
    /// Calendar percentage points per hour, including standby. Retrospective
    /// only: never use elapsed wall time after the last actual observation.
    pub(crate) fn average_drain(&self, key: &str, part: &str, now: i64) -> Option<f64> {
        let s = self.series.get(&part_id(key, part))?;
        let actual = s.last_observed.or_else(|| s.samples.back().copied())?;
        if s.awaiting_sample
            || s.unresolved_curve
            || actual.charging
            || !(0..=DAY).contains(&now.saturating_sub(actual.time))
            || s.pending_gap.is_some_and(|reason| {
                matches!(
                    reason,
                    GapReason::Charge
                        | GapReason::Source
                        | GapReason::Replacement
                        | GapReason::Correction
                        | GapReason::Unknown
                )
            })
        {
            return None;
        }
        let points = segment(s, actual)?;
        decline_step(&points, actual)?;
        Some(daily_pace(&daily(&points), actual)?.rate / 24.)
    }
}

pub(super) fn measure(s: &Series, pct: i32, now: i64) -> Option<Recent> {
    let actual = s.last_observed?;
    if s.awaiting_sample
        || s.interrupted
        || s.unresolved_curve
        || actual.charging
        || actual.percent != pct
        || pct <= 0
        || !(0..=HOUR).contains(&now.saturating_sub(actual.time))
    {
        return None;
    }
    let points = segment(s, actual)?;
    let days = daily(&points);
    let drop = days
        .first()
        .zip(days.last())
        .map_or(0, |(a, b)| (a.level - b.level).max(0.).floor() as i32);
    let estimate = decline_step(&points, actual).and_then(|unit| {
        project(&days, actual, unit)
            .or_else(|| continuous(&points, now))
            .filter(|m| s.cycles.above_recent_endpoints(m.target, now))
    });
    Some(Recent {
        days: days.len(),
        min_days: MIN_DAYS,
        drop,
        min_drop: MIN_DROP,
        estimate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: i64 = 20800 * DAY;

    fn sample(percent: i32) -> Device {
        Device {
            key: "slow".into(),
            percent,
            ..Default::default()
        }
    }

    // Long breaks between real sessions. A day's first value alone
    // is not counted as evidence for the change in that day.
    fn trace(levels: &[i32]) -> (History, i64) {
        let mut h = History::default();
        let mut now = FIRST;
        for (i, level) in levels.iter().enumerate() {
            for hour in 0..=9 {
                now = FIRST + i as i64 * DAY + hour * HOUR;
                h.record(&sample(level + i32::from(hour < 3)), now);
            }
        }
        (h, now)
    }

    #[test]
    fn milestone_before_first_charge_does_not_invent_an_endpoint() {
        let (mut h, now) = trace(&[80, 79, 78, 77, 76, 75, 74]);
        let f = h.forecast(&sample(74), now);
        let m = f.recent.unwrap().estimate.unwrap();
        assert_eq!(m.target, 70);
        assert!(m.low_hours <= 96. && m.high_hours >= 96.);
        assert!(f.hours.is_none() && f.full_hours.is_none() && f.learning.unwrap().next.is_none());
        assert_eq!(f.cycles, 0);
        assert_eq!(
            h.summary(&sample(74), now, 1)
                .forecast
                .recent
                .unwrap()
                .estimate
                .unwrap()
                .target,
            70
        );
        assert!(h.forecast(&sample(74), now + HOUR + 1).recent.is_none());
        h.forget_hints("slow");
        h.record(&sample(74), now + HOUR);
        assert!(
            h.forecast(&sample(74), now + HOUR)
                .recent
                .unwrap()
                .estimate
                .is_none()
        );
    }

    #[test]
    fn measured_speed_accounts_for_standby_and_rejects_repeated_bounces() {
        let (h, now) = trace(&[80, 79, 78, 77, 76, 75, 74]);
        let average = h.average_drain("slow", "", now).unwrap();
        assert!((average * 24. - 1.).abs() < 0.01);
        assert_eq!(h.average_drain("slow", "other", now), None);
        assert_eq!(h.average_drain("slow", "", now + DAY + 1), None);
        for levels in [
            [76, 75, 76, 74, 76, 75, 76],
            [80, 80, 80, 74, 74, 74, 74],
            [80, 79, 78, 77, 76, 76, 76],
        ] {
            let (h, now) = trace(&levels);
            assert_eq!(h.average_drain("slow", "", now), None);
        }
    }

    #[test]
    fn old_observed_steps_cannot_validate_recent_reconnect_only_losses() {
        let (mut h, now) = trace(&[80, 79, 78, 77, 76, 75, 74]);
        let s = h.series.get_mut("slow").unwrap();
        // The daily medians remain perfectly linear, but the last three
        // changes were observed only after losing the radio link.
        for p in &mut s.samples {
            if p.time >= FIRST + 4 * DAY && p.time % DAY == 3 * HOUR {
                p.gap = true;
                p.gap_reason = Some(GapReason::RadioSilent);
            }
        }
        assert!(measure(s, 74, now).unwrap().estimate.is_none());
        assert_eq!(h.average_drain("slow", "", now), None);
    }

    #[test]
    fn continuous_target_respects_the_gauge_and_the_last_observation() {
        let mut h = History::default();
        for i in 0..=10 {
            h.record(&sample(97 - 2 * i), FIRST + i64::from(i) * 1800);
        }
        let now = FIRST + 5 * HOUR;
        let s = &h.series["slow"];
        let m = measure(s, 77, now).unwrap().estimate.unwrap();
        // This gauge never reports 70. At 71 there are three ticks left.
        assert_eq!(m.target, 71);
        assert!(m.low_hours <= 1. && m.high_hours >= 2.);
        assert!(measure(s, 77, now + 1801).unwrap().estimate.is_none());
    }

    #[test]
    fn daily_target_and_bounds_respect_coarse_steps_too() {
        let mut h = History::default();
        for i in 0..7 {
            for hour in 0..=9 {
                let level = 89 - 2 * i + 2 * i32::from(hour < 3);
                h.record(&sample(level), FIRST + i64::from(i) * DAY + hour * HOUR);
            }
        }
        let now = FIRST + 6 * DAY + 9 * HOUR;
        let m = measure(&h.series["slow"], 77, now)
            .unwrap()
            .estimate
            .unwrap();
        assert_eq!(m.target, 71);
        assert!(m.low_hours <= 48. && m.high_hours >= 96.);
        assert_eq!(h.average_drain("slow", "", now), Some(2. / 24.));
    }

    #[test]
    fn continuous_use_validates_within_one_day_but_stops_after_sleep_or_stall() {
        let mut h = History::default();
        for i in 0..=10 {
            h.record(&sample(84 - i), FIRST + i64::from(i) * 1800);
        }
        let now = FIRST + 5 * HOUR;
        let f = h.forecast(&sample(74), now);
        let m = f.recent.unwrap().estimate.unwrap();
        assert_eq!(m.target, 70);
        assert!(m.low_hours <= 2. && m.high_hours >= 2.);
        assert!(f.hours.is_none() && f.full_hours.is_none());
        let mut broken = h.clone();
        broken.series.get_mut("slow").unwrap().samples[6].gap = true;
        assert!(
            broken
                .forecast(&sample(74), now)
                .recent
                .unwrap()
                .estimate
                .is_none()
        );
        h.record(&sample(74), now + HOUR);
        assert!(
            h.forecast(&sample(74), now + HOUR)
                .recent
                .and_then(|r| r.estimate)
                .is_none()
        );
    }

    #[test]
    fn no_extrapolation_from_volume_corrections_or_workload_changes() {
        for levels in [
            [90, 90, 90, 90, 90, 90, 90],
            [90, 89, 90, 89, 90, 89, 90],
            [90, 90, 90, 79, 79, 79, 79],
            [90, 89, 88, 87, 86, 86, 86],
            [90, 89, 88, 87, 86, 85, 81],
            [90, 89, 88, 87, 86, 92, 91],
        ] {
            let (h, now) = trace(&levels);
            assert!(
                h.forecast(&sample(levels[6]), now)
                    .recent
                    .and_then(|r| r.estimate)
                    .is_none(),
                "{levels:?}"
            );
        }
        let (mut h, now) = trace(&[80, 79, 78, 77, 76, 75, 74]);
        let s = h.series.get_mut("slow").unwrap();
        for p in &mut s.samples {
            p.gap = true;
            p.gap_reason = Some(GapReason::RadioSilent);
        }
        assert!(
            h.forecast(&sample(74), now)
                .recent
                .unwrap()
                .estimate
                .is_none()
        );
    }

    #[test]
    fn never_bridge_measurement_or_cell_boundaries() {
        let (h, now) = trace(&[80, 79, 78, 77, 76, 75, 74]);
        for reason in [
            GapReason::Charge,
            GapReason::Source,
            GapReason::Replacement,
            GapReason::Correction,
            GapReason::Unknown,
        ] {
            let mut s = h.series["slow"].clone();
            let p = s.samples.back_mut().unwrap();
            p.gap = true;
            p.gap_reason = Some(reason);
            assert!(measure(&s, 74, now).unwrap().estimate.is_none());
        }
        for d in [
            Device {
                charging: true,
                ..sample(74)
            },
            Device {
                asleep: true,
                ..sample(74)
            },
            Device {
                replayed: true,
                ..sample(74)
            },
            Device {
                poll_deferred: true,
                ..sample(74)
            },
            Device {
                cached_at: Some(now),
                ..sample(74)
            },
            Device {
                level: "high".into(),
                ..sample(74)
            },
        ] {
            assert!(h.forecast(&d, now).recent.is_none());
        }
        let mut pair = sample(74);
        let mut h = h;
        for name in ["A", "B"] {
            h.series
                .insert(part_id("slow", name), h.series["slow"].clone());
            pair.batteries.push(Component {
                name: name.into(),
                percent: 74,
                online: true,
                ..Default::default()
            });
        }
        assert!(
            h.part_forecast(&pair, "A", now)
                .recent
                .unwrap()
                .estimate
                .is_some()
        );
        assert!(h.forecast(&pair, now).recent.is_none());
    }

    #[test]
    #[ignore = "Read-only replay of saved histories; never polls hardware"]
    fn replay_saved_milestones() {
        let dir = crate::monitor::data_dir();
        let read = |name| {
            serde_json::from_slice::<History>(&std::fs::read(dir.join(name)).unwrap()).unwrap()
        };
        let mut h = read("history.json");
        h.restore_models(read("runtime-learning.json"));
        h.prune(chrono::Utc::now().timestamp());
        for s in h.series.values().filter(|s| s.samples.len() > 20) {
            let mut copy = s.clone();
            let Some(&p) = s.samples.back() else { continue };
            copy.last_observed = Some(p);
            let mut view = History::default();
            view.series.insert("slow".to_owned(), copy);
            let f = view.forecast(&sample(p.percent), p.time);
            println!(
                "latest={} points={} reason={} recent={:?} average={:?}",
                p.percent,
                s.samples.len(),
                f.reason,
                f.recent,
                view.average_drain("slow", "", p.time)
            );
        }
    }
}
