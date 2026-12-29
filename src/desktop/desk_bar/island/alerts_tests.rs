use super::*;

fn alert_desktop() -> (Runtime, super::super::Bar, Island, Instant) {
    let mut m = batteryhub::monitor::Monitor::default();
    m.demo = true;
    m.devices = batteryhub::demo();
    m.devices.truncate(2);
    m.settings.island.enabled = true;
    m.settings.island.duration_sec = 4;
    m.settings.island.on_sleep = true;
    m.settings.island.on_low = true;
    m.settings.low_alerts = true;
    for d in &mut m.devices {
        d.connected = true;
        d.asleep = false;
        d.percent = 65;
        d.charging = false;
        d.batteries.clear();
    }
    let now = Instant::now();
    let rt = crate::desktop::desktop_runtime(m, false);
    let bar = super::super::Bar::default();
    let mut island = Island::default();
    island.refresh(&rt, &bar, now);
    (rt, bar, island, now)
}

#[test]
fn a_status_during_a_pressed_target_waits_for_release_without_retargeting() {
    let (rt, bar, mut island, now) = alert_desktop();
    island.ui.press(Some(Hit::Overview));
    rt.guard().devices[0].asleep = true;
    island.refresh(&rt, &bar, now);
    assert!(!island.ui.pulsing());
    assert_eq!(island.changes.len(), 1);
    assert_eq!(island.ui.release(None), None);
    island.advance(now + Duration::from_millis(120));
    assert!(island.ui.pulsing());
    assert!(island.changes.is_empty());
}

fn low_pair(rt: &Runtime, bar: &super::super::Bar, now: Instant) {
    use crate::desktop::battery_alerts::Notice;
    use batteryhub::alerts::Alert;
    let mut m = rt.guard();
    m.devices[0].percent = 15;
    m.devices[1].percent = 2;
    let notices = [
        Notice::new("en", &m.settings, &m.devices[0], Alert::Low),
        Notice::new("en", &m.settings, &m.devices[1], Alert::Emergency),
    ];
    assert!(super::super::stage_notices(bar, &m.settings, &notices, now));
}

#[test]
fn simultaneous_island_alerts_keep_each_device_and_show_the_most_urgent_first() {
    let (rt, bar, mut island, now) = alert_desktop();
    low_pair(&rt, &bar, now);
    island.refresh(&rt, &bar, now);
    assert_eq!(island.alert.as_ref().map(|a| a.0), Some(0));
    assert_eq!(island.changes.len(), 1);
    let first = island.pulse.clone().unwrap();
    island.advance(now + Duration::from_secs(4));
    assert_eq!(island.alert.as_ref().map(|a| a.0), Some(2));
    assert!(!island.pulse.as_ref().unwrap().same_source(&first));
    assert!(island.changes.is_empty());
}

#[test]
fn a_deferred_low_warning_is_rechecked_when_power_or_settings_change() {
    for i in 0..4 {
        let (rt, bar, mut island, now) = alert_desktop();
        {
            let mut m = rt.guard();
            m.settings.island.on_charge = false;
            m.settings.island.on_connect = false;
        }
        island.refresh(&rt, &bar, now);
        low_pair(&rt, &bar, now);
        island.refresh(&rt, &bar, now);
        assert_eq!(island.changes.len(), 1);
        {
            let mut m = rt.guard();
            let key = m.devices[0].key.clone();
            match i {
                0 => m.devices[0].charging = true,
                1 => m.devices[0].connected = false,
                2 => m.settings.edit(&key).levels = Some([0; 3]),
                _ => m.devices[0].percent = 52,
            }
        }
        island.refresh(&rt, &bar, now + Duration::from_secs(1));
        assert!(island.changes.is_empty(), "case {i}");
        island.advance(now + Duration::from_secs(4));
        assert!(!island.ui.pulsing());
    }
}

#[test]
fn suspended_ui_never_replays_old_island_alerts_or_loses_a_fresh_input() {
    let (rt, bar, mut island, now) = alert_desktop();
    low_pair(&rt, &bar, now);
    island.refresh(&rt, &bar, now);
    assert_eq!(island.changes.len(), 1);
    let awake = now + Duration::from_secs(120);
    island.advance(awake);
    assert!(!island.ui.pulsing() && island.changes.is_empty());
    low_pair(&rt, &bar, now);
    island.refresh(&rt, &bar, awake);
    assert!(!island.ui.pulsing() && island.changes.is_empty());
    low_pair(&rt, &bar, awake);
    island.refresh(&rt, &bar, awake);
    assert_eq!(island.alert.as_ref().map(|a| a.0), Some(0));
    assert_eq!(island.changes.len(), 1);
}

#[test]
fn equal_severity_for_two_cells_survives_coalescing_and_never_restarts_the_first() {
    use crate::desktop::battery_alerts::Notice;
    use batteryhub::alerts::{Alert, part_reading};
    let (rt, bar, mut island, now) = alert_desktop();
    {
        let mut m = rt.guard();
        m.devices[0].batteries = ["Left", "Right"]
            .into_iter()
            .map(|part| batteryhub::Component {
                name: part.to_owned(),
                percent: 15,
                online: true,
                ..Default::default()
            })
            .collect();
    }
    let stage = |time| {
        let m = rt.guard();
        let d = &m.devices[0];
        for cell in &d.batteries {
            let n = Notice::new("en", &m.settings, &part_reading(d, cell), Alert::Low);
            super::super::stage_notices(&bar, &m.settings, &[n], time);
        }
    };
    stage(now);
    stage(now);
    island.refresh(&rt, &bar, now);
    let first = island.pulse.clone().unwrap();
    assert_eq!(island.changes.len(), 1);
    stage(now + Duration::from_secs(2));
    island.refresh(&rt, &bar, now + Duration::from_secs(2));
    assert_eq!(island.changes.len(), 1);
    assert_eq!(island.pulse.as_ref(), Some(&first));
    island.advance(now + Duration::from_secs(4));
    assert!(!island.pulse.as_ref().unwrap().same_source(&first));
    assert!(island.changes.is_empty());
    island.advance(now + Duration::from_secs(8));
    assert!(!island.ui.pulsing());
}

fn stage_one(rt: &Runtime, bar: &super::super::Bar, now: Instant, i: usize, level: i32) {
    use crate::desktop::battery_alerts::Notice;
    use batteryhub::alerts::Alert;
    let mut m = rt.guard();
    m.devices[i].percent = level;
    let alert = if level <= 5 {
        Alert::Emergency
    } else {
        Alert::Low
    };
    let notice = Notice::new("en", &m.settings, &m.devices[i], alert);
    assert!(super::super::stage_notices(
        bar,
        &m.settings,
        &[notice],
        now
    ));
}

#[test]
fn an_urgent_second_device_interrupts_but_does_not_erase_the_first() {
    let (rt, bar, mut island, now) = alert_desktop();
    stage_one(&rt, &bar, now, 0, 15);
    island.refresh(&rt, &bar, now);
    let first = island.pulse.clone().unwrap();
    let urgent = now + Duration::from_secs(1);
    stage_one(&rt, &bar, urgent, 1, 2);
    island.refresh(&rt, &bar, urgent);
    assert_eq!(island.alert.as_ref().map(|a| a.0), Some(0));
    assert_eq!(island.changes.len(), 1);
    island.advance(urgent + Duration::from_secs(4));
    assert!(island.ui.pulsing());
    assert_eq!(island.pulse.as_ref(), Some(&first));
    // A resumed card uses its original remaining time.
    island.advance(now + Duration::from_secs(8));
    assert!(!island.ui.pulsing() && island.changes.is_empty());
}

#[test]
fn changing_an_island_preference_does_not_swallow_simultaneous_live_notices() {
    let (rt, bar, mut island, now) = alert_desktop();
    rt.guard().settings.island.opacity = 73;
    low_pair(&rt, &bar, now);
    island.refresh(&rt, &bar, now);
    assert!(island.ui.pulsing());
    assert_eq!(island.changes.len(), 1);
    rt.guard().settings.island.on_low = false;
    island.refresh(&rt, &bar, now);
    assert!(!island.ui.pulsing() && island.changes.is_empty());
}

#[test]
fn an_interrupted_alert_cannot_outlive_recovery_or_a_new_severity() {
    for same_device in [false, true] {
        let (rt, bar, mut island, now) = alert_desktop();
        rt.guard().settings.island.on_charge = false;
        stage_one(&rt, &bar, now, 0, 15);
        island.refresh(&rt, &bar, now);
        let urgent = now + Duration::from_secs(1);
        stage_one(&rt, &bar, urgent, usize::from(!same_device), 2);
        island.refresh(&rt, &bar, urgent);
        if !same_device {
            assert_eq!(island.changes.len(), 1);
            rt.guard().devices[0].charging = true;
            island.refresh(&rt, &bar, urgent + Duration::from_secs(1));
        }
        assert_eq!(island.alert.as_ref().map(|a| a.0), Some(0));
        assert!(island.changes.is_empty());
        island.advance(urgent + Duration::from_secs(4));
        assert!(!island.ui.pulsing());
    }
}

#[test]
fn a_style_edit_keeps_status_deadlines_but_discards_old_clicks() {
    let (rt, bar, mut island, now) = alert_desktop();
    island.ui.press(Some(Hit::Overview));
    {
        let mut m = rt.guard();
        m.devices[0].asleep = true;
        m.settings.island.opacity = 71;
    }
    island.refresh(&rt, &bar, now);
    assert!(island.ui.pulsing());
    assert_eq!(island.ui.release(Some(Hit::Overview)), None);
    rt.guard().settings.island.inset = 27;
    island.refresh(&rt, &bar, now + Duration::from_secs(2));
    assert!(island.ui.pulsing() && island.changes.is_empty());
    island.advance(now + Duration::from_secs(4));
    assert!(!island.ui.pulsing());
}

#[test]
fn rebuilding_the_island_surface_preserves_active_and_queued_notices_only_while_live() {
    let (rt, bar, mut island, now) = alert_desktop();
    low_pair(&rt, &bar, now);
    island.refresh(&rt, &bar, now);
    let first = island.pulse.clone().unwrap();
    island.ui.enter(now, Some(40));
    island.ui.press(Some(Hit::Toggle));
    island.pending = Some(Hit::Settings);
    island.display_changed();
    assert!(island.ui.pulsing() && island.ui.release(Some(Hit::Toggle)).is_none());
    assert!(!island.ui.inside && island.pending.is_none());
    assert_eq!(island.pulse.as_ref(), Some(&first));
    assert_eq!(island.changes.len(), 1);
    island.refresh(&rt, &bar, now + Duration::from_secs(3));
    island.advance(now + Duration::from_secs(4));
    assert!(!island.pulse.as_ref().unwrap().same_source(&first));
    assert!(island.changes.is_empty());
    // Reconnecting the display must never renew an alert's original deadline.
    island.display_changed();
    island.refresh(&rt, &bar, now + Duration::from_secs(7));
    island.advance(now + Duration::from_secs(8));
    assert!(!island.ui.pulsing());
}

#[test]
fn topology_retry_cannot_revive_a_resolved_or_suspended_notification() {
    for sleep in [false, true] {
        let (rt, bar, mut island, now) = alert_desktop();
        low_pair(&rt, &bar, now);
        island.refresh(&rt, &bar, now);
        island.display_changed();
        if !sleep {
            for d in &mut rt.guard().devices {
                d.percent = 90;
            }
        }
        let at = now + Duration::from_secs(if sleep { 30 } else { 1 });
        island.refresh(&rt, &bar, at);
        island.advance(at);
        assert!(!island.ui.pulsing() && island.changes.is_empty());
    }
}
