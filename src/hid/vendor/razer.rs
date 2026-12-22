//! Razer battery-only commands. Protocol and PID tables from upstream
//! razer.cpp / razer_headset.cpp and the OpenRazer drivers referenced there.
//! PA receiver sessions are released on every return path (see pa.rs).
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

const KEYBOARDS: &[u16] = &[
    0x010d, 0x010e, 0x010f, 0x0111, 0x0113, 0x0118, 0x011a, 0x011b, 0x011c, 0x0201, 0x0202, 0x0203,
    0x0204, 0x0205, 0x0207, 0x0208, 0x0209, 0x020f, 0x0210, 0x0211, 0x0214, 0x0216, 0x0217, 0x021a,
    0x021e, 0x021f, 0x0220, 0x0221, 0x0224, 0x0225, 0x0226, 0x0227, 0x0228, 0x022a, 0x022b, 0x022c,
    0x022d, 0x022f, 0x0232, 0x0233, 0x0234, 0x0235, 0x0237, 0x0239, 0x023a, 0x023b, 0x023f, 0x0240,
    0x0241, 0x0243, 0x0244, 0x0245, 0x0246, 0x024a, 0x024b, 0x024c, 0x024d, 0x024e, 0x0252, 0x0253,
    0x0255, 0x0256, 0x0257, 0x0258, 0x0259, 0x025a, 0x025c, 0x025d, 0x025e, 0x0266, 0x0268, 0x0269,
    0x026a, 0x026b, 0x026c, 0x026d, 0x026e, 0x026f, 0x0270, 0x0271, 0x0276, 0x0279, 0x027a, 0x0282,
    0x0287, 0x028a, 0x028b, 0x028c, 0x028d, 0x028f, 0x0290, 0x0292, 0x0293, 0x0294, 0x0295, 0x0296,
    0x0298, 0x029d, 0x029e, 0x029f, 0x02a0, 0x02a1, 0x02a2, 0x02a3, 0x02a5, 0x02a6, 0x02a7, 0x02b0,
    0x02b6, 0x02b8, 0x02b9, 0x02ba, 0x02c5, 0x02c6, 0x02c7, 0x02c9, 0x02cd, 0x02cf, 0x02d2, 0x02d4,
    0x02d5, 0x02d7, 0x02e0, 0x02e1, 0x02ea, 0x0a24,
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
        0x053a => Some("Razer Barracuda Pro"),
        0x0555 => Some("Razer BlackShark V2 Pro (2023)"),
        0x0a49 => Some("Razer BlackShark V2 Pro (Xbox)"),
        0x054e | 0x0550 | 0x0552 => Some("Razer Barracuda X (2022)"),
        0x0576 | 0x0577 => Some("Razer BlackShark V3 Pro"),
        0x0579 | 0x057a => Some("Razer BlackShark V3"),
        0x0a4e | 0x0a55 => Some("Razer BlackShark V3 Pro for Xbox"),
        0x101b => Some("Razer BlackShark V3 Pro for PlayStation"),
        0x0565 => Some("Razer BlackShark V2 HyperSpeed"),
        0x0574 => Some("Razer Barracuda X Chroma"),
        0x057c | 0x057d => Some("Razer BlackShark V3 X"),
        _ => None,
    }
}

pub(super) fn matched(pid: u16) -> bool {
    MICE.contains(&pid) || KEYBOARDS.contains(&pid) || headset(pid).is_some()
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

fn slots(r: &[u8]) -> Option<[(u16, bool); 2]> {
    let [2, a @ 0..=1, b, c, d @ 0..=1, e, f, ..] = *r else {
        return None;
    };
    let (mouse, keyboard) = (u16::from_be_bytes([b, c]), u16::from_be_bytes([e, f]));
    if mouse == keyboard || matches!(mouse, 0 | 65535) || matches!(keyboard, 0 | 65535) {
        return None;
    }
    Some([(mouse, a == 1), (keyboard, d == 1)])
}
fn slot_query(d: &HidDevice) -> Option<[(u16, bool); 2]> {
    let mut req = [0u8; 91];
    req[2] = 0x1f;
    req[6..10].copy_from_slice(&[0x31, 0, 0xbf, 0x10]);
    req[89] = xor(&req[3..89]);
    let mut send = true;
    for _ in 0..4 {
        if send {
            d.send_feature_report(&req).ok()?;
        }
        sleep(Duration::from_millis(5));
        let mut r = [0; 91];
        if d.get_feature_report(&mut r).ok()? != 91 {
            continue;
        }
        match response(&req, &r) {
            Some(Reply::Value(_)) => return slots(&r[9..]),
            Some(Reply::Busy) => send = false,
            Some(_) => return None,
            None => send = true,
        }
    }
    None
}

fn child(d: &HidDevice, tid: u8, pid: u16, active: bool, name: String) -> Option<Device> {
    let mut out = Device {
        key: format!("razer:{pid:04x}"),
        name,
        kind: if tid == 0x9f { "keyboard" } else { "mouse" }.into(),
        via: WIRELESS.into(),
        grace_sec: 120,
        connected: false,
        ..Device::default()
    };
    if !active {
        return Some(out);
    }
    match get::<91>(d, tid, 0x80)? {
        Reply::Value(raw) => {
            out.connected = true;
            out.percent = (i32::from(raw) * 100 + 127) / 255;
            out.charging = get::<91>(d, tid, 0x84) == Some(Reply::Value(1));
        }
        Reply::Offline => {}
        _ => return None,
    }
    Some(out)
}

pub(super) fn receivers(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    let mut seen = std::collections::BTreeSet::new();
    let other_mouse = api
        .device_list()
        .any(|i| i.vendor_id() == 0x1532 && MICE.contains(&i.product_id()));
    for info in api.device_list() {
        let pid = info.product_id();
        if info.vendor_id() != 0x1532
            || !matched(pid)
            || headset(pid).is_some()
            || seen.contains(&pid)
            || super::super::blocked(info)
            || !matches!(lengths(info), Some((_, _, 91)))
        {
            continue;
        }
        let Ok(d) = info.open_device(api) else {
            continue;
        };
        if let Some(paired) = slot_query(&d) {
            seen.insert(pid);
            for ((target, active), tid) in paired.into_iter().zip([0x1f, 0x9f]) {
                if super::super::ignored(0x1532, target) {
                    continue;
                }
                let name = api
                    .device_list()
                    .find(|i| i.vendor_id() == 0x1532 && i.product_id() == target)
                    .map(|i| product(i, "Razer"))
                    .unwrap_or_else(|| match target {
                        0x00a8 => "Razer Naga V2 Pro".into(),
                        0x00df => "Razer Viper V3 Pro SE".into(),
                        _ => format!(
                            "Razer {} ({target:04X})",
                            if tid == 0x1f { "Mouse" } else { "Keyboard" }
                        ),
                    });
                if let Some(s) = child(&d, tid, target, active, name)
                    && tx.send(s.with_product((info.vendor_id(), pid))).is_err()
                {
                    return;
                }
            }
            continue;
        }
        if let Some(s) = peripheral(&d, info) {
            seen.insert(pid);
            if tx.send(s.with_product((info.vendor_id(), pid))).is_err() {
                return;
            }
            if keyboard_tid(pid) == Some(0x9f) && !other_mouse {
                for tid in [0x1f, 0x3f] {
                    let Some(mut m) = child(&d, tid, pid, true, "Razer mouse".into()) else {
                        continue;
                    };
                    if m.connected {
                        m.key.push_str(&format!(":{tid:02x}"));
                        if tx.send(m.with_product((info.vendor_id(), pid))).is_err() {
                            return;
                        }
                    }
                    break;
                }
            }
        }
    }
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
            kind: if KEYBOARDS.contains(&pid) {
                "keyboard"
            } else {
                "mouse"
            }
            .into(),
            via: if pid == 0x00a5 || keyboard.is_some_and(|t| t != 0x9f) {
                CABLE
            } else {
                WIRELESS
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
    let name = headset(pid)?;
    let wired = matches!(pid, 0x057c | 0x0576 | 0x0579 | 0x0a4e);
    let make = |r: Reading| r.device(format!("razer:{pid:04x}"), name, "headset", wired);
    let reading = match pid {
        0x053a | 0x0555 | 0x0a49 if usage.0 == 0xff00 && input >= 16 && output == 64 => {
            super::pa::direct(&info.open_device(api).ok()?, pid == 0x053a)?
        }
        0x054e | 0x0550 | 0x0552
            if usage == (0xff00, u16::from(pid != 0x0552))
                && (64..=1024).contains(&input)
                && output == 64 =>
        {
            return super::scheduled(info, 60, || {
                super::pa::barracuda(api, info, input.into()).map(make)
            });
        }
        0x0576 | 0x0577 | 0x0579 | 0x057a | 0x0a4e | 0x0a55 | 0x101b
            if iface == 5 && output == 64 && input >= 15 =>
        {
            return super::scheduled(info, 300, || {
                super::pa::v3(&info.open_device(api).ok()?).map(make)
            });
        }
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
    fn exact_model_id_list() {
        assert_eq!(
            slots(&[2, 1, 0, 0xa8, 0, 2, 0x5c]),
            Some([(0xa8, true), (0x25c, false)])
        );
        assert_eq!(slots(&[2, 1, 0, 0xa8, 0, 0, 0]), None);
        assert!(matched(0x00a6));
        assert_eq!(keyboard_tid(0x0296), Some(0x9f));
        assert_eq!(keyboard_tid(0x025a), Some(0x3f));
        assert!(matched(0x0550));
        assert!(matched(0x0555));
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
