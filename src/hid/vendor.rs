//! Receiver-specific battery requests derived from the upstream SteelSeries and
//! Razer drivers. Validating the HID interface is as important as the product ID.
mod corsair;
mod hyperx;
mod jabra_jbl;
mod pa;
mod peripherals;
mod razer;
mod rog;
use super::lengths;
use crate::Device;
pub(super) fn poll_receivers(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    corsair::poll_receivers(api, tx);
    razer::receivers(api, tx);
}
use hidapi::{DeviceInfo, HidApi};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

// Both Stinger 2 and Barracuda X bridges stop responding when queried too
// frequently. One per-path schedule survives manual refreshes.
struct Gate {
    next: Instant,
    failures: u8,
    last: Option<Device>,
}
fn retry_seconds(previous: u8) -> u64 {
    (120u64 << previous.min(4)).min(1800)
}
fn scheduled(
    info: &DeviceInfo,
    minimum: u64,
    read: impl FnOnce() -> Option<Device>,
) -> Option<Device> {
    static GATES: Mutex<BTreeMap<String, Gate>> = Mutex::new(BTreeMap::new());
    let key = super::opaque(info.path().to_bytes());
    let now = Instant::now();
    let mut gates = GATES.lock().ok()?;
    let g = gates.entry(key).or_insert_with(|| Gate {
        next: if minimum == 60 {
            now + Duration::from_secs(15)
        } else {
            now
        },
        failures: 0,
        last: None,
    });
    if now >= g.next {
        if let Some(d) = read() {
            g.next = now + Duration::from_secs(minimum);
            g.failures = 0;
            g.last = Some(d.clone());
            return Some(d);
        }
        g.next = now + Duration::from_secs(retry_seconds(g.failures).max(minimum));
        g.failures = g.failures.saturating_add(1);
    }
    let mut last = g.last.clone()?;
    if g.failures > 0 && last.connected {
        last.asleep = true;
        last.percent = -1;
    }
    Some(last)
}

// Some Nova Elite base stations split the solicited 01 B0 reply into
// asynchronous level (07 B7) and power (07 B5) events on sibling collections.
fn decode_combined(r: &[u8]) -> Option<Device> {
    let pct = *r.get(6)?;
    let state = *r.get(14)?;
    if state != 1 && pct > 100 {
        return None;
    }
    Some(Device {
        key: "steelseries:2244".into(),
        name: "SteelSeries Arctis Nova Elite".into(),
        kind: "headset".into(),
        via: "Base station".into(),
        connected: state != 1,
        percent: if state == 1 { -1 } else { pct.into() },
        charging: state != 1 && (state == 2 || *r.get(15)? == 2),
        ..Device::default()
    })
}
fn elite(api: &HidApi) -> Option<Device> {
    let mut channels: Vec<_> = api
        .device_list()
        .filter(|i| {
            i.vendor_id() == 0x1038
                && i.product_id() == 0x2244
                && i.interface_number() == 3
                && !super::blocked(i)
        })
        .filter_map(|i| {
            let (in_len, out_len, _) = lengths(i)?;
            if in_len == 0 && out_len == 0 {
                return None;
            }
            Some((i.usage_page(), in_len, out_len, i.open_device(api).ok()?))
        })
        .collect();
    channels.sort_by_key(|(page, ..)| *page != 0xffc0);
    channels
        .iter()
        .find(|(page, _, out, d)| *page >= 0xff00 && *out >= 2 && d.write(&[1, 0xb0]).is_ok())?;
    let mut combined = [0u8; 16];
    combined[..2].copy_from_slice(&[1, 0xb0]);
    combined[6] = 255;
    let mut power = false;
    let end = Instant::now() + Duration::from_secs(1);
    let mut b = [0; 1024];
    channels.retain(|(_, n, ..)| *n >= 5);
    if channels.is_empty() {
        return None;
    }
    while Instant::now() < end {
        for (_, _, _, d) in &channels {
            let Ok(n) = d.read_timeout(&mut b, 30) else {
                continue;
            };
            match &b[..n] {
                [1, 0xb0, ..] if n >= 16 => return decode_combined(&b[..n]),
                [7, 0xb7, level @ 0..=100, _, charge, ..] => {
                    combined[6] = *level;
                    combined[15] = *charge;
                }
                [7, 0xb5, _, _, p, ..] => {
                    combined[14] = *p;
                    power = true;
                }
                _ => continue,
            }
            if power && (combined[6] <= 100 || combined[14] == 1) {
                return decode_combined(&combined);
            }
        }
    }
    decode_combined(&combined)
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    match vid {
        0x1b1c => corsair::matched(pid),
        0x03f0 | 0x0951 => hyperx::model(vid, pid).is_some(),
        0x1038 => super::flow::adapter(vid, pid, "Vendor"),
        0x1532 => razer::matched(pid),
        0x0b05 => rog::matched(pid),
        0x0b0e | 0x0ecb => jabra_jbl::matched(vid, pid),
        _ => peripherals::matched(vid, pid),
    }
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    if peripherals::matched(vid, pid) {
        return peripherals::poll(api, info, usage);
    }
    if vid == 0x0b05 {
        return rog::poll(api, info, usage);
    }
    if matches!(vid, 0x0b0e | 0x0ecb) {
        return jabra_jbl::poll(api, info, usage);
    }
    if matches!(vid, 0x03f0 | 0x0951) {
        return hyperx::poll(api, info, usage);
    }
    if vid == 0x1532 {
        return razer::poll(api, info, usage);
    }
    if (vid, pid) != (0x1038, 0x2244) {
        return None;
    }
    {
        let first = api.device_list().find(|d| {
            d.vendor_id() == vid
                && d.product_id() == pid
                && d.interface_number() == 3
                && !super::blocked(d)
        })?;
        if first.path() == info.path() {
            elite(api)
        } else {
            None
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backoff_is_bounded() {
        assert_eq!(
            [0, 1, 2, 3, 4, 255].map(retry_seconds),
            [120, 240, 480, 960, 1800, 1800]
        );
    }
}
