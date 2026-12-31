use super::*;

const START: i64 = 1_800_000_000;
fn device(p: i32) -> Device {
    Device {
        key: "cell".into(),
        percent: p,
        ..Default::default()
    }
}
fn simulate(days: i64, count: i64) -> (History, i64) {
    let mut h = History::default();
    let mut now = START;
    for _ in 0..count {
        for j in 0..days * 24 {
            h.record(&device(100 - (75 * j / (days * 24 - 1)) as i32), now);
            if j % 24 == 0 {
                h.prune(now);
            }
            now += HOUR;
        }
        for (after, p) in [(60, 29), (1800, 82)] {
            h.record(
                &Device {
                    charging: true,
                    ..device(p)
                },
                now - HOUR + after,
            );
        }
        let (chart, models) = {
            let (chart, models) = h.snapshots();
            let chart = serde_json::to_vec(&chart).unwrap();
            let models = serde_json::to_vec(&models).unwrap();
            (chart, models)
        };
        h = serde_json::from_slice(&chart).unwrap();
        h.restore_models(serde_json::from_slice(&models).unwrap());
        h.prune(now);
    }
    (h, now)
}

#[test]
fn months_between_charges_and_no_unseen_tail() {
    for days in [60, 90, 120] {
        let (mut h, mut now) = simulate(days, 4);
        for j in 0..=days * 12 {
            h.record(&device(100 - (75 * j / (days * 24 - 1)) as i32), now);
            now += HOUR;
        }
        let f = h.forecast(&device(63), now - HOUR);
        let l = f.learning.unwrap();
        println!(
            "{days}d: charges={} tests={} next={:?} trend={:?}",
            l.charges, l.tests, l.next, f.trend
        );
        let (lo, hi) = l
            .next
            .expect("stable slow cycles with verified local forecasts");
        assert_eq!((l.required_charges, l.required_tests), (4, 2));
        assert!((lo..=hi).contains(&(days as f64 * 12.)));
        assert!(f.hours.is_none() && f.full_hours.is_none());
    }
}

#[test]
fn short_horizon_validation_cannot_fill_a_longer_horizons_progress() {
    let mut h = History::default();
    for j in 0..=10 * 24 {
        h.record(&device(100 - (j / 24) as i32), START + j * HOUR);
    }
    // A gauge dropping 1 pp/day already has >=3 one-day checks. Only
    // the three-day window both spans two ticks and fits the measured drop.
    let f = h.forecast(&device(90), START + 10 * DAY);
    let t = f.trend.unwrap();
    assert!(t.tick.0 >= t.min_checks && t.checks[0].0 >= t.min_checks);
    assert!(t.projection.is_none() && !t.validation_failed);
    assert_eq!(t.eligible_checks, Some(t.checks[1].0));
    assert!(t.eligible_checks.unwrap() < t.min_checks);
}

#[test]
fn before_first_charge_learn_only_validated_horizons() {
    let mut h = History::default();
    for j in 0..=60 * 24 {
        let now = START + j * HOUR;
        h.record(&device(100 - (j / 24) as i32), now);
        if j % 24 == 0 {
            h.prune(now);
        }
    }
    let f = h.forecast(&device(40), START + 60 * DAY);
    let t = f.trend.unwrap();
    println!("{t:?}");
    assert!(t.days >= 60 && t.drops == 60);
    assert!(t.checks[0].0 <= 60 && t.checks[3].0 <= 4 && t.checks[1].0 > 3);
    assert!(t.projection.is_some());
    assert!(t.eligible_checks.unwrap() >= t.min_checks && !t.validation_failed);
    assert!(t.intervals >= t.min_intervals && t.span >= t.min_span);
    assert!(t.discharge_days >= t.min_days && t.tick.0 >= t.min_checks);
    assert_eq!(f.guidance.unwrap().cycle_state, "cycles");
    assert!(f.hours.is_none() && f.full_hours.is_none() && f.learning.unwrap().next.is_none());
    h.prune(START + 120 * DAY);
    assert_eq!(h.summary(&device(40), START + 120 * DAY, 30).count, 0);
    h.record(&device(39), START + 120 * DAY);
    let t = h.forecast(&device(39), START + 120 * DAY).trend.unwrap();
    assert!(t.days >= 60 && t.projection.is_none());
    h.clear(Some("cell"));
    assert!(h.series.is_empty());
}

#[test]
fn a_new_gauge_cannot_inherit_an_old_drift_lock_even_after_restart() {
    for legacy in [false, true] {
        let mut h = History::default();
        for i in 0..=10 {
            h.record(&device(40 - i), START + i64::from(i) * HOUR);
        }
        let drift = START + 10 * HOUR + 600;
        h.record(&device(29), drift);
        assert_eq!(h.forecast(&device(29), drift).reason, "changed");
        let s = h.series.get_mut("cell").unwrap();
        if legacy {
            // Previous builds broke the chart line but kept the drift flag.
            s.break_measurement();
        } else {
            s.change_source();
        }
        let switched = drift + 120;
        h.record(&device(20), switched);
        assert_eq!(
            h.last_sample("cell").unwrap().gap_reason,
            Some(GapReason::Source)
        );
        if !legacy {
            assert_eq!(h.forecast(&device(20), switched).reason, "samples");
        }
        let (chart, models) = h.snapshots();
        let mut restored: History =
            serde_json::from_value(serde_json::to_value(chart).unwrap()).unwrap();
        restored
            .restore_models(serde_json::from_value(serde_json::to_value(models).unwrap()).unwrap());
        let count = restored.series["cell"].samples.len();
        restored.prune(switched);
        assert_eq!(restored.series["cell"].samples.len(), count);
        for i in 1..=6 {
            let now = switched + i * 600;
            restored.record(&device(20), now);
            let f = restored.forecast(&device(20), now);
            assert_eq!(f.reason, "samples");
            assert_eq!(f.trend.as_ref().unwrap().intervals, 0);
            assert!(f.hours.is_none() && f.rate.is_none() && f.full_hours.is_none());
            assert!(f.recent.unwrap().estimate.is_none());
        }
        let now = switched + HOUR;
        for i in 1..=12 {
            restored.record(&device(20 - i), now + i64::from(i) * 1800);
        }
        let f = restored.forecast(&device(8), now + 6 * HOUR);
        assert_eq!(f.trend.unwrap().intervals, 11);
        assert_ne!(f.reason, "changed");
    }
}

#[test]
fn drifting_workload_and_unannounced_replacement() {
    let mut h = History::default();
    for i in 0..=30 * 24 {
        h.record(&device(100 - (i / 24) as i32), START + i * HOUR);
    }
    let end = START + 30 * DAY;
    assert!(
        h.forecast(&device(70), end)
            .trend
            .unwrap()
            .projection
            .is_some()
    );
    h.record(&device(69), end + HOUR);
    let t = h.forecast(&device(69), end + HOUR).trend.unwrap();
    assert_eq!(t.stage, "changed");
    assert!(t.projection.is_none());
    h.record(&device(99), end + 2 * HOUR);
    assert!(h.forecast(&device(99), end + 2 * HOUR).trend.unwrap().days >= 30);
    h.record(&device(99), end + 2 * HOUR + 90);
    let f = h.forecast(&device(99), end + 2 * HOUR + 90);
    assert_eq!(f.trend.unwrap().days, 1);
    assert!(f.hours.is_none() && f.learning.unwrap().next.is_none());
    assert!(h.summary(&device(99), end + 2 * HOUR + 90, 30).points.len() > 500);
}
#[test]
fn observed_bars_are_not_percentages() {
    let mut h = History::default();
    let mut d = device(50);
    for (i, level) in ["4/4", "3/4", "2/4", "1/4", "4/4", "3/4", "2/4", "1/4"]
        .iter()
        .enumerate()
    {
        d.level = level.to_string();
        h.observe(&d, START + i as i64 * HOUR, &Default::default());
    }
    let f = h.forecast(&d, START + 7 * HOUR);
    assert!(f.hours.is_none() && f.learning.is_none());
    assert!(f.trend.unwrap().dwell.contains(&("3/4".into(), 1., 2)));
}
#[test]
fn steady_discharge_beyond_ninety_days() {
    let mut h = History::default();
    let mut now = START;
    for _ in 0..2 {
        h.record(
            &Device {
                charging: true,
                ..device(5)
            },
            now,
        );
        now += HOUR;
        h.record(
            &Device {
                full: true,
                ..device(100)
            },
            now,
        );
        for j in 1..=150 * 24 {
            h.record(&device(100 - (j / 36) as i32), now + j * HOUR);
        }
        now += 150 * DAY;
        h.record(
            &Device {
                charging: true,
                ..device(5)
            },
            now + 300,
        );
        now += 2 * HOUR;
    }
    for i in 0..=20 * 36 {
        h.record(&device(100 - (i / 36) as i32), now + i * HOUR);
    }
    let f = h.forecast(&device(80), now + 20 * 36 * HOUR);
    assert_eq!(f.full_hours, Some(150. * 24.));
    assert!(f.hours.is_some_and(|h| h > 90. * 24.), "{f:?}");
}

#[test]
fn overnight_sleep_does_not_turn_into_online_time() {
    let mut h = History::default();
    let study = crate::battery::Study::default();
    for day in 0..60 {
        let base = START + day * DAY;
        let mut d = device(100 - day as i32);
        for hour in 0..=8 {
            if hour == 4 {
                d.percent -= 1;
            }
            h.observe(&d, base + hour * HOUR, &study);
        }
        if day < 59 {
            d.asleep = true;
            h.observe(&d, base + 8 * HOUR + 60, &study);
        }
        h.prune(base + 9 * HOUR);
    }
    let now = START + 59 * DAY + 8 * HOUR;
    let t = h.forecast(&device(40), now).trend.unwrap();
    assert_eq!(t.online_hours, 480.);
    assert_eq!(t.elapsed_hours, 480. + 59. * 16.);
    assert_eq!(t.drops, 60);
    assert!(matches!(t.projection,Some((14,lo,hi)) if lo<=14 && hi>=14));
    h.prune(now + 731 * DAY);
    assert!(h.series.is_empty());
}

#[test]
fn voltage_reacquisition_preserves_learning_and_breaks_chart_line() {
    let mut h = History::default();
    for i in 0..=48 {
        h.record_gauge(&device(76), START + i * HOUR, 70, None);
    }
    let t = START + 48 * HOUR;
    h.record_gauge(&device(92), t + 120, 70, None);
    h.record_gauge(&device(92), t + 190, 70, None);
    let s = h.summary(&device(92), t + 190, 30);
    assert_eq!(s.latest, Some(92));
    assert!(s.points.last().unwrap().gap);
    assert!(s.forecast.trend.unwrap().days >= 3);
    assert!(s.sessions.is_empty());
}

#[test]
fn continuity_unresolved_measurements_withhold_all_projections() {
    let mut h = History::default();
    for j in 0..=60 * 24 {
        let now = START + j * HOUR;
        h.record(&device(100 - (j / 24) as i32), now);
        if j % 24 == 0 {
            h.prune(now);
        }
    }
    let when = START + 60 * DAY;
    assert!(
        h.forecast(&device(40), when)
            .trend
            .unwrap()
            .projection
            .is_some()
    );
    h.series.get_mut("cell").unwrap().unresolved_curve = true;
    let f = h.forecast(&device(40), when);
    assert!(f.trend.unwrap().projection.is_none());
    assert!(f.hours.is_none() && f.full_hours.is_none() && f.learning.unwrap().next.is_none());
}

#[test]
fn ordinal_timestamps_are_observations_not_dashboard_refresh_or_late_delivery() {
    let mut h = History::default();
    let mut d = device(50);
    d.level = "2/4".into();
    h.observe(&d, START, &Default::default());
    h.observe(&d, START + 30, &Default::default());
    d.level = "1/4".into();
    h.observe(&d, START + 10, &Default::default());
    let f = h.forecast(&d, START + 1200);
    assert_eq!(f.updated, Some(START + 30));
    assert!(f.hours.is_none());
}
#[test]
fn ordinal_parts_cannot_bridge_silent_or_ambiguous_gaps() {
    for state in ["sleeping", "error", "unknown", "offline", "duplicate"] {
        let mut h = History::default();
        let mut d = device(50);
        d.batteries.push(crate::Component {
            name: "A".into(),
            percent: 50,
            level: "2/4".into(),
            ..Default::default()
        });
        h.observe(&d, START, &Default::default());
        assert_eq!(h.part_forecast(&d, "A", START + 2).updated, Some(START));
        if state == "duplicate" {
            d.batteries.push(d.batteries[0].clone());
        } else {
            d.batteries[0].status = state.into();
        }
        h.observe(&d, START + 60, &Default::default());
        let f = h.part_forecast(&d, "A", START + 600);
        assert!(
            f.trend.is_none() && f.hours.is_none() && f.updated.is_none(),
            "{state}"
        );
    }
}

#[test]
fn fresh_sibling_does_not_renew_the_cached_minimum() {
    let mut h = History::default();
    let mut d = device(20);
    d.batteries = [("A", 20), ("B", 80)]
        .map(|(name, percent)| Component {
            name: name.into(),
            percent,
            ..Default::default()
        })
        .into();
    d.reception = Some(
        serde_json::from_value(serde_json::json!({
            "state": "received",
            "samples": [
                {"name":"A","source":"radio","raw":20,"at":START},
                {"name":"B","source":"radio","raw":80,"at":START}
            ]
        }))
        .unwrap(),
    );
    h.observe(&d, START, &Default::default());
    let previous = d.reception.clone().unwrap();
    for (time, pct) in [(START + 1800, 70), (START + HOUR, 20)] {
        let r = d.reception.as_mut().unwrap();
        r.samples[1].at = time;
        r.samples[1].raw = pct;
        r.mark_repeats(&previous);
        d.batteries[1].percent = pct;
        d.summarize_batteries();
        assert!(h.observe(&d, time, &Default::default()));
        assert_eq!(h.part_forecast(&d, "A", time).updated, Some(START));
        assert_eq!(h.part_forecast(&d, "B", time).updated, Some(time));
        let expected = if pct == 20 { time } else { START };
        assert_eq!(h.last_sample(&d.key).unwrap().time, expected);
    }
}

#[test]
fn case_only_can_supply_the_chart_but_cannot_refresh_a_cached_bud() {
    let mut h = History::default();
    let mut d = device(55);
    d.battery_summary = crate::BatterySummary::DischargingBuds;
    d.batteries.push(Component {
        name: "Case".into(),
        percent: 55,
        ..Default::default()
    });
    let reception = |time| {
        serde_json::from_value(serde_json::json!({
            "state":"received",
            "samples":[
                {"name":"Case","source":"radio","raw":55,"at":time},
                {"name":"Left","source":"radio","raw":55,"at":START + 1800}
            ]
        }))
        .unwrap()
    };
    let mut first: crate::windows_devices::Reception = reception(START);
    first.samples.pop();
    d.reception = Some(first);
    d.summarize_batteries();
    assert!(h.observe(&d, START, &Default::default()));
    assert_eq!(h.last_sample(&d.key).unwrap().time, START);

    d.batteries.push(Component {
        name: "Left".into(),
        percent: 55,
        ..Default::default()
    });
    d.reception = Some(reception(START + 1800));
    d.summarize_batteries();
    assert!(h.observe(&d, START + 1800, &Default::default()));
    let mut newer = reception(START + HOUR);
    newer.mark_repeats(d.reception.as_ref().unwrap());
    d.reception = Some(newer);
    assert!(h.observe(&d, START + HOUR, &Default::default()));
    assert_eq!(h.last_sample(&d.key).unwrap().time, START + 1800);
    assert_eq!(
        h.part_forecast(&d, "Case", START + HOUR).updated,
        Some(START + HOUR)
    );
}

#[test]
fn pending_replacement_keeps_ordinal_dwell_across_split_snapshot_reload() {
    let mut h = History::default();
    let mut d = device(75);
    h.record(&d, START);
    assert!(h.replace_device(&d.key, START + 1));
    let mut now = START;
    for level in ["4/4", "3/4", "2/4", "3/4", "2/4"] {
        now += 1800;
        d.level = level.into();
        h.observe(&d, now, &Default::default());
    }
    let (chart, model) = h.snapshots();
    let chart = serde_json::to_value(chart).unwrap();
    let model = serde_json::to_value(model).unwrap();
    let mut legacy = model.clone();
    legacy["series"]["cell"]
        .as_object_mut()
        .unwrap()
        .remove("awaiting_sample");
    for saved in [model, legacy] {
        let mut restored: History = serde_json::from_value(chart.clone()).unwrap();
        restored.restore_models(serde_json::from_value(saved).unwrap());
        restored.prune(now);
        assert!(restored.last_sample(&d.key).is_none());
        let result = restored.forecast(&d, now);
        assert_eq!(result.updated, Some(now));
        assert_eq!(result.trend.unwrap().dwell, [("3/4".to_owned(), 0.5, 2)]);
    }
}

#[test]
fn newer_swap_model_cannot_restore_an_older_charging_chart() {
    let mut h = History::default();
    let mut d = device(65);
    d.charging = true;
    h.record(&d, START);
    h.record(&d, START + 1800);
    let mut stale: History =
        serde_json::from_value(serde_json::to_value(h.snapshots().0).unwrap()).unwrap();
    h.replace_device(&d.key, START + 1800);
    let model = serde_json::from_value(serde_json::to_value(h.snapshots().1).unwrap()).unwrap();
    stale.restore_models(model);
    assert!(stale.last_sample(&d.key).is_none());
    let summary = stale.summary(&d, START + 1810, 1);
    assert_eq!(summary.count, 2);
    assert!(!summary.sessions[0].active);
    stale.record(&device(35), START + 1810);
    let next = stale.last_sample(&d.key).unwrap();
    assert!(next.gap);
    assert_eq!(next.percent, 35);
}

#[test]
fn late_packets_after_restart_cannot_rewind_a_model_between_chart_points() {
    let mut h = History::default();
    h.record(&device(60), START);
    h.record(&device(59), START + 120);
    let mut h: History = serde_json::from_value(serde_json::to_value(&h).unwrap()).unwrap();
    let before = serde_json::to_value(&h).unwrap();
    for d in [
        Device {
            connected: false,
            ..device(35)
        },
        Device {
            level: "1/4".into(),
            ..device(25)
        },
        device(95),
    ] {
        assert!(!h.observe(&d, START + 90, &Default::default()));
        assert_eq!(serde_json::to_value(&h).unwrap(), before);
    }
}

#[test]
fn ordinal_charge_and_second_sleep_must_persist_the_interruption() {
    let mut h = History::default();
    let mut d = device(50);
    d.level = "2/4".into();
    h.observe(&d, START, &Default::default());
    d.charging = true;
    assert!(h.observe(&d, START + 10, &Default::default()));
    assert!(!h.observe(&d, START + 15, &Default::default()));
    d.charging = false;
    for t in [30, 90] {
        d.asleep = false;
        assert!(h.observe(&d, START + t, &Default::default()));
        d.asleep = true;
        assert!(h.observe(&d, START + t + 5, &Default::default()));
        assert!(!h.observe(&d, START + t + 10, &Default::default()));
    }
}

#[test]
fn equal_percentages_across_silence_do_not_establish_overnight_sleep() {
    for sleep in [false, true] {
        let mut h = History::default();
        let study = crate::battery::Study::default();
        for block in 0..2 {
            let start = START + 12 * HOUR * block;
            let initial = 90 - 16 * block as i32;
            if block == 1 && sleep {
                let mut sleeping = device(initial);
                sleeping.asleep = true;
                h.observe(&sleeping, START + 4 * HOUR + 60, &study);
            }
            for i in 0..=8 {
                h.observe(&device(initial - 2 * i as i32), start + i * 1800, &study);
            }
        }
        let f = h.forecast(&device(58), START + 16 * HOUR);
        let t = f.trend.unwrap();
        let l = f.learning.unwrap();
        let elapsed = if sleep { 16. } else { 8. };
        assert_eq!((t.online_hours, t.elapsed_hours), (8., elapsed));
        assert_eq!((l.online_hours, l.elapsed_hours), (8., elapsed));
        assert_eq!(l.points, 32);
    }
}

#[test]
fn repeated_cable_flips_before_chart_deadline_end_each_charge() {
    let mut h = History::default();
    for (at, on, fresh) in [
        (0, false, true),
        (5, true, false),
        (10, true, true),
        (15, false, false),
    ] {
        let mut d = device(54);
        d.charging = on;
        d.reception = Some(
            serde_json::from_value(serde_json::json!({
                "state":"received","samples":[{"name":"","source":"power","raw":54,"at":START+at}]
            }))
            .unwrap(),
        );
        d.reception.as_mut().unwrap().samples[0].repeated = !fresh;
        h.observe(&d, START + at, &Default::default());
        let s = &h.series[&d.key];
        assert_eq!(s.sessions.back().is_some_and(|c| c.active), at == 10);
        assert_eq!(s.samples.len(), 1);
    }
}

#[test]
fn status_only_completion_marks_the_session_without_inventing_a_chart_point() {
    for split in [false, true] {
        for full in [false, true] {
            let mut h = History::default();
            let name = if split { "main" } else { "" };
            for (dt, pct) in [(0, 85), (600, 97), (610, 97), (650, 97)] {
                let mut d = device(pct);
                d.charging = dt < 610;
                d.full = full && !d.charging;
                if split {
                    d.batteries.push(crate::Component {
                        name: name.into(),
                        percent: pct,
                        charging: d.charging,
                        full: d.full,
                        ..Default::default()
                    });
                }
                if dt == 610 {
                    d.reception=Some(serde_json::from_value(serde_json::json!({
                        "state":"received","samples":[{"name":name,"source":"power","raw":97,"at":START+600}]
                    })).unwrap());
                    d.reception.as_mut().unwrap().samples[0].repeated = true;
                }
                h.observe(&d, START + dt, &Default::default());
                if dt >= 610 {
                    for part in ["", name] {
                        let s = &h.series[&part_id(&d.key, part)];
                        let last = s.sessions.back().unwrap();
                        assert_eq!(
                            (last.active, last.completed, last.to, last.end),
                            (false, full, 97, START + 600)
                        );
                        assert!(s.samples.iter().all(|p| p.time != START + 610));
                    }
                }
            }
        }
    }
}
