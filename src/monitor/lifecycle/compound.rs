//! Same measurements, different delivery boundaries. Raw lows belong to
//! earlier observations and must never win over a newer sibling or status.
use super::*;

fn offline(key: &str) -> Device {
    Device {
        connected: false,
        library_id: Some("synthetic".into()),
        reception: None,
        ..row(key, 0, START + 1, -1)
    }
}

fn pair(key: &str, time: i64, a: i32, b: i32) -> Device {
    let mut d = row(key, 0, time, a);
    d.library_id = Some("synthetic".into());
    cells(&mut d, &[a, b]);
    d
}

#[test]
fn independent_gauges_and_cables_converge_across_delivery_paths() {
    let selected = std::env::var("BH_LIFECYCLE_CASE")
        .ok()
        .map(|s| s.parse::<usize>().unwrap());
    if let Some(i) = selected {
        assert!((1..=100).contains(&i));
    }
    for i in (1..=100).filter(|&i| selected.is_none_or(|x| x == i)) {
        let path = (i - 1) / 10;
        let partition = (i - 1) % 10 + 1;
        let key = KEYS[match path {
            3 => 2,
            4 => 3,
            _ => 0,
        }];
        let now = START + 30;
        let latest = [now - 3, now - 2, now - 1, now];
        let packet = |mask: usize| {
            let new = |n: usize| mask & (1 << n) != 0;
            let mut d = pair(
                key,
                START,
                if new(0) { 65 } else { 4 },
                if new(2) { 72 } else { 2 },
            );
            for j in 0..2 {
                let n = 2 * j;
                if new(n) {
                    d.reception.as_mut().unwrap().samples[j].at = latest[n];
                }
                stamp(
                    &mut d,
                    j,
                    if new(n + 1) { latest[n + 1] } else { START },
                    new(n + 1) == (j == 1),
                );
            }
            d
        };
        for reverse in [false, true] {
            let mut batch = vec![packet(partition), packet(15 ^ partition)];
            if reverse {
                batch.reverse();
            }
            let mut m = Monitor::default();
            let feed = Feed::of(key);
            let result = match path {
                0 => normalize(batch).remove(0),
                1 => {
                    let mut watch = ScanGauges::default();
                    let mut rows = normalize(batch);
                    watch.apply(&mut rows, now, &mut Default::default());
                    rows.remove(0)
                }
                _ => {
                    if matches!(path, 5..=8) {
                        m.receive(feed, vec![pair(key, START - 1, 70, 76)], START - 1);
                    }
                    match path {
                        6 => {
                            m.receive(feed, vec![Device::deferred(key.into())], START + 1);
                        }
                        7 => {
                            m.receive(feed, vec![offline(key)], START + 1);
                            m.receive(feed, vec![offline(key)], START + 3);
                        }
                        8 => {
                            batch.push(replay(key));
                            batch.push(Device::deferred(key.into()));
                        }
                        9 => {
                            batch.extend((0..12).map(|n| row(&format!("fake:{n}"), 0, now, 98)));
                        }
                        _ => {}
                    }
                    let notifications = if path == 5 || path == 7 {
                        m.receive_power(batch, now)
                    } else {
                        m.receive(feed, batch, now)
                    };
                    assert!(notifications.is_empty(), "case {i} reverse={reverse}");
                    assert_eq!(m.minimum(), Some(65), "case {i} reverse={reverse}");
                    m.devices.into_iter().find(|d| d.key == key).unwrap()
                }
            };
            let r = result.reception.unwrap();
            for (j, level) in [65, 72].into_iter().enumerate() {
                let c = &result.batteries[j];
                let s = &r.samples[j];
                assert_eq!(
                    (
                        c.percent,
                        c.charging,
                        s.raw,
                        s.charging,
                        s.at,
                        s.status_at.unwrap_or(s.at)
                    ),
                    (
                        level,
                        j == 1,
                        level,
                        j == 1,
                        latest[j * 2],
                        latest[j * 2 + 1]
                    ),
                    "case {i} reverse={reverse} part {j}"
                );
            }
            assert_eq!((result.percent, result.charging), (65, false));
        }
    }
}

#[test]
fn ambient_status_does_not_hide_a_newer_single_voltage_or_restore_an_old_charge() {
    for reverse in [false, true] {
        let mut a = row(KEYS[0], 0, START + 3, 54);
        a.millivolts = 3910;
        stamp(&mut a, 0, START, true);
        let mut b = row(KEYS[0], 0, START, 3);
        b.low_signal = true;
        b.millivolts = 3100;
        stamp(&mut b, 0, START + 4, false);
        let mut batch = vec![a, b];
        if reverse {
            batch.reverse();
        }
        let d = normalize(batch).remove(0);
        assert_eq!(
            (d.percent, d.millivolts, d.charging, d.low_signal),
            (54, 3910, false, false)
        );
    }
}

#[test]
fn a_fresh_sibling_cannot_restore_readings_from_before_forget() {
    for passive in [false, true] {
        let mut m = Monitor::default();
        let key = KEYS[0];
        m.accept(vec![pair(key, START, 55, 65)], START);
        m.accept(vec![offline(key)], START + 1);
        m.accept(vec![offline(key)], START + 3);
        assert!(m.forget(key));
        for n in [4, 5] {
            let mut mixed = pair(key, START + n, 3, 70);
            mixed.reception.as_mut().unwrap().samples[0].at = START;
            let alerts = if passive {
                m.receive_power(vec![mixed], START + n)
            } else {
                m.accept(vec![mixed], START + n)
            };
            assert_eq!(m.minimum(), Some(70));
            assert!(alerts.is_empty());
            assert!(!m.devices[0].batteries[0].reporting());
        }
        m.accept(vec![pair(key, START + 7, 2, 70)], START + 7);
        assert_eq!(m.minimum(), Some(2));
    }
}

#[test]
fn a_fresh_sibling_cannot_revive_an_older_low_after_detach() {
    for passive in [false, true] {
        let mut m = Monitor::default();
        let key = KEYS[0];
        m.accept(vec![pair(key, START, 55, 65)], START);
        m.accept(vec![offline(key)], START + 1);
        m.accept(vec![offline(key)], START + 3);
        let mut mixed = pair(key, START + 4, 3, 70);
        mixed.reception.as_mut().unwrap().samples[0].at = START - 2;
        let alerts = if passive {
            m.receive_power(vec![mixed], START + 4)
        } else {
            m.accept(vec![mixed], START + 4)
        };
        assert_eq!(m.minimum(), Some(70));
        assert!(alerts.is_empty());
        assert!(!m.devices[0].batteries[0].reporting());
    }
}

#[test]
fn watch_defer_and_followup_replay_keep_only_the_last_measurement() {
    for parts in [false, true] {
        let mut watch = ScanGauges::default();
        let mut tracker = Default::default();
        let key = KEYS[0];
        let mut d = if parts {
            pair(key, START, 45, 70)
        } else {
            row(key, 0, START, 45)
        };
        stamp(&mut d, 0, START, true);
        d.millivolts = 3800;
        let mut replayed = d.clone();
        replayed.replayed = true;
        watch.apply(std::slice::from_mut(&mut d), START, &mut tracker);
        for mut packet in [Device::deferred(key.into()), replayed] {
            watch.apply(std::slice::from_mut(&mut packet), START + 120, &mut tracker);
            assert_eq!((packet.percent, packet.cached_at), (45, Some(START)));
            assert!(!packet.charging && packet.batteries.is_empty() && packet.millivolts == 0);
        }
    }
}

#[test]
fn watch_defer_breaks_continuity_before_a_startup_zero() {
    let mut watch = ScanGauges::default();
    let mut tracker = Default::default();
    let key = KEYS[0];
    for mut d in [row(key, 0, START, 2), Device::deferred(key.into())] {
        watch.apply(std::slice::from_mut(&mut d), START, &mut tracker);
    }
    for (t, live) in [(START + 10, false), (START + 15, true)] {
        let mut d = row(key, 0, t, 0);
        watch.apply(std::slice::from_mut(&mut d), t, &mut tracker);
        assert_eq!(d.live(), live);
    }
}

#[test]
fn watch_recovers_only_verified_cells_after_worker_delay() {
    let key = KEYS[0];
    for changed_identity in [false, true] {
        let mut watch = ScanGauges::default();
        let mut tracker = Default::default();
        for mut d in [pair(key, START, 70, 80), Device::deferred(key.into())] {
            watch.apply(std::slice::from_mut(&mut d), START, &mut tracker);
        }
        let mut mixed = pair(key, START + 4, 4, 74);
        mixed.reception.as_mut().unwrap().samples[0].at = START - 2;
        if changed_identity {
            mixed.battery_identity = Some("sim:s=2".into());
        }
        watch.apply(std::slice::from_mut(&mut mixed), START + 4, &mut tracker);
        assert_eq!(mixed.percent, if changed_identity { 4 } else { 74 });
        assert_eq!(mixed.batteries[0].reporting(), changed_identity);
    }
}

#[test]
fn joining_an_implicit_cable_clock_must_not_advance_its_time() {
    let key = KEYS[1];
    for parts in [false, true] {
        let mut a = row(key, 0, START + 5, 60);
        let mut b = row(key, 0, START + 2, 4);
        if parts {
            cells(&mut a, &[60]);
            cells(&mut b, &[4]);
        }
        stamp(&mut a, 0, START, true);
        for batch in [vec![a.clone(), b.clone()], vec![b, a]] {
            let d = normalize(batch).remove(0);
            let s = &d.reception.as_ref().unwrap().samples[0];
            assert_eq!(
                (s.at, s.status_at, d.charging, d.percent),
                (START + 5, Some(START + 2), false, 60)
            );
        }
    }
}

#[test]
fn crossed_values_never_mix_routes_units_resolutions_or_ambiguous_names() {
    for which in 0..10 {
        let mut a = pair(KEYS[0], START, 60, 80);
        let mut b = pair(KEYS[0], START + 4, 3, 82);
        stamp(&mut a, 0, START + 5, true);
        match which {
            0 => b.usb_id = Some((1, 2)),
            1 => b.library_id = None,
            2 => b.battery_identity = Some("sim:s=3".into()),
            3 => b.reception.as_mut().unwrap().samples[0].step = Some(10),
            4 => b.reception.as_mut().unwrap().samples[1].source = "another".into(),
            5 => b.batteries[0].name = "different".into(),
            6 => b.reception.as_mut().unwrap().samples[1].name = "part-0".into(),
            7 => b.voltage_only = true,
            8 => b.replayed = true,
            _ => b.batteries[1].online = false,
        }
        let d = normalize(vec![a, b]).remove(0);
        assert_eq!(
            (d.percent, d.charging, d.batteries[1].percent),
            (60, true, 80),
            "route {which}"
        );
    }
}

#[test]
fn discharge_after_forget_ignores_entirely_late_batches_without_restarting_grace() {
    for event in [false, true] {
        let key = KEYS[0];
        let mut m = Monitor::default();
        m.accept(vec![pair(key, START, 82, 80)], START);
        m.accept(vec![offline(key)], START + 1);
        m.accept(vec![offline(key)], START + 3);
        assert!(m.forget(key));
        m.accept(vec![pair(key, START + 5, 66, 70)], START + 5);
        for t in [7, 10, 250] {
            let packet = pair(key, START - 6, 2, 1);
            if event {
                m.receive_power(vec![packet], START + t);
            } else {
                m.accept(vec![packet], START + t);
            }
            assert_eq!(m.minimum(), Some(66));
            assert_eq!(m.last[key].time, Some(START + 5));
        }
    }
}

#[test]
fn same_name_resolved_by_sample_name_when_report_order_changes() {
    let mut a = pair(KEYS[0], START + 4, 81, 70);
    let mut b = pair(KEYS[0], START + 5, 4, 69);
    b.reception.as_mut().unwrap().samples[0].at = START;
    stamp(&mut a, 1, START + 9, true);
    b.batteries.reverse();
    b.reception.as_mut().unwrap().samples.reverse();
    for batch in [vec![a.clone(), b.clone()], vec![b, a]] {
        let d = normalize(batch).remove(0);
        assert_eq!(d.percent, 69);
        let part = |name: &str| d.batteries.iter().find(|x| x.name == name).unwrap();
        assert_eq!(part("part-0").percent, 81);
        assert!(part("part-1").charging);
    }
}

#[test]
fn deferred_live_sibling_is_not_a_fresh_zero_confirmation() {
    for k in KEYS {
        let mut m = Monitor::default();
        let feed = Feed::of(k);
        let first = pair(k, START, 1, 60);
        m.receive(feed, vec![first], START);
        m.receive(feed, vec![Device::deferred(k.into())], START + 1);
        let mut mixed = pair(k, START + 3, 0, 59);
        assert!(m.receive(feed, vec![mixed.clone()], START + 3).is_empty());
        assert_eq!(m.minimum(), Some(59));
        mixed.reception.as_mut().unwrap().samples[1].at = START + 6;
        assert!(m.receive(feed, vec![mixed], START + 6).is_empty());
        assert_eq!(m.minimum(), Some(59));
        m.receive(feed, vec![pair(k, START + 10, 0, 58)], START + 10);
        assert_eq!(m.minimum(), Some(0));
    }
}

#[test]
fn late_pre_forget_bytes_cannot_erase_a_freshly_measured_low() {
    for passive in [false, true] {
        let key = KEYS[0];
        let mut m = Monitor::default();
        m.accept(vec![pair(key, START, 75, 85)], START);
        for n in [1, 3] {
            m.accept(vec![offline(key)], START + n);
        }
        assert!(m.forget(key));
        m.accept(vec![pair(key, START + 5, 9, 80)], START + 5);
        let mut d = pair(key, START + 9, 95, 78);
        d.reception.as_mut().unwrap().samples[0].at = START;
        if passive {
            m.receive_power(vec![d], START + 9);
        } else {
            m.accept(vec![d], START + 9);
        }
        assert_eq!(m.minimum(), Some(9));
        assert_eq!(m.last[key].time, Some(START + 5));
        assert_eq!(m.devices[0].batteries[1].percent, 78);
    }
}

#[test]
fn detached_part_waits_for_its_own_observation_across_multiple_sibling_updates() {
    let key = KEYS[0];
    for reverse in [false, true] {
        let mut m = Monitor::default();
        m.accept(vec![pair(key, START, 7, 70)], START);
        for n in [1, 3] {
            m.accept(vec![offline(key)], START + n);
        }
        for n in 4..8 {
            let mut d = pair(key, START + n, 7, 69);
            if n < 7 {
                d.reception.as_mut().unwrap().samples[0].at = START;
            }
            if reverse {
                d.batteries.reverse();
            }
            m.receive_power(vec![d], START + n);
            assert_eq!(m.minimum(), Some(if n == 7 { 7 } else { 69 }), "step {n}");
        }
    }
}

#[test]
fn same_second_measurement_correction_survives_a_known_disconnect() {
    let key = KEYS[0];
    let mut m = Monitor::default();
    m.accept(vec![pair(key, START, 7, 70)], START);
    for n in [1, 3] {
        m.accept(vec![offline(key)], START + n);
    }
    let mut d = pair(key, START + 5, 6, 69);
    d.reception.as_mut().unwrap().samples[0].at = START;
    m.receive_power(vec![d], START + 5);
    assert_eq!(m.minimum(), Some(6));
}

#[test]
fn implicit_cable_change_does_not_reanimate_a_deferred_gauge() {
    for passive in [false, true] {
        let key = KEYS[0];
        let mut m = Monitor::default();
        let mut d = row(key, 0, START, 4);
        d.charging = true;
        d.reception.as_mut().unwrap().samples[0].charging = true;
        m.accept(vec![d], START);
        m.accept(vec![Device::deferred(key.into())], START);
        let old = vec![row(key, 0, START, 4)];
        let alerts = if passive {
            m.receive_power(old, START)
        } else {
            m.accept(old, START)
        };
        assert!(alerts.is_empty() && m.minimum().is_none());
        m.accept(vec![row(key, 0, START + 1, 4)], START + 1);
        assert_eq!(m.minimum(), Some(4));
    }
}

#[test]
fn complementary_recovery_reports_join_before_retiring_old_halves() {
    let key = KEYS[0];
    for previous in [71, 79] {
        for path in 0..3 {
            for reverse in [false, true] {
                let mut m = Monitor::default();
                m.accept(vec![pair(key, START, previous, 83)], START);
                if path == 0 {
                    m.accept(vec![Device::deferred(key.into())], START + 1);
                } else {
                    for n in [1, 3] {
                        m.accept(vec![offline(key)], START + n);
                    }
                    if path == 2 {
                        assert!(m.forget(key));
                    }
                }
                let mut a = pair(key, START + 4, 4, 82);
                a.reception.as_mut().unwrap().samples[0].at = START - 1;
                let mut b = pair(key, START + 5, 77, 5);
                b.reception.as_mut().unwrap().samples[1].at = START - 2;
                let mut batch = vec![a, b];
                if reverse {
                    batch.reverse();
                }
                assert!(m.accept(batch, START + 6).is_empty());
                let readings = &m.devices[0].reception.as_ref().unwrap().samples;
                assert_eq!((readings[0].raw, readings[1].raw), (77, 82));
                assert_eq!((readings[0].at, readings[1].at), (START + 5, START + 4));
                let parts = &m.devices[0].batteries;
                // The first upward correction after a short deferral still
                // needs independent confirmation. A decrease takes effect now.
                let displayed = if path == 0 && previous < 77 {
                    previous
                } else {
                    77
                };
                assert_eq!(
                    (parts[0].percent, parts[1].percent),
                    (displayed, 82),
                    "path {path} reversed={reverse}"
                );
                assert_eq!(m.minimum(), Some(displayed));
            }
        }
    }
}
