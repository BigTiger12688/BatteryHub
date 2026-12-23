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
    Cyclone(String, u64),
    Armor,
    Serial(u16),
}
#[derive(Clone)]
enum Job {
    Audio(Model),
    Cyclone(bool),
    Armor,
    Serial(String),
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Policy {
    Classic,
    Aap,
    Speaker,
    Le,
    Armor,
    Serial,
}
impl Job {
    fn policy(&self) -> Policy {
        match self {
            Self::Audio(m) if m.transport == "accessory" => Policy::Aap,
            Self::Audio(m) if m.codec == "fastPairGatt" => Policy::Le,
            Self::Cyclone(_) => Policy::Le,
            Self::Audio(m) if m.transport == "gatt" => Policy::Speaker,
            Self::Audio(_) => Policy::Classic,
            Self::Armor => Policy::Armor,
            Self::Serial(_) => Policy::Serial,
        }
    }
    fn run(self, key: Key) -> Option<Reading> {
        let _apt = super::Apartment::new();
        match (self, key) {
            (Self::Audio(m), Key::Classic(_, addr)) if rfcomm::paired(addr) => {
                rfcomm::read(addr, m).map(Reading::Split)
            }
            (Self::Cyclone(dongle), Key::Cyclone(id, addr)) => {
                let mut d = gatt::gamesir(addr)?;
                d.key = format!("bt:{id}");
                d.library_id = Some("gamesir".into());
                if dongle {
                    d.via = crate::hid::WIRELESS.into()
                }
                Some(Reading::Whole(Box::new(d)))
            }
            (Self::Armor, Key::Armor) => Some(Reading::Whole(Box::new(
                crate::hid::system::decode("armorx", &[gatt::armor()?])?,
            ))),
            (Self::Serial(path), Key::Serial(pid)) => atk_serial::read(pid, &path)
                .map(Box::new)
                .map(Reading::Whole),
            _ => None,
        }
    }
}
impl Policy {
    fn gap(self, failures: u8) -> Duration {
        let seconds = match self {
            Policy::Classic => (300_u64 << failures.saturating_sub(1).min(3)).min(1800),
            Policy::Aap => {
                if failures == 0 {
                    120
                } else {
                    30
                }
            }
            Policy::Le => {
                if failures == 0 {
                    120
                } else {
                    60
                }
            }
            Policy::Armor | Policy::Speaker => 60,
            Policy::Serial => 5,
        };
        Duration::from_secs(seconds)
    }
    fn expiry(self) -> Duration {
        Duration::from_secs(match self {
            Policy::Classic | Policy::Speaker => 300,
            Policy::Aap | Policy::Le => 360,
            Policy::Armor => 600,
            Policy::Serial => 15,
        })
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
    fn update(&mut self, pct: i32) -> (i32, bool) {
        if self.raw.len() == 5 {
            self.raw.pop_front();
        }
        self.raw.push_back(pct);
        let mut sorted = self.raw.clone().into_iter().collect::<Vec<_>>();
        sorted.sort_unstable();
        let n = sorted.len();
        let level = (sorted[n / 2] + sorted[(n - 1) / 2] + 1) / 2;
        if self.smooth.len() == 4 {
            self.smooth.pop_front();
        }
        self.smooth.push_back(level);
        (
            level,
            level < 99 && self.smooth.len() == 4 && level - self.smooth[0] >= 2,
        )
    }
}

struct Slot {
    pending: Option<JoinHandle<(Instant, Option<Reading>)>>,
    last: Option<(Instant, Reading)>,
    next: Instant,
    failures: u8,
    trend: Trend,
    policy: Policy,
}
impl Slot {
    fn new(policy: Policy) -> Self {
        Self {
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
            if self.policy == Policy::Armor
                && let Reading::Whole(device) = &mut result
            {
                (device.percent, device.charging) = self.trend.update(device.percent);
                if device.charging {
                    device.detail = "Charging inferred from trend".into()
                }
            }
            self.failures = 0;
            self.last = Some((at, result));
        } else {
            self.failures = self.failures.saturating_add(1);
            if matches!(self.policy, Policy::Serial | Policy::Classic) {
                self.last = None
            }
        }
        self.next = at + self.policy.gap(self.failures);
    }
    fn apply(&self, key: &Key, groups: &mut Groups, devices: &mut Vec<Device>) {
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
                if let Key::Cyclone(id, _) = key {
                    groups.remove(id);
                }
                devices.push(d.as_ref().clone())
            }
        }
    }
}

fn targets(groups: &Groups, Receivers { armor, cyclone }: Receivers) -> BTreeMap<Key, Job> {
    let mut jobs = BTreeMap::new();
    if armor
        && !crate::hid::custom::native::deleted("armorx")
        && crate::hid::system::source("armorx")
            .and_then(|v| v.product)
            .is_some_and(|[v, p]| !crate::hid::ignored(v, p))
    {
        jobs.insert(Key::Armor, Job::Armor);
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
            && group.name.to_ascii_lowercase().starts_with(
                crate::hid::system::source("gamesir")
                    .map(|v| v.prefix)
                    .as_deref()
                    .unwrap_or("\0"),
            )
            && !crate::hid::custom::native::deleted("gamesir")
            && crate::hid::system::source("gamesir")
                .and_then(|v| v.product)
                .is_some_and(|[v, p]| !crate::hid::ignored(v, p))
        {
            jobs.insert(Key::Cyclone(id.clone(), addr), Job::Cyclone(cyclone));
        }
    }
    jobs
}

pub fn collect(
    groups: &mut Groups,
    devices: &mut Vec<Device>,
    stop: Instant,
    receivers: Receivers,
) {
    static CACHE: LazyLock<Mutex<BTreeMap<Key, Slot>>> = LazyLock::new(Default::default);
    let jobs = targets(groups, receivers);
    // This is only called by the single guarded poll thread. A worker never
    // needs to take CACHE, even if its result arrives after this poll ends.
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|k, slot| {
        slot.ready();
        if jobs.contains_key(k) {
            return true;
        }
        slot.last = None;
        slot.pending.is_some()
    });
    let mut active = cache.values().filter(|s| s.pending.is_some()).count();
    let mut wait = false;
    for (key, job) in &jobs {
        let slot = cache
            .entry(key.clone())
            .or_insert_with(|| Slot::new(job.policy()));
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
            wait |= slot.last.is_none() && slot.failures == 0 || slot.policy == Policy::Serial;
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
    for key in jobs.keys() {
        cache[key].apply(key, groups, devices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_rate_limit() {
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 255].map(|n| Policy::Classic.gap(n).as_secs()),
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
