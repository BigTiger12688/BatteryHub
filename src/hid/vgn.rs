//! Receiver IDs and report layouts from BatteryHub's vgn_table.inc and
//! vgn_protocol.cpp. VGN VHUB only provides battery on the wireless link.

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
    ByKeyboard,
    Rongyuan,
}

use Family::*;

pub(super) struct Model {
    pub family: Family,
    name: &'static str,
}

pub(super) fn model(vid: u16, pid: u16) -> Option<Model> {
    let (family, name) = match (vid, pid) {
        (0x258A, 0x024F) => (Beiying, "VGN V98pro V3"),
        (0x258A, 0x027B) => (Beiying, "VGN V87 V2"),
        (0x258A, 0x027F) => (Beiying, "VGN V98pro V3"),
        (0x3151, 0x5055) => (Rongyuan, "VGN Neon75 Extreme"),
        (0x3554, 0xF503) => (Da, "VGN mouse"),
        (0x3554, 0xF50B) => (Da, "VGN mouse"),
        (0x3554, 0xFB3E) => (Da, "VGN Y2 Ultra"),
        (0x3554, 0xFB49) => (Da, "VGN USB Receiver"),
        (0x3554, 0xFB4A) => (Da, "UFO Pro"),
        (0x3554, 0xFB4B) => (Da, "UFO Ultra"),
        (0x3554, 0xFB50) => (Da, "VGN F1 SE"),
        (0x3554, 0xFB52) => (Da, "VGN Y2 Master"),
        (0x3554, 0xFB54) => (Da, "VGN Y2 Pro Max"),
        (0x3554, 0xFB56) => (Da, "VGN F2 Master"),
        (0x3554, 0xFB58) => (Da, "VGN USB Receiver"),
        (0x372E, 0x10AD) => (King, "VGN Dragonfly King"),
        (0x373B, 0x1029) => (Weisheng, "VGN S87"),
        (0x391D, 0x102D) => (Da, "Dragonfly F2 MasterGT"),
        (0x391D, 0x1039) => (Da, "Dragonfly 3 MINI SE+"),
        (0x391D, 0x1A01) => (Yongjiaxin, "VGN Dragonfly3 SE"),
        (0x391D, 0x1A03) => (Yongjiaxin, "VGN Dragonfly3 Pro"),
        (0x391D, 0x1A05) => (Da, "VGN USB Receiver"),
        (0x391D, 0x1A09) => (Yongjiaxin, "2.4G Wireless Mouse"),
        (0x391D, 0x1A0A) => (Yongjiaxin, "2.4G Wireless Mouse"),
        (0x391D, 0x1A14) => (Yongjiaxin, "2.4G Wireless Mouse"),
        (0x391D, 0x1A16) => (Yongjiaxin, "2.4G Wireless Mouse"),
        (0x391D, 0x1A18) => (LdMs, "Dragonfly F1 V2 Extreme"),
        (0x391D, 0x1A1A) => (Da, "Dragonfly 3 MasterGT"),
        (0x391D, 0x1A20) => (Kc2, "Dragonfly 3 Turbo"),
        (0x391D, 0x1A21) => (Kc2, "Dragonfly 3 Turbo+"),
        (0x391D, 0x1A22) => (Kc2, "Dragonfly F1 V5 Turbo"),
        (0x391D, 0x1A23) => (Kc2, "Dragonfly F1 V5 Turbo+"),
        (0x391D, 0x1A29) => (LdMs, "Falcon3 Extreme+"),
        (0x391D, 0x1A2A) => (LdMs, "Falcon3 Extreme"),
        (0x391D, 0x1A2F) => (Da, "Dragonfly Y2 V2 MasterGT"),
        (0x391D, 0x1A30) => (Da, "Dragonfly F2 Turbo"),
        (0x391D, 0x1A31) => (Da, "Dragonfly F2 Turbo+"),
        (0x391D, 0x1A32) => (Da, "Dragonfly F1 V2 SE+"),
        (0x391D, 0x1A35) => (Kc2, "Dragonfly 3 MINI Turbo"),
        (0x391D, 0x1A36) => (Kc2, "Dragonfly 3 MINI Turbo+"),
        (0x391D, 0x1A3B) => (Kc2, "Dragonfly F1 V5 Air Turbo"),
        (0x391D, 0x1A3C) => (Kc2, "Dragonfly F1 V5 Air Turbo+"),
        (0x391D, 0x1A3E) => (Kc2, "Dragonfly 3 RT+"),
        (0x391D, 0x2A01) => (Beiying, "VGN N75 V2"),
        (0x391D, 0x2A02) => (Beiying, "VGN V108"),
        (0x391D, 0x2A03) => (ByKeyboard, "VGN V98Pro V4 8K"),
        (0x391D, 0x2A04) => (ByKeyboard, "VGN V98Pro V4 1K"),
        (0x391D, 0x2A05) => (Rongyuan, "VGN Neon75 Air"),
        (0x391D, 0x2A07) => (Rongyuan, "VGN Neon75 Turbo"),
        (0x9981, 0x7002) => (King, "VGN Dragonfly King"),
        (0xA8A5, 0x2255) => (Tjx, "VGN N87"),
        _ => return None,
    };
    Some(Model { family, name })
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

pub(super) fn online(r: &[u8]) -> Option<bool> {
    if !valid_da_reply(r, 3) || r[5] == 0 || r[6] > 1 {
        return None;
    }
    Some(r[6] != 0)
}

impl Family {
    pub fn supports(self, input: u16, output: u16, feature: u16) -> bool {
        if self == Rongyuan {
            return feature == 65;
        }
        input >= 8 && output as usize >= self.request().len()
    }

    pub fn usage(self) -> (u16, u16) {
        match self {
            Da | Beiying => (0xFF02, 2),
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
            (ByKeyboard, [9, 0x87, 0, _, 1, 0, 2..=254, ..])
                if r.len() >= 64 && sum(&r[..64]) == 255 =>
            {
                Reading::new(r[7], r[8] & 0xF0 != 0)
            }
            // Ignore unconfirmed bare percentages, which could be a stale queue status.
            (Rongyuan, [0, 0x82, pct, ..]) => Reading::new(*pct, false),
            _ => None,
        }
    }
}

impl Model {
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
            format!("{f:?}").to_ascii_lowercase()
        );
        // The FF02 mouse receiver explicitly reports the wireless link
        // before the level. A missing reply alone is not a disconnect.
        if f == Da && query(d, &da_request(3), 350, online) == Some(false) {
            return Some(Device {
                key,
                name: display_name.into(),
                kind: "mouse".into(),
                via: super::WIRELESS.into(),
                connected: false,
                detail: "接收器在线，未连接到鼠标。设备可能已休眠。".into(),
                ..Device::default()
            });
        }
        let reading = if f == Rongyuan {
            d.send_feature_report(&req).ok()?;
            thread::sleep(Duration::from_millis(100));
            let mut buf = [0u8; 65];
            let n = d.get_feature_report(&mut buf).ok()?;
            f.decode(buf.get(..n)?)
        } else {
            query(d, &req, 1000, |r| f.decode(r)).or_else(|| {
                if f != Da {
                    return None;
                }
                query(d, &req, 900, |r| f.decode(r))
            })
        }?;
        let kind = match f {
            Tjx | Weisheng | Beiying | Rongyuan | ByKeyboard => "keyboard",
            _ => "mouse",
        };
        Some(reading.device(key, display_name, kind, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn f2_master_plus_sleeping_receiver_capture() {
        let mut r = [8, 3, 0, 0, 0, 1, 0, 8, 0x66, 0x49, 0, 0, 0, 0, 0, 0, 0x92];
        assert_eq!(online(&r), Some(false));
        r[6] = 1;
        assert_eq!(online(&r), None);
        r[16] -= 1;
        assert_eq!(online(&r), Some(true));
        assert_eq!(online(&r[..16]), None);
    }
    #[test]
    fn f2_master_plus_battery_capture() {
        let mut frame = [
            8, 4, 0, 0, 0, 2, 0x50, 0, 0x0F, 0xEC, 0, 0, 0, 0, 0, 0, 0xFC,
        ];
        assert_eq!(
            Da.decode(&frame),
            Some(Reading {
                percent: 80,
                charging: false,
                mv: 4076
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
        assert!(model(0x3554, 0xFB57).is_none());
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
