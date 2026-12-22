use super::*;

fn device(key: &str, p: i32) -> Device {
    Device {
        key: key.into(),
        percent: p,
        ..Default::default()
    }
}
fn profile_sample(t: &mut Tracker, now: i64, p: i32, mv: i32, ch: bool) -> i32 {
    let mut d = Device {
        input_id: Some((0x3554, 0xfb56)),
        millivolts: mv,
        charging: ch,
        ..device("rx", p)
    };
    t.adjust(&mut d, now);
    assert_eq!(d.charging, ch);
    d.percent
}

#[test]
fn calibration_is_an_input_and_does_not_own_a_session() {
    for pair in [(0x3554, 0xfb56), (0x391d, 0x1005), (0x3554, 0xf505)] {
        let c = calibration::lookup(Some(pair));
        for (mv, expected) in [
            (3050, 0),
            (3963, 66),
            (3995, 74),
            (4000, 75),
            (4031, 83),
            (4110, 100),
        ] {
            assert_eq!(c.estimate(mv), Some(expected));
        }
        assert_eq!(c.estimate(0), None);
    }
    let mut t = Tracker::default();
    assert_eq!(profile_sample(&mut t, 0, 75, 3995, false), 74);
    assert_eq!(profile_sample(&mut t, 60, 65, 3995, false), 74);
    assert_eq!(profile_sample(&mut t, 61, 0, 3995, false), 0);
    for now in [62, 77] {
        assert_eq!(profile_sample(&mut t, now, 65, 0, false), 0);
    }
    assert_eq!(profile_sample(&mut t, 92, 65, 0, false), 65);
}

#[test]
fn conflicting_voltage_cannot_replace_a_report_or_reinstate_a_cached_full() {
    let mut t = Tracker::default();
    t.restore("rx", 100, 1);
    // The same gauge crossed the upper end of its table without charging.
    // Re-entering the table as the voltage falls must not create a rise.
    for (i, mv) in [
        4108, 4111, 4110, 4108, 4106, 4080, 4050, 4040, 4030, 4020, 4010, 4000,
    ]
    .into_iter()
    .enumerate()
    {
        for dt in [0, 5, 35, 160] {
            assert_eq!(
                profile_sample(&mut t, 2 + i as i64 * 200 + dt, 75, mv, false),
                75,
                "{mv}"
            );
        }
    }
    assert_eq!(profile_sample(&mut t, 2405, 75, 3995, false), 75);
    assert_eq!(profile_sample(&mut t, 2410, 75, 3995, false), 74);
}

#[test]
fn discharge_guards_depend_on_evidence_not_product_ids() {
    // Synthetic 2-cell pack with a different voltage range.
    let profile = calibration::Profile {
        discharge: Some(std::array::from_fn(|i| 6000 + i as u16 * 120)),
        ..Default::default()
    };
    for (raw, mv, expected) in [
        (99, 8399, 99), // rounding alone cannot prove full
        (90, 8400, 90),
        (100, 8400, 100),
        (75, 8280, 75), // 95% conflicts even below the endpoint
        (80, 7560, 80), // 65% conflicts in the other direction
        (25, 6480, 25), // no voltage-only low alert
        (20, 6720, 20), // direct low report wins
        (53, 7320, 55), // ordinary calibration still works
    ] {
        let mut cell = Component {
            percent: raw,
            ..Default::default()
        };
        let source = Source {
            now: 1,
            mv,
            voltage_only: false,
            profile: &profile,
            low: 20,
        };
        source.process(&mut None, &mut cell, &mut Stats::default());
        assert_eq!(cell.percent, expected, "raw={raw} mv={mv}");
        assert!(!cell.inferred_full);
    }
}

#[test]
fn voltage_conflicts_are_checked_before_history_analysis_and_tray() {
    let mut m = crate::monitor::Monitor::default();
    m.settings.record = true;
    let start = chrono::Utc::now().timestamp() - 120;
    let row = Device {
        input_id: Some((0x3554, 0xfb56)),
        millivolts: 4108,
        ..device("rx", 75)
    };
    assert!(m.accept(vec![row.clone()], start).is_empty());
    for t in (5..=120).step_by(5) {
        assert!(m.receive_power(vec![row.clone()], start + t).is_empty());
    }
    assert_eq!(m.tray_meter().0, Some(75));
    assert_eq!(m.history.last_sample("rx").unwrap().percent, 75);
    let data = m.analysis("rx");
    let recent = data["batteries"][0]["recent"].as_array().unwrap();
    assert_eq!(recent.len(), 25);
    for s in recent {
        assert_eq!(s["raw"], 75);
        assert_eq!(s["candidate"], 75);
        assert_eq!(s["display"], 75);
        assert_eq!(s["calibrated"], false);
        assert_eq!(s["phase"], "idle");
    }
}

#[test]
fn wake_voltage_recovery_and_isolated_sag_do_not_change_capacity() {
    let mut t = Tracker::default();
    assert_eq!(profile_sample(&mut t, 0, 65, 3990, false), 73);
    for (time, mv) in [
        (15, 3995),
        (26, 3990),
        (97, 3995),
        (240, 4000),
        (260, 3550),
        (270, 3995),
        (280, 3988),
    ] {
        assert_eq!(profile_sample(&mut t, time, 65, mv, false), 73);
    }
    assert_eq!(profile_sample(&mut t, 290, 65, 3988, false), 72);
    assert_eq!(profile_sample(&mut t, 300, 65, 3995, false), 72);
    t.forget("rx");
    assert_eq!(profile_sample(&mut t, 330, 95, 4080, false), 95);
    assert_eq!(profile_sample(&mut t, 2200, 100, 4110, false), 100);
}

#[test]
fn charging_cannot_generate_a_fictional_time_ramp() {
    let mut t = Tracker::default();
    assert_eq!(profile_sample(&mut t, 0, 55, 3963, false), 66);
    for _ in 0..20 {
        assert_eq!(profile_sample(&mut t, 20, 80, 4244, true), 66);
    }
    for now in [30, 60, 110, 900, 1200] {
        assert_eq!(profile_sample(&mut t, now, 80, 4244, true), 80);
    }
    assert_eq!(profile_sample(&mut t, 1201, 85, 4031, false), 80);
    assert_eq!(profile_sample(&mut t, 1220, 65, 3995, false), 74);
}

#[test]
fn restore_does_not_override_a_new_session() {
    let mut t = Tracker::default();
    t.restore("rx", 65, 15);
    assert_eq!(profile_sample(&mut t, 20, 65, 3995, false), 74);
    t.restore("rx", 74, 21);
    assert_eq!(profile_sample(&mut t, 24, 90, 4244, true), 74);
    assert_eq!(profile_sample(&mut t, 32, 90, 4244, true), 90);
}

#[test]
fn invalid_or_non_numeric_readings_never_enter_voltage_conversion() {
    for mut row in [
        Device {
            input_id: Some((1, 2)),
            ..Default::default()
        },
        Device {
            input_id: Some((0x3554, 0xfb56)),
            cached_at: Some(1),
            ..Default::default()
        },
        Device {
            input_id: Some((0x3554, 0xfb56)),
            level: "Low".into(),
            ..Default::default()
        },
    ] {
        row.key = "test".into();
        row.percent = 65;
        row.millivolts = 3995;
        Tracker::default().adjust(&mut row, 10);
        assert_eq!(row.percent, 65);
    }
}

#[test]
fn phase_tables_apply_only_to_voltage_sources() {
    let p = calibration::lookup(Some((0x046d, 0x0aaa)));
    assert_eq!(p.charging(4000, 4000), Some(20));
    assert_eq!(p.charging(4275, 4275), Some(87));
    assert_eq!(p.charging(4206, 4275), Some(100));
    for (voltage_only, expected) in [(true, 20), (false, 85)] {
        let mut d = Device {
            voltage_only,
            input_id: Some((0x046d, 0x0aaa)),
            charging: true,
            millivolts: 4000,
            ..device("voltage", 85)
        };
        Tracker::default().adjust(&mut d, 0);
        assert_eq!(d.percent, expected);
    }
}

#[test]
fn unrelated_devices_learn_different_steps_and_sampling_intervals() {
    let mut t = Tracker::default();
    for i in 0..9 {
        t.adjust(&mut device("a", 95 - i * 2), i64::from(i) * 5);
        t.adjust(&mut device("b", 100 - i * 10), i64::from(i) * 60);
    }
    let data = t.study.report();
    let rows = &data["batteries"];
    for (i, step, interval) in [(0, 2, 5), (1, 10, 60)] {
        assert_eq!(rows[i]["medianDrop"], step);
        assert_eq!(rows[i]["medianSampleSec"], interval);
    }
    let mut d = device("a", 81);
    for now in [45, 50, 55] {
        d.percent = 81;
        t.adjust(&mut d, now);
        assert_eq!(d.percent, if now == 55 { 81 } else { 79 });
    }
}

#[test]
fn learn_from_input_only_and_exclude_replays_and_recovery_from_noise() {
    let mut t = Tracker::default();
    for n in 0..5 {
        for (dt, p) in [(0, 60), (5, 63), (10, 60)] {
            let mut d = device("a", p);
            t.adjust(&mut d, n * 15 + dt);
            assert_eq!(d.percent, 60);
            t.adjust(
                &mut Device {
                    replayed: true,
                    ..device("a", 90)
                },
                n * 15 + dt + 1,
            );
        }
    }
    let data = t.study.report();
    let s = &data["batteries"][0];
    assert_eq!(s["samples"], 15);
    assert_eq!(s["nonCharging"]["rawRises"], 5);
    assert_eq!(s["nonCharging"]["displayedRises"], 0);
    assert_eq!(s["medianRebound"], 3);
    assert!(s["medianDrop"].is_null());
    assert_eq!(s["medianSampleSec"], 5);
}

#[test]
fn charging_edges_wake_and_sensor_noise_are_learned_separately() {
    let mut t = Tracker::default();
    for n in 0..5 {
        for (dt, raw, mv, ch, asleep) in [
            (0, 60, 3900, false, false),
            (5, 60, 3904, false, false),
            (10, 60, 3904, false, true),
            (50, 62, 3908, false, false),
            (55, 80, 4150, true, false),
            (60, 60, 3900, false, false),
        ] {
            t.adjust(
                &mut Device {
                    millivolts: mv,
                    charging: ch,
                    asleep,
                    ..device("x", raw)
                },
                n * 65 + dt,
            );
        }
    }
    let s = &t.study.report()["batteries"][0];
    assert_eq!(s["wakeSamples"], 5);
    assert_eq!(s["medianWakeRise"], 2);
    assert_eq!(s["medianVoltageChangeMv"], 4);
    assert_eq!(s["medianPlugJump"], 18);
    assert_eq!(s["medianUnplugShift"], 20);
    assert_eq!(s["medianSampleSec"], 5);
    assert_eq!(s["plugged"], 5);
    assert_eq!(s["unplugged"], 5);
}

#[test]
fn multi_part_learning_is_independent_and_explicit_low_is_immediate() {
    let mut t = Tracker::default();
    for i in 0..8 {
        let mut d = Device {
            batteries: vec![
                Component {
                    name: "A".into(),
                    percent: 90 - i,
                    ..Default::default()
                },
                Component {
                    name: "B".into(),
                    percent: 90 - i * 5,
                    ..Default::default()
                },
            ],
            ..device("pair", 90 - i * 5)
        };
        if i % 2 == 0 {
            d.batteries.reverse();
        }
        t.adjust(&mut d, i64::from(i) * 10);
    }
    let data = t.study.report();
    assert_eq!(data["batteries"][0]["medianDrop"], 1);
    assert_eq!(data["batteries"][1]["medianDrop"], 5);
    let mut low = Device {
        input_id: Some((0x3554, 0xfb56)),
        millivolts: 3990,
        ..device("test", 32)
    };
    t.adjust_with_limit(&mut low, 120, 35);
    assert_eq!(low.percent, 32);
}

#[test]
fn long_run_follows_measured_values_and_bounds_event_storage() {
    let mut t = Tracker::default();
    for n in 0..=86400 {
        let raw = (100 - (n / 864) % 101) as i32;
        let mut d = device("continuous", raw);
        t.adjust(&mut d, n);
        assert_eq!(d.percent, raw);
    }
    let s = &t.study.report()["batteries"][0];
    assert_eq!(s["samples"], 86401);
    assert_eq!(s["recent"].as_array().unwrap().len(), 32);
    t.study.prune(32 * 86400);
    assert_eq!(t.study.report()["batteries"], serde_json::json!([]));
}
