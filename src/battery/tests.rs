use super::*;
use crate::monitor::{Feed, Monitor};

fn row(key: &str, percent: i32) -> Device {
    Device {
        key: key.into(),
        percent,
        ..Default::default()
    }
}

fn sample(t: &mut Tracker, now: i64, percent: i32) -> i32 {
    let mut d = row("unlisted", percent);
    t.adjust(&mut d, now);
    d.percent
}

#[test]
fn exact_small_raw_rises_recover_across_real_use_without_counting_skips() {
    for level in [43, 64, 82, 97] {
        let mut t = Tracker::default();
        assert_eq!(sample(&mut t, 0, level), level);
        for time in [60, 120, 120, 180] {
            assert_eq!(sample(&mut t, time, level + 1), level);
        }
        assert_eq!(sample(&mut t, 240, level + 1), level + 1);
        let mut t = Tracker::default();
        assert_eq!(sample(&mut t, 0, level), level);
        for time in 1..=499 {
            t.interrupt(&row("unlisted", level));
            if time % 100 == 0 {
                assert_eq!(sample(&mut t, time, level + 1), level);
            }
        }
        assert_eq!(sample(&mut t, 500, level + 1), level + 1);
        assert_eq!(sample(&mut t, 510, level), level);
    }
}

#[test]
fn early_recovery_requires_independent_direct_percentage_reports() {
    let mut t = Tracker::default();
    for i in 0..=6 {
        assert_eq!(sample(&mut t, i * 60, 73), 73);
    }
    // The last packet is within three normal polling intervals, but
    // cannot establish three minutes of agreement with a two-second burst.
    for at in [420, 421, 422, 600] {
        assert_eq!(sample(&mut t, at, 74), 73);
    }
    assert_eq!(sample(&mut t, 601, 72), 72);

    for label in [true, false] {
        let mut t = Tracker::default();
        for at in [0, 60, 120, 180, 240] {
            let raw = if at == 0 { 73 } else { 74 };
            let mut d = row("unlisted", raw);
            if label {
                d.level = format!("~{raw}%");
            } else {
                d.calibration = Some(
                    options::Options {
                        reported_level: options::GaugeKind::StatusOnly,
                        ..Default::default()
                    }
                    .into(),
                );
            }
            t.adjust(&mut d, at);
            assert_eq!(d.percent, 73);
        }
    }
}

#[test]
fn transient_dips_and_retraced_plateaus_never_train_a_gauge_step() {
    for sequence in [
        [80, 74, 80, 80],
        [80, 85, 85, 80],
        [96, 100, 100, 96],
        [96, 99, 98, 97],
    ] {
        let mut t = Tracker::default();
        for (i, raw) in sequence.into_iter().cycle().take(40).enumerate() {
            sample(&mut t, i as i64 * 30, raw);
        }
        assert_eq!(t.study.runtime_hint("unlisted", ""), (None, None));
    }
}

#[test]
fn saved_rate_is_diagnostic_only_until_new_live_steps_confirm_it() {
    let mut t = Tracker::default();
    for i in 0..=10 {
        sample(&mut t, i * 60, 85 - (i / 2) as i32);
    }
    assert_eq!(t.study.runtime_hint("unlisted", ""), (Some(120), Some(1)));
    let mut restored = Tracker {
        study: serde_json::from_slice(&serde_json::to_vec(&t.study).unwrap()).unwrap(),
        ..Default::default()
    };
    restored.restore("unlisted", 80, 600);
    assert_eq!(restored.study.report()["batteries"][0]["drainSeconds"], 120);
    assert_eq!(restored.study.runtime_hint("unlisted", ""), (None, Some(1)));
    assert_eq!(sample(&mut restored, 605, 75), 75);
}

#[test]
fn a_new_hardware_id_cannot_inherit_the_old_display_or_votes() {
    for reboot in [false, true] {
        let mut t = Tracker::default();
        for i in 0..=6 {
            let mut d = row("reused", 80 - i);
            d.input_id = Some((0xfffe, 1));
            t.adjust(&mut d, i64::from(i) * 60);
        }
        if reboot {
            t = Tracker {
                study: serde_json::from_slice(&serde_json::to_vec(&t.study).unwrap()).unwrap(),
                ..Default::default()
            };
            t.restore("reused", 74, 360);
        }
        let mut replacement = row("reused", 76);
        replacement.input_id = Some((0xfffe, 2));
        t.adjust(&mut replacement, 365);
        assert_eq!(replacement.percent, 76);
        assert!(t.study.replaced("reused", "", 365));
        assert_eq!(t.study.runtime_hint("reused", ""), (None, None));
    }
}

#[test]
fn transient_rises_never_reach_the_meter_at_any_percentage_or_poll_rate() {
    for base in 0..100 {
        for period in [1, 3, 5, 15, 60, 300] {
            for spike in [base + 1, (base + 5).min(100), 100] {
                let mut t = Tracker::default();
                assert_eq!(sample(&mut t, 0, base), base);
                assert_eq!(sample(&mut t, period, spike), base);
                assert_eq!(sample(&mut t, period * 2, spike), base);
                assert_eq!(sample(&mut t, period * 3, base), base);
                assert_eq!(
                    sample(&mut t, period * 4, (base - 1).max(0)),
                    (base - 1).max(0)
                );
            }
        }
    }
}

#[test]
fn oscillation_across_a_boundary_cannot_stall_confirmation() {
    let mut t = Tracker::default();
    assert_eq!(sample(&mut t, 0, 40), 40);
    for time in 1..=120 {
        assert_eq!(sample(&mut t, time, 44 + (time % 2) as i32), 40);
    }
    assert_eq!(sample(&mut t, 121, 45), 44);
    assert_eq!(sample(&mut t, 602, 100), 44);
    assert_eq!(sample(&mut t, 617, 100), 44);
    assert_eq!(sample(&mut t, 632, 100), 100);
}

#[test]
fn unreported_charge_reacquires_only_a_sustained_floor() {
    let mut t = Tracker::default();
    for (time, raw, expected) in [
        (0, 20, 20),
        (1, 95, 20),
        (2, 92, 20),
        (30, 96, 20),
        (31, 100, 92),
        (32, 93, 92),
        (33, 93, 92),
        (151, 93, 92),
        (152, 93, 93),
        (632, 93, 93),
        (634, 5, 5),
        (636, 0, 0),
        (638, 96, 0),
        (653, 96, 0),
        (668, 96, 96),
    ] {
        assert_eq!(sample(&mut t, time, raw), expected, "time {time}");
    }
}

#[test]
fn cached_and_repeated_packets_cannot_confirm_or_extend_a_rise() {
    let mut t = Tracker::default();
    assert_eq!(sample(&mut t, 0, 70), 70);
    for _ in 0..100 {
        assert_eq!(sample(&mut t, 5, 90), 70);
    }
    for time in 6..50 {
        let mut replay = Device {
            replayed: true,
            ..row("unlisted", 90)
        };
        t.adjust(&mut replay, time);
        assert_eq!(replay.percent, 70);
        let mut cached = Device {
            cached_at: Some(5),
            ..row("unlisted", 90)
        };
        t.adjust(&mut cached, time);
        assert_eq!(cached.percent, 90);
    }
    assert_eq!(sample(&mut t, 51, 90), 70);
    assert_eq!(sample(&mut t, 52, 90), 90);
    assert_eq!(sample(&mut t, 53, 15), 15);
    t.prune(1853);
    assert!(t.sessions.is_empty());
    assert_eq!(sample(&mut t, 1853, 90), 90);
}

#[test]
fn disjoint_rise_votes_do_not_confirm_a_stale_spike() {
    for change in [2, 6, 22] {
        for interruption in 0..5 {
            let mut t = Tracker::default();
            let reading = 78 + change;
            assert_eq!(sample(&mut t, 100, 78), 78);
            for at in [101, 102] {
                assert_eq!(sample(&mut t, at, reading), 78);
            }
            match interruption {
                0 => t.adjust(
                    &mut Device {
                        connected: false,
                        ..row("unlisted", -1)
                    },
                    103,
                ),
                1 => t.adjust(
                    &mut Device {
                        asleep: true,
                        ..row("unlisted", -1)
                    },
                    103,
                ),
                2 => t.adjust(
                    &mut Device {
                        cached_at: Some(101),
                        ..row("unlisted", reading)
                    },
                    103,
                ),
                3 => t.interrupt(&row("unlisted", 78)),
                _ => t.adjust(&mut row("unlisted", -1), 103),
            }
            let end = if change < 5 { 720 } else { 202 };
            assert_eq!(
                sample(&mut t, end, reading),
                78,
                "interruption={interruption}, change={change}"
            );
            assert_eq!(sample(&mut t, end + 1, reading), 78);
            assert_eq!(sample(&mut t, end + 2, 5), 5);
        }
    }
}

#[test]
fn short_charge_tail_requires_consistent_readings_after_unplug() {
    for gap in [1, 5, 15, 30, 60, 120, 300, 600] {
        let mut t = Tracker::default();
        for k in 1..=6 {
            t.adjust(
                &mut Device {
                    charging: true,
                    ..row("unlisted", 67)
                },
                k * gap,
            );
        }
        let start = 7 * gap;
        let until = (gap * 2).max(120);
        for age in (0..=until).step_by(gap as usize) {
            let n = if age == until { 70 } else { 69 };
            assert_eq!(
                sample(&mut t, start + age, n),
                if age == until { 69 } else { 67 },
                "gap={gap} age={age}"
            );
        }
        assert_eq!(sample(&mut t, start + until + gap, 12), 12);
    }
}

#[test]
fn charge_tail_cannot_be_inferred_from_noise_replays_or_a_broken_session() {
    for mode in 0..5 {
        let mut t = Tracker::default();
        for at in (0..=150).step_by(30) {
            t.adjust(
                &mut Device {
                    charging: true,
                    ..row("unlisted", 67)
                },
                at,
            );
        }
        for at in (180..=300).step_by(30) {
            let mut d = row(
                "unlisted",
                if mode == 0 || (mode == 4 && at == 210) {
                    68
                } else {
                    69
                },
            );
            match mode {
                1 if at == 210 => d.connected = false,
                2 if (210..300).contains(&at) => d.replayed = true,
                3 if at == 180 => t.interrupt(&d),
                _ => {}
            }
            t.adjust(&mut d, at);
            if d.connected {
                assert_eq!(d.percent, 67, "mode {mode} at {at}");
            }
        }
        assert_eq!(sample(&mut t, 301, 65), 65);
    }
}

#[test]
fn disjoint_short_burst_and_one_late_report_cannot_confirm_a_jump() {
    for gap in [90, 120, 300, 600, 1200] {
        let mut t = Tracker::default();
        for at in 0..=15 {
            assert_eq!(sample(&mut t, at, 41), 41);
        }
        for at in [16, 17, 17 + gap] {
            assert_eq!(sample(&mut t, at, 67), 41, "gap={gap}, at={at}");
        }
        assert_eq!(sample(&mut t, gap + 18, 41), 41);
    }
}

#[test]
fn recent_hold_does_not_lock_unchanged_live_readings_across_repeated_cache_gaps() {
    for period in [15, 30, 90, 300, 600] {
        let mut t = Tracker::default();
        assert_eq!(sample(&mut t, 0, 35), 35);
        for k in 1..=15 {
            t.interrupt(&row("unlisted", 35));
            let actual = sample(&mut t, k * period, 65);
            if k <= 2 {
                assert_eq!(actual, 35);
            }
            if k == 15 {
                assert_eq!(actual, 65, "gap={period}");
            }
        }
    }
}

#[test]
fn short_charge_tail_is_per_cell_and_does_not_infer_charging_or_full() {
    let mut t = Tracker::default();
    let part = |name: &str, percent, charging| Component {
        name: name.into(),
        percent,
        charging,
        ..Default::default()
    };
    for k in 0..=10 {
        let mut d = Device {
            batteries: vec![
                part("first", if k < 6 { 62 } else { 64 }, k < 6),
                part("second", if k < 6 { 41 } else { 42 }, false),
            ],
            ..row("headset", 0)
        };
        if k % 2 == 1 {
            d.batteries.reverse();
        }
        d.summarize_batteries();
        t.adjust(&mut d, k * 30);
        for b in d.batteries {
            assert_eq!(
                b.percent,
                if b.name == "second" {
                    41
                } else if k < 10 {
                    62
                } else {
                    64
                }
            );
            assert_eq!(b.charging, b.name == "first" && k < 6);
            assert!(!b.full && !b.inferred_full);
        }
    }
}

#[test]
fn voltage_is_not_a_universal_percentage_and_charge_is_never_synthesized() {
    let mut t = Tracker::default();
    for (now, raw, charging, expected) in [
        (0, 55, false, 55),
        (1, 56, false, 55),
        (2, 68, true, 68),
        (3, 68, false, 68),
        (60, 69, false, 68),
        (600, 69, false, 68),
        (1000, 69, false, 68),
        (1010, 5, false, 5),
        (1012, 6, true, 6),
    ] {
        let mut d = Device {
            input_id: Some((0xfffe, 0x0001)),
            millivolts: 3995,
            charging,
            ..row("other", raw)
        };
        t.adjust(&mut d, now);
        assert_eq!(
            (d.percent, d.charging, d.millivolts),
            (expected, charging, 3995)
        );
    }
}

#[test]
fn parts_select_again_after_reordering_removal_and_charging() {
    let mut t = Tracker::default();
    let part = |name: &str, percent, charging| Component {
        name: name.into(),
        percent,
        charging,
        ..Default::default()
    };
    let mut read = |now, parts| {
        let mut d = Device {
            batteries: parts,
            ..row("set", 0)
        };
        d.summarize_batteries();
        t.adjust(&mut d, now);
        d
    };
    let d = read(0, vec![part("A", 40, false), part("B", 80, false)]);
    assert_eq!(d.percent, 40);
    let d = read(5, vec![part("B", 88, true), part("A", 41, false)]);
    assert_eq!((d.percent, d.charging), (40, false));
    assert_eq!(d.batteries[0].percent, 88);
    let d = read(
        10,
        vec![
            part("B", 89, false),
            Component {
                online: false,
                ..part("A", -1, false)
            },
        ],
    );
    assert_eq!((d.percent, d.charging), (88, false));
    let d = read(15, vec![part("A", 66, false), part("B", 87, false)]);
    assert_eq!(d.percent, 66);
}

#[test]
fn case_does_not_override_buds_and_detail_stays_in_sync() {
    for policy in [BatterySummary::Buds, BatterySummary::DischargingBuds] {
        let mut t = Tracker::default();
        for (time, left) in [(0, 73), (60, 74)] {
            let mut d = Device {
                battery_summary: policy,
                batteries: [("Left", left), ("Right", 90), ("Case", 10)]
                    .map(|(name, percent)| Component {
                        name: name.into(),
                        percent,
                        ..Default::default()
                    })
                    .to_vec(),
                ..row("buds", left)
            };
            t.adjust(&mut d, time);
            assert_eq!(d.percent, 73);
            assert!(d.detail.contains("73%") && !d.detail.contains("74%"));
            assert_eq!(d.batteries[2].percent, 10);
        }
    }
}

#[test]
fn never_mix_bars_states_and_estimates() {
    let mut t = Tracker::default();
    for (now, raw, text, pct, expected) in [
        (0, 25, "1/4", 25, "1/4"),
        (1, 50, "2/4", 25, "1/4"),
        (3, 50, "2/4", 25, "1/4"),
        (31, 75, "3/4", 50, "2/4"),
        (32, 80, "4/5", 80, "4/5"),
        (33, 15, "Low", 15, "Low"),
        (34, 50, "Normal", 15, "Low"),
        (35, 5, "Critical", 5, "Critical"),
        (36, 72, "~72%", 72, "~72%"),
        (37, 74, "~74%", 72, "~72%"),
        (38, 95, "", 95, ""),
    ] {
        let mut d = Device {
            level: text.into(),
            ..row("mixed", raw)
        };
        t.adjust(&mut d, now);
        assert_eq!((d.percent, d.level.as_str()), (pct, expected));
    }
}

#[test]
fn charging_spike_and_flag_flicker_do_not_complete_a_session() {
    for key in ["hid:unknown", "bt:unknown", "custom:unknown"] {
        let mut m = Monitor::default();
        m.settings.record = true;
        m.settings.full = true;
        let start = chrono::Utc::now().timestamp() - 400;
        let feed = Feed::of(key);
        // Replay the observed transition, then a sustained 100% and an
        // independent completion signal. No product ID or curve is required.
        for (sec, raw, mv, charging, shown) in [
            (0, 75, 4249, true, 75),
            (96, 75, 4244, true, 75),
            (100, 100, 4222, true, 75),
            (112, 100, 4181, false, 75),
            (120, 100, 4181, true, 75),
            (121, 95, 4240, true, 95),
            (148, 95, 4244, true, 95),
            (154, 100, 4194, true, 95),
            (169, 100, 4190, true, 95),
            (184, 100, 4185, true, 100),
        ] {
            let mut d = row(key, raw);
            d.charging = charging;
            d.millivolts = mv;
            if key.starts_with("custom:") {
                d.batteries.push(Component {
                    name: "Pack".into(),
                    percent: raw,
                    charging,
                    ..Default::default()
                });
            }
            let now = start + sec;
            let alerts = m.receive(feed, vec![d], now);
            assert!(alerts.is_empty(), "{key} at {sec}: {alerts:?}");
            let reading = &m.devices[0];
            assert_eq!(
                (reading.percent, reading.charging),
                (shown, charging),
                "{key} at {sec}"
            );
            assert!(!crate::alerts::fully_charged(reading));
            let summary = m.history.summary(reading, now, 1);
            assert_ne!(summary.minutes_to_full, Some(0));
            assert!(summary.sessions.iter().all(|s| !s.completed));
        }
        let mut done = row(key, 100);
        if key.starts_with("custom:") {
            done.batteries.push(Component {
                name: "Pack".into(),
                percent: 100,
                status: "full".into(),
                full: true,
                ..Default::default()
            });
        } else {
            done.full = true;
        }
        let alerts = m.receive(feed, vec![done.clone()], start + 200);
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].1, crate::alerts::Alert::Full);
        assert!(m.history.summary(&done, start + 200, 1).sessions[0].completed);
        assert!(m.receive(feed, vec![done], start + 205).is_empty());
    }
}

#[test]
fn monitor_uses_one_result_for_tray_history_and_alerts() {
    for key in [
        "bt:unknown",
        "hid:unknown",
        "custom:unknown",
        "lark:a2:test",
    ] {
        let mut m = Monitor::default();
        let feed = Feed::of(key);
        let start = chrono::Utc::now().timestamp() - 200;
        m.settings.record = true;
        m.receive(feed, vec![row(key, 73)], start);
        let notices = m.receive(feed, vec![row(key, 74), row(key, 6)], start + 60);
        assert!(notices.is_empty());
        assert_eq!(m.devices[0].percent, 73);
        assert_eq!(m.tray_reading().0, Some(73));
        assert_eq!(m.history.last_sample(key).unwrap().percent, 73);
        let alerts = m.receive(feed, vec![row(key, 4)], start + 70);
        assert_eq!(alerts.len(), 1);
        assert_eq!(m.minimum(), Some(4));
        let notices = m.receive(
            feed,
            vec![Device {
                charging: true,
                ..row(key, 50)
            }],
            start + 130,
        );
        assert!(notices.is_empty());
        assert_eq!(m.minimum(), Some(50));
        assert_eq!(m.history.last_sample(key).unwrap().percent, 50);
    }
}

#[test]
fn mixed_components_do_not_publish_invalid_bytes_or_label_weights_as_percentages() {
    for policy in [
        crate::BatterySummary::Buds,
        crate::BatterySummary::DischargingBuds,
        crate::BatterySummary::Pair,
    ] {
        for invalid in [-200, -1, 101, 255] {
            let mut d = row("multi", invalid);
            d.battery_summary = policy;
            d.batteries = vec![
                crate::Component {
                    name: "Left".into(),
                    percent: invalid,
                    low_signal: true,
                    ..Default::default()
                },
                crate::Component {
                    name: "Right".into(),
                    percent: 50,
                    level: "2/4".into(),
                    ..Default::default()
                },
            ];
            let public = d.external_reading();
            assert_eq!(public["percent"].is_null(), invalid != -1);
            assert_eq!(public["batteries"][0]["percent"].is_null(), invalid != -1);
            assert!(!d.batteries[0].reporting());
            d.summarize_batteries();
            assert_eq!(d.percent, 50);
            assert!(d.detail.contains("2/4") && !d.detail.contains('%'));
            assert!(!crate::monitor::hardware_warning(&d));
        }
    }
}

#[test]
fn clearing_all_sessions_resets_pending_evidence_like_single_reset() {
    let mut t = Tracker::default();
    for key in ["one", "two"] {
        for (i, pct) in [62, 64].into_iter().enumerate() {
            t.adjust(&mut row(key, pct), 100 + i as i64);
        }
    }
    t.reset_sessions(Some("one"));
    assert!(
        t.sessions["one"].parts[""]
            .as_ref()
            .unwrap()
            .previous
            .is_none()
    );
    assert!(
        t.sessions["two"].parts[""]
            .as_ref()
            .unwrap()
            .previous
            .is_some()
    );
    t.reset_sessions(None);
    for k in ["one", "two"] {
        let r = t.sessions[k].parts[""].as_ref().unwrap();
        assert!(r.previous.is_none() && r.accepted.is_none() && !r.saw_charging);
        assert_eq!(r.value.percent, 62);
    }
}
