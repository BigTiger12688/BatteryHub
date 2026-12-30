//! Opt-in USB family detection. A match requires the complete report layout,
//! an ordinary USB product, and absence of a dedicated driver or exclusion.
use super::{Device, DeviceInfo, HidApi, Reading, lengths, mice, product, safety};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    sync::{LazyLock, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};

type Id = (u16, u16);
type Sizes = (u16, u16, u16);

use super::{
    engine,
    mice::{Discovery, Scope},
};
fn never(id: Id) -> bool {
    matches!(id.0, 0 | 65535)
        || matches!(id.1, 0 | 65535)
        || super::scheduled::reserved(id.0, id.1)
        || safety::blocked_product(id)
}
fn policy(family: &str) -> Option<Discovery> {
    engine::config(&format!("auto:{family}"))
        .wireless?
        .discovery
}
pub(super) fn family(id: Id, iface: i32, usage: Id, size: Sizes) -> Option<String> {
    if never(id) {
        return None;
    }
    let snapshot = engine::snapshot();
    let mut found = None;
    for key in &snapshot.discovery {
        let Some(base) = snapshot
            .configs
            .get(key)
            .and_then(|c| c.wireless.as_ref())
            .and_then(|w| w.discovery.as_ref())
        else {
            continue;
        };
        if base.scope != Scope::Experimental
            || !base.layouts.iter().any(|l| l.accepts(iface, usage, size))
            || !base.accepts(id)
            || super::custom::native::deleted(key)
        {
            continue;
        }
        let changed =
            super::custom::native::options(key).filter(|c| c.compatible(&snapshot.configs[key]));
        let d = changed
            .as_ref()
            .and_then(|c| c.wireless.as_ref())
            .and_then(|w| w.discovery.as_ref())
            .unwrap_or(base);
        if d.scope == Scope::Experimental
            && d.accepts(id)
            && d.layouts.iter().any(|l| l.accepts(iface, usage, size))
        {
            if found.is_some() {
                return None;
            }
            found = key.strip_prefix("auto:").map(str::to_owned);
        }
    }
    found
}
fn ask(api: &HidApi, c: &DeviceInfo, family: &str, skipped: &mut bool) -> Option<Reading> {
    let config = super::engine::config(&format!("auto:{family}"));
    let key = format!("auto:{family}:{:04X}:{:04X}", c.vendor_id(), c.product_id());
    let _scope = super::traffic::begin(c, 0, Some(&key), Some(&format!("auto:{family}")));
    let d = super::meter::measured_flow(c, || {
        let mut d = super::flow::poll(api, c, &config.flows)?;
        d.key = format!("auto:{family}:{:04X}:{:04X}", c.vendor_id(), c.product_id());
        Some(d)
    });
    *skipped |= super::traffic::denied();
    let d = d?;
    Reading::new(u8::try_from(d.percent).ok()?, d.charging)
}

#[derive(Default)]
struct History {
    revision: u64,
    confirmed: BTreeMap<Id, String>,
    attempts: BTreeMap<Id, (Instant, u8)>,
    last: BTreeMap<Id, Device>,
    pinned: BTreeMap<Id, String>,
}
impl History {
    fn load() -> Self {
        let mut h = Self::default();
        if let Ok(text) = fs::read_to_string(crate::monitor::data_dir().join("hid-families.tsv")) {
            for line in text.lines().take(4096) {
                if let Some((id, profile)) = line.split_once('\t')
                    && let Some((v, p)) = id.split_once(':')
                    && let (Ok(v), Ok(p)) = (u16::from_str_radix(v, 16), u16::from_str_radix(p, 16))
                {
                    h.confirmed.insert((v, p), profile.to_string());
                }
            }
        }
        h
    }
    fn persist(&self) {
        let dir = crate::monitor::data_dir();
        if fs::create_dir_all(&dir).is_ok() {
            let text: String = self
                .confirmed
                .iter()
                .map(|((v, p), f)| format!("{v:04X}:{p:04X}\t{f}\n"))
                .collect();
            let _ = fs::write(dir.join("hid-families.tsv"), text);
        }
    }
    fn remove_absent(&mut self, present: &BTreeSet<Id>) {
        self.last.retain(|id, _| present.contains(id));
        self.attempts
            .retain(|id, (_, failures)| *failures > 0 || present.contains(id));
    }
    fn due(&self, id: Id, profile: &str) -> bool {
        if self.confirmed.get(&id).is_some_and(|name| name != profile) {
            return false;
        }
        let Some((last, failures)) = self.attempts.get(&id) else {
            return true;
        };
        let delay = match failures {
            0..=2 => 0,
            3 => 300,
            4 => 600,
            5 => 1200,
            _ => 3600,
        };
        last.elapsed()
            >= Duration::from_secs(
                delay.max(
                    policy(profile)
                        .and_then(|d| d.interval_sec)
                        .unwrap_or_default()
                        .into(),
                ),
            )
    }
    fn record(&mut self, id: Id, profile: &str, ok: bool) {
        let count = self.attempts.get(&id).map_or(0, |p| p.1);
        self.attempts.insert(
            id,
            (Instant::now(), if ok { 0 } else { count.saturating_add(1) }),
        );
        if ok && self.confirmed.insert(id, profile.into()).is_none() {
            self.persist();
        }
    }
}

pub(super) fn poll(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>, excluded: &BTreeSet<Id>) {
    if !safety::EXPERIMENTAL.load(Ordering::Acquire) {
        return;
    }
    static LOG: LazyLock<Mutex<History>> = LazyLock::new(|| Mutex::new(History::load()));
    let Ok(mut log) = LOG.lock() else { return };
    let revision = super::custom::native::revision();
    if log.revision != revision {
        log.revision = revision;
        log.last.clear();
        log.attempts.clear();
        log.pinned.clear();
    }
    let mut groups = BTreeMap::<Id, BTreeMap<String, Vec<&DeviceInfo>>>::new();
    let mut present = BTreeSet::new();
    let mut names = BTreeMap::new();
    for c in api.device_list() {
        let id = (c.vendor_id(), c.product_id());
        present.insert(id);
        if !super::traffic::targeted(id)
            || never(id)
            || excluded.contains(&id)
            || super::matched(id.0, id.1)
            || super::custom::configured(id.0, id.1)
            || mice::family_candidate(id.0, id.1)
            || super::endpoints::candidate(c)
            || safety::blocked(c)
            || !super::access::permitted(c)
            || !matches!(c.bus_type(), hidapi::BusType::Usb)
        {
            continue;
        }
        let name = product(c, "");
        if !name.is_empty() {
            names.insert(id, name);
        }
        let Some(size) = lengths(c) else { continue };
        let Some(f) = family(id, c.interface_number(), (c.usage_page(), c.usage()), size) else {
            continue;
        };
        if log
            .confirmed
            .get(&id)
            .or_else(|| log.pinned.get(&id))
            .is_some_and(|p| p != &f)
        {
            continue;
        }
        if super::custom::native::deleted(&format!("auto:{f}")) {
            continue;
        }
        groups.entry(id).or_default().entry(f).or_default().push(c);
    }
    log.remove_absent(&present);
    let end = Instant::now() + Duration::from_secs(3);
    for (id, profiles) in groups {
        if !safety::EXPERIMENTAL.load(Ordering::Acquire) || Instant::now() >= end {
            return;
        }
        // Never guess between unrelated families on one unconfirmed product.
        if profiles.len() != 1 {
            continue;
        }
        let Some((f, interfaces)) = profiles.into_iter().next() else {
            continue;
        };
        let f = f.as_str();
        if log.confirmed.contains_key(&id) {
            safety::detected(id.0, id.1);
        }
        if !log.due(id, f) {
            if let Some(d) = log.last.get(&id) {
                let _ = tx.send(Device {
                    replayed: true,
                    ..d.clone()
                });
            }
            continue;
        }
        let Some(name) = names.remove(&id) else {
            continue;
        };
        let Some(profile) = policy(f) else { continue };
        let mut skipped = false;
        let reply = interfaces.into_iter().take(4).find_map(|c| {
            if safety::blocked(c)
                || super::custom::configured(id.0, id.1)
                || Instant::now() >= end
                || !safety::EXPERIMENTAL.load(Ordering::Acquire)
            {
                return None;
            }
            let Some(probe) = super::access::Probe::start(c, &format!("auto:{f}")) else {
                skipped = true;
                return None;
            };
            let r = ask(api, c, f, &mut skipped)?;
            if (r.percent > 0 || log.confirmed.contains_key(&id))
                && !(profile.reject_charging == Some(true) && r.charging)
            {
                probe.success();
            }
            Some((r, c))
        });
        if skipped && reply.is_none() {
            continue;
        }
        let reading = reply.filter(|(r, _)| {
            (r.percent > 0 || log.confirmed.contains_key(&id))
                && !(profile.reject_charging == Some(true) && r.charging)
        });
        if reply.is_some() && reading.is_none() {
            log.pinned.insert(id, f.to_owned());
        }
        log.record(id, f, reading.is_some());
        let Some((r, c)) = reading else {
            log.last.remove(&id);
            continue;
        };
        let Some(kind) = profile.kind.as_deref() else {
            continue;
        };
        let mut device = r.device(
            format!("auto:{f}:{:04X}:{:04X}", id.0, id.1),
            &name,
            kind,
            false,
        );
        device = device.with_hid(c);
        device.library_id = Some(format!("auto:{f}"));
        device.detail = format!("Auto-detected ({f})");
        if profile.interval_sec.is_some() {
            log.last.insert(id, device.clone());
        }
        safety::detected(id.0, id.1);
        if tx.send(device).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusions_cover_other_vendor_firmware() {
        for pid in [0x0411, 0x0412] {
            assert!(family((0x3547, pid), 0, (0xFF90, 1), (64, 64, 0)).is_none());
        }
        let excluded = policy("compx").unwrap().excluded_products;
        assert!(excluded.len() > 150);
        assert!(excluded.windows(2).all(|w| w[0] < w[1]));
        for id in [
            (0x3554, 0xFA09),
            (0x1915, 0xAC0B),
            (0x0ECB, 0x20D9),
            (0x03F0, 0xD93),
            (0x057E, 1),
            (0x054C, 42),
            (0x045E, 88),
        ] {
            assert!(family(id, 1, (0xff02, 2), (17, 17, 0)).is_none());
        }
        assert!(family((0x373B, 0x1029), 1, (0xFF02, 2), (17, 17, 0)).is_none());
        assert!(family((0x413C, 1), 1, (0xFF13, 1), (62, 62, 0)).is_none());
        assert_eq!(
            family((0x1234, 1), 1, (0xFF02, 2), (17, 17, 0)),
            Some("compx".to_owned())
        );
    }
    #[test]
    fn absence_drops_paced_sample_but_preserves_confirmed_protocol() {
        let id = (7, 12);
        let mut h = History::default();
        h.last.insert(id, Device::default());
        h.attempts.insert(id, (Instant::now(), 0));
        h.confirmed.insert(id, "evision".to_string());
        assert!(!h.due(id, "evision"));
        h.remove_absent(&BTreeSet::new());
        assert!(h.last.is_empty());
        assert!(h.due(id, "evision"));
        assert!(!h.due(id, "compx"));
    }
    #[test]
    fn failed_queries_back_off_and_never_switch_confirmed_profiles() {
        let mut h = History::default();
        let id = (1, 2);
        h.record(id, "evision", false);
        assert!(!h.due(id, "evision"));
        for _ in 0..2 {
            h.record(id, "compx", false);
        }
        assert!(!h.due(id, "compx"));
        h.attempts.get_mut(&id).unwrap().0 -= Duration::from_secs(301);
        assert!(h.due(id, "compx"));
        h.confirmed.insert(id, "drivercore".into());
        assert!(!h.due(id, "compx"));
    }
}
