use super::*;

const GROUP: &str = "{12345678-1234-1234-1234-123456789ABC}";

fn keyboard_inventory() -> Inventory {
    let mut inventory = Inventory::default();
    inventory.add("keyboard", GROUP, Some((7, 9)));
    inventory.add("battery", GROUP, Some((7, 10)));
    inventory.add(
        "mouse",
        "{22345678-1234-1234-1234-123456789ABC}",
        Some((8, 2)),
    );
    inventory
}

fn listening(at: Instant) -> listener::Snapshot {
    listener::Snapshot {
        revision: 1,
        hardware: 7,
        paths: [(
            "keyboard".into(),
            listener::Route {
                handle: 4,
                kind: "keyboard",
                since: at,
            },
        )]
        .into(),
    }
}

#[test]
fn a_disappearing_route_or_replaced_attachment_revokes_an_observed_source() {
    let board = row("board", "keyboard", (7, 10));
    let devices = std::slice::from_ref(&board);
    let now = Instant::now();
    for change in ["missing", "stale", "handle", "hardware", "kind", "group"] {
        let mut t = Tracker::default();
        t.bind(1, [true; 2]);
        t.install(keyboard_inventory(), Some(listening(now)), now, 7);
        t.record("keyboard", "keyboard", 4, now, 7);
        assert!(t.can_identify(&board, devices));
        let later = now + Duration::from_secs(1);
        let mut inventory = keyboard_inventory();
        let mut source = listening(later);
        let mut hardware = 7;
        match change {
            "missing" => source.paths.clear(),
            "stale" => source.revision += 1,
            "handle" => source.paths.get_mut("keyboard").unwrap().handle = 9,
            "hardware" => {
                hardware += 1;
                source.hardware = hardware;
            }
            "kind" => source.paths.get_mut("keyboard").unwrap().kind = "mouse",
            "group" => inventory.add("KEYBOARD", "{22345678-1234-1234-1234-123456789ABC}", None),
            _ => unreachable!(),
        }
        t.install(inventory, Some(source), later, hardware);
        assert!(!t.can_identify(&board, devices), "{change}");
        assert!(t.observed.is_empty() && t.recent.is_empty(), "{change}");
        assert_ne!(t.listener_since((7, 10), "keyboard", hardware), Some(now));
    }
}

#[test]
fn a_confirmed_unrelated_change_preserves_the_receiver_across_enumeration() {
    let at = Instant::now();
    let pair = (7, 10);
    let inventory = || {
        let mut i = Inventory::default();
        i.add("keyboard", GROUP, Some(pair));
        i.add("battery", GROUP, Some(pair));
        i
    };
    for seen in [true, false] {
        let mut t = Tracker::default();
        t.bind(1, [true; 2]);
        t.install(inventory(), Some(listening(at)), at, 7);
        if seen {
            t.record("keyboard", "keyboard", 4, at, 7);
        }
        let later = at + FRESH;
        // An unrelated PID (even of the same brand) changed. The budget
        // checks the listener before the new inventory has been installed.
        let changes = crate::hid::Refresh::default().with_retries([(7, 11)].into());
        t.advance(8, &changes);
        let check = |t: &Tracker| {
            assert_eq!(t.listener_since(pair, "keyboard", 8), Some(at));
            assert_eq!(t.quiet_source(pair, "keyboard", later), seen);
            assert_eq!(
                t.quiet_listener(pair, "keyboard", later, 8),
                (!seen).then_some(at)
            );
        };
        check(&t);
        let mut routes = listening(later);
        routes.hardware = 8;
        t.install(inventory(), Some(routes), later, 8);
        check(&t);
        t.record("keyboard", "keyboard", 4, later, 8);
        assert!(t.quiet_listener(pair, "keyboard", later, 8).is_none());
        assert!(!t.quiet_source(pair, "keyboard", later));
        assert_eq!(t.recent_activity(pair, later), Some(true));
    }
}

#[test]
fn affected_missing_and_ambiguous_products_require_fresh_input() {
    let at = Instant::now();
    let pair = (7, 10);
    for case in [
        "same",
        "gap",
        "mixed",
        "missing",
        "duplicate",
        "new sibling",
    ] {
        let inventory = |after| {
            let mut i = Inventory::default();
            i.add("keyboard", GROUP, Some(pair));
            match case {
                "mixed" => i.add("other", GROUP, Some((7, 9))),
                "missing" => i.add("other", GROUP, None),
                "duplicate" => i.add(
                    "other",
                    "{22345678-1234-1234-1234-123456789ABC}",
                    Some(pair),
                ),
                "new sibling" if after => i.add("other", GROUP, Some((7, 9))),
                _ => {}
            }
            i
        };
        let mut t = Tracker::default();
        t.bind(1, [true; 2]);
        t.install(inventory(false), Some(listening(at)), at, 7);
        t.record("keyboard", "keyboard", 4, at, 7);
        let changed = if case == "same" { pair } else { (7, 9) };
        let changes = crate::hid::Refresh::from(case == "gap").with_retries([changed].into());
        t.advance(8, &changes);
        if case != "new sibling" {
            assert!(t.listener_since(pair, "keyboard", 8).is_none(), "{case}");
            assert!(t.observed.is_empty() && t.recent.is_empty(), "{case}");
        }
        let later = at + FRESH;
        let mut routes = listening(later);
        routes.hardware = 8;
        t.install(inventory(true), Some(routes), later, 8);
        assert_ne!(t.listener_since(pair, "keyboard", 8), Some(at), "{case}");
        assert!(t.observed.is_empty() && t.recent.is_empty(), "{case}");
    }
}

#[test]
fn stalled_control_queue_loses_idle_authority_without_posting_more_checks() {
    let board = row("board", "keyboard", (7, 10));
    let devices = std::slice::from_ref(&board);
    let start = Instant::now();
    for observed in [false, true] {
        let mut t = Tracker::default();
        t.bind(9, [true; 2]);
        t.install(keyboard_inventory(), Some(listening(start)), start, 7);
        if observed {
            t.record("keyboard", "keyboard", 4, start, 7);
        }
        assert_eq!(t.check_due(start), Some(9));
        t.checked(10, [true; 2]); // not the registered window
        for sec in 1..3600 {
            let now = start + Duration::from_secs(sec);
            assert_eq!(t.check_due(now), None);
            assert_eq!(t.listener_since((7, 10), "keyboard", 7).is_some(), sec < 10);
            if sec >= 10 {
                assert!(!t.can_identify(&board, devices));
                assert!(!t.unobserved_receiver(&board, devices, now));
            }
        }
        let later = start + Duration::from_secs(3600);
        t.checked(9, [true; 2]);
        assert_eq!(t.check_due(later), Some(9));
        assert!(t.listener_since((7, 10), "keyboard", 7).is_none());
        let mut replacement = listening(later);
        replacement.revision = 3;
        t.install(keyboard_inventory(), Some(replacement), later, 7);
        assert_eq!(t.quiet_listener((7, 10), "keyboard", later, 7), Some(later));
        assert!(!t.can_identify(&board, devices));
    }
}

#[test]
fn losing_a_keyboard_subscription_does_not_cancel_an_unrelated_mouse_wait() {
    let now = Instant::now();
    let mut t = Tracker::default();
    t.bind(9, [true; 2]);
    let mut source = listening(now);
    source.paths.insert(
        "mouse".into(),
        listener::Route {
            handle: 5,
            kind: "mouse",
            since: now,
        },
    );
    t.install(keyboard_inventory(), Some(source), now, 7);
    t.record("keyboard", "keyboard", 4, now, 7);
    t.record("mouse", "mouse", 5, now, 7);
    assert_eq!(t.check_due(now), Some(9));
    t.checked(9, [true, false]);
    assert_eq!(t.listener_since((8, 2), "mouse", 7), Some(now));
    assert!(t.quiet_source((8, 2), "mouse", now + FRESH));
    assert!(t.listener_since((7, 10), "keyboard", 7).is_none());
    assert!(!t.quiet_source((7, 10), "keyboard", now + FRESH));
    t.bind(0, [false; 2]);
    assert!(t.observed.is_empty() && t.recent.is_empty());
    assert!(t.listener_since((8, 2), "mouse", 7).is_none());
}

#[test]
fn an_observed_keyboard_on_a_shared_receiver_can_wake_but_not_pause_siblings() {
    let now = Instant::now();
    let mut t = Tracker::default();
    t.bind(1, [true; 2]);
    t.install(keyboard_inventory(), Some(listening(now)), now, 7);
    let mut devices = [
        row("board", "keyboard", (7, 10)),
        row("audio", "headset", (7, 9)),
    ];
    t.record("keyboard", "keyboard", 4, now, 7);
    assert!(t.active(&devices, now).contains("board"));
    assert!(!t.can_identify(&devices[0], &devices));
    // Non-input devices start with only usb_id. Exercise the input-only
    // variant too, without accidentally discarding both receiver IDs.
    devices[1].input_id = devices[1].usb_id.take();
    assert!(!t.can_identify(&devices[0], &devices));
    assert!(t.can_identify(&devices[0], &devices[..1]));
}

#[test]
fn early_input_is_promoted_only_for_the_same_live_raw_interface() {
    let device = row("board", "keyboard", (7, 10));
    let devices = std::slice::from_ref(&device);
    let now = Instant::now();
    for (handle, hardware, kind, delay, matched) in [
        (4, 7, "keyboard", Duration::from_secs(2), true),
        (4, 7, "keyboard", FRESH, true),
        (4, 7, "keyboard", SCAN_WAKE, false),
        (5, 7, "keyboard", Duration::ZERO, false),
        (4, 6, "keyboard", Duration::ZERO, false),
        (4, 7, "mouse", Duration::ZERO, false),
    ] {
        let mut t = Tracker::default();
        t.listener.bind(1);
        t.record("keyboard", kind, handle, now, hardware);
        assert!(!t.can_identify(&device, devices));
        let end = now + delay;
        t.install(keyboard_inventory(), Some(listening(end)), end, 7);
        assert_eq!(t.can_identify(&device, devices), matched);
        assert_eq!(
            t.input_times(devices, end).get(&device.key),
            matched.then_some(&now)
        );
        assert_eq!(
            t.recent_keys(devices, end).contains(&device.key),
            matched && delay < FRESH
        );
        assert!(t.early.is_empty());
    }
}

#[test]
fn an_enumerated_listener_is_not_input_and_the_first_event_ends_its_wait() {
    let device = row("board", "keyboard", (7, 10));
    let devices = std::slice::from_ref(&device);
    let at = Instant::now();
    let later = at + Duration::from_secs(65);
    let mut t = Tracker::default();
    t.listener.bind(1);
    t.install(keyboard_inventory(), None, at, 7);
    assert!(t.listening_since(&device, devices, at, 7).is_none());
    t.install(keyboard_inventory(), Some(listening(at)), at, 7);
    t.install(keyboard_inventory(), Some(listening(later)), later, 7);
    assert_eq!(t.listening_since(&device, devices, later, 7), Some(at));
    assert_eq!(t.recent_activity((7, 10), later), None);
    assert!(t.active(devices, later).is_empty());
    assert!(!t.quiet_source((7, 10), "keyboard", later));
    t.record("mouse", "mouse", 6, later, 7);
    assert_eq!(t.quiet_listener((7, 10), "keyboard", later, 7), Some(at));
    t.record("unknown", "mouse", 7, later, 7);
    assert!(t.quiet_listener((7, 10), "keyboard", later, 7).is_none());
    let first = later + FRESH;
    assert_eq!(t.listening_since(&device, devices, first, 7), Some(at));
    t.record("keyboard", "keyboard", 4, first, 7);
    assert!(t.quiet_listener((7, 10), "keyboard", first, 7).is_none());
    assert_eq!(t.input_times(devices, first).get(&device.key), Some(&first));
    assert!(t.can_identify(&device, devices));
    assert!(
        t.listening_since(&device, devices, first + FRESH, 7)
            .is_none()
    );
    assert!(t.quiet_source((7, 10), "keyboard", first + FRESH));
}

#[test]
fn listener_rejects_wrong_kind_shared_container_and_duplicate_physical_products() {
    let now = Instant::now();
    let board = row("board", "keyboard", (7, 10));
    let mouse = row("other", "mouse", (7, 9));
    let mut t = Tracker::default();
    t.listener.bind(1);
    t.install(keyboard_inventory(), Some(listening(now)), now, 7);
    assert!(
        t.listening_since(&mouse, std::slice::from_ref(&mouse), now, 7)
            .is_none()
    );
    for kind in ["keyboard", "mouse", "headset"] {
        let other = row("other", kind, (7, 9));
        assert!(
            t.listening_since(&board, &[board.clone(), other], now, 7)
                .is_none()
        );
    }
    let mut inventory = keyboard_inventory();
    inventory.add(
        "copy",
        "{22345678-1234-1234-1234-123456789ABC}",
        Some((7, 10)),
    );
    t.install(inventory, Some(listening(now)), now, 7);
    assert!(
        t.listening_since(&board, std::slice::from_ref(&board), now, 7)
            .is_none()
    );
}

#[test]
fn removal_and_reused_paths_cannot_inherit_a_listening_period() {
    let at = Instant::now();
    let now = at + Duration::from_secs(70);
    let mut t = Tracker::default();
    t.listener.bind(1);
    let hint = |t: &Tracker| t.quiet_listener((7, 10), "keyboard", now, 7);
    t.install(keyboard_inventory(), Some(listening(at)), at, 7);
    assert_eq!(hint(&t), Some(at));
    assert!(t.quiet_listener((7, 10), "keyboard", now, 8).is_none());
    t.remove(4, None);
    assert!(hint(&t).is_none());
    t.install(keyboard_inventory(), Some(listening(at)), now, 7);
    assert!(hint(&t).is_none());
    let mut replacement = listening(now);
    replacement.revision = 2;
    t.install(keyboard_inventory(), Some(replacement), now, 7);
    assert_eq!(hint(&t), Some(now));
    t.record("keyboard", "keyboard", 4, now, 7);
    t.remove(4, Some("keyboard"));
    assert!(t.observed.is_empty() && t.recent.is_empty());
    assert!(hint(&t).is_none());
}

#[test]
fn cold_session_requires_a_unique_receiver_and_no_unresolved_recent_input() {
    let mut t = Tracker::default();
    let pair = (0x101, 0x201);
    let d = Device {
        kind: "keyboard".into(),
        key: "cold".into(),
        input_id: Some(pair),
        ..Default::default()
    };
    let peer = Device {
        key: "sibling".into(),
        ..d.clone()
    };
    let now = Instant::now();
    let check = |t: &Tracker| t.unobserved_receiver(&d, std::slice::from_ref(&d), now);
    assert!(!check(&t));
    t.inventory.add("keyboard", GROUP, Some(pair));
    assert!(check(&t));
    assert!(!t.unobserved_receiver(&d, &[d.clone(), peer], now));
    t.recent.insert(("unknown".into(), "keyboard"), now);
    assert!(!check(&t));
    t.recent.clear();
    t.observed.insert("keyboard".into(), "keyboard");
    assert!(!check(&t));
    t.observed.clear();
    t.inventory.add(
        "second",
        "{22345678-1234-1234-1234-123456789ABC}",
        Some(pair),
    );
    assert!(!check(&t));
}

#[test]
fn quiet_source_needs_an_observed_matching_input_and_no_ambiguous_activity() {
    let mut tracker = Tracker::default();
    let pair = (0x100, 0x200);
    let other = "{22345678-1234-1234-1234-123456789ABC}";
    let now = Instant::now();
    tracker.inventory.add("first", GROUP, Some(pair));
    tracker.inventory.add("second", other, None);
    assert_eq!(tracker.recent_activity(pair, now), None);
    assert!(!tracker.quiet_source(pair, "mouse", now));
    tracker.observed.insert("first".into(), "keyboard");
    assert!(!tracker.quiet_source(pair, "mouse", now));
    tracker.observed.insert("first".into(), "mouse");
    tracker.recent.insert(("first".into(), "mouse"), now);
    assert_eq!(tracker.recent_activity(pair, now), Some(true));
    assert_eq!(tracker.recent_activity(pair, now + FRESH), Some(false));
    assert!(!tracker.quiet_source(pair, "mouse", now));
    tracker
        .recent
        .insert(("second".into(), "mouse"), now + FRESH);
    assert!(tracker.quiet_source(pair, "mouse", now + FRESH));
    tracker
        .recent
        .insert(("unknown".into(), "mouse"), now + FRESH);
    assert_eq!(tracker.recent_activity(pair, now + FRESH), None);
    assert!(!tracker.quiet_source(pair, "mouse", now + FRESH));
    tracker.inventory.add("second", other, Some(pair));
    assert_eq!(tracker.recent_activity(pair, now), None);
    assert!(!tracker.quiet_source(pair, "mouse", now + FRESH * 2));
}

#[test]
fn only_current_unambiguous_sources_can_narrow_a_session_wake() {
    let mut tracker = Tracker::default();
    let devices = [
        Device {
            key: "first".into(),
            kind: "mouse".into(),
            input_id: Some((7, 9)),
            ..Default::default()
        },
        Device {
            key: "second".into(),
            kind: "keyboard".into(),
            input_id: Some((7, 9)),
            ..Default::default()
        },
    ];
    tracker.inventory.add("a", GROUP, Some((7, 9)));
    tracker.inventory.add("b", GROUP, Some((7, 9)));
    let start = Instant::now();
    let now = start + Duration::from_secs(3);
    tracker.recent.insert(("a".into(), "mouse"), start);
    assert!(tracker.wake_sources(&devices, now).is_none());
    tracker.recent.insert(("b".into(), "keyboard"), now);
    assert_eq!(
        tracker.wake_sources(&devices, now),
        Some(HashSet::from(["second".into()]))
    );
    assert_eq!(tracker.recent_keys(&devices, now).len(), 2);
    let shared = [devices[1].clone(), devices[1].clone()];
    assert!(tracker.wake_sources(&shared, now).is_none());
    tracker.recent.insert(("a".into(), "mouse"), now);
    assert_eq!(tracker.wake_sources(&devices, now).unwrap().len(), 2);
    tracker.recent.insert(("unknown".into(), "mouse"), now);
    assert!(tracker.wake_sources(&devices, now).is_none());
}

#[test]
fn a_disappearing_high_rate_mouse_does_not_flood_lookups_or_suppress_a_keyboard() {
    let mut sources = Sources::default();
    let now = Instant::now();
    let mut attempts = 0;
    for i in 0..8000 {
        let time = now + Duration::from_micros(i * 125);
        assert!(
            sources
                .sampled_path(1, time, || {
                    attempts += 1;
                    None
                })
                .is_none()
        );
        if i == 1 {
            assert_eq!(
                sources.sampled_path(2, time, || Some("kbd".into())),
                Some("kbd")
            );
        }
    }
    assert_eq!(attempts, 4);
    let at = now + Duration::from_secs(1);
    assert_eq!(
        sources.sampled_path(1, at, || Some("mouse".into())),
        Some("mouse")
    );
    assert_eq!(
        sources.sampled_path(1, at + SAMPLE, || unreachable!()),
        Some("mouse")
    );
    sources.remove(1);
    assert_eq!(
        sources.sampled_path(1, at + SAMPLE, || Some("new".into())),
        Some("new")
    );
}

#[test]
fn system_containers_do_not_confer_activity_on_unrelated_receivers() {
    for group in [
        "{00000000-0000-0000-0000-000000000000}",
        "{00000000-0000-0000-ffff-ffffffffffff}",
        "{FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF}",
        "{unknown}",
    ] {
        let mut inventory = Inventory::default();
        inventory.add("mouse", group, Some((1, 2)));
        assert!(inventory.paths.is_empty());
        assert_eq!(inventory.products.get(&(1, 2)), Some(&None));
    }
}

fn row(key: &str, kind: &str, id: Product) -> Device {
    Device {
        key: key.into(),
        kind: kind.into(),
        connected: false,
        ..Default::default()
    }
    .with_product(id)
}

fn receiver(now: Instant) -> Tracker {
    let mut tracker = Tracker::default();
    tracker
        .inventory
        .add(r"\\?\HID#MOUSE#abc#{interface}", GROUP, Some((1, 2)));
    tracker.inventory.add("battery", GROUP, Some((1, 3)));
    tracker.inventory.add(
        "second",
        "{22222222-1234-1234-1234-123456789ABC}",
        Some((1, 4)),
    );
    tracker
        .recent
        .insert((path_key(r"\??\hid#mouse#ABC"), "mouse"), now);
    tracker
}

#[test]
fn different_product_ids_in_one_container_can_still_be_ambiguous() {
    let mut t = receiver(Instant::now());
    let devices = [
        row("first", "mouse", (1, 2)),
        row("second", "mouse", (1, 3)),
    ];
    assert!(!t.can_identify(&devices[0], &devices[..1]));
    t.observed.insert("hid#mouse#abc".into(), "mouse");
    assert!(t.can_identify(&devices[0], &devices[..1]));
    assert!(!t.can_identify(&devices[0], &devices));
    assert!(!t.can_identify(&devices[1], &devices));
}

#[test]
fn continuous_motion_identifies_the_mouse_even_on_a_combo_receiver() {
    let now = Instant::now();
    let mut t = receiver(now);
    let devices = [
        row("custom:first", "mouse", (1, 3)),
        row("board", "keyboard", (1, 3)),
        row("other", "mouse", (1, 4)),
    ];
    assert_eq!(
        t.active(&devices, now),
        HashSet::from(["custom:first".to_owned()])
    );
    assert!(t.active(&devices, now + FRESH).is_empty());
    assert_eq!(
        t.input_times(&devices, now + Duration::from_secs(12))
            .get("custom:first"),
        Some(&now)
    );
    assert!(t.input_times(&devices, now + SCAN_WAKE).is_empty());
    t.inventory.paths.clear();
    assert!(t.active(&devices, now).is_empty());
}

#[test]
fn ambiguous_same_kind_slots_and_duplicate_physical_products_are_ignored() {
    let now = Instant::now();
    let mut t = receiver(now);
    let mut devices = [row("a", "mouse", (1, 3)), row("b", "mouse", (1, 3))];
    devices[1].connected = true;
    devices[1].percent = 40;
    assert!(t.active(&devices, now).is_empty());
    t.inventory.add(
        "copy",
        "{22222222-1234-1234-1234-123456789ABC}",
        Some((1, 3)),
    );
    assert!(t.active(&devices[..1], now).is_empty());
}

#[test]
fn bluetooth_uses_the_container_and_product_association_is_never_exported() {
    let now = Instant::now();
    let t = receiver(now);
    let bt = Device {
        key: format!("bt:{GROUP}"),
        kind: "mouse".into(),
        connected: false,
        ..Default::default()
    };
    assert!(t.active(std::slice::from_ref(&bt), now).contains(&bt.key));
    let mouse = row("m", "mouse", (1, 3));
    let json = serde_json::to_value(&mouse).unwrap();
    assert!(json.get("inputId").is_none());
    assert!(
        serde_json::from_value::<Device>(json)
            .unwrap()
            .input_id
            .is_none()
    );
}
