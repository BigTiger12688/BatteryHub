//! Local evidence only. Never request traffic in order to train the scheduler.
use super::*;
use crate::energy::{IdleWatch, Mode};

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Counters {
    timer_reads: u64,
    wake_reads: u64,
    priority_reads: u64,
    pub(super) idle_holds: u64,
    pub(super) covered_polls: u64,
    watchdog_reads: u64,
    pub(super) passive_reports: u64,
    event_wait: bool,
}

#[derive(Default, Clone, Copy)]
pub(super) enum Reason {
    #[default]
    Timer,
    Watchdog,
    Wake,
    Priority,
}
impl Counters {
    pub(super) fn read(&mut self, reason: Reason) {
        match reason {
            Reason::Timer => self.timer_reads += 1,
            Reason::Watchdog => {
                self.timer_reads += 1;
                self.watchdog_reads += 1;
            }
            Reason::Wake => self.wake_reads += 1,
            Reason::Priority => self.priority_reads += 1,
        }
    }
    pub(super) fn snapshot(mut self, waiting: bool) -> Option<Self> {
        self.event_wait = waiting;
        (waiting
            || self.timer_reads
                | self.wake_reads
                | self.priority_reads
                | self.idle_holds
                | self.covered_polls
                | self.passive_reports
                != 0)
            .then_some(self)
    }
}

impl Batch {
    pub(super) fn read_reason(&self, st: &State, now: Instant) -> Reason {
        let m = self.key.as_ref().and_then(|key| st.stats.get(key));
        if manual_active(now, st.manual) {
            Reason::Priority
        } else if m.is_some_and(|m| m.watch.waking) {
            Reason::Wake
        } else if let Some((pair, at, reason)) = m.and_then(|m| m.watch.scheduled)
            && pair == self.pair
            && now.saturating_duration_since(at) < Duration::from_secs(12)
        {
            reason
        } else if m.is_some_and(|m| m.urgent) {
            Reason::Priority
        } else if self.targeted_at.is_some() {
            Reason::Wake
        } else if m.is_some_and(|m| m.rest.guarded(revision())) {
            Reason::Watchdog
        } else {
            Reason::Timer
        }
    }
}

type Measurement = (Product, (u64, u64), String, Instant, i64);
#[derive(Default)]
pub(super) struct Watch {
    pub(super) counters: Counters,
    // Only a successful, actually transferred measurement can advance the
    // clock. Cache replays, directory and link replies never do.
    last: Option<Measurement>,
    learned: bool,
    pub(super) waking: bool,
    scheduled: Option<(Product, Instant, Reason)>,
    pub(super) due: Option<Instant>,
    pub(super) checkpoint: Option<Checkpoint>,
}

impl Watch {
    pub(super) fn retain_attachment(
        &mut self,
        pair: Product,
        previous: (u64, u64),
        current: (u64, u64),
    ) {
        if let Some((p, stamp, ..)) = &mut self.last
            && *p == pair
            && *stamp == previous
        {
            *stamp = current;
        }
    }
    pub(super) fn next_due(&self, b: &Batch, cadence: Option<Duration>) -> Option<Instant> {
        let (pair, stamp, route, at, _) = self.last.as_ref()?;
        if *pair != b.pair
            || *stamp != revision()
            || route != &b.route
            || b.policy.mode != Mode::Adaptive
            || !b.policy.prefer_activity
            || b.policy.idle_watch == IdleWatch::Timed
        {
            return None;
        }
        at.checked_add(cadence?.min(Duration::from_secs(3600)))
    }
    pub(super) fn measured(&mut self, b: &Batch, report: Report, stamp: (u64, u64)) {
        self.due = None;
        self.waking = false;
        self.scheduled = None;
        self.checkpoint = None;
        if report != Report::Gauge || b.sends == 0 {
            self.last = None;
            self.learned = false;
            return;
        }
        if !self
            .last
            .as_ref()
            .is_some_and(|(p, s, r, ..)| *p == b.pair && *s == stamp && *r == b.route)
        {
            self.learned = false;
        }
        // A matched retry while quiet is evidence of expensive polling,
        // never proof the peripheral is asleep. Do not train on busy typing.
        if b.stages.measurement_retried() && crate::activity::recent_activity(b.pair) != Some(true)
        {
            self.learned = true;
        }
        self.last = Some((
            b.pair,
            stamp,
            b.route.clone(),
            Instant::now(),
            chrono::Utc::now().timestamp(),
        ));
    }
    pub(super) fn sensitive(&self, pair: Product, stamp: (u64, u64)) -> bool {
        self.learned
            && self
                .last
                .as_ref()
                .is_some_and(|(p, s, ..)| *p == pair && *s == stamp)
    }
    pub(super) fn remember(
        &mut self,
        pair: Product,
        kind: &str,
        stamp: (u64, u64),
        known_input: bool,
    ) {
        if let Some((p, s, route, _, at)) = &self.last
            && *p == pair
            && *s == stamp
            && !route.is_empty()
            && known_input
        {
            self.checkpoint = Some(Checkpoint {
                pair,
                kind: kind.to_owned(),
                route: route.clone(),
                at: *at,
            });
        }
    }
}

impl Stats {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn idle_hold(
        &mut self,
        pair: Product,
        key: &str,
        policy: PowerPolicy,
        now: Instant,
        manual: Option<Instant>,
        interval: Option<u64>,
        supplement: bool,
    ) -> bool {
        if focused()
            || !self.can_delay(now, manual)
            || self.recent
            || !policy.prefer_activity
            || policy.mode != Mode::Adaptive
            || interval.is_none()
        {
            return false;
        }
        if supplement {
            // The listener keeps consuming unsolicited packets. Suppress
            // only the start of an optional write, never an in-flight reply.
            return self.rest.safe_supplement_hold(pair);
        }
        self.rest.automatic_poll(pair, key) && self.rest.should_hold(pair, now, interval)
    }
}

// Persist no input event, key, unredacted path or packet. A previous
// attachment cannot establish an online state in the new process.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Checkpoint {
    pair: Product,
    kind: String,
    route: String,
    at: i64,
}

pub(crate) fn checkpoint(key: &str) -> Option<Checkpoint> {
    let st = state();
    let m = st.stats.get(key)?;
    let c = m.watch.checkpoint.as_ref()?;
    (!m.urgent
        && !m.recent
        && st.adaptive.is_some()
        && m.watch
            .last
            .as_ref()
            .is_some_and(|(_, s, ..)| *s == revision())
        && crate::activity::listener_healthy(c.pair, &c.kind))
    .then(|| c.clone())
}
pub(crate) fn restore_hint(key: &str, hint: Checkpoint) {
    let mut st = state();
    if st.hints.len() < LIMIT
        && (1..=1024).contains(&key.len())
        && hint.route.len() <= 32
        && !hint.route.is_empty()
        && matches!(hint.kind.as_str(), "keyboard" | "mouse")
    {
        st.hints.insert(key.to_owned(), hint);
    }
}
pub(crate) fn forget_hints(key: Option<&str>) {
    let mut st = state();
    st.hints.retain(|k, _| key.is_some_and(|v| v != k));
    st.startup.retain(|k, _| key.is_some_and(|v| v != k));
    for (k, m) in &mut st.stats {
        if key.is_none_or(|v| v == k) {
            m.watch.learned = false;
            m.watch.checkpoint = None;
        }
    }
}

pub(super) struct Startup {
    hardware: u64,
    low: i32,
    hint: Checkpoint,
    stamp: (u64, u64),
    deadline: Instant,
    held: bool,
}

impl Startup {
    pub(super) fn reconfigure(&mut self, key: &str, s: &Settings, interval_changed: bool) -> bool {
        if !s.record
            || !s.adaptive_poll
            || s.devices
                .get(key)
                .is_some_and(|p| p.hidden || p.query_mode == Interaction::Passive)
        {
            return false;
        }
        if interval_changed
            || self.low != s.display_levels(key)[0]
            || s.devices
                .get(key)
                .is_some_and(|p| p.query_mode != Interaction::Normal)
        {
            self.deadline = Instant::now();
            return self.held;
        }
        true
    }
    pub(super) fn waiting(&self) -> bool {
        self.held && self.stamp == revision() && Instant::now() < self.deadline
    }
}
impl Checkpoint {
    fn remaining(&self, d: &crate::Device, now: i64, low: i32, period: u64) -> Option<Duration> {
        let age = u64::try_from(now.checked_sub(self.at)?).ok()?;
        if d.kind != self.kind
            || d.via != crate::hid::WIRELESS
            || d.receiver_only
            || d.cached_at?.abs_diff(self.at) > 2
            || d.percent <= low
            || d.percent > 100
            || !d.level.is_empty()
            || !d.batteries.is_empty()
            || d.charging
            || d.low_signal
            || crate::monitor::Feed::of(&d.key) != crate::monitor::Feed::Standard
        {
            return None;
        }
        let remaining = period.saturating_mul(3).min(300).checked_sub(age)?;
        (remaining > 0).then(|| Duration::from_secs(remaining))
    }
}

pub fn prepare_startup(m: &crate::monitor::Monitor) {
    let mut st = state();
    let hints = std::mem::take(&mut st.hints);
    let Some(period) = st.adaptive else { return };
    if m.demo || !m.settings.record {
        return;
    }
    let now = chrono::Utc::now().timestamp();
    let stamp = revision();
    for d in &m.devices {
        if let Some(hint) = hints.get(&d.key)
            && m.settings.visible(d)
            && !st.prefs.contains_key(&d.key)
            && hints.values().filter(|v| v.pair == hint.pair).count() == 1
            && let Some(gap) =
                hint.remaining(d, now, m.settings.display_levels(&d.key)[0] + 2, period)
        {
            st.startup.insert(
                d.key.clone(),
                Startup {
                    hardware: crate::hid::hotplug_revision(),
                    low: m.settings.display_levels(&d.key)[0],
                    hint: hint.clone(),
                    stamp,
                    deadline: Instant::now() + gap,
                    held: false,
                },
            );
        }
    }
}

pub(super) fn hold_startup(st: &mut State, b: &Batch, now: Instant) -> bool {
    // Match the exact, already hashed collection/slot, never a VID/PID alone.
    let key = match &b.key {
        Some(k) => k.clone(),
        None => match st.startup.iter().find(|(_, v)| v.hint.route == b.route) {
            Some((k, _)) => k.clone(),
            None => return false,
        },
    };
    let Some(v) = st.startup.get_mut(&key) else {
        return false;
    };
    if !(STARTUP_SCAN.get()
        || (v.held
            && IDLE_EXEMPT
                .with_borrow(|exempt| exempt.as_ref().is_some_and(|keys| !keys.contains(&key)))))
        || now >= v.deadline
        || v.stamp != revision()
        || v.hint.pair != b.pair
        || v.hint.route != b.route
        || b.policy.mode != Mode::Adaptive
        || !b.policy.prefer_activity
        || b.policy.idle_watch == IdleWatch::Timed
        || focused()
        || manual_active(now, st.manual)
        || !crate::activity::listener_ready(b.pair, &v.hint.kind)
    {
        st.startup.remove(&key);
        return false;
    }
    v.held = true;
    if let Some(m) = st.meter(&key) {
        m.observed = true;
        m.watch.counters.idle_holds += 1;
    }
    true
}

// Reuse the existing monitor tick. Expiry, input, changed hardware or loss
// of local coverage invalidate the one-shot startup grace immediately.
pub(crate) fn take_due_reads(now: Instant, held: &mut Vec<String>) -> Vec<(String, Product)> {
    let mut st = state();
    let interval = st.adaptive;
    let manual = st.manual;
    let mut reads = Vec::new();
    let stamp = revision();
    st.startup.retain(|key, v| {
        if v.stamp != stamp {
            let hardware = crate::hid::hotplug_revision();
            if !rest::unrelated(v.hint.pair, v.stamp, stamp, v.hardware, hardware) {
                return false;
            }
            v.stamp = stamp;
            v.hardware = hardware;
        }
        if !v.held {
            return now < v.deadline;
        }
        if now < v.deadline
            && v.stamp == stamp
            && crate::activity::listener_ready(v.hint.pair, &v.hint.kind)
        {
            return true;
        }
        let reason =
            if now >= v.deadline || !crate::activity::listener_healthy(v.hint.pair, &v.hint.kind) {
                Reason::Watchdog
            } else {
                Reason::Wake
            };
        reads.push((key.clone(), v.hint.pair, reason));
        false
    });
    for (k, m) in &mut st.stats {
        if let Some(pair) = m.rest.failed_listener(stamp) {
            m.watch.checkpoint = None;
            m.watch.due = None;
            reads.push((k.clone(), pair, Reason::Watchdog));
            continue;
        }
        if m.watch.due.is_some_and(|deadline| now >= deadline) {
            if m.watch.last.as_ref().is_none_or(|(_, s, ..)| *s != stamp) || m.rest.guarded(stamp) {
                m.watch.due = None;
            } else if let Some((pair, ..)) = m.watch.last.as_ref() {
                m.watch.due = None;
                if !m.recent
                    && m.can_delay(now, manual)
                    && m.rest.safe_supplement_hold(*pair)
                    && m.rest.should_hold(*pair, now, interval)
                {
                    m.watch.counters.idle_holds += 1;
                    held.push(k.clone());
                } else {
                    reads.push((k.clone(), *pair, Reason::Timer));
                }
            }
        }
    }
    reads
        .into_iter()
        .map(|(k, pair, reason)| {
            if let Some(m) = st.stats.get_mut(&k) {
                m.watch.scheduled = Some((pair, now, reason));
            }
            (k, pair)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::discovery::ReadStamp;

    #[test]
    fn ordinary_settings_changes_do_not_lose_a_pending_first_input() {
        let mut s = Settings {
            record: true,
            adaptive_poll: true,
            ..Default::default()
        };
        let mut boot = Startup {
            hardware: crate::hid::hotplug_revision(),
            hint: Checkpoint {
                pair: (1, 2),
                kind: "keyboard".into(),
                route: "boot:0".into(),
                at: 1000,
            },
            low: s.display_levels("boot")[0],
            stamp: revision(),
            deadline: Instant::now() + Duration::from_secs(90),
            held: true,
        };
        let deadline = boot.deadline;
        assert!(boot.reconfigure("boot", &s, false));
        assert_eq!(boot.deadline, deadline);
        assert!(boot.waiting());
        assert!(boot.reconfigure("boot", &s, true));
        assert!(!boot.waiting());
        s.record = false;
        assert!(!boot.reconfigure("boot", &s, false));
    }
    #[test]
    fn scoped_watchdog_and_rebased_timer_are_not_wakes() {
        let now = Instant::now();
        let mut st = State::default();
        let mut b = Batch::new((1, 2), "a:0".into(), Some("timer"), PowerPolicy::default());
        b.targeted_at = Some(ReadStamp::capture());
        for reason in [Reason::Timer, Reason::Watchdog] {
            st.meter("timer").unwrap().watch.scheduled = Some((b.pair, now, reason));
            assert_eq!(
                std::mem::discriminant(&b.read_reason(&st, now)),
                std::mem::discriminant(&reason)
            );
        }
        assert!(matches!(
            b.read_reason(&st, now + Duration::from_secs(13)),
            Reason::Wake
        ));
        st.meter("timer").unwrap().watch.waking = true;
        assert!(matches!(b.read_reason(&st, now), Reason::Wake));
    }

    #[test]
    fn targeted_sample_offsets_the_timer_once_and_respects_priority() {
        let mut b = Batch::new(
            (1, 2),
            "a:0".to_owned(),
            Some("offset"),
            PowerPolicy::default(),
        );
        b.sends = 1;
        let mut s = Stats {
            cadence: Some(Duration::from_secs(60)),
            ..Default::default()
        };
        s.watch.measured(&b, Report::Gauge, revision());
        let start = s.watch.last.as_ref().unwrap().3;
        s.last_attempt = Some(start);
        s.targeted_gauge = Some((b.route.clone(), ReadStamp::capture(), b.session));
        let timer = start + Duration::from_secs(37);
        assert!(!s.covers_inventory(&b, timer, false));
        assert!(!s.covers_inventory(&b, start + Duration::from_secs(60), true));
        s.urgent = true;
        assert!(!s.covers_inventory(&b, timer, true));
        s.urgent = false;
        b.policy.idle_watch = IdleWatch::Timed;
        assert!(!s.covers_inventory(&b, timer, true));
        b.policy.idle_watch = IdleWatch::Auto;
        b.route = "a:1".into();
        assert!(!s.covers_inventory(&b, timer, true));
        b.route = "a:0".into();
        assert!(s.covers_inventory(&b, timer, true));
        assert_eq!(s.watch.due, Some(start + Duration::from_secs(60)));
        assert!(!s.covers_inventory(&b, timer, true));
        s.watch.measured(&b, Report::Status, revision());
        assert!(s.watch.due.is_none() && s.watch.last.is_none());
    }

    #[test]
    fn first_scan_grace_requires_a_recent_matching_dated_gauge() {
        let c = Checkpoint {
            pair: (1, 2),
            kind: "keyboard".into(),
            route: "opaque:0".into(),
            at: 1000,
        };
        let d = crate::Device {
            key: "gauge".into(),
            via: crate::hid::WIRELESS.into(),
            kind: c.kind.clone(),
            percent: 65,
            cached_at: Some(1000),
            ..Default::default()
        };
        assert_eq!(
            c.remaining(&d, 1030, 22, 60),
            Some(Duration::from_secs(150))
        );
        assert_eq!(
            c.remaining(&d, 1030, 22, 600),
            Some(Duration::from_secs(270))
        );
        assert!(c.remaining(&d, 999, 22, 60).is_none());
        assert!(c.remaining(&d, 1180, 22, 60).is_none());
        for bad in [
            crate::Device {
                charging: true,
                ..d.clone()
            },
            crate::Device {
                low_signal: true,
                ..d.clone()
            },
            crate::Device {
                percent: 22,
                ..d.clone()
            },
            crate::Device {
                cached_at: Some(990),
                ..d.clone()
            },
            crate::Device {
                cached_at: None,
                ..d.clone()
            },
            crate::Device {
                kind: "mouse".into(),
                ..d.clone()
            },
            crate::Device {
                key: "custom:another".into(),
                ..d.clone()
            },
            crate::Device {
                via: "Bluetooth".into(),
                ..d.clone()
            },
        ] {
            assert!(c.remaining(&bad, 1030, 22, 60).is_none());
        }
    }

    #[test]
    fn unconfirmed_traffic_never_extends_a_restored_reading() {
        let mut w = Watch::default();
        let mut b = Batch::new((13, 1), "c:0".into(), Some("cold"), Default::default());
        w.measured(&b, Report::Gauge, (1, 1));
        assert!(w.last.is_none());
        b.sends = 3;
        w.measured(&b, Report::Gauge, (1, 1));
        w.remember(b.pair, "mouse", (1, 2), true);
        w.remember(b.pair, "mouse", (1, 1), false);
        assert!(w.checkpoint.is_none());
        w.remember(b.pair, "mouse", (1, 1), true);
        assert!(w.checkpoint.is_some());
        w.measured(&b, Report::Missing, (1, 1));
        assert!(w.checkpoint.is_none() && w.last.is_none());
    }

    #[test]
    fn a_retry_is_not_a_second_wake_and_the_watchdog_is_a_timer_subset() {
        let mut b = Batch::new((1, 2), "a".into(), Some("test"), Default::default());
        let mut s = Stats::default();
        b.sends = 3;
        b.retries = 1;
        for reason in [
            Reason::Wake,
            Reason::Timer,
            Reason::Watchdog,
            Reason::Priority,
        ] {
            b.reason = reason;
            b.account_io(&mut s);
        }
        assert_eq!((s.sends, s.retries), (12, 4));
        let c = s.watch.counters.snapshot(true).unwrap();
        assert_eq!(
            (
                c.wake_reads,
                c.timer_reads,
                c.priority_reads,
                c.watchdog_reads
            ),
            (1, 2, 1, 1)
        );
        assert!(
            serde_json::to_value(c).unwrap()["eventWait"]
                .as_bool()
                .unwrap()
        );
        assert!(Counters::default().snapshot(false).is_none());
    }
}
