//! Exercise the same decoder and personal rule store used by the poller.
use super::*;
use crate::monitor::{Feed, Monitor};

fn example_record(id: &str, enabled: bool) -> Record {
    Record {
        id: id.into(),
        enabled,
        profile: parse_profile(&json!({
            "json":include_str!("../../../docs/custom-device.example.json")
        }))
        .unwrap(),
    }
}

#[test]
fn personal_edit_then_declined_poll_keeps_the_old_age_until_real_evidence() {
    let mut state = State::default();
    let mut m = Monitor::default();
    let r = example_record("fe0b", true);
    let original = r.profile.decode(&r.id, &[1, 170, 42, 1]).unwrap();
    let start = Instant::now();
    state.records.push(r.clone());
    state.record_poll(&r, start, Some(original.clone()), false);
    m.receive(Feed::Custom, vec![original], 100);
    let mut next = r.clone();
    next.profile.name = "Desk".into();
    state.rebind(vec![next.clone()]);
    assert!(state.cache.is_empty());
    let plan = QueryPlan::default();
    for (i, denied) in [(1, true), (2, false), (3, false)] {
        let now = start + Duration::from_secs(i * 60);
        let result = (i == 3).then(|| next.profile.decode(&r.id, &[1, 170, 39, 0]).unwrap());
        let result = next.profile.observed_row(&r.id, result, true, denied);
        state.record_poll(&next, now, result, denied);
        let row = next
            .profile
            .cached_row(&r.id, &state.cache[&r.id], now, &plan);
        assert_eq!(row.poll_deferred, denied);
        assert!(
            m.receive(Feed::Custom, vec![row], 100 + 60 * i as i64)
                .is_empty()
        );
        assert!(
            state
                .due_records(now, &plan, false, |_, _| false)
                .is_empty()
        );
        let stored = &m.devices[0];
        match i {
            1 => {
                assert!(stored.connected && !stored.live() && !stored.charging);
                assert_eq!((stored.percent, stored.cached_at), (42, Some(100)));
                assert!(!m.needs_confirmation(Feed::Custom));
            }
            2 => assert!(!stored.live() && !stored.charging),
            _ => {
                assert!(stored.live());
                assert_eq!((stored.name.as_str(), stored.percent), ("Desk", 39));
            }
        }
    }
}

#[test]
fn unchanged_personal_settings_keep_approval_and_poll_deadline() {
    let record = example_record("fe06", true);
    let mut state = State::default();
    state.records.push(record.clone());
    let d = record.profile.decode(&record.id, &[1, 170, 59, 0]).unwrap();
    state.verify_read(&record, &d).unwrap();
    let at = state.cache[&record.id].0;
    let p = &record.profile;
    let data = json!({"id":record.id, "original":p, "name":p.name, "icon":p.icon,
        "intervalSec":p.interval_sec,"parts":[]});
    state
        .apply("personalize", &data, |_| panic!("no changes"))
        .unwrap();
    assert_eq!(state.cache[&record.id].0, at);
    assert!(state.verified.contains(&record.id));
    let mut stale = json!({"id":record.id,"original":p,"confirm":true,"enabled":false});
    stale["original"]["name"] = json!("previous name");
    assert!(state.checked_record(&record.id, &data).is_ok());
    assert!(state.checked_record(&record.id, &stale).is_err());
    for action in ["delete", "toggle"] {
        assert!(
            state
                .apply(action, &stale, |_| panic!("stale action"))
                .is_err()
        );
    }
    assert_eq!(state.records, [record]);
}

#[test]
fn foreground_trial_cannot_displace_a_new_owner_or_revoke_a_newer_approval() {
    let mut state = State::default();
    let old = example_record("fe07", false);
    let reading = old.profile.decode(&old.id, &[1, 170, 49, 0]).unwrap();
    state.records.push(old.clone());
    assert!(state.can_read(&old));
    state.records.push(example_record("fe08", true));
    assert!(!state.can_read(&old));
    assert!(state.verify_read(&old, &reading).is_err());
    assert!(state.verified.is_empty());
    state.records.pop();
    let mut current = old.clone();
    current.profile.name = "updated".into();
    state.records[0] = current.clone();
    let fresh = current
        .profile
        .decode(&current.id, &[1, 170, 50, 0])
        .unwrap();
    state.verify_read(&current, &fresh).unwrap();
    assert!(state.verify_read(&old, &reading).is_err());
    assert!(state.verified.contains(&current.id));
}

#[test]
fn library_rebinding_invalidates_only_the_changed_personal_trial() {
    let mut state = State::default();
    for id in ["fe09", "fe0a"] {
        let mut record = example_record(id, true);
        if id == "fe0a" {
            let Source::Feature(layout) = &mut record.profile.source else {
                unreachable!()
            };
            layout.pid += 1;
        }
        let d = record.profile.decode(id, &[1, 170, 77, 0]).unwrap();
        state.records.push(record.clone());
        state.verify_read(&record, &d).unwrap();
    }
    let mut next = state.records.clone();
    let Source::Feature(layout) = &mut next[0].profile.source else {
        unreachable!()
    };
    layout.library_rule = Some("1234:ABCD".into());
    state.rebind(next);
    assert!(!state.verified.contains("fe09"));
    assert!(!state.cache.contains_key("fe09"));
    assert!(state.verified.contains("fe0a"));
    assert_eq!(state.cache["fe0a"].1.percent, 77);
}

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
