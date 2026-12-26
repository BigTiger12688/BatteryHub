//! One passive watcher shared by paired audio devices. Only matching battery fields enter the queue.
//! Layouts follow upstream fastpair.cpp and airpods_protocol.h.
use super::{bluetooth::Group, reception::Observed};
#[cfg(test)]
use crate::Device;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{LazyLock, Mutex, mpsc},
    time::{Duration, Instant},
};
use windows::{
    Devices::Bluetooth::Advertisement::{
        BluetoothLEAdvertisementReceivedEventArgs as Args,
        BluetoothLEAdvertisementWatcher as Watcher, BluetoothLEScanningMode,
    },
    Foundation::TypedEventHandler,
    Storage::Streams::{DataReader, IBuffer},
};

pub(crate) use super::parts::{Level, Parts};

use super::spec::Broadcast;
impl Broadcast {
    fn service(&self, data: &[u8]) -> Option<Parts> {
        let Self::Service {
            prefix,
            tags,
            length_shift,
            level_mask,
            charge_mask,
            ..
        } = self
        else {
            return None;
        };
        let mut rest = data.strip_prefix(prefix.as_slice())?;
        while let Some((&header, tail)) = rest.split_first() {
            let (field, next) = tail.split_at_checked(usize::from(header >> length_shift))?;
            rest = next;
            if tags.contains(&(header & ((1 << length_shift) - 1)))
                && let Some(parts) = Parts::buds(std::array::from_fn(|i| {
                    let v = *field.get(i)?;
                    Level::new(v & level_mask, v & charge_mask != 0)
                }))
            {
                return Some(parts);
            }
        }
        None
    }
    fn manufacturer(&self, mut data: &[u8]) -> Option<(u16, Parts)> {
        let Self::Manufacturer {
            tag,
            size,
            when,
            model_at,
            model_high,
            single,
            speakers,
            order,
            max,
            factor,
            fields,
            ..
        } = self
        else {
            return None;
        };
        while let [kind, n, tail @ ..] = data {
            let (body, rest) = tail.split_at_checked(*n as usize)?;
            data = rest;
            if kind != tag || n != size || !super::protocols::accepts(when, body) {
                continue;
            }
            let model = u16::from_le_bytes(*body.get(*model_at as usize..)?.first_chunk()?);
            if model >> 8 != u16::from(*model_high) {
                continue;
            }
            let [this, other, case] = fields.map(|[i, shift, mask, j, flag]| {
                let n = body.get(i as usize)?.checked_shr(shift.into())? & mask;
                if n > *max {
                    return None;
                }
                Level::new(n.checked_mul(*factor)?, body.get(j as usize)? & flag != 0)
            });
            let single = single.contains(&model);
            let levels = if single {
                let v = if this.is_some_and(|v| v.percent == 0)
                    && other.is_some_and(|v| v.percent > 0)
                {
                    other
                } else {
                    this
                };
                [v, None, None]
            } else if body.get(order[0] as usize)? & order[1] != 0 {
                [this, other, case]
            } else {
                [other, this, case]
            };
            if levels.iter().any(Option::is_some) {
                return Some((
                    model,
                    Parts {
                        single,
                        levels,
                        speaker: speakers.contains(&model),
                    },
                ));
            }
        }
        None
    }
}
#[cfg(test)]
fn fast_pair(data: &[u8]) -> Option<Parts> {
    crate::hid::system::provider("bluetooth")?
        .src
        .broadcast?
        .service(data)
}
#[cfg(test)]
fn apple(data: &[u8]) -> Option<(u16, Parts)> {
    crate::hid::system::manufacturer_broadcast()?
        .1
        .manufacturer(data)
}

pub(super) fn bytes(buf: IBuffer) -> Option<Vec<u8>> {
    let size = buf.Length().ok()?;
    if size == 0 || size > 4096 {
        return None;
    }
    let mut bytes = vec![0; size as usize];
    DataReader::FromBuffer(&buf)
        .ok()?
        .ReadBytes(&mut bytes)
        .ok()?;
    Some(bytes)
}

#[derive(Clone, Default, PartialEq, Eq)]
struct Targets {
    service: Option<Broadcast>,
    manufacturer: Option<Broadcast>,
    paired: BTreeSet<u64>,
    rotating: BTreeSet<u16>,
}

enum Match {
    Exact(u64, Parts),
    Model(u16, u64, i16, Parts),
}

impl Targets {
    fn configure(&mut self, disabled: impl Fn(&str) -> bool) -> bool {
        self.service = crate::hid::system::provider("bluetooth")
            .filter(|p| !disabled(p.id))
            .and_then(|p| p.src.broadcast);
        self.manufacturer = crate::hid::system::manufacturer_broadcast()
            .filter(|(id, _)| !disabled(id))
            .map(|(_, plan)| plan);
        (self.service.is_some() && !self.paired.is_empty())
            || (self.manufacturer.is_some() && !self.rotating.is_empty())
    }
    fn decode(&self, args: &Args) -> Option<Match> {
        let address = args.BluetoothAddress().ok()?;
        let paired = self.paired.contains(&address);
        if !paired && self.rotating.is_empty() {
            return None;
        }
        let adv = args.Advertisement().ok()?;
        if paired && let Some(plan @ Broadcast::Service { section: kind, .. }) = &self.service {
            for section in adv.GetSectionsByType(*kind).ok()? {
                if let Some(parts) = plan.service(&bytes(section.Data().ok()?)?) {
                    return Some(Match::Exact(address, parts));
                }
            }
        }
        // Some devices rotate addresses. Only consider paired hardware models.
        let rssi = args.RawSignalStrengthInDBm().ok()?;
        if !self.rotating.is_empty()
            && (-90..=0).contains(&rssi)
            && let Some(plan @ Broadcast::Manufacturer { company, .. }) = &self.manufacturer
        {
            for section in adv.GetManufacturerDataByCompanyId(*company).ok()? {
                if let Some((model, parts)) = plan.manufacturer(&bytes(section.Data().ok()?)?)
                    && self.rotating.contains(&model)
                {
                    return Some(Match::Model(model, address, rssi, parts));
                }
            }
        }
        None
    }
}

struct BroadcastSample {
    at: Instant,
    signal: i16,
    parts: Parts,
    // The time of the actual field, not of the last merged packet.
    observed: [Option<Instant>; 3],
}
impl BroadcastSample {
    fn current(&self, now: Instant) -> Option<Parts> {
        let mut parts = self.parts;
        for (slot, seen) in parts.levels.iter_mut().zip(self.observed) {
            if seen.is_some_and(|t| {
                t != self.at && now.saturating_duration_since(t) > Duration::from_secs(15)
            }) {
                *slot = None;
            }
        }
        parts.levels.iter().any(Option::is_some).then_some(parts)
    }
}
#[derive(Default)]
struct AdvertCache {
    watcher: Option<Subscription>,
    paired: BTreeMap<String, Group>,
    last_push: Option<Instant>,
    delivered: BTreeMap<String, (Instant, Parts)>,
    pending: bool,
    revision: u64,
    exact: BTreeMap<u64, (Instant, Parts)>,
    rotating: BTreeMap<(u16, u64), BroadcastSample>,
}
impl AdvertCache {
    fn remember(&mut self, event: Match, at: Instant) {
        match event {
            Match::Exact(addr, parts) => {
                if self.exact.get(&addr).is_some_and(|(seen, _)| *seen > at) {
                    return;
                }
                self.exact.insert(addr, (at, parts));
            }
            Match::Model(model, addr, rssi, mut parts) => {
                let previous = self.rotating.get(&(model, addr));
                if previous.is_some_and(|sample| sample.at > at) {
                    return;
                }
                // A later notification can omit the closed case or an idle
                // bud. Merge only recent updates from the same broadcaster.
                let mut observed = parts.levels.map(|v| v.map(|_| at));
                if let Some(previous) = previous
                    && !parts.single
                    && !previous.parts.single
                    && rssi.abs_diff(previous.signal) <= 15
                {
                    for (i, slot) in parts.levels.iter_mut().enumerate() {
                        if slot.is_none()
                            && let Some(when) = previous.observed[i]
                            && at.saturating_duration_since(when) <= Duration::from_secs(15)
                        {
                            *slot = previous.parts.levels[i];
                            observed[i] = Some(when);
                        }
                    }
                }
                self.rotating.insert(
                    (model, addr),
                    BroadcastSample {
                        at,
                        signal: rssi,
                        parts,
                        observed,
                    },
                );
            }
        }
    }
    #[cfg(test)]
    fn best(&self, model: u16, connected: bool, now: Instant) -> Option<Parts> {
        self.latest(model, connected, now, 10, None)
            .map(|v| v.value)
    }
    fn latest(
        &self,
        model: u16,
        connected: bool,
        now: Instant,
        factor: u8,
        minimum: Option<Instant>,
    ) -> Option<Observed> {
        let age = Duration::from_secs(if connected { 300 } else { 90 });
        let threshold = if connected { -90 } else { -80 };
        self.rotating
            .iter()
            .filter(|((pid, _), sample)| {
                *pid == model
                    && sample.signal >= threshold
                    && now.saturating_duration_since(sample.at) < age
                    && minimum.is_none_or(|time| sample.at >= time)
            })
            .max_by_key(|(_, sample)| {
                let recent = now.saturating_duration_since(sample.at) < Duration::from_secs(10);
                (recent, if recent { sample.signal } else { 0 }, sample.at)
            })
            .and_then(|(_, sample)| {
                let mut parts = Observed::new(sample.current(now)?, sample.at, "BLE", Some(factor));
                for (stamp, original) in parts.stamps.iter_mut().zip(sample.observed) {
                    if let (Some(s), Some(t)) = (stamp, original) {
                        s.time = t;
                    }
                }
                Some(parts)
            })
    }
}
static CACHE: LazyLock<Mutex<AdvertCache>> = LazyLock::new(Default::default);
static CONTINUOUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn enable_broadcasts() {
    CONTINUOUS.store(true, std::sync::atomic::Ordering::Release);
}
#[cfg(test)]
pub(super) fn running() -> bool {
    CACHE
        .lock()
        .unwrap()
        .watcher
        .as_ref()
        .is_some_and(Subscription::running)
}
pub(super) fn shutdown() -> bool {
    CONTINUOUS.store(false, std::sync::atomic::Ordering::Release);
    if let Ok(mut cache) = CACHE.try_lock() {
        *cache = AdvertCache::default();
        return true;
    }
    false
}
impl AdvertCache {
    fn acknowledge(&mut self, id: &str, at: Instant, parts: Parts, focus: Option<&super::Targets>) {
        if self
            .delivered
            .get(id)
            .is_some_and(|(previous, _)| at < *previous)
        {
            return;
        }
        let key = format!("bt:{id}");
        if focus.is_some_and(|keys| !keys.contains_key(&key)) {
            // The shared watcher was drained, but this device won't be in
            // the focused result. Allow delivery without waiting for a packet.
            self.pending |= self.should_send(id, at, parts);
            return;
        }
        crate::energy::broadcast(&key, at);
        self.delivered.insert(id.into(), (at, parts));
    }
    fn should_send(&self, id: &str, at: Instant, parts: Parts) -> bool {
        self.delivered.get(id).is_none_or(|(old, previous)| {
            at >= *old && (parts != *previous || at.duration_since(*old) >= Duration::from_secs(30))
        })
    }
    fn take_events(&mut self, wait: Option<Instant>) -> bool {
        let mut changed = false;
        if let Some(end) = wait
            && let Some(listener) = &self.watcher
            && let Some((event, at)) =
                super::receive_until(&listener.rx, end, super::sessions::stopping)
        {
            self.remember(event, at);
            changed = true;
        }
        for _ in 0..32 {
            let Some((event, at)) = self.watcher.as_ref().and_then(|w| w.rx.try_recv().ok()) else {
                break;
            };
            self.remember(event, at);
            changed = true;
        }
        self.rotating
            .retain(|_, r| r.at.elapsed() < Duration::from_secs(300));
        changed
    }
    fn find(&self, id: &str, g: &Group) -> Option<Observed> {
        let factor = match self.watcher.as_ref()?.targets.manufacturer.as_ref() {
            Some(Broadcast::Manufacturer { factor, .. }) => *factor,
            _ => 1,
        };
        // Apply the delivery time before ranking addresses. A delayed packet
        // may be stronger than the broadcaster that already supplied the UI.
        let minimum = self.delivered.get(id).map(|v| v.0);
        g.addresses
            .iter()
            .filter_map(|addr| self.exact.get(addr))
            .filter(|(t, _)| {
                t.elapsed() < Duration::from_secs(300) && minimum.is_none_or(|time| *t >= time)
            })
            .max_by_key(|(at, _)| *at)
            .map(|&(at, p)| Observed::new(p, at, "BLE", Some(1)))
            .or_else(|| {
                self.latest(
                    g.broadcast_model?,
                    g.audio_target(),
                    Instant::now(),
                    factor,
                    minimum,
                )
            })
    }
}
/// A stream notification must see the same broadcast data as a full scan,
/// even when unchanged advertisements are throttled for UI delivery.
pub(super) fn cached(id: &str, group: &Group, revision: u64) -> Option<Observed> {
    let cache = CACHE.try_lock().ok()?;
    if cache.revision != revision {
        return None;
    }
    cache.find(id, group)
}
pub(super) fn updates() -> BTreeMap<String, Group> {
    let Ok(mut cache) = CACHE.try_lock() else {
        return Default::default();
    };
    if cache.watcher.is_none()
        || cache.revision != crate::hid::system::revision()
        || cache
            .last_push
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        || (!cache.take_events(None) && !cache.pending)
    {
        return Default::default();
    }
    cache.pending = false;
    cache.last_push = Some(Instant::now());
    let mut rows = BTreeMap::new();
    let mut changed = Vec::new();
    for (id, g) in &cache.paired {
        let Some(parts) = cache.find(id, g) else {
            continue;
        };
        let Some(at) = parts.stamps.iter().flatten().map(|s| s.time).max() else {
            continue;
        };
        if !cache.should_send(id, at, parts.value) {
            continue;
        }
        crate::energy::broadcast(&format!("bt:{id}"), at);
        changed.push((id.clone(), (at, parts.value)));
        let mut group = g.clone();
        group.parts = Some(parts);
        rows.insert(id.clone(), group);
    }
    cache.delivered.extend(changed);
    rows
}
pub(super) fn read(
    groups: &mut BTreeMap<String, Group>,
    stop: Instant,
    focus: Option<&super::Targets>,
) {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if super::sessions::stopping() {
        return;
    }
    let revision = crate::hid::system::revision();
    if cache.revision != revision {
        *cache = AdvertCache {
            revision,
            ..Default::default()
        };
    }
    let mut targets = Targets::default();
    let mut ambiguous = BTreeSet::new();
    for group in groups
        .values()
        .filter(|g| g.audio_target() || g.paired_model())
    {
        if group.audio_target() {
            targets.paired.extend(&group.addresses);
        }
        if let Some(model) = group.broadcast_model
            && !targets.rotating.insert(model)
        {
            ambiguous.insert(model);
        }
    }
    targets.rotating.retain(|model| !ambiguous.contains(model));
    cache.exact.retain(|addr, (at, _)| {
        targets.paired.contains(addr) && at.elapsed() < Duration::from_secs(300)
    });
    cache.rotating.retain(|(model, _), sample| {
        targets.rotating.contains(model) && sample.at.elapsed() < Duration::from_secs(300)
    });
    if !targets.configure(crate::hid::custom::native::deleted) {
        cache.watcher = None;
        cache.paired.clear();
        cache.delivered.clear();
        cache.pending = false;
        return;
    }
    let continuous = CONTINUOUS.load(std::sync::atomic::Ordering::Acquire);
    let replace = cache
        .watcher
        .as_ref()
        .is_none_or(|w| w.targets != targets || !w.running());
    if replace {
        cache.watcher = None;
        cache.watcher = Subscription::start(targets);
    }
    if cache.watcher.is_none() {
        return;
    }
    let first = stop.min(Instant::now() + Duration::from_millis(2300));
    cache.take_events(replace.then_some(first));
    if !continuous {
        while Instant::now() < first && cache.take_events(Some(first)) {}
    }
    if super::sessions::stopping() || revision != crate::hid::system::revision() {
        cache.watcher = None;
        return;
    }
    cache.paired.clear();
    cache.pending = false;
    cache.delivered.retain(|id, _| {
        continuous
            && groups
                .get(id)
                .is_some_and(|g| g.audio_target() || g.paired_model())
    });
    for (id, group) in groups
        .iter_mut()
        .filter(|(_, g)| g.audio_target() || g.paired_model())
    {
        if continuous {
            cache.paired.insert(id.clone(), group.clone());
        }
        group.parts = cache.find(id, group);
        if continuous
            && let Some(parts) = group.parts
            && let Some(at) = parts.stamps.iter().flatten().map(|s| s.time).max()
        {
            cache.acknowledge(id, at, parts.value, focus);
        }
    }
    if !continuous {
        cache.watcher = None
    }
}
struct Subscription {
    watcher: Watcher,
    token: i64,
    targets: Targets,
    rx: mpsc::Receiver<(Match, Instant)>,
}
impl Subscription {
    fn running(&self) -> bool {
        use windows::Devices::Bluetooth::Advertisement::BluetoothLEAdvertisementWatcherStatus as State;
        matches!(self.watcher.Status(), Ok(State::Started | State::Created))
    }
    fn start(targets: Targets) -> Option<Self> {
        let watcher = Watcher::new().ok()?;
        watcher
            .SetScanningMode(BluetoothLEScanningMode::Passive)
            .ok()?;
        let (tx, rx) = mpsc::sync_channel(32);
        let filter = targets.clone();
        let cb = TypedEventHandler::<Watcher, Args>::new(move |_, args| {
            if let Some(found) = args.as_ref().and_then(|a| filter.decode(a)) {
                let _ = tx.try_send((found, Instant::now()));
            }
            Ok(())
        });
        let token = watcher.Received(&cb).ok()?;
        let subscription = Self {
            watcher,
            token,
            targets,
            rx,
        };
        subscription.watcher.Start().ok()?;
        Some(subscription)
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
        let _ = self.watcher.RemoveReceived(self.token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires a Windows Bluetooth radio. No device connection or battery query."]
    fn passive_watcher_starts_and_releases_on_this_pc() {
        let _apt = super::super::Apartment::new().unwrap();
        // Empty targets reject all advertisements before reading payloads.
        let s = Subscription::start(Targets::default()).unwrap();
        let watcher = s.watcher.clone();
        std::thread::sleep(Duration::from_secs(1));
        assert!(s.running());
        assert_eq!(
            watcher.ScanningMode().unwrap(),
            BluetoothLEScanningMode::Passive
        );
        drop(s);
        use windows::Devices::Bluetooth::Advertisement::BluetoothLEAdvertisementWatcherStatus as State;
        for _ in 0..40 {
            if watcher.Status() == Ok(State::Stopped) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(watcher.Status(), Ok(State::Stopped));
    }
    #[test]
    fn broadcast_throttle_never_delays_charge_or_level_changes() {
        let t = Instant::now();
        let mut cache = AdvertCache::default();
        let v = |n, c| Parts::buds([Level::new(n, c), None, None]).unwrap();
        cache.delivered.insert("a".into(), (t, v(60, false)));
        assert!(!cache.should_send("a", t + Duration::from_secs(1), v(60, false)));
        assert!(cache.should_send("a", t + Duration::from_secs(1), v(60, true)));
        assert!(cache.should_send("a", t + Duration::from_secs(1), v(50, false)));
        assert!(cache.should_send("a", t + Duration::from_secs(30), v(60, false)));
        assert!(cache.should_send("b", t, v(60, false)));
    }

    #[test]
    fn late_advertisements_cannot_roll_back_exact_or_rotating_samples() {
        let mut cache = AdvertCache::default();
        let now = Instant::now();
        let late = now - Duration::from_secs(2);
        let latest = Parts::buds([Level::new(85, true), None, None]).unwrap();
        let old = Parts::buds([Level::new(3, false), None, None]).unwrap();
        for (time, data) in [(now, latest), (late, old)] {
            cache.remember(Match::Exact(12, data), time);
            cache.remember(Match::Model(3, 12, -30, data), time);
        }
        assert_eq!(cache.exact[&12], (now, latest));
        assert_eq!(cache.best(3, true, now), Some(latest));
        assert_eq!(cache.rotating[&(3, 12)].observed, [Some(now), None, None]);
        cache.remember(Match::Model(3, 13, -20, old), late);
        assert_eq!(cache.rotating[&(3, 13)].parts, old);
    }

    #[test]
    fn targeted_inventory_does_not_acknowledge_unselected_broadcasts() {
        let mut cache = AdvertCache::default();
        let t = Instant::now();
        let old = Parts::buds([Level::new(55, false), None, None]).unwrap();
        let fresh = Parts::buds([Level::new(55, true), None, None]).unwrap();
        cache.delivered.insert("other".into(), (t, old));
        let targets = super::super::Targets::from([("bt:selected".into(), None)]);
        let now = t + Duration::from_secs(2);
        cache.acknowledge("other", now, old, Some(&targets));
        assert!(!cache.pending);
        cache.acknowledge("other", now, fresh, Some(&targets));
        assert!(cache.pending);
        assert_eq!(cache.delivered["other"], (t, old));
        assert!(cache.should_send("other", now, fresh));
        cache.acknowledge("selected", now, old, Some(&targets));
        assert!(!cache.should_send("selected", now, old));
        cache.acknowledge("other", now, fresh, None);
        assert!(!cache.should_send("other", now, fresh));
    }
    #[test]
    fn rotating_addresses_use_recent_signal_and_expire() {
        let model = 0x2014;
        let now = Instant::now();
        let a = Parts::buds([Level::new(88, false), None, None]).unwrap();
        let b = Parts::buds([None, None, Level::new(65, true)]).unwrap();
        let mut cache = AdvertCache::default();
        cache.remember(Match::Model(model, 1, -59, a), now);
        cache.remember(Match::Model(model, 2, -82, b), now + Duration::from_secs(6));
        assert_eq!(
            cache.best(model, true, now + Duration::from_secs(7)),
            Some(a)
        );
        assert_eq!(
            cache.best(model, true, now + Duration::from_secs(11)),
            Some(b)
        );
        assert_eq!(
            cache.best(model, false, now + Duration::from_secs(11)),
            Some(a)
        );
        assert_eq!(
            cache.best(model, false, now + Duration::from_secs(91)),
            None
        );
    }

    #[test]
    fn service_and_manufacturer_switches_are_independent() {
        let mut targets = Targets::default();
        targets.paired.insert(1234);
        targets.rotating.insert(5678);
        assert!(targets.configure(|id| id == "bt"));
        assert!(targets.service.is_none() && targets.manufacturer.is_some());
        assert!(targets.configure(|id| id == "apple"));
        assert!(targets.service.is_some() && targets.manufacturer.is_none());
        assert!(!targets.configure(|_| true));
        targets.rotating.clear();
        assert!(!targets.configure(|id| id == "bt"));
    }

    #[test]
    fn fast_pair_separates_charging_and_discharging_buds() {
        let packet = [0x2c, 0xfe, 0, 0x11, 0x90, 0x33, 0x80 | 20, 60, 70];
        let mut device = Device::default();
        fast_pair(&packet).unwrap().apply(&mut device);
        assert_eq!(device.percent, 60);
        assert!(!device.charging);
        assert_eq!(device.detail, "L 20% ⚡, R 60%, case 70%");
        for len in 0..packet.len() {
            assert!(fast_pair(&packet[..len]).is_none());
        }
        assert!(fast_pair(&[0x2c, 0xfe, 0, 0x34, 127, 127, 255]).is_none());
    }

    #[test]
    fn independent_case_and_buds_do_not_renew_missing_fields() {
        let mut packet = [0; 27];
        packet[..8].copy_from_slice(&[7, 25, 1, 0x14, 0x20, 0x20, 0x57, 0x29]);
        let (model, all) = apple(&packet).unwrap();
        let mut device = Device::default();
        all.apply(&mut device);
        assert_eq!(device.detail, "L 70%, R 50% ⚡, case 90%");
        assert_eq!(device.percent, 70);
        let mut cache = AdvertCache::default();
        let start = Instant::now();
        cache.remember(Match::Model(model, 1, -55, all), start);
        packet[7] = 0x2f;
        let (_, ears) = apple(&packet).unwrap();
        for secs in [7, 14, 21, 28] {
            let at = start + Duration::from_secs(secs);
            cache.remember(Match::Model(model, 1, -55, ears), at);
            let seen = cache.best(model, true, at).unwrap();
            assert_eq!(seen.levels[2].is_some(), secs <= 15);
            assert_eq!(seen.levels[..2], ears.levels[..2]);
        }
    }

    #[test]
    fn apple_rotating_broadcaster_and_unknown_case() {
        let mut bytes = [0; 27];
        bytes[..8].copy_from_slice(&[7, 25, 1, 0x14, 0x20, 0x20, 0x57, 0x2f]);
        let (model, parts) = apple(&bytes).unwrap();
        assert_eq!(model, 0x2014);
        let mut device = Device::default();
        parts.apply(&mut device);
        assert_eq!(device.percent, 70);
        assert_eq!(device.detail, "L 70%, R 50% ⚡");
        bytes[5] = 0;
        apple(&bytes).unwrap().1.apply(&mut device);
        assert_eq!(device.detail, "L 50% ⚡, R 70%");
        for len in 0..bytes.len() {
            assert!(apple(&bytes[..len]).is_none());
        }
    }

    #[test]
    fn beats_and_airpods_max_are_single_battery() {
        let mut bytes = [0; 27];
        bytes[..8].copy_from_slice(&[7, 25, 1, 0x0a, 0x20, 0, 9, 0x10]);
        let mut device = Device::default();
        apple(&bytes).unwrap().1.apply(&mut device);
        assert_eq!(device.percent, 90);
        assert!(device.charging);
        assert!(device.detail.is_empty());
    }

    #[test]
    fn fast_pair_unknown_field_does_not_mask_the_next_valid_battery_field() {
        let data = [0x2c, 0xfe, 0, 0x33, 127, 127, 255, 0x34, 0x81, 82, 63];
        let v = fast_pair(&data).unwrap();
        assert_eq!(
            v.levels,
            [
                Level::new(1, true),
                Level::new(82, false),
                Level::new(63, false)
            ]
        );
        assert!(fast_pair(&data[..data.len() - 1]).is_none());
    }

    #[test]
    fn rotating_observations_expire_at_the_connection_specific_boundary() {
        let t = Instant::now();
        let mut cache = AdvertCache::default();
        let data = Parts::single(Level::new(87, false).unwrap(), false);
        cache.remember(Match::Model(2, 1, -42, data), t);
        for (connected, seconds) in [(false, 90), (true, 300)] {
            let edge = t + Duration::from_secs(seconds);
            assert_eq!(
                cache.best(2, connected, edge - Duration::from_millis(1)),
                Some(data)
            );
            assert_eq!(cache.best(2, connected, edge), None);
        }
    }

    #[test]
    fn broadcast_acknowledgement_never_moves_backwards_during_inventory() {
        let t = Instant::now();
        let mut cache = AdvertCache::default();
        let data = |p| Parts::single(Level::new(p, false).unwrap(), false);
        cache.acknowledge("reorder", t, data(82), None);
        cache.acknowledge("reorder", t - Duration::from_secs(2), data(4), None);
        assert_eq!(cache.delivered["reorder"], (t, data(82)));
        assert!(!cache.should_send("reorder", t, data(82)));
    }

    #[test]
    fn same_tick_charge_transition_is_distinct_from_an_identical_repeat() {
        let t = Instant::now();
        let mut cache = AdvertCache::default();
        let data = |c| Parts::single(Level::new(44, c).unwrap(), false);
        cache.delivered.insert("same-tick".into(), (t, data(false)));
        assert!(cache.should_send("same-tick", t, data(true)));
        assert!(!cache.should_send("same-tick", t, data(false)));
        assert!(!cache.should_send("same-tick", t - Duration::from_millis(1), data(true)));
    }

    #[test]
    fn rotated_broadcasters_never_exchange_missing_ears_or_charge_flags() {
        let t = Instant::now();
        let mut cache = AdvertCache::default();
        let left = Parts::buds([Level::new(4, false), None, None]).unwrap();
        let right = Parts::buds([None, Level::new(77, true), None]).unwrap();
        cache.remember(Match::Model(11, 1, -50, left), t);
        cache.remember(Match::Model(11, 2, -45, right), t + Duration::from_secs(1));
        assert_eq!(
            cache.best(11, true, t + Duration::from_secs(2)),
            Some(right)
        );
        cache.remember(Match::Model(11, 1, -82, right), t + Duration::from_secs(2));
        assert_eq!(cache.rotating[&(11, 1)].parts, right);
    }

    #[test]
    fn stronger_old_rotating_address_cannot_undo_a_delivered_switch() {
        let t = Instant::now();
        let mut cache = AdvertCache::default();
        let fresh = Parts::single(Level::new(83, true).unwrap(), false);
        let stale = Parts::single(Level::new(9, false).unwrap(), false);
        cache.remember(Match::Model(11, 1, -65, fresh), t);
        cache.remember(Match::Model(11, 2, -45, stale), t - Duration::from_secs(2));
        assert_eq!(cache.latest(11, true, t, 10, Some(t)).unwrap().value, fresh);
        assert_eq!(cache.best(11, true, t), Some(stale));
        assert!(
            cache
                .latest(11, true, t, 10, Some(t + Duration::from_secs(1)))
                .is_none()
        );
    }

    #[test]
    fn alternating_case_and_ear_preserve_individual_receipt_times() {
        let t = Instant::now();
        let mut cache = AdvertCache::default();
        for (i, levels) in [
            [Level::new(40, true), None, None],
            [None, None, Level::new(99, false)],
            [None, Level::new(22, false), None],
        ]
        .into_iter()
        .enumerate()
        {
            cache.remember(
                Match::Model(11, 1, -51, Parts::buds(levels).unwrap()),
                t + Duration::from_secs(i as u64 * 6),
            );
        }
        let current = |s| {
            cache
                .latest(11, true, t + Duration::from_secs(s), 10, None)
                .unwrap()
        };
        let all = current(13);
        assert_eq!(
            all.stamps.map(|s| s.map(|v| v.time)),
            [
                Some(t),
                Some(t + Duration::from_secs(12)),
                Some(t + Duration::from_secs(6))
            ]
        );
        assert_eq!(
            current(16).value.levels,
            [None, Level::new(22, false), Level::new(99, false)]
        );
        assert_eq!(
            current(22).value.levels,
            [None, Level::new(22, false), None]
        );
    }
}
