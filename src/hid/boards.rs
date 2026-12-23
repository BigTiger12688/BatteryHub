//! USB keyboard protocols sharing an unnumbered raw HID transport. Each
//! receiver selects exactly one protocol, except the shared VIA/PMO ID.
#[cfg(test)]
use super::Reading;
use super::{DeviceInfo, HidApi, opaque};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

fn sonix_interface(vid: u16, pid: u16) -> Option<i32> {
    if let super::models::Driver::Sonix { interface } = super::models::lookup(vid, pid)?.driver {
        Some(interface)
    } else {
        None
    }
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    sonix_interface(vid, pid).is_some() || super::flow::adapter(vid, pid, "Board")
}

#[cfg(test)]
fn sum(r: &[u8]) -> u8 {
    r.iter().copied().fold(0, u8::wrapping_add)
}
#[cfg(test)]
fn sonix_reply(r: &[u8], flow: bool) -> Option<Reading> {
    super::engine::report((0, 0), if flow { "Flow" } else { "Sonix" }).decode(r)
}

pub(super) fn sync(api: &HidApi) {
    let present = |key: &String| {
        api.device_list()
            .any(|i| !super::blocked(i) && opaque(i.path().to_bytes()) == *key)
    };
    super::endpoints::sync(present);
    super::flow::sessions::sync(present);
}
pub(super) fn due(info: &DeviceInfo, seconds: u64) -> bool {
    due_key(opaque(info.path().to_bytes()), seconds)
}
pub(super) fn due_key(key: String, seconds: u64) -> bool {
    static NEXT: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
    let Ok(mut next) = NEXT.lock() else {
        return false;
    };
    let now = Instant::now();
    next.retain(|_, t| *t > now);
    if next.contains_key(&key) {
        return false;
    }
    next.insert(key, now + Duration::from_secs(seconds));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flow2_needs_custom_signature() {
        assert_eq!(sonix_interface(0x388D, 2), Some(2));
        let mut r = [0; 32];
        r[..4].copy_from_slice(&[32, 1, 0, 64]);
        assert!(sonix_reply(&r, true).is_none());
        assert_eq!(sonix_reply(&r, false), Reading::new(64, false));
        r[4..9].copy_from_slice(&[1, b'L', b'F', b'2', 1]);
        r[31] = sum(&r[..31]);
        assert_eq!(sonix_reply(&r, true), Reading::new(64, false));
    }
}
