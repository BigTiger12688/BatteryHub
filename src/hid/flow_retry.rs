//! Keep retries on the original interrupt handle and within the same flow.
//! An empty read is a timeout. An I/O error retires the handle immediately.
use super::{Flow, HidDevice, Observations, Op, Step};
use crate::hid::{
    discovery::ReadStamp,
    endpoints,
    flow_stream::Stream,
    traffic::{self, MonitorIo as _},
};
use crate::{energy::RetryMode, hid::session::Outcome};
use std::sync::Mutex;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

pub(super) trait Wire {
    fn now(&self) -> Instant {
        Instant::now()
    }
    fn inventory_wait(&self, requested: Duration) -> Duration {
        traffic::inventory_wait(requested)
    }
    fn input_activity(&self) -> Option<bool> {
        traffic::input_activity()
    }
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }
    fn submit(&self, q: &[u8]) -> Option<()>;
    fn receive(&self, buf: &mut [u8], ms: i32) -> Option<usize>;
}
impl Wire for HidDevice {
    fn submit(&self, q: &[u8]) -> Option<()> {
        self.monitor_write(q).ok().map(|_| ())
    }
    fn receive(&self, buf: &mut [u8], ms: i32) -> Option<usize> {
        self.read_timeout(buf, ms).ok()
    }
}

impl Flow {
    // Never carry input across steps, framing changes, addressed receivers
    // or a renewed sequence. Require a fixed response discriminator too.
    pub(super) fn repeatable_output(&self) -> bool {
        let [s] = self.steps.as_slice() else {
            return false;
        };
        s.op == Op::Output
            && s.attempts > 1
            && self.slot_table.is_none()
            && self.address.is_none()
            && self.stream.is_none()
            && self.signature.is_none()
            && s.retry_query.is_none()
            && s.confirm.is_none()
            && s.retry_on.is_empty()
            && s.alternate.is_empty()
            && s.enter.is_empty()
            && s.leave.is_empty()
            && s.sequence.is_none()
            && !s.renew_sequence
            && s.unix_seconds.is_none()
            && s.first_reject.is_empty()
            && s.stale.is_empty()
            && s.stop.is_empty()
            && s.abort.is_empty()
            && s.accept
                .iter()
                .any(|&[_, i, lo, hi, mask]| i == 0 && lo == hi && mask == 255)
    }
}

pub(super) struct Output<'a, W> {
    wire: &'a W,
    end: Option<Instant>,
    stamp: ReadStamp,
    repeatable: bool,
    measurement: bool,
    history: Option<&'a Mutex<Observations>>,
    activity: Option<bool>,
    first_read: Cell<Option<Instant>>,
    failed: Cell<bool>,
}

impl<'a, W: Wire> Output<'a, W> {
    pub(super) fn new(flow: &Flow, wire: &'a W, history: Option<&'a Mutex<Observations>>) -> Self {
        let repeatable = flow.repeatable_output();
        let history = history.filter(|_| repeatable);
        Self {
            wire,
            end: flow
                .deadline_ms
                .map(|ms| wire.now() + Duration::from_millis(ms.into())),
            stamp: ReadStamp::capture(),
            repeatable,
            measurement: repeatable && flow.query_stage(0) == traffic::Stage::Measurement,
            history,
            // Attribute the whole exchange to the input context it started
            // in. A retry decision must not inherit silence from idle reads.
            activity: history.and_then(|_| wire.input_activity()),
            first_read: Cell::new(None),
            failed: Cell::new(false),
        }
    }

    // Only complete, independent exchanges can teach the next scheduled read.
    // A skipped retry never refreshes its own cooldown. Keep all locks out of I/O.
    fn pacing(&self, q: &[u8], timeout: u16, outcome: Option<Outcome>) -> bool {
        let Some(state) = self.history else {
            return false;
        };
        let (policy, protected) = traffic::retry_policy();
        let Ok(mut state) = state.lock() else {
            return false;
        };
        let p = &mut state.retries;
        if protected || policy.retry_mode != RetryMode::Adaptive || policy.backoff_sec == 0 {
            *p = Default::default();
            return false;
        }
        let now = self.wire.now();
        p.select(self.stamp, None, q, now);
        p.activity(self.activity);
        if let Some(result) = outcome {
            p.observe(result, timeout.into(), now);
        }
        p.backoff(now, policy.backoff_sec)
    }

    pub(super) fn failed(&self) -> bool {
        self.failed.get() || !self.stamp.current()
    }

    pub(super) fn ready(&self) -> Option<()> {
        (!self.failed()
            && !traffic::denied()
            && traffic::inventory_live()
            && self.end.is_none_or(|end| self.wire.now() < end))
        .then_some(())
    }

    fn limit(&self, until: Instant) -> Instant {
        self.end.map_or(until, |end| end.min(until))
    }

    // Both the pre-send gap and the post-send settling delay consume the
    // scan and flow budgets. Neither can be lent to the first response.
    fn retry_budget(&self, step: &Step, due: Instant) -> u64 {
        let now = self.wire.now();
        let reserved = due.saturating_duration_since(now)
            + Duration::from_millis(step.repeat_delay.unwrap_or(step.delay).into());
        let end = self.limit(now + reserved + Duration::from_millis(step.timeout.into()));
        self.wire
            .inventory_wait(end.saturating_duration_since(now))
            .saturating_sub(reserved)
            .as_millis() as u64
    }

    fn pause(&self, until: Instant) -> Option<()> {
        self.ready()?;
        let left = self.limit(until).saturating_duration_since(self.wire.now());
        let wait = self.wire.inventory_wait(left);
        if !wait.is_zero() {
            self.wire.sleep(wait);
        }
        self.ready()
    }

    fn listen<T>(
        &self,
        until: Instant,
        account: bool,
        mut decode: impl FnMut(&[u8]) -> Option<T>,
    ) -> Option<T> {
        let until = self.limit(until);
        let mut buf = [0; 1024];
        loop {
            self.ready()?;
            let left = self
                .wire
                .inventory_wait(until.saturating_duration_since(self.wire.now()));
            if left.is_zero() {
                break;
            }
            let ms = left.as_millis().max(1) as i32;
            let Some(n) = self.wire.receive(&mut buf, ms).filter(|&n| n <= buf.len()) else {
                self.failed.set(true);
                return None;
            };
            if n == 0 {
                break;
            }
            self.ready()?;
            if let Some(reply) = decode(&buf[..n]) {
                return Some(reply);
            }
        }
        if account && traffic::inventory_live() {
            traffic::timeout();
        }
        None
    }

    pub(super) fn confirm(
        &self,
        step: &Step,
        q: &[u8],
        accept: &dyn Fn(&[u8]) -> bool,
    ) -> Option<Vec<u8>> {
        let (negative, delays, short, missing_ok) = step.confirm.as_ref()?;
        let send = |ms: u16, retry| {
            self.ready()?;
            if traffic::attempt(retry, || self.wire.submit(q)).is_none() {
                self.failed.set(true);
                return None;
            }
            let until = self.wire.now() + Duration::from_millis(ms.into());
            self.listen(until, true, |r| accept(r).then(|| r.to_vec()))
        };
        let Some(first) = send(step.timeout, false) else {
            return (*missing_ok && self.ready().is_some()).then(Vec::new);
        };
        let positive = |r: &Vec<u8>| !super::matches(std::slice::from_ref(r), negative);
        if positive(&first) {
            return Some(first);
        }
        for delay in delays {
            self.pause(self.wire.now() + Duration::from_millis((*delay).into()))?;
            if let Some(v) = send(*short, true).filter(positive) {
                return Some(v);
            }
        }
        None
    }

    pub(super) fn fragments(&self, stream: &Stream, ms: u16) -> Option<Vec<u8>> {
        let end = self.end?;
        let mut pending = Vec::new();
        while end.saturating_duration_since(self.wire.now()).as_millis() > 0 {
            self.ready()?;
            self.wire.submit(&stream.next)?;
            let until = self.wire.now() + Duration::from_millis(ms.into());
            if let Some(r) = self.listen(until, true, |r| stream.feed(&mut pending, r)) {
                return Some(r);
            }
        }
        None
    }

    pub(super) fn exchange(
        &self,
        step: &Step,
        q: &[u8],
        attempt: u8,
        accept: &dyn Fn(&[u8]) -> bool,
    ) -> Option<Vec<u8>> {
        self.ready()?;
        let tail = attempt > 0 && attempt + 1 == step.attempts;
        let send = |ms| {
            self.ready()?;
            if tail && self.pacing(q, step.timeout, None) {
                traffic::suppressed_retry();
                return None;
            }
            if self.wire.submit(q).is_none() {
                self.failed.set(true);
                return None;
            }
            let delay = if attempt == 0 {
                step.delay
            } else {
                step.repeat_delay.unwrap_or(step.delay)
            };
            if delay != 0 {
                self.pause(self.wire.now() + Duration::from_millis(delay.into()))?;
            }
            let start = self.wire.now();
            if attempt == 0 {
                self.first_read.set(Some(start));
            }
            let until = start + Duration::from_millis(ms);
            let reply = self.listen(until, true, |r| accept(r).then(|| r.to_vec()));
            let now = self.wire.now();
            if reply.is_some() {
                let outcome = if attempt == 0 {
                    Outcome::First(now.saturating_duration_since(start).as_millis() as u64)
                } else {
                    Outcome::AfterResend
                };
                self.pacing(q, step.timeout, Some(outcome));
            } else if tail
                && self.ready().is_some()
                && until.saturating_duration_since(now).as_millis() == 0
            {
                self.pacing(q, step.timeout, Some(Outcome::Silent));
            }
            reply
        };
        let mut budget = u64::from(step.timeout);
        if attempt > 0 {
            let same = self.repeatable && self.first_read.get().is_some();
            let late = |until| {
                let reply =
                    self.listen(until, false, |r| (r != q && accept(r)).then(|| r.to_vec()))?;
                let outcome = if attempt == 1 {
                    Outcome::First(
                        self.wire
                            .now()
                            .saturating_duration_since(self.first_read.get()?)
                            .as_millis() as u64,
                    )
                } else {
                    Outcome::AfterResend
                };
                self.pacing(q, step.timeout, Some(outcome));
                Some(reply)
            };
            let delay = Duration::from_millis(step.retry_delay.into());
            if same && delay.is_zero() && !traffic::retry_policy().1 {
                // Borrow time from this retry, never extend its budget.
                let remaining = self.retry_budget(step, self.wire.now());
                return endpoints::retry_window(
                    remaining,
                    attempt == 1 && self.measurement,
                    |ms| late(self.wire.now() + Duration::from_millis(ms)),
                    send,
                );
            }
            if !delay.is_zero() {
                let due = self.wire.now() + delay;
                if same {
                    let (policy, protected) = traffic::retry_policy();
                    let window = Duration::from_millis(policy.late_reply_ms.into()).min(delay);
                    // Preserve the configured minimum gap. Only borrow from
                    // the second response window, never from a later command.
                    let can_extend =
                        attempt == 1 && self.measurement && policy.first_reply_extra_ms > 0;
                    if !protected && (!window.is_zero() || can_extend) {
                        // Keep the original minimum gap even on an early empty read.
                        // A report already queued when listening starts is eligible.
                        self.pause(self.limit(due) - window)?;
                        let extra = if can_extend && !traffic::retry_policy().1 {
                            let allowance = (self.retry_budget(step, due) / 3)
                                .saturating_sub(window.as_millis() as u64);
                            u64::from(policy.first_reply_extra_ms).min(allowance)
                        } else {
                            0
                        };
                        if extra > 0 {
                            traffic::stage_extra(extra);
                            budget -= extra;
                        }
                        if let Some(reply) = late(self.limit(due + Duration::from_millis(extra))) {
                            traffic::late_reply();
                            return Some(reply);
                        }
                    }
                }
                self.pause(due)?;
            }
        }
        send(budget)
    }
}

#[cfg(test)]
#[path = "flow_retry_tests.rs"]
mod tests;
