use super::*;

const GROUP: &str = "{12345678-1234-1234-1234-123456789ABC}";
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
