//! Per-collection, per-command evidence. Each completed exchange contributes
//! at most one observation, regardless of how many packets it sent.
use crate::hid::discovery::ReadStamp;
use std::time::{Duration, Instant};

const EXPIRY: Duration = Duration::from_secs(300);
const GAPS_MS: [u64; 6] = [0, 20, 40, 80, 120, 160];

#[derive(Clone, Copy)]
pub(in crate::hid) enum Outcome {
    // Only an answer received before the second write has unambiguous timing.
    First(u64),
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
    gap_step: usize,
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

    pub(in crate::hid) fn gap_ms(&self) -> u64 {
        GAPS_MS[self.gap_step]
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

    pub(in crate::hid) fn observe(&mut self, outcome: Outcome, first_ms: u64, now: Instant) {
        self.last = Some(now);
        self.cooldown = self.cooldown.saturating_sub(1);
        match outcome {
            Outcome::First(ms) => {
                self.silent = 0;
                self.recoveries = 0;
                self.first_peak_ms = ms.max(self.first_peak_ms * 7 / 8);
                if ms >= first_ms {
                    self.gap_step = 0;
                    self.fast_firsts = 0;
                } else {
                    self.fast_firsts = self.fast_firsts.saturating_add(1);
                    if self.fast_firsts >= 12 {
                        self.gap_step = self.gap_step.saturating_sub(1);
                        self.fast_firsts = 0;
                    }
                }
            }
            Outcome::AfterResend => {
                self.silent = 0;
                self.fast_firsts = 0;
                // A reply after a repeat may still belong to the first write.
                // Try spacing commands only on future scheduled exchanges.
                if self.child.is_some() && self.cooldown == 0 && self.late_ms(first_ms) == 0 {
                    self.recoveries += 1;
                    if self.recoveries == 2 {
                        self.recoveries = 0;
                        self.gap_step += 1;
                        if self.gap_step == GAPS_MS.len() {
                            self.gap_step = 0;
                            self.cooldown = 16;
                        }
                    }
                }
            }
            Outcome::Silent => {
                self.silent = self.silent.saturating_add(1);
                self.recoveries = 0;
                self.fast_firsts = 0;
                // Stop charging the delay if the exchange no longer works.
                if self.silent >= 2 {
                    self.gap_step = 0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_independent_recoveries_explore_spacing_and_it_can_decay() {
        let stamp = ReadStamp::capture();
        let now = Instant::now();
        let mut p = RetryPacing::default();
        p.select(stamp, Some("child"), &[1], now);
        for expected in [0, 20, 20, 40, 40, 80] {
            p.observe(Outcome::AfterResend, 1300, now);
            assert_eq!(p.gap_ms(), expected);
            assert_eq!(p.first_peak_ms, 0);
            assert!(!p.backoff(now, 15));
        }
        for _ in 0..12 {
            p.observe(Outcome::First(8), 1300, now);
        }
        assert_eq!(p.gap_ms(), 40);
        p.observe(Outcome::First(1340), 1300, now);
        assert_eq!(p.gap_ms(), 0);
        assert!(p.late_ms(1300) >= 40);
        // Neither a quick retry nor a long wait after a resend is an RTT.
        for _ in 0..4 {
            p.observe(Outcome::AfterResend, 1300, now);
        }
        assert_eq!(p.first_peak_ms, 1340);
        assert_eq!(p.gap_ms(), 0);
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
            assert_eq!(p.gap_ms(), if child.is_some() { 20 } else { 0 });
        }
        p.source = None;
        p.select(stamp, None, &[2], now + EXPIRY);
        assert_eq!(p.first_peak_ms, 0);
    }
}
