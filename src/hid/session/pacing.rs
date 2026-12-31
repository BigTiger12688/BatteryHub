//! Per-collection, per-command evidence. Each completed exchange contributes
//! at most one observation, regardless of how many packets it sent.
use crate::hid::discovery::ReadStamp;
use std::time::{Duration, Instant};

const EXPIRY: Duration = Duration::from_secs(300);
// Try listening before changing request spacing. A failed trial is
// immediately retired. A silent device is never woken for training.
const TRIALS: [(u64, u64); 3] = [(0, 200), (40, 0), (120, 0)];
const COOLDOWN: u8 = 32;

#[derive(Clone, Copy)]
pub(in crate::hid) enum Outcome {
    // Only an answer received before the second write has unambiguous timing.
    First(u64),
    // Arrived beyond the existing late window, still before a repeat.
    Extended(u64),
    AfterResend,
    Silent,
}

#[derive(Default)]
pub(in crate::hid) struct RetryPacing {
    source: Option<ReadStamp>,
    child: Option<String>,
    request: Vec<u8>,
    last: Option<Instant>,
    first_peak_ms: u64,
    candidate: usize,
    trial: bool,
    explicit: bool,
    retained: Option<(u64, u64)>,
    context: Option<Option<bool>>,
    fast_firsts: u8,
    recoveries: u8,
    cooldown: u8,
    silent: u8,
}

impl RetryPacing {
    pub(in crate::hid) fn select(
        &mut self,
        source: ReadStamp,
        child: Option<&str>,
        request: &[u8],
        now: Instant,
    ) {
        if self.source != Some(source)
            || self.child.as_deref() != child
            || self.request != request
            || self
                .last
                .is_none_or(|t| now.saturating_duration_since(t) >= EXPIRY)
        {
            *self = Self {
                source: Some(source),
                child: child.map(str::to_owned),
                request: request.to_vec(),
                ..Default::default()
            };
        }
    }

    pub(in crate::hid) fn set_automatic_timing(&mut self, allowed: bool) {
        if !allowed {
            self.retained = None;
            self.trial = false;
            self.recoveries = 0;
        }
        self.explicit = !allowed;
    }

    pub(in crate::hid) fn gap_ms(&self) -> u64 {
        self.adjustment().0
    }
    pub(in crate::hid) fn extra_ms(&self) -> u64 {
        self.adjustment().1
    }
    pub(in crate::hid) fn trial(&self) -> bool {
        self.trial
    }
    fn adjustment(&self) -> (u64, u64) {
        if self.trial {
            TRIALS[self.candidate]
        } else {
            self.retained.unwrap_or_default()
        }
    }
    // A normal active exchange cannot establish that a timing adjustment
    // works after an idle interval (or the other way round).
    pub(in crate::hid) fn activity(&mut self, active: Option<bool>) {
        if self.context.is_some_and(|previous| previous != active) {
            self.retained = None;
            self.trial = false;
            self.recoveries = 0;
            self.fast_firsts = 0;
            self.first_peak_ms = 0;
            self.silent = 0;
        }
        self.context = Some(active);
    }

    // A response near or beyond the first deadline justifies a little more
    // passive listening, never a shorter first window.
    pub(in crate::hid) fn late_ms(&self, first_ms: u64) -> u64 {
        (self.first_peak_ms + self.first_peak_ms / 8).saturating_sub(first_ms)
    }

    pub(in crate::hid) fn backoff(&self, now: Instant, limit_sec: u32) -> bool {
        self.silent >= 3
            && self.last.is_some_and(|t| {
                now.saturating_duration_since(t) < Duration::from_secs(limit_sec.into())
            })
    }

    // True if this exchange invalidated an applied adjustment.
    pub(in crate::hid) fn observe(
        &mut self,
        outcome: Outcome,
        first_ms: u64,
        now: Instant,
    ) -> bool {
        self.last = Some(now);
        self.cooldown = self.cooldown.saturating_sub(1);
        let (gap, extra) = self.adjustment();
        let adjusted = gap != 0 || extra != 0;
        let was_trial = std::mem::take(&mut self.trial);
        match outcome {
            Outcome::First(ms) | Outcome::Extended(ms) => {
                self.silent = 0;
                self.recoveries = 0;
                self.first_peak_ms = ms.max(self.first_peak_ms * 7 / 8);
                // Keep extra listening only for replies that needed it.
                // A gap which still missed the first deadline is not a win.
                if (gap > 0 && ms < first_ms)
                    || (extra > 0 && matches!(outcome, Outcome::Extended(_)))
                {
                    self.retained = Some((gap, extra));
                    self.fast_firsts = self.fast_firsts.saturating_add(1);
                    if self.fast_firsts >= 12 {
                        self.fast_firsts = 0;
                        self.retained = None;
                        self.candidate = 0;
                    }
                } else {
                    self.retained = None;
                    self.fast_firsts = 0;
                    self.candidate = 0;
                }
                return false;
            }
            Outcome::AfterResend => {
                self.silent = 0;
                if !adjusted && !self.explicit && self.child.is_some() && self.cooldown == 0 {
                    self.recoveries += 1;
                    if self.recoveries == 2 {
                        self.recoveries = 0;
                        self.trial = true;
                    }
                }
            }
            Outcome::Silent => {
                self.silent = self.silent.saturating_add(1);
                self.recoveries = 0;
            }
        }
        self.fast_firsts = 0;
        if adjusted {
            self.retained = None;
            self.recoveries = 0;
            if was_trial {
                self.candidate += 1;
            }
            if !was_trial || self.candidate == TRIALS.len() || self.silent > 0 {
                self.candidate = 0;
                self.cooldown = COOLDOWN;
            }
        }
        adjusted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_is_immediate_and_failed_trials_do_not_cycle() {
        let now = Instant::now();
        let mut p = RetryPacing::default();
        p.select(ReadStamp::capture(), Some("child"), &[1], now);
        for adjustment in TRIALS {
            for _ in 0..2 {
                assert_eq!(p.adjustment(), (0, 0));
                assert!(!p.observe(Outcome::AfterResend, 1300, now));
            }
            assert_eq!(p.adjustment(), adjustment);
            assert!(p.trial());
            assert!(p.observe(Outcome::AfterResend, 1300, now));
        }
        for _ in 0..COOLDOWN {
            assert_eq!(p.adjustment(), (0, 0));
            p.observe(Outcome::AfterResend, 1300, now);
        }
    }

    #[test]
    fn passive_win_is_retained_only_in_the_same_activity_context() {
        let now = Instant::now();
        let mut p = RetryPacing::default();
        p.select(ReadStamp::capture(), Some("child"), &[1], now);
        p.activity(Some(false));
        for _ in 0..2 {
            p.observe(Outcome::AfterResend, 1300, now);
        }
        assert!(p.trial());
        p.observe(Outcome::Extended(1480), 1300, now);
        assert!(!p.trial());
        assert_eq!(p.extra_ms(), 200);
        assert!(p.late_ms(1300) >= 180);
        p.activity(Some(true));
        assert_eq!(p.adjustment(), (0, 0));
        assert_eq!(p.late_ms(1300), 0);
    }

    #[test]
    fn silence_is_bounded_and_does_not_slide_on_a_skip() {
        let now = Instant::now();
        let mut p = RetryPacing::default();
        for expected in [false, false, true] {
            p.observe(Outcome::Silent, 400, now);
            assert_eq!(p.backoff(now, 15), expected);
        }
        assert!(!p.backoff(now, 0));
        assert!(p.backoff(now + Duration::from_secs(14), 15));
        assert!(!p.backoff(now + Duration::from_secs(15), 15));
        p.observe(Outcome::AfterResend, 400, now);
        assert!(!p.backoff(now, 15));
    }

    #[test]
    fn changes_and_expiry_clear_the_history_and_directory_never_adds_a_gap() {
        let now = Instant::now();
        let stamp = ReadStamp::capture();
        let mut p = RetryPacing::default();
        let a = Some("child-a");
        let b = Some("child-b");
        for (child, command, at) in [
            (a, 1, now),
            (b, 1, now),
            (b, 2, now),
            (b, 2, now + EXPIRY),
            (None, 2, now + EXPIRY),
        ] {
            p.select(stamp, child, &[command], at);
            assert_eq!(p.gap_ms(), 0);
            assert_eq!(p.first_peak_ms, 0);
            p.observe(Outcome::First(10), 400, at);
            for _ in 0..2 {
                p.observe(Outcome::AfterResend, 400, at);
            }
            assert_eq!(p.extra_ms(), if child.is_some() { 200 } else { 0 });
        }
        p.source = None;
        p.select(stamp, None, &[2], now + EXPIRY);
        assert_eq!(p.first_peak_ms, 0);
    }
}
