//! A stage owns the complete list of attempts for one command. Identical
//! bytes in two different stages are never a reason to reuse a queued reply.
use crate::{
    energy::{PowerPolicy, RetryMode},
    hid::{
        HidDevice,
        discovery::ReadStamp,
        meter,
        session::{self, Handles, Outcome, RetryPacing},
        traffic::{self, MonitorIo},
    },
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) enum Stage<'a> {
    Directory {
        adaptive: bool,
    },
    Measurement {
        child: &'a str,
        child_route: bool,
        adaptive: bool,
    },
    Other,
}
impl Stage<'_> {
    fn policy(self) -> (PowerPolicy, bool) {
        match self {
            Self::Measurement {
                child,
                child_route: true,
                ..
            } => traffic::child_retry_policy(child),
            _ => traffic::retry_policy(),
        }
    }

    fn learn(self, policy: PowerPolicy, protected: bool, attempts: usize) -> bool {
        !protected
            && attempts > 1
            && policy.retry_mode == RetryMode::Adaptive
            && matches!(
                self,
                Self::Directory { adaptive: true } | Self::Measurement { adaptive: true, .. }
            )
    }
}

fn late_window(ms: u64, limit: u32, hint: u64) -> u64 {
    (ms / 10).max(hint).min(ms / 3).min(limit.into())
}

// Also used by single-stage mouse readers. The existing reply matcher and
// the original handle stay active right up to the resend.
pub(in crate::hid) fn retry_window<T>(
    ms: u64,
    first_retry: bool,
    mut listen: impl FnMut(u64) -> Option<T>,
    mut resend: impl FnMut(u64) -> Option<T>,
) -> Option<T> {
    traffic::check_deadline()?;
    let ms = traffic::inventory_wait(Duration::from_millis(ms)).as_millis() as u64;
    if ms == 0 {
        return None;
    }
    let (policy, protected) = traffic::retry_policy();
    let late = late_window(ms, policy.late_reply_ms, 0);
    let extra = if first_retry && !protected {
        let ms = u64::from(policy.first_reply_extra_ms).min((ms / 3).saturating_sub(late));
        traffic::stage_extra(ms);
        ms
    } else {
        0
    };
    let drain = late + extra;
    if drain > 0
        && let Some(value) = listen(drain)
    {
        traffic::late_reply();
        return Some(value);
    }
    traffic::check_deadline()?;
    resend(ms - drain)
}

struct Plan {
    gap: u64,
    extra: u64,
    trial: bool,
    late_limit: u32,
    late_hint: u64,
    backoff: bool,
}
impl Plan {
    fn new(
        stage: Stage<'_>,
        waits: &[u16],
        policy: PowerPolicy,
        history: Option<&RetryPacing>,
        now: Instant,
    ) -> Self {
        let gap = if matches!(stage, Stage::Measurement { .. }) {
            let requested = match policy.command_gap_ms {
                0 => history.map_or(0, RetryPacing::gap_ms),
                ms => ms.into(),
            };
            // Charge spacing to the tail, preserving at least two thirds of
            // that window. Never take it out of a retriable first attempt.
            requested.min(u64::from(waits[waits.len() - 1]) / 3)
        } else {
            0
        };
        let measurement =
            matches!(stage, Stage::Measurement { adaptive: true, .. }) && waits.len() > 1;
        let extra = if measurement {
            match policy.first_reply_extra_ms {
                0 => history.map_or(0, RetryPacing::extra_ms),
                ms => ms.into(),
            }
        } else {
            0
        };
        Self {
            gap,
            extra,
            trial: history.is_some_and(RetryPacing::trial),
            late_limit: policy.late_reply_ms,
            late_hint: history.map_or(0, |p| p.late_ms(waits[0].into())),
            backoff: history.is_some_and(|p| p.backoff(now, policy.backoff_sec)),
        }
    }
}

pub(super) fn ask(
    device: &HidDevice,
    handle: Option<&Handles>,
    stamp: ReadStamp,
    stage: Stage<'_>,
    request: &[u8],
    waits: &[u16],
    accept: &dyn Fn(&[u8]) -> bool,
) -> Option<Vec<u8>> {
    let first = u64::from(*waits.first()?);
    let _stage = traffic::stage(match stage {
        Stage::Directory { .. } => traffic::Stage::Directory,
        Stage::Measurement { .. } => traffic::Stage::Measurement,
        Stage::Other => traffic::Stage::Other,
    });
    let (mut policy, protected) = stage.policy();
    if protected {
        policy.first_reply_extra_ms = 0;
    }
    let (history, child) = match stage {
        Stage::Directory { .. } => (handle.map(|h| &h.directory), None),
        Stage::Measurement { child, .. } => (handle.map(|h| &h.measurement), Some(child)),
        Stage::Other => (None, None),
    };
    let now = Instant::now();
    let history = history.filter(|slot| {
        if stage.learn(policy, protected, waits.len()) {
            true
        } else {
            if let Ok(mut p) = slot.lock() {
                *p = RetryPacing::default();
            }
            false
        }
    });
    // Do not train on a truncated inventory, even if the shortened
    // exchange happens to get a response.
    let budget = Duration::from_millis(waits.iter().map(|&ms| u64::from(ms)).sum());
    let history = history.filter(|_| traffic::inventory_wait(budget) == budget);
    let activity = traffic::input_activity();
    let plan = {
        let mut state = history.and_then(|slot| slot.lock().ok());
        if let Some(p) = state.as_mut() {
            // Manual tuning is authoritative. Do not train a conflicting
            // automatic schedule on the results of a configured delay.
            p.select(stamp, child, request, now);
            p.activity(activity);
            p.set_automatic_timing(
                policy.command_gap_ms == 0
                    && policy.first_reply_extra_ms == 0
                    && policy.late_reply_ms > 0,
            );
        }
        Plan::new(stage, waits, policy, state.as_deref(), now)
    };
    let current = || stamp.current() && !traffic::denied() && traffic::inventory_live();
    let (reply, outcome) = run(
        waits,
        plan,
        Instant::now,
        |gap| {
            current().then_some(())?;
            if gap != 0 {
                traffic::wait_for_retry(gap)?;
            }
            // A frame queued during directory lookup or the inter-command
            // gap predates the measurement and cannot prove freshness.
            (child.is_none() || session::ready(device)).then_some(())
        },
        |retry| {
            current().then_some(())?;
            meter::active();
            traffic::attempt(retry, || device.monitor_write(request)).ok()?;
            Some(())
        },
        |ms, account| {
            crate::hid::listen_until(device, ms, |r| accept(r).then(|| r.to_vec()), account)
        },
        || current() && !stage.policy().1,
    )?;
    if let Some(history) = history
        && let Some(outcome) = outcome
        && current()
        && traffic::input_activity() == activity
        && !stage.policy().1
        && let Ok(mut p) = history.lock()
        && p.observe(outcome, first, Instant::now())
    {
        traffic::stage_rollback();
    }
    reply
}

fn run<T>(
    waits: &[u16],
    plan: Plan,
    now: impl Fn() -> Instant,
    prepare: impl FnOnce(u64) -> Option<()>,
    mut write: impl FnMut(bool) -> Option<()>,
    mut read: impl FnMut(u64, bool) -> Option<T>,
    can_adjust: impl Fn() -> bool,
) -> Option<(Option<T>, Option<Outcome>)> {
    let started = now();
    let total = waits.iter().map(|&t| u64::from(t)).sum::<u64>();
    let remaining = |ms: u64| {
        let left = total.saturating_sub(now().duration_since(started).as_millis() as u64);
        traffic::inventory_wait(Duration::from_millis(ms.min(left))).as_millis() as u64
    };
    // A nearly expired scan needs all remaining time for the reply itself.
    let full = remaining(total) == total;
    let gap = if full { plan.gap } else { 0 };
    prepare(gap)?;
    traffic::stage_gap(gap, full && gap != 0 && plan.trial);
    let first_sent = now();
    let first = || Outcome::First(now().duration_since(first_sent).as_millis() as u64);
    for (index, &wait) in waits.iter().enumerate() {
        let retry = index > 0;
        let tail = index + 1 == waits.len();
        let mut ms = remaining(u64::from(wait) - if tail { gap } else { 0 });
        if retry {
            traffic::check_deadline()?;
            let hint = if index == 1 && plan.late_hint != 0 && can_adjust() {
                plan.late_hint
            } else {
                0
            };
            let late = late_window(ms, plan.late_limit, hint);
            // Even an explicit extra wait cannot consume the retry. If a
            // foreground refresh arrived in the meantime, skip the trial.
            let extra = if full && index == 1 && plan.extra > 0 && can_adjust() {
                plan.extra.min((ms / 3).saturating_sub(late))
            } else {
                0
            };
            if index == 1 {
                traffic::stage_extra(extra);
                if extra > 0 && plan.trial {
                    traffic::stage_gap(gap, true);
                }
            }
            let drain = late + extra;
            let before_listen = now();
            if drain > 0
                && let Some(value) = read(drain, false)
            {
                traffic::late_reply();
                let outcome = if index != 1 {
                    Outcome::AfterResend
                } else if extra > 0
                    && now().saturating_duration_since(before_listen).as_millis() > u128::from(late)
                {
                    Outcome::Extended(now().duration_since(first_sent).as_millis() as u64)
                } else {
                    first()
                };
                return Some((Some(value), full.then_some(outcome)));
            }
            ms = remaining(ms - drain);
            if tail && plan.backoff && ms > 0 && can_adjust() {
                traffic::suppressed_retry();
                return None;
            }
        }
        if ms == 0 {
            return None;
        }
        write(retry)?;
        let ms = remaining(ms);
        if ms == 0 {
            return None;
        }
        if let Some(value) = read(ms, true) {
            traffic::stage_reply();
            let outcome = if retry { Outcome::AfterResend } else { first() };
            return Some((Some(value), full.then_some(outcome)));
        }
    }
    // A failed HID read or cancelled scan can end early. Only a complete
    // silent exchange supplies evidence for future retry backoff.
    (now().duration_since(started).as_millis() + waits.len() as u128 >= u128::from(total)
        && traffic::inventory_live())
    .then_some((None, full.then_some(Outcome::Silent)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const GAUGE: Stage<'static> = Stage::Measurement {
        child: "child",
        child_route: true,
        adaptive: true,
    };
    const WAITS: &[u16] = &[1300, 1500];

    struct Replay {
        writes: Vec<u64>,
        reads: Vec<(u64, bool)>,
        elapsed: u64,
        evidence: Option<Outcome>,
    }
    fn replay(waits: &[u16], plan: Plan, answer: Option<u64>, protected: bool) -> Replay {
        let start = Instant::now();
        let elapsed = Cell::new(0);
        let mut writes = Vec::new();
        let mut reads = Vec::new();
        let evidence = run(
            waits,
            plan,
            || start + Duration::from_millis(elapsed.get()),
            |gap| {
                elapsed.set(gap);
                Some(())
            },
            |retry| {
                assert_eq!(retry, !writes.is_empty());
                writes.push(elapsed.get());
                Some(())
            },
            |ms, active| {
                reads.push((ms, active));
                let end = elapsed.get() + ms;
                elapsed.set(answer.unwrap_or(end).min(end));
                answer.filter(|&at| at <= end)
            },
            || !protected,
        )
        .and_then(|(_, outcome)| outcome);
        Replay {
            writes,
            reads,
            elapsed: elapsed.get(),
            evidence,
        }
    }

    #[test]
    fn learned_gap_preserves_the_first_window_and_the_useful_retry() {
        let now = Instant::now();
        let mut history = RetryPacing::default();
        history.select(ReadStamp::capture(), Some("child"), &[1], now);
        for (gap, extra) in [(0, 0), (0, 0), (0, 200), (0, 0), (0, 0), (40, 0)] {
            let plan = Plan::new(GAUGE, WAITS, PowerPolicy::default(), Some(&history), now);
            assert_eq!((plan.gap, plan.extra), (gap, extra));
            let response = if gap == 0 { 1430 + extra } else { gap + 5 };
            let r = replay(WAITS, plan, Some(response), false);
            assert_eq!(r.elapsed, response);
            assert_eq!(r.writes.len(), if gap == 0 { 2 } else { 1 });
            assert_eq!(r.reads[0], (1300, true));
            history.observe(r.evidence.unwrap(), 1300, now);
        }
        let plan = Plan::new(GAUGE, WAITS, PowerPolicy::default(), Some(&history), now);
        assert_eq!(plan.gap, 40);
        assert!(!plan.trial);
        let r = replay(WAITS, plan, None, false);
        assert_eq!(r.writes, [40, 1465]);
        assert_eq!(r.elapsed, 2800);
        assert!(matches!(r.evidence, Some(Outcome::Silent)));
    }

    #[test]
    fn verified_late_frames_avoid_retries_without_changing_the_deadline() {
        let now = Instant::now();
        let mut history = RetryPacing::default();
        history.select(ReadStamp::capture(), Some("child"), &[1], now);
        for _ in 0..2 {
            history.observe(Outcome::AfterResend, 1300, now);
        }
        let auto = || Plan::new(GAUGE, WAITS, PowerPolicy::default(), Some(&history), now);
        let late = replay(WAITS, auto(), Some(1490), false);
        assert_eq!(late.writes, [0]);
        assert!(matches!(late.evidence, Some(Outcome::Extended(1490))));
        let ordinary = replay(WAITS, auto(), Some(1350), false);
        assert!(matches!(ordinary.evidence, Some(Outcome::First(1350))));
        let mut baseline = RetryPacing::default();
        baseline.select(ReadStamp::capture(), Some("child"), &[1], now);
        for _ in 0..2 {
            baseline.observe(Outcome::AfterResend, 1300, now);
        }
        baseline.observe(ordinary.evidence.unwrap(), 1300, now);
        assert_eq!(baseline.extra_ms(), 0);
        assert_eq!(replay(WAITS, auto(), Some(1490), true).writes, [0, 1425]);
        let policy = PowerPolicy {
            first_reply_extra_ms: 1000,
            retry_mode: RetryMode::Configured,
            ..Default::default()
        };
        for stage in [GAUGE, Stage::Directory { adaptive: true }, Stage::Other] {
            let plan = Plan::new(stage, WAITS, policy, None, now);
            let r = replay(WAITS, plan, None, false);
            assert_eq!(r.elapsed, 2800);
            assert_eq!(
                r.writes,
                [
                    0,
                    if matches!(stage, Stage::Measurement { .. }) {
                        1800
                    } else {
                        1425
                    }
                ]
            );
        }
    }

    #[test]
    fn late_valid_reply_beats_both_suppression_and_resend() {
        let run = |answer, protected| {
            let mut plan = Plan::new(GAUGE, WAITS, PowerPolicy::default(), None, Instant::now());
            plan.backoff = true;
            replay(WAITS, plan, answer, protected)
        };
        let late = run(Some(1340), false);
        assert_eq!(late.writes, [0]);
        assert!(matches!(late.evidence, Some(Outcome::First(1340))));
        let skipped = run(None, false);
        assert_eq!(skipped.writes, [0]);
        assert_eq!(skipped.elapsed, 1425);
        assert!(skipped.evidence.is_none());
        let refreshed = run(Some(1430), true);
        assert_eq!(refreshed.writes, [0, 1425]);
        assert!(matches!(refreshed.evidence, Some(Outcome::AfterResend)));
    }

    #[test]
    fn explicit_limits_protection_and_single_attempts_do_not_learn() {
        let policy = PowerPolicy::default();
        assert!(GAUGE.learn(policy, false, 2));
        assert!(!GAUGE.learn(policy, true, 2));
        assert!(!GAUGE.learn(policy, false, 1));
        assert!(
            !Stage::Measurement {
                child: "child",
                child_route: true,
                adaptive: false
            }
            .learn(policy, false, 2)
        );
        assert!(!Stage::Other.learn(policy, false, 2));
        let configured = PowerPolicy {
            retry_mode: RetryMode::Configured,
            ..policy
        };
        assert!(!GAUGE.learn(configured, false, 2));
        for base in [policy, configured] {
            for waits in [
                &[1][..],
                &[1, 1],
                &[150],
                &[300, 300],
                WAITS,
                &[400, 850, 100],
            ] {
                for cap in [0, 35, 125, 500] {
                    let p = PowerPolicy {
                        command_gap_ms: 250,
                        late_reply_ms: cap,
                        ..base
                    };
                    let plan = Plan::new(GAUGE, waits, p, None, Instant::now());
                    let r = replay(waits, plan, None, false);
                    assert_eq!(r.elapsed, waits.iter().map(|&w| u64::from(w)).sum::<u64>());
                    assert_eq!(r.writes.len(), waits.len());
                    assert!(
                        r.reads
                            .iter()
                            .all(|&(ms, active)| ms > 0 && (active || ms <= cap.into()))
                    );
                    if waits.len() > 1 {
                        assert_eq!(r.reads[0].0, u64::from(waits[0]));
                    }
                }
            }
        }
    }
}
