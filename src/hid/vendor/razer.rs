//! Razer battery-only commands. Protocol and PID tables from upstream
//! razer.cpp / razer_headset.cpp and the OpenRazer drivers referenced there.
//! PA receiver sessions are released on every return path (see pa.rs).
use super::super::{CABLE, Reading, WIRELESS, lengths, product};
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
fn mouse(pid: u16) -> bool {
    crate::hid::models::lookup(0x1532, pid)
        .is_some_and(|b| b.driver == crate::hid::models::Driver::RazerMouse)
}
fn is_keyboard(pid: u16) -> bool {
    crate::hid::models::lookup(0x1532, pid)
        .is_some_and(|b| b.driver == crate::hid::models::Driver::RazerKeyboard)
}

fn keyboard_tid(pid: u16) -> Option<u8> {
    let config = crate::hid::engine::config(&format!("1532:{pid:04X}"));
    (config.transactions.len() == 1 && is_keyboard(pid)).then(|| config.transactions[0])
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
    mouse(pid) || is_keyboard(pid) || headset(pid).is_some()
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
    exchange(d, request::<N>(tid, command), None)
}
fn exchange<const N: usize>(
    d: &HidDevice,
    req: [u8; N],
    field: Option<&crate::hid::models::Frame>,
) -> Option<Reply> {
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
            Some(Reply::Value(_)) if field.is_some() => {
                let field = field?;
                if field.accepts(&reply) {
                    return Some(Reply::Value(field.raw(&reply)?));
                }
            }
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
struct Queries {
    level: crate::hid::models::Wire,
    charge: crate::hid::models::Wire,
    pairing: crate::hid::models::Wire,
}
impl Queries {
    fn load(pid: u16) -> Option<Self> {
        let pair = (0x1532, pid);
        let key = crate::hid::engine::key(pair);
        let library = crate::hid::engine::snapshot();
        let get = |name: &str| {
            library
                .wire(&key, name)
                .map(|_| crate::hid::engine::report(pair, name))
        };
        Some(Self {
            level: get("Level")?,
            charge: get("Charge")?,
            pairing: get("Pairing")?,
        })
    }
}
fn read_field(d: &HidDevice, tid: u8, wire: &crate::hid::models::Wire) -> Option<Reply> {
    let mut req: [u8; 91] = wire.request.as_slice().try_into().ok()?;
    req[2] = tid;
    exchange(d, req, Some(wire.frames.first()?))
}
fn slot_query(d: &HidDevice, wire: &crate::hid::models::Wire) -> Option<[(u16, bool); 2]> {
    let req: [u8; 91] = wire.request.as_slice().try_into().ok()?;
    let field = wire.frames.first()?;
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
            Some(Reply::Value(_)) if field.accepts(&r) => {
                return slots(r.get(usize::from(field.percent)..)?);
            }
            Some(Reply::Busy) => send = false,
            Some(_) => return None,
            None => send = true,
        }
    }
    None
}

fn child(
    q: &Queries,
    d: &HidDevice,
    tid: u8,
    pid: u16,
    active: bool,
    name: String,
) -> Option<Device> {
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
    match read_field(d, tid, &q.level)? {
        Reply::Value(raw) => {
            out.connected = true;
            out.percent = (i32::from(raw) * 100 + 127) / 255;
            out.charging = read_field(d, tid, &q.charge) == Some(Reply::Value(1));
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
        .any(|i| i.vendor_id() == 0x1532 && mouse(i.product_id()));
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
        let Some(q) = Queries::load(pid) else {
            continue;
        };
        if let Some(paired) = slot_query(&d, &q.pairing) {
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
                if let Some(s) = child(&q, &d, tid, target, active, name)
                    && tx.send(s.with_product((info.vendor_id(), pid))).is_err()
                {
                    return;
                }
            }
            continue;
        }
        if let Some(s) = peripheral(&q, &d, info) {
            seen.insert(pid);
            if tx.send(s.with_product((info.vendor_id(), pid))).is_err() {
                return;
            }
            if keyboard_tid(pid) == Some(0x9f) && !other_mouse {
                for tid in [0x1f, 0x3f] {
                    let Some(mut m) = child(&q, &d, tid, pid, true, "Razer mouse".into()) else {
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

fn peripheral(q: &Queries, d: &HidDevice, info: &DeviceInfo) -> Option<Device> {
    let pid = info.product_id();
    let keyboard = keyboard_tid(pid);
    let config = crate::hid::engine::config(&format!("1532:{pid:04X}"));
    let max = u16::from(config.raw_max?);
    for &tid in &config.transactions {
        let Some(Reply::Value(raw)) = read_field(d, tid, &q.level) else {
            continue;
        };
        if u16::from(raw) > max {
            continue;
        }
        let charging = read_field(d, tid, &q.charge) == Some(Reply::Value(config.charging_value?));
        let percent = ((u16::from(raw) * 100 + max / 2) / max) as u8;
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
            kind: if is_keyboard(pid) {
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
        0x054e | 0x0550 | 0x0552
            if usage == (0xff00, u16::from(pid != 0x0552))
                && (64..=1024).contains(&input)
                && output == 64 =>
        {
            return super::scheduled(info, 60, || {
                super::pa::barracuda(api, info, input.into()).map(make)
            });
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
    fn feature_queries_reproduce_the_original_bytes_for_every_transaction() {
        let lib = crate::hid::engine::snapshot();
        let mut count = 0;
        for (key, c) in &lib.configs {
            if !c.reports.iter().any(|k| k == "Pairing") {
                continue;
            }
            count += 1;
            let q = Queries::load(crate::hid::models::pair(key).unwrap().1).unwrap();
            for tid in &c.transactions {
                for (wire, cmd) in [(&q.level, 0x80), (&q.charge, 0x84)] {
                    let mut bytes = wire.request.clone();
                    bytes[2] = *tid;
                    assert_eq!(bytes, request::<91>(*tid, cmd));
                }
            }
            let r = &q.pairing.request;
            assert_eq!(&r[6..10], &[0x31, 0, 0xbf, 0x10]);
            assert_eq!(r[89], xor(&r[3..89]));
        }
        assert!(count >= 247);
    }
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
}
