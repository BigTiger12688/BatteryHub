//! Separate command dialects on the FF1C:0092 collection. A matching
//! receiver ID alone is insufficient for the shared Evision models.

use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, opaque, product, query};
use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicU16, Ordering},
    },
    time::{Duration, Instant},
};

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x046A, 0x00EA | 0x00E3 | 0x01B7 | 0x01B2)
            | (0x320F, 0x5088 | 0x5055 | 0x226F)
            | (0x373B, 0x1012 | 0x305F)
            | (0x056D, 0xC077)
            | (0x3738, 0x00BB)
    )
}

fn cherry(r: &[u8]) -> Option<Reading> {
    match r {
        [4, _, _, 0x1A, _, _, _, _, pct, power, ..] => Reading::new(*pct, *power != 0),
        _ => None,
    }
}

pub(super) fn requires_product_name(vid: u16, pid: u16) -> bool {
    matches!((vid, pid), (0x320F | 0x373B, _)) && matched(vid, pid) && pid != 0x226F
}

fn evision_model(pid: u16, name: &str) -> Option<(&'static str, u8)> {
    match pid {
        0x226F => return Some(("Redragon wireless mouse", 2)),
        0x1012 if name.eq_ignore_ascii_case("ATK Z87 Dongle") => return Some(("ATK Z87", 0)),
        0x305F if name.eq_ignore_ascii_case("ATK V100 2.4G Dongle") => {
            return Some(("ATK V100", 0));
        }
        0x5055 | 0x5088 => (),
        _ => return None,
    }
    const MODELS: &[(&str, u8)] = &[
        ("ATK V75X", 0),
        ("VGN S99", 6),
        ("VGN V98pro V2", 6),
        ("VGN V98 PRO", 6),
        ("VGN V98pro", 6),
        ("VGN N75 PRO", 6),
        ("VGN VXE75 V2", 6),
        ("VGN VXE75", 6),
        ("VXE V87", 6),
        ("VXE V87 RGB", 6),
        ("Wireless Gaming Keyboard", 0),
        ("Rainy 75", 0),
    ];
    let name = name.to_ascii_lowercase();
    let short = name.strip_suffix(" 2.4g dongle").unwrap_or(&name);
    MODELS
        .iter()
        .copied()
        .find(|(n, _)| short.eq_ignore_ascii_case(n))
}

fn evision_decode(r: &[u8], seq: [u8; 2]) -> Option<Reading> {
    match r {
        [4, a, b, 0x1A, 0..=254, 0, 0, _, pct, state @ 0..=2, ..] if [*a, *b] == seq => {
            Reading::new(*pct, *state != 0)
        }
        _ => None,
    }
}

type Cached = (Instant, Option<Reading>);
static LAST: Mutex<BTreeMap<String, Cached>> = Mutex::new(BTreeMap::new());
pub(super) fn sync_receivers(api: &HidApi) {
    if let Ok(mut last) = LAST.lock()
        && !last.is_empty()
    {
        let present: std::collections::BTreeSet<_> = api
            .device_list()
            .filter(|c| !super::blocked(c))
            .map(|c| opaque(c.path().to_bytes()))
            .collect();
        last.retain(|path, _| present.contains(path));
    }
}

pub(super) fn evision(d: &HidDevice, info: &DeviceInfo, sub: u8) -> Option<Reading> {
    static SEQUENCE: AtomicU16 = AtomicU16::new(1);
    // Frequent requests can keep these keyboards awake. Cache success for
    // ten minutes and back off for 30 seconds after an unanswered request.
    let key = matches!(
        (info.vendor_id(), info.product_id()),
        (0x320F, 0x5088) | (0x373B, 0x1012 | 0x305F)
    )
    .then(|| opaque(info.path().to_bytes()));
    if let Some(key) = &key
        && let Some((time, value)) = LAST.lock().ok()?.get(key)
        && time.elapsed() < Duration::from_secs(if value.is_some() { 600 } else { 30 })
    {
        return *value;
    }
    let seq = SEQUENCE
        .fetch_add(1, Ordering::Relaxed)
        .max(1)
        .to_le_bytes();
    let req = [4, seq[0], seq[1], 0x1A, sub];
    let reading = query(d, &req, if sub == 6 { 2500 } else { 1000 }, |r| {
        evision_decode(r, seq)
    });
    if let Some(key) = key {
        LAST.lock().ok()?.insert(key, (Instant::now(), reading));
    }
    reading
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let vid = info.vendor_id();
    let pid = info.product_id();
    let (i, o, f) = lengths(info)?;
    let open = || info.open_device(api).ok();
    match (vid, usage) {
        (0x3738, (0xFF1C, 0x92)) if (i, o) == (64, 64) => Some(evision(&open()?, info, 0)?.device(
            "endorfy:00BB".into(),
            "ENDORFY Celeris 1800",
            "keyboard",
            false,
        )),
        (0x046A, (0xFF1C, 0x92)) if i == 64 && o == 64 => {
            let (key, name) = if matches!(pid, 0x00EA | 0x00E3) {
                ("cherry:mx30s", "CHERRY MX 3.0S Wireless")
            } else {
                ("cherry:mxlp21", "CHERRY MX-LP 2.1 Compact Wireless")
            };
            let command = [4, 0x72, 0, 0x1A, 3, 0, 0, 0x55];
            let d = open()?;
            let r =
                query(&d, &command, 400, cherry).or_else(|| query(&d, &command, 400, cherry))?;
            Some(r.device(key.into(), name, "keyboard", matches!(pid, 0x00E3 | 0x01B2)))
        }
        (0x320F | 0x373B, (0xFF1C, 0x92)) if i >= 32 && o >= 32 => {
            let raw = product(info, "");
            let (name, sub) = evision_model(pid, &raw)?;
            if vid == 0x373B && (i, o) != (64, 64) {
                return None;
            }
            let r = evision(&open()?, info, sub);
            let kind = if pid == 0x226F { "mouse" } else { "keyboard" };
            let canonical = if pid == 0x5055 { 0x5088 } else { pid };
            let key = format!("evision:{canonical:04X}");
            let wired = pid == 0x5055;
            if let Some(r) = r {
                return Some(r.device(key, name, kind, wired));
            }
            (kind == "keyboard").then(|| Device {
                key,
                name: name.into(),
                kind: kind.into(),
                asleep: true,
                grace_sec: 1800,
                via: if wired { super::CABLE } else { super::WIRELESS }.into(),
                ..Device::default()
            })
        }
        (0x056D, (0xFF00, 1)) if info.interface_number() == 1 && i == 64 && o == 64 && f == 0 => {
            let r = query(&open()?, &[0x0A, 5], 500, |r| {
                if r.len() < 16 || !r.starts_with(&[0x0A, 5]) || r[14] == 0 {
                    return None;
                }
                Some(Reading::new(r[14], false)?.voltage(u16::from(r[15]) * 100))
            })?;
            let mut device = r.device(
                "ichip:C077".into(),
                "I-CHIP wireless keyboard",
                "keyboard",
                false,
            );
            device.detail = "Receiver-cached level".into();
            Some(device)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cherry_ack_and_level() {
        assert!(cherry(&[4, 0, 0, 0xAA, 0, 0, 0, 0, 0, 0]).is_none());
        assert_eq!(
            cherry(&[4, 0, 0, 0x1A, 0, 0, 0, 0, 33, 1]),
            Reading::new(33, true)
        );
    }
    #[test]
    fn evision_requires_model_and_sequence() {
        assert_eq!(
            evision_model(0x5088, "VGN S99 2.4G Dongle"),
            Some(("VGN S99", 6))
        );
        assert!(evision_model(0x5088, "Unknown Keyboard").is_none());
        assert!(evision_model(0x305F, "VGN S99 2.4G Dongle").is_none());
        let mut r = [4, 2, 0, 0x1A, 2, 0, 0, 0, 97, 0];
        assert!(evision_decode(&r, [1, 0]).is_none());
        assert_eq!(evision_decode(&r, [2, 0]), Reading::new(97, false));
        r[4] = 255;
        assert!(evision_decode(&r, [2, 0]).is_none());
    }
}
