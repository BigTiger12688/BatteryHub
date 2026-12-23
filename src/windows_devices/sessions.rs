//! Cache by physical device, limiting concurrent sessions and retries. A slow
//! peripheral must never stall the poll worker or prompt another concurrent read.
use super::{
    atk_serial,
    bluetooth::{Group, Receivers},
    earbuds::{self, Parts},
    gatt,
    rfcomm::{self, Model},
};
use crate::Device;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{LazyLock, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Groups = BTreeMap<String, Group>;
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Classic(String, u64),
    Paired(String, u64),
    Scanned(String),
    Serial(u16),
}
#[derive(Clone)]
enum Job {
    Audio(Model),
    Paired(String, bool),
    Scanned(String),
    Serial(String),
}
use super::spec::Polling;
impl Job {
    fn policy(&self) -> Option<Polling> {
        let id = match self {
            Self::Audio(m) => m.rule(),
            Self::Paired(rule, _) | Self::Scanned(rule) => rule,
            Self::Serial(_) => return None,
        };
        crate::hid::system::source(id)?.polling
    }
    fn run(self, key: Key) -> Option<Reading> {
        let _apt = super::Apartment::new();
        match (self, key) {
            (Self::Audio(m), Key::Classic(_, addr)) if rfcomm::paired(addr) => {
                rfcomm::read(addr, m).map(Reading::Split)
            }
            (Self::Paired(rule, dongle), Key::Paired(id, addr)) => {
                let mut d = gatt::paired_notify(&rule, addr)?;
                d.key = format!("bt:{id}");
                d.library_id = Some(rule);
                if dongle {
                    d.via = crate::hid::WIRELESS.into()
                }
                Some(Reading::Whole(Box::new(d)))
            }
            (Self::Scanned(rule), Key::Scanned(_)) => Some(Reading::Whole(Box::new(
                crate::hid::system::decode(&rule, &[gatt::scan_battery(&rule)?])?,
            ))),
            (Self::Serial(path), Key::Serial(pid)) => atk_serial::read(pid, &path)
                .map(Box::new)
                .map(Reading::Whole),
            _ => None,
        }
    }
}
impl Polling {
    fn gap(&self, failures: u8) -> Duration {
        let seconds = if failures == 0 {
            self.interval
        } else {
            self.retry
                .get(failures as usize - 1)
                .or_else(|| self.retry.last())
                .copied()
                .unwrap_or(self.interval)
        };
        Duration::from_secs(seconds.into())
    }
    fn expiry(&self) -> Duration {
        Duration::from_secs(self.expiry.into())
    }
}

enum Reading {
    Split(Parts),
    Whole(Box<Device>),
}
#[derive(Default)]
struct Trend {
    raw: VecDeque<i32>,
    smooth: VecDeque<i32>,
}
impl Trend {
    #[cfg(test)]
    fn update(&mut self, pct: i32) -> (i32, bool) {
        self.sample(
            pct,
            Job::Scanned("armorx".into())
                .policy()
                .unwrap()
                .trend
                .unwrap(),
        )
    }
    fn sample(&mut self, pct: i32, [samples, window, rise, ceiling]: [u8; 4]) -> (i32, bool) {
        if self.raw.len() >= usize::from(samples) {
            self.raw.pop_front();
        }
        self.raw.push_back(pct);
        let mut sorted = self.raw.clone().into_iter().collect::<Vec<_>>();
        sorted.sort_unstable();
        let n = sorted.len();
        let level = (sorted[n / 2] + sorted[(n - 1) / 2] + 1) / 2;
        if self.smooth.len() == usize::from(window) {
            self.smooth.pop_front();
        }
        self.smooth.push_back(level);
        (
            level,
            level < i32::from(ceiling)
                && self.smooth.len() == usize::from(window)
                && level - self.smooth[0] >= i32::from(rise),
        )
    }
}

struct Slot {
    revision: u64,
    pending: Option<JoinHandle<(Instant, Option<Reading>)>>,
    last: Option<(Instant, Reading)>,
    next: Instant,
    failures: u8,
    trend: Trend,
    policy: Polling,
}
impl Slot {
    fn new(policy: Polling, revision: u64) -> Self {
        Self {
            revision,
            pending: None,
            last: None,
            next: Instant::now(),
            failures: 0,
            trend: Trend::default(),
            policy,
        }
    }
    fn ready(&mut self) {
        if self.pending.as_ref().is_none_or(|j| !j.is_finished()) {
            return;
        }
        let (at, answer) = self
            .pending
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| (Instant::now(), None));
        if let Some(mut result) = answer {
            if let Some(trend) = self.policy.trend
                && let Reading::Whole(device) = &mut result
            {
                (device.percent, device.charging) = self.trend.sample(device.percent, trend);
                if device.charging {
                    device.detail = "Charging inferred from trend".into()
                }
            }
            self.failures = 0;
            self.last = Some((at, result));
        } else {
            self.failures = self.failures.saturating_add(1);
            if self.policy.clear_on_failure {
                self.last = None
            }
        }
        self.next = at + self.policy.gap(self.failures);
    }
    fn apply(&self, key: &Key, groups: &mut Groups, devices: &mut Vec<Device>, revision: u64) {
        // A pending worker from before a rule edit can finish during this poll.
        if self.revision != revision {
            return;
        }
        let Some((at, result)) = &self.last else {
            return;
        };
        if at.elapsed() >= self.policy.expiry() {
            return;
        }
        match result {
            Reading::Split(value) => {
                if let Key::Classic(id, addr) = key
                    && let Some(group) = groups.get_mut(id)
                    && group.classic_addr == Some(*addr)
                {
                    let mut parts = *value;
                    if !parts.single
                        && let Some(passive) = group.parts
                        && !passive.single
                    {
                        for (v, p) in parts.levels.iter_mut().zip(passive.levels) {
                            *v = v.or(p);
                        }
                    }
                    group.parts = Some(parts);
                }
            }
            Reading::Whole(d) => {
                if let Key::Paired(id, _) = key {
                    groups.remove(id);
                }
                devices.push(d.as_ref().clone())
            }
        }
    }
}

fn targets(groups: &Groups, receivers: &Receivers) -> BTreeMap<Key, Job> {
    let mut jobs = BTreeMap::new();
    for r in &receivers.devices {
        if r.present && r.src.transport == "batteryService" {
            jobs.insert(Key::Scanned(r.id.clone()), Job::Scanned(r.id.clone()));
        }
    }
    for (pid, path) in atk_serial::enumerate() {
        if let Some((driver, _)) = crate::hid::system::serial(pid)
            && !crate::hid::custom::native::deleted(&driver)
        {
            jobs.insert(Key::Serial(pid), Job::Serial(path));
        }
    }
    for (id, group) in groups {
        if let Some(addr) = group.classic_addr
            && let Some(model) = rfcomm::identify(group)
            && !crate::hid::custom::native::deleted(model.rule())
        {
            jobs.insert(Key::Classic(id.clone(), addr), Job::Audio(model));
        }
        if let Some(addr) = group.ble_addr
            && let Some(r) = receivers.paired(&group.name)
        {
            jobs.insert(
                Key::Paired(id.clone(), addr),
                Job::Paired(r.id.clone(), r.present),
            );
        }
    }
    jobs
}
pub fn collect(
    groups: &mut Groups,
    devices: &mut Vec<Device>,
    stop: Instant,
    receivers: &Receivers,
) {
    static CACHE: LazyLock<Mutex<BTreeMap<Key, Slot>>> = LazyLock::new(Default::default);
    let revision = crate::hid::system::revision();
    let jobs = targets(groups, receivers);
    // This is only called by the single guarded poll thread. A worker never
    // needs to take CACHE, even if its result arrives after this poll ends.
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|k, slot| {
        slot.ready();
        if slot.revision == revision && jobs.contains_key(k) {
            return true;
        }
        slot.last = None;
        slot.pending.is_some()
    });
    let mut active = cache.values().filter(|s| s.pending.is_some()).count();
    let mut wait = false;
    for (key, job) in &jobs {
        let slot = match cache.entry(key.clone()) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => {
                let policy = if let Key::Serial(pid) = key {
                    crate::hid::system::serial(*pid).and_then(|(_, f)| f.source()?.polling.clone())
                } else {
                    job.policy()
                };
                let Some(policy) = policy else { continue };
                e.insert(Slot::new(policy, revision))
            }
        };
        if slot.pending.is_some() || slot.next > Instant::now() || active >= 8 {
            continue;
        }
        let target = key.clone();
        let request = job.clone();
        let handle = thread::Builder::new()
            .name("battery-device".into())
            .spawn(move || {
                let result = request.run(target);
                (Instant::now(), result)
            });
        if let Ok(handle) = handle {
            slot.pending = Some(handle);
            active += 1;
            wait |= slot.last.is_none() && slot.failures == 0 || matches!(key, Key::Serial(_));
        }
    }
    earbuds::read(groups, stop);
    loop {
        for slot in cache.values_mut() {
            slot.ready()
        }
        if !wait || Instant::now() >= stop || cache.values().all(|slot| slot.pending.is_none()) {
            break;
        }
        thread::sleep(Duration::from_millis(15));
    }
    let current = crate::hid::system::revision();
    for key in jobs.keys() {
        if let Some(slot) = cache.get(key) {
            slot.apply(key, groups, devices, current)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_results_do_not_cross_library_revisions() {
        let mut slot = Slot::new(Job::Scanned("armorx".into()).policy().unwrap(), 12);
        slot.last = Some((Instant::now(), Reading::Whole(Box::default())));
        let mut devices = Vec::new();
        let mut groups = Groups::new();
        let key = Key::Scanned("armorx".into());
        slot.apply(&key, &mut groups, &mut devices, 13);
        assert!(devices.is_empty());
        slot.apply(&key, &mut groups, &mut devices, 12);
        assert_eq!(devices.len(), 1);
    }
    #[test]
    fn session_rate_limit() {
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 255].map(|n| crate::hid::system::source("galaxy")
                .unwrap()
                .polling
                .unwrap()
                .gap(n)
                .as_secs()),
            [300, 300, 600, 1200, 1800, 1800, 1800]
        );
    }
    #[test]
    fn controller_trend_requires_a_rise_across_four_medians() {
        let mut t = Trend::default();
        assert_eq!(t.update(30), (30, false));
        assert_eq!(t.update(31), (31, false));
        assert_eq!(t.update(95), (31, false));
        assert_eq!(t.update(32), (32, true));
        assert_eq!(t.update(33), (32, false));
        for _ in 0..6 {
            t.update(99);
        }
        assert_eq!(t.update(100), (99, false));
    }
}
