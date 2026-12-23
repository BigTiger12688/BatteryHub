//! Receiver-specific battery requests derived from the upstream SteelSeries and
//! Razer drivers. Validating the HID interface is as important as the product ID.

mod razer;
mod rog;

use crate::Device;
pub(super) fn poll_receivers(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    super::flow::bus::poll(api, tx);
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
pub(super) fn scheduled(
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

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    if vid == 0x1532 {
        return razer::matched(pid);
    }
    if vid == 0x0b05 {
        return rog::matched(pid);
    }
    super::flow::adapter(vid, pid, "Vendor")
        || ((1..=65534).contains(&pid)
            && super::engine::snapshot()
                .configs
                .get(&format!("{vid:04X}:*"))
                .is_some_and(|cfg| cfg.flows.iter().any(|v| v.address_matches(pid))))
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let vid = info.vendor_id();
    if vid == 0x0b05 {
        return rog::poll(api, info, usage);
    }
    None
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
