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
fn reconnecting_inside_one_second_replaces_the_previous_observation_once() {
    for part in [false, true] {
        let mut t = Tracker::default();
        for p in [72, -1, 4] {
            let mut d = device("x", p);
            if part {
                d.batteries.push(Component {
                    name: "slot".into(),
                    percent: p,
                    ..Default::default()
                });
            }
            t.adjust(&mut d, 100);
        }
        let data = t.study.report();
        let s = &data["batteries"][0];
        assert_eq!(s["samples"], 1);
        assert_eq!(s["recent"].as_array().unwrap().len(), 1);
        assert_eq!(s["recent"][0]["raw"], 4);
        assert_eq!(t.study.replay_inputs("x", 100)[0]["reported"], 4);
    }
}

#[test]
fn voltage_only_steps_cannot_supply_a_raw_gauge_resolution_or_interval_model() {
    let mut t = Tracker::default();
    for i in 0..=15 {
        let mut d = Device {
            voltage_only: true,
            ..device("v", 89 - i / 2)
        };
        t.adjust(&mut d, 100 + i64::from(i) * 30);
    }
    assert_eq!(t.study.runtime_hint("v", ""), (None, None));
    let data = t.study.report();
    let s = &data["batteries"][0];
    assert_eq!(s["gauge"], "voltageOnly");
    assert!(s["adaptive"]["bands"].as_array().unwrap().is_empty());
    assert!(s["adaptive"]["observed"].is_null());
}

#[test]
fn reported_and_voltage_gauges_do_not_share_a_display_floor_or_rate_model() {
    for voltage in [false, true] {
        let mut t = Tracker::default();
        for i in 0..=12 {
            let mut d = Device {
                voltage_only: voltage,
                ..device("swap", 60 - i / 2)
            };
            t.adjust(&mut d, 100 + i64::from(i) * 30);
        }
        let mut next = Device {
            voltage_only: !voltage,
            ..device("swap", 87)
        };
        t.adjust(&mut next, 475);
        assert_eq!(next.percent, 87);
        assert_eq!(t.study.runtime_hint("swap", ""), (None, None));
        assert_eq!(t.study.gauge("swap", "", 475), voltage.then_some(87));
    }
}

#[test]
fn sensor_estimates_never_become_a_verified_gauge_on_a_cold_scan() {
    for voltage in [false, true] {
        let mut t = Tracker::default();
        let mut d = Device {
            usb_id: Some((0xab12, 0x1234)),
            battery_identity: Some("rx:s=test".into()),
            voltage_only: voltage,
            ..device("x", 52)
        };
        t.adjust(&mut d, 100);
        d.voltage_only = false;
        assert_eq!(
            t.study.last_verified(&d, 101),
            (!voltage).then_some((52, 100))
        );
        assert_eq!(
            t.study.accepted_before_restart("x", 52, 100).is_some(),
            !voltage
        );
    }
}

#[test]
fn non_percentage_gauges_record_cable_edges_without_percentage_jumps() {
    for (low, high) in [("1/4", "3/4"), ("Low", "High"), ("~25%", "~75%")] {
        let mut t = Tracker::default();
        for n in 0..10 {
            let mut d = Device {
                level: if n % 2 == 0 { low } else { high }.into(),
                charging: n % 2 == 1,
                ..device("x", if n % 2 == 0 { 25 } else { 75 })
            };
            t.adjust(&mut d, 100 + n * 30);
        }
        let data = t.study.report();
        let s = &data["batteries"][0];
        assert_eq!(s["plugged"], 5);
        assert!(s["medianPlugJump"].is_null() && s["medianUnplugShift"].is_null());
    }
}

#[test]
fn same_second_low_correction_updates_what_the_device_actually_reported() {
    let mut t = Tracker::default();
    let mut d = device("x", 65);
    t.adjust(&mut d, 100);
    d.low_signal = true;
    d.percent = 3;
    t.adjust(&mut d, 100);
    let data = t.study.report();
    let s = &data["batteries"][0];
    assert_eq!(s["samples"], 1);
    assert_eq!(s["adaptive"]["hardwareLow"], true);
    assert_eq!(s["adaptive"]["observed"], serde_json::json!([3, 3]));
    assert_eq!(s["recent"][0]["hardwareLow"], true);
    assert_eq!(s["recent"][0]["raw"], 3);
}

#[test]
fn same_second_retracted_dips_cannot_train_a_step_size() {
    let mut t = Tracker::default();
    for i in 0..=10 {
        let at = 100 + i * 30;
        if i != 0 {
            t.adjust(&mut device("x", 78), at);
        }
        t.adjust(&mut device("x", 80), at);
    }
    let data = t.study.report();
    let s = &data["batteries"][0];
    assert_eq!(s["samples"], 11);
    assert!(s["medianDrop"].is_null());
    assert_eq!(s["adaptive"]["observed"], serde_json::json!([80, 80]));
}

#[test]
fn same_second_revisions_account_for_the_final_hold_once() {
    for (first, last, held) in [(92, 77, 0), (78, 94, 1)] {
        let mut t = Tracker::default();
        t.adjust(&mut device("x", 78), 100);
        for p in [first, last, last] {
            t.adjust(&mut device("x", p), 110);
        }
        let data = t.study.report();
        let s = &data["batteries"][0];
        assert_eq!(s["samples"], 2);
        assert_eq!(s["recent"][1]["raw"], last);
        assert_eq!(s["held"], held, "{first} to {last}");
    }
}

#[test]
fn status_only_flags_record_observed_sensor_capabilities_without_retiming_a_sample() {
    let mut t = Tracker::default();
    t.adjust(&mut device("x", 50), 100);
    for (i, (charging, full, low)) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ]
    .into_iter()
    .enumerate()
    {
        let mut d = Device {
            charging,
            full,
            full_signal: true,
            low_signal: low,
            ..device("x", 50)
        };
        let mut r: crate::windows_devices::Reception = serde_json::from_value(serde_json::json!({
            "state":"received",
            "samples":[{"name":"","source":"BLE","raw":50,"at":100,"statusAt":110+i}]
        }))
        .unwrap();
        assert!(r.mark_repeats(&r.clone()));
        d.reception = Some(r);
        t.adjust(&mut d, 110 + i as i64);
    }
    let data = t.study.report();
    let s = &data["batteries"][0];
    assert_eq!(s["lastSeen"], 100);
    assert_eq!(s["samples"], 1);
    for field in ["charging", "hardwareFull", "hardwareLow"] {
        assert_eq!(s["adaptive"][field], true, "{field}");
    }
}

#[test]
fn held_charge_and_discharge_votes_do_not_cross_a_physical_slot_replacement() {
    for charging in [false, true] {
        let rise = if charging { 100 } else { 90 };
        let mut t = Tracker::default();
        for (at, id, raw, want) in [
            (100, 1, 55, 55),
            (110, 1, rise, 55),
            (125, 1, rise, 55),
            (140, 2, 85, 85),
            (140, 2, 2, 2),
        ] {
            let mut d = Device {
                charging,
                battery_identity: Some(format!("slot:s={id}")),
                ..device("slot", raw)
            };
            t.adjust(&mut d, at);
            assert_eq!(d.percent, want);
        }
        let data = t.study.report();
        let s = &data["batteries"][0];
        assert_eq!(s["samples"], 1);
        assert_eq!(s["recent"][0]["display"], 2);
        assert_eq!(s["baselineChangedAt"], 140);
    }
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
fn a_calibrated_maximum_is_not_a_charge_completion_signal() {
    // An observed coarse report stayed at 75 even near the top of the
    // discharge curve. Keep the raw gauge for diagnostics, not as a veto.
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
        assert!(!crate::alerts::fully_charged(&m.devices[0]));
        assert!(!m.devices[0].inferred_full);
    }
    assert_eq!(m.tray_meter().0, Some(100));
    assert_eq!(m.history.last_sample("rx").unwrap().percent, 100);
    let data = m.analysis("rx");
    let recent = data["batteries"][0]["recent"].as_array().unwrap();
    assert_eq!(recent.len(), 25);
    for s in recent {
        assert_eq!(s["raw"], 75);
        assert_eq!(s["candidate"], 100);
        assert_eq!(s["display"], 100);
        assert_eq!(s["calibrated"], true);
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
fn same_second_gauge_correction_replaces_diagnostics_without_double_training() {
    let mut t = Tracker::default();
    for value in [77, 77, 3, 3] {
        let mut d = device("a", value);
        t.adjust(&mut d, 100);
        assert_eq!(d.percent, value);
    }
    let saved = t.study.report();
    let stats = &saved["batteries"][0];
    assert_eq!(stats["samples"], 1);
    assert_eq!(stats["recent"].as_array().unwrap().len(), 1);
    assert_eq!(stats["recent"][0]["raw"], 3);
    assert_eq!(stats["recent"][0]["display"], 3);
    assert_eq!(t.study.gauge("a", "", 100), Some(3));
    assert_eq!(t.study.replay_inputs("a", 100)[0]["reported"], 3);
    assert!(stats["medianDrop"].is_null());
}

#[test]
fn coarse_and_estimated_levels_do_not_expose_sorting_weights_as_gauge_samples() {
    for label in ["2/4", "Normal", "~50%"] {
        let mut t = Tracker::default();
        let mut d = Device {
            level: label.into(),
            ..device("a", 50)
        };
        t.adjust(&mut d, 100);
        assert_eq!(t.study.gauge("a", "", 100), None);
        assert!(t.study.replay_inputs("a", 100)[0]["reported"].is_null());
    }
}

#[test]
fn declared_bars_and_status_codes_never_train_percentage_rates_or_completion() {
    for kind in [options::GaugeKind::Bars, options::GaugeKind::StatusOnly] {
        let mut t = Tracker::default();
        for i in 0..=36 {
            let mut d = Device {
                percent: (90 + i / 2).min(100),
                charging: i < 32,
                calibration: Some(
                    options::Options {
                        reported_level: kind,
                        ..Default::default()
                    }
                    .into(),
                ),
                ..device("a", 0)
            };
            t.adjust(&mut d, 100 + i64::from(i) * 15);
            assert!(!d.inferred_full, "{kind:?} at {i}");
        }
        let data = t.study.report();
        let stats = &data["batteries"][0];
        assert!(stats["chargeSeconds"].is_null() && stats["chargeStep"].is_null());
        assert_eq!(stats["gauge"], "ordinal");
    }
}

#[test]
fn independent_full_indications_exclude_percentage_jitter_from_learned_rates() {
    for charging in [true, false] {
        let mut t = Tracker::default();
        for i in 0..=8 {
            let mut d = Device {
                charging,
                full: true,
                full_signal: true,
                ..device("a", if charging { 90 + i } else { 99 - i })
            };
            t.adjust(&mut d, 500 + i64::from(i) * 30);
        }
        let data = t.study.report();
        let stats = &data["batteries"][0];
        assert!(stats["drainSeconds"].is_null() && stats["chargeSeconds"].is_null());
        assert!(stats["medianDrop"].is_null());
    }
}

fn voltage_override() -> std::sync::Arc<options::Options> {
    options::Options {
        reported_level: options::GaugeKind::VoltageOnly,
        curve: Some(std::array::from_fn(|i| 3000 + i as u16 * 50)),
        ..Default::default()
    }
    .into()
}

#[test]
fn a_voltage_override_cannot_revalidate_an_invalid_sibling_byte() {
    let mut t = Tracker::default();
    let mut d = Device {
        calibration: Some(voltage_override()),
        batteries: vec![
            Component {
                name: "live".into(),
                percent: 70,
                millivolts: 3600,
                ..Default::default()
            },
            Component {
                name: "absent".into(),
                percent: 255,
                millivolts: 3000,
                ..Default::default()
            },
        ],
        ..device("a", 70)
    };
    t.adjust(&mut d, 100);
    assert!(!d.batteries[1].reporting());
    assert_eq!(d.percent, 60);
    assert_eq!(t.study.report()["batteries"].as_array().unwrap().len(), 1);
}

#[test]
fn a_voltage_override_does_not_replace_a_non_numeric_hardware_state() {
    for label in ["Low", "1/4", "~15%"] {
        let mut d = Device {
            level: label.into(),
            calibration: Some(voltage_override()),
            millivolts: 4000,
            ..device("a", 15)
        };
        Tracker::default().adjust(&mut d, 100);
        assert_eq!((d.percent, d.level.as_str()), (15, label));
    }
}

#[test]
fn cached_or_missing_levels_cannot_establish_a_discharge_capacity_endpoint() {
    for cached in [true, false] {
        let mut t = Tracker::default();
        let mut at = 10000;
        t.adjust(&mut device("cell", 73), at);
        at += 500;
        for raw in (23..=30).rev() {
            for dt in [0, 15] {
                t.adjust(&mut device("cell", raw), at + dt);
            }
            at += if raw <= 25 { 30 } else { 100 };
        }
        let mut gap = Device {
            cached_at: cached.then_some(at - 15),
            ..device("cell", if cached { 23 } else { -1 })
        };
        t.adjust(&mut gap, at);
        for i in 0..=2 {
            let mut d = Device {
                charging: true,
                ..device("cell", 23 + i)
            };
            t.adjust(&mut d, at + 30 + i64::from(i) * 60);
        }
        assert_eq!(t.study.report()["batteries"][0]["adaptive"]["tailCount"], 0);
    }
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
    low.low_signal = true;
    t.adjust(&mut low, 120);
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

fn adaptive_read(t: &mut Tracker, time: i64, raw: i32, curve: i32, opt: options::Options) -> i32 {
    let mut d = Device {
        millivolts: 3000 + curve * 10,
        calibration: Some(std::sync::Arc::new(options::Options {
            curve: Some(std::array::from_fn(|i| 3000 + 50 * i as u16)),
            ..opt
        })),
        ..device("partial", raw)
    };
    t.adjust(&mut d, time);
    d.percent
}

#[test]
fn partial_passes_without_flags_require_independent_later_improvements() {
    let mut t = Tracker::default();
    for pass in 0..7 {
        t.forget("partial");
        for raw in (70..=81).rev() {
            let curve = if raw == 75 { 74 } else { raw };
            for dt in [0, 15, 30] {
                adaptive_read(
                    &mut t,
                    1000 + pass * 1000 + i64::from(81 - raw) * 60 + dt,
                    raw,
                    curve,
                    Default::default(),
                );
            }
            if raw == 75 {
                let data = t.study.report();
                let row = &data["batteries"][0];
                assert_eq!(row["adaptive"]["delta"], i32::from(pass >= 6));
                assert_eq!(
                    row["recent"].as_array().unwrap().last().unwrap()["candidate"],
                    if pass >= 6 { 75 } else { 74 }
                );
            }
        }
    }
    let result = t.study.report();
    let report = &result["batteries"][0]["adaptive"];
    assert_eq!(report["state"], "personalized");
    assert_eq!(report["bands"][0]["tests"], 4);
    assert_eq!(report["bands"][0]["adjustedMae"], 0.);
    assert_eq!(report["bands"][0]["curveMae"], 1.);
    assert_eq!(report["hardwareFull"], false);
    assert_eq!(report["hardwareLow"], false);
    let persisted = serde_json::to_vec(&t.study).unwrap();
    let mut fresh = Tracker {
        study: serde_json::from_slice(&persisted).unwrap(),
        ..Default::default()
    };
    assert_eq!(
        fresh.study.report()["batteries"][0]["adaptive"]["baseCurve"],
        70
    );
    let later = 120 * 86400;
    fresh.study.prune(later);
    assert!(
        fresh.study.report()["batteries"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        adaptive_read(&mut fresh, later, 75, 74, Default::default()),
        75
    );
    assert_eq!(
        adaptive_read(
            &mut fresh,
            later + 60,
            75,
            74,
            options::Options {
                max_correction: Some(0),
                ..Default::default()
            }
        ),
        74
    );
    assert_eq!(
        adaptive_read(
            &mut fresh,
            later + 120,
            75,
            74,
            options::Options {
                preferred_source: options::Preferred::VoltageCurve,
                ..Default::default()
            }
        ),
        74
    );
    assert_eq!(
        adaptive_read(&mut fresh, later + 180, 65, 91, Default::default()),
        91
    );
    assert_eq!(
        fresh.study.report()["batteries"][0]["adaptive"]["state"],
        "disagreement"
    );
    fresh.study.prune(900 * 86400);
    assert_eq!(
        adaptive_read(&mut fresh, 900 * 86400, 75, 74, Default::default()),
        74
    );
}

#[test]
fn clock_tests_future_steps_and_excludes_sleep_and_stale_workloads() {
    let mut t = Tracker::default();
    let mut at = 1000;
    for raw in (74..=81).rev() {
        for dt in [0, 30] {
            t.adjust(&mut device("one", raw), at + dt)
        }
        at += 60;
    }
    let r = t.study.report();
    let b = &r["batteries"][0]["adaptive"]["bands"][0];
    assert_eq!(b["raw"]["secondsPerPoint"], 60);
    assert_eq!(b["raw"]["tests"], 3);
    assert_eq!(b["curve"]["tests"], 0);
    for raw in (71..=73).rev() {
        at += 140;
        for dt in [0, 30] {
            t.adjust(&mut device("one", raw), at + dt)
        }
        at += 60;
    }
    assert_eq!(
        t.study.report()["batteries"][0]["adaptive"]["state"],
        "changed"
    );
    for raw in (30..70).rev() {
        t.study.pause("one", true);
        at += 60;
        t.adjust(&mut device("one", raw), at);
    }
    assert_eq!(
        t.study.report()["batteries"][0]["adaptive"]["bands"],
        serde_json::json!([])
    );
}
#[test]
fn repeated_charge_plateaus_without_flags_are_only_hints() {
    let mut t = Tracker::default();
    for pass in 0..3 {
        for i in 0..=14 {
            let mut d = Device {
                charging: i < 12,
                ..device("c", 90 + i.min(7))
            };
            t.adjust(&mut d, 1000 + pass * 1200 + i64::from(i) * 60);
            assert!(!d.full && !d.inferred_full);
        }
    }
    let r = t.study.report();
    let a = &r["batteries"][0]["adaptive"];
    assert_eq!(a["plateau"], 97);
    assert_eq!(a["hardwareFull"], false);
    assert_eq!(a["tailCount"], 0);
}
#[test]
fn adaptive_settings_reject_invalid_limits() {
    for v in [
        serde_json::json!({"validationRuns":2}),
        serde_json::json!({"maxCorrection":4}),
        serde_json::json!({"validationRuns":13}),
    ] {
        assert!(
            !serde_json::from_value::<options::Options>(v)
                .unwrap()
                .valid()
        )
    }
}

#[test]
fn accelerated_tail_needs_disconnect_and_real_recharge_without_assuming_zero() {
    for sleep in [true, false] {
        let mut t = Tracker::default();
        for run in 0..3 {
            let mut at = 10000 + run * 10000;
            t.adjust(&mut device("cell", 73), at);
            at += 500;
            for raw in (23..=30).rev() {
                for dt in [0, 15] {
                    t.adjust(&mut device("cell", raw), at + dt)
                }
                at += if raw <= 25 { 30 } else { 100 };
            }
            if sleep {
                t.study.pause("cell", true)
            } else {
                t.forget("cell")
            }
            for i in 0..=2 {
                t.adjust(
                    &mut Device {
                        charging: true,
                        ..device("cell", 23 + i)
                    },
                    at + i64::from(i) * 60,
                )
            }
        }
        let data = t.study.report();
        let a = &data["batteries"][0]["adaptive"];
        assert_eq!(
            a["tail"],
            if sleep {
                serde_json::Value::Null
            } else {
                serde_json::json!(23)
            }
        );
        assert_eq!(a["hardwareLow"], false);
    }
}
