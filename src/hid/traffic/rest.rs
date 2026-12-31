//! An idle device need not answer a command just to prove that it is idle.
//! Use the device's own input, or a bounded listener hint before first input.
//! Never infer the connection state from this hint.
use super::{Product, revision, state};
use crate::{
    Device,
    energy::{IdleWatch, Mode},
    monitor::{Feed, Monitor},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Rest {
    attachment: Option<(Product, (u64, u64))>,
    hardware: u64,
    recovered: u8,
    quiet: Option<&'static str>,
    last_regular: Option<Instant>,
    read_round: Option<Instant>,
    held_round: Option<Instant>,
    period: Duration,
    custom: bool,
    sleeping: bool,
    continuous: bool,
    // An event wait also requires a currently healthy, unique raw-input
    // subscription at the instant a write would otherwise be admitted.
    events: bool,
    timed: bool,
    monitored: Option<&'static str>,
    // A session-only wait ends on any input unless we can safely transfer
    // an unrelated wake back to the same bounded per-device listener.
    session_stamp: Option<u32>,
    // A registered input path has not yet proved it can deliver events.
    // Auto also needs evidence from this receiver's battery exchange.
    listener_since: Option<Instant>,
    held: bool,
    awaiting: Option<Instant>,
}

impl Rest {
    pub(super) fn cancel(&mut self) {
        self.continuous = false;
        self.events = false;
        self.timed = false;
        self.monitored = None;
        self.session_stamp = None;
        self.listener_since = None;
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
        self.hardware = super::super::hotplug_revision();
        self.last_regular = Some(Instant::now());
        self.listener_since = None;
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
        if self.continuous {
            return self.attachment == Some((pair, stamp))
                && self.quiet.is_some()
                && if self.timed {
                    if self.listener_since.is_some() {
                        self.bounded_break(seconds, age)
                    } else {
                        let period = if self.custom {
                            self.period
                        } else {
                            self.period.max(Duration::from_secs(seconds))
                        };
                        !period.is_zero() && age.saturating_add(period) <= Duration::from_secs(300)
                    }
                } else {
                    self.events || self.listener_since.is_none() || self.bounded_break(seconds, age)
                };
        }
        // Without a usable gauge never enter an open-ended wait. Preserve
        // the bounded retry policy for sleepers and transient status frames.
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

    // No independent input yet. A matching command that timed out and
    // recovered justifies two skipped polls, repeated evidence up to four.
    // Keep the next normal deadline inside five minutes. A first-try success
    // (or loss of the gauge) immediately resets the evidence in record().
    fn bounded_break(&self, seconds: u64, age: Duration) -> bool {
        let rounds = match self.recovered {
            0 => return false,
            1 => 3,
            _ => 5,
        };
        // Personal rules have an independent interval, sometimes much
        // shorter than the standard inventory. Never borrow its deadline.
        let period = if self.custom {
            self.period
        } else {
            self.period.max(Duration::from_secs(seconds))
        };
        if period.is_zero() {
            return false;
        }
        let limit = period.saturating_mul(rounds).min(Duration::from_secs(300));
        // Use a small scheduling tolerance, never an extra polling interval.
        age.saturating_add(period) <= limit.saturating_add((period / 8).min(Duration::from_secs(3)))
    }

    // A different headset being plugged in must not revoke the keyboard's
    // wait. Accept only a fully accounted-for journal of unrelated changes.
    // Unknown notifications, sleep/resume, rule edits and reattachment all
    // invalidate the old evidence, even if the path is reused.
    fn sync_attachment(&mut self, stamp: (u64, u64)) {
        let Some((pair, old)) = self.attachment else {
            return;
        };
        if stamp == old {
            return;
        }
        let hardware = super::super::hotplug_revision();
        if unrelated(pair, old, stamp, self.hardware, hardware) {
            self.hardware = hardware;
            self.attachment = Some((pair, stamp));
        } else {
            *self = Self::default();
        }
    }

    pub(super) fn guarded(&self, stamp: (u64, u64)) -> bool {
        self.continuous
            && self.awaiting.is_some()
            && self.attachment.is_some_and(|(_, s)| s == stamp)
    }

    pub(super) fn event_wait(&self, stamp: (u64, u64)) -> bool {
        self.events && self.guarded(stamp)
    }
    pub(super) fn failed_listener(&mut self, stamp: (u64, u64)) -> Option<Product> {
        let (pair, old) = self.attachment?;
        if old != stamp
            || !self.events
            || self.awaiting.is_none()
            || crate::activity::listener_healthy(pair, self.monitored?)
        {
            return None;
        }
        self.cancel();
        Some(pair)
    }

    fn session_changed(&self, current: Option<u32>) -> bool {
        self.awaiting.is_some() && self.session_stamp.is_some() && self.session_stamp != current
    }

    // The mouse can end session idle before the keyboard has ever typed.
    // Transfer the remaining wait only for a known, unrelated wake. Do not
    // reset either clock: a later keypress must still interrupt the wait.
    fn resume_listener(
        &mut self,
        since: Instant,
        other_input: bool,
        interval: Option<u64>,
        now: Instant,
    ) {
        if other_input
            && self.session_stamp.is_some()
            && self.awaiting.is_some_and(|start| since <= start)
            && let Some(last) = self.last_regular
            && let Some(seconds) = interval.filter(|s| *s > 0)
            && self.bounded_break(seconds, now.saturating_duration_since(last))
        {
            self.session_stamp = None;
            self.listener_since = Some(since);
        }
    }

    pub(super) fn automatic_poll(&self, pair: Product, key: &str) -> bool {
        if self.custom {
            super::IDLE_CUSTOM.get() == Some(pair)
        } else {
            super::IDLE_EXEMPT
                .with_borrow(|keys| keys.as_ref().is_some_and(|exempt| !exempt.contains(key)))
        }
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
    pub(super) fn safe_supplement_hold(&self, pair: Product) -> bool {
        self.events
            && self.continuous
            && self.attachment == Some((pair, revision()))
            && self.quiet.is_some_and(|kind| {
                crate::activity::listener_healthy(pair, kind)
                    && self.listener_since.map_or_else(
                        || crate::activity::quiet_source(pair, kind),
                        |since| crate::activity::quiet_listener(pair, kind, since),
                    )
            })
    }
    pub(super) fn should_hold(
        &mut self,
        pair: Product,
        now: Instant,
        interval: Option<u64>,
    ) -> bool {
        let stamp = revision();
        self.sync_attachment(stamp);
        let (Some(kind), Some(last)) = (self.quiet, self.last_regular) else {
            return false;
        };
        if self.events && !crate::activity::listener_healthy(pair, kind) {
            self.cancel();
            return false;
        }
        let round = super::SCAN_END.get();
        let held_here =
            round.is_some() && self.held_round == round && self.attachment == Some((pair, stamp));
        if (!held_here
            && !self.eligible(pair, stamp, interval, now.saturating_duration_since(last)))
            || match self.session_stamp {
                Some(stamp) => crate::idle::input_stamp() != Some(stamp),
                None if let Some(since) = self.listener_since => {
                    (!self.events && now.saturating_duration_since(since) < Duration::from_secs(60))
                        || !crate::activity::quiet_listener(pair, kind, since)
                }
                None => !crate::activity::quiet_source(pair, kind),
            }
        {
            return false;
        }
        self.held_round = round;
        self.held = true;
        self.awaiting.get_or_insert(now);
        true
    }
}

pub(super) fn unrelated(
    pair: Product,
    old: (u64, u64),
    stamp: (u64, u64),
    previous: u64,
    hardware: u64,
) -> bool {
    let count = hardware.saturating_sub(previous);
    old.1 == stamp.1
        && count > 0
        && stamp.0.checked_sub(old.0) == Some(count)
        && !super::super::Refresh::since(false, previous, hardware).includes(pair)
}
// Called from the existing budget tick. Resolve all preferences outside
// the traffic lock. Never replace a verified per-device wait with a global one.
pub(crate) fn configure_rest(
    m: &Monitor,
    quiet: &BTreeSet<Product>,
    listening: &BTreeMap<Product, Instant>,
    period: Duration,
    idle_session: Option<u32>,
) -> BTreeSet<Product> {
    let mut eligible = Vec::new();
    if m.settings.adaptive_poll && (!quiet.is_empty() || !listening.is_empty()) {
        for d in &m.devices {
            let Some(pair) = d.input_id else { continue };
            let kind = match d.kind.as_str() {
                "keyboard" => "keyboard",
                "mouse" => "mouse",
                _ => continue,
            };
            let feed = Feed::of(&d.key);
            if (!quiet.contains(&pair) && !listening.contains_key(&pair))
                || !matches!(feed, Feed::Standard | Feed::Custom)
                || d.via != crate::hid::WIRELESS
                || d.receiver_only
                || (d.poll_deferred && !d.idle_retained())
                || d.inventory_incomplete
                || d.no_response
                || !(d.live() || d.sleeping_for_display() || d.idle_retained())
                || d.charging
                || d.low_signal
                || d.pending_until.is_some()
                || !m.settings.visible(d)
                || m.devices.iter().any(|other| {
                    other.key != d.key
                        && (other.input_id == Some(pair) || other.usb_id == Some(pair))
                })
            {
                continue;
            }
            let policy = super::custom::power_policy(d);
            if policy.prefer_activity && policy.mode == Mode::Adaptive {
                let continuous = (d.live() || d.idle_retained())
                    && (0..=100).contains(&d.percent)
                    && d.percent > (m.settings.display_levels(&d.key)[0] + 2).min(100);
                let healthy = crate::activity::listener_healthy(pair, kind);
                let (session_stamp, listener_since) =
                    if quiet.contains(&pair) && crate::activity::can_identify(d, &m.devices) {
                        (None, None)
                    } else if continuous
                        && healthy
                        && policy.idle_watch != IdleWatch::Timed
                        && let Some(&since) = listening.get(&pair)
                    {
                        (None, Some(since))
                    } else if continuous
                        && idle_session.is_some()
                        && quiet.contains(&pair)
                        && crate::activity::unobserved_receiver(d, &m.devices)
                    {
                        (idle_session, None)
                    } else if continuous && let Some(&since) = listening.get(&pair) {
                        (None, Some(since))
                    } else {
                        continue;
                    };
                eligible.push((
                    d.key.as_str(),
                    pair,
                    kind,
                    d.asleep,
                    feed == Feed::Custom,
                    continuous,
                    session_stamp,
                    listener_since,
                    policy.idle_watch,
                    healthy,
                ));
            }
        }
    }
    // Resolve the source before acquiring the traffic lock. The absence
    // of a matching keyboard event alone cannot identify a mouse wake.
    let sources = if idle_session.is_none() && !listening.is_empty() {
        crate::activity::wake_sources(&m.devices)
    } else {
        None
    };
    let mut guarded = BTreeSet::new();
    let mut st = state();
    let interval = st.adaptive;
    let stamp = revision();
    for (key, stats) in &mut st.stats {
        let rest = &mut stats.rest;
        let previous = rest.attachment;
        rest.sync_attachment(stamp);
        if let Some((pair, old)) = previous
            && old != stamp
            && rest.attachment == Some((pair, stamp))
        {
            stats.watch.retain_attachment(pair, old, stamp);
        }
        rest.quiet = None;
        if let Some(&(
            _,
            pair,
            kind,
            asleep,
            custom,
            continuous,
            session_stamp,
            listener_since,
            mode,
            healthy,
        )) = eligible
            .iter()
            .find(|&&(k, p, ..)| k == key && rest.attachment.is_some_and(|(pair, _)| pair == p))
        {
            let verified = session_stamp.is_none() && listener_since.is_none();
            let events = continuous
                && healthy
                && session_stamp.is_none()
                && allow_events(mode, verified, stats.watch.sensitive(pair, stamp));
            if listener_since.is_some() && rest.recovered == 0 && !events {
                continue;
            }
            if events && verified {
                stats.watch.remember(pair, kind, stamp, verified);
            }
            if events {
                rest.session_stamp = None;
                rest.listener_since = listener_since;
            }
            rest.monitored = events.then_some(kind);
            rest.events = events;
            rest.timed = mode == IdleWatch::Timed;
            if let Some(since) = listener_since {
                rest.resume_listener(
                    since,
                    sources.as_ref().is_some_and(|keys| !keys.contains(key)),
                    interval,
                    Instant::now(),
                );
            }
            if rest.awaiting.is_none() || (rest.listener_since.is_some() && session_stamp.is_some())
            {
                rest.session_stamp = session_stamp;
                rest.listener_since = listener_since;
            } else if rest.session_stamp != session_stamp || rest.listener_since != listener_since {
                continue;
            }
            rest.period = if custom {
                stats.cadence.unwrap_or_default()
            } else {
                period.max(stats.cadence.unwrap_or_default())
            };
            rest.continuous = continuous;
            rest.custom = custom;
            rest.quiet = Some(kind);
            rest.sleeping = asleep;
            if continuous {
                guarded.insert(pair);
            }
        }
    }
    guarded
}

// Never interpret a timeout alone as "asleep". For adaptive cold starts
// require an actual matched recovery as well as a reliable input route.
fn allow_events(mode: IdleWatch, observed: bool, sensitive: bool) -> bool {
    match mode {
        IdleWatch::Auto => observed || sensitive,
        IdleWatch::Events => true,
        IdleWatch::Timed => false,
    }
}

// This path cannot depend on a Raw Input event, an open standard-device
// wake scan or an input timestamp being monotonic.
pub(crate) fn take_session_wakes(devices: &[Device], current: Option<u32>) -> Vec<String> {
    let mut keys = Vec::new();
    let mut st = state();
    for (key, m) in &mut st.stats {
        let rest = &mut m.rest;
        if !rest.session_changed(current) {
            continue;
        }
        rest.sync_attachment(revision());
        if rest.awaiting.is_some()
            && rest.attachment.is_some_and(|(pair, _)| {
                devices
                    .iter()
                    .any(|d| d.key == *key && d.input_id == Some(pair) && d.connected && !d.asleep)
            })
        {
            keys.push(key.clone());
        }
        rest.cancel();
    }
    keys
}

pub(crate) fn idle_guarded(key: &str) -> bool {
    state().stats.get_mut(key).is_some_and(|m| {
        let stamp = revision();
        m.rest.sync_attachment(stamp);
        m.rest.guarded(stamp)
    })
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
            rest.sync_attachment(stamp);
            if rest.awaiting.is_none_or(|since| *at < since) {
                return false;
            }
            rest.cancel();
            m.watch.waking = true;
            !paused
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
    fn event_wait_has_no_fourth_poll_and_cannot_survive_listener_loss() {
        let stamp = (12, 9);
        let pair = (0xfe01, 0xc200);
        let now = Instant::now();
        for custom in [true, false] {
            for kind in ["mouse", "keyboard"] {
                for observed in [false, true] {
                    let mut r = Rest {
                        attachment: Some((pair, stamp)),
                        continuous: true,
                        custom,
                        quiet: Some(kind),
                        monitored: Some(kind),
                        awaiting: Some(now),
                        period: Duration::from_secs(60),
                        recovered: 1,
                        listener_since: (!observed).then_some(now),
                        events: allow_events(IdleWatch::Auto, observed, true),
                        ..Default::default()
                    };
                    assert!(r.event_wait(stamp));
                    assert!(!r.event_wait((13, 9)));
                    for round in 1..=1440 {
                        assert!(r.eligible(pair, stamp, Some(60), Duration::from_secs(round * 60)));
                    }
                    assert!(!r.eligible((pair.0, 9), stamp, Some(60), Duration::ZERO));
                    assert!(!r.eligible(pair, (12, 10), Some(60), Duration::ZERO));
                    assert!(!r.eligible(pair, stamp, None, Duration::ZERO));
                    assert_eq!(r.failed_listener(stamp), Some(pair));
                    assert_eq!(r.failed_listener(stamp), None);
                    assert!(!r.event_wait(stamp));
                    assert!(!r.eligible(pair, stamp, Some(60), Duration::ZERO));
                }
            }
        }
    }

    #[test]
    fn automatic_needs_evidence_and_timed_waits_respect_the_actual_interval() {
        assert!(!allow_events(IdleWatch::Auto, false, false));
        assert!(allow_events(IdleWatch::Auto, true, false));
        assert!(allow_events(IdleWatch::Events, false, false));
        assert!(!allow_events(IdleWatch::Timed, true, true));
        let mut r = Rest {
            attachment: Some(((1, 2), (1, 2))),
            quiet: Some("mouse"),
            continuous: true,
            timed: true,
            awaiting: Some(Instant::now()),
            ..Default::default()
        };
        let ok = |r: &Rest, age| r.eligible((1, 2), (1, 2), Some(60), Duration::from_secs(age));
        assert!(!r.event_wait((1, 2)));
        assert!(ok(&r, 239));
        assert!(!ok(&r, 299));
        r.custom = true;
        r.period = Duration::from_secs(5);
        assert!(ok(&r, 294));
        assert!(!ok(&r, 296));
        r.listener_since = Some(Instant::now());
        assert!(!ok(&r, 5));
        r.recovered = 1;
        assert!(ok(&r, 10));
        assert!(!ok(&r, 15));
    }

    #[test]
    fn session_wake_requires_an_actual_deferral_and_never_replaces_raw_input() {
        for custom in [false, true] {
            let mut r = Rest {
                custom,
                continuous: true,
                session_stamp: Some(u32::MAX),
                ..Default::default()
            };
            assert!(!r.session_changed(Some(0)));
            r.awaiting = Some(Instant::now());
            assert!(!r.session_changed(Some(u32::MAX)));
            assert!(r.session_changed(Some(0)));
            assert!(r.session_changed(None));
            r.session_stamp = None;
            assert!(!r.session_changed(Some(23)));
            assert!(!r.session_changed(None));
            r.session_stamp = Some(24);
            r.cancel();
            assert!(!r.session_changed(Some(25)));
        }
    }

    #[test]
    fn session_resume_keeps_only_the_remainder_of_a_verified_unrelated_wait() {
        let start = Instant::now();
        for (other, registered, age, recovered, transfer) in [
            (true, 0, 130, 2, true),
            (false, 0, 130, 2, false),
            (true, 65, 130, 2, false),
            (true, 0, 130, 0, false),
            (true, 0, 310, 2, false),
        ] {
            let mut r = Rest {
                recovered,
                period: Duration::from_secs(60),
                session_stamp: Some(2),
                awaiting: Some(start + Duration::from_secs(60)),
                last_regular: Some(start),
                ..Default::default()
            };
            let at = start + Duration::from_secs(registered);
            r.resume_listener(at, other, Some(60), start + Duration::from_secs(age));
            assert_eq!(r.session_changed(Some(3)), !transfer);
            assert_eq!(r.listener_since, transfer.then_some(at));
            assert_eq!(r.awaiting, Some(start + Duration::from_secs(60)));
            assert_eq!(r.last_regular, Some(start));
        }
    }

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
    fn only_automatic_work_can_wait_and_rules_are_isolated() {
        let pair = (1, 2);
        let mut r = Rest::default();
        super::super::protect_idle(["other".to_owned()].into());
        assert!(r.automatic_poll(pair, "keyboard"));
        assert!(!r.automatic_poll(pair, "other"));
        r.custom = true;
        assert!(!r.automatic_poll(pair, "keyboard"));
        super::super::IDLE_CUSTOM.set(Some(pair));
        assert!(r.automatic_poll(pair, "keyboard"));
        assert!(!r.automatic_poll((1, 3), "keyboard"));
        super::super::IDLE_CUSTOM.set(None);
        super::super::IDLE_EXEMPT.replace(None);
    }

    #[test]
    fn unknown_hardware_changes_and_rule_edits_cancel_an_open_wait() {
        for stamp in [(1, 2), (3, 4)] {
            let mut r = Rest::default();
            r.finish((5, 6), (1, 4), false);
            r.continuous = true;
            r.awaiting = Some(Instant::now());
            r.sync_attachment(stamp);
            assert!(r.attachment.is_none() && r.awaiting.is_none());
        }
    }

    #[test]
    fn verified_idle_waits_through_repeated_deadlines_until_the_device_returns() {
        for kind in ["keyboard", "mouse"] {
            for custom in [false, true] {
                let mut r = Rest::default();
                let pair = (9, 7);
                let stamp = (2, 8);
                r.finish(pair, stamp, false);
                r.custom = custom;
                r.continuous = true;
                r.quiet = Some(kind);
                assert!(!r.guarded(stamp));
                for sec in [60, 120, 180, 360, 3600, 86400] {
                    let age = Duration::from_secs(sec);
                    assert!(r.eligible(pair, stamp, Some(60), age));
                    r.awaiting.get_or_insert(Instant::now());
                    assert!(r.guarded(stamp));
                    assert!(!r.guarded((3, 8)));
                    assert!(!r.eligible(pair, (2, 9), Some(60), age));
                    assert!(!r.eligible((9, 8), stamp, Some(60), age));
                    assert!(!r.eligible(pair, stamp, None, age));
                }
                r.cancel();
                assert!(!r.guarded(stamp));
                assert!(!r.eligible(pair, stamp, Some(60), Duration::from_secs(60)));
            }
        }
    }

    #[test]
    fn cold_listeners_require_recovery_and_recheck_even_without_an_input() {
        let pair = (9, 7);
        let stamp = (1, 2);
        for kind in ["keyboard", "mouse"] {
            for custom in [false, true] {
                let mut r = Rest::default();
                let eligible =
                    |r: &Rest, secs| r.eligible(pair, stamp, Some(60), Duration::from_secs(secs));
                for (retry, last_hold) in [(false, 0), (true, 120), (true, 240), (false, 0)] {
                    r.finish(pair, stamp, retry);
                    r.listener_since = Some(Instant::now());
                    r.custom = custom;
                    r.period = Duration::from_secs(60);
                    r.quiet = Some(kind);
                    r.continuous = true;
                    for age in [60, 120, 180, 240, 300, 3600] {
                        assert_eq!(eligible(&r, age), age <= last_hold);
                    }
                    assert!(!r.eligible(pair, stamp, Some(300), Duration::from_secs(300)));
                    if custom && retry {
                        r.period = Duration::from_secs(5);
                        assert!(eligible(&r, 10));
                        assert!(!eligible(&r, 25));
                        r.period = Duration::ZERO;
                        assert!(!eligible(&r, 5));
                    }
                    assert!(!r.eligible(pair, (1, 3), Some(60), Duration::from_secs(60)));
                    assert!(!r.eligible((8, 7), stamp, Some(60), Duration::from_secs(60)));
                    r.cancel();
                    assert!(r.listener_since.is_none());
                }
            }
        }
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
