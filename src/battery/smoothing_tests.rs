use super::*;

fn tick(t: &mut Tracker, time: i64, raw: i32, mv: i32, charging: bool) -> Device {
    let mut d = Device {
        key: "unit".into(),
        percent: raw,
        millivolts: mv,
        charging,
        input_id: Some((0x3554, 0xfb56)),
        ..Default::default()
    };
    t.adjust(&mut d, time);
    assert_eq!(d.charging, charging);
    d
}

#[test]
fn faq_replays_constant_charging_and_brief_voltage_recovery() {
    // Both examples in docs/faq*.md use fresh samples five seconds apart.
    let mut charging = Tracker::default();
    for at in (0..=240).step_by(5) {
        let d = tick(&mut charging, at, 95, 0, true);
        assert_eq!(d.percent, 95, "at {at}s");
        assert!(!d.inferred_full);
    }

    let mut idle = Tracker::default();
    for (at, mv, estimate) in [(0, 3960, 65), (5, 3980, 70), (10, 3960, 65)] {
        assert_eq!(tick(&mut idle, at, 65, mv, false).percent, 65);
        let report = idle.study.report();
        let samples = report["batteries"][0]["recent"].as_array().unwrap();
        assert_eq!(samples.last().unwrap()["candidate"], estimate);
    }
}

#[test]
fn boundary_noise_and_source_loss_require_independent_evidence() {
    let mut t = Tracker::default();
    for (at, mv, shown) in [
        (0, 4108, 100),
        (5, 4112, 100),
        (10, 4112, 100),
        (15, 4108, 100),
        (20, 0, 100),
        (20, 0, 100),
        (25, 4108, 100),
        (30, 4260, 100),
        (35, 4260, 75),
    ] {
        let d = tick(&mut t, at, 75, mv, false);
        assert_eq!(d.percent, shown, "{at}");
        assert!(!d.inferred_full);
    }
    assert_eq!(
        tick(&mut Tracker::default(), 0, 75, 4112, false).percent,
        75
    );
    assert_eq!(tick(&mut t, 40, 5, 4112, false).percent, 5);
    assert_eq!(t.study.report()["batteries"][0]["sourceHolds"], 2);
}

#[test]
fn brief_drops_cannot_poison_the_next_reading_or_train_the_step() {
    for key in ["bt:unit", "custom:unit", "hid:unit"] {
        let mut t = Tracker::default();
        for (time, raw, expected) in [
            (0, 75, 75),
            (5, 55, 75),
            (5, 55, 75),
            (10, 75, 75),
            (15, 55, 75),
            (20, 37, 75),
            (25, 37, 37),
            (30, 22, 37),
            (31, 8, 8),
            (32, 0, 0),
        ] {
            let mut d = Device {
                key: key.into(),
                percent: raw,
                ..Default::default()
            };
            t.adjust(&mut d, time);
            assert_eq!(d.percent, expected, "{key}/{time}");
        }
        let data = t.study.report();
        assert_eq!(data["batteries"][0]["rejectedDrops"], 1);
        assert!(data["batteries"][0]["medianDrop"].is_null());
    }
}

#[test]
fn calibrated_rebound_requires_new_evidence_but_raw_rises_can_recover() {
    let mut t = Tracker::default();
    assert_eq!(tick(&mut t, 0, 75, 4096, false).percent, 98);
    for at in (5..=1240).step_by(5) {
        assert_eq!(tick(&mut t, at, 75, 4108, false).percent, 98);
    }
    for at in [1245, 1250, 1255] {
        tick(&mut t, at, 80, 4108, false);
    }
    assert_eq!(tick(&mut t, 1260, 80, 4108, false).percent, 100);
}

#[test]
fn cable_edges_change_flags_immediately_and_never_invent_a_ramp() {
    let mut t = Tracker::default();
    for at in (0..=30).step_by(5) {
        tick(&mut t, at, 55, 3963, false);
    }
    for (at, raw, mv, charging, expected) in [
        (35, 80, 4244, true, 66),
        (40, 80, 4244, true, 66),
        (45, 80, 4244, true, 80),
        (50, 66, 3963, false, 80),
        (55, 66, 3963, false, 66),
        (60, 80, 4244, true, 66),
        (65, 80, 4244, true, 66),
        (70, 80, 4244, true, 80),
        (75, 9, 0, false, 9),
    ] {
        assert_eq!(
            tick(&mut t, at, raw, mv, charging).percent,
            expected,
            "{at}"
        );
    }
}

#[test]
fn rate_windows_exclude_gaps_voltage_only_and_unconfirmed_steps() {
    let mut t = Tracker::default();
    for n in 0..=45 {
        for (key, ch, voltage) in [
            ("charging", true, false),
            ("draining", false, false),
            ("voltage", false, true),
            ("gap", false, false),
        ] {
            let mut d = Device {
                key: key.into(),
                percent: if ch { 40 + n / 6 } else { 90 - n / 9 },
                charging: ch,
                voltage_only: voltage,
                asleep: key == "gap" && n % 4 == 0,
                ..Default::default()
            };
            t.adjust(&mut d, i64::from(n) * 10);
        }
    }
    let data = t.study.report();
    let row = |k: &str| {
        data["batteries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["device"] == k)
            .unwrap()
    };
    assert_eq!(row("charging")["chargeSeconds"], 60);
    assert_eq!(row("draining")["drainSeconds"], 90);
    for key in ["gap", "voltage", "charging"] {
        assert!(row(key)["drainSeconds"].is_null());
    }
    let study: Study = serde_json::from_value(serde_json::to_value(&t.study).unwrap()).unwrap();
    assert_eq!(study.report(), data);
    t.reset_sessions(Some("draining"));
    assert!(
        t.study.select(Some("draining"))["batteries"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn multi_battery_dips_do_not_mask_other_cells_or_critical_reports() {
    let mut t = Tracker::default();
    for (at, a, b, shown) in [
        (0, 80, 65, 65),
        (5, 40, 64, 64),
        (10, 80, 63, 63),
        (15, 5, 62, 5),
    ] {
        let mut d = Device {
            key: "custom:kit".into(),
            percent: a.min(b),
            batteries: [("A", a), ("B", b)]
                .map(|(name, percent)| Component {
                    name: name.into(),
                    percent,
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        };
        t.adjust(&mut d, at);
        assert_eq!(d.percent, shown);
    }
}

#[test]
fn voltage_recovery_does_not_freeze_a_gauge_and_replays_are_not_votes() {
    let mut t = Tracker::default();
    assert_eq!(tick(&mut t, 0, 75, 4096, false).percent, 98);
    for time in (5..=1800).step_by(5) {
        assert_eq!(tick(&mut t, time, 75, 4108, false).percent, 98);
    }
    assert_eq!(tick(&mut t, 1805, 75, 4108, false).percent, 100);
    assert_eq!(tick(&mut t, 1810, 75, 0, false).percent, 100);
    for time in 1811..1821 {
        let mut replay = Device {
            key: "unit".into(),
            input_id: Some((0x3554, 0xfb56)),
            percent: 75,
            replayed: true,
            ..Default::default()
        };
        t.adjust(&mut replay, time);
        assert_eq!(replay.percent, 100);
    }
    assert_eq!(tick(&mut t, 1821, 75, 4108, false).percent, 100);
}

#[test]
fn discharge_rate_changes_confirmation_without_hiding_a_sustained_drop() {
    let mut t = Tracker::default();
    for i in 0..=42 {
        tick(&mut t, i * 10, 90 - (i / 10) as i32, 0, false);
    }
    assert_eq!(t.study.report()["batteries"][0]["drainSeconds"], 100);
    assert_eq!(tick(&mut t, 430, 81, 0, false).percent, 86);
    assert_eq!(tick(&mut t, 440, 81, 0, false).percent, 81);
    assert_eq!(tick(&mut Tracker::default(), 0, 81, 0, false).percent, 81);
}

#[test]
fn alternate_curve_scales_and_missing_voltage_do_not_create_full_charge() {
    for mv_step in [10u16, 30, 120, 200] {
        let max = 3000 + 20 * mv_step;
        let profile = calibration::Profile {
            discharge: Some(std::array::from_fn(|i| 3000 + i as u16 * mv_step)),
            ..Default::default()
        };
        let mut r = None;
        let mut stats = Stats::default();
        for (i, mv) in [max - 1, max + mv_step / 10, max - 1, 0, max - 1]
            .into_iter()
            .enumerate()
        {
            let mut cell = Component {
                percent: 75,
                ..Default::default()
            };
            Source {
                now: i as i64 * 5,
                mv: mv.into(),
                profile: &profile,
                voltage_only: false,
                low: 20,
            }
            .process(&mut r, &mut cell, &mut stats);
            assert_eq!(cell.percent, 100);
            assert!(!cell.inferred_full);
            assert!(!cell.full);
        }
    }
}

#[test]
fn several_voltage_sags_do_not_count_as_independent_gauge_drops() {
    for unit in [12, 30, 100] {
        let profile = calibration::Profile {
            discharge: Some(std::array::from_fn(|i| 2500 + i as u16 * unit)),
            ..Default::default()
        };
        let mut stats = Stats::default();
        let mut state = None;
        let mut sample = |time, level, raw| {
            let mut c = Component {
                percent: raw,
                ..Default::default()
            };
            Source {
                now: time,
                mv: 2500 + level * i32::from(unit),
                profile: &profile,
                voltage_only: false,
                low: 20,
            }
            .process(&mut state, &mut c, &mut stats);
            c.percent
        };
        assert_eq!(sample(0, 18, 70), 90);
        for time in [5, 10, 15, 20] {
            assert_eq!(sample(time, 15, 70), 90);
        }
        assert_eq!(sample(25, 18, 70), 90);
        for time in [30, 35, 40, 45] {
            assert_eq!(sample(time, 15, 70), 90);
        }
        assert_eq!(sample(50, 15, 70), 75);
        assert_eq!(sample(51, 15, 8), 8);
    }
}

#[test]
fn restarting_with_confirmed_evidence_still_verifies_a_jump() {
    let mut live = Tracker::default();
    assert_eq!(tick(&mut live, 100, 70, 4004, false).percent, 76);
    assert_eq!(tick(&mut live, 105, 70, 4008, false).percent, 76);
    let restore = |at| {
        let mut t = Tracker {
            study: serde_json::from_value(serde_json::to_value(&live.study).unwrap()).unwrap(),
            ..Default::default()
        };
        t.restore("unit", 76, at);
        t
    };
    let mut t = restore(105);
    assert_eq!(tick(&mut t, 140, 70, 4067, false).percent, 76);
    assert_eq!(tick(&mut t, 145, 70, 4004, false).percent, 76);
    assert_eq!(tick(&mut t, 150, 7, 4004, false).percent, 7);
    assert_eq!(tick(&mut restore(100), 300, 70, 4067, false).percent, 92);
    assert_eq!(tick(&mut restore(300), 301, 70, 4067, false).percent, 92);
    // Even when every recent packet is a held voltage recovery, restarting
    // cannot turn that evidence into confirmation.
    for at in (110..=310).step_by(5) {
        assert_eq!(tick(&mut live, at, 70, 4067, false).percent, 76);
    }
    let mut restarted = Tracker {
        study: live.study,
        ..Default::default()
    };
    restarted.restore("unit", 76, 310);
    assert_eq!(tick(&mut restarted, 340, 70, 4067, false).percent, 76);
    for at in (345..=940).step_by(5) {
        tick(&mut restarted, at, 70, 4067, false);
    }
    assert_eq!(tick(&mut restarted, 945, 70, 4067, false).percent, 92);
}

#[test]
fn personal_decoders_do_not_inherit_a_receiver_curve() {
    for id in [(0x3554, 0xfb56), (0x391d, 0x1005)] {
        let mut d = Device {
            key: "custom:123abc".into(),
            input_id: Some(id),
            percent: 70,
            millivolts: 4067,
            ..Default::default()
        };
        Tracker::default().adjust(&mut d, 1);
        assert_eq!(d.percent, 70);
    }
}

#[test]
fn diagnostic_window_keeps_changes_and_still_shows_live_packets() {
    let mut t = Tracker::default();
    for i in 0..100 {
        tick(&mut t, 5 * i, if i < 10 { 80 } else { 75 }, 0, false);
    }
    let v = t.study.report();
    let samples = v["batteries"][0]["recent"].as_array().unwrap();
    assert_eq!(samples.len(), 32);
    assert!(
        samples
            .windows(2)
            .any(|s| s[0]["raw"] == 80 && s[1]["raw"] == 75)
    );
    assert_eq!(samples[31]["time"], 495);
    assert!(
        samples[24..]
            .windows(2)
            .all(|s| s[1]["time"].as_i64().unwrap() - s[0]["time"].as_i64().unwrap() == 5)
    );
}
