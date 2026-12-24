//! Passive advertisements for paired audio devices. A short-lived
//! listener avoids continuously receiving nearby devices' advertisements.
//! Layouts follow upstream fastpair.cpp and airpods_protocol.h.
use super::bluetooth::Group;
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
            if tags.contains(&(header & ((1 << length_shift) - 1))) && !field.is_empty() {
                return Parts::buds(std::array::from_fn(|i| {
                    let v = *field.get(i)?;
                    Level::new(v & level_mask, v & charge_mask != 0)
                }));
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

#[derive(Default)]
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
    revision: u64,
    exact: BTreeMap<u64, (Instant, Parts)>,
    rotating: BTreeMap<(u16, u64), BroadcastSample>,
}
impl AdvertCache {
    fn remember(&mut self, event: Match, at: Instant) {
        match event {
            Match::Exact(addr, parts) => {
                self.exact.insert(addr, (at, parts));
            }
            Match::Model(model, addr, rssi, mut parts) => {
                // A later notification can omit the closed case or an idle
                // bud. Merge only recent updates from the same broadcaster.
                let mut observed = parts.levels.map(|v| v.map(|_| at));
                if let Some(previous) = self.rotating.get(&(model, addr))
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
    fn best(&self, model: u16, connected: bool, now: Instant) -> Option<Parts> {
        let age = Duration::from_secs(if connected { 300 } else { 90 });
        let threshold = if connected { -90 } else { -80 };
        self.rotating
            .iter()
            .filter(|((pid, _), sample)| {
                *pid == model
                    && sample.signal >= threshold
                    && now.saturating_duration_since(sample.at) <= age
            })
            .max_by_key(|(_, sample)| {
                let recent = now.saturating_duration_since(sample.at) < Duration::from_secs(10);
                (recent, if recent { sample.signal } else { 0 }, sample.at)
            })
            .and_then(|(_, sample)| sample.current(now))
    }
}
pub(super) fn read(groups: &mut BTreeMap<String, Group>, stop: Instant) {
    static CACHE: LazyLock<Mutex<AdvertCache>> = LazyLock::new(Default::default);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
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
    if targets.paired.is_empty() && targets.rotating.is_empty() {
        return;
    }
    if !targets.configure(crate::hid::custom::native::deleted) {
        return;
    }
    listen(targets, stop, &mut cache);
    if revision != crate::hid::system::revision() {
        return;
    }
    for group in groups
        .values_mut()
        .filter(|g| g.audio_target() || g.paired_model())
    {
        group.parts = group
            .addresses
            .iter()
            .find_map(|addr| cache.exact.get(addr).map(|(_, p)| *p))
            .or_else(|| cache.best(group.broadcast_model?, group.audio_target(), Instant::now()));
    }
}
fn listen(targets: Targets, stop: Instant, cache: &mut AdvertCache) {
    if Instant::now() >= stop {
        return;
    }
    let Ok(watcher) = Watcher::new() else { return };
    if watcher
        .SetScanningMode(BluetoothLEScanningMode::Passive)
        .is_err()
    {
        return;
    }
    let (tx, rx) = mpsc::sync_channel(32);
    let callback = TypedEventHandler::<Watcher, Args>::new(move |_, args| {
        if let Some(found) = args.as_ref().and_then(|a| targets.decode(a)) {
            let _ = tx.try_send(found);
        }
        Ok(())
    });
    let Ok(token) = watcher.Received(&callback) else {
        return;
    };
    if watcher.Start().is_ok() {
        let deadline = stop.min(Instant::now() + Duration::from_millis(2300));
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(event) => cache.remember(event, Instant::now()),
                Err(_) => break,
            }
        }
        let _ = watcher.Stop();
    }
    let _ = watcher.RemoveReceived(token);
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
