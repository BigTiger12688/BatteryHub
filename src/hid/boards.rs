//! USB keyboard protocols sharing an unnumbered raw HID transport. Each
//! receiver selects exactly one protocol, except the shared VIA/PMO ID.
use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, opaque, product, query};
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

static STOCK: Mutex<BTreeMap<String, ()>> = Mutex::new(BTreeMap::new());

pub(super) fn sync(api: &HidApi) {
    let present = |key: &String| {
        api.device_list()
            .any(|i| !super::blocked(i) && opaque(i.path().to_bytes()) == *key)
    };
    if let Ok(mut m) = STOCK.lock() {
        m.retain(|k, _| present(k));
    }
    super::flow::sessions::sync(present);
}

fn sonix(d: &HidDevice, info: &DeviceInfo) -> Option<Option<Reading>> {
    let vid = info.vendor_id();
    let flow = (vid, info.product_id()) == (0x388D, 2);
    let key = opaque(info.path().to_bytes());
    if flow && STOCK.lock().ok()?.contains_key(&key) {
        return None;
    }
    let pair = (vid, info.product_id());
    let wire = super::engine::report(pair, if flow { "Flow" } else { "Sonix" });
    let ask = || {
        query(
            d,
            &wire.request,
            super::engine::timeout(pair, if flow { 2000 } else { 500 }),
            |r| (r.len() >= 4 && r.starts_with(&[0x20, 1, 0])).then(|| r.to_vec()),
        )
    };
    let r = ask().or_else(ask)?;
    if flow {
        if r.len() != 32 || r[5..9] != [b'L', b'F', b'2', 1] {
            STOCK.lock().ok()?.insert(key, ());
            return None;
        }
        return wire.decode(&r).map(Some);
    }
    if r[3] != 0 || vid != 0x0C45 {
        return Some(wire.decode(&r));
    }
    let page = |addr: u8| {
        query(
            d,
            &[0, 0xAA, 16, 24, addr, 0, 0, u8::from(addr != 0)],
            500,
            |r| (r.len() >= 32 && r.starts_with(&[0x55, 16, 24, addr, 0])).then(|| r.to_vec()),
        )
    };
    let info = page(0)?;
    page(24)?;
    if info[24] > 3 || info[25] == 0 {
        return None;
    }
    Reading::new(info[25], info[26] != 0).map(Some)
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

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let (i, o, _) = lengths(info)?;
    let iface = info.interface_number();
    let open = || info.open_device(api).ok();
    let name = product(info, "Wireless keyboard");
    let key = format!("keyboard:{vid:04X}:{pid:04X}");
    let cable = false;
    let level = match (vid, pid, usage, i, o) {
        (_, _, (0xFF60, 0x61), 33, 33)
            if sonix_interface(vid, pid).is_some_and(|n| n < 0 || n == iface) =>
        {
            if name.eq_ignore_ascii_case("F99 MAX Dongle") {
                return None;
            }
            if (vid, pid) == (0x388D, 2)
                && !api.device_list().any(|s| {
                    (
                        s.vendor_id(),
                        s.product_id(),
                        s.interface_number(),
                        s.usage_page(),
                        s.usage(),
                    ) == (vid, pid, 0, 1, 0)
                        && !super::blocked(s)
                        && lengths(s) == Some((64, 64, 0))
                })
            {
                return None;
            }
            match sonix(&open()?, info)? {
                Some(r) => r,
                None => {
                    return Some(Device {
                        key,
                        name,
                        kind: "keyboard".into(),
                        via: super::WIRELESS.into(),
                        connected: false,
                        ..Device::default()
                    });
                }
            }
        }
        _ => return None,
    };
    Some(level.device(key, &name, "keyboard", cable))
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
