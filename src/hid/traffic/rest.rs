//! A device which has repeatedly needed a second gauge write may be
//! expensive to disturb. Never infer its connection state from this hint.
use super::{Product, revision, state};
use crate::{
    Device,
    energy::Mode,
    monitor::{Feed, Monitor},
};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Rest {
    attachment: Option<(Product, (u64, u64))>,
    recovered: u8,
    quiet: Option<&'static str>,
    last_regular: Option<Instant>,
    read_round: Option<Instant>,
    held_round: Option<Instant>,
    period: Duration,
    custom: bool,
    sleeping: bool,
    held: bool,
    awaiting: Option<Instant>,
}

impl Rest {
    pub(super) fn cancel(&mut self) {
        self.quiet = None;
        self.held_round = None;
        self.held = false;
        self.awaiting = None;
    }
    pub(super) fn finish(&mut self, pair: Product, stamp: (u64, u64), recovered: bool) {
        self.record(pair, stamp, recovered, super::SCAN_END.get());
    }

    fn record(
        &mut self,
        pair: Product,
        stamp: (u64, u64),
        recovered: bool,
        round: Option<Instant>,
    ) {
        if self.attachment != Some((pair, stamp)) {
            *self = Self {
                attachment: Some((pair, stamp)),
                ..Default::default()
            };
        }
        self.last_regular = Some(Instant::now());
        self.held = false;
        self.held_round = None;
        self.awaiting = None;
        // Two HID collections in a single inventory are not independent
        // evidence. Any ordinary success resets the sequence.
        if recovered && round.is_some() && round == self.read_round {
            return;
        }
        self.read_round = round;
        self.recovered = if recovered {
            self.recovered.saturating_add(1)
        } else {
            0
        };
    }

    fn eligible(
        &self,
        pair: Product,
        stamp: (u64, u64),
        interval: Option<u64>,
        age: Duration,
    ) -> bool {
        let Some(seconds) = interval.filter(|s| *s > 0) else {
            return false;
        };
        // A live device can miss one routine poll at most. Require two
        // independent recoveries, never a single transient timeout. Known
        // sleepers have a longer watchdog in case input delivery stops.
        let cap = if self.sleeping { 300 } else { 150 };
        let period = self.period.max(Duration::from_secs(seconds));
        !self.custom
            && self.attachment == Some((pair, stamp))
            && (self.sleeping || self.recovered >= 2)
            && self.quiet.is_some()
            && (self.sleeping
                || (self.awaiting.is_none()
                    && age
                        < period
                            .saturating_mul(2)
                            .saturating_sub(Duration::from_millis(500))))
            && age.saturating_add(period) <= Duration::from_secs(cap)
    }

    pub(super) fn quiet_custom(&self) -> bool {
        self.custom
            && self.attachment.is_some_and(|(pair, stamp)| {
                stamp == revision()
                    && self
                        .quiet
                        .is_some_and(|kind| crate::activity::quiet_source(pair, kind))
            })
    }
    pub(super) fn should_hold(
        &mut self,
        pair: Product,
        now: Instant,
        interval: Option<u64>,
    ) -> bool {
        let (Some(kind), Some(last)) = (self.quiet, self.last_regular) else {
            return false;
        };
        let round = super::SCAN_END.get();
        let stamp = revision();
        let held_here =
            round.is_some() && self.held_round == round && self.attachment == Some((pair, stamp));
        if (!held_here
            && !self.eligible(pair, stamp, interval, now.saturating_duration_since(last)))
            || !crate::activity::quiet_source(pair, kind)
        {
            return false;
        }
        self.held_round = round;
        self.held = true;
        self.awaiting.get_or_insert(now);
        true
    }
}

// Called from the existing budget tick. Resolve all preferences outside
// the traffic lock. Only the unique raw-input owner may interrupt a wait.
pub(crate) fn configure_rest(m: &Monitor, quiet: &BTreeSet<Product>, period: Duration) {
    let mut eligible = Vec::new();
    if m.settings.adaptive_poll && !quiet.is_empty() {
        for d in &m.devices {
            let Some(pair) = d.input_id else { continue };
            let kind = match d.kind.as_str() {
                "keyboard" => "keyboard",
                "mouse" => "mouse",
                _ => continue,
            };
            let feed = Feed::of(&d.key);
            if !quiet.contains(&pair)
                || !matches!(feed, Feed::Standard | Feed::Custom)
                || d.via != crate::hid::WIRELESS
                || d.receiver_only
                || d.poll_deferred
                || d.inventory_incomplete
                || d.no_response
                || !(d.live() || d.sleeping_for_display())
                || d.charging
                || d.low_signal
                || d.pending_until.is_some()
                || !m.settings.visible(d)
                || !crate::activity::can_identify(d, &m.devices)
                || m.devices.iter().any(|other| {
                    other.key != d.key
                        && (other.input_id == Some(pair) || other.usb_id == Some(pair))
                })
            {
                continue;
            }
            let policy = super::custom::power_policy(d);
            if policy.prefer_activity && policy.mode == Mode::Adaptive {
                eligible.push((d.key.as_str(), pair, kind, d.asleep, feed == Feed::Custom));
            }
        }
    }
    let mut st = state();
    for (key, stats) in &mut st.stats {
        let rest = &mut stats.rest;
        rest.quiet = None;
        if let Some(&(_, _, kind, asleep, custom)) = eligible
            .iter()
            .find(|&&(k, p, ..)| k == key && rest.attachment.is_some_and(|(pair, _)| pair == p))
        {
            rest.period = period.max(stats.cadence.unwrap_or_default());
            rest.custom = custom;
            rest.quiet = Some(kind);
            rest.sleeping = asleep;
        }
    }
}

pub(crate) fn cancel_rest(key: &str) {
    if let Some(m) = state().stats.get_mut(key) {
        m.rest.cancel();
    }
}
pub(crate) fn rested(key: &str) -> bool {
    state().stats.get_mut(key).is_some_and(|m| {
        if std::mem::take(&mut m.rest.held) && m.skipped {
            m.skipped = false;
            return true;
        }
        false
    })
}

pub(crate) fn take_input_wakes(devices: &[Device]) -> Vec<String> {
    if !state().stats.values().any(|m| m.rest.awaiting.is_some()) {
        return vec![];
    }
    let mut keys = crate::activity::input_times(devices);
    if keys.is_empty() {
        return vec![];
    }
    let stamp = revision();
    let mut st = state();
    keys.retain(|key, at| {
        let paused = st.prefs.get(key) == Some(&super::Interaction::Passive);
        st.stats.get_mut(key).is_some_and(|m| {
            let rest = &mut m.rest;
            rest.awaiting.is_some_and(|since| *at >= since)
                && rest.awaiting.take().is_some()
                && !paused
                && m.policy.interaction != super::Interaction::Passive
                && rest.attachment.is_some_and(|(pair, s)| {
                    s == stamp
                        && devices
                            .iter()
                            .any(|d| d.key == *key && d.input_id == Some(pair))
                })
        })
    });
    keys.into_keys().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_collections_are_one_round_and_a_real_observation_disarms_the_wake() {
        let mut r = Rest::default();
        let at = Instant::now();
        for _ in 0..2 {
            r.record((1, 2), (3, 4), true, Some(at));
        }
        assert_eq!(r.recovered, 1);
        r.record((1, 2), (3, 4), true, Some(at + Duration::from_secs(60)));
        assert_eq!(r.recovered, 2);
        r.held = true;
        r.awaiting = Some(at);
        r.held_round = Some(at);
        r.cancel();
        assert!(!r.held && r.awaiting.is_none() && r.held_round.is_none());
    }

    #[test]
    fn quiet_history_is_bounded_and_only_valid_for_this_attachment() {
        let mut rest = Rest::default();
        let pair = (8, 9);
        let stamp = (1, 3);
        let ok =
            |rest: &Rest, secs| rest.eligible(pair, stamp, Some(60), Duration::from_secs(secs));
        rest.finish(pair, stamp, true);
        rest.quiet = Some("keyboard");
        assert!(!ok(&rest, 60));
        rest.finish(pair, stamp, true);
        assert!(ok(&rest, 60));
        rest.period = Duration::from_secs(120);
        assert!(!ok(&rest, 60));
        rest.period = Duration::ZERO;
        rest.awaiting = Some(Instant::now());
        assert!(!ok(&rest, 60));
        rest.awaiting = None;
        assert!(!ok(&rest, 120));
        assert!(!rest.eligible(pair, stamp, None, Duration::from_secs(60)));
        assert!(!rest.eligible(pair, (1, 4), Some(60), Duration::from_secs(60)));
        assert!(!rest.eligible((8, 10), stamp, Some(60), Duration::from_secs(60)));
        assert!(!rest.eligible(pair, stamp, Some(90), Duration::from_secs(90)));
        rest.finish(pair, stamp, false);
        assert!(!ok(&rest, 60));
        rest.sleeping = true;
        assert!(ok(&rest, 180));
        assert!(!ok(&rest, 300));
        rest.finish(pair, (1, 4), true);
        assert!(rest.quiet.is_none());
        assert!(rest.awaiting.is_none());
    }
}
