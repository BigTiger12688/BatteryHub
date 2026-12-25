//! Exercise the same decoder and personal rule store used by the poller.
use super::*;
use crate::monitor::{Feed, Monitor};

#[test]
fn edited_rule_rejects_in_flight_reads_and_keeps_other_schedules() {
    let profile =
        parse_profile(&json!({"json":include_str!("../../../docs/custom-device.example.json")}))
            .unwrap();
    let mut state = State::default();
    let mut monitor = Monitor::default();
    let boot = Instant::now();
    let epoch = 1_780_000_000;
    let plan = QueryPlan::default();
    let mut events = Vec::new();
    let mut rows = Vec::new();
    for (i, period) in [5, 17, 60, 300].into_iter().enumerate() {
        let mut p = profile.clone();
        p.interval_sec = period;
        let Source::Feature(layout) = &mut p.source else {
            panic!("expected a feature example")
        };
        layout.pid += i as u16;
        let record = Record {
            id: format!("fe0{i}"),
            profile: p,
            enabled: true,
        };
        let d = record
            .profile
            .decode(&record.id, &[1, 170, 45 + i as u8, 0])
            .unwrap();
        state.records.push(record.clone());
        state.record_poll(&record, boot, Some(d.clone()), false);
        rows.push(d);
        events.push((period, record));
    }
    monitor.receive(Feed::Custom, rows, epoch);
    assert_eq!(monitor.minimum(), Some(45));
    let old = &events[0].1;
    let key = format!("custom:{}", old.id);
    let patch = old.profile.decode(&old.id, &[1, 170, 3, 0]).unwrap();
    let mut next = old.profile.clone();
    next.interval_sec = 90;
    let edit = json!({"id":old.id,"profile":next});
    assert!(
        state
            .apply("save", &edit, |_| Err("simulated I/O failure".into()))
            .is_err()
    );
    assert_eq!(state.cache[&old.id].1.percent, 45);
    state.apply("save", &edit, |_| Ok(())).unwrap();
    assert!(!state.lookup(&old.id).unwrap().enabled);
    state.record_poll(
        old,
        boot + Duration::from_secs(5),
        Some(patch.clone()),
        false,
    );
    assert!(!state.cache.contains_key(&old.id));
    assert!(state.verify_read(old, &patch).is_err());
    let keep = state
        .cache
        .values()
        .map(|(_, d)| Device {
            key: d.key.clone(),
            replayed: true,
            ..Default::default()
        })
        .collect();
    monitor.receive(Feed::Custom, keep, epoch + 5);
    assert!(!monitor.devices.iter().any(|d| d.key == key));
    assert_eq!(monitor.minimum(), Some(46));
    let mut admitted = BTreeMap::<String, u64>::new();
    for sec in 1..=3600 {
        let at = boot + Duration::from_secs(sec);
        for (_, r) in state.due_records(at, &plan, false, |_, _| false) {
            *admitted.entry(r.id.clone()).or_default() += 1;
            state.record_poll(&r, at, None, sec % 2 == 0);
        }
    }
    assert!(!admitted.contains_key(&old.id));
    for (period, r) in &events[1..] {
        assert_eq!(admitted[&r.id], 3600 / u64::from(*period));
    }
    let new = state.lookup(&old.id).unwrap().clone();
    let verified = new.profile.decode(&new.id, &[1, 170, 65, 0]).unwrap();
    state.verify_read(&new, &verified).unwrap();
    state
        .apply(
            "toggle",
            &json!({"id":new.id,"enabled":true,"confirm":true}),
            |_| Ok(()),
        )
        .unwrap();
    let at = boot + Duration::from_secs(3600);
    let due = state.due_records(at, &plan, false, |_, _| false);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].1.profile.interval_sec, 90);
    state
        .apply("delete", &json!({"id":new.id,"confirm":true}), |_| Ok(()))
        .unwrap();
    state.record_poll(&due[0].1, at, Some(verified), false);
    assert!(!state.cache.contains_key(&new.id));
}

#[test]
fn stale_success_denial_and_timeout_cannot_overwrite_verified_personal_read() {
    let profile =
        parse_profile(&json!({"json":include_str!("../../../docs/custom-device.example.json")}))
            .unwrap();
    let r = Record {
        id: "fe05".into(),
        profile,
        enabled: true,
    };
    let mut state = State::default();
    state.records.push(r.clone());
    let start = Instant::now() - Duration::from_secs(3);
    let fresh = r.profile.decode(&r.id, &[1, 170, 68, 0]).unwrap();
    let late = r.profile.decode(&r.id, &[1, 170, 3, 0]).unwrap();
    state.verify_read(&r, &fresh).unwrap();
    let at = state.cache[&r.id].0;
    for (result, denied) in [(Some(late), false), (None, true), (None, false)] {
        state.record_poll(&r, start, result, denied);
        assert_eq!(state.cache[&r.id].0, at);
        assert_eq!(state.cache[&r.id].1.percent, 68);
    }
    state.record_poll(&r, at + Duration::from_secs(1), None, false);
    assert!(!state.cache[&r.id].1.connected);
}
