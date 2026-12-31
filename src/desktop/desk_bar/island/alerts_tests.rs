use super::*;

#[test]
fn launch_is_one_greeting_after_all_feeds_then_normal_changes_resume() {
    let (rt, bar, _, now) = alert_desktop();
    let mut island = Island::default();
    rt.guard().demo = false;
    rt.initial_feeds.store(INITIAL_FEEDS, Ordering::Release);
    let devices = std::mem::take(&mut rt.guard().devices);
    island.refresh(&rt, &bar, now);
    for d in devices {
        rt.guard().devices.push(d);
        island.refresh(&rt, &bar, now);
        assert!(!island.ui.pulsing() && island.changes.is_empty());
    }
    for feed in [
        Feed::Scheduled,
        Feed::Standard,
        Feed::Custom,
        Feed::SystemPower,
    ] {
        assert!(rt.first_inventory(feed, crate::desktop::Batch::Inventory));
        assert!(!rt.first_inventory(feed, crate::desktop::Batch::Inventory));
    }
    island.refresh(&rt, &bar, now);
    assert!(island.view.as_ref().unwrap().welcome && island.ui.pulsing());
    island.refresh(&rt, &bar, now + Duration::from_secs(1));
    assert!(island.view.as_ref().unwrap().welcome && island.changes.is_empty());
    rt.guard().devices[0].asleep = true;
    island.refresh(&rt, &bar, now + Duration::from_secs(2));
    assert!(!island.view.as_ref().unwrap().welcome);
    assert!(island.pulse.as_ref().unwrap().status_only());
}

#[test]
fn launch_prioritizes_current_low_devices_without_duplicates_or_greeting() {
    let (rt, bar, _, now) = alert_desktop();
    let mut island = Island::default();
    rt.guard().demo = false;
    low_pair(&rt, &bar, now);
    island.refresh(&rt, &bar, now);
    assert!(!island.view.as_ref().unwrap().welcome);
    assert_eq!(island.alert.as_ref().unwrap().0, 0);
    assert_eq!(island.changes.len(), 1);
    island.advance(now + Duration::from_secs(4));
    assert_eq!(island.alert.as_ref().unwrap().0, 2);
    assert!(island.changes.is_empty());
    let mut m = rt.guard();
    m.devices[0].charging = true;
    m.devices[1].connected = false;
    drop(m);
    let mut island = Island::default();
    island.refresh(&rt, &bar, now);
    assert!(island.view.as_ref().unwrap().welcome);
    assert!(island.changes.is_empty());
}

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

fn launch() -> (Runtime, super::super::Bar, Island, Instant) {
    let (rt, bar, _, now) = alert_desktop();
    rt.guard().demo = false;
    rt.initial_feeds.store(INITIAL_FEEDS, Ordering::Release);
    (rt, bar, Island::default(), now)
}

#[test]
fn startup_keeps_real_transitions_while_other_workers_are_still_scanning() {
    use crate::desktop::Batch;
    for sleep in [true, false] {
        let (rt, bar, mut island, now) = launch();
        rt.guard().devices[0].connected = false; // restored from disk
        island.refresh(&rt, &bar, now);
        assert!(!rt.first_inventory(Feed::Standard, Batch::Passive));
        assert!(!rt.first_inventory(Feed::Standard, Batch::Targeted));
        rt.guard().devices[0].connected = true;
        assert!(rt.first_inventory(Feed::Standard, Batch::Inventory));
        island.refresh(&rt, &bar, now);
        assert!(!island.ui.pulsing());
        {
            let mut m = rt.guard();
            m.devices[0].connected = sleep;
            m.devices[0].asleep = sleep;
        }
        island.refresh(&rt, &bar, now);
        assert!(island.pulse.as_ref().unwrap().status_only());
        {
            let mut m = rt.guard();
            m.devices[0].connected = true;
            m.devices[0].asleep = false;
        }
        island.refresh(&rt, &bar, now);
        assert!(island.pulse.as_ref().is_some_and(|p| !p.status_only()));
        assert!(island.changes.is_empty() && island.starting_until.is_none());
    }
}

#[test]
fn a_late_first_report_is_silent_but_the_following_reconnect_is_real() {
    for low in [true, false] {
        let (rt, bar, mut island, now) = launch();
        let mut host = rt.guard().devices.pop().unwrap();
        host.key = batteryhub::windows_devices::host::KEY.into();
        host.percent = if low { 3 } else { 65 };
        for feed in [Feed::Standard, Feed::Scheduled, Feed::Custom] {
            rt.first_inventory(feed, crate::desktop::Batch::Inventory);
        }
        island.refresh(&rt, &bar, now);
        assert!(!island.ui.pulsing());
        island.refresh(&rt, &bar, now + Duration::from_secs(6));
        assert!(island.view.as_ref().unwrap().welcome);
        let at = now + Duration::from_secs(7);
        rt.guard().devices.push(host);
        rt.first_inventory(Feed::SystemPower, crate::desktop::Batch::Inventory);
        island.refresh(&rt, &bar, at);
        assert_eq!(island.view.as_ref().unwrap().welcome, !low);
        assert_eq!(island.alert.is_some(), low);
        assert_eq!(island.pulse.is_some(), low);
        assert!(island.changes.is_empty());
        rt.guard().devices[1].connected = false;
        island.refresh(&rt, &bar, at);
        assert!(island.pulse.as_ref().unwrap().status_only());
        rt.guard().devices[1].connected = true;
        island.refresh(&rt, &bar, at);
        assert!(!island.pulse.as_ref().unwrap().status_only());
    }
}

#[test]
fn late_activation_does_not_replay_a_launch() {
    let (mut rt, bar, mut island, now) = launch();
    rt.island_at_launch = false;
    rt.initial_feeds.store(0, Ordering::Release);
    island.refresh(&rt, &bar, now);
    assert!(!island.ui.pulsing() && island.starting_until.is_none());
}

#[test]
fn first_inventory_gaps_and_stale_reports_are_not_connections() {
    for fresh_first in [false, true] {
        let (rt, bar, mut island, now) = launch();
        rt.guard().devices[0].poll_deferred = !fresh_first;
        island.refresh(&rt, &bar, now);
        rt.guard().devices[0].poll_deferred = true;
        rt.initial_feeds.store(0, Ordering::Release);
        island.refresh(&rt, &bar, now);
        rt.guard().devices[0].poll_deferred = false;
        island.refresh(&rt, &bar, now + Duration::from_secs(1));
        assert!(island.view.as_ref().unwrap().welcome);
        assert!(island.pulse.is_none() && island.changes.is_empty());
    }
}

#[test]
fn a_held_target_delays_first_lows_but_cannot_replay_stale_notices() {
    for expired in [false, true] {
        let (rt, bar, mut island, now) = launch();
        island.refresh(&rt, &bar, now);
        island.ui.press(Some(Hit::Overview));
        low_pair(&rt, &bar, now);
        rt.initial_feeds.store(0, Ordering::Release);
        island.refresh(&rt, &bar, now);
        assert!(!island.ui.pulsing());
        assert_eq!(island.changes.len(), 2);
        island.ui.release(None);
        island.advance(now + Duration::from_secs(if expired { 120 } else { 1 }));
        assert_eq!(island.ui.pulsing(), !expired);
        assert_eq!(island.changes.len(), usize::from(!expired));
    }
}

#[test]
fn batched_link_changes_emit_only_the_latest_confirmed_state() {
    for sleep in [true, false] {
        for recover in [true, false] {
            let (rt, bar, mut island, now) = alert_desktop();
            {
                let mut m = rt.guard();
                let mut reports = bar.island_links.lock().unwrap();
                let links = &mut reports.history;
                m.devices[0].asleep = sleep;
                m.devices[0].connected = sleep;
                links.record(&m, now, |_| false);
                if recover {
                    m.devices[0].asleep = false;
                    m.devices[0].connected = true;
                }
                links.record(&m, now, |_| false);
                m.devices[1].percent -= 1;
                links.record(&m, now, |_| false);
            }
            island.refresh(&rt, &bar, now);
            assert_eq!(island.pulse.as_ref().unwrap().status_only(), !recover);
            assert!(island.changes.is_empty());
            island.refresh(&rt, &bar, now + Duration::from_secs(5));
            assert!(!island.ui.pulsing());
        }
    }
}

#[test]
fn restored_offline_rows_are_not_new_sleep_or_signal_loss_events() {
    for asleep in [true, false] {
        let (rt, bar, mut island, now) = launch();
        rt.guard().devices[0].connected = false;
        island.refresh(&rt, &bar, now);
        {
            let mut m = rt.guard();
            m.devices[0].connected = asleep;
            m.devices[0].asleep = asleep;
            m.devices[0].radio_silent = !asleep;
        }
        rt.initial_feeds.store(0, Ordering::Release);
        island.refresh(&rt, &bar, now);
        assert!(island.view.as_ref().unwrap().welcome && island.pulse.is_none());
        {
            let mut m = rt.guard();
            m.devices[0].connected = true;
            m.devices[0].asleep = false;
            m.devices[0].radio_silent = false;
        }
        island.refresh(&rt, &bar, now);
        assert!(island.pulse.is_some());
    }
}

#[test]
fn deferred_startup_placeholder_is_silent_until_a_real_inventory() {
    use crate::desktop::Batch;
    let (rt, bar, mut island, now) = launch();
    rt.guard().devices[0].connected = false;
    let mut row = rt.guard().devices[0].clone();
    row.replayed = true;
    row.poll_deferred = true;
    island.refresh(&rt, &bar, now);
    bar.note_inventory(Feed::Standard, Batch::Inventory, true, &[row]);
    rt.initial_feeds.store(0, Ordering::Release);
    island.refresh(&rt, &bar, now);
    bar.note_inventory(Feed::Standard, Batch::Targeted, false, &[]);
    rt.guard().devices[0].connected = true;
    bar.note_inventory(Feed::Standard, Batch::Inventory, false, &rt.guard().devices);
    island.refresh(&rt, &bar, now);
    assert!(island.pulse.is_none());
    rt.guard().devices[0].connected = false;
    island.refresh(&rt, &bar, now);
    rt.guard().devices[0].connected = true;
    island.refresh(&rt, &bar, now);
    assert!(island.pulse.as_ref().is_some_and(|p| !p.status_only()));
}

#[test]
fn merged_links_replace_the_in_flight_label_even_if_the_final_gauge_matches() {
    let (rt, bar, mut island, now) = alert_desktop();
    rt.guard().settings.language = Some("en".to_string());
    rt.guard().settings.island.on_charge = false;
    for (sleep, label) in [(true, "Woke up"), (false, "Connected"), (true, "Woke up")] {
        {
            let mut m = rt.guard();
            let mut reports = bar.island_links.lock().unwrap();
            m.devices[0].asleep = sleep;
            m.devices[0].connected = sleep;
            reports.history.record(&m, now, |_| false);
            m.devices[0].asleep = false;
            m.devices[0].connected = true;
            m.devices[0].charging = false;
            reports.history.record(&m, now, |_| false);
            m.devices[0].charging = true;
            reports.history.record(&m, now, |_| false);
        }
        island.refresh(&rt, &bar, now);
        assert_eq!(island.pulse.as_ref().unwrap().label(), label);
        assert!(island.changes.is_empty());
    }
}

#[test]
fn a_receiver_reconnect_resets_component_charging_history() {
    let (rt, bar, mut island, now) = alert_desktop();
    rt.guard().devices[0].batteries = vec![batteryhub::Component {
        online: true,
        percent: 65,
        name: "Left".into(),
        charging: true,
        ..Default::default()
    }];
    island.refresh(&rt, &bar, now);
    {
        let mut m = rt.guard();
        let mut reports = bar.island_links.lock().unwrap();
        m.devices[0].connected = false;
        reports.history.record(&m, now, |_| false);
        m.devices[0].connected = true;
        m.devices[0].batteries[0].charging = false;
        reports.history.record(&m, now, |_| false);
    }
    island.refresh(&rt, &bar, now);
    assert!(island.pulse.is_some() && island.changes.is_empty());
}

#[test]
fn queued_notices_do_not_outlive_a_press_across_the_end_of_a_slot() {
    let (rt, bar, mut island, now) = alert_desktop();
    low_pair(&rt, &bar, now);
    island.refresh(&rt, &bar, now);
    island.ui.press(Some(Hit::Overview));
    island.advance(now + Duration::from_secs(4));
    island.ui.release(None);
    island.advance(now + Duration::from_secs(120));
    assert!(!island.ui.pulsing() && island.changes.is_empty());
}

#[test]
fn release_during_refresh_preserves_an_entire_valid_batch() {
    let (rt, bar, mut island, now) = alert_desktop();
    island.ui.press(Some(Hit::Overview));
    low_pair(&rt, &bar, now);
    island.refresh(&rt, &bar, now);
    island.ui.release(None);
    island.refresh(&rt, &bar, now + Duration::from_secs(1));
    island.refresh(&rt, &bar, now + Duration::from_secs(5));
    assert_eq!(island.alert.as_ref().unwrap().0, 2);
}

#[test]
fn startup_uses_live_selected_low_cells_only_and_does_not_repeat_them() {
    let (rt, bar, mut island, now) = launch();
    {
        let mut m = rt.guard();
        m.devices[1].percent = 1;
        m.settings.island.devices = Some(vec![m.devices[0].key.clone()]);
        m.devices[0].batteries = ["Left", "Right", "Case"]
            .into_iter()
            .enumerate()
            .map(|(i, name)| batteryhub::Component {
                name: name.into(),
                percent: [15, 2, 1][i],
                online: true,
                charging: i == 2,
                ..Default::default()
            })
            .collect();
    }
    island.refresh(&rt, &bar, now);
    assert_eq!(island.alert.as_ref().unwrap().0, 0);
    assert_eq!(island.changes.len(), 1);
    island.advance(now + Duration::from_secs(4));
    assert_eq!(island.alert.as_ref().unwrap().0, 2);
    rt.initial_feeds.store(0, Ordering::Release);
    island.refresh(&rt, &bar, now + Duration::from_secs(9));
    assert!(!island.ui.pulsing() && island.changes.is_empty());
    assert!(!island.view.as_ref().unwrap().welcome);
}

#[test]
fn startup_respects_mutes_and_never_relabels_stale_lows_as_live() {
    for scenario in 0..5 {
        let (rt, bar, mut island, now) = launch();
        {
            let mut m = rt.guard();
            m.devices[0].percent = 2;
            let key = m.devices[0].key.clone();
            match scenario {
                0 => m.settings.island.on_low = false,
                1 => m.settings.low_alerts = false,
                2 => m.settings.edit(&key).levels = Some([0; 3]),
                3 => m.devices[0].cached_at = Some(1),
                _ => m.devices[0].replayed = true,
            }
        }
        rt.initial_feeds.store(0, Ordering::Release);
        island.refresh(&rt, &bar, now);
        assert!(island.view.as_ref().unwrap().welcome, "case {scenario}");
        assert!(island.pulse.is_none() && island.changes.is_empty());
    }
}
