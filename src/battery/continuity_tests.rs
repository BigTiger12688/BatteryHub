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
fn disjoint_voltage_dips_count_live_time_not_the_sleep_or_cache_gap() {
    for kind in 0..4 {
        let mut t = Tracker::default();
        for at in (0..=60).step_by(5) {
            assert_eq!(read(&mut t, at, 60, 17, 20), 85);
        }
        assert_eq!(read(&mut t, 65, 60, 14, 20), 85);
        match kind {
            0 => sleep(&mut t, 70),
            1 => t.adjust(
                &mut Device {
                    cached_at: Some(AT + 65),
                    ..packet(60, 14, 20)
                },
                AT + 70,
            ),
            2 => t.adjust(
                &mut Device {
                    connected: false,
                    ..packet(-1, 14, 20)
                },
                AT + 70,
            ),
            _ => (),
        }
        assert_eq!(read(&mut t, 365, 60, 14, 20), 85, "type {kind}");
        assert_eq!(read(&mut t, 370, 60, 17, 20), 85);
        for at in (375..=440).step_by(5) {
            read(&mut t, at, 60, 14, 20);
        }
        assert_eq!(read(&mut t, 445, 60, 14, 20), 70);
        assert_eq!(read(&mut t, 450, 5, 17, 20), 5);
    }
}

#[test]
fn startup_drop_allows_normal_poll_jitter_only_between_live_samples() {
    for gap in [61, 70, 90, 120, 121, 300, 601] {
        for kind in 0..5 {
            let mut t = Tracker::default();
            if kind == 4 {
                // An established five-second cadence makes a minute of silence significant.
                for at in (0..=60).step_by(5) {
                    assert_eq!(read(&mut t, at, 60, 17, 20), 85);
                }
            } else {
                assert_eq!(read(&mut t, 60, 60, 17, 20), 85);
            }
            assert_eq!(read(&mut t, 65, 60, 14, 20), 85);
            match kind {
                1 => sleep(&mut t, 70),
                2 => t.adjust(
                    &mut Device {
                        cached_at: Some(AT + 65),
                        ..packet(60, 14, 20)
                    },
                    AT + 70,
                ),
                3 => t.adjust(
                    &mut Device {
                        connected: false,
                        ..packet(-1, 14, 20)
                    },
                    AT + 70,
                ),
                _ => (),
            }
            let expected = if kind == 0 && gap <= 120 { 70 } else { 85 };
            assert_eq!(
                read(&mut t, 65 + gap, 60, 14, 20),
                expected,
                "gap={gap}, interruption={kind}"
            );
            assert_eq!(read(&mut t, 70 + gap, 5, 14, 20), 5);
        }
    }
}

#[test]
fn disjoint_voltage_dips_can_still_recover_across_sparse_real_wakes() {
    let mut t = Tracker::default();
    assert_eq!(read(&mut t, 0, 60, 17, 20), 85);
    for wake in 0..12 {
        let at = 5 + wake * 180;
        read(&mut t, at, 60, 14, 20);
        sleep(&mut t, at + 20);
    }
    assert_eq!(read(&mut t, 2165, 60, 14, 20), 70);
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

fn cold_device(kind: &str, identity: &str) -> Device {
    Device {
        kind: kind.into(),
        usb_id: Some((0x1111, 0x2222)),
        battery_identity: Some(format!("1111:2222:{identity}")),
        ..packet(60, 17, 20)
    }
}

fn cold_copy(t: &Tracker, d: &Device, now: i64) -> Tracker {
    let mut study: Study = serde_json::from_slice(&serde_json::to_vec(&t.study).unwrap()).unwrap();
    study.retain_scan_matches(std::slice::from_ref(d), now);
    Tracker {
        study,
        ..Default::default()
    }
}

#[test]
fn cold_scan_quiet_link_is_a_timestamped_non_live_reading_across_kinds() {
    for kind in ["mouse", "keyboard", "headset", "controller", "other"] {
        let mut t = Tracker::default();
        let mut d = cold_device(kind, "s=unit");
        t.adjust(&mut d, AT);
        let mut quiet = Device {
            connected: false,
            radio_silent: true,
            percent: -1,
            charging: true,
            full: true,
            inferred_full: true,
            low_signal: true,
            full_signal: true,
            ..d.clone()
        };
        let mut c = cold_copy(&t, &quiet, AT + 20);
        for at in [20, 450, 1799] {
            let mut row = quiet.clone();
            crate::monitor::adjust_scan(&mut c, &mut row, AT + at);
            assert!(row.asleep && row.connected && !row.live() && !row.holding());
            assert_eq!(
                (row.percent, row.cached_at, row.millivolts),
                (85, Some(AT), 0)
            );
            assert!(
                !row.full
                    && !row.charging
                    && !row.low_signal
                    && !row.inferred_full
                    && !row.full_signal
            );
            let public = row.external_reading();
            assert_eq!(public["live"], false);
            assert_eq!(public["radioSilent"], true);
            assert!(!public.to_string().contains("s=unit"));
        }
        crate::monitor::adjust_scan(&mut c, &mut quiet, AT + 1800);
        assert!(!quiet.connected && quiet.cached_at.is_none());
    }
}

#[test]
fn cold_scan_honors_explicit_sleep_and_shorter_grace_without_overriding_removal() {
    let mut t = Tracker::default();
    let mut d = cold_device("keyboard", "s=keyboard");
    t.adjust(&mut d, AT);
    let sleep = Device {
        percent: -1,
        asleep: true,
        grace_sec: 40,
        ..d
    };
    for dt in [1, 39, 40] {
        let mut row = sleep.clone();
        let mut c = cold_copy(&t, &row, AT + dt);
        crate::monitor::adjust_scan(&mut c, &mut row, AT + dt);
        assert!(!row.live() && row.asleep);
        assert_eq!(row.cached_at, (dt < 40).then_some(AT));
    }
}

#[test]
fn cold_scan_rejects_wrong_units_clock_changes_removal_and_edited_profiles() {
    for id in ["s=unit", "r=revision"] {
        let mut t = Tracker::default();
        let mut d = cold_device("other", id);
        t.adjust(&mut d, AT);
        for case in 0..7 {
            let mut q = Device {
                connected: false,
                radio_silent: true,
                percent: -1,
                ..d.clone()
            };
            let mut at = AT + 30;
            match case {
                0 => q.battery_identity = Some("1111:2222:s=different".into()),
                1 => q.usb_id = Some((1, 1)),
                2 => q.calibration = packet(60, 17, 40).calibration,
                3 => q.radio_silent = false,
                4 => at = AT - 5,
                5 => q.battery_identity = None,
                _ if id.starts_with("r=") => {}
                _ => continue,
            }
            let mut c = cold_copy(&t, &q, at);
            crate::monitor::adjust_scan(&mut c, &mut q, at);
            assert!(
                !q.connected && !q.live() && q.cached_at.is_none(),
                "case {case}"
            );
        }
    }
}

#[test]
fn cold_scan_reuses_matching_wake_evidence_without_masking_a_real_low() {
    let mut t = Tracker::default();
    let mut prev = cold_device("mouse", "s=unit");
    t.adjust(&mut prev, AT);
    let mut d = cold_device("mouse", "s=unit");
    d.millivolts = 2780;
    let mut c = cold_copy(&t, &d, AT + 90);
    crate::monitor::adjust_scan(&mut c, &mut d, AT + 90);
    assert_eq!(d.percent, 85);
    let mut low = cold_device("mouse", "s=unit");
    low.percent = 5;
    low.low_signal = true;
    crate::monitor::adjust_scan(&mut c, &mut low, AT + 95);
    assert!(low.live() && low.percent == 5);
}
