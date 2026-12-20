//! Keychron Link receivers expose independent interfaces for keyboards,
//! trackballs and mice. Never send an unnumbered request to a numbered channel.

use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, WIRELESS, lengths, product, query};
use std::{thread, time::Duration};

fn legacy_name(pid: u16) -> Option<&'static str> {
    Some(match pid {
        0xD032 | 0xD033 => "Keychron M3",
        0xD035 => "Keychron M1",
        0xD036 | 0xD03E => "Keychron M3 mini",
        0xD03B => "Keychron M2",
        0xD03D => "Keychron M2 mini",
        0xD03F => "Keychron M6",
        0xD044 => "Keychron M7",
        _ => return None,
    })
}

fn keyboard_name(pid: u16) -> Option<&'static str> {
    Some(match pid {
        // Keychron/qmk_firmware, wireless_playground, q10_max/{ansi,iso}_encoder/info.json
        0x08A0 | 0x08A1 => "Keychron Q10 Max",
        0x0A50..=0x0A58 => "Keychron K5 Max",
        0x0A80..=0x0A85 => "Keychron K8 Max",
        0x1260 => "Keychron Q6 Ultra 8K",
        _ => return None,
    })
}

pub(super) fn known(pid: u16) -> bool {
    legacy_name(pid).is_some()
        || keyboard_name(pid).is_some()
        || matches!(
            pid,
            0xD026
                | 0xD028
                | 0xD029
                | 0xD030
                | 0xD031
                | 0xD038
                | 0xD048
                | 0xD05A
                | 0xD062
                | 0xD09D
                | 0x0440
        )
}

/// New cable models and Link receivers share the same vendor protocols.
/// Check the brand and usage as well as VID before even opening the device.
pub(super) fn candidate(info: &DeviceInfo) -> bool {
    info.vendor_id() == 0x3434
        && !matches!(info.product_id(), 0 | 0xffff)
        && !matches!(info.bus_type(), hidapi::BusType::Bluetooth)
        && matches!(
            (info.usage_page(), info.usage()),
            (0xff60, 0x61) | (0xff0a, 1)
        )
        && [info.manufacturer_string(), info.product_string()]
            .into_iter()
            .flatten()
            .any(|s| s.to_ascii_lowercase().contains("keychron"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Channel {
    Legacy(u16),
    Raw,
    Ultra,
    Launcher,
}

fn channel(pid: u16, usage: (u16, u16), sizes: (u16, u16, u16)) -> Option<Channel> {
    let (input, output, feature) = sizes;
    match usage {
        // Restrict feature-only access to the listed cable and 1K receiver IDs.
        (0x008c, 1)
            if (matches!(pid, 0xd030 | 0xd031) || legacy_name(pid).is_some())
                && (16..=4096).contains(&feature) =>
        {
            Some(Channel::Legacy(feature))
        }
        (0xff60, 0x61) if input == 33 && output == 33 => Some(Channel::Raw),
        (0xffc1, 1) if matches!(pid, 0xd026 | 0xd062) && input == 64 && output == 64 => {
            Some(Channel::Ultra)
        }
        (0xffc1, 1)
            if matches!(pid, 0xd028 | 0xd029 | 0xd048 | 0xd05a | 0xd09d)
                && (21..=1024).contains(&input)
                && (21..=1024).contains(&output) =>
        {
            Some(Channel::Ultra)
        }
        // Never send the unnumbered Launcher packet to the numbered FFC1 collection.
        (0xff0a, 1) if input == 65 && output == 65 => Some(Channel::Launcher),
        _ => None,
    }
}

fn clean_name(name: &str) -> &str {
    let text = name.trim();
    let lower = text.to_ascii_lowercase();
    if text.is_empty()
        || ["link", "receiver", "dongle"]
            .iter()
            .any(|v| lower.contains(v))
    {
        "Keychron mouse"
    } else {
        text
    }
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    if info.vendor_id() != 0x3434
        || matches!(info.bus_type(), hidapi::BusType::Bluetooth)
        || (!known(pid) && !candidate(info))
    {
        return None;
    }
    let channel = channel(pid, usage, lengths(info)?)?;
    let product = product(info, "");
    let open = || info.open_device(api).ok();
    let result = match channel {
        Channel::Legacy(size) => legacy(info, pid, size),
        Channel::Raw => raw(&open()?, pid, &product),
        Channel::Ultra => ultra(&open()?, pid, &product),
        Channel::Launcher => launcher(&open()?, pid, &product),
    };
    if result.is_some() {
        super::safety::detected(0x3434, pid)
    }
    result
}

fn legacy_reply(r: &[u8]) -> Option<(u16, Reading)> {
    let [0x51, 6, 1, _, 0x34, 0x34, lo, hi, _, _, _, pct, ch, ..] = r else {
        return None;
    };
    let pid = u16::from_le_bytes([*lo, *hi]);
    if pid == 0 || pid == 0xFFFF || *ch > 1 {
        return None;
    }
    Some((pid, Reading::new(*pct, *ch == 1)?))
}

fn legacy(info: &DeviceInfo, pid: u16, size: u16) -> Option<Device> {
    use crate::windows_devices::pnp::open;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Devices::HumanInterfaceDevice::{HidD_GetFeature, HidD_SetFeature},
        Foundation::{GENERIC_READ, GENERIC_WRITE},
    };
    let path = info.path().to_str().ok()?;
    let handle = open(path, GENERIC_READ | GENERIC_WRITE).or_else(|| open(path, 0))?;
    let mut buf = vec![0; usize::from(size)];
    buf[..2].copy_from_slice(&[0x51, 6]);
    // SAFETY: the verified HID descriptor gives the complete padded feature
    // size, the handle and buffer outlive each synchronous call. On a shared
    // keyboard/mouse receiver only a feature-only handle may be available.
    if !unsafe {
        HidD_SetFeature(
            handle.as_raw_handle(),
            buf.as_mut_ptr().cast(),
            u32::from(size),
        )
    } {
        return None;
    }
    for _ in 0..5 {
        thread::sleep(Duration::from_millis(40));
        buf.fill(0);
        buf[0] = 0x51;
        if !unsafe {
            HidD_GetFeature(
                handle.as_raw_handle(),
                buf.as_mut_ptr().cast(),
                u32::from(size),
            )
        } {
            continue;
        }
        if let Some((model, value)) = legacy_reply(&buf) {
            let wired = legacy_name(pid).is_some();
            let id = if wired { pid } else { model };
            return Some(value.device(
                format!("keychron:{id:04X}"),
                legacy_name(id).unwrap_or("Keychron mouse"),
                "mouse",
                wired,
            ));
        }
    }
    None
}

/// Slots are five bytes each: vendor, product, connection. The Nape Pro
/// receiver writes its product ID big-endian; others use little-endian.
fn slots(payload: &[u8], max: usize, big_endian: bool) -> impl Iterator<Item = u16> + '_ {
    payload
        .as_chunks::<5>()
        .0
        .iter()
        .take(max)
        .filter_map(move |s| {
            if s[0..2] != [0x34, 0x34] || s[4] != 1 {
                return None;
            }
            let id = if big_endian {
                u16::from_be_bytes([s[2], s[3]])
            } else {
                u16::from_le_bytes([s[2], s[3]])
            };
            (id != 0 && id != 0xFFFF).then_some(id)
        })
}

fn qmk(r: &[u8]) -> Option<Reading> {
    let [0xA4, pct, lo, hi, state, _, _, ..] = r else {
        return None;
    };
    let mv = u16::from_le_bytes([*lo, *hi]);
    if *state > 2 || (mv != 0 && !(2000..=5000).contains(&mv)) || r[1..].iter().all(|b| *b == 0) {
        return None;
    }
    Some(Reading::new(*pct, *state == 1)?.voltage(mv))
}

fn zmk(r: &[u8]) -> Option<Reading> {
    // Stock firmware can echo the command with a zero payload.
    match r {
        [0xA7, 0x31, pct @ 1..=100, ch @ 0..=1, ..] => Reading::new(*pct, *ch == 1),
        _ => None,
    }
}

fn keyboard_slot(pid: u16, r: &[u8]) -> Option<u16> {
    let [0xb2, count, payload @ ..] = r else {
        return None;
    };
    if matches!(pid, 0xd026 | 0xd028) && payload.len() < 15 {
        return None;
    }
    let max = if matches!(pid, 0xd026 | 0xd028) {
        3
    } else {
        (*count as usize).min(5)
    };
    let ids = || slots(payload, max, pid == 0xd026);
    if pid == 0xd026 {
        return ids().find(|model| *model == 0x4004);
    }
    // Ultra-Link can host a keyboard and mouse together. Prefer the exact
    // Ultra keyboard product over an unknown entry in an earlier slot.
    ids()
        .find(|id| keyboard_name(*id).is_some())
        .or_else(|| ids().find(|id| *id < 0xd000 && *id != 0x4004))
}

fn raw(d: &HidDevice, pid: u16, product: &str) -> Option<Device> {
    let slot_timeout = if matches!(pid, 0xd026 | 0xd028) {
        600
    } else {
        300
    };
    raw_result(
        pid,
        product,
        || {
            query(d, &[0, 0xb2], slot_timeout, |r| {
                (r.first() == Some(&0xb2) && r.len() >= 7).then(|| keyboard_slot(pid, r))
            })
        },
        |timeout| query(d, &[0, 0xa4], timeout, qmk),
        || query(d, &[0, 0xa7, 0x31], 600, zmk),
    )
}

fn raw_result(
    pid: u16,
    product: &str,
    mut slot: impl FnMut() -> Option<Option<u16>>,
    mut power: impl FnMut(u64) -> Option<Reading>,
    zmk_power: impl FnOnce() -> Option<Reading>,
) -> Option<Device> {
    let nape = matches!(pid, 0xD026 | 0x0440);
    let direct = keyboard_name(pid).is_some() || pid == 0x0440;
    let (id, wired) = if direct {
        (pid, true)
    } else {
        // Recheck a missing Link report once. A valid empty slot must never
        // cause an A4 request to the receiver or a fallback to wired mode.
        let response = slot().or_else(|| match pid {
            0xd030 | 0xd031 => slot(),
            _ => None,
        });
        match response {
            Some(Some(id)) => (id, false),
            Some(None) => return None,
            None if matches!(pid, 0xd026 | 0xd028 | 0xd030 | 0xd031) => return None,
            None => (pid, true),
        }
    };
    let reading = if nape || id == 0x1260 {
        zmk_power()
    } else if wired {
        power(400)
    } else if matches!(id, 0x08a0 | 0x08a1) {
        // On a Q10 Max the receiver responds in milliseconds, but a tunneled
        // battery reply can take over a second or miss the first request.
        power(1300).or_else(|| power(1500))
    } else {
        power(400).or_else(|| power(850))
    };
    if nape {
        return Some(reading?.device("keychron:nape".into(), "Keychron Nape Pro", "mouse", wired));
    }
    let name = keyboard_name(id).unwrap_or({
        if wired && !product.is_empty() {
            product
        } else {
            "Keychron keyboard"
        }
    });
    let key = format!("keychron-kb:{id:04X}");
    if let Some(value) = reading {
        return Some(value.device(key, name, "keyboard", wired));
    }
    (!wired).then(|| Device {
        key,
        name: name.into(),
        kind: "keyboard".into(),
        via: WIRELESS.into(),
        detail: "接收器确认键盘在线，暂未收到新的电量读数。".into(),
        grace_sec: 1800,
        ..Device::default()
    })
}

fn ultra_power(r: &[u8]) -> Option<Reading> {
    if !matches!(r, [0xB3 | 0xB4, 6, ..]) {
        return None;
    }
    let power = *r.get(20)?;
    if power == 0 {
        return None;
    }
    Reading::new(power & 0x7F, power & 0x80 != 0)
}

fn mouse_slot(pid: u16, r: &[u8]) -> Option<u16> {
    let [id @ (0xb5 | 0xb6), 3, _, payload @ ..] = r else {
        return None;
    };
    if r.len() < 21 || (pid == 0xd026 && *id != 0xb6) {
        return None;
    }
    slots(payload, 3, false).find(|model| {
        if pid == 0xd026 {
            matches!(model, 0xd062 | 0xd064)
        } else {
            keyboard_name(*model).is_none() && !matches!(model, 0x4004 | 0x0440)
        }
    })
}
fn ultra(d: &HidDevice, pid: u16, product: &str) -> Option<Device> {
    let wired = matches!(pid, 0xD048 | 0xD062 | 0xD09D);
    let model = if wired {
        pid
    } else {
        query(d, &[0xb5, 3], 600, |r| mouse_slot(pid, r))?
    };
    let bm25 = matches!(pid, 0xd026 | 0xd062);
    let value = query(d, &[0xb3, 6], 600, |r| {
        let value = ultra_power(r)?;
        if bm25 && r[0] != 0xb4 || !bm25 && value.percent == 0 {
            return None;
        }
        Some(value)
    })?;
    let name = match model {
        0xD062 => "Keychron BM25",
        0xD064 => "Keychron M6",
        0xD048 => "Keychron M5",
        0xD09D => "Keychron G6 HE 8K",
        _ => clean_name(product),
    };
    Some(value.device(format!("keychron:{model:04X}"), name, "mouse", wired))
}

fn launcher_cmd(cmd: u8, sub: u8) -> [u8; 65] {
    let mut req = [0; 65];
    req[1..5].copy_from_slice(&[cmd, 0, 0x81, sub]);
    req[64] = req[..64].iter().copied().fold(0xA1u8, u8::wrapping_sub);
    req
}

fn name4k(id: u16) -> Option<&'static str> {
    Some(match id {
        0x0620 | 0x0622 => "Keychron M3 mini 4K",
        0x0621 => "Keychron M4 4K",
        0x0624 => "Keychron M6 4K",
        0x07a0 => "Keychron M3 4K",
        _ => return None,
    })
}
fn launcher_result(
    pid: u16,
    product: &str,
    mut ask: impl FnMut(u8, u8) -> Option<[u8; 13]>,
) -> Option<Device> {
    let first = ask(1, 1);
    let tag = first.map(|r| u16::from_le_bytes([r[6], r[7]]));
    let mut name = clean_name(product);
    let (value, wired) = if let Some(r) = first
        && tag == Some(0x3434)
        && r[11] <= 100
    {
        (Reading::new(r[11], r[10] != 0)?, pid == 0xd09d)
    } else if matches!(tag,Some(n) if !matches!(n,0x3434|0x362d)) && !matches!(pid, 0xd05a | 0xd09d)
    {
        let r = ask(0x41, 1)?;
        if r[6] == 0 {
            return None;
        }
        let level = Reading::new(r[6], r[5] != 0)?;
        if let Some(st) = ask(0x40, 0)
            && let Some(model) = name4k(u16::from_le_bytes([st[4], st[5]]))
        {
            name = model;
        }
        (level, false)
    } else if let Some(r) = ask(0x41, 1)
        && r[10] <= 3
        && (1..=100).contains(&r[11])
    {
        (Reading::new(r[11], r[10] == 1)?, false)
    } else {
        // A Nordic cable reply has no receiver bit, and encodes its highest
        // polling-rate index at byte 5. Reject uninitialised command echoes.
        let r = first?;
        if !(1..=8).contains(&r[5]) || r[10] > 3 || r[11] == 0 {
            return None;
        }
        (Reading::new(r[11], r[10] == 1)?, true)
    };
    Some(value.device(format!("keychron:{pid:04X}"), name, "mouse", wired))
}
fn launcher(d: &HidDevice, pid: u16, product: &str) -> Option<Device> {
    launcher_result(pid, product, |cmd, sub| {
        query(d, &launcher_cmd(cmd, sub), 600, |r| {
            if r.len() < 13 || r[0] != cmd || r[3] != sub {
                return None;
            }
            r[..13].try_into().ok()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identify_q10_max_on_link() {
        let id = slots(&[0x34, 0x34, 0xA0, 8, 1], 1, false).next().unwrap();
        assert_eq!(keyboard_name(id), Some("Keychron Q10 Max"));
        assert_eq!(
            qmk(&[0xA4, 72, 0xA0, 0x0F, 0, 4, 0]),
            Some(Reading {
                percent: 72,
                charging: false,
                mv: 4000
            })
        );
        assert!(qmk(&[0xA4, 72, 0xFF, 0xFF, 0, 4, 0]).is_none());
    }

    #[test]
    fn link_retries_a_late_q10_max_battery_without_guessing_sleep() {
        let mut calls = vec![];
        let mut slots = [None, Some(Some(0x08a0))].into_iter();
        let pending = raw_result(
            0xd030,
            "Keychron Link",
            || slots.next().unwrap(),
            |wait| {
                calls.push(wait);
                None
            },
            || unreachable!(),
        )
        .unwrap();
        assert_eq!(calls, [1300, 1500]);
        assert_eq!(pending.key, "keychron-kb:08A0");
        assert!(pending.connected && !pending.asleep && !pending.live());
        assert_eq!(pending.percent, -1);
        let mut replies = [None, qmk(&[0xa4, 94, 0xdb, 0x0f, 0, 4, 0])].into_iter();
        let late = raw_result(
            0xd030,
            "Keychron Link",
            || Some(Some(0x08a1)),
            |_| replies.next().unwrap(),
            || unreachable!(),
        )
        .unwrap();
        assert!(late.live());
        assert_eq!(late.percent, 94);
        assert_eq!(late.millivolts, 4059);
    }

    #[test]
    fn empty_link_and_cable_keep_distinct_query_paths() {
        for response in [None, Some(None)] {
            let mut calls = 0;
            let absent = raw_result(
                0xd030,
                "Keychron Link",
                || {
                    calls += 1;
                    response
                },
                |_| unreachable!(),
                || unreachable!(),
            );
            assert!(absent.is_none());
            assert_eq!(calls, if response.is_none() { 2 } else { 1 });
        }
        let mut calls = vec![];
        let cable = raw_result(
            0x08a0,
            "Q10 Max",
            || unreachable!(),
            |timeout| {
                calls.push(timeout);
                None
            },
            || unreachable!(),
        );
        assert!(cable.is_none());
        assert_eq!(calls, [400]);
    }

    #[test]
    fn legacy_requires_status_vendor_and_level() {
        let mut r = [0x51, 6, 1, 0, 0x34, 0x34, 0x33, 0xD0, 0, 0, 0, 64, 1];
        assert_eq!(
            legacy_reply(&r),
            Some((0xD033, Reading::new(64, true).unwrap()))
        );
        assert!(legacy_reply(&r[..12]).is_none());
        for i in [0, 1, 2, 4, 5, 11, 12] {
            let old = r[i];
            r[i] = 255;
            assert!(legacy_reply(&r).is_none());
            r[i] = old;
        }
    }

    #[test]
    fn link_filters_idle_and_off_brand_devices() {
        let payload = [
            0x34, 0x34, 0x80, 0x0A, 0, 0x34, 0x34, 0x50, 0x0A, 1, 0x11, 0x22, 0x33, 0x44, 1,
        ];
        assert_eq!(slots(&payload, 3, false).collect::<Vec<_>>(), [0x0A50]);
        assert_eq!(slots(&payload, 1, false).count(), 0);
        assert_eq!(
            slots(&[0x34, 0x34, 0x40, 4, 1], 3, true).next(),
            Some(0x4004)
        );
    }

    #[test]
    fn keyboard_echo_is_not_an_empty_battery() {
        assert!(zmk(&[0xA7, 0x31, 0, 0]).is_none());
        assert!(qmk(&[0xA4, 0, 0, 0, 0, 0, 0]).is_none());
        assert!(qmk(&[0xFF, 50, 0, 0, 0, 0, 0]).is_none());
        assert_eq!(
            qmk(&[0xA4, 60, 0xD8, 0x0E, 1, 2, 1]),
            Some(Reading {
                percent: 60,
                charging: true,
                mv: 3800
            })
        );
    }

    #[test]
    fn ultra_and_launcher_frames() {
        let mut r = [0; 64];
        r[..2].copy_from_slice(&[0xB4, 6]);
        r[20] = 0x80 | 75;
        assert_eq!(ultra_power(&r), Reading::new(75, true));
        r[20] = 255;
        assert!(ultra_power(&r).is_none());
        assert_eq!(launcher_cmd(1, 1)[64], 0x1E);
        assert_eq!(launcher_cmd(0x41, 1)[64], 0xDE);
        assert_eq!(launcher_cmd(0x40, 0)[64], 0xE0);
    }

    #[test]
    fn strict_collection_shape() {
        assert_eq!(
            channel(0xd030, (0x8c, 1), (0, 0, 1001)),
            Some(Channel::Legacy(1001))
        );
        assert_eq!(channel(0xd030, (0x8c, 1), (0, 0, 15)), None);
        assert_eq!(
            channel(0xd029, (0xffc1, 1), (64, 64, 0)),
            Some(Channel::Ultra)
        );
        assert_eq!(channel(0xd026, (0xffc1, 1), (65, 65, 0)), None);
        assert_eq!(
            channel(0xd026, (0xff60, 0x61), (33, 33, 0)),
            Some(Channel::Raw)
        );
        assert_eq!(
            channel(0xd038, (0xff0a, 1), (65, 65, 0)),
            Some(Channel::Launcher)
        );
        assert_eq!(channel(0xd038, (0xff0a, 1), (64, 65, 0)), None);
        assert_eq!(channel(0xd038, (0xffc1, 1), (65, 65, 0)), None);
    }
    #[test]
    fn mixed_ultra_receiver_separates_keyboard_and_mouse() {
        let slots = [
            0x34, 0x34, 0x60, 0x12, 1, 0x34, 0x34, 0x64, 0xd0, 1, 0, 0, 0, 0, 0,
        ];
        let mut keyboard = vec![0xb2, 3];
        keyboard.extend(slots);
        assert_eq!(keyboard_slot(0xd028, &keyboard), Some(0x1260));
        let mut mouse = vec![0xb6, 3, 0];
        mouse.extend(slots);
        mouse.resize(64, 0);
        assert_eq!(mouse_slot(0xd028, &mouse), Some(0xd064));
        assert_eq!(mouse_slot(0xd026, &mouse), Some(0xd064));
        mouse[0] = 0xb5;
        assert_eq!(mouse_slot(0xd026, &mouse), None);
        mouse[12] = 0;
        assert_eq!(mouse_slot(0xd028, &mouse), None);
        keyboard[6] = 0;
        assert_eq!(keyboard_slot(0xd028, &keyboard), None);
    }
    #[test]
    fn nape_is_big_endian_and_can_use_final_slot() {
        let mut keyboard = [0; 17];
        keyboard[0] = 0xb2;
        keyboard[12..].copy_from_slice(&[0x34, 0x34, 0x40, 4, 1]);
        assert_eq!(keyboard_slot(0xd026, &keyboard), Some(0x4004));
        assert_eq!(keyboard_slot(0xd026, &keyboard[..16]), None);
        keyboard.swap(14, 15);
        assert_eq!(keyboard_slot(0xd026, &keyboard), None);
    }
    #[test]
    fn launcher_4k_identification_and_wireless_state() {
        for (code, model) in [
            (0x0620u16, "M3 mini"),
            (0x0621, "M4"),
            (0x0622, "M3 mini"),
            (0x0624, "M6"),
            (0x07a0, "M3"),
        ] {
            let mouse = launcher_result(0xd038, "Keychron Link", |cmd, sub| {
                let mut r = [0; 13];
                match (cmd, sub) {
                    (1, 1) => r[6] = 99,
                    (0x41, 1) => {
                        r[5] = 1;
                        r[6] = 75;
                    }
                    (0x40, 0) => r[4..6].copy_from_slice(&code.to_le_bytes()),
                    _ => unreachable!(),
                }
                Some(r)
            })
            .unwrap();
            assert_eq!(mouse.name, format!("Keychron {model} 4K"));
            assert_eq!(
                (mouse.percent, mouse.charging, mouse.via.as_str()),
                (75, true, WIRELESS)
            );
        }
    }
    #[test]
    fn launcher_nordic_cable_requires_rate_and_nonzero_level() {
        let mut r = [0; 13];
        r[6..8].copy_from_slice(&0x362du16.to_le_bytes());
        r[11] = 54;
        let cable = |r| {
            launcher_result(0xd09d, "Keychron G6 HE 8K", |cmd, _| {
                (cmd == 1).then_some(r)
            })
        };
        assert!(cable(r).is_none());
        r[5] = 8;
        assert_eq!(cable(r).unwrap().via, super::super::CABLE);
        r[11] = 0;
        assert!(cable(r).is_none());
        r[11] = 55;
        let wireless =
            launcher_result(0xd05a, "TurboLink", |cmd, _| (cmd == 0x41).then_some(r)).unwrap();
        assert_eq!(wireless.name, "Keychron mouse");
        assert_eq!(wireless.percent, 55);
    }
}
