//! Fixed status reports from upstream coolermaster.cpp, nzxt.cpp, akko.cpp,
//! ajazz_ak992.cpp and mchose_g3.cpp. No generic probing by packet length.
use super::super::{Reading, lengths, query};
use crate::Device;
use hidapi::{DeviceInfo, HidApi};
use std::sync::atomic::{AtomicU16, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Protocol {
    CoolerMaster,
    Nzxt,
    Akko,
    Ajazz,
    Mchose,
}

fn protocol(vid: u16, pid: u16) -> Option<Protocol> {
    Some(match (vid, pid) {
        (0x2516, 0x01b7 | 0x0169 | 0x0167) => Protocol::CoolerMaster,
        (0x1e71, 0x2101 | 0x2129) => Protocol::Nzxt,
        (0x38ee, 0x000c | 0x000f) => Protocol::Akko,
        (0x320f, 0x50c3) => Protocol::Ajazz,
        (0x3837, 0x4245 | 0x418c) => Protocol::Mchose,
        _ => return None,
    })
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    protocol(vid, pid).is_some()
}

impl Protocol {
    fn accepts(
        self,
        usage: (u16, u16),
        iface: i32,
        (input, output, feature): (u16, u16, u16),
    ) -> bool {
        match self {
            Self::CoolerMaster => iface == 3 && usage.0 == 0xff0a && input >= 13 && output >= 4,
            Self::Nzxt => usage == (0xffca, 1) && input >= 27 && matches!(output, 64 | 65),
            Self::Akko => usage == (0xff1c, 0x92) && input == 64 && output == 64,
            Self::Ajazz => {
                usage == (0xff1c, 0x92) && iface == 1 && (input, output, feature) == (64, 64, 0)
            }
            Self::Mchose => usage == (0xff01, 0x10) && input >= 65 && output >= 65,
        }
    }

    fn request(self, output: u16) -> Vec<u8> {
        static SEQ: AtomicU16 = AtomicU16::new(1);
        match self {
            Self::CoolerMaster => vec![0, 0x46, 0x81, 0],
            Self::Nzxt => {
                let command = [0, 0x4e, 2, 0x81, 0, 0xb0];
                command[usize::from(output == 64)..].to_vec()
            }
            // Sum of the zero-padded payload bytes 3..64, little endian.
            Self::Akko => vec![4, 0x72, 0, 0x1a, 3, 0, 0, 0x55],
            Self::Ajazz => {
                let [lo, hi] = SEQ.fetch_add(1, Ordering::Relaxed).to_le_bytes();
                vec![4, lo, hi, 0x1a]
            }
            Self::Mchose => vec![0, 0x55, 0x30, 0xa5, 0x0b, 0x2e, 1, 1, 1, 0, 0],
        }
    }

    fn parse(self, pid: u16, command: &[u8], r: &[u8]) -> Option<Device> {
        let (key, name, battery, wired) = match self {
            Self::CoolerMaster if r.len() >= 13 && r.starts_with(&[0x47, 0x81]) && r[10] > 0 => {
                let (key, name) = match (pid, r[2]) {
                    (0x0169, _) | (0x01b7, 0x50) => ("coolermaster:0169", "Cooler Master MM712"),
                    (0x0167, _) | (0x01b7, 0x70) => ("coolermaster:0167", "Cooler Master MM731"),
                    _ => return None,
                };
                (key, name, Reading::new(r[10], r[11] != 0)?, r[12] == 0)
            }
            Self::Nzxt if r.len() >= 27 && r.starts_with(&[0x4e, 2, 0x97]) => {
                let percent = u16::from_le_bytes([r[17], r[18]]);
                let mv = u16::from_be_bytes([r[8], r[9]]);
                let mut value = Reading::new(u8::try_from(percent).ok()?, r[22] & 1 != 0)?;
                if (3000..=4500).contains(&mv) {
                    value = value.voltage(mv);
                }
                ("nzxt:2101", "NZXT Lift Elite", value, pid == 0x2129)
            }
            Self::Akko if r.len() >= 10 && r[0] == 4 && r[3] == 0x1a => {
                let (key, name) = if pid == 0x000c {
                    ("akko:38ee:000c", "Akko V9 Dash Pro")
                } else {
                    ("akko:38ee:000f", "Akko Dash V9 Ultra")
                };
                (key, name, Reading::new(r[8], r[9] != 0)?, false)
            }
            Self::Ajazz
                if r.len() >= 10 && r.starts_with(command) && r[5..7] == [0, 0] && r[9] <= 2 =>
            {
                (
                    "ajazz:320f:50c3",
                    "AJAZZ AK992",
                    Reading::new(r[8], r[9] != 0)?,
                    false,
                )
            }
            Self::Mchose if r.len() >= 10 && r.starts_with(&[0xaa, 0x30]) && r[8] != 0 => (
                "mchose:g3v2",
                "MCHOSE G3 V2",
                Reading::new(r[8], r[9] == 1)?,
                pid == 0x418c,
            ),
            _ => return None,
        };
        let kind = if self == Self::Ajazz {
            "keyboard"
        } else {
            "mouse"
        };
        Some(battery.device(key.into(), name, kind, wired))
    }
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    let protocol = protocol(info.vendor_id(), pid)?;
    let caps = lengths(info)?;
    if !protocol.accepts(usage, info.interface_number(), caps) {
        return None;
    }
    let command = protocol.request(caps.1);
    let d = info.open_device(api).ok()?;
    query(&d, &command, 800, |r| protocol.parse(pid, &command, r))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_numbered_and_unnumbered_nzxt_reports() {
        let p = Protocol::Nzxt;
        assert_eq!(p.request(64), &p.request(65)[1..]);
        let mut r = [0; 27];
        r[..3].copy_from_slice(&[0x4e, 2, 0x97]);
        r[8..10].copy_from_slice(&3988u16.to_be_bytes());
        r[17] = 81;
        r[22] = 1;
        let d = p.parse(0x2101, &p.request(64), &r).unwrap();
        assert_eq!(d.percent, 81);
        assert!(d.charging);
        assert_eq!(d.millivolts, 3988);
        r[18] = 1;
        assert!(p.parse(0x2101, &p.request(64), &r).is_none());
    }
    #[test]
    fn akko_and_ajazz_have_distinct_packet_checks() {
        let command = Protocol::Akko.request(64);
        assert_eq!(command[1], command[3..].iter().sum::<u8>());
        let cmd = Protocol::Ajazz.request(64);
        let mut r = [0; 10];
        r[..4].copy_from_slice(&cmd);
        r[8] = 80;
        assert_eq!(
            Protocol::Ajazz.parse(0x50c3, &cmd, &r).unwrap().kind,
            "keyboard"
        );
        r[2] ^= 1;
        assert!(Protocol::Ajazz.parse(0x50c3, &cmd, &r).is_none());
        assert!(!Protocol::Ajazz.accepts((0xff1c, 0x92), 1, (64, 64, 64)));
    }
    #[test]
    fn reject_short_or_unavailable_mouse_readings() {
        let p = Protocol::Mchose;
        assert!(p.parse(0x4245, &[], &[0xaa, 0x30]).is_none());
        assert!(
            p.parse(0x4245, &[], &[0xaa, 0x30, 0, 0, 0, 0, 0, 0, 0, 0])
                .is_none()
        );
        let d = p
            .parse(0x418c, &[], &[0xaa, 0x30, 0, 0, 0, 0, 0, 0, 74, 1])
            .unwrap();
        assert_eq!(d.percent, 74);
        assert!(d.charging);
        assert_eq!(d.via, "USB cable");
    }
}
