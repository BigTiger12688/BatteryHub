use super::*;

const GROUP: &str = "{12345678-1234-1234-1234-123456789ABC}";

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
