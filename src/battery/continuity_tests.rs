//! Synthetic reports use no vendor or product IDs.
use super::*;
use crate::{
    alerts::{Alert, Alerts, Severity},
    monitor::{Feed, Monitor},
};

const AT: i64 = 1_800_000_000;
fn packet(raw: i32, level: i32, step: u16) -> Device {
    Device {
        key: "hid:continuity".into(),
        percent: raw,
        millivolts: 2500 + level * i32::from(step),
        calibration: Some(
            options::Options {
                curve: Some(std::array::from_fn(|i| 2500 + i as u16 * step)),
                ..Default::default()
            }
            .into(),
        ),
        ..Default::default()
    }
}
fn read(t: &mut Tracker, at: i64, raw: i32, level: i32, unit: u16) -> i32 {
    let mut d = packet(raw, level, unit);
    t.adjust(&mut d, AT + at);
    d.percent
}
fn sleep(t: &mut Tracker, at: i64) {
    t.adjust(
        &mut Device {
            asleep: true,
            ..packet(60, 17, 20)
        },
        AT + at,
    );
}
#[test]
fn continuity_wake_sag_is_not_consumption() {
    for unit in [10, 20, 40, 100] {
        for gap in [59, 60, 61, 102, 240, 1190, 1801] {
            let mut t = Tracker::default();
            for i in 0..=12 {
                assert_eq!(read(&mut t, i * 5, 60, 17, unit), 85);
            }
            sleep(&mut t, 61);
            t.prune(AT + 60 + gap);
            assert_eq!(
                read(&mut t, 60 + gap, 60, 14, unit),
                85,
                "gap {gap}, unit {unit}"
            );
            assert_eq!(read(&mut t, 65 + gap, 60, 17, unit), 85);
            assert_eq!(read(&mut t, 70 + gap, 60, 17, unit), 85);
        }
    }
}
#[test]
fn continuity_restart_and_real_drop() {
    for gap in [65, 121, 600] {
        let mut t = Tracker::default();
        for at in [0, 5, 10] {
            read(&mut t, at, 60, 17, 20);
        }
        let mut restored = Tracker {
            study: serde_json::from_slice(&serde_json::to_vec(&t.study).unwrap()).unwrap(),
            ..Default::default()
        };
        restored.restore("hid:continuity", 85, AT + 10);
        assert_eq!(read(&mut restored, gap + 10, 60, 14, 20), 85);
        assert_eq!(read(&mut restored, gap + 15, 60, 17, 20), 85);
        sleep(&mut restored, gap + 20);
        for i in 0..=13 {
            read(&mut restored, gap + 120 + i * 5, 60, 14, 20);
        }
        assert_eq!(read(&mut restored, gap + 190, 60, 14, 20), 70);
        assert_eq!(read(&mut restored, gap + 191, 7, 17, 20), 7);
    }
}
#[test]
fn continuity_recovery_uses_live_evidence_across_short_wakes() {
    let mut t = Tracker::default();
    assert_eq!(read(&mut t, 0, 60, 14, 20), 70);
    for cycle in 0..60 {
        let at = 5 + cycle * 180;
        for dt in [0, 5, 10, 15] {
            read(&mut t, at + dt, 60, 17, 20);
        }
        sleep(&mut t, at + 75);
    }
    assert_eq!(read(&mut t, 10805, 60, 17, 20), 85);
}
#[test]
fn continuity_opposing_gauge_needs_more_than_a_short_burst() {
    let mut t = Tracker::default();
    assert_eq!(read(&mut t, 0, 65, 15, 20), 75);
    for at in (5..=60).step_by(5) {
        assert_eq!(read(&mut t, at, 60, 17, 20), 75);
    }
    assert_eq!(read(&mut t, 65, 60, 15, 20), 75);
}
#[test]
fn continuity_preferences_never_change_the_measurement() {
    for limit in [15, 20, 25, 60, 100] {
        let mut m = Monitor::default();
        m.settings.levels = [limit, 10, 5];
        m.settings.record = true;
        let d = packet(60, 17, 20);
        m.receive(Feed::of(&d.key), vec![d.clone()], AT);
        assert_eq!(m.minimum(), Some(85), "threshold={limit}");
        assert_eq!(m.history.last_sample(&d.key).unwrap().percent, 85);
    }
}
#[test]
fn continuity_hardware_low_is_independent_and_per_cell() {
    for pair in [false, true] {
        let mut d = Device {
            low_signal: true,
            ..packet(32, 18, 20)
        };
        if pair {
            d.batteries.push(Component {
                name: "A".into(),
                percent: 32,
                low_signal: true,
                ..Default::default()
            });
            d.low_signal = false;
        }
        let mut a = Alerts::default();
        let check = |a: &mut Alerts, d: &Device| a.evaluate(d, [20, 10, 5], true, true, 0, false);
        assert_eq!(check(&mut a, &d), Some(Alert::Low));
        assert_eq!(check(&mut a, &d), None);
        let mut m = Monitor::default();
        m.settings.low_alerts = true;
        let alerts = m.receive(Feed::of(&d.key), vec![d.clone()], AT);
        assert_eq!(alerts.len(), 1);
        assert!(alerts[0].0.low_signal);
        assert_eq!(m.status()["devices"][0]["low"], true);
        assert!(crate::monitor::hardware_warning(&d));
        let mut cached = d.clone();
        cached.cached_at = Some(AT);
        assert!(!crate::monitor::hardware_warning(&cached));
        assert_eq!(m.tray_meter(), (Some(32), Severity::Low));
        d.percent = 5;
        for c in &mut d.batteries {
            c.percent = 5;
        }
        assert_eq!(check(&mut a, &d), Some(Alert::Emergency));
    }
}

#[test]
fn confirmed_sag_recovers_only_after_multiple_live_reports() {
    let mut t = Tracker::default();
    for at in (0..=60).step_by(5) {
        read(&mut t, at, 70, 17, 20);
    }
    for at in (65..=90).step_by(5) {
        read(&mut t, at, 70, 14, 20);
    }
    assert_eq!(read(&mut t, 95, 70, 14, 20), 70);
    assert_eq!(read(&mut t, 100, 70, 17, 20), 70);
    for at in 101..110 {
        let mut replay = Device {
            replayed: true,
            ..packet(70, 17, 20)
        };
        t.adjust(&mut replay, AT + at);
        assert_eq!(replay.percent, 70);
    }
    assert_eq!(read(&mut t, 110, 70, 17, 20), 70);
    assert_eq!(read(&mut t, 115, 70, 17, 20), 85);
    assert!(t.study.rebased("hid:continuity", "", AT + 115));
}

#[test]
fn continuity_no_training_or_projection_during_dispute_then_resume() {
    let mut t = Tracker::default();
    let mut h = crate::history::History::default();
    for i in 0..=48 {
        let mut d = packet(60, 17 - (i % 2) as i32, 20);
        let now = AT + i * 600;
        t.adjust(&mut d, now);
        h.observe(&d, now, &t.study);
        let f = h.forecast(&d, now);
        assert!(f.hours.is_none() && f.full_hours.is_none());
        assert!(
            f.trend
                .is_none_or(|tr| tr.drops == 0 && tr.projection.is_none())
        );
    }
    // One apparently matching frame is a voltage dip, not agreement yet.
    let at = AT + 49 * 600;
    let mut first = packet(60, 12, 20);
    t.adjust(&mut first, at);
    h.observe(&first, at, &t.study);
    assert!(t.study.unresolved_curve(&first.key, ""));
    assert_ne!(first.percent, 60);
    let mut d = packet(60, 12, 20);
    let now = at + 600;
    t.adjust(&mut d, now);
    h.observe(&d, now, &t.study);
    assert_eq!(d.percent, 60);
    assert!(!t.study.unresolved_curve(&d.key, ""));
    let summary = h.summary(&d, now, 30);
    assert!(summary.count > 1 && summary.points.last().unwrap().gap);
    assert_eq!(summary.forecast.trend.unwrap().drops, 0);
}
#[test]
fn continuity_sleep_cannot_confirm_charge_and_real_low_wins() {
    let mut t = Tracker::default();
    read(&mut t, 0, 60, 17, 20);
    sleep(&mut t, 70);
    let mut d = Device {
        low_signal: true,
        ..packet(32, 19, 20)
    };
    t.adjust(&mut d, AT + 120);
    assert_eq!(d.percent, 32);
    let mut a = Alerts::default();
    assert_eq!(a.evaluate(&d, [20, 10, 5], false, true, 0, false), None);
    d.charging = true;
    assert_eq!(a.evaluate(&d, [20, 10, 5], true, true, 0, false), None);
    d.charging = false;
    d.cached_at = Some(AT);
    assert_eq!(a.evaluate(&d, [20, 10, 5], true, true, 0, false), None);
}
#[test]
fn missing_voltage_does_not_instantly_restore_a_disputed_forecast() {
    let mut t = Tracker::default();
    assert_eq!(read(&mut t, 0, 60, 17, 20), 85);
    let mut d = packet(60, 17, 20);
    d.millivolts = 0;
    t.adjust(&mut d, AT + 5);
    assert_eq!(d.percent, 85);
    assert!(t.study.unresolved_curve(&d.key, ""));
    d.percent = 60;
    t.adjust(&mut d, AT + 10);
    assert_eq!(d.percent, 60);
    assert!(!t.study.unresolved_curve(&d.key, ""));
}
#[test]
fn continuity_a_deeper_dip_requires_new_support() {
    let mut t = Tracker::default();
    read(&mut t, 0, 60, 17, 20);
    assert_eq!(read(&mut t, 100, 60, 14, 20), 85);
    assert_eq!(read(&mut t, 200, 60, 9, 20), 85);
    assert_eq!(read(&mut t, 205, 60, 17, 20), 85);
}
