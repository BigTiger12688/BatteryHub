//! Deadlines for explicit, periodic HID exchanges. Never infer that two
//! different products, slots or battery decoders share a query.
use super::{Device, DeviceInfo, Flow, HidApi, Op, engine};
use crate::hid::{custom, discovery, identity, traffic};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Scope {
    Minimum(String),
    Twin(String, usize),
}

impl Flow {
    fn alternate(&self, choices: &[Flow]) -> Option<usize> {
        let page = self.page?;
        if self.interval.is_none()
            || self.min_interval != 0
            || self.listen
            || self
                .steps
                .first()
                .is_none_or(|s| !matches!(s.op, Op::Output | Op::Feature))
        {
            return None;
        }
        choices.iter().enumerate().find_map(|(index, peer)| {
            if peer.key != self.key
                || peer.page? == page
                || (page >= 0xff00) == (peer.page? >= 0xff00)
            {
                return None;
            }
            // The full decoder, checks, timing and commands must match. Only
            // the address of the HID collection may differ.
            let mut normalized = self.clone();
            normalized.page = peer.page;
            normalized.usages.clone_from(&peer.usages);
            (normalized == *peer).then_some(index)
        })
    }
}

fn same_unit(a: &DeviceInfo, b: &DeviceInfo) -> bool {
    if a.vendor_id() != b.vendor_id()
        || a.product_id() != b.product_id()
        || a.release_number() != b.release_number()
    {
        return false;
    }
    let unit = discovery::unit(a);
    unit.contains('@') && discovery::unit(b) == unit
}

fn scope(api: &HidApi, info: &DeviceInfo, flow: &Flow, choices: &[Flow]) -> Option<Scope> {
    if flow.min_interval > 0 {
        return Some(Scope::Minimum(discovery::unit(info)));
    }
    let other = flow.alternate(choices)?;
    let unit = discovery::unit(info);
    if !unit.contains('@') {
        return None;
    }
    let unique = |route: &Flow| {
        api.device_list()
            .filter(|d| route.declares_collection(d.usage_page(), d.usage()) && same_unit(info, d))
            .take(2)
            .count()
            == 1
    };
    if !unique(flow) || !unique(&choices[other]) {
        return None;
    }
    let here = choices.iter().position(|v| std::ptr::eq(v, flow))?;
    Some(Scope::Twin(unit, here.min(other)))
}

// Swap only equivalent collection slots. Do not sort unrelated devices,
// open any handles, or try an undeclared vendor interface.
pub(in crate::hid) fn prefer_status_routes(targets: &mut [&DeviceInfo]) {
    let mut vendors = BTreeMap::<_, Vec<usize>>::new();
    for (index, info) in targets.iter().enumerate() {
        if info.usage_page() >= 0xff00 {
            vendors
                .entry((info.vendor_id(), info.product_id()))
                .or_default()
                .push(index);
        }
    }
    for index in 0..targets.len() {
        let info = targets[index];
        if info.usage_page() >= 0xff00 {
            continue;
        }
        let pair = (info.vendor_id(), info.product_id());
        let Some(indices) = vendors.get(&pair) else {
            continue;
        };
        if !indices.iter().any(|&i| i > index) {
            continue;
        }
        let id = custom::native::binding(pair);
        let alt = engine::with_config(&id, |c| {
            let flow = c.flows.iter().find(|f| {
                f.interval.is_some() && f.declares_collection(info.usage_page(), info.usage())
            })?;
            let candidate = &c.flows[flow.alternate(&c.flows)?];
            indices.iter().copied().find(|&i| {
                let d = targets[i];
                i > index
                    && candidate.declares_collection(d.usage_page(), d.usage())
                    && same_unit(info, d)
            })
        });
        if let Some(n) = alt {
            targets.swap(index, n);
        }
    }
}

type Product = (u16, u16);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Peer {
    pair: Product,
    key: String,
}

struct Timer {
    until: Instant,
    scope: Option<Scope>,
    peer: Option<Peer>,
    measured: bool,
    waiting: bool,
}
impl Timer {
    fn covers(&self, route: &str, path: &str, group: Option<&Scope>) -> bool {
        route == path || (group.is_some() && self.scope.as_ref() == group)
    }
}
#[derive(Default)]
struct Timers {
    next: BTreeMap<String, Timer>,
    away: BTreeSet<Product>,
}

impl Timers {
    fn sync(&mut self, present: &impl Fn(&String) -> bool) {
        self.next.retain(|path, _| present(path));
    }
    fn due(&mut self, path: &str, group: Option<&Scope>, now: Instant) -> bool {
        // Retain evidence only for the life of the physical attachment.
        self.next.retain(|_, t| now < t.until || t.peer.is_some());
        !self
            .next
            .iter()
            .any(|(route, t)| now < t.until && t.covers(route, path, group))
    }
    // No I/O was due. Keep the previous observation in the monitor, but
    // neither republish its bytes nor advance its reception timestamp.
    fn pending(
        &self,
        path: &str,
        group: Option<&Scope>,
        now: Instant,
        peer: &Peer,
    ) -> Option<Device> {
        let until = self
            .next
            .iter()
            .filter(|(route, t)| {
                now < t.until && t.covers(route, path, group) && t.peer.as_ref() == Some(peer)
            })
            .map(|(_, t)| t.until)
            .max()?;
        Some(Device::cooldown(peer.key.clone(), until))
    }
    fn postpone(&mut self, path: &str, group: Option<&Scope>, peer: &Peer) -> bool {
        if !self.away.contains(&peer.pair) {
            return false;
        }
        let mut hold = false;
        for (route, timer) in &mut self.next {
            if timer.measured
                && timer.covers(route, path, group)
                && timer.peer.as_ref() == Some(peer)
            {
                timer.waiting = true;
                hold = true;
            }
        }
        hold
    }
    fn update_idle(&mut self, away: &BTreeSet<Product>) -> BTreeSet<Product> {
        let mut resume = BTreeSet::new();
        if &self.away != away {
            self.away.clone_from(away);
            for timer in self.next.values_mut() {
                if timer.waiting
                    && let Some(peer) = &timer.peer
                    && !away.contains(&peer.pair)
                {
                    timer.waiting = false;
                    resume.insert(peer.pair);
                }
            }
        }
        resume
    }
    fn record(
        &mut self,
        path: String,
        scope: Option<Scope>,
        until: Instant,
        valid: bool,
        peer: Option<Peer>,
    ) {
        // A missed reply delays this interface but must not block its
        // alternative. Explicit minimum protocol intervals always apply.
        let scope = scope.filter(|v| valid || matches!(v, Scope::Minimum(_)));
        // A previously identified route can signal its own cooldown after a
        // miss. It cannot authorize a new idle delay until it answers again.
        let peer = peer
            .filter(|p| valid || self.next.get(&path).and_then(|old| old.peer.as_ref()) == Some(p));
        self.next.insert(
            path,
            Timer {
                until,
                scope,
                peer,
                measured: valid,
                waiting: false,
            },
        );
    }
}

static CLOCK: LazyLock<Mutex<Timers>> = LazyLock::new(Default::default);

// Ordered by PollBudget with other device events. Schedule at most one
// focused pass per receiver and only if a real deadline elapsed while idle.
pub(crate) fn idle_timers(away: &BTreeSet<Product>) {
    let resume = CLOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update_idle(away);
    for pair in resume {
        crate::hid::power::notify_link(pair);
    }
}
pub(in crate::hid) fn sync(present: &impl Fn(&String) -> bool) {
    let mut clocks = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    clocks.sync(present);
}

pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    flow: &Flow,
    choices: &[Flow],
    read: impl FnOnce() -> Option<Device>,
) -> Option<Device> {
    let Some(seconds) = flow.interval else {
        return read();
    };
    let path = identity::cache_key(info);
    let group = scope(api, info, flow, choices);
    let now = Instant::now();
    let pair = (info.vendor_id(), info.product_id());
    let active = !flow.listen
        && flow
            .steps
            .first()
            .is_some_and(|s| matches!(s.op, Op::Output | Op::Feature));
    let peer = Peer {
        pair,
        key: custom::native::device_key(pair, &flow.key).into_owned(),
    };
    let fixed = !flow.needs_product_identity() && !flow.path && !flow.key.is_empty();
    let suspendable = active && fixed && matches!(flow.kind.as_str(), "keyboard" | "mouse");
    let manual = traffic::manual_pending(now);
    {
        let mut timers = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
        if !timers.due(&path, group.as_ref(), now) {
            return if fixed {
                timers.pending(&path, group.as_ref(), now, &peer)
            } else {
                None
            };
        }
        if suspendable && !manual && timers.postpone(&path, group.as_ref(), &peer) {
            return Some(Device::deferred(peer.key));
        }
    }
    if fixed {
        traffic::identify(&peer.key);
    }
    if active && !traffic::reserve() {
        return None;
    }
    let result = read();
    if !traffic::denied() {
        let until = now + Duration::from_secs(seconds.into());
        CLOCK.lock().unwrap_or_else(|e| e.into_inner()).record(
            path,
            group,
            until,
            result.as_ref().is_some_and(|d| d.live() && !d.replayed),
            (fixed && result.as_ref().is_some_and(|d| d.key == flow.key)).then_some(peer),
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routes() -> Vec<Flow> {
        let config = engine::config("3837:3033");
        config.flows.clone()
    }

    #[test]
    fn only_the_same_query_and_decoder_can_share_a_clock() {
        let mut routes = routes();
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].alternate(&routes), Some(1));
        assert_eq!(routes[1].alternate(&routes), Some(0));
        assert!(routes[0].declares_collection(1, 0));
        assert!(routes[1].declares_collection(0xff31, 0x74));
        let mut changed = routes.clone();
        changed[0].steps[0].request[1] ^= 1;
        assert_eq!(changed[0].alternate(&changed), None);
        let mut changed = routes.clone();
        changed[0].fields[0].mask ^= 1;
        assert_eq!(changed[0].alternate(&changed), None);
        let mut changed = routes.clone();
        changed[1].key.push_str("-second");
        assert_eq!(changed[0].alternate(&changed), None);
        routes[1].interval = Some(300);
        assert_eq!(routes[0].alternate(&routes), None);
    }

    #[test]
    fn a_periodic_deadline_is_not_a_link_loss_or_another_battery_sample() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let flow = &routes()[0];
        let sample = |level: u8| {
            let mut frame = vec![0; 65];
            frame[..5].copy_from_slice(&[0xaa, 5, 0, 33 + level, 33]);
            frame[40] = level;
            flow.execute(|_, _, _, accept| accept(&frame).then(|| frame.clone()))
                .unwrap()
        };
        let initial = sample(64);
        assert!(initial.live());
        assert_eq!(initial.key, flow.key);
        let peer = Peer {
            pair: (0x3837, 0x3033),
            key: initial.key.clone(),
        };
        let first = 1_760_000_000;
        let t = Instant::now();
        let group = Scope::Twin("sim@one".into(), 0);
        let mut timers = Timers::default();
        let until = t + Duration::from_secs(600);
        timers.record(
            "status".into(),
            Some(group.clone()),
            until,
            true,
            Some(peer.clone()),
        );
        m.receive(Feed::Standard, vec![initial], first);
        for delta in [30, 90, 180, 599] {
            let now = t + Duration::from_secs(delta);
            assert!(!timers.due("input", Some(&group), now));
            let pending = timers.pending("input", Some(&group), now, &peer);
            let wall = first + delta as i64;
            assert!(
                m.receive(Feed::Standard, pending.into_iter().collect(), wall)
                    .is_empty()
            );
            let d = &m.devices[0];
            assert!(
                d.connected && !d.asleep && d.live(),
                "silent between polls at {delta}"
            );
            assert_eq!(d.percent, 64);
            assert_eq!(m.history.summary(d, wall, 1).count, 1);
        }
        assert!(timers.due("input", Some(&group), until));
        assert!(
            timers
                .pending("status", Some(&group), until, &peer)
                .is_none()
        );
        m.receive(
            Feed::Standard,
            vec![Device::deferred(peer.key.clone())],
            first + 600,
        );
        let old = &m.devices[0];
        assert!(!old.live());
        assert_eq!(old.cached_at, Some(first));
        m.receive(Feed::Standard, vec![sample(63)], first + 602);
        assert_eq!(m.minimum(), Some(63));
        timers.record(
            "status".into(),
            Some(group.clone()),
            until + Duration::from_secs(602),
            true,
            Some(peer.clone()),
        );
        timers.sync(&|_| false);
        assert!(
            timers
                .pending(
                    "status",
                    Some(&group),
                    until + Duration::from_secs(3),
                    &peer
                )
                .is_none()
        );
        for delta in [605, 675] {
            m.receive(
                Feed::Standard,
                vec![Device {
                    key: peer.key.clone(),
                    kind: "keyboard".into(),
                    connected: false,
                    ..Device::default()
                }],
                first + delta,
            );
        }
        assert!(!m.devices[0].connected);
        assert_eq!(m.devices[0].cached_at, Some(first + 602));
    }

    #[test]
    fn double_collection_never_merges_separate_receivers_or_resets_the_deadline() {
        let mut times = Timers::default();
        let first = Scope::Twin("A@one".into(), 0);
        let other = Scope::Twin("A@two".into(), 0);
        let t = Instant::now();
        let tx = t + Duration::from_secs(600);
        assert!(times.due("a", Some(&first), t));
        times.record("a".into(), Some(first.clone()), tx, true, None);
        for sec in (0..600).step_by(3) {
            let n = t + Duration::from_secs(sec);
            assert!(!times.due("b", Some(&first), n));
            assert!(!times.due("a", None, n));
            assert!(times.due("b", None, n));
            assert!(times.due("c", Some(&other), n));
            assert!(times.due("b", Some(&Scope::Twin("A@one".into(), 1)), n));
        }
        assert!(times.due("b", Some(&first), tx));
        assert!(times.next.is_empty());
    }

    #[test]
    fn a_cooldown_never_borrows_a_sample_from_a_different_binding_or_receiver() {
        let mut times = Timers::default();
        let pair = (7, 9);
        let peer = Peer {
            pair,
            key: "headset:slot-1".into(),
        };
        let sibling = Peer {
            pair,
            key: "headset:slot-2".into(),
        };
        let original = Scope::Minimum("hid@first".into());
        let other = Scope::Minimum("hid@second".into());
        let t = Instant::now();
        let next = t + Duration::from_secs(300);
        times.record(
            "A".into(),
            Some(original.clone()),
            next,
            true,
            Some(peer.clone()),
        );
        assert!(!times.due("A2", Some(&original), t));
        let row = times.pending("A2", Some(&original), t, &peer).unwrap();
        assert!(row.replayed && !row.live() && !row.poll_deferred);
        assert!(times.pending("A", Some(&original), t, &sibling).is_none());
        assert!(times.due("B", Some(&other), t));
        assert!(times.pending("B", Some(&other), t, &peer).is_none());
        assert!(times.due("A", Some(&original), next));
        times.record(
            "A".into(),
            Some(original.clone()),
            next + Duration::from_secs(300),
            false,
            Some(peer.clone()),
        );
        assert!(!times.due("A2", Some(&original), next));
        let wait = times.pending("A2", Some(&original), next, &peer).unwrap();
        assert_eq!(wait.recheck_at, Some(next + Duration::from_secs(300)));
        assert!(wait.replayed && !wait.live() && !wait.charging);
        times.update_idle(&[pair].into());
        assert!(!times.postpone("A", Some(&original), &peer));
        times.sync(&|key| key != "A");
        assert!(times.due("A", Some(&original), next));
    }

    #[test]
    fn failed_vendor_collection_keeps_fallback_available_but_respects_minimum() {
        let mut times = Timers::default();
        let now = Instant::now();
        let end = now + Duration::from_secs(600);
        let twin = Scope::Twin("A@one".into(), 0);
        times.record("first".into(), Some(twin.clone()), end, false, None);
        assert!(!times.due("first", Some(&twin), now));
        assert!(times.due("second", Some(&twin), now));
        times.record("second".into(), Some(twin.clone()), end, true, None);
        assert!(!times.due("third", Some(&twin), now));
        let min = Scope::Minimum("B@other".into());
        times.record("b".into(), Some(min.clone()), end, false, None);
        assert!(!times.due("b2", Some(&min), now));
        assert!(times.due("b2", Some(&min), end));
    }

    #[test]
    fn no_wake_from_either_interface_until_activity_or_an_urgent_change() {
        let mut times = Timers::default();
        let peer = Peer {
            pair: (7, 12),
            key: "wireless:test".into(),
        };
        let other = Peer {
            pair: (7, 13),
            key: "wireless:other".into(),
        };
        let group = Scope::Twin("test@one".into(), 0);
        let now = Instant::now();
        let due = now + Duration::from_secs(600);
        let away = BTreeSet::from([peer.pair, other.pair]);
        assert!(times.update_idle(&away).is_empty());
        // No historical sample in this attachment. Always acquire a baseline.
        assert!(!times.postpone("primary", Some(&group), &peer));
        times.record(
            "primary".into(),
            Some(group.clone()),
            due,
            true,
            Some(peer.clone()),
        );
        times.record("other".into(), None, due, true, Some(other.clone()));
        assert!(!times.due("alternative", Some(&group), due - Duration::from_millis(1)));
        assert!(times.update_idle(&Default::default()).is_empty());
        times.update_idle(&away);
        for n in 0..180 {
            let at = due + Duration::from_secs(n * 60);
            for path in ["primary", "alternative"] {
                assert!(times.due(path, Some(&group), at));
                assert!(times.postpone(path, Some(&group), &peer));
            }
            assert!(times.update_idle(&away).is_empty());
        }
        assert!(!times.postpone("new-path", None, &peer));
        assert!(times.postpone("other", None, &other));
        assert_eq!(times.update_idle(&[other.pair].into()), [peer.pair].into());
        assert!(!times.postpone("primary", Some(&group), &peer));
        assert_eq!(times.update_idle(&Default::default()), [other.pair].into());
        assert!(times.update_idle(&Default::default()).is_empty());
        // No simulated measurements or extra cooldown on skipped requests.
        assert_eq!(times.next["primary"].until, due);
    }

    #[test]
    fn idle_does_not_suppress_a_new_device_a_new_binding_or_recovery_from_failure() {
        let mut times = Timers::default();
        let peer = Peer {
            pair: (1, 2),
            key: "custom-a".into(),
        };
        let mut changed = peer.clone();
        changed.key = "custom-b".into();
        let now = Instant::now();
        times.update_idle(&[peer.pair].into());
        times.record("path".into(), None, now, false, Some(peer.clone()));
        assert!(times.due("path", None, now));
        assert!(!times.postpone("path", None, &peer));
        times.record("path".into(), None, now, true, Some(peer.clone()));
        assert!(!times.postpone("path", None, &changed));
        assert!(!times.postpone("second", None, &peer));
        assert!(times.postpone("path", None, &peer));
        // A physical detach invalidates the deferred work, including on a reused path.
        times.sync(&|_| false);
        assert!(times.update_idle(&Default::default()).is_empty());
        assert!(!times.postpone("path", None, &peer));
    }

    #[test]
    #[ignore = "requires attached Windows USB peripherals"]
    fn actual_status_inventory_without_battery_requests() {
        let _observer = discovery::watch_inventory();
        let api = discovery::api().unwrap();
        let mut targets: Vec<_> = api.device_list().collect();
        let original = targets.clone();
        let start = Instant::now();
        for _ in 0..100 {
            targets.clone_from(&original);
            prefer_status_routes(&mut targets);
        }
        eprintln!(
            "{} interfaces. 100 inventory passes in {:?}",
            targets.len(),
            start.elapsed()
        );
        for (left, right) in targets.iter().zip(original.iter()) {
            assert!(std::ptr::eq(*left, *right) || same_unit(left, right));
        }
    }
}
