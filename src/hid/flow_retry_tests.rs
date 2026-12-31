//! Scripted, collection-local HID input with a monotonic clock. No OS handles.
use super::*;
use crate::{
    Device,
    energy::{PowerPolicy, RetryMode},
    hid::engine,
};
use std::{cell::RefCell, collections::VecDeque};

type Event = (u64, Option<Vec<u8>>);

struct Script {
    epoch: Instant,
    elapsed: Cell<u64>,
    inventory_end: Option<u64>,
    activity: Option<bool>,
    replies: RefCell<VecDeque<Event>>,
    sent: RefCell<Vec<(u64, Vec<u8>)>>,
}
impl Script {
    fn new(replies: impl IntoIterator<Item = Event>) -> Self {
        Self {
            epoch: Instant::now(),
            elapsed: Cell::new(0),
            inventory_end: None,
            activity: None,
            replies: RefCell::new(replies.into_iter().collect()),
            sent: RefCell::default(),
        }
    }
    fn times(&self) -> Vec<u64> {
        self.sent.borrow().iter().map(|(t, _)| *t).collect()
    }
    fn execute(&self, f: &Flow) -> Option<Device> {
        self.scheduled(f, None)
    }
    fn scheduled(&self, f: &Flow, state: Option<&Mutex<Observations>>) -> Option<Device> {
        let output = Output::new(f, self, state);
        f.execute_in(
            None,
            0,
            || self.now(),
            |s, q, a, test| {
                if s.confirm.is_some() {
                    return output.confirm(s, q, test);
                }
                let mut frame = q.to_vec();
                if s.pad_output {
                    frame.resize(64, 0);
                }
                output.exchange(s, &frame, a, test)
            },
        )
    }
}
impl Wire for Script {
    fn now(&self) -> Instant {
        self.epoch + Duration::from_millis(self.elapsed.get())
    }
    fn inventory_wait(&self, requested: Duration) -> Duration {
        let left = self.inventory_end.map_or(requested, |end| {
            requested.min(Duration::from_millis(
                end.saturating_sub(self.elapsed.get()),
            ))
        });
        traffic::inventory_wait(left)
    }
    fn input_activity(&self) -> Option<bool> {
        self.activity
    }
    fn sleep(&self, d: Duration) {
        self.elapsed.set(self.elapsed.get() + d.as_millis() as u64);
    }
    fn submit(&self, q: &[u8]) -> Option<()> {
        traffic::io(true).then_some(())?;
        self.sent
            .borrow_mut()
            .push((self.elapsed.get(), q.to_vec()));
        Some(())
    }
    fn receive(&self, buf: &mut [u8], ms: i32) -> Option<usize> {
        let now = self.elapsed.get();
        let until = now + u64::try_from(ms).unwrap();
        let mut replies = self.replies.borrow_mut();
        if replies.front().is_some_and(|(t, _)| *t <= until) {
            let (t, r) = replies.pop_front().unwrap();
            self.elapsed.set(t.max(now));
            let bytes = r?;
            buf[..bytes.len()].copy_from_slice(&bytes);
            Some(bytes.len())
        } else {
            self.elapsed.set(until);
            Some(0)
        }
    }
}
fn flow(id: &str) -> Flow {
    engine::BASE.configs.load(id).unwrap().flows[0].clone()
}
fn mchose(percent: u8) -> Vec<u8> {
    let mut r = vec![0; 23];
    r[..10].copy_from_slice(&[77, 1, 1, 14, 0, 9, 0, 0, 55, 56]);
    r[18] = 1;
    r[20] = percent;
    r[22] = r[2..22].iter().fold(0, |v, &b| v ^ b);
    r
}
fn diagnostics(key: &str, sample: Option<&Device>) -> serde_json::Value {
    traffic::finish_device(Some(key), sample);
    let report = serde_json::to_value(traffic::snapshot(key).unwrap()).unwrap();
    traffic::forget(Some(key));
    report
}

#[test]
fn output_deadline_includes_delays_and_all_previous_attempts() {
    for id in ["3837:101D", "3837:4031"] {
        let config = engine::BASE.configs.load(id).unwrap();
        for f in &config.flows {
            let wire = Script::new([(1001, Some(mchose(71)))]);
            assert!(wire.execute(f).is_none());
            assert_eq!(wire.times(), [0, 550], "{id}");
            assert_eq!(wire.elapsed.get(), 1000);
            assert_eq!(wire.sent.borrow()[0].1.len(), 64);
        }
    }
    let mut f = flow("046D:B01C");
    f.deadline_ms = Some(600);
    let mut first = f.steps[0].request.clone();
    first[4] = 6;
    let wire = Script::new([(450, Some(first))]);
    assert!(wire.execute(&f).is_none());
    assert_eq!(wire.times(), [0, 450]);
    assert_eq!(wire.elapsed.get(), 600);
}

#[test]
fn delayed_valid_packet_cancels_only_the_same_request_in_both_modes() {
    let f = flow("3837:101D");
    let key = "test:flow:late";
    for retry_mode in [RetryMode::Adaptive, RetryMode::Configured] {
        for (at, sent) in [(510, vec![0]), (975, vec![0, 550])] {
            let _guard = traffic::known(
                (12, 117),
                key,
                PowerPolicy {
                    retry_mode,
                    ..Default::default()
                },
            );
            let mut bad = mchose(31);
            bad[22] ^= 1;
            let wire = Script::new([
                (448, Some(bad)),
                (465, Some(mchose(255))),
                (at, Some(mchose(71))),
            ]);
            let d = wire.execute(&f).unwrap();
            assert_eq!(d.percent, 71);
            assert_eq!(wire.times(), sent);
            let diag = diagnostics(key, Some(&d));
            assert_eq!(diag["lateReplies"], 1);
            assert_eq!(diag["retries"], sent.len() - 1);
            assert_eq!(diag["sends"], sent.len());
        }
    }
    let _guard = traffic::known((12, 117), key, Default::default());
    let wire = Script::new([(460, Some(mchose(255))), (540, Some(vec![9, 60]))]);
    assert!(wire.execute(&f).is_none());
    assert_eq!(wire.times(), [0, 550]);
    assert_eq!(diagnostics(key, None)["lateReplies"], 0);
}

#[test]
fn no_gap_borrows_time_and_respects_game_and_disabled_windows() {
    let f = flow("0C45:FEFC");
    let key = "test:flow:no-gap";
    for (limit, extra, game, second) in [
        (125, 0, false, 825),
        (0, 0, false, 750),
        (125, 300, true, 750),
        (0, 120, false, 870),
    ] {
        let policy = PowerPolicy {
            late_reply_ms: limit,
            first_reply_extra_ms: extra,
            ..Default::default()
        };
        traffic::cadence(key, Duration::from_secs(5));
        traffic::priority(
            key,
            false,
            false,
            policy,
            game.then_some(crate::idle::GamePerformance::Balanced),
        );
        let _guard = traffic::known((12, 118), key, policy);
        let wire = Script::new([]);
        assert!(wire.execute(&f).is_none());
        assert_eq!(wire.times(), [0, second]);
        assert_eq!(wire.elapsed.get(), 1500);
        assert_eq!(diagnostics(key, None)["retries"], 1);
    }
}

#[test]
fn first_reply_extension_uses_only_the_second_window_and_validated_frames() {
    let key = "test:flow:first-extra";
    let policy = PowerPolicy {
        first_reply_extra_ms: 300,
        retry_mode: RetryMode::Configured,
        ..Default::default()
    };
    // The 750 ms retry contributes at most 250 ms, including the normal
    // 75 ms drain. The other flow already listens for 125 ms during its gap.
    for (id, second, end, extra) in [
        ("0C45:FEFC", 1000, 1500, 175),
        ("3837:101D", 558, 1000, 8),
        ("413D:2131", 850, 1700, 0),
    ] {
        let _guard = traffic::known((12, 123), key, policy);
        let wire = Script::new([]);
        assert!(wire.execute(&flow(id)).is_none());
        assert_eq!(wire.times(), [0, second], "{id}");
        assert_eq!(wire.elapsed.get(), end, "{id}");
        let diag = diagnostics(key, None);
        let stage = &diag["stages"][0];
        assert_eq!(stage["stage"], "measurement");
        assert_eq!(stage["firstReplyExtraMs"], extra);
        assert_eq!(stage["firstTimeouts"], 1);
        assert_eq!(stage["retries"], 1);
        assert_eq!(stage["firstResponses"], 0);
    }
    {
        let mut short = flow("0C45:FEFC");
        short.deadline_ms = Some(810);
        let _guard = traffic::known((12, 123), key, policy);
        let wire = Script::new([]);
        assert!(wire.execute(&short).is_none());
        // Just 60 ms remain after the initial 750 ms wait.
        assert_eq!(wire.times(), [0, 770]);
        assert_eq!(wire.elapsed.get(), 810);
        assert_eq!(diagnostics(key, None)["stages"][0]["firstReplyExtraMs"], 14);
    }
    let _guard = traffic::known((12, 123), key, policy);
    let wire = Script::new([(552, Some(mchose(255))), (557, Some(mchose(47)))]);
    let d = wire.execute(&flow("3837:101D")).unwrap();
    assert_eq!(d.percent, 47);
    assert_eq!(wire.times(), [0]);
    let diag = diagnostics(key, Some(&d));
    let stage = &diag["stages"][0];
    assert_eq!(stage["firstResponses"], 1);
    assert_eq!(stage["lateReplies"], 1);
    assert_eq!(stage["retries"], 0);
}

#[test]
fn retry_extension_reserves_both_delays_before_borrowing_from_a_short_scan() {
    let key = "test:flow:short-scan";
    let mut f = flow("3837:101D");
    f.steps[0].attempts = 2;
    f.steps[0].repeat_delay = Some(90);
    // First wait 400 ms, gap 150 ms, settling 90 ms. Only 60 ms of a
    // 700 ms scan are available for the second response, even though the
    // flow itself has a 1000 ms deadline.
    for (late, extra) in [(0, 20_u64), (10, 10), (125, 0)] {
        let policy = PowerPolicy {
            late_reply_ms: late,
            first_reply_extra_ms: 300,
            ..Default::default()
        };
        let _guard = traffic::known((12, 124), key, policy);
        let mut wire = Script::new([(680, Some(mchose(47)))]);
        wire.inventory_end = Some(700);
        let sample = wire.execute(&f).unwrap();
        assert_eq!(sample.percent, 47);
        assert_eq!(wire.times(), [0, 550 + extra]);
        assert_eq!(wire.elapsed.get(), 680);
        let diag = diagnostics(key, Some(&sample));
        let stage = &diag["stages"][0];
        assert_eq!(stage["firstReplyExtraMs"], extra);
        assert_eq!(stage["retries"], 1);
    }
    let mut f = flow("0C45:FEFC");
    f.steps[0].repeat_delay = Some(60);
    f.deadline_ms = Some(870);
    let policy = PowerPolicy {
        late_reply_ms: 0,
        first_reply_extra_ms: 300,
        ..Default::default()
    };
    let _guard = traffic::known((12, 124), key, policy);
    let wire = Script::new([]);
    assert!(wire.execute(&f).is_none());
    assert_eq!(wire.times(), [0, 770]);
    assert_eq!(wire.elapsed.get(), 870);
    assert_eq!(diagnostics(key, None)["stages"][0]["firstReplyExtraMs"], 20);
}

#[test]
fn detached_handle_and_expired_inventory_cannot_resend_or_invent_a_sample() {
    let f = flow("3837:101D");
    let key = "test:flow:detach";
    for at in [40, 480] {
        let _guard = traffic::known((12, 119), key, Default::default());
        let wire = Script::new([(at, None), (590, Some(mchose(88)))]);
        assert!(wire.execute(&f).is_none());
        assert_eq!(wire.times(), [0]);
        assert_eq!(diagnostics(key, None)["retries"], 0);
    }
    traffic::test_expiry(|expire| {
        let wire = Script::new([]);
        let output = Output::new(&f, &wire, None);
        let result = f.execute(|s, q, a, test| {
            let r = output.exchange(s, q, a, test);
            expire();
            r
        });
        assert!(result.is_none());
        assert_eq!(wire.times(), [0]);
    });
}

#[test]
fn atk_retry_is_a_single_fixed_substitution_and_feature_commands_stay_separate() {
    let f = flow("413D:2131");
    assert!(f.valid() && f.compatible(&f) && !f.repeatable_output());
    let s = &f.steps[0];
    let (_, alternate) = s.retry_query.as_ref().unwrap();
    let mut answer = vec![0; 20];
    answer[..5].copy_from_slice(&[129, 249, 0, 0, 15]);
    answer[13] = 0x60;
    let early = Script::new([(60, Some(answer.clone()))]);
    assert_eq!(early.execute(&f).unwrap().percent, 33);
    assert_eq!(early.times(), [0]);
    let wire = Script::new([(880, Some(answer))]);
    assert_eq!(wire.execute(&f).unwrap().percent, 33);
    assert_eq!(
        *wire.sent.borrow(),
        [(0, s.request.clone()), (850, alternate.clone())]
    );
    for idx in [0, 6, 63] {
        let mut bad = f.clone();
        bad.steps[0].retry_query.as_mut().unwrap().1[idx] ^= 1;
        assert!(!bad.compatible(&f));
    }
    let mut bad = f.clone();
    bad.steps[0].retry_query.as_mut().unwrap().1.pop();
    assert!(!bad.valid() && !bad.compatible(&f));
    let mut bad = f.clone();
    bad.steps[0].retry_query.as_mut().unwrap().0 = 0;
    assert!(!bad.valid() && !bad.compatible(&f));
    for id in ["372E:1015", "2023:F013"] {
        let f = flow(id);
        assert!(f.valid() && f.compatible(&f));
        f.execute(|step, q, _, _| {
            assert_eq!(q, step.request);
            None
        });
    }
}

#[test]
fn no_reuse_across_steps_handshakes_or_refreshed_sequences() {
    for id in [
        "046D:B01C",
        "1532:053A",
        "03F0:06BF",
        "17EF:614B",
        "38B1:3411",
    ] {
        assert!(!flow(id).repeatable_output(), "{id}");
    }
    let f = flow("17EF:614B");
    let mut first = vec![0; 10];
    let device = f.execute(|_, q, attempt, test| {
        let mut frame = vec![0; 10];
        frame[..q.len()].copy_from_slice(q);
        frame[8] = 67;
        if attempt == 0 {
            first = frame;
            return None;
        }
        assert!(!test(&first) && test(&frame));
        Some(frame)
    });
    assert_eq!(device.unwrap().percent, 67);
}

#[test]
fn only_a_repeated_fragment_is_a_retry_not_a_new_sequence_or_a_response_ack() {
    let f = flow("372E:106C");
    let stream = f.stream.as_ref().unwrap();
    let ack = |i: usize| {
        let mut r = vec![0; 20];
        r[..5].copy_from_slice(&f.steps[i].request[..5]);
        r[4] &= 128;
        r[5] = r[1..5].iter().copied().fold(0u8, u8::wrapping_add);
        Some(r)
    };
    let mut data = vec![0; 20];
    data[..13].copy_from_slice(&[9, 102, 5, 1, 14, 135, 0, 0, 1, 0, 2, 71, 16]);
    data[19] = data[1..19].iter().copied().fold(0u8, u8::wrapping_add);
    let mut end = data.clone();
    end[4] = 7;
    let wire = Script::new([
        (40, Some(vec![9, 102])),
        (170, ack(0)),
        (172, ack(0)),
        (180, ack(1)),
        (190, ack(2)),
        (200, ack(3)),
        (210, ack(4)),
        (220, Some(data)),
        (230, Some(end)),
    ]);
    let key = "test:flow:fragment";
    let _guard = traffic::known((12, 120), key, Default::default());
    let sample = stream.run(&f, &wire).unwrap();
    assert_eq!((sample.percent, sample.charging), (71, true));
    assert_eq!(wire.times(), [0, 150, 170, 180, 190, 200, 220, 230]);
    let diag = diagnostics(key, Some(&sample));
    assert_eq!(diag["sends"], 8);
    assert_eq!(diag["retries"], 1);
    assert_eq!(diag["timeouts"], 0);
}

#[test]
fn idle_silence_cannot_suppress_a_retry_after_input_resumes() {
    let f = flow("0C45:FEFC");
    let key = "test:flow:input-context";
    let state = Mutex::new(Observations::default());
    let t = Instant::now();
    for (seconds, activity, count) in [
        (0, Some(false), 2),
        (2, Some(false), 2),
        (4, Some(false), 2),
        (6, Some(false), 1),
        (8, Some(true), 2),
        (10, Some(true), 2),
        (12, Some(true), 2),
        (14, Some(true), 1),
        (16, None, 2),
    ] {
        let _guard = traffic::known((12, 125), key, Default::default());
        let mut wire = Script::new([]);
        wire.epoch = t + Duration::from_secs(seconds);
        wire.activity = activity;
        assert!(wire.scheduled(&f, Some(&state)).is_none());
        assert_eq!(wire.times().len(), count, "at t={seconds}");
        assert_eq!(diagnostics(key, None)["suppressedRetries"], 2 - count);
    }
}

#[test]
fn backoff_needs_three_independent_silent_exchanges_and_never_moves_itself() {
    let f = flow("0C45:FEFC");
    let key = "test:flow:adaptive";
    let policy = PowerPolicy::default();
    let state = Mutex::new(Observations::default());
    let t = Instant::now();
    let run = |seconds, count, game, retry_mode| {
        let _guard = traffic::known(
            (12, 121),
            key,
            PowerPolicy {
                retry_mode,
                ..policy
            },
        );
        if game {
            traffic::cadence(key, Duration::from_secs(5));
            traffic::priority(
                key,
                false,
                false,
                policy,
                Some(crate::idle::GamePerformance::Balanced),
            );
        }
        let mut wire = Script::new([]);
        wire.epoch = t + Duration::from_secs(seconds);
        assert!(wire.scheduled(&f, Some(&state)).is_none());
        assert_eq!(wire.times().len(), count, "at t={seconds}");
        let diag = diagnostics(key, None);
        assert_eq!(diag["retries"], count - 1);
        assert_eq!(diag["suppressedRetries"], 2 - count);
    };
    for (s, n) in [(0, 2), (2, 2), (4, 2), (6, 1), (16, 1), (21, 2)] {
        run(s, n, false, RetryMode::Adaptive);
    }
    run(23, 2, true, RetryMode::Adaptive);
    run(25, 2, false, RetryMode::Adaptive);
    run(27, 2, false, RetryMode::Adaptive);
    run(29, 2, false, RetryMode::Adaptive);
    run(31, 2, false, RetryMode::Configured);
}

#[test]
fn negative_status_counts_short_rechecks_but_not_the_following_battery_step() {
    let f = flow("3554:F512");
    let reply = |op: u8, value: u8| {
        let mut r = vec![0; 17];
        r[0] = 8;
        r[1] = op;
        r[5] = 2;
        r[6] = value;
        r[16] = 85 - 8 - op - 2 - value;
        Some(r)
    };
    let wire = Script::new([
        (10, reply(3, 0)),
        (140, reply(3, 0)),
        (470, reply(3, 1)),
        (490, reply(4, 53)),
    ]);
    let key = "test:flow:confirm";
    let _guard = traffic::known((12, 122), key, Default::default());
    let d = wire.execute(&f).unwrap();
    assert_eq!(d.percent, 53);
    assert_eq!(wire.times(), [0, 130, 460, 470]);
    let diag = diagnostics(key, Some(&d));
    assert_eq!(diag["sends"], 4);
    assert_eq!(diag["retries"], 2);
    assert_eq!(diag["stages"][0]["stage"], "other");
    assert_eq!(diag["stages"][0]["retries"], 2);
    assert_eq!(diag["stages"][1]["stage"], "measurement");
    assert_eq!(diag["stages"][1]["firstResponses"], 1);
    assert_eq!(diag["stages"][1]["retries"], 0);
}
