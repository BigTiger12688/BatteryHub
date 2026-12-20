//! Razer battery-only commands. Protocol and PID tables from upstream
//! razer.cpp / razer_headset.cpp and the OpenRazer drivers referenced there.
//! Never enable a receiver's remote/app mode or change its configuration.
use super::super::{CABLE, Reading, WIRELESS, lengths, product, query};
use crate::Device;
use hidapi::{DeviceInfo, HidApi, HidDevice};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU8, Ordering},
    },
    thread::sleep,
    time::{Duration, Instant},
};

// Mouse entries from OpenRazer via upstream. The exact feature length is a
// second guard. Wired models without a battery can reject the GET command.
const MICE: &[u16] = &[
    0x0013, 0x0015, 0x0016, 0x001f, 0x0020, 0x0024, 0x0025, 0x0029, 0x002e, 0x002f, 0x0032, 0x0034,
    0x0036, 0x0037, 0x0038, 0x0039, 0x003e, 0x003f, 0x0040, 0x0041, 0x0042, 0x0043, 0x0044, 0x0045,
    0x0046, 0x0048, 0x004c, 0x004f, 0x0050, 0x0053, 0x0054, 0x0059, 0x005a, 0x005b, 0x005c, 0x005e,
    0x005f, 0x0060, 0x0062, 0x0064, 0x0065, 0x0067, 0x006a, 0x006b, 0x006c, 0x006e, 0x006f, 0x0070,
    0x0071, 0x0072, 0x0073, 0x0077, 0x0078, 0x007a, 0x007b, 0x007c, 0x007d, 0x0080, 0x0083, 0x0084,
    0x0085, 0x0086, 0x0088, 0x008a, 0x008c, 0x008d, 0x008f, 0x0090, 0x0091, 0x0094, 0x0095, 0x0096,
    0x0098, 0x0099, 0x009a, 0x009c, 0x009e, 0x009f, 0x00a1, 0x00a3, 0x00a5, 0x00a6, 0x00a7, 0x00a8,
    0x00aa, 0x00ab, 0x00af, 0x00b0, 0x00b2, 0x00b3, 0x00b4, 0x00b6, 0x00b7, 0x00b8, 0x00b9, 0x00be,
    0x00bf, 0x00c0, 0x00c1, 0x00c2, 0x00c3, 0x00c4, 0x00c5, 0x00c7, 0x00c8, 0x00cb, 0x00cc, 0x00cd,
    0x00d0, 0x00d1, 0x00d3, 0x00d4, 0x00d6, 0x00d7, 0x00da, 0x00db, 0x00de, 0x00df, 0x00e0, 0x00e5,
    0x00e6,
];

fn keyboard_tid(pid: u16) -> Option<u8> {
    match pid {
        0x025c | 0x0271 | 0x0290 | 0x0296 | 0x02ba | 0x02c9 | 0x02d2 | 0x02d5 => Some(0x9f),
        0x0258 | 0x0292 | 0x0298 | 0x02b9 | 0x02cd | 0x02d4 | 0x02d7 => Some(0x1f),
        0x025a => Some(0x3f),
        _ => None,
    }
}

fn headset(pid: u16) -> Option<&'static str> {
    match pid {
        0x051c => Some("Razer Nari"),
        0x0528 => Some("Razer BlackShark V2 Pro (2020)"),
        0x0536 => Some("Razer Barracuda X (2021)"),
        0x0565 => Some("Razer BlackShark V2 HyperSpeed"),
        0x0574 => Some("Razer Barracuda X Chroma"),
        0x057c | 0x057d => Some("Razer BlackShark V3 X"),
        _ => None,
    }
}

pub(super) fn matched(pid: u16) -> bool {
    MICE.contains(&pid) || keyboard_tid(pid).is_some() || headset(pid).is_some()
}

fn xor(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |acc, b| acc ^ b)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Reply {
    Value(u8),
    Busy,
    Offline,
    Unsupported,
}

// Mice/keyboards use a 90-byte payload behind report ID zero. V3 X uses
// report ID 7, a shorter payload and a different checksum range.
fn request<const N: usize>(tid: u8, command: u8) -> [u8; N] {
    let mut data = [0; N];
    data[0] = if N == 64 { 7 } else { 0 };
    data[2] = tid;
    data[6..9].copy_from_slice(&[2, 7, command]);
    data[N - 2] = xor(&data[3..N - 2]);
    data
}

fn response<const N: usize>(req: &[u8; N], reply: &[u8; N]) -> Option<Reply> {
    // Synapse shares this feature report. Never mistake a response to a
    // different command or another transaction for the requested level.
    if reply[0] != req[0] || req[2..9] != reply[2..9] {
        return None;
    }
    let end = if N == 64 { 61 } else { 89 };
    if reply[N - 2] != xor(&reply[3..end]) {
        return None;
    }
    Some(match reply[1] {
        1 => Reply::Busy,
        2 => Reply::Value(reply[10]),
        3 | 5 => Reply::Unsupported,
        4 => Reply::Offline,
        _ => return None,
    })
}

fn get<const N: usize>(d: &HidDevice, tid: u8, command: u8) -> Option<Reply> {
    let req = request::<N>(tid, command);
    let mut send = true;
    for _ in 0..4 {
        if send {
            d.send_feature_report(&req).ok()?;
        }
        sleep(Duration::from_millis(if N == 64 { 60 } else { 20 }));
        let mut reply = [0; N];
        reply[0] = req[0];
        send = true;
        if d.get_feature_report(&mut reply).ok()? < N {
            continue;
        }
        match response(&req, &reply) {
            Some(Reply::Busy) => send = false,
            Some(r) => return Some(r),
            None => {}
        }
    }
    None
}

fn peripheral(d: &HidDevice, info: &DeviceInfo) -> Option<Device> {
    let pid = info.product_id();
    let keyboard = keyboard_tid(pid);
    let tids: &[u8] = match &keyboard {
        Some(tid) => std::slice::from_ref(tid),
        None => &[0x1f, 0x3f, 0xff, 0x08, 0x9f],
    };
    for &tid in tids {
        let Some(Reply::Value(raw)) = get::<91>(d, tid, 0x80) else {
            continue;
        };
        let charging = get::<91>(d, tid, 0x84) == Some(Reply::Value(1));
        let percent = ((u16::from(raw) * 100 + 127) / 255) as u8;
        let name = product(info, "Razer device");
        let name = [
            " HyperSpeed Dongle",
            " Wireless Receiver",
            " Dongle",
            " Receiver",
            " (Wireless)",
            " (Wired)",
        ]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(&name);
        // The Viper V2 Pro changes PIDs on cable attach.
        let id = if pid == 0x00a5 { 0x00a6 } else { pid };
        return Some(Device {
            key: format!("razer:{id:04x}"),
            name: name.to_owned(),
            kind: if keyboard.is_some() {
                "keyboard"
            } else {
                "mouse"
            }
            .into(),
            via: if pid == 0x00a5 || keyboard.is_some_and(|t| t != 0x9f) {
                CABLE
            } else {
                "Razer receiver"
            }
            .into(),
            percent: percent.into(),
            charging,
            grace_sec: 120,
            ..Device::default()
        });
    }
    None
}

fn avnera(d: &HidDevice, pid: u16, name: &str) -> Option<Device> {
    let mut request = [0; 64];
    request[..9].copy_from_slice(&[0xff, 0x0a, 0, 0xfd, 4, 0x12, 0xf1, 2, 5]);
    d.send_feature_report(&request).ok()?;
    for i in 0..5 {
        sleep(Duration::from_millis(100));
        let mut r = [0; 64];
        r[0] = 0xff;
        if d.get_feature_report(&mut r).ok()? < 64 {
            continue;
        }
        let fresh = r.starts_with(&[0xff, 0x0f, 5, 0xfe, 0x12, 4, 0x1f, 8, 5]);
        let stale = r.starts_with(&[0xff, 1, 0, 0xfe, 0x12, 4, 0x1f, 8, 5]);
        if !fresh && !(i == 4 && stale) {
            continue;
        }
        let mv = if fresh {
            u16::from_be_bytes([r[12], r[13]])
        } else {
            0
        };
        let charging = mv != 0 && r[11] == 9;
        // Some receivers jump to 80% on cable insertion. Omit that value.
        let percent = if !charging && mv != 0 && r[14] <= 100 {
            r[14].into()
        } else {
            -1
        };
        return Some(Device {
            key: format!("razer:{pid:04x}"),
            name: name.to_owned(),
            kind: "headset".into(),
            via: WIRELESS.into(),
            percent,
            charging,
            connected: mv != 0,
            millivolts: mv.into(),
            ..Device::default()
        });
    }
    None
}

fn headset_response(r: &[u8], command: u8, seq: u8, chroma: bool) -> Option<u8> {
    if r.len() < 64
        || r[0] != 2
        || r[2] != seq
        || r[10] != command
        || r[12] == 0
        || r[62] != xor(&r[1..62])
    {
        return None;
    }
    if chroma && (r[1] != 2 || r[3..10] != [0, 0, 0, 5, 0, 0x80, 0x80] || r[11..13] != [1, 1]) {
        return None;
    }
    Some(r[13])
}

fn headset_get(d: &HidDevice, command: u8, chroma: bool) -> Option<u8> {
    static SEQ: AtomicU8 = AtomicU8::new(0);
    let seq = if chroma {
        0x60
    } else {
        0x60 | (SEQ.fetch_add(1, Ordering::Relaxed) & 31)
    };
    let mut request = [0; 64];
    request[0] = 2;
    request[2] = seq;
    request[6] = 4;
    request[9] = 0x80;
    request[10] = command;
    request[62] = xor(&request[..62]);
    query(d, &request, 650, |r| {
        headset_response(r, command, seq, chroma)
    })
}

fn v3x(d: &HidDevice, wired: bool) -> Option<Reading> {
    // Polling these headsets repeatedly can interrupt the radio link. Enforce
    // a five-minute minimum even after a timeout or repeated manual refreshes.
    static LAST: Mutex<[Option<Instant>; 2]> = Mutex::new([None; 2]);
    static TID: AtomicU8 = AtomicU8::new(0x41);
    {
        let mut slots = LAST.lock().ok()?;
        let last = &mut slots[usize::from(wired)];
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(300)) {
            return None;
        }
        *last = Some(Instant::now());
    }
    let read = |cmd| get::<64>(d, TID.fetch_add(1, Ordering::Relaxed), cmd);
    let Reply::Value(level) = read(0x80)? else {
        return None;
    };
    Reading::new(level, read(0x84) == Some(Reply::Value(1)))
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    let iface = info.interface_number();
    let (input, output, feature) = lengths(info)?;
    let Some(name) = headset(pid) else {
        if feature != 91 || !matched(pid) {
            return None;
        }
        return peripheral(&info.open_device(api).ok()?, info);
    };
    let wired = pid == 0x057c;
    let reading = match pid {
        0x051c | 0x0528 | 0x0536
            if feature == 64
                && usage == (0xff00, 1)
                && iface == if pid == 0x051c { 5 } else { 3 } =>
        {
            return avnera(&info.open_device(api).ok()?, pid, name);
        }
        0x0565 | 0x0574 if input >= 64 && output >= 64 && usage.1 == 1 => {
            let chroma = pid == 0x0574;
            if chroma && (iface != 3 || usage.0 != 0xff14) {
                return None;
            }
            if !matches!(usage.0, 0xff14 | 0xff00) {
                return None;
            }
            let d = info.open_device(api).ok()?;
            let pct = headset_get(&d, 0x21, chroma)?;
            Reading::new(pct, headset_get(&d, 0x2a, chroma).is_some_and(|c| c == 1))?
        }
        0x057c | 0x057d if feature == 64 && iface == 0 => v3x(&info.open_device(api).ok()?, wired)?,
        _ => return None,
    };
    let id = if wired { 0x057d } else { pid };
    let mut device = reading.device(format!("razer:{id:04x}"), name, "headset", wired);
    device.grace_sec = if id == 0x057d { 360 } else { 0 };
    Some(device)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_id_list_excludes_mode_switching_devices() {
        assert!(matched(0x00a6));
        assert_eq!(keyboard_tid(0x0296), Some(0x9f));
        assert_eq!(keyboard_tid(0x025a), Some(0x3f));
        assert!(!matched(0x0550));
        assert!(!matched(0x0555));
        assert!(!matched(0xffff));
    }

    #[test]
    fn feature_replies_must_match_query_and_checksum() {
        let req = request::<91>(0x1f, 0x80);
        assert_eq!(req[89], 0x85);
        let mut reply = req;
        reply[1] = 1;
        assert_eq!(response(&req, &reply), Some(Reply::Busy));
        reply[1] = 2;
        reply[10] = 128;
        assert_eq!(response(&req, &reply), None);
        reply[89] = 0x05;
        assert_eq!(response(&req, &reply), Some(Reply::Value(128)));
        reply[2] = 0xff;
        assert_eq!(response(&req, &reply), None);
    }

    #[test]
    fn chroma_rejects_partial_data_and_other_events() {
        let mut reply = [0; 64];
        reply[..14].copy_from_slice(&[2, 2, 0x60, 0, 0, 0, 5, 0, 0x80, 0x80, 0x21, 1, 1, 76]);
        reply[62] = xor(&reply[1..62]);
        assert_eq!(headset_response(&reply, 0x21, 0x60, true), Some(76));
        assert_eq!(headset_response(&reply[..40], 0x21, 0x60, true), None);
        assert_eq!(headset_response(&reply, 0x2a, 0x60, true), None);
        reply[1] = 0;
        reply[62] = xor(&reply[1..62]);
        assert_eq!(headset_response(&reply, 0x21, 0x60, true), None);
    }
}
