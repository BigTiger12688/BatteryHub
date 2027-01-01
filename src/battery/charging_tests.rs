use super::*;
use crate::{
    alerts::{Alert, Alerts, DEFAULT_LEVELS},
    monitor::Monitor,
};

fn sample(time: i64) -> Device {
    Device {
        key: "unlisted".into(),
        charging: time < 420,
        percent: match time {
            0..=59 => 80,
            60..=119 => 85,
            120..=179 => 90,
            180..=209 => 95,
            _ => 100,
        },
        millivolts: 4100,
        ..Default::default()
    }
}
#[test]
fn same_second_withdrawn_full_flag_cannot_survive_in_diagnostics() {
    for on in [false, true] {
        let mut t = Tracker::default();
        for full in [true, false] {
            let mut d = Device {
                charging: on,
                full,
                full_signal: true,
                ..sample(0)
            };
            t.adjust(&mut d, 100);
            assert_eq!(d.full, full);
        }
        let report = t.study.report();
        let s = &report["batteries"][0];
        assert_eq!(s["samples"], 1);
        assert_eq!(
            s["recent"][0]["phase"],
            if on { "charging" } else { "idle" }
        );
    }
}

#[test]
fn hardware_capability_supersedes_an_inferred_full_in_the_same_second() {
    let mut t = Tracker::default();
    for at in (0..=480).step_by(15) {
        let mut d = sample(at);
        t.adjust(&mut d, at);
        assert_eq!(d.inferred_full, at == 480);
    }
    let mut correction = Device {
        full_signal: true,
        ..sample(480)
    };
    t.adjust(&mut correction, 480);
    assert!(!correction.inferred_full && !correction.full);
    let data = t.study.report();
    let s = &data["batteries"][0];
    assert_eq!(s["samples"], 33);
    assert_eq!(
        s["recent"].as_array().unwrap().last().unwrap()["phase"],
        "idle"
    );
}

#[test]
fn full_sensor_capability_survives_unit_fallback_but_not_physical_replacement() {
    for swapped in [false, true] {
        let mut t = Tracker::default();
        for (at, level) in [(1, ""), (2, "High"), (3, "3/4")] {
            let mut d = Device {
                battery_identity: Some("unit:s=1".into()),
                full_signal: at == 1,
                level: level.into(),
                ..sample(0)
            };
            t.adjust(&mut d, at);
        }
        for at in (0..=510).step_by(15) {
            let mut d = sample(at);
            d.battery_identity = Some(if swapped { "unit:s=2" } else { "unit:s=1" }.into());
            t.adjust(&mut d, 100 + at);
            assert_eq!(d.inferred_full, swapped && at >= 480, "{swapped} at {at}");
        }
        assert_eq!(t.study.report()["batteries"][0]["fullSignal"], !swapped);
    }
}

#[test]
fn explicit_low_prevents_training_a_charge_plateau_as_a_usable_endpoint() {
    for low_at in [None, Some(400), Some(680)] {
        let mut t = Tracker::default();
        for at in (0..=800).step_by(20) {
            let mut d = Device {
                percent: if at >= 320 { 98 } else { 90 },
                charging: at <= 600,
                low_signal: low_at == Some(at),
                ..sample(0)
            };
            t.adjust(&mut d, 1000 + at);
        }
        let data = t.study.report();
        assert_eq!(
            data["batteries"][0]["adaptive"]["plateauCount"],
            usize::from(low_at.is_none()),
            "{low_at:?}"
        );
    }
}

#[test]
fn stable_top_needs_corroboration_and_is_never_reported_as_hardware_full() {
    let mut tracker = Tracker::default();
    let mut alerts = Alerts::default();
    for t in (0..=540).step_by(15) {
        let mut d = sample(t);
        tracker.adjust(&mut d, t);
        assert_eq!(d.inferred_full, t >= 480, "{t}");
        assert!(!crate::alerts::fully_charged(&d));
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, true, true, 0, false),
            (t == 480).then_some(Alert::LikelyFull)
        );
    }
    let mut d = sample(555);
    d.percent = 98;
    tracker.adjust(&mut d, 555);
    assert!(!d.inferred_full);
}

#[test]
fn missing_measurement_interrupts_top_confirmation_without_hiding_a_real_full() {
    let mut t = Tracker::default();
    let mut poll = |time, percent, full| {
        let mut d = Device {
            percent,
            charging: true,
            full,
            ..sample(0)
        };
        t.adjust(&mut d, time);
        d.percent
    };
    assert_eq!(poll(0, 80, false), 80);
    assert_eq!(poll(10, 100, false), 80);
    assert_eq!(poll(25, 100, false), 80);
    assert_eq!(poll(30, -1, false), -1);
    assert_eq!(poll(40, 100, false), 80);
    assert_eq!(poll(45, 100, true), 100);
}

#[test]
fn charging_status_only_interrupts_the_plateau_without_adding_a_gauge_sample() {
    let mut t = Tracker::default();
    for at in (0..=540).step_by(15) {
        if at == 375 {
            let mut d = sample(at);
            d.charging = false;
            let mut r: crate::windows_devices::Reception = serde_json::from_value(serde_json::json!({
                "state":"received", "samples":[{"name":"","source":"BLE","raw":100,"at":360,"statusAt":at}]
            })).unwrap();
            assert!(r.mark_repeats(&r.clone()));
            d.reception = Some(r);
            t.adjust(&mut d, at);
            let study = t.study.report();
            assert_eq!(study["batteries"][0]["samples"], 25);
            assert_eq!(study["batteries"][0]["lastSeen"], 360);
            continue;
        }
        let mut d = sample(at);
        t.adjust(&mut d, at);
        assert!(!d.inferred_full, "at {at}");
    }
}

#[test]
fn a_full_signal_capability_reported_without_a_new_level_still_blocks_inference() {
    let mut t = Tracker::default();
    for at in (0..=540).step_by(15) {
        let mut d = sample(at);
        if at == 375 {
            let mut r: crate::windows_devices::Reception = serde_json::from_value(serde_json::json!({
                "state":"received", "samples":[{"name":"","source":"BLE","raw":100,"at":360,"statusAt":at}]
            })).unwrap();
            assert!(r.mark_repeats(&r.clone()));
            d.reception = Some(r);
            d.full_signal = true;
        }
        t.adjust(&mut d, at);
        assert!(!d.inferred_full);
    }
    let data = t.study.report();
    assert_eq!(data["batteries"][0]["fullSignal"], true);
    assert_eq!(data["batteries"][0]["samples"], 36);
}

#[test]
fn endpoint_learning_stops_at_last_charging_frame_not_first_unplugged_frame() {
    for (end, top, count) in [(540, 300, 0), (600, 480, 0), (600, 420, 1)] {
        let mut t = Tracker::default();
        for at in (0..=end + 180).step_by(60) {
            let mut d = Device {
                charging: at <= end,
                percent: if at >= top { 97 } else { 90 },
                ..sample(0)
            };
            t.adjust(&mut d, 1000 + at);
            assert!(!d.inferred_full);
        }
        let stats = t.study.report();
        let adaptive = &stats["batteries"][0]["adaptive"];
        assert_eq!(adaptive["plateauCount"], count, "end {end}, top {top}");
        assert!(adaptive["plateau"].is_null());
    }
}

#[test]
fn incompatible_evidence_never_becomes_completion() {
    for case in 0..11 {
        let mut tracker = Tracker::default();
        for t in (0..=900).step_by(15) {
            // Last confirmed charging sample at 375. The first stopped
            // sample at 420 must not extend the observed 165s plateau.
            if case == 10 && (390..420).contains(&t) {
                continue;
            }
            let mut d = sample(t);
            match case {
                0 => d.charging = true,
                1 => d.full_signal = true,
                2 => d.voltage_only = true,
                3 => d.level = "4/4".into(),
                4 if t >= 420 => d.millivolts = 3980,
                5 if t == 390 => d.asleep = true,
                6 if (300..=435).contains(&t) => d.replayed = true,
                7 => d.percent = 100,
                8 if t == 405 => d.percent = 95,
                9 if t == 450 => d.charging = true,
                _ => {}
            }
            tracker.adjust(&mut d, t);
            assert!(!d.inferred_full, "{case}/{t}");
        }
    }
}
#[test]
fn learning_and_reset_are_isolated_and_history_survives() {
    let mut m = Monitor::default();
    m.settings.record = true;
    let start = chrono::Utc::now().timestamp() - 1200;
    for t in (0..=510).step_by(15) {
        let mut d = sample(t);
        d.batteries = vec![
            Component {
                name: "A".into(),
                percent: d.percent,
                charging: d.charging,
                ..Default::default()
            },
            Component {
                name: "B".into(),
                percent: d.percent,
                charging: d.charging,
                full_signal: true,
                ..Default::default()
            },
        ];
        m.accept(
            vec![
                d,
                Device {
                    key: "other".into(),
                    percent: 52,
                    ..Default::default()
                },
            ],
            start + t,
        );
    }
    let data = m.analysis("unlisted");
    let b = data["batteries"].as_array().unwrap();
    assert_eq!(b.len(), 2);
    assert_eq!(b[0]["recent"][31]["phase"], "likely");
    assert_eq!(b[1]["recent"][31]["phase"], "idle");
    assert!(!b[0]["fullSignal"].as_bool().unwrap());
    assert_eq!(b[0]["samples"], 35);
    m.reset_learning("unlisted");
    assert_eq!(m.analysis("unlisted")["batteries"], serde_json::json!([]));
    assert_eq!(m.analysis("other")["batteries"][0]["samples"], 35);
    assert!(m.history.last_sample("unlisted").is_some());
}
#[test]
fn old_studies_keep_samples_but_never_resume_an_unverified_charge() {
    let legacy = serde_json::json!({"k":{"":{"scale":"Percent","lastSeen":100,"samples":3,"recent":[
        {"time":100,"raw":100,"mv":4199,"candidate":100,"display":100,"charging":true,"reason":"report"}
    ]}}});
    let study: Study = serde_json::from_value(legacy).unwrap();
    let mut tracker = Tracker {
        study,
        ..Default::default()
    };
    for t in [105, 135, 165, 195] {
        let mut d = Device {
            key: "k".into(),
            percent: 100,
            ..Default::default()
        };
        tracker.adjust(&mut d, t);
        assert!(!d.inferred_full);
    }
    assert_eq!(tracker.study.report()["batteries"][0]["samples"], 7);
}

#[test]
fn plug_surge_preserves_verified_levels_and_target_without_learning_the_jump() {
    let mut tracker = Tracker::default();
    let mut alerts = Alerts::default();
    // Seed the measured five-second cadence, then replay the receiver trace
    // relative to its last unplugged reading (30% raw, 27% calibrated).
    let reading = |percent, millivolts, charging| Device {
        input_id: Some((0x3554, 0xfb56)),
        percent,
        millivolts,
        charging,
        ..sample(0)
    };
    for at in (75..100).step_by(5) {
        tracker.adjust(&mut reading(30, 3681, false), at);
    }
    for (at, raw, mv, shown) in [
        (0, 30, 3681, 27),
        (61, 85, 4036, 27),
        (66, 85, 4036, 27),
        (71, 85, 4040, 85),
        (76, 90, 4045, 90),
        (82, 90, 4049, 90),
        (145, 95, 4072, 95),
        (151, 95, 4072, 95),
    ] {
        if at == 145 {
            tracker.interrupt(&Device {
                radio_silent: true,
                ..sample(0)
            });
        }
        let mut d = reading(raw, mv, at > 0);
        tracker.adjust(&mut d, 100 + at);
        assert_eq!((d.percent, d.charging), (shown, at > 0), "at {at}s");
        assert_eq!(tracker.study.gauge(&d.key, "", 100 + at), Some(raw));
        assert!(!d.full && !d.inferred_full);
        assert_eq!(
            alerts.evaluate(&d, DEFAULT_LEVELS, false, true, 90, false),
            (at == 76).then_some(Alert::ChargeLimit)
        );
    }
    let saved = serde_json::to_value(&tracker.study).unwrap();
    let stats = &saved["unlisted"][""];
    assert_eq!(stats["plugJumps"], serde_json::json!([55]));
    assert_eq!(stats["chargeSteps"], serde_json::json!([]));
    assert_eq!(stats["stepTimes"], serde_json::json!([]));
    assert_eq!(stats["rates"]["charge"], serde_json::json!([]));
}

#[test]
fn a_charge_discontinuity_requires_new_advances_before_inferring_full() {
    // All runs reach the same sustained 100% plateau. Only intervals of
    // at least 50s for a five-point rise can establish the two advances.
    for (steps, learned, likely) in [
        ([15, 30, 45], 0, false),
        ([50, 100, 115], 2, false),
        ([15, 65, 115], 2, true),
        ([50, 100, 150], 3, true),
    ] {
        let mut tracker = Tracker::default();
        for at in (0..=480).step_by(5) {
            let mut d = sample(at);
            d.percent = if at >= 200 {
                100
            } else {
                80 + 5 * steps.partition_point(|&t| t <= at) as i32
            };
            tracker.adjust(&mut d, at);
            assert_eq!(d.inferred_full, likely && at == 480, "{steps:?} at {at}");
        }
        let saved = serde_json::to_value(&tracker.study).unwrap();
        let stats = &saved["unlisted"][""];
        assert_eq!(stats["chargeSteps"], serde_json::json!(vec![5; learned]));
        assert_eq!(stats["stepTimes"], serde_json::json!(vec![50; learned]));
    }
}

#[test]
fn legacy_charge_intervals_are_filtered_in_pairs_without_erasing_observations() {
    let legacy = serde_json::json!({"k":{
        "a":{"chargeSteps":[1,5,2,3,4,20], "stepTimes":[10,15,20,30,40,199],
            "recent":[{"time":100,"raw":90,"mv":4049,"candidate":90,
                "display":90,"charging":true,"reason":"report"}]},
        "b":{"chargeSteps":[5,5,5,5], "stepTimes":[15,15,15,15]},
        "c":{"chargeSteps":[1,2,3,4], "stepTimes":[10,20,30]}
    }});
    let study: Study = serde_json::from_value(legacy).unwrap();
    let saved = serde_json::to_value(&study).unwrap();
    assert_eq!(saved["k"]["a"]["recent"][0]["raw"], 90);
    assert_eq!(
        saved["k"]["a"]["chargeSteps"],
        serde_json::json!([1, 2, 3, 4])
    );
    assert_eq!(
        saved["k"]["a"]["stepTimes"],
        serde_json::json!([10, 20, 30, 40])
    );
    let report = study.report();
    assert_eq!(report["batteries"][0]["chargeStep"], 3);
    assert_eq!(report["batteries"][0]["stepSeconds"], 30);
    for i in [1, 2] {
        assert!(report["batteries"][i]["chargeStep"].is_null());
        assert!(report["batteries"][i]["stepSeconds"].is_null());
    }
}

#[test]
fn repeated_steps_change_the_next_jump_and_false_top_window() {
    let mut tracker = Tracker::default();
    let poll = |t: &mut Tracker, time, percent| {
        let mut d = Device {
            charging: true,
            percent,
            ..sample(0)
        };
        t.adjust(&mut d, time);
        d.percent
    };
    for n in 0..=20 {
        poll(&mut tracker, n * 10, 60 + (n / 3) as i32);
    }
    let data = tracker.study.report();
    assert_eq!(data["batteries"][0]["chargeStep"], 1);
    assert_eq!(data["batteries"][0]["stepSeconds"], 30);
    assert_eq!(poll(&mut tracker, 210, 92), 66);
    assert_eq!(poll(&mut tracker, 220, 67), 67);
    for time in (230..=300).step_by(10) {
        poll(&mut tracker, time, 100);
    }
    assert_eq!(poll(&mut tracker, 310, 91), 91);
    for time in (320..=400).step_by(10) {
        assert_eq!(poll(&mut tracker, time, 100), 91);
    }
    assert_eq!(poll(&mut tracker, 410, 100), 100);
}
