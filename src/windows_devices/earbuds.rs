//! Passive advertisements for already-connected audio devices. A short-lived
//! listener avoids continuously receiving nearby devices' advertisements.
//! Layouts follow upstream fastpair.cpp and airpods_protocol.h.
use super::bluetooth::Group;
use crate::Device;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc,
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Level {
    percent: u8,
    charging: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Parts {
    single: bool,
    speaker: bool,
    levels: [Option<Level>; 3],
}

impl Parts {
    pub fn apply(self, device: &mut Device) {
        let [left, right, case] = self.levels;
        // Prefer the lower discharging bud. A bud in the case must not mask it.
        if let Some(level) = [left, right]
            .into_iter()
            .flatten()
            .min_by_key(|x| (x.charging, x.percent))
            .or(case)
        {
            device.percent = i32::from(level.percent);
            device.charging = level.charging;
        }
        device.kind = if self.speaker { "speaker" } else { "headset" }.into();
        if !self.single {
            device.detail = ["L", "R", "case"]
                .into_iter()
                .zip(self.levels)
                .filter_map(|(label, level)| {
                    let level = level?;
                    Some(format!(
                        "{label} {}%{}",
                        level.percent,
                        if level.charging { " ⚡" } else { "" }
                    ))
                })
                .collect::<Vec<_>>()
                .join(", ");
        }
    }
}

fn fast_pair(bytes: &[u8]) -> Option<Parts> {
    // AD 0x16, UUID FE2C little-endian, followed by version 0 and length/type fields.
    let mut rest = bytes.strip_prefix(&[0x2c, 0xfe, 0x00])?;
    while let Some((&header, tail)) = rest.split_first() {
        let (field, next) = tail.split_at_checked(usize::from(header >> 4))?;
        rest = next;
        if matches!(header & 0x0f, 3 | 4) {
            let mut parts = Parts::default();
            for (slot, byte) in parts.levels.iter_mut().zip(field) {
                let percent = byte & 127;
                if percent <= 100 {
                    *slot = Some(Level {
                        percent,
                        charging: byte & 128 != 0,
                    });
                }
            }
            return parts.levels.iter().any(Option::is_some).then_some(parts);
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
            let value = if body[4] & 15 == 0 && other.is_some() {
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

fn bytes(buf: IBuffer) -> Option<Vec<u8>> {
    let size = buf.Length().ok()?;
    if size == 0 || size > 255 {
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
    Model(u16, u64, Parts),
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
        // Apple rotates addresses. Accept only close, unambiguous matches
        // to a model that Windows reports as connected right now.
        if !self.apple.is_empty() && (-80..=0).contains(&args.RawSignalStrengthInDBm().ok()?) {
            for section in adv.GetManufacturerDataByCompanyId(0x004c).ok()? {
                if let Some((model, parts)) = apple(&bytes(section.Data().ok()?)?)
                    && self.apple.contains(&model)
                {
                    return Some(Match::Model(model, address, parts));
                }
            }
        }
        None
    }
}

pub(super) fn read(groups: &mut BTreeMap<String, Group>) {
    let mut targets = Targets::default();
    let mut ambiguous = BTreeSet::new();
    for group in groups.values().filter(|g| g.audio_target()) {
        targets.paired.extend(&group.addresses);
        if let Some(model) = group.apple_model
            && !targets.apple.insert(model)
        {
            ambiguous.insert(model);
        }
    }
    targets.apple.retain(|model| !ambiguous.contains(model));
    if targets.paired.is_empty() && targets.apple.is_empty() {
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
    let mut exact = BTreeMap::new();
    let mut models = BTreeMap::new();
    if watcher.Start().is_ok() {
        let deadline = Instant::now() + Duration::from_millis(2300);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(Match::Exact(addr, parts)) => {
                    exact.insert(addr, parts);
                }
                Ok(Match::Model(pid, addr, parts)) => {
                    if let Some((old, _)) = models.insert(pid, (addr, parts))
                        && old != addr
                    {
                        ambiguous.insert(pid);
                    }
                }
                Err(_) => break,
            }
        }
        let _ = watcher.Stop();
    }
    let _ = watcher.RemoveReceived(token);
    for group in groups.values_mut().filter(|g| g.audio_target()) {
        group.parts = group
            .addresses
            .iter()
            .find_map(|addr| exact.get(addr))
            .copied()
            .or_else(|| {
                let model = group.apple_model.filter(|m| !ambiguous.contains(m))?;
                Some(models.get(&model)?.1)
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
