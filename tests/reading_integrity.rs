use batteryhub::{
    Component, Device,
    alerts::{Alert, fully_charged},
    monitor::Monitor,
};
const T: i64 = 1800000000;
fn dev(id: &str, p: i32, c: bool) -> Device {
    Device {
        key: "probe".into(),
        name: "anonymous".into(),
        battery_identity: Some(format!("0001:0002:s={id}")),
        percent: p,
        charging: c,
        ..Default::default()
    }
}
fn part(name: &str, p: i32, charging: bool, full: bool) -> Component {
    Component {
        name: name.into(),
        percent: p,
        charging,
        full,
        full_signal: true,
        ..Default::default()
    }
}
#[test]
fn replacements_have_independent_alerts() {
    let mut m = Monitor::default();
    for (i, (id, p, c, full, expected)) in [
        ("a", 12, false, false, Some(Alert::Low)),
        ("b", 12, false, false, Some(Alert::Low)),
        ("b", 12, false, false, None),
        ("c", 90, true, false, None),
        ("d", 100, false, true, None),
    ]
    .into_iter()
    .enumerate()
    {
        let mut d = dev(id, p, c);
        d.full = full;
        d.full_signal = full;
        let res = m.accept(vec![d], T + i as i64 * 100);
        assert_eq!(res.first().map(|v| v.1), expected);
    }
}
#[test]
fn restart_charge_estimate_after_reset() {
    let mut m = Monitor::default();
    for (sec, p) in [
        (0, 30),
        (300, 35),
        (600, 40),
        (900, 45),
        (1200, 50),
        (1500, 55),
    ] {
        m.accept(vec![dev("a", p, true)], T + sec);
    }
    assert_eq!(m.forecast(&m.devices[0], T + 1500).to_full, Some(45));
    m.reset_learning("probe");
    for (sec, p, minutes) in [(1800, 60, None), (2100, 65, None), (2400, 70, Some(30))] {
        m.accept(vec![dev("a", p, true)], T + sec);
        assert_eq!(m.forecast(&m.devices[0], T + sec).to_full, minutes);
    }
}
#[test]
fn completion_is_independent_of_part_order() {
    for rev in [false, true] {
        let mut m = Monitor::default();
        let mut d = dev("x", 97, false);
        d.batteries = vec![part("A", 97, false, true), part("B", 97, false, false)];
        if rev {
            d.batteries.reverse();
        }
        m.accept(vec![d.clone()], T);
        let row = &m.devices[0];
        assert!(!fully_charged(row));
        assert!(!row.full);
        for c in &mut d.batteries {
            c.full = true;
        }
        m.accept(vec![d], T + 60);
        let row = &m.devices[0];
        assert!(fully_charged(row));
        assert!(row.full);
        assert_eq!(m.forecast(row, T + 60).to_full, Some(0));
    }
}
#[test]
fn one_cell_does_not_complete_a_group_charge() {
    let mut m = Monitor::default();
    for (dt, p, c, full) in [
        (0, 88, true, false),
        (300, 94, true, false),
        (600, 97, false, true),
    ] {
        let mut d = dev("x", p, c);
        d.batteries = vec![part("A", p, c, full), part("B", 99, true, false)];
        m.accept(vec![d], T + dt);
    }
    let d = &m.devices[0];
    let sessions = m.history.summary(d, T + 600, 1).sessions;
    assert!(!sessions[0].completed && sessions[0].active);
    let mut all = dev("x", 97, false);
    all.batteries = vec![part("A", 97, false, true), part("B", 100, false, true)];
    m.accept(vec![all], T + 900);
    let done = m.history.summary(&m.devices[0], T + 900, 1).sessions;
    assert_eq!(done.len(), 1);
    assert!(done[0].completed && !done[0].active);
}
#[test]
fn missing_reports_never_resurrect_part_flags() {
    let mut m = Monitor::default();
    let mut d = dev("x", 100, true);
    d.full = true;
    d.millivolts = 4200;
    d.grace_sec = 1800;
    d.batteries = vec![part("unit", 100, true, true)];
    m.accept(vec![d], T);
    for dt in [10, 15, 80, 90] {
        m.accept(vec![], T + dt);
        let d = &m.devices[0];
        assert!(!d.live() && !d.full && !d.charging);
        assert_eq!(d.millivolts, 0);
        assert_eq!(d.cached_at, Some(T));
        assert!(
            d.batteries
                .iter()
                .all(|b| !b.online && !b.full && !b.charging)
        );
    }
}
#[test]
fn new_report_beats_scheduler_replay_in_either_order() {
    for rev in [true, false] {
        let mut m = Monitor::default();
        m.accept(vec![dev("x", 60, false)], T);
        let mut old = dev("x", 60, false);
        old.replayed = true;
        let fresh = dev("x", 5, false);
        let mut rows = vec![old, fresh];
        if rev {
            rows.reverse();
        }
        let notices = m.accept(rows, T + 10);
        assert_eq!(m.devices[0].percent, 5);
        assert_eq!(notices[0].1, Alert::Emergency);
    }
}
#[test]
fn isolated_voltage_dip_after_a_held_raw_step() {
    for id in [(0x3554, 0xfb56), (0x391d, 0x1005)] {
        for gap in [5, 59, 61, 102, 601] {
            let mut m = Monitor::default();
            for (dt, p, mv) in [
                (0, 65, 4036),
                (10, 60, 4040),
                (10 + gap, 60, 3977),
                (15 + gap, 60, 4036),
            ] {
                let mut d = dev("a", p, false);
                d.input_id = Some(id);
                d.millivolts = mv;
                m.accept(vec![d], T + dt);
                assert_eq!(m.devices[0].percent, 84, "gap {gap}, time {dt}");
            }
            for dt in [20, 90] {
                let mut d = dev("a", 60, false);
                d.input_id = Some(id);
                d.millivolts = 3977;
                m.accept(vec![d], T + gap + dt);
            }
            assert_eq!(m.devices[0].percent, 69);
            let mut d = dev("a", 5, false);
            d.input_id = Some(id);
            d.millivolts = 3420;
            d.low_signal = true;
            assert!(!m.accept(vec![d], T + gap + 100).is_empty());
            assert!(m.devices[0].percent <= 5);
        }
    }
}
