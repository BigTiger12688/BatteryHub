//! Several collections may deliver the same solicited input. They share
//! one reply deadline, independent of the number of collections.
use super::HidDevice;
use crate::hid::traffic;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Outcome<T> {
    Reply(T),
    Elapsed,
    Unavailable,
    Cancelled,
}

pub(super) fn receive<T>(
    readers: &mut Vec<&HidDevice>,
    timeout: u16,
    slice: u16,
    decode: impl FnMut(&[u8]) -> Option<T>,
) -> Outcome<T> {
    let end = Instant::now() + Duration::from_millis(timeout.into());
    round_robin(
        readers,
        slice,
        || {
            traffic::check_deadline()?;
            let left = end.saturating_duration_since(Instant::now());
            let allowed = traffic::inventory_wait(left);
            (left.is_zero() || !allowed.is_zero()).then_some(allowed)
        },
        |d, buf, wait| d.read_timeout(buf, wait).ok(),
        decode,
    )
}

fn round_robin<R, T>(
    readers: &mut Vec<R>,
    slice: u16,
    mut remaining: impl FnMut() -> Option<Duration>,
    mut read: impl FnMut(&R, &mut [u8], i32) -> Option<usize>,
    mut decode: impl FnMut(&[u8]) -> Option<T>,
) -> Outcome<T> {
    let mut buf = [0u8; 1024];
    let mut draining = false;
    while !readers.is_empty() {
        let mut i = 0;
        while i < readers.len() {
            let Some(left) = remaining() else {
                return Outcome::Cancelled;
            };
            if !draining && left.is_zero() {
                // The Windows backend keeps the overlapped read pending on
                // timeout. A previous channel may already have the reply
                // while a different one used the last slice. Check each
                // queue once without any extra wait or outgoing request.
                if readers.len() == 1 {
                    return Outcome::Elapsed;
                }
                draining = true;
                i = 0;
            }
            // Leave time for the other channels in this sweep. A quiet
            // channel is not a device timeout or a command retry.
            let share = left.as_millis() / (readers.len() - i) as u128;
            let wait = if draining {
                0
            } else if readers.len() == 1 {
                left.as_millis().clamp(1, i32::MAX as u128) as i32
            } else {
                share.clamp(1, slice.max(1).into()) as i32
            };
            match read(&readers[i], &mut buf, wait) {
                Some(n) if n <= buf.len() => {
                    if n > 0
                        && let Some(value) = decode(&buf[..n])
                    {
                        return Outcome::Reply(value);
                    }
                    i += 1;
                }
                // A detached handle can fail immediately forever. Retire
                // it for this exchange, leaving healthy siblings in order.
                _ => {
                    readers.remove(i);
                }
            }
        }
        if draining && !readers.is_empty() {
            return Outcome::Elapsed;
        }
    }
    Outcome::Unavailable
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_late_channel_gets_a_turn_within_the_same_window() {
        for count in 1..=16 {
            for winner in 0..count {
                let mut readers: Vec<_> = (0..count).collect();
                let budget = Cell::new(40u64);
                let result = round_robin(
                    &mut readers,
                    50,
                    || Some(Duration::from_millis(budget.get())),
                    |&id, buf, wait| {
                        budget.set(budget.get().checked_sub(wait as u64).unwrap());
                        buf[0] = id;
                        Some(usize::from(id == winner))
                    },
                    |r| r.first().copied(),
                );
                assert_eq!(result, Outcome::Reply(winner));
            }
        }
    }

    #[test]
    fn invalid_frames_dead_handles_and_cancellation_are_distinct() {
        for fail_all in [false, true] {
            let mut readers = vec![0, 1, 2];
            let mut budget = 3;
            let mut calls = 0;
            let result = round_robin(
                &mut readers,
                30,
                || {
                    budget -= 1;
                    (budget >= 0).then_some(Duration::from_millis(10))
                },
                |&id, buf, _| {
                    calls += 1;
                    buf[0] = 0x55;
                    match id {
                        0 => None,
                        1 => Some(1025),
                        _ => (!fail_all).then_some(1),
                    }
                },
                |r| (r[0] == 1).then_some(()),
            );
            assert_eq!(calls, 3);
            if fail_all {
                assert_eq!(result, Outcome::Unavailable);
                assert!(readers.is_empty());
            } else {
                assert_eq!(result, Outcome::Cancelled);
                assert_eq!(readers, [2]);
            }
        }
    }

    #[test]
    fn an_already_queued_reply_wins_over_a_retry() {
        let budget = Cell::new(100u64);
        let mut calls = Vec::new();
        let result = round_robin(
            &mut vec![0, 1],
            50,
            || Some(Duration::from_millis(budget.get())),
            |&id, buf, wait| {
                calls.push((id, wait));
                budget.set(budget.get().checked_sub(wait as u64).unwrap());
                if id == 0 && wait == 0 {
                    buf[0] = 72;
                    Some(1)
                } else {
                    Some(0)
                }
            },
            |r| r.first().copied(),
        );
        assert_eq!(result, Outcome::Reply(72));
        assert_eq!(calls, [(0, 50), (1, 50), (0, 0)]);
    }

    #[test]
    fn multiple_silent_channels_share_one_bounded_wait() {
        let budget = Cell::new(103u64);
        let result = round_robin(
            &mut vec![0, 1, 2, 3],
            30,
            || Some(Duration::from_millis(budget.get())),
            |_, _, wait| {
                assert!((0..=30).contains(&wait));
                assert_eq!(wait == 0, budget.get() == 0);
                budget.set(budget.get().checked_sub(wait as u64).unwrap());
                Some(0)
            },
            |_| Some(()),
        );
        assert_eq!(result, Outcome::Elapsed);
        assert_eq!(budget.get(), 0);
    }
}
