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
fn guidance_tracks_actual_cycle_evidence_not_chart_volume() {
    let mut h = History::default();
    let f = h.forecast(&reading(76), NOW);
    let g = f.guidance.unwrap();
    assert_eq!((g.state, g.cycles_required), ("cycles", None));
    let d = feed(&mut h, &[76; 320], 1800, NOW);
    let f = h.forecast(&d, NOW);
    let json = serde_json::to_value(&f).unwrap();
    assert!(json["guidance"]["cyclesRequired"].is_null());
    assert_eq!(json["guidance"]["cycleState"], "cycles");
    assert_eq!(json["learning"]["requiredCharges"], 6);
    assert_eq!(json["learning"]["requiredTests"], 3);
    assert_eq!(json["learning"]["partOnly"], false);
    assert_eq!(json["learning"]["minCurrentSteps"], 3);
    assert_eq!(json["learning"]["minCurrentDrop"], 6);
    assert_eq!(json["trend"]["intervals"], 0);
    assert_eq!(json["trend"]["span"], 0);
    assert_eq!(json["trend"]["minChecks"], 3);
    assert_eq!(json["trend"]["minIntervals"], 5);
    assert_eq!(json["trend"]["minDays"], 5);
    assert_eq!(json["trend"]["minSpan"], 8);
    assert!(json["guidance"].get("charge").is_none());
    assert_eq!(f.cycles, 0);
    assert!(f.hours.is_none() && f.full_hours.is_none());

    let now = discharge(&mut h, NOW + HOUR, 0, 20, false);
    let f = h.forecast(&reading(0), now);
    let g = f.guidance.unwrap();
    assert_eq!(
        (f.cycles, g.cycles_required, g.cycle_state),
        (1, Some(2), "cycles")
    );
    let now = discharge(&mut h, now, 0, 20, false);
    h.record(&reading(90), now);
    let f = h.forecast(&reading(90), now);
    let g = f.guidance.unwrap();
    assert_eq!(g.cycle_state, "ready");
    assert_eq!(g.state, "discharge");
    assert!(f.hours.is_none());
    assert_eq!(f.full_hours, Some(20.));
    assert_eq!(
        h.forecast(&reading(90), now + 4 * HOUR)
            .guidance
            .unwrap()
            .state,
        "gap"
    );
}

#[test]
fn progress_only_counts_consecutive_eligible_cycles_at_read_time() {
    let mut h = History::default();
    let mut now = NOW;
    for _ in 0..3 {
        now = discharge(&mut h, now, 0, 20, false);
    }
    let f = h.forecast(&reading(60), now);
    assert_eq!(f.cycles, 2);
    assert_eq!(f.guidance.unwrap().cycles_required, Some(2));

    // Forecasting can precede the next prune. The count must use exactly
    // the same model time window as the baseline even without a write.
    let partly_expired = now + MODEL_WINDOW - 10 * HOUR;
    let f = h.forecast(&reading(60), partly_expired);
    assert_eq!(f.cycles, 1);
    let g = f.guidance.unwrap();
    assert_eq!((g.cycle_state, g.cycles_required), ("cycles", Some(2)));
    let f = h.forecast(&reading(60), now + MODEL_WINDOW);
    assert_eq!(f.cycles, 0);
    assert_eq!(f.guidance.unwrap().cycles_required, None);
}

#[test]
fn charge_guidance_reports_independent_rises_and_waits_for_a_reliable_rate() {
    let charging = |pct| Device {
        charging: true,
        ..reading(pct)
    };
    let mut h = History::default();
    for (dt, pct) in [(0, 55), (60, 55), (300, 75)] {
        h.record(&charging(pct), NOW + dt);
    }
    let g = h.forecast(&charging(75), NOW + 300).guidance.unwrap();
    assert_eq!(g.state, "charging");
    let c = g.charge.unwrap();
    assert_eq!((c.points, c.minutes, c.rise), (2, 5, 20));
    assert_eq!((c.min_points, c.min_minutes, c.min_rise), (3, 10, 3));
    h.record(&charging(76), NOW + 600);
    let f = h.forecast(&charging(76), NOW + 600);
    assert!(f.to_full.is_none());
    assert_eq!(f.guidance.unwrap().state, "chargeRate");
    let g = h.forecast(&charging(76), NOW + 2401).guidance.unwrap();
    assert_eq!(g.state, "gap");
    assert!(g.charge.is_none());
    h.record(&charging(100), NOW + 900);
    let f = h.forecast(&charging(100), NOW + 900);
    assert!(f.to_full.is_none());
    assert_eq!(f.guidance.unwrap().state, "fullSignal");
    let confirmed = Device {
        full: true,
        ..reading(100)
    };
    assert!(h.forecast(&confirmed, NOW + 900).guidance.is_none());
}

#[test]
fn held_out_endpoints_survive_snapshot_and_exclude_topups() {
    let mut h = History::default();
    let mut now = NOW;
    for _ in 0..3 {
        now = discharge(&mut h, now, 0, 20, false);
    }
    let (chart, models) = {
        let (chart, models) = h.snapshots();
        (
            serde_json::to_vec(&chart).unwrap(),
            serde_json::to_vec(&models).unwrap(),
        )
    };
    let mut h: History = serde_json::from_slice(&chart).unwrap();
    h.restore_models(serde_json::from_slice(&models).unwrap());
    h.prune(now);
    let checks = h.forecast(&reading(50), now).runtime_checks;
    assert_eq!(checks.comparisons, 2);
    assert_eq!(checks.cycles, 1);
    assert_eq!(checks.coverage, Some(100.));
    assert_eq!(checks.absolute_error_hours, Some(0.));
    now = discharge(&mut h, now, 20, 16, false);
    assert_eq!(h.forecast(&reading(50), now).runtime_checks.comparisons, 2);
    h.forget_hints("sample");
    let cleared = h.forecast(&reading(50), now);
    assert_eq!(cleared.runtime_checks.comparisons, 0);
    assert_eq!(cleared.runs, 0);
    assert!(!h.summary(&reading(50), now, 30).points.is_empty());
}

#[test]
fn prior_misses_in_both_directions_withhold_runtime_until_revalidated() {
    for tail in [2 * HOUR / 3, HOUR * 7 / 5] {
        let mut h = History::default();
        let mut now = NOW;
        for _ in 0..2 {
            now = discharge(&mut h, now, 0, 20, false);
        }
        h.record(
            &Device {
                charging: true,
                ..reading(15)
            },
            now - 1800,
        );
        h.record(
            &Device {
                full: true,
                ..reading(100)
            },
            now,
        );
        for i in 1..=20 {
            now += if i <= 10 { HOUR } else { tail };
            h.record(&reading(100 - i * 5), now);
        }
        h.record(
            &Device {
                charging: true,
                ..reading(0)
            },
            now + 300,
        );
        let f = h.forecast(&reading(60), now + 300);
        let check = f.runtime_checks;
        assert_eq!(f.guidance.unwrap().state, "backtest");
        assert_eq!(check.comparisons, 2);
        assert!(check.withheld, "{check:?}");
        assert_eq!(check.bias_hours.unwrap() > 0., tail < HOUR);
        assert!(check.absolute_error_hours.unwrap() > 3.);
        let mut forecast = Forecast {
            hours: Some(12.),
            full_hours: Some(20.),
            reason: "session",
            ..Default::default()
        };
        h.series["sample"].cycles.review(&mut forecast, now + 300);
        assert!(forecast.hours.is_none() && forecast.full_hours.is_none());
        assert_eq!(forecast.reason, "changed");
        for _ in 0..3 {
            now = discharge(&mut h, now + HOUR, 0, 20, false);
        }
        let check = h.forecast(&reading(60), now).runtime_checks;
        assert!(check.comparisons > 0 && !check.withheld);
    }
}

#[test]
fn conflicting_curve_withholds_times_only_for_affected_battery() {
    let mut h = History::default();
    let now = discharge(&mut h, NOW, 0, 20, false);
    let now = discharge(&mut h, now, 0, 20, false);
    let d = feed(&mut h, &[80, 75, 70, 65, 60], HOUR, now + 4 * HOUR);
    let now = now + 4 * HOUR;
    let other = reading(60);
    let mut pair = Device {
        key: "pair".into(),
        ..other
    };
    for name in ["A", "B"] {
        pair.batteries.push(Component {
            name: name.into(),
            percent: 60,
            ..Default::default()
        });
        let mut cell = h.series["sample"].clone();
        cell.unresolved_curve = name == "A";
        h.series.insert(part_id("pair", name), cell);
    }
    pair.summarize_batteries();
    let withheld = h.forecast(&pair, now);
    assert!(withheld.hours.is_none() && withheld.full_hours.is_none());
    assert_eq!(withheld.cycles, 2);
    assert_eq!(withheld.guidance.unwrap().state, "curve");
    assert!(withheld.learning.is_some());
    assert_eq!(h.part_forecast(&pair, "B", now).hours, Some(12.));
    assert_eq!(h.forecast(&d, now).hours, Some(12.));
    // Charging is also disputed, but a confirmed hardware completion remains valid.
    h.series.get_mut("sample").unwrap().unresolved_curve = true;
    for (dt, pct) in [(60, 60), (360, 65), (660, 70)] {
        h.observe(
            &Device {
                charging: true,
                ..reading(pct)
            },
            now + dt,
            &Default::default(),
        );
    }
    assert_eq!(h.series["sample"].minutes_to_full(now + 660), Some(30));
    let f = h.forecast(
        &Device {
            charging: true,
            ..reading(70)
        },
        now + 660,
    );
    assert!(f.to_full.is_none());
    let f = h.forecast(
        &Device {
            full: true,
            ..reading(100)
        },
        now + 660,
    );
    assert_eq!(f.to_full, Some(0));
}

#[test]
fn rebase_during_charge_preserves_session_and_excludes_old_rate() {
    let mut h = History::default();
    let charging = |p| Device {
        charging: true,
        ..reading(p)
    };
    for i in 0..3 {
        h.record(&charging(30 + i * 5), NOW + i64::from(i) * 300);
    }
    assert_eq!(h.forecast(&charging(40), NOW + 600).to_full, Some(60));
    let stale = Device {
        inventory_incomplete: true,
        ..charging(40)
    };
    assert!(h.forecast(&stale, NOW + 600).to_full.is_none());
    h.series.get_mut("sample").unwrap().break_measurement();
    h.record(&charging(45), NOW + 900);
    assert!(h.forecast(&charging(45), NOW + 900).to_full.is_none());
    assert_eq!(h.series["sample"].sessions.len(), 1);
    assert_eq!(h.series["sample"].charge_points.len(), 1);
}

#[test]
fn newer_cycles_weight_more_without_narrowing_measured_range() {
    let mut h = History::default();
    let now = discharge(&mut h, NOW, 0, 24, false);
    let now = discharge(&mut h, now + 50 * DAY, 0, 20, false);
    let f = h.forecast(&reading(65), now);
    assert!(f.full_hours.is_some_and(|h| (20.0..22.0).contains(&h)));
    assert_eq!(
        (f.full_low_hours, f.full_high_hours),
        (Some(20.), Some(24.))
    );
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
    assert_eq!(f.guidance.unwrap().state, "ready");
    for stale in [
        Device {
            poll_deferred: true,
            ..d.clone()
        },
        Device {
            inventory_incomplete: true,
            ..d.clone()
        },
    ] {
        let old = h.forecast(&stale, now + 4 * HOUR);
        assert_eq!(old.full_hours, Some(20.));
        assert_eq!(old.hours, None);
        assert_eq!(old.reason, "gap");
    }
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
            assert_eq!(f.guidance.as_ref().unwrap().cycles_required, Some(3));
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
fn short_range_does_not_project_through_a_previously_observed_disconnect() {
    let mut h = History::default();
    let start = discharge(&mut h, NOW, 11, 20, true);
    let now = start + 5 * HOUR;
    let levels: Vec<_> = (14..=24).rev().collect();
    let d = feed(&mut h, &levels, HOUR / 2, now);
    let s = h.series.get_mut("sample").unwrap();
    assert!(!s.cycles.above_recent_endpoints(10, now));
    assert!(s.cycles.above_recent_endpoints(12, now));
    assert!(
        recent::measure(s, d.percent, now)
            .unwrap()
            .estimate
            .is_none()
    );
    s.cycles = Default::default();
    assert_eq!(
        recent::measure(s, d.percent, now)
            .unwrap()
            .estimate
            .unwrap()
            .target,
        10
    );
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
        let f = h.forecast(&reading(90), now);
        assert!(f.full_hours.is_none());
        assert_eq!(
            f.guidance.unwrap().cycle_state,
            if f.cycles == 0 {
                "cycles"
            } else {
                "inconsistent"
            }
        );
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
    assert!(h.forecast(&d, NOW + 30).guidance.is_none());
    d.replayed = false;
    d.cached_at = Some(NOW);
    assert!(h.observe(&d, NOW + 60, &study));
    d.cached_at = None;
    h.observe(&d, NOW + 120, &study);
    assert!(h.forecast(&d, NOW + 120).hours.is_none());
    assert!(h.summary(&d, NOW + 120, 1).points.last().unwrap().gap);
    d.level = "2/4".into();
    assert_eq!(h.forecast(&d, NOW + 120).reason, "scale");
    assert!(h.forecast(&d, NOW + 120).guidance.is_none());
}

#[test]
fn transient_gauges_keep_real_steps_but_do_not_invent_online_seconds() {
    for reason in [
        GapReason::Cached,
        GapReason::Timeout,
        GapReason::RadioSilent,
    ] {
        let mut h = History::default();
        let d = feed(&mut h, &[80, 78, 76, 74, 72, 70, 68], 1800, NOW);
        let missing = Device {
            cached_at: Some(NOW),
            no_response: reason == GapReason::Timeout,
            radio_silent: reason == GapReason::RadioSilent,
            ..d.clone()
        };
        let study = crate::battery::Study::default();
        assert!(h.observe(&missing, NOW + 20, &study));
        assert!(!h.observe(&missing, NOW + 40, &study));
        assert_eq!(h.last_sample(&d.key).unwrap().time, NOW);
        assert!(h.forecast(&missing, NOW + 40).hours.is_none());
        let (chart, model) = h.snapshots();
        let mut restored: History =
            serde_json::from_value(serde_json::to_value(chart).unwrap()).unwrap();
        restored
            .restore_models(serde_json::from_value(serde_json::to_value(model).unwrap()).unwrap());
        assert!(restored.observe(&d, NOW + 120, &study));
        let raw = restored.last_sample(&d.key).unwrap();
        assert!(raw.gap && !raw.bridge);
        assert_eq!(raw.gap_reason, Some(reason));
        let f = restored.forecast(&d, NOW + 120);
        let t = f.trend.unwrap();
        let l = f.learning.unwrap();
        assert_eq!((t.drops, t.points, t.span), (6, 12, 12));
        assert_eq!((l.current_steps, l.current_drop), (6, 12));
        assert_eq!((t.online_hours, l.online_hours), (3., 3.));
        assert!(f.hours.is_none() && l.next.is_none() && t.projection.is_none());
    }
}

#[test]
fn gauge_retries_cannot_refresh_the_silence_budget_or_train_unobserved_changes() {
    for (elapsed, level) in [
        (120, 67),
        (120, 69),
        (MAX_GAUGE_SILENCE + 1, 68),
        (8 * HOUR, 68),
    ] {
        let mut h = History::default();
        let d = feed(&mut h, &[80, 78, 76, 74, 72, 70, 68], 1800, NOW);
        let missing = Device {
            cached_at: Some(NOW),
            ..d
        };
        let study = crate::battery::Study::default();
        h.observe(&missing, NOW + 10, &study);
        h.observe(&missing, NOW + elapsed - 1, &study);
        let next = reading(level);
        h.observe(&next, NOW + elapsed, &study);
        let f = h.forecast(&next, NOW + elapsed);
        let t = f.trend.unwrap();
        let l = f.learning.unwrap();
        assert_eq!((t.drops, t.points, t.span), (6, 12, 0));
        assert_eq!((l.current_steps, l.current_drop), (0, 0));
        assert_eq!((t.online_hours, t.elapsed_hours), (3., 3.));
        assert!(f.hours.is_none() && l.next.is_none() && t.projection.is_none());
    }
}

#[test]
fn charge_evidence_during_cache_stops_both_models_even_without_a_level() {
    let mut h = History::default();
    let d = feed(&mut h, &[80, 78, 76, 74, 72, 70, 68], 1800, NOW);
    let study = crate::battery::Study::default();
    let missing = Device {
        cached_at: Some(NOW),
        ..d.clone()
    };
    h.observe(&missing, NOW + 10, &study);
    let cable = Device {
        charging: true,
        percent: -1,
        ..d.clone()
    };
    assert!(cable.fresh_charge_only());
    assert!(h.observe(&cable, NOW + 25, &study));
    h.observe(&missing, NOW + 30, &study);
    h.observe(&d, NOW + 75, &study);
    let raw = h.last_sample(&d.key).unwrap();
    assert_eq!(raw.gap_reason, Some(GapReason::Charge));
    let f = h.forecast(&d, NOW + 75);
    assert_eq!(f.trend.unwrap().span, 0);
    assert_eq!(f.learning.unwrap().current_drop, 0);
    assert!(f.hours.is_none() && f.to_full.is_none());
}

#[test]
fn interrupted_component_does_not_break_its_active_sibling() {
    let mut h = History::default();
    let study = crate::battery::Study::default();
    let mut d = reading(70);
    d.batteries = ["left", "right"]
        .map(|name| Component {
            name: name.into(),
            percent: 70,
            ..Default::default()
        })
        .to_vec();
    h.observe(&d, NOW, &study);
    d.batteries.pop();
    h.observe(&d, NOW + 60, &study);
    d.batteries.push(Component {
        name: "right".into(),
        percent: 70,
        ..Default::default()
    });
    h.observe(&d, NOW + 120, &study);
    let left = h.last_sample(&part_id(&d.key, "left")).unwrap();
    let right = h.last_sample(&part_id(&d.key, "right")).unwrap();
    assert!(!left.gap && left.time == NOW);
    assert!(right.gap && right.time == NOW + 120);
    assert_eq!(right.gap_reason, Some(GapReason::MissingPart));
}

#[test]
fn pause_keeps_completed_cycles_but_cannot_teach_an_unobserved_drop() {
    for restored in [80, 79] {
        let mut h = History::default();
        let start = discharge(&mut h, NOW, 0, 20, false);
        let study = crate::battery::Study::default();
        let charging = |pct| Device {
            charging: true,
            ..reading(pct)
        };
        h.observe(&charging(15), start - 1800, &study);
        h.observe(
            &Device {
                full: true,
                ..reading(100)
            },
            start,
            &study,
        );
        for i in 1..=20 {
            let now = start + i * HOUR;
            h.observe(&reading(100 - 5 * i as i32), now, &study);
            if i == 4 {
                h.pause_device_for("sample", GapReason::SystemPause);
                h.observe(&reading(restored), now + 120, &study);
                let p = h.last_sample("sample").unwrap();
                assert!(p.gap && p.gap_reason == Some(GapReason::SystemPause));
            }
        }
        let end = start + 20 * HOUR + 60;
        h.observe(&charging(0), end, &study);
        let f = h.forecast(&reading(0), end);
        assert_eq!(f.cycles, if restored == 80 { 2 } else { 1 });
        assert_eq!(f.full_hours.is_some(), restored == 80);
    }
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
fn charge_eta_needs_independent_consistent_rises_and_recent_evidence() {
    let sequence = |points: &[(i64, i32)], now| {
        let mut h = History::default();
        let mut d = Device {
            charging: true,
            ..reading(40)
        };
        for &(time, pct) in points {
            d.percent = pct;
            h.record(&d, NOW + time);
        }
        h.forecast(&d, NOW + now).to_full
    };
    assert_eq!(sequence(&[(0, 55), (600, 80)], 600), None);
    assert_eq!(sequence(&[(0, 55), (15, 80), (600, 81)], 600), None);
    assert_eq!(sequence(&[(0, 55), (300, 75), (600, 76)], 600), None);
    let steady = [(0, 55), (30, 80), (330, 85), (630, 90)];
    assert_eq!(sequence(&steady, 630), Some(10));
    assert_eq!(sequence(&steady, 2500), None);
    assert_eq!(
        sequence(&[(0, 50), (300, 55), (600, 60), (3000, 62)], 3000),
        None
    );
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
    plugged.percent = 45;
    h.record(&plugged, NOW + 600);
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
fn equal_chart_endpoints_do_not_pool_unexplained_gaps_or_singletons() {
    // Three 40-minute intervals. Only measured periods can count towards
    // pooled usage, even if a renderer adds a guide over an old break.
    let points = |reason| {
        (0..6)
            .map(|i| Point {
                time: NOW + i * 2400,
                percent: 80 - (i as i32 + 1) / 2,
                gap: i > 0 && i % 2 == 0,
                gap_reason: if i > 0 && i % 2 == 0 { reason } else { None },
                bridge: true,
                ..Point::default()
            })
            .collect::<Vec<_>>()
    };
    let p = points(Some(GapReason::Sleeping));
    assert!(awake_periods(&p, &p[4..]).is_some());
    for reason in [
        None,
        Some(GapReason::Charge),
        Some(GapReason::Source),
        Some(GapReason::Cached),
    ] {
        let p = points(reason);
        assert!(awake_periods(&p, &p[4..]).is_none());
    }
    // A middle period with only an isolated point. Two real periods,
    // even with enough elapsed time and drops, do not qualify as three.
    let p = [
        (0, 80),
        (1800, 79),
        (3600, 78),
        (4200, 78),
        (4800, 78),
        (6600, 77),
        (8400, 76),
    ]
    .map(|(dt, percent)| Point {
        time: NOW + dt,
        percent,
        gap: matches!(dt, 4200 | 4800),
        gap_reason: matches!(dt, 4200 | 4800).then_some(GapReason::Sleeping),
        ..Point::default()
    });
    assert!(awake_periods(&p, &p[4..]).is_none());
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
        let habits = habits::Habits::replay(&s.samples, &s.sessions);
        if let Some(p) = s.samples.back() {
            let l = habits.stats(p.time, p.percent, !p.charging, false);
            println!(
                "partial discharges={} tested={} observed points={} next={:?}",
                l.charges, l.tests, l.points, l.next
            );
            if l.tests < 3 {
                assert!(l.next.is_none());
            }
        }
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

fn partial(
    h: &mut History,
    clock: &mut i64,
    top: i32,
    stop: i32,
    speed: i64,
    plug: bool,
) -> Forecast {
    let mut d = reading(top);
    for p in (stop..=top).rev().step_by(2) {
        d.percent = p;
        // Slower discharge at the bottom of the gauge.
        *clock += if p < 50 { 2 * speed } else { speed };
        h.record(&d, *clock);
    }
    let f = h.forecast(&d, *clock);
    if plug {
        d.charging = true;
        d.percent = stop + 15;
        *clock += 60;
        h.record(&d, *clock);
        d.percent += 3;
        *clock += 1800;
        h.record(&d, *clock);
    }
    f
}

#[test]
fn partial_cycles_use_prior_episodes_not_the_plug_spike_or_an_empty_endpoint() {
    for (top, stop) in [(80, 20), (90, 30), (100, 24)] {
        let mut h = History::default();
        let mut time = NOW;
        for i in 0usize..6 {
            let f = partial(&mut h, &mut time, top, stop, 1800, true);
            let l = f.learning.unwrap();
            assert_eq!(l.tests, i.saturating_sub(3));
            assert_eq!(l.charge_drop, i as i32 * (top - stop));
            assert_eq!(l.required_drop, if i == 0 { 90 } else { 150 });
            assert!(!l.validation_failed);
            assert!(l.next.is_none());
            h = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
            h.prune(time);
        }
        let f = partial(&mut h, &mut time, top, 60, 1800, false);
        assert!(f.hours.is_none() && f.full_hours.is_none());
        let l = f.learning.unwrap();
        assert_eq!(l.target, Some(stop));
        assert_eq!(l.tests, 3);
        assert_eq!(l.coverage, Some(100.));
        assert_eq!(l.charges, 6);
        assert_eq!(l.charge_drop, 6 * (top - stop));
        assert_eq!(
            (l.current_steps, l.current_drop),
            (((top - 60) / 2) as u8, top - 60)
        );
        assert_eq!((l.min_current_steps, l.min_current_drop), (3, Some(6)));
        assert!(!l.validation_failed);
        assert!(l.points >= 360);
        let expected = 2.5 + f64::from(50 - stop) * 0.5;
        let (lo, hi) = l.next.unwrap_or_else(|| panic!("{l:?}"));
        assert!((lo..=hi).contains(&expected));
        for d in [
            Device {
                poll_deferred: true,
                ..reading(60)
            },
            Device {
                inventory_incomplete: true,
                ..reading(60)
            },
        ] {
            let pending = h.forecast(&d, time).learning.unwrap();
            assert_eq!(pending.charges, 6);
            assert!(pending.next.is_none());
        }
        assert_eq!(
            h.summary(&reading(60), time, 1)
                .forecast
                .learning
                .unwrap()
                .next,
            Some((lo, hi))
        );
        assert!(
            h.forecast(&reading(60), time + DAY)
                .learning
                .unwrap()
                .next
                .is_none()
        );
        h.forget_hints("sample");
        h.record(&reading(60), time + 60);
        assert_eq!(
            h.forecast(&reading(60), time + 60)
                .learning
                .unwrap()
                .charges,
            0
        );
    }
}

#[test]
fn insufficient_or_changed_history_never_projects_a_recharge() {
    for case in 0..5 {
        let mut h = History::default();
        let mut time = NOW;
        for i in 0..7 {
            let stop = if case == 0 && i % 2 == 0 { 42 } else { 20 };
            let speed = if case == 1 && i % 2 == 0 { 3600 } else { 1800 };
            partial(&mut h, &mut time, 80, stop, speed, true);
        }
        if case == 4 {
            time += 2 * DAY;
        }
        let f = partial(
            &mut h,
            &mut time,
            80,
            if case == 3 { 18 } else { 60 },
            if case == 2 { 600 } else { 1800 },
            false,
        );
        if case != 4 {
            assert!(f.learning.unwrap().next.is_none(), "{case}");
        } else {
            let d = reading(60);
            h.observe(
                &Device {
                    connected: false,
                    ..d.clone()
                },
                time + 10,
                &Default::default(),
            );
            assert!(h.forecast(&d, time + 10).learning.unwrap().next.is_none());
        }
    }
}

#[test]
fn confirmed_sleep_counts_as_elapsed_not_online_and_unknown_gaps_break_learning() {
    let mut h = History::default();
    let mut time = NOW;
    partial(&mut h, &mut time, 80, 60, 1800, false);
    let mut d = reading(60);
    d.asleep = true;
    h.observe(&d, time + 60, &Default::default());
    time += 8 * HOUR;
    d.asleep = false;
    h.observe(&d, time, &Default::default());
    let f = partial(&mut h, &mut time, 58, 40, 1800, false);
    let l = f.learning.unwrap();
    assert_eq!(l.points, 40);
    assert_eq!(l.elapsed_hours - l.online_hours, 8.);
    h.record(&reading(39), time + 2 * DAY);
    assert_eq!(
        h.forecast(&reading(39), time + 2 * DAY)
            .learning
            .unwrap()
            .points,
        40
    );
}

#[test]
fn false_charging_flags_and_large_resets_never_count_as_sessions() {
    let mut h = History::default();
    let mut time = NOW;
    for _ in 0..8 {
        partial(&mut h, &mut time, 80, 60, 1800, false);
        h.record(
            &Device {
                charging: true,
                ..reading(90)
            },
            time + 5,
        );
        time += 1800;
    }
    let f = partial(&mut h, &mut time, 80, 60, 1800, false);
    assert_eq!(f.learning.unwrap().charges, 0);
}

#[test]
fn inconsistent_finish_or_changed_habits_revoke_the_range() {
    let mut h = History::default();
    let mut clock = NOW;
    for stop in [24, 26, 24, 26, 24, 26, 24] {
        partial(&mut h, &mut clock, 80, stop, 1800, true);
    }
    let f = partial(&mut h, &mut clock, 80, 60, 1800, false);
    let l = f.learning.unwrap();
    assert!(l.next.is_some(), "{l:?}");
    let f = partial(&mut h, &mut clock, 58, 26, 900, true);
    assert!(f.learning.unwrap().next.is_none());
    let f = partial(&mut h, &mut clock, 80, 60, 1800, false);
    let l = f.learning.unwrap();
    assert!(l.coverage.unwrap() < 100. && l.next.is_none());
    assert!(l.validation_failed);
}

#[test]
fn current_discharge_goal_tracks_gauge_steps_and_remaining_headroom() {
    for (levels, goal) in [
        ([96, 95, 94, 93], Some(6)),
        ([96, 91, 89, 87], Some(15)),
        ([96, 86, 76, 66], Some(30)),
        ([96, 56, 55, 54], None),
        ([22, 17, 16, 15], None),
    ] {
        let mut h = History::default();
        let d = feed(&mut h, &levels, 1800, NOW);
        let l = h.forecast(&d, NOW).learning.unwrap();
        assert_eq!(l.min_current_drop, goal, "{levels:?}");
        assert_eq!(l.current_steps, 3);
        assert_eq!(l.current_drop, levels[0] - levels[3]);
    }
    let mut h = History::default();
    let mut clock = NOW;
    for _ in 0..6 {
        partial(&mut h, &mut clock, 80, 20, 1800, true);
    }
    let f = partial(&mut h, &mut clock, 80, 24, 1800, false);
    let l = f.learning.unwrap();
    assert_eq!(l.target, Some(20));
    assert!(l.min_current_drop.is_none() && l.next.is_none());
}

#[test]
fn missing_recent_check_is_not_evidence_of_an_inaccurate_prediction() {
    let mut h = History::default();
    let mut clock = NOW;
    for _ in 0..7 {
        partial(&mut h, &mut clock, 80, 20, 1800, true);
    }
    let f = partial(&mut h, &mut clock, 80, 60, 1800, false);
    assert!(f.learning.unwrap().next.is_some());
    // A stored discharge may have ended before a forecast could be frozen.
    let mut saved = serde_json::to_value(h).unwrap();
    let model = &mut saved["series"]["sample"]["habits"];
    model["recent"][6]["score"] = serde_json::Value::Null;
    let restored: History = serde_json::from_value(saved).unwrap();
    let l = restored.forecast(&reading(60), clock).learning.unwrap();
    assert_eq!(l.tests, l.required_tests);
    assert_eq!((l.recent_tests, l.required_recent_tests), (1, 2));
    assert!(l.next.is_none() && !l.validation_failed);
    let stale = restored
        .forecast(&reading(60), clock + HOUR + 1)
        .learning
        .unwrap();
    assert_eq!((stale.current_steps, stale.current_drop), (0, 0));
    assert!(stale.min_current_drop.is_none());
    assert_eq!(stale.charge_drop, l.charge_drop);
}

#[test]
fn independent_batteries_and_old_chart_replay() {
    let mut h = History::default();
    let mut clock = NOW;
    for _ in 0..7 {
        partial(&mut h, &mut clock, 80, 20, 1800, true);
    }
    let f = partial(&mut h, &mut clock, 80, 60, 1800, false);
    assert!(f.learning.unwrap().next.is_some());
    let mut old = h.series.remove("sample").unwrap();
    old.habits = None;
    h.series.insert(part_id("sample", "one"), old);
    let mut d = reading(60);
    d.batteries = ["one", "two"]
        .into_iter()
        .map(|name| Component {
            name: name.into(),
            percent: 60,
            ..Default::default()
        })
        .collect();
    h.record(&d, clock + 1);
    let first = h.part_forecast(&d, "one", clock + 1).learning.unwrap();
    assert!(first.next.is_some(), "{first:?}");
    assert_eq!(
        h.part_forecast(&d, "two", clock + 1)
            .learning
            .unwrap()
            .charges,
        0
    );
    let aggregate = h.forecast(&d, clock + 1);
    let learning = aggregate.learning.unwrap();
    assert!(aggregate.trend.is_none() && learning.part_only && learning.next.is_none());
    assert_eq!(learning.charges, first.charges);
    assert!(aggregate.guidance.is_some());
    d.batteries.pop();
    let single = h.forecast(&d, clock + 1).learning.unwrap();
    assert!(single.next.is_some() && !single.part_only);
    assert!(h.pause_all());
    assert_eq!(
        h.part_forecast(&d, "one", clock + 1)
            .learning
            .unwrap()
            .charges,
        0
    );
}

#[test]
fn full_cycles_use_measured_lower_bands_instead_of_a_straight_line() {
    let mut h = History::default();
    let mut clock = NOW;
    for _ in 0..2 {
        h.record(
            &Device {
                charging: true,
                ..reading(10)
            },
            clock,
        );
        clock += HOUR;
        h.record(
            &Device {
                full: true,
                ..reading(100)
            },
            clock,
        );
        for level in (0..=95).rev().step_by(5) {
            clock += if level >= 50 { HOUR } else { HOUR * 2 };
            h.record(&reading(level), clock);
        }
        clock += HOUR;
        h.record(&reading(0), clock);
        h.record(
            &Device {
                charging: true,
                ..reading(0)
            },
            clock + 60,
        );
        clock += 2 * HOUR;
    }
    let d = feed(&mut h, &[80, 75, 70, 65, 60], HOUR, clock + 5 * HOUR);
    let f = h.forecast(&d, clock + 5 * HOUR);
    assert!(f.hours.is_some_and(|v| (21.0..=24.0).contains(&v)), "{f:?}");
}

#[test]
fn stopping_recording_while_offline_persists_the_reset() {
    let mut h = History::default();
    let mut time = NOW;
    partial(&mut h, &mut time, 80, 24, 1800, true);
    h.observe(
        &Device {
            connected: false,
            ..reading(30)
        },
        time + 60,
        &Default::default(),
    );
    assert_eq!(
        h.forecast(&reading(30), time + 60)
            .learning
            .unwrap()
            .charges,
        1
    );
    assert!(h.pause_all());
    let mut h: History = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
    h.record(&reading(80), time + HOUR);
    assert_eq!(
        h.forecast(&reading(80), time + HOUR)
            .learning
            .unwrap()
            .charges,
        0
    );
}

#[test]
fn old_sessions_without_a_second_plugged_reading_do_not_count() {
    let mut h = History::default();
    let mut time = NOW;
    for _ in 0..7 {
        partial(&mut h, &mut time, 80, 20, 1800, true);
    }
    let s = h.series.get_mut("sample").unwrap();
    s.habits = None;
    s.samples
        .retain(|p| !p.charging || s.sessions.iter().any(|session| session.start == p.time));
    let f = partial(&mut h, &mut time, 80, 60, 1800, false);
    assert_eq!(f.learning.unwrap().charges, 0);
}

#[test]
fn full_receiver_does_not_become_offline_or_count_a_sleeping_zero() {
    let h = History::default();
    let mut d = reading(100);
    d.batteries = vec![
        Component {
            name: "active".into(),
            percent: 100,
            full: true,
            ..Default::default()
        },
        Component {
            name: "standby".into(),
            percent: 0,
            status: "sleeping".into(),
            ..Default::default()
        },
    ];
    d.summarize_batteries();
    assert_eq!(d.percent, 100);
    assert_eq!(h.forecast(&d, NOW).reason, "full");
    assert_eq!(h.forecast(&d, NOW).to_full, Some(0));
    d.batteries[0].full = false;
    assert_eq!(h.forecast(&d, NOW).reason, "samples");
    d.batteries[0].full = true;
    d.cached_at = Some(NOW - 60);
    assert_eq!(h.forecast(&d, NOW).to_full, None);
}

#[test]
fn per_cell_calibration_jump_is_not_consumption_or_a_battery_swap() {
    let mut h = History::default();
    let mut tracker = crate::battery::Tracker::default();
    let mut d = reading(65);
    d.calibration = Some(std::sync::Arc::new(crate::battery::options::Options {
        curve: Some(std::array::from_fn(|i| 3000 + i as u16 * 50)),
        ..Default::default()
    }));
    for i in 0..=35 {
        let now = NOW + i * 60;
        d.batteries = vec![
            Component {
                name: "a".into(),
                percent: 65,
                millivolts: if i < 31 { 3920 } else { 3760 },
                ..Default::default()
            },
            Component {
                name: "b".into(),
                percent: 55,
                millivolts: 3550,
                ..Default::default()
            },
        ];
        d.summarize_batteries();
        tracker.adjust(&mut d, now);
        h.observe(&d, now, &tracker.study);
        if i == 0 {
            assert_eq!(d.batteries[0].percent, 92);
        }
        assert_eq!(tracker.study.gauge("sample", "a", now), Some(65));
    }
    assert_eq!(d.batteries[0].percent, 76);
    let samples = &h.series[&part_id("sample", "a")].samples;
    let last = samples.back().unwrap();
    assert_eq!(last.percent, 76);
    assert!(last.gap);
    assert!(
        !h.series[&part_id("sample", "b")]
            .samples
            .back()
            .unwrap()
            .gap
    );
    assert_eq!(h.forecast(&d, NOW + 35 * 60).hours, None);
}
