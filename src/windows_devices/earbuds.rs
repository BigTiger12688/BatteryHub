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

fn fast_pair(bytes: &[u8]) -> Option<Parts> {
    // AD 0x16, UUID FE2C little-endian, followed by version 0 and length/type fields.
    let mut rest = bytes.strip_prefix(&[0x2c, 0xfe, 0x00])?;
    while let Some((&header, tail)) = rest.split_first() {
        let (field, next) = tail.split_at_checked(usize::from(header >> 4))?;
        rest = next;
        if matches!(header & 0x0f, 3 | 4) && !field.is_empty() {
            return Parts::buds(std::array::from_fn(|i| Level::packed(*field.get(i)?)));
        }
    }
    None
}

fn apple(mut bytes: &[u8]) -> Option<(u16, Parts)> {
    while let [tag, len, tail @ ..] = bytes {
        let (body, rest) = tail.split_at_checked(usize::from(*len))?;
        bytes = rest;
        if *tag != 7 || *len != 25 || body[0] != 1 || body[2] != 0x20 {
            continue;
        }
        let model = u16::from_le_bytes([body[1], body[2]]);
        let single = matches!(
            model,
            0x200a
                | 0x201f
                | 0x202d
                | 0x2003
                | 0x2005
                | 0x2006
                | 0x2009
                | 0x200c
                | 0x200d
                | 0x2010
                | 0x2017
                | 0x2025
                | 0x201a
        );
        let level = |n: u8, flag: u8| {
            (n <= 10).then_some(Level {
                percent: n * 10,
                charging: body[5] & flag != 0,
            })
        };
        let this = level(body[4] & 15, 0x10);
        let other = level(body[4] >> 4, 0x20);
        let case = level(body[5] & 15, 0x40);
        let levels = if single {
            let value = if body[4] & 15 == 0 && other.is_some_and(|l| l.percent > 0) {
                other
            } else {
                this
            };
            [value, None, None]
        } else if body[3] & 0x20 != 0 {
            [this, other, case]
        } else {
            [other, this, case]
        };
        if levels.iter().any(Option::is_some) {
            return Some((
                model,
                Parts {
                    levels,
                    single,
                    speaker: model == 0x201a,
                },
            ));
        }
    }
    None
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
    paired: BTreeSet<u64>,
    apple: BTreeSet<u16>,
}

enum Match {
    Exact(u64, Parts),
    Model(u16, u64, i16, Parts),
}

impl Targets {
    fn decode(&self, args: &Args) -> Option<Match> {
        let address = args.BluetoothAddress().ok()?;
        let paired = self.paired.contains(&address);
        if !paired && self.apple.is_empty() {
            return None;
        }
        let adv = args.Advertisement().ok()?;
        if paired {
            for section in adv.GetSectionsByType(0x16).ok()? {
                if let Some(parts) = fast_pair(&bytes(section.Data().ok()?)?) {
                    return Some(Match::Exact(address, parts));
                }
            }
        }
        // Apple rotates addresses. Only consider paired hardware models.
        let rssi = args.RawSignalStrengthInDBm().ok()?;
        if !self.apple.is_empty() && (-90..=0).contains(&rssi) {
            for section in adv.GetManufacturerDataByCompanyId(0x004c).ok()? {
                if let Some((model, parts)) = apple(&bytes(section.Data().ok()?)?)
                    && self.apple.contains(&model)
                {
                    return Some(Match::Model(model, address, rssi, parts));
                }
            }
        }
        None
    }
}

#[derive(Default)]
struct AdvertCache {
    exact: BTreeMap<u64, (Instant, Parts)>,
    apple: BTreeMap<(u16, u64), (Instant, i16, Parts)>,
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
                if let Some((last, signal, previous)) = self.apple.get(&(model, addr))
                    && !parts.single
                    && at.saturating_duration_since(*last) <= Duration::from_secs(15)
                    && rssi.abs_diff(*signal) <= 15
                {
                    for (slot, prior) in parts.levels.iter_mut().zip(previous.levels) {
                        *slot = slot.or(prior)
                    }
                }
                self.apple.insert((model, addr), (at, rssi, parts));
            }
        }
    }
    fn best(&self, model: u16, connected: bool, now: Instant) -> Option<Parts> {
        let age = Duration::from_secs(if connected { 300 } else { 90 });
        let threshold = if connected { -90 } else { -80 };
        self.apple
            .iter()
            .filter(|((pid, _), (at, rssi, _))| {
                *pid == model && *rssi >= threshold && now.saturating_duration_since(*at) <= age
            })
            .max_by_key(|(_, (at, rssi, _))| {
                let recent = now.saturating_duration_since(*at) < Duration::from_secs(10);
                (recent, if recent { *rssi } else { 0 }, *at)
            })
            .map(|(_, (_, _, parts))| *parts)
    }
}
pub(super) fn read(groups: &mut BTreeMap<String, Group>, stop: Instant) {
    static CACHE: LazyLock<Mutex<AdvertCache>> = LazyLock::new(Default::default);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let mut targets = Targets::default();
    let mut ambiguous = BTreeSet::new();
    for group in groups
        .values()
        .filter(|g| g.audio_target() || g.paired_apple())
    {
        if group.audio_target() {
            targets.paired.extend(&group.addresses);
        }
        if let Some(model) = group.apple_model
            && !targets.apple.insert(model)
        {
            ambiguous.insert(model);
        }
    }
    targets.apple.retain(|model| !ambiguous.contains(model));
    cache.exact.retain(|addr, (at, _)| {
        targets.paired.contains(addr) && at.elapsed() < Duration::from_secs(300)
    });
    cache.apple.retain(|(model, _), (at, _, _)| {
        targets.apple.contains(model) && at.elapsed() < Duration::from_secs(300)
    });
    if targets.paired.is_empty() && targets.apple.is_empty() {
        return;
    }
    listen(targets, stop, &mut cache);
    for group in groups
        .values_mut()
        .filter(|g| g.audio_target() || g.paired_apple())
    {
        group.parts = group
            .addresses
            .iter()
            .find_map(|addr| cache.exact.get(addr).map(|(_, p)| *p))
            .or_else(|| cache.best(group.apple_model?, group.audio_target(), Instant::now()));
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
