use super::*;

const START: i64 = 1_800_000_000;

fn discharge(h: &mut Habits, now: &mut i64, low: i32, step: usize, seconds: i64) {
    for pct in (low..=80).rev().step_by(step) {
        *now += seconds;
        h.observe(pct, false, *now);
    }
}

fn recharge(h: &mut Habits, now: &mut i64) {
    let low = h.current.as_ref().unwrap().data.low;
    *now += 60;
    h.observe(low, true, *now);
    *now += 600;
    h.observe(low + 3, true, *now);
}

fn trained(count: usize) -> (Habits, i64) {
    let mut h = Habits::default();
    let mut now = START;
    for _ in 0..count {
        discharge(&mut h, &mut now, 20, 1, 600);
        recharge(&mut h, &mut now);
    }
    (h, now)
}

#[test]
fn fine_partial_charges_need_two_independent_confirmed_outcomes() {
    let (mut h, mut now) = trained(2);
    for checked in 0..2 {
        discharge(&mut h, &mut now, 40, 1, 600);
        let l = h.stats(now, 40, true, false);
        assert_eq!(
            (l.required_charges, l.required_tests, l.required_drop),
            (4, 2, 200)
        );
        assert_eq!((l.charges, l.tests), (checked + 2, checked));
        assert!(l.next.is_none());
        // Both checkpoints already exist before the actual outcome.
        assert!(
            h.current
                .as_ref()
                .unwrap()
                .checks
                .iter()
                .all(Option::is_some)
        );
        h = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
        h.sanitize(now);
        for pct in (20..40).rev() {
            now += 600;
            h.observe(pct, false, now);
        }
        now += 60;
        h.observe(20, true, now);
        assert_eq!(h.stats(now, 20, false, false).tests, checked);
        now += 600;
        h.observe(23, true, now);
    }
    discharge(&mut h, &mut now, 60, 1, 600);
    let l = h.stats(now, 60, true, false);
    assert_eq!((l.charges, l.tests, l.recent_tests), (4, 2, 2));
    assert_eq!(
        (l.target, l.charge_drop, l.coverage),
        (Some(20), 240, Some(100.))
    );
    let (lo, hi) = l.next.unwrap();
    assert!((lo..=hi).contains(&((40. * 600. + 60.) / 3600.)));
    assert!(h.stats(now + HOUR + 1, 60, true, false).next.is_none());
    assert!(h.stats(now, 60, false, false).next.is_none());
}

#[test]
fn ordinary_or_inconsistent_discharges_keep_the_longer_training_period() {
    for (low, step) in [(40, 1), (20, 2), (0, 1)] {
        let mut h = Habits::default();
        let mut now = START;
        for _ in 0..4 {
            discharge(&mut h, &mut now, low, step, 600);
            recharge(&mut h, &mut now);
        }
        discharge(&mut h, &mut now, 60, step, 600);
        let l = h.stats(now, 60, true, false);
        assert_eq!((l.required_charges, l.required_tests), (6, 3));
        assert!(l.tests <= 1 && l.next.is_none());
    }
    let (mut h, mut now) = trained(3);
    // The remaining time can land inside the old interval even though the
    // recharge threshold has moved. Do not unlock early on that evidence.
    discharge(&mut h, &mut now, 22, 1, 600);
    now += 180;
    recharge(&mut h, &mut now);
    discharge(&mut h, &mut now, 60, 1, 600);
    let l = h.stats(now, 60, true, false);
    assert_eq!((l.charges, l.tests, l.required_charges), (4, 2, 6));
    assert_eq!(l.coverage, Some(100.));
    assert!(l.next.is_none());

    let (mut h, mut now) = trained(1);
    for pct in (20..=80).rev() {
        now += if pct >= 50 { 400 } else { 800 };
        h.observe(pct, false, now);
    }
    recharge(&mut h, &mut now);
    assert_eq!(h.recent[0].seconds(), h.recent[1].seconds());
    assert_eq!(training_size(&h.recent), TRAIN);
}

#[test]
fn an_early_range_cannot_survive_missing_checks_misses_or_changed_workload() {
    let (trained, end) = trained(4);
    for score in [None, Some((0, false)), Some((11, true))] {
        let (mut h, mut now) = (trained.clone(), end);
        // An older model may lack a frozen prediction for its third cycle.
        h.recent[2].score = score;
        discharge(&mut h, &mut now, 60, 1, 600);
        let l = h.stats(now, 60, true, false);
        assert!(l.next.is_none());
        if score.is_none() {
            assert_eq!((l.tests, l.recent_tests), (1, 1));
            assert!(!l.validation_failed);
        }
    }
    for (step, speed) in [(2, 1200), (1, 690)] {
        let (mut h, mut now) = (trained.clone(), end);
        discharge(&mut h, &mut now, 60, step, speed);
        assert!(h.stats(now, 60, true, false).next.is_none());
    }
    let (mut h, mut now) = (trained, end);
    discharge(&mut h, &mut now, 74, 1, 600);
    for (wait, expected) in [(0, true), (590, true), (920, false)] {
        h.observe(74, false, now + wait);
        assert_eq!(
            h.stats(now + wait, 74, true, false).next.is_some(),
            expected
        );
    }
}

#[test]
fn missing_older_checks_do_not_relax_the_early_workload_guard() {
    let (mut h, mut now) = trained(6);
    h.recent[2].score = None;
    h.recent[3].score = None;
    discharge(&mut h, &mut now, 60, 1, 690);
    let l = h.stats(now, 60, true, false);
    assert_eq!((l.tests, l.required_tests, l.recent_tests), (2, 2, 2));
    assert!(l.next.is_none());
}
