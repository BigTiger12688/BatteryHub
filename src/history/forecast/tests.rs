use super::*;

const NOW: i64 = 1_800_000_000;
fn reading(percent: i32) -> Device {
    Device {
        key: "sample".into(),
        percent,
        ..Default::default()
    }
}
fn feed(h: &mut History, levels: &[i32], step: i64, end: i64) -> Device {
    let mut d = reading(0);
    for (i, &pct) in levels.iter().enumerate() {
        d.percent = pct;
        h.record(&d, end - (levels.len() - 1 - i) as i64 * step);
    }
    d
}
#[test]
fn full_runtime_rejects_sparse_corrections_and_unsupported_multi_day_extrapolations() {
    let mut h = History::default();
    let mut levels = vec![80; 20];
    levels.extend([70, 70, 55, 55, 55, 55]);
    let d = feed(&mut h, &levels, 1800, NOW);
    let f = h.forecast(&d, NOW);
    assert!(f.full_hours.is_none() && f.hours.is_none());
}

// Inspect the short-term model independently of the cycle evidence gate.
fn candidate(h: &History, d: &Device, now: i64) -> Forecast {
    let mut f = Forecast::default();
    h.series[&d.key].estimate(&mut f, now, d.percent, d.charging);
    f
}

fn discharge(h: &mut History, start: i64, end: i32, hours: i64, offline: bool) -> i64 {
    let study = crate::battery::Study::default();
    let mut d = reading(15);
    d.charging = true;
    h.observe(&d, start - 1800, &study);
    d.percent = 100;
    d.charging = false;
    d.full = true;
    h.observe(&d, start, &study);
    d.full = false;
    for i in 1..=hours {
        d.percent = 100 - (100 - end) * i as i32 / hours as i32;
        h.observe(&d, start + i * HOUR, &study);
    }
    let stop = start + hours * HOUR;
    if offline {
        d.connected = false;
        h.observe(&d, stop + 60, &study);
    }
    d.connected = true;
    d.charging = true;
    h.observe(&d, stop + 300, &study);
    stop + 3600
}

#[test]
fn two_measured_empty_cycles_and_a_compatible_current_session_are_required() {
    let mut h = History::default();
    let mut now = discharge(&mut h, NOW, 0, 20, false);
    assert!(h.forecast(&reading(0), now).full_hours.is_none());
    now = discharge(&mut h, now, 0, 20, false);
    let d = feed(&mut h, &[80, 75, 70, 65, 60], HOUR, now + 4 * HOUR);
    let f = h.forecast(&d, now + 4 * HOUR);
    assert_eq!((f.full_hours, f.hours), (Some(20.), Some(12.)));
    let fast = feed(&mut h, &[50, 40, 30, 20], 600, now + 5 * HOUR);
    assert!(h.forecast(&fast, now + 5 * HOUR).hours.is_none());
    assert!(h.clear(Some(&d.key)));
    assert!(h.forecast(&d, now + 4 * HOUR).full_hours.is_none());
}

#[test]
fn nonzero_endpoints_require_three_repeatable_disconnects_and_recharge() {
    for end in [3, 7, 13] {
        let mut h = History::default();
        let mut now = NOW;
        for i in 1..=3 {
            now = discharge(&mut h, now, end, 20, true);
            let f = h.forecast(&reading(end), now);
            assert_eq!(f.full_hours.is_some(), i == 3);
            if i == 3 {
                assert_eq!(i32::from(f.endpoint), end);
            }
        }
        let mut h: History = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
        h.prune(now);
        assert_eq!(h.forecast(&reading(80), now).full_hours, Some(20.));
        h.record(&reading(0), now);
        assert!(h.forecast(&reading(0), now).full_hours.is_none());
    }
}

#[test]
fn topups_inconsistent_endpoints_or_durations_cannot_set_a_runtime() {
    for cases in [
        [(8, 20, false); 3],
        [(2, 20, true), (15, 20, true), (5, 20, true)],
        [(5, 20, true), (5, 35, true), (5, 20, true)],
    ] {
        let mut h = History::default();
        let mut now = NOW;
        for (end, hours, offline) in cases {
            now = discharge(&mut h, now, end, hours, offline);
        }
        assert!(h.forecast(&reading(90), now).full_hours.is_none());
    }
}

#[test]
fn full_gauge_without_a_full_signal_and_sleep_are_not_cycle_boundaries() {
    let mut h = History::default();
    for i in 0..3 {
        let start = NOW + i * DAY;
        h.record(
            &Device {
                charging: true,
                ..reading(10)
            },
            start,
        );
        h.record(&reading(100), start + 1200);
        for k in 1..=10 {
            h.record(&reading(100 - k * 10), start + i64::from(k) * HOUR);
        }
        h.record(
            &Device {
                charging: true,
                ..reading(0)
            },
            start + 11 * HOUR,
        );
    }
    assert_eq!(h.forecast(&reading(0), NOW + 3 * DAY).cycles, 0);
    let mut h = History::default();
    let study = crate::battery::Study::default();
    for i in 0..3 {
        let start = NOW + i * DAY;
        h.record(
            &Device {
                charging: true,
                ..reading(10)
            },
            start,
        );
        h.record(
            &Device {
                full: true,
                ..reading(100)
            },
            start + 1200,
        );
        for k in 1..=10 {
            h.record(&reading(100 - k * 9), start + i64::from(k) * HOUR);
        }
        h.observe(
            &Device {
                asleep: true,
                ..reading(10)
            },
            start + 10 * HOUR + 60,
            &study,
        );
        h.record(
            &Device {
                charging: true,
                ..reading(10)
            },
            start + 11 * HOUR,
        );
    }
    assert_eq!(h.forecast(&reading(10), NOW + 3 * DAY).cycles, 0);
}

#[test]
fn long_cycles_do_not_depend_on_raw_chart_retention() {
    let mut h = History::default();
    let mut now = NOW;
    for _ in 0..2 {
        now = discharge(&mut h, now, 0, 45 * 24, false);
        h.prune(now);
    }
    assert_eq!(h.forecast(&reading(80), now).full_hours, Some(45. * 24.));
}

#[test]
fn no_countdown_or_guess_from_one_drop() {
    let mut h = History::default();
    let d = feed(&mut h, &[80, 80, 70, 70, 70], 1800, NOW);
    assert!(candidate(&h, &d, NOW).hours.is_none());
    let d = feed(&mut h, &[60, 55, 50, 45, 40], HOUR, NOW + DAY);
    assert_eq!(candidate(&h, &d, NOW + DAY).hours, Some(8.));
    assert_eq!(candidate(&h, &d, NOW + DAY + 1200).hours, Some(8.));
    assert_eq!(candidate(&h, &d, NOW + DAY + 1200).updated, Some(NOW + DAY));
    let d = feed(&mut h, &[40, 40, 40, 40], 1800, NOW + DAY + 7200);
    assert!(candidate(&h, &d, NOW + DAY + 7200).hours.is_none());
}
#[test]
fn fast_drain_and_recent_load_override_an_old_average() {
    let mut h = History::default();
    let d = feed(&mut h, &[99, 96, 93, 90], 600, NOW);
    assert_eq!(candidate(&h, &d, NOW).hours, Some(5.));
    let mut h = History::default();
    feed(&mut h, &[96, 95, 94, 93, 92, 91, 90], 1800, NOW - HOUR);
    let d = feed(&mut h, &[87, 84, 81, 78, 75, 72], 600, NOW);
    let f = candidate(&h, &d, NOW);
    assert_eq!(f.reason, "changed");
    assert_eq!(f.confidence, 1);
    assert_eq!(f.hours, Some(4.));
}
#[test]
fn multiple_parts_use_time_not_lowest_percentage() {
    let mut h = History::default();
    let mut d = reading(0);
    let part = |name: &str, percent| Component {
        name: name.into(),
        percent,
        ..Default::default()
    };
    for i in 0..=4 {
        d.batteries = vec![part("α", 30 - i), part("β", 80 - i * 10)];
        d.summarize_batteries();
        h.record(&d, NOW - (4 - i64::from(i)) * HOUR);
    }
    assert_eq!(d.percent, 26);
    for (name, duration) in [("α", 100), ("β", 10)] {
        let mut source = History::default();
        let begin = NOW - 15 * DAY;
        let next = discharge(&mut source, begin, 0, duration, false);
        discharge(&mut source, next, 0, duration, false);
        h.series.entry(part_id("sample", name)).or_default().cycles =
            source.series["sample"].cycles.clone();
    }

    let mut h: History = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
    h.prune(NOW);
    let f = h.forecast(&d, NOW);
    assert_eq!(f.part, "β");
    assert_eq!(f.hours, Some(4.));
    assert_eq!(h.part_forecast(&d, "α", NOW).hours, Some(26.));
    d.batteries.reverse();
    assert_eq!(h.forecast(&d, NOW).hours, Some(4.));
    d.batteries[0].online = false;
    assert_eq!(h.forecast(&d, NOW).hours, Some(26.));
    d.batteries.push(part("γ", 99));
    assert!(h.forecast(&d, NOW).hours.is_none());
    assert!(h.clear(Some(&d.key)));
    assert!(h.series.is_empty());
}
#[test]
fn no_replayed_cached_or_coarse_evidence() {
    let mut h = History::default();
    let mut d = feed(&mut h, &[60, 55, 50, 45, 40], HOUR, NOW);
    let study = crate::battery::Study::default();
    d.replayed = true;
    assert!(!h.observe(&d, NOW + 30, &study));
    assert!(h.forecast(&d, NOW + 30).hours.is_none());
    d.replayed = false;
    d.cached_at = Some(NOW);
    assert!(h.observe(&d, NOW + 60, &study));
    d.cached_at = None;
    h.observe(&d, NOW + 120, &study);
    assert!(h.forecast(&d, NOW + 120).hours.is_none());
    assert!(h.summary(&d, NOW + 120, 1).points.last().unwrap().gap);
    d.level = "2/4".into();
    assert_eq!(h.forecast(&d, NOW + 120).reason, "scale");
}
#[test]
fn confidence_requires_repeated_evidence_and_range_uses_real_rates() {
    let mut h = History::default();
    feed(&mut h, &[90, 88, 86, 84], HOUR, NOW - 10 * DAY);
    let d = feed(&mut h, &[90, 87, 84, 81], HOUR, NOW);
    let f = candidate(&h, &d, NOW);
    assert_eq!(f.week_rate, Some(3.));
    assert_eq!(f.month_rate, Some(2.5));
    assert_eq!((f.low_hours, f.high_hours), (Some(27.), Some(40.5)));
    let levels: Vec<_> = (0..=12).map(|i| 100 - i * 2).collect();
    let d = feed(&mut h, &levels, HOUR, NOW + DAY);
    assert_eq!(candidate(&h, &d, NOW + DAY).confidence, 2);
}
#[test]
fn brief_charge_breaks_discharge_and_stalled_charge_expires() {
    let mut h = History::default();
    let d = feed(&mut h, &[60, 55, 50, 45, 40], HOUR, NOW);
    let mut plugged = Device {
        charging: true,
        ..d.clone()
    };
    h.record(&plugged, NOW + 5);
    let starting = h.forecast(&plugged, NOW + 5);
    assert!(starting.charging && starting.to_full.is_none());
    assert!(starting.full_hours.is_none());
    h.record(&d, NOW + 15);
    assert!(h.forecast(&d, NOW + 15).hours.is_none());
    h.record(&plugged, NOW + 300);
    plugged.percent = 50;
    h.record(&plugged, NOW + 900);
    assert_eq!(h.forecast(&plugged, NOW + 900).to_full, Some(50));
    h.record(&plugged, NOW + 3000);
    assert_eq!(h.forecast(&plugged, NOW + 3000).to_full, None);
}

#[test]
fn sleep_gaps_do_not_count_as_usage() {
    let mut h = History::default();
    let study = crate::battery::Study::default();
    let mut d = reading(80);
    for i in 0..6 {
        let start = NOW + i * 2 * HOUR;
        h.observe(&d, start, &study);
        assert!(h.forecast(&d, start).hours.is_none());
        d.percent -= 1;
        h.observe(&d, start + 1200, &study);
        if i < 5 {
            d.asleep = true;
            h.observe(&d, start + 1250, &study);
            d.asleep = false;
        }
    }
    let t = NOW + 10 * HOUR + 1200;
    assert!(h.forecast(&d, t).hours.is_none());
    let f = candidate(&h, &d, t);
    assert_eq!(f.reason, "awake");
    assert_eq!(f.observed_hours, 2.);
    assert_eq!(f.rate, Some(3.));
    assert_eq!(f.confidence, 1);
    assert_eq!(f.hours, Some(74. / 3.));
}

#[test]
#[ignore = "Read-only rolling backtest using locally recorded discharge data"]
fn backtest_local_history() {
    let path = crate::monitor::data_dir().join("history.json");
    let mut saved: History = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    saved.prune(chrono::Utc::now().timestamp());
    let mut errors = Vec::new();
    let mut tested = 0;
    for s in saved.series.values() {
        let mut series = Series::default();
        let mut compared = 0;
        for &p in &s.samples {
            if let Some(prev) = series.samples.back()
                && !broken(prev, &p)
                && (1800..=3600).contains(&(p.time - prev.time))
            {
                tested += 1;
                // Only data available before the next observation may be used.
                let mut f = Forecast::default();
                series.estimate(&mut f, prev.time, prev.percent, false);
                if let Some(rate) = f.rate {
                    let expected =
                        f64::from(prev.percent) - rate * (p.time - prev.time) as f64 / 3600.;
                    errors.push((expected - f64::from(p.percent)).abs());
                    compared += 1;
                }
            }
            series.samples.push_back(p);
        }
        println!("points={} forecasts={}", s.samples.len(), compared);
    }
    println!(
        "eligible={tested} compared={} median absolute error in percentage points={:?}",
        errors.len(),
        median(&mut errors)
    );
    assert!(errors.iter().all(|e| e.is_finite()));
}

#[test]
fn transient_endpoints_cannot_bias_a_long_trend_in_either_direction() {
    for (from, to) in [(92, 80), (88, 80), (90, 81), (90, 78)] {
        let mut h = History::default();
        let mut series: Vec<_> = (0..=20).map(|i| 90 - i / 2).collect();
        series[0] = from;
        series[20] = to;
        let d = feed(&mut h, &series, 1800, NOW);
        let f = candidate(&h, &d, NOW);
        assert!((f.rate.unwrap() - 1.).abs() < 0.15, "{from} {to} {f:?}");
    }
}

#[test]
fn sustained_reduction_in_load_is_not_hidden() {
    let mut h = History::default();
    feed(&mut h, &[99, 94, 89, 84, 79, 74, 69], 1800, NOW - 3 * HOUR);
    let d = feed(&mut h, &[68, 67, 66, 65, 64, 63], 1800, NOW);
    let f = candidate(&h, &d, NOW);
    assert_eq!(f.reason, "changed");
    assert_eq!(f.rate, Some(2.));
}
