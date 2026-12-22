//! The 108 VHUB 4.0.11 product IDs and report layouts in upstream
//! vgn_table.inc and vgn_protocol.cpp. No generic vendor probes.

use super::{Device, DeviceInfo, HidDevice, Reading, query};
use std::{thread, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Da,
    King,
    Kc2,
    LdMs,
    Yongjiaxin,
    Tjx,
    Weisheng,
    Beiying,
    BeiyingFeature(u8),
    ByKeyboard,
    Rongyuan,
}

use Family::*;

pub(super) struct Model {
    pub family: Family,
    name: &'static str,
    receiver: bool,
}

pub(super) fn model(vid: u16, pid: u16) -> Option<Model> {
    let (family, name, receiver) = match (vid, pid) {
        (0x258A, 0x010C) => (BeiyingFeature(6), "VXE V87pro", false),
        (0x258A, 0x024E) => (BeiyingFeature(9), "VGN V98pro V3", false),
        (0x258A, 0x024F) => (Beiying, "VGN V98pro V3", true),
        (0x258A, 0x026A) => (BeiyingFeature(9), "VGN V87 V2", false),
        (0x258A, 0x027B) => (Beiying, "VGN V87 V2", true),
        (0x258A, 0x027E) => (BeiyingFeature(9), "VGN V98pro V3", false),
        (0x258A, 0x027F) => (Beiying, "VGN V98pro V3", true),
        (0x3151, 0x502D) => (Rongyuan, "VGN Neon75 He", false),
        (0x3151, 0x502F) => (Rongyuan, "VGN Neon75", false),
        (0x3151, 0x5054) => (Rongyuan, "VGN Neon75 Extreme Tri-mode Keyboard", false),
        (0x3151, 0x5055) => (Rongyuan, "VGN Neon75 Extreme", true),
        (0x3554, 0xF502) => (Da, "VGN mouse", false),
        (0x3554, 0xF503) => (Da, "VGN mouse", true),
        (0x3554, 0xF50A) => (Da, "VGN mouse", false),
        (0x3554, 0xF50B) => (Da, "VGN mouse", true),
        (0x3554, 0xF511) => (Da, "VGN F1 SE", false),
        (0x3554, 0xFB3D) => (Da, "VGN Y2 Ultra", false),
        (0x3554, 0xFB3E) => (Da, "VGN Y2 Ultra", true),
        (0x3554, 0xFB49) => (Da, "VGN USB Receiver", true),
        (0x3554, 0xFB4A) => (Da, "UFO Pro", true),
        (0x3554, 0xFB4B) => (Da, "UFO Ultra", true),
        (0x3554, 0xFB50) => (Da, "VGN F1 SE", true),
        (0x3554, 0xFB51) => (Da, "VGN F1 SE", false),
        (0x3554, 0xFB52) => (Da, "VGN Y2 Master", true),
        (0x3554, 0xFB53) => (Da, "VGN Y2 Master", false),
        (0x3554, 0xFB54) => (Da, "VGN Y2 Pro Max", true),
        (0x3554, 0xFB55) => (Da, "VGN Y2 Pro Max", false),
        (0x3554, 0xFB56) => (Da, "VGN F2 Master", true),
        (0x3554, 0xFB57) => (Da, "VGN F2 Master", false),
        (0x3554, 0xFB58) => (Da, "VGN USB Receiver", true),
        (0x3554, 0xFB59) => (Da, "Dragonfly 3 Master", false),
        (0x372E, 0x10AC) => (King, "VGN Dragonfly King", false),
        (0x372E, 0x10AD) => (King, "VGN Dragonfly King", true),
        (0x373B, 0x1028) => (Weisheng, "VGN S87", false),
        (0x373B, 0x1029) => (Weisheng, "VGN S87", true),
        (0x3837, 0x4042) => (Yongjiaxin, "VGN Dragonfly3 SE", false),
        (0x391D, 0x1001) => (Yongjiaxin, "VGN Dragonfly3 SE", false),
        (0x391D, 0x1003) => (Yongjiaxin, "VGN Dragonfly3 Pro", false),
        (0x391D, 0x1005) => (Da, "Dragonfly 3 Master", false),
        (0x391D, 0x100A) => (Yongjiaxin, "Dragonfly Y2 V2 Pro", false),
        (0x391D, 0x100B) => (Yongjiaxin, "Dragonfly Y2 V2 Plus", false),
        (0x391D, 0x1017) => (Yongjiaxin, "Dragonfly F1 V2 Pro", false),
        (0x391D, 0x1019) => (Yongjiaxin, "Dragonfly F1 V2 SE", false),
        (0x391D, 0x101B) => (LdMs, "Dragonfly F1 V2 Extreme", false),
        (0x391D, 0x101D) => (Da, "Dragonfly 3 MasterGT", false),
        (0x391D, 0x1023) => (Kc2, "Dragonfly 3 Turbo", false),
        (0x391D, 0x1024) => (Kc2, "Dragonfly 3 Turbo+", false),
        (0x391D, 0x1025) => (Kc2, "Dragonfly F1 V5 Turbo", false),
        (0x391D, 0x1026) => (Kc2, "Dragonfly F1 V5 Turbo+", false),
        (0x391D, 0x102D) => (Da, "Dragonfly F2 MasterGT", true),
        (0x391D, 0x102E) => (LdMs, "Falcon3 Extreme", false),
        (0x391D, 0x1032) => (Da, "Dragonfly F2 MasterGT", false),
        (0x391D, 0x1034) => (Da, "Dragonfly Y2 V2 MasterGT", false),
        (0x391D, 0x1035) => (Da, "Dragonfly F2 Turbo", false),
        (0x391D, 0x1036) => (Da, "Dragonfly F2 Turbo+", false),
        (0x391D, 0x1037) => (LdMs, "Falcon3 Extreme+", false),
        (0x391D, 0x1038) => (Da, "Dragonfly F1 V2 SE+", false),
        (0x391D, 0x1039) => (Da, "Dragonfly 3 MINI SE+", true),
        (0x391D, 0x103C) => (Kc2, "Dragonfly 3 MINI Turbo", false),
        (0x391D, 0x103D) => (Kc2, "Dragonfly 3 MINI Turbo+", false),
        (0x391D, 0x1042) => (Kc2, "Dragonfly F1 V5 Air Turbo", false),
        (0x391D, 0x1043) => (Kc2, "Dragonfly F1 V5 Air Turbo+", false),
        (0x391D, 0x1045) => (Kc2, "Dragonfly 3 RT+", false),
        (0x391D, 0x1A01) => (Yongjiaxin, "VGN Dragonfly3 SE", true),
        (0x391D, 0x1A03) => (Yongjiaxin, "VGN Dragonfly3 Pro", true),
        (0x391D, 0x1A05) => (Da, "VGN USB Receiver", true),
        (0x391D, 0x1A09) => (Yongjiaxin, "2.4G Wireless Mouse", true),
        (0x391D, 0x1A0A) => (Yongjiaxin, "2.4G Wireless Mouse", true),
        (0x391D, 0x1A14) => (Yongjiaxin, "2.4G Wireless Mouse", true),
        (0x391D, 0x1A16) => (Yongjiaxin, "2.4G Wireless Mouse", true),
        (0x391D, 0x1A18) => (LdMs, "Dragonfly F1 V2 Extreme", true),
        (0x391D, 0x1A1A) => (Da, "Dragonfly 3 MasterGT", true),
        (0x391D, 0x1A20) => (Kc2, "Dragonfly 3 Turbo", true),
        (0x391D, 0x1A21) => (Kc2, "Dragonfly 3 Turbo+", true),
        (0x391D, 0x1A22) => (Kc2, "Dragonfly F1 V5 Turbo", true),
        (0x391D, 0x1A23) => (Kc2, "Dragonfly F1 V5 Turbo+", true),
        (0x391D, 0x1A29) => (LdMs, "Falcon3 Extreme+", true),
        (0x391D, 0x1A2A) => (LdMs, "Falcon3 Extreme", true),
        (0x391D, 0x1A2F) => (Da, "Dragonfly Y2 V2 MasterGT", true),
        (0x391D, 0x1A30) => (Da, "Dragonfly F2 Turbo", true),
        (0x391D, 0x1A31) => (Da, "Dragonfly F2 Turbo+", true),
        (0x391D, 0x1A32) => (Da, "Dragonfly F1 V2 SE+", true),
        (0x391D, 0x1A33) => (Da, "Dragonfly 3 MINI SE+", false),
        (0x391D, 0x1A35) => (Kc2, "Dragonfly 3 MINI Turbo", true),
        (0x391D, 0x1A36) => (Kc2, "Dragonfly 3 MINI Turbo+", true),
        (0x391D, 0x1A3B) => (Kc2, "Dragonfly F1 V5 Air Turbo", true),
        (0x391D, 0x1A3C) => (Kc2, "Dragonfly F1 V5 Air Turbo+", true),
        (0x391D, 0x1A3E) => (Kc2, "Dragonfly 3 RT+", true),
        (0x391D, 0x2001) => (Rongyuan, "VGN Neon68 Extreme", false),
        (0x391D, 0x2003) => (BeiyingFeature(9), "VGN N75 V2", false),
        (0x391D, 0x2004) => (BeiyingFeature(9), "VGN N75 V2", false),
        (0x391D, 0x2005) => (BeiyingFeature(9), "VGN V108", false),
        (0x391D, 0x2006) => (BeiyingFeature(9), "VGN V108", false),
        (0x391D, 0x200B) => (ByKeyboard, "VGN V98Pro V4 8K", false),
        (0x391D, 0x200C) => (ByKeyboard, "VGN V98Pro V4 1K", false),
        (0x391D, 0x200D) => (Rongyuan, "VGN Neon75 Air", false),
        (0x391D, 0x200F) => (Rongyuan, "VGN Neon75 Air", false),
        (0x391D, 0x2016) => (Rongyuan, "VGN Neon75 Turbo", false),
        (0x391D, 0x2A01) => (Beiying, "VGN N75 V2", true),
        (0x391D, 0x2A02) => (Beiying, "VGN V108", true),
        (0x391D, 0x2A03) => (ByKeyboard, "VGN V98Pro V4 8K", true),
        (0x391D, 0x2A04) => (ByKeyboard, "VGN V98Pro V4 1K", true),
        (0x391D, 0x2A05) => (Rongyuan, "VGN Neon75 Air", true),
        (0x391D, 0x2A07) => (Rongyuan, "VGN Neon75 Turbo", true),
        (0x9981, 0x6002) => (King, "VGN Dragonfly King", false),
        (0x9981, 0x7002) => (King, "VGN Dragonfly King", true),
        (0xA8A4, 0x2355) => (Tjx, "VGN N87", false),
        (0xA8A5, 0x2255) => (Tjx, "VGN N87", true),
        _ => return None,
    };
    Some(Model {
        family,
        name,
        receiver,
    })
}

pub(super) fn da_request(command: u8) -> [u8; 17] {
    let mut report = [0u8; 17];
    report[0] = 8;
    report[1] = command;
    report[16] = 0x55u8.wrapping_sub(8).wrapping_sub(command);
    report
}

fn sum(frame: &[u8]) -> u8 {
    frame.iter().copied().fold(0, u8::wrapping_add)
}

pub(super) fn valid_da_reply(r: &[u8], command: u8) -> bool {
    r.len() >= 17 && r.starts_with(&[8, command, 0]) && sum(&r[..17]) == 0x55
}

fn online(r: &[u8]) -> Option<bool> {
    if !valid_da_reply(r, 3) || r[5] == 0 || r[6] > 1 {
        return None;
    }
    Some(r[6] != 0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DaLink {
    Online,
    Offline,
    NoReply,
    Unconfirmed,
}

impl DaLink {
    // Some receivers never implement the optional link command. Once a
    // negative reply arrives, don't trust a potentially cached battery.
    pub(super) fn allows_battery(self) -> bool {
        matches!(self, Self::Online | Self::NoReply)
    }
}

fn confirm_link(mut probe: impl FnMut(u64) -> Option<bool>) -> DaLink {
    match probe(0) {
        Some(true) => return DaLink::Online,
        None => return DaLink::NoReply,
        Some(false) => {}
    }
    // The first status after waking can still describe the sleeping radio.
    // Recheck within this poll instead of waiting for the next minute.
    let mut confirmed = false;
    for delay in [120, 320] {
        match probe(delay) {
            Some(true) => return DaLink::Online,
            Some(false) => confirmed = true,
            None => {}
        }
    }
    if confirmed {
        DaLink::Offline
    } else {
        DaLink::Unconfirmed
    }
}

pub(super) fn da_link(d: &HidDevice, timeout_ms: u64) -> DaLink {
    confirm_link(|delay| {
        if delay > 0 {
            thread::sleep(Duration::from_millis(delay));
        }
        let timeout = if delay == 0 {
            timeout_ms
        } else {
            timeout_ms.min(250)
        };
        query(d, &da_request(3), timeout, online)
    })
}

fn da_receiver(
    key: String,
    name: &str,
    link: DaLink,
    battery: impl FnOnce() -> Option<Reading>,
) -> Option<Device> {
    if link.allows_battery() {
        if let Some(reading) = battery() {
            return Some(reading.device(key, name, "mouse", false));
        }
        if link == DaLink::NoReply {
            return None;
        }
    }
    // A positive link with a missed level is still connected. Let the
    // monitor attach a timestamped last reading without recording it again.
    Some(Device {
        key,
        name: name.into(),
        kind: "mouse".into(),
        via: super::WIRELESS.into(),
        connected: link != DaLink::Offline,
        asleep: link == DaLink::Unconfirmed,
        detail: if link == DaLink::Offline {
            "接收器在线，未连接到鼠标。设备可能已休眠。".into()
        } else {
            String::new()
        },
        ..Device::default()
    })
}

impl Family {
    pub fn supports(self, input: u16, output: u16, feature: u16) -> bool {
        if self == Rongyuan {
            return feature == 65;
        }
        if matches!(self, BeiyingFeature(_)) {
            return (10..=1024).contains(&feature);
        }
        input >= 8 && output as usize >= self.request().len()
    }

    pub fn usage(self) -> (u16, u16) {
        match self {
            Da | Beiying => (0xFF02, 2),
            BeiyingFeature(_) => (0xff00, 1),
            King => (0xFF10, 16),
            Kc2 => (0xFFC1, 1),
            LdMs => (0xFFA0, 2),
            Yongjiaxin | Tjx => (0xFF01, 16),
            Weisheng => (0xFF1C, 0x92),
            ByKeyboard => (0xFF60, 0x61),
            Rongyuan => (0xFFFF, 2),
        }
    }

    fn request(self) -> Vec<u8> {
        match self {
            Da => da_request(4).to_vec(),
            BeiyingFeature(id) => {
                let mut r = vec![0; 521];
                r[..7].copy_from_slice(&[id, 0x87, 0, 0, 1, 0, 2]);
                r
            }
            King => vec![0x20, 0x11, 0, 1, 1, 0, 1, 0, 8],
            Kc2 => vec![0xB3, 6],
            LdMs => vec![0xA0, 2, 0x25],
            Yongjiaxin => vec![0, 0x55, 0x30],
            Tjx => vec![0xF0, 0x30, 2, 0, 2],
            Weisheng => vec![4, 0, 0, 0x1A, 6, 0, 0, 0],
            Beiying => {
                let mut req = vec![0; 20];
                req[..3].copy_from_slice(&[19, 0x4A, 1]);
                req[19] = sum(&req[..19]);
                req
            }
            ByKeyboard => {
                let mut req = vec![0; 64];
                req[..5].copy_from_slice(&[9, 0x87, 0, 0, 1]);
                req[63] = !sum(&req[..63]);
                req
            }
            Rongyuan => vec![0, 0x82, 0, 0, 0, 0, 0, 0, !0x82],
        }
    }

    fn decode(self, r: &[u8]) -> Option<Reading> {
        // hidapi removes only the zero ID on input. Feature reports retain it.
        match (self, r) {
            (Da, [8, 4, _, _, _, 1..=16, pct, ch, hi, lo, ..]) if valid_da_reply(r, 4) => {
                Some(Reading::new(*pct, *ch == 1)?.voltage(u16::from_be_bytes([*hi, *lo])))
            }
            (King, [0x20, ..]) if r.len() >= 18 && r[8] == 8 => Reading::new(r[17], r[16] & 2 == 0),
            (Kc2, [0xB3 | 0xB5, 6, ..]) => Reading::new(*r.get(20)? & 0x7F, false),
            (LdMs, [0xA0, 2, 0x25, pct, ..]) => Reading::new(*pct, false),
            (LdMs, [0xA0, 0x50, a, b, ..]) => Reading::new(*r.get(8)?, *a == 0 && *b == 0),
            (Yongjiaxin, [0x55, 0x30, ..]) if r.len() >= 10 => Reading::new(r[8], r[9] == 1),
            (Tjx, [0xF0, 0x30, 2, _, 2..=254, ..]) if r.len() >= 10 => {
                Reading::new(r[8], r[9] == 1)
            }
            (Weisheng, [4, _, _, 0x1A, 0..=254, ..]) if r.len() >= 10 => Reading::new(r[8], false),
            (Beiying, [19, 0x4A, _, _, _, pct, ..]) => Reading::new(*pct, false),
            (BeiyingFeature(_), [6 | 9, ..]) if r.len() >= 10 && r[1..].iter().any(|v| *v != 0) => {
                Reading::new(r[9], false)
            }
            (ByKeyboard, [9, 0x87, 0, _, 1, 0, 2..=254, ..])
                if r.len() >= 64 && sum(&r[..64]) == 255 =>
            {
                Reading::new(r[7], r[8] & 0xF0 != 0)
            }
            (Rongyuan, [0, 0x82, pct, ..]) => Reading::new(*pct, false),
            (Rongyuan, [0, pct @ 1..=100, ..]) => Reading::new(*pct, false),
            _ => None,
        }
    }
}

impl Model {
    fn feature(&self, d: &HidDevice, req: &[u8], size: u16) -> Option<Reading> {
        let mut buf = vec![0; usize::from(size)];
        let mut receive = || {
            d.send_feature_report(req).ok()?;
            for i in 0..3 {
                thread::sleep(Duration::from_millis(if i == 0 { 100 } else { 60 }));
                buf.fill(0);
                buf[0] = req[0];
                let n = d.get_feature_report(&mut buf).ok()?;
                let got = buf.get(..n)?;
                // Some firmware echoes the GET instead of providing fresh data.
                if got.starts_with(&req[..req.len().min(n)]) {
                    continue;
                }
                if let Some(r) = self.family.decode(got) {
                    return Some(r);
                }
            }
            None
        };
        if let Some(r) = receive() {
            return Some(r);
        }
        if self.family != Rongyuan {
            return receive();
        }
        // Neon75 queues its response. Read status (F7), then consume the
        // queued device payload (FC) so the next scan gets a fresh reply.
        let queue = |op: u8| {
            let mut b = [0; 65];
            b[1] = op;
            b[8] = !op;
            b
        };
        d.send_feature_report(&queue(0xf7)).ok()?;
        thread::sleep(Duration::from_millis(150));
        buf.fill(0);
        let n = d.get_feature_report(&mut buf).ok()?;
        if n < 3 || buf[0] != 0 {
            return None;
        }
        let _ = d.send_feature_report(&queue(0xfc));
        thread::sleep(Duration::from_millis(30));
        if buf[1..n].iter().all(|v| *v == 0) {
            return None;
        }
        Reading::new(buf[2], false)
    }
    pub fn poll(&self, d: &HidDevice, info: &DeviceInfo) -> Option<Device> {
        let f = self.family;
        let req = f.request();
        let name = super::product(info, self.name);
        let display_name = if name.contains("Dragonfly") && !name.contains("Receiver") {
            name.as_str()
        } else {
            self.name
        };
        let key = format!(
            "vgn:{:04X}:{:04X}:{}",
            info.vendor_id(),
            info.product_id(),
            if matches!(f, BeiyingFeature(_)) {
                "beiying".into()
            } else {
                format!("{f:?}").to_ascii_lowercase()
            }
        );
        let battery = || {
            if matches!(f, Rongyuan | BeiyingFeature(_)) {
                self.feature(d, &req, super::lengths(info)?.2)
            } else {
                query(d, &req, 1000, |r| f.decode(r))
                    .or_else(|| query(d, &req, 900, |r| f.decode(r)))
            }
        };
        if self.receiver && f == Da {
            return da_receiver(key, display_name, da_link(d, 350), battery);
        }
        let reading = battery()?;
        let kind = match f {
            Tjx | Weisheng | Beiying | BeiyingFeature(_) | Rongyuan | ByKeyboard => "keyboard",
            _ => "mouse",
        };
        let mut s = reading.device(key, display_name, kind, false);
        if !self.receiver {
            s.via = if reading.charging && matches!(f, King | LdMs | Yongjiaxin) {
                super::CABLE
            } else {
                "USB"
            }
            .into();
        }
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn da_link_rechecks_only_negative_reports_and_never_counts_timeouts() {
        let up = Some(true);
        let down = Some(false);
        for (replies, expected) in [
            (vec![up], DaLink::Online),
            (vec![None], DaLink::NoReply),
            (vec![down, up], DaLink::Online),
            (vec![down, down, up], DaLink::Online),
            (vec![down, None, up], DaLink::Online),
            (vec![down, None, None], DaLink::Unconfirmed),
            (vec![down, None, down], DaLink::Offline),
            (vec![down, down, down], DaLink::Offline),
        ] {
            let mut script = replies.into_iter();
            let mut elapsed = 0;
            let actual = confirm_link(|delay| {
                elapsed += delay;
                script.next().expect("unexpected extra status request")
            });
            assert_eq!(actual, expected);
            assert_eq!(script.len(), 0);
            assert!(elapsed < 500);
        }
    }

    #[test]
    fn da_false_offline_recovers_in_one_poll_and_cached_levels_are_not_live() {
        let key = "vgn:test:da";
        let read = |link, pct: Option<u8>| {
            da_receiver(key.into(), "Mouse", link, || {
                assert!(link.allows_battery());
                pct.and_then(|p| Reading::new(p, false))
            })
        };
        let mut monitor = crate::monitor::Monitor::default();
        let mut replies = [false, true].into_iter();
        let recovered = confirm_link(|_| replies.next());
        let now = 1_760_000_000;
        monitor.accept(vec![read(recovered, Some(55)).unwrap()], now);
        assert!(monitor.devices[0].live());
        assert_eq!(monitor.tray_reading().0, Some(55));
        for (i, link) in [DaLink::Online, DaLink::Unconfirmed, DaLink::Offline]
            .into_iter()
            .enumerate()
        {
            let t = now + (i as i64 + 1) * 60;
            assert!(
                monitor
                    .accept(vec![read(link, None).unwrap()], t)
                    .is_empty()
            );
            let row = &monitor.devices[0];
            assert_eq!(row.connected, link != DaLink::Offline);
            assert!(!row.asleep);
            assert_eq!(
                monitor.needs_confirmation(crate::monitor::Feed::Standard),
                link == DaLink::Unconfirmed
            );
            assert_eq!(row.percent, 55);
            assert_eq!(row.cached_at, Some(now));
            assert!(!row.live());
            assert_eq!(monitor.tray_reading().0, None);
            assert_eq!(monitor.history.summary(row, t, 1).count, 1);
        }
        assert!(read(DaLink::NoReply, None).is_none());
        assert!(read(DaLink::NoReply, Some(0)).unwrap().live());
        monitor.accept(vec![read(DaLink::Online, Some(54)).unwrap()], now + 240);
        assert_eq!(monitor.tray_reading().0, Some(54));
    }

    #[test]
    #[ignore = "Requires an active, supported DA mouse and its USB receiver"]
    fn attached_da_receiver() {
        let api = super::super::HidApi::new().unwrap();
        for info in api.device_list() {
            let Some(m) = model(info.vendor_id(), info.product_id()) else {
                continue;
            };
            if !m.receiver
                || m.family != Da
                || m.family.usage() != (info.usage_page(), info.usage())
                || super::super::blocked(info)
            {
                continue;
            }
            let row = super::super::single(&api, info).expect("no receiver response");
            println!(
                "{} connected={} live={} percent={} mV={}",
                row.name,
                row.connected,
                row.live(),
                row.percent,
                row.millivolts
            );
            assert!(row.live());
            return;
        }
        panic!("no supported DA receiver found");
    }

    #[test]
    fn f2_master_plus_sleeping_receiver() {
        let mut r = [8, 3, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49];
        assert_eq!(online(&r), Some(false));
        r[6] = 1;
        assert_eq!(online(&r), None);
        r[16] -= 1;
        assert_eq!(online(&r), Some(true));
        assert_eq!(online(&r[..16]), None);
    }
    #[test]
    fn f2_master_plus_battery_reply() {
        let mut frame = [
            8, 4, 0, 0, 0, 2, 0x40, 0, 0x0F, 0x3C, 0, 0, 0, 0, 0, 0, 0xBC,
        ];
        assert_eq!(
            Da.decode(&frame),
            Some(Reading {
                percent: 64,
                charging: false,
                mv: 3900
            })
        );
        frame[6] = 10;
        assert!(Da.decode(&frame).is_none());
        assert!(Da.decode(&da_request(4)).is_none());
    }

    #[test]
    fn f2_master_and_da_protocol() {
        let m = model(0x3554, 0xFB56).unwrap();
        assert_eq!(m.name, "VGN F2 Master");
        assert_eq!(m.family.usage(), (0xFF02, 2));
        assert!(m.family.supports(17, 17, 0));
        assert!(!m.family.supports(17, 8, 0));
        assert_eq!(
            m.family.request(),
            [8, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49]
        );
        let mut r = [8, 4, 0, 0, 0, 4, 87, 1, 0x0F, 0xA0, 0, 0, 0, 0, 0, 0, 0];
        r[16] = 0x55u8.wrapping_sub(sum(&r[..16]));
        assert_eq!(
            Da.decode(&r),
            Some(Reading {
                percent: 87,
                charging: true,
                mv: 4000
            })
        );
        assert!(Da.decode(&r[..9]).is_none());
        r[1] = 3;
        assert!(Da.decode(&r).is_none());
        r[1] = 4;
        r[6] = 0xFF;
        assert!(Da.decode(&r).is_none());
        assert!(!model(0x3554, 0xFB57).unwrap().receiver);
    }
    #[test]
    fn wire_feature_and_queue_revisions() {
        let m = model(0x258a, 0x010c).unwrap();
        assert_eq!(m.family.usage(), (0xff00, 1));
        assert!(!m.receiver);
        assert_eq!(&m.family.request()[..7], &[6, 0x87, 0, 0, 1, 0, 2]);
        for id in [6, 9] {
            assert_eq!(
                m.family.decode(&[id, 0x87, 0, 0, 1, 0, 2, 0, 0, 83]),
                Reading::new(83, false)
            );
        }
        assert_eq!(Rongyuan.decode(&[0, 73, 0]), Reading::new(73, false));
        assert_eq!(Rongyuan.decode(&[0, 0x82, 66]), Reading::new(66, false));
    }

    #[test]
    fn keyboard_refusals_and_checksum() {
        assert!(
            Weisheng
                .decode(&[4, 0, 0, 26, 255, 0, 0, 0, 0, 0])
                .is_none()
        );
        let mut r = ByKeyboard.request();
        r[6] = 2;
        r[7] = 63;
        r[8] = 0x10;
        assert!(ByKeyboard.decode(&r).is_none());
        r[63] = !sum(&r[..63]);
        assert_eq!(ByKeyboard.decode(&r), Reading::new(63, true));
    }

    #[test]
    fn disjoint_families_and_offsets() {
        assert_eq!(
            Yongjiaxin.decode(&[0x55, 0x30, 0, 0, 0, 0, 0, 0, 41, 1]),
            Reading::new(41, true)
        );
        assert_eq!(LdMs.decode(&[0xA0, 2, 37, 82]), Reading::new(82, false));
        assert_eq!(
            Beiying.decode(&[19, 0x4A, 1, 2, 3, 77]),
            Reading::new(77, false)
        );
        assert!(Da.decode(&[19, 0x4A, 1, 2, 3, 77]).is_none());
        assert!(Rongyuan.decode(&[0; 65]).is_none());
    }
}
