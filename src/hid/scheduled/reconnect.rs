//! Learn whether a receiver announces a reconnect without a host query.
//! Nothing from a queued frame is displayed or used to raise an alert.
use super::Signal;
use std::time::{Duration, Instant};

#[derive(Default)]
enum Window {
    #[default]
    Inactive,
    DrainAfter(Instant),
    Listening,
    Hint(Vec<bool>),
}

/// Evidence belongs only to one open handle, decoder and component layout.
#[derive(Default)]
pub(super) struct Reconnect {
    window: Window,
    confirmations: Vec<u8>,
    single: bool,
}

impl Reconnect {
    // The OS queue must be empty *after* the response window. A delayed
    // duplicate or an unread tail from the last request cannot train us.
    pub(super) fn drained(&mut self, now: Instant) {
        if matches!(self.window, Window::DrainAfter(end) if now >= end) {
            self.window = Window::Listening;
        }
    }

    pub(super) fn hint(&mut self, levels: &[Signal]) {
        if matches!(self.window, Window::Listening)
            && levels.len() == self.confirmations.len() + usize::from(!self.single)
            && let Some(online) = topology(levels)
        {
            self.window = Window::Hint(online);
        }
    }

    // A solicited reply must confirm the independently observed online
    // components. Each component has to prove this twice on separate wakes.
    // A silent wake, stale hint, changed layout or unconfirmed status revokes
    // the longer interval, even if the overall minimum did not change.
    pub(super) fn confirmed(&mut self, levels: &[Signal], now: Instant, timeout: Duration) -> bool {
        let single = levels.len() == 1;
        let slots = if single {
            1
        } else {
            levels.len().saturating_sub(1)
        };
        if single != self.single || slots != self.confirmations.len() {
            self.single = single;
            self.window = Window::Inactive;
            self.confirmations = vec![0; slots];
        }
        let previous = std::mem::take(&mut self.window);
        if all_offline(levels) {
            if matches!(previous, Window::Hint(_)) {
                self.confirmations.fill(0);
            }
            self.window = Window::DrainAfter(now + timeout);
            return !self.confirmations.is_empty() && self.confirmations.iter().all(|n| *n >= 2);
        }
        match previous {
            Window::Inactive => {}
            Window::Hint(active) if topology(levels).as_ref() == Some(&active) => {
                for (count, online) in self.confirmations.iter_mut().zip(active) {
                    if online {
                        *count = count.saturating_add(1);
                    }
                }
            }
            _ => self.confirmations.fill(0),
        }
        false
    }
}

fn all_offline(levels: &[Signal]) -> bool {
    (levels.len() > 1
        || levels
            .first()
            .is_some_and(|s| s.status == "offline" && s.percent < 0))
        && levels.iter().all(|s| {
            !s.online
                && matches!(s.status.as_str(), "" | "offline")
                && !s.low
                && !s.charging
                && !s.full
        })
}

fn topology(levels: &[Signal]) -> Option<Vec<bool>> {
    let (device, parts) = levels.split_first()?;
    if parts.is_empty() {
        return (device.online
            && (0..=100).contains(&device.percent)
            && !matches!(
                device.status.as_str(),
                "unknown" | "error" | "sleeping" | "offline"
            ))
        .then(|| vec![true]);
    }
    if !device.online
        || !(0..=100).contains(&device.percent)
        || !parts.iter().any(|p| p.online)
        || parts.iter().any(|p| {
            p.online
                && (!(0..=100).contains(&p.percent)
                    || matches!(
                        p.status.as_str(),
                        "sleeping" | "unknown" | "error" | "offline"
                    ))
        })
    {
        return None;
    }
    Some(parts.iter().map(|p| p.online).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Component, Device};

    fn packet(active: &[bool]) -> Vec<Signal> {
        let mut d = Device {
            connected: active.iter().any(|&v| v),
            batteries: active
                .iter()
                .map(|&online| Component {
                    online,
                    percent: if online { 65 } else { -1 },
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        d.summarize_batteries();
        super::super::levels(&d)
    }

    const WAIT: Duration = Duration::from_millis(750);

    fn announce(state: &mut Reconnect, at: Instant, live: &[Signal]) {
        state.drained(at + WAIT);
        state.hint(live);
        assert!(!state.confirmed(live, at + WAIT, WAIT));
    }

    #[test]
    fn each_part_must_show_two_independent_confirmed_wakes() {
        let mut learned = Reconnect::default();
        let mut now = Instant::now();
        let off = packet(&[false, false]);
        for active in [[true, false], [true, false], [false, true], [true, true]] {
            assert!(!learned.confirmed(&off, now, WAIT));
            announce(&mut learned, now, &packet(&active));
            now += WAIT * 2;
        }
        assert!(learned.confirmed(&off, now, WAIT));
        assert!(learned.confirmed(&off, now + WAIT, WAIT));
        // A polled return without a prior unsolicited matching signal
        // revokes the allowance for the next offline run.
        learned.drained(now + WAIT * 2);
        assert!(!learned.confirmed(&packet(&[false, true]), now + WAIT * 3, WAIT));
        assert!(!learned.confirmed(&off, now + WAIT * 4, WAIT));
    }

    #[test]
    fn late_replies_incomplete_slots_and_unconfirmed_hints_never_train() {
        let off = packet(&[false, false]);
        let on = packet(&[true, true]);
        for failure in 0..7 {
            let mut learned = Reconnect::default();
            let mut now = Instant::now();
            for _ in 0..5 {
                assert!(!learned.confirmed(&off, now, WAIT));
                let mut seen = on.clone();
                let mut actual = on.clone();
                match failure {
                    0 => seen[1].percent = -1,
                    1 => seen[2].status = "sleeping".into(),
                    2 => actual = packet(&[true, false]),
                    3 => actual = off.clone(),
                    4 => actual[1].status = "unknown".into(),
                    5 => seen = packet(&[true]),
                    _ => {}
                }
                learned.drained(now + if failure == 6 { WAIT / 2 } else { WAIT });
                learned.hint(&seen);
                assert!(!learned.confirmed(&actual, now + WAIT, WAIT));
                now += WAIT * 2;
            }
        }
    }

    #[test]
    fn single_receivers_need_explicit_offline_and_confirmed_wakes() {
        let mut off = packet(&[]);
        off[0].status = "offline".into();
        off[0].percent = -1;
        let mut on = off.clone();
        on[0].status.clear();
        on[0].online = true;
        on[0].percent = 56;
        let mut state = Reconnect::default();
        let mut now = Instant::now();
        for _ in 0..2 {
            assert!(!state.confirmed(&off, now, WAIT));
            announce(&mut state, now, &on);
            now += WAIT * 2;
        }
        assert!(state.confirmed(&off, now, WAIT));
        assert!(!state.confirmed(&packet(&[false]), now, WAIT));
    }
    #[test]
    fn only_explicit_all_offline_frames_allow_a_longer_gap() {
        let off = packet(&[false]);
        let on = packet(&[true]);
        for change in 0..6 {
            let mut state = Reconnect::default();
            let mut now = Instant::now();
            for _ in 0..2 {
                state.confirmed(&off, now, WAIT);
                announce(&mut state, now, &on);
                now += WAIT * 2;
            }
            assert!(state.confirmed(&off, now, WAIT));
            let mut invalid = off.clone();
            match change {
                0 => invalid[0].online = true,
                1 => invalid[1].status = "unknown".into(),
                2 => invalid[1].charging = true,
                3 => invalid = packet(&[false, false]),
                4 => invalid = packet(&[]),
                _ => invalid.clear(),
            }
            assert!(!state.confirmed(&invalid, now + WAIT, WAIT));
            assert!(!state.confirmed(&off, now + WAIT * 2, WAIT));
        }
    }
}
