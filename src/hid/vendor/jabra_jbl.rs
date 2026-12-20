//! Jabra GNP (Link and USB) and JBL Quantum wired/wireless headsets.
//! Query and reply layouts are based on upstream jabra.cpp and jbl.cpp.
use super::super::{CABLE, Reading, lengths, product, query, read_until};
use crate::Device;
use hidapi::{DeviceInfo, HidApi, HidDevice};
use std::sync::atomic::{AtomicU8, Ordering};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

// Upstream excludes these DECT base stations because their address 08
// identifies the base, not a battery-powered headset.
fn dect(pid: u16) -> bool {
    matches!(pid,0x1000|0x1016..=0x1018|0x1021..=0x1023|0x1037..=0x1039|0x1041..=0x1043|
        0x1110|0x1112|0x1113|0x1118|0x111a|0x111b|0x111d..=0x1124|0x1126|0x1131..=0x1136|
        0x1140..=0x1142|0x1146..=0x1148|0x114a..=0x1151|0xa700..=0xa706|0xae60|0xae62|0xae63)
}

#[derive(Default)]
struct Peer {
    address: Option<u8>,
    name: Option<String>,
    skip: Option<Instant>,
    absent: bool,
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    match vid {
        0x0b0e => !matches!(pid, 0 | 0xffff) && !dect(pid),
        0x0ecb => jbl_model(pid).is_some(),
        _ => false,
    }
}

fn jbl_model(pid: u16) -> Option<(u16, &'static str, i32)> {
    // The first field is the receiver PID, also used for the USB cable.
    // A nonnegative interface number selects the older HIDv1 protocol.
    Some(match pid {
        0x2125 | 0x2126 => (0x2125, "650", -1),
        0x213b | 0x213d => (0x213b, "650X", -1),
        0x2127 | 0x2128 => (0x2127, "950", -1),
        0x213e | 0x2140 => (0x213e, "950X", -1),
        0x218d | 0x218e => (0x218d, "520", -1),
        0x21a7 | 0x21a9 => (0x21a7, "520X", -1),
        0x219a | 0x219b => (0x219a, "850", -1),
        0x206b => (pid, "350", 3),
        0x205c => (pid, "610", 5),
        0x2115 => (pid, "360", 5),
        0x2069 => (pid, "810", 5),
        0x2088 => (pid, "910", 5),
        0x203e => (pid, "800", 5),
        0x203c => (pid, "600", 5),
        _ => return None,
    })
}

fn quantum_reply(r: &[u8]) -> Option<Reading> {
    if r.len() < 16
        || !r.starts_with(&[0x86, 0, 0xdd, 1, 0, 1])
        || r[10] & 128 != 0
        || r[11..13] != [0x0d, 0]
        || r[13..15] == [0, 0]
    {
        return None;
    }
    Reading::new(r[15] & 127, r[15] & 128 != 0)
}

fn jbl(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    let (id, name, iface) = jbl_model(pid)?;
    let (input, _, feature) = lengths(info)?;
    let reading = if iface < 0 {
        if usage.0 != 0xff12 || feature < 11 || input < 16 {
            return None;
        }
        let d = info.open_device(api).ok()?;
        d.send_feature_report(&[0x88, 0, 0xdd, 1, 0, 1, 0, 2, 0, 0x0d, 0])
            .ok()?;
        read_until(&d, 800, quantum_reply)?
    } else {
        if info.interface_number() != iface
            || feature < 2
            || (matches!(pid, 0x206b | 0x2115) && usage != (1, 0))
        {
            return None;
        }
        let d = info.open_device(api).ok()?;
        let get = |id| {
            for size in [2, feature] {
                let mut r = vec![0; usize::from(size)];
                r[0] = id;
                if d.get_feature_report(&mut r).is_ok_and(|n| n >= 2) && r[0] == id {
                    return Some(r[1]);
                }
            }
            None
        };
        if get(0x68)? != 1 {
            return None;
        }
        Reading::new(get(0x49)?, false)?
    };
    let mut device = reading.device(
        format!("jbl:{id:04x}"),
        &format!("JBL Quantum {name}"),
        "headset",
        id != pid,
    );
    device.grace_sec = 0;
    Some(device)
}

#[derive(Debug, PartialEq)]
enum Reply {
    Value(Vec<u8>),
    Nak(u8),
}

fn gnp_reply(r: &[u8], dst: u8, seq: u8, class: u8, op: u8) -> Option<Reply> {
    if r.len() < 7 || !r.starts_with(&[5, 0, dst, seq]) || r[4] & 0xc0 != 0xc0 {
        return None;
    }
    if r[5] == 0xfe {
        return Some(Reply::Nak(r[6]));
    }
    if r[5..7] != [class, op] {
        return None;
    }
    let end = usize::from(r[4] & 0x3f) + 1;
    Some(Reply::Value(r.get(7..end)?.to_vec()))
}

fn gnp(d: &HidDevice, dst: u8, class: u8, op: u8) -> Option<Reply> {
    static SEQ: AtomicU8 = AtomicU8::new(0x20);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    query(d, &[5, dst, 0, seq, 0x46, class, op], 700, |r| {
        gnp_reply(r, dst, seq, class, op)
    })
}

fn headset_name(d: &HidDevice, dst: u8) -> Option<String> {
    let Reply::Value(p) = gnp(d, dst, 2, 0)? else {
        return None;
    };
    let (&len, data) = p.split_first()?;
    let name = std::str::from_utf8(data.get(..usize::from(len))?)
        .ok()?
        .trim();
    (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

fn jabra(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    if !matches!(usage, (0xff00, 1 | 5)) {
        return None;
    }
    let (input, output, _) = lengths(info)?;
    if input < 64 || output < 64 {
        return None;
    }
    // Do not issue a second status query to devices exposing both collections.
    if usage.1 == 1
        && api.device_list().any(|i| {
            !super::super::blocked(i)
                && i.vendor_id() == 0x0b0e
                && i.product_id() == pid
                && i.usage_page() == 0xff00
                && i.usage() == 5
                && lengths(i).is_some_and(|(input, output, _)| input >= 64 && output >= 64)
        })
    {
        return None;
    }
    static PEERS: Mutex<BTreeMap<u16, Peer>> = Mutex::new(BTreeMap::new());
    let mut peers = PEERS.lock().ok()?;
    let peer = peers.entry(pid).or_default();
    if peer.absent || peer.skip.is_some_and(|t| t > Instant::now()) {
        return None;
    }
    let d = info.open_device(api).ok()?;
    let product = product(info, "Jabra headset");
    let link = peer
        .address
        .map_or_else(|| product.contains("Link") || pid == 0x2e51, |a| a == 4);
    let mut all_nak = true;
    for dst in if link { [4, 8] } else { [8, 4] } {
        if peer.address.is_some_and(|a| a != dst) {
            continue;
        }
        let mut device = Device {
            key: format!("jabra:{pid:04x}"),
            kind: "headset".into(),
            name: product.clone(),
            via: if dst == 4 { "Jabra Link dongle" } else { CABLE }.into(),
            ..Device::default()
        };
        match gnp(&d, dst, 0x12, 2) {
            Some(Reply::Nak(code)) if dst == 4 && (link || code == 0xf3) => {
                device.connected = false;
                if let Some(name) = peer.name.take() {
                    device.name = name;
                }
            }
            Some(Reply::Value(v)) if v.len() >= 2 => {
                if v[1] <= 100 {
                    device.percent = v[1].into();
                }
                device.charging = v[0] & 1 != 0;
                device.name = peer
                    .name
                    .get_or_insert_with(|| headset_name(&d, dst).unwrap_or_else(|| product.clone()))
                    .clone();
            }
            Some(Reply::Nak(_)) => continue,
            _ => {
                all_nak = false;
                continue;
            }
        }
        peer.address = Some(dst);
        return Some(device);
    }
    if !link && peer.address.is_none() {
        peer.absent = all_nak;
        peer.skip = Some(Instant::now() + Duration::from_secs(300));
    }
    peer.address = None;
    None
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    if !matched(info.vendor_id(), info.product_id()) {
        return None;
    }
    if info.vendor_id() == 0x0b0e {
        jabra(api, info, usage)
    } else {
        jbl(api, info, usage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gnp_checks_status_sequence_and_length() {
        let mut packet = [5, 0, 4, 0x20, 0xc8, 0x12, 2, 1, 95];
        assert_eq!(
            gnp_reply(&packet, 4, 0x20, 0x12, 2),
            Some(Reply::Value(vec![1, 95]))
        );
        assert!(gnp_reply(&packet, 4, 0x21, 0x12, 2).is_none());
        assert!(gnp_reply(&packet[..8], 4, 0x20, 0x12, 2).is_none());
        packet[5] = 0xfe;
        packet[6] = 0xf3;
        assert_eq!(gnp_reply(&packet, 4, 0x20, 0x12, 2), Some(Reply::Nak(0xf3)));
        assert!(!matched(0x0b0e, 0x111d));
    }

    #[test]
    fn jbl_matches_feature_and_rejects_error_status() {
        let mut r = [0x86, 0, 0xdd, 1, 0, 1, 0, 0, 0, 0, 0, 13, 0, 1, 0, 128 | 56];
        assert_eq!(quantum_reply(&r), Reading::new(56, true));
        r[10] = 128;
        assert!(quantum_reply(&r).is_none());
        assert_eq!(jbl_model(0x218d), jbl_model(0x218e));
        assert!(!matched(0x0ecb, 0xffff));
    }
}
