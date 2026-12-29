//! A receiver may briefly report stale data when its wireless link returns.
//! Only a complete status observation can mark the link down. Keep deadlines
//! independent of the application's inventory cadence. No thread sleeps here.
use super::{Device, Flow, Step, matches};
use crate::hid::custom;
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Route {
    path: String,
    slot: u8,
    key: String,
    index: usize,
}

struct Window {
    revision: u64,
    // None means a positive observation is still required to start the clock.
    until: Option<Instant>,
}

static WINDOWS: Mutex<BTreeMap<Route, Window>> = Mutex::new(BTreeMap::new());

pub(super) fn sync(present: &impl Fn(&String) -> bool) {
    if let Ok(mut windows) = WINDOWS.lock() {
        let revision = custom::native::revision();
        windows.retain(|route, w| w.revision == revision && present(&route.path));
    }
}

pub(super) struct Session<'a, F> {
    flow: &'a Flow,
    endpoint: Option<(&'a str, u8)>,
    now: F,
    incomplete: Vec<(usize, u16)>,
}

impl<'a, F: Fn() -> Instant> Session<'a, F> {
    pub(super) fn new(flow: &'a Flow, endpoint: Option<(&'a str, u8)>, now: F) -> Self {
        Self {
            flow,
            endpoint,
            now,
            incomplete: Vec::new(),
        }
    }

    pub(super) fn observe(
        &mut self,
        index: usize,
        step: &Step,
        replies: &[Vec<u8>],
    ) -> Option<Device> {
        let &(secs, ref tests) = step.settle.as_ref()?;
        self.endpoint?;
        // Earlier references can suppress this request. Current references
        // must see its accepted, normalized reply before any following step.
        let current = tests.iter().any(|t| usize::from(t[0]) == index);
        if secs == 0 || current != (replies.len() > index) {
            return None;
        }
        if tests.iter().any(|t| {
            replies
                .get(usize::from(t[0]))
                .is_none_or(|r| r.len() <= usize::from(t[1]))
        }) {
            self.incomplete.push((index, secs));
            return None;
        }
        self.transition(index, secs, matches(replies, tests))
    }

    /// An optional link report can be absent. A real battery reply can
    /// establish recovery then, but a silent transaction must not start it.
    pub(super) fn finish(self, device: Device) -> Device {
        if device.live() {
            for &(index, secs) in &self.incomplete {
                if let Some(held) = self.transition(index, secs, false) {
                    return held;
                }
            }
        }
        device
    }

    fn transition(&self, index: usize, seconds: u16, down: bool) -> Option<Device> {
        let (path, slot) = self.endpoint?;
        let route = Route {
            path: path.to_owned(),
            slot,
            key: self.flow.key.clone(),
            index,
        };
        let revision = custom::native::revision();
        let mut windows = WINDOWS.lock().ok()?;
        if down {
            windows.insert(
                route,
                Window {
                    revision,
                    until: None,
                },
            );
            return None;
        }
        let w = windows.get_mut(&route)?;
        let now = (self.now)();
        let until = *w
            .until
            .get_or_insert_with(|| now + Duration::from_secs(seconds.into()));
        if w.revision != revision || now >= until {
            windows.remove(&route);
            return None;
        }
        drop(windows);
        Some(Device {
            key: self.flow.key.clone(),
            name: self.flow.name.clone(),
            kind: self.flow.kind.clone(),
            via: crate::hid::WIRELESS.into(),
            grace_sec: self.flow.grace.unwrap_or(1800),
            connected: true,
            recheck_at: Some(until),
            ..Device::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::engine;

    fn profile() -> Flow {
        engine::BASE.configs.load("03F0:0F98").unwrap().flows[0].clone()
    }

    fn run(
        flow: &Flow,
        endpoint: (&str, u8),
        now: Instant,
        link: Option<bool>,
        level: Option<u8>,
    ) -> (Option<Device>, usize) {
        let mut sent = 0;
        let device = flow.execute_in(
            Some(endpoint),
            0,
            || now,
            |_, q, _, accept| {
                sent += 1;
                let response = match q {
                    [82, 1] => vec![83, 1, u8::from(link?), 0, 0, 0, 0, 0],
                    [80, 2] => vec![81, 2, level?, 0, 0, 0, 160, 15],
                    _ => panic!("unexpected request"),
                };
                assert!(accept(&response));
                Some(response)
            },
        );
        (device, sent)
    }

    #[test]
    fn link_recovery_uses_the_received_status_and_one_deadline_per_endpoint() {
        let f = profile();
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let poll = |endpoint, t, link, level| run(&f, endpoint, at(t), Some(link), Some(level));
        let a = ("wake-test-a", 0);
        assert_eq!(poll(a, 0, true, 82).0.unwrap().percent, 82);
        assert!(!poll(a, 1, false, 0).0.unwrap().connected);
        for t in [2, 3, 7] {
            let (d, sent) = poll(a, t, true, 0);
            let d = d.unwrap();
            assert_eq!(sent, 1);
            assert!(d.awaiting_level() && !d.live());
            assert_eq!(d.recheck_at, Some(at(8)));
        }
        assert_eq!(poll(("wake-test-b", 0), 7, true, 73).0.unwrap().percent, 73);
        assert_eq!(poll((a.0, 1), 7, true, 39).0.unwrap().percent, 39);
        assert_eq!(poll(a, 8, true, 76).0.unwrap().percent, 76);
        assert_eq!(poll(a, 9, true, 74).0.unwrap().percent, 74);
        poll(a, 10, false, 0);
        poll(a, 11, true, 0);
        poll(a, 12, false, 0);
        assert_eq!(poll(a, 17, true, 1).0.unwrap().recheck_at, Some(at(23)));
        sync(&|p| p != a.0);
        assert_eq!(poll(a, 18, true, 45).0.unwrap().percent, 45);
    }

    #[test]
    fn missing_status_requires_real_recovery_evidence_after_loss() {
        let f = profile();
        let start = Instant::now();
        let poll = |s, status, pct| {
            run(
                &f,
                ("wake-optional", 0),
                start + Duration::from_secs(s),
                status,
                pct,
            )
            .0
        };
        assert_eq!(poll(0, None, Some(91)).unwrap().percent, 91);
        assert!(!poll(1, Some(false), None).unwrap().connected);
        assert!(poll(2, None, None).is_none());
        assert!(poll(15, None, Some(0)).unwrap().awaiting_level());
        assert!(poll(20, Some(true), Some(10)).unwrap().awaiting_level());
        assert_eq!(poll(21, None, Some(63)).unwrap().percent, 63);
    }

    #[test]
    fn settle_accepts_current_or_earlier_slots_but_never_future_or_empty_tests() {
        let mut f = profile();
        assert!(f.valid());
        let test = f.steps[0].settle.take().unwrap();
        f.steps[1].settle = Some(test);
        assert!(f.valid());
        let now = Instant::now();
        let poll = |s, status| {
            run(
                &f,
                ("wake-previous-slot", 0),
                now + Duration::from_secs(s),
                Some(status),
                Some(16),
            )
        };
        assert!(!poll(0, false).0.unwrap().connected);
        let (waiting, sent) = poll(1, true);
        assert_eq!(sent, 1);
        assert!(waiting.unwrap().awaiting_level());
        assert_eq!(poll(7, true).0.unwrap().percent, 16);
        f.steps[0].settle = Some((2, vec![[1, 0, 0, 0, 255]]));
        assert!(!f.valid());
        f.steps[0].settle = Some((2, Vec::new()));
        assert!(!f.valid());
    }
}
