//! The 108 VHUB 4.0.11 product IDs and report layouts in upstream
//! vgn_table.inc and vgn_protocol.cpp. No generic vendor probes.

use super::{Device, DeviceInfo, HidDevice, Reading, query};
use std::{thread, time::Duration};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize, PartialOrd, Ord,
)]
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
    name: String,
    receiver: bool,
}

pub(super) fn model(vid: u16, pid: u16) -> Option<Model> {
    let binding = super::models::lookup(vid, pid)?;
    let super::models::Driver::Vgn { family, receiver } = binding.driver else {
        return None;
    };
    Some(Model {
        name: binding.name.clone(),
        family,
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

pub(super) fn online(r: &[u8]) -> Option<bool> {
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
        radio_silent: link == DaLink::Offline,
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
    pub(super) fn kind(self) -> &'static str {
        match self {
            Tjx | Weisheng | Beiying | BeiyingFeature(_) | Rongyuan | ByKeyboard => "keyboard",
            _ => "mouse",
        }
    }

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
            Da => (0xFF02, 2),
            BeiyingFeature(_) => (0xff00, 1),
            King | Kc2 | LdMs | Yongjiaxin | Tjx | Weisheng | Beiying => {
                super::models::wire(self).collection
            }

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
            King | Kc2 | LdMs | Yongjiaxin | Tjx | Weisheng | Beiying => {
                super::models::wire(self).request.clone()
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

    pub(super) fn decode(self, r: &[u8]) -> Option<Reading> {
        // hidapi removes only the zero ID on input. Feature reports retain it.
        match (self, r) {
            (Da, [8, 4, _, _, _, 1..=16, pct, ch, hi, lo, ..]) if valid_da_reply(r, 4) => {
                Some(Reading::new(*pct, *ch == 1)?.voltage(u16::from_be_bytes([*hi, *lo])))
            }
            (King | Kc2 | LdMs | Yongjiaxin | Tjx | Weisheng | Beiying, _) => {
                super::models::wire(self).decode(r)
            }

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
        let name = super::product(info, &self.name);
        let display_name = if name.contains("Dragonfly") && !name.contains("Receiver") {
            name.as_str()
        } else {
            self.name.as_str()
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
        let mut s = reading.device(key, display_name, f.kind(), false);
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
                full: None,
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
                full: None,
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

    // Golden generated by b6b027e. Includes the HID collection, exact output
    // bytes, all truncations, and all single-byte mutations of each variant.
    #[test]
    fn migrated_protocols_keep_the_original_wire_behavior() {
        use sha2::{Digest, Sha256};

        let cases: &[(Family, &[u8])] = &[
            (
                King,
                &[32, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 2, 74],
            ),
            (
                Kc2,
                &[
                    179, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 211,
                ],
            ),
            (
                Kc2,
                &[
                    181, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                ],
            ),
            (LdMs, &[160, 2, 37, 67]),
            (LdMs, &[160, 80, 0, 0, 0, 0, 0, 0, 75]),
            (Yongjiaxin, &[85, 48, 0, 0, 0, 0, 0, 0, 73, 1]),
            (Tjx, &[240, 48, 2, 0, 2, 0, 0, 0, 88, 1]),
            (Weisheng, &[4, 0, 0, 26, 6, 0, 0, 0, 99, 0]),
            (Beiying, &[19, 74, 1, 0, 0, 30]),
        ];
        let mut results = Vec::new();
        for &(family, seed) in cases {
            let (page, usage) = family.usage();
            results.extend(page.to_be_bytes());
            results.extend(usage.to_be_bytes());
            results.extend(family.request());
            let mut check = |packet: &[u8]| {
                results.extend(
                    family
                        .decode(packet)
                        .map_or([255, 0], |r| [r.percent, r.charging as u8]),
                );
            };
            for n in 0..=seed.len() {
                check(&seed[..n]);
            }
            for i in 0..seed.len() {
                let mut packet = seed.to_vec();
                for value in 0..=255 {
                    packet[i] = value;
                    check(&packet);
                }
            }
        }
        assert_eq!(
            format!("{:x}", Sha256::digest(results)),
            "0f5ec28c779535d7afa1da98fd817f27615bcc2cdd0223ac2ffcc7170ae30073"
        );
    }
}
