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
