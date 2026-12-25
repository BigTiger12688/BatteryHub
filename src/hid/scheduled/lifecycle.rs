//! Virtual monotonic time drives the actual receiver admission/deadline code.
//! A tick counts an opportunity, not a packet sent to the user's hardware.
use super::*;
use crate::{
    idle::PollBudget,
    monitor::{Feed, Monitor},
};

#[test]
fn first_receiver_snapshots_rules_after_lazy_profile_loading() {
    let revision = std::cell::Cell::new(0_u64);
    let capture = || revision.get();
    let first = Some((0x1234, 0xabcd));
    let resolve = |pair| {
        assert_eq!(Some(pair), first);
        revision.set(1);
        false
    };
    assert_eq!(ReceiverSchedule::batch_stamp(None, resolve, capture), 0);
    let stamp = ReceiverSchedule::batch_stamp(first, resolve, capture);
    assert_eq!(stamp, 1);
    revision.set(2);
    assert_ne!(stamp, capture());
}

#[test]
fn foreground_deferral_does_not_spend_the_next_receiver_interval() {
    let mut scheduler = ReceiverSchedule::default();
    let plan = QueryPlan::default();
    let boot = Instant::now();
    let sec = Duration::from_secs(1);
    let period = 3 * sec;
    assert!(scheduler.due("first", boot, period, &plan, false));
    assert!(scheduler.due("second", boot + sec, period, &plan, false));
    // A slow sibling plus a foreground deferral holds the send until t=4.
    let sent = boot + 4 * sec;
    scheduler.dispatched("second", sent);
    assert!(scheduler.due("first", sent, period, &plan, false));
    for ms in [0, 200, 1000, 2999] {
        let now = sent + Duration::from_millis(ms);
        assert!(!scheduler.due("second", now, period, &plan, false));
        assert!(!ReceiverSchedule::wake_due(
            true,
            true,
            scheduler.attempts.get("second"),
            now
        ));
    }
    assert_eq!(
        scheduler.next_due_after(sent, boot + 30 * sec, &plan),
        sent + period
    );
    assert!(scheduler.due("second", sent + period, period, &plan, false));
}

#[test]
fn a_day_of_shared_timer_ticks_keeps_independent_query_counts() {
    let boot = Instant::now();
    let mut scheduler = ReceiverSchedule::default();
    let plan = QueryPlan::default();
    let periods = [3u64, 7, 30, 60, 181, 3600];
    let keys = periods.map(|base| format!("synthetic-{base}"));
    let mut counts = [0u64; 6];
    let day = 86400;
    for sec in 0..day {
        let now = boot + Duration::from_secs(sec);
        for (i, key) in keys.iter().enumerate() {
            let period = Duration::from_secs(periods[i]);
            let admitted = scheduler.due(key, now, period, &plan, false);
            assert_eq!(admitted, sec % periods[i] == 0, "{key} t={sec}");
            if admitted {
                counts[i] += 1;
                if sec % 17 == 0 {
                    scheduler.interrupted(key.clone());
                }
                assert!(!scheduler.due(key, now, period, &plan, false));
            }
        }
        if sec % 113 == 0 {
            assert_eq!(scheduler.unavailable().len(), periods.len());
        }
        let expected = periods.iter().map(|p| sec + p - sec % p).min().unwrap();
        assert_eq!(
            scheduler.next_due_after(now, boot + Duration::from_secs(day + 3600), &plan),
            boot + Duration::from_secs(expected)
        );
    }
    assert_eq!(counts, periods.map(|p| day.div_ceil(p)));
    println!("24h admissions at {periods:?} seconds: {counts:?}");
}

#[test]
fn quiet_receivers_ignore_early_noise_but_do_not_delay_an_urgent_sibling() {
    let mut scheduler = ReceiverSchedule::default();
    let boot = Instant::now();
    let base = Duration::from_secs(5);
    let idle = QueryPlan::resting(&["urgent"]);
    let mut count = [0; 3];
    for tick in 0..3000 {
        let now = boot + Duration::from_millis(tick * 200);
        for (i, key) in ["urgent", "quiet", "hinted"].into_iter().enumerate() {
            let hint = ReceiverSchedule::wake_due(true, i == 2, scheduler.attempts.get(key), now);
            if scheduler.due(key, now, base, &idle, hint) {
                count[i] += 1;
            }
        }
    }
    assert_eq!(count, [120, 20, 120]);
    // USB reinsert, then an interval change. Neither modifies a sibling.
    let now = boot + Duration::from_millis(599500);
    assert!(scheduler.due("hinted", now, base, &idle, true));
    assert!(scheduler.due("urgent", now, Duration::from_secs(8), &idle, false));
    assert!(!scheduler.due("quiet", now, base, &idle, false));
    assert!(!scheduler.due("hinted", now, base, &idle, false));
    println!("600s admissions under 5 Hz hints (urgent, quiet, hinted): {count:?}");
}

#[test]
fn scheduled_monitor_preserves_other_gauges_and_recovers_from_enumeration_failure() {
    let prefix = &SHARED.first().expect("scheduled library").spec.identity;
    let keys = ["one", "two", "three"].map(|suffix| format!("{prefix}sim-{suffix}"));
    let start = Instant::now();
    let t = 1_790_000_000;
    let mut m = Monitor::default();
    let mut schedule = ReceiverSchedule::default();
    let mut rows = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        assert_eq!(Feed::of(key), Feed::Scheduled);
        assert!(schedule.due(
            key,
            start,
            Duration::from_secs(60),
            &QueryPlan::default(),
            false
        ));
        rows.push(Device {
            key: key.clone(),
            percent: [80, 50, 12][i],
            charging: i == 1,
            ..Default::default()
        });
    }
    m.receive(Feed::Scheduled, rows.clone(), t);
    let plan = PollBudget::default().plan(&m, Feed::Scheduled);
    assert!(plan.exempt(&keys[1]) && plan.exempt(&keys[2]));
    assert_eq!(m.minimum(), Some(12));
    for sec in [1, 3, 10, 59] {
        assert!(
            m.receive(Feed::Scheduled, schedule.unavailable(), t + sec)
                .is_empty()
        );
        assert!(
            m.devices
                .iter()
                .all(|d| d.connected && !d.live() && !d.charging && d.cached_at == Some(t))
        );
        assert_eq!(m.minimum(), None);
    }
    for key in &keys {
        assert!(schedule.due(
            key,
            start + Duration::from_secs(60),
            Duration::from_secs(60),
            &plan,
            false
        ));
    }
    rows[2].percent = 8;
    m.receive(Feed::Scheduled, rows, t + 60);
    assert_eq!(m.minimum(), Some(8));
    assert!(m.devices.iter().all(Device::live));
}
