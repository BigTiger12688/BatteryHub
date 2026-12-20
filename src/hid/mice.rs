//! Several mouse brands share their supplier's protocol. Match products and
//! report layouts explicitly, since other products reuse these vendor IDs.
use super::{Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, query, read_until, vgn};
use std::{collections::BTreeMap, sync::Mutex};
use std::{thread, time::Duration};

static VAXEE: Mutex<BTreeMap<u16, Device>> = Mutex::new(BTreeMap::new());
pub(super) fn track_vaxee(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    if let Ok(mut last) = VAXEE.lock() {
        last.retain(|pid, device| {
            if api
                .device_list()
                .any(|c| c.vendor_id() == 0x3057 && c.product_id() == *pid && !super::blocked(c))
            {
                return true;
            }
            if !super::ignored(0x3057, *pid) {
                device.connected = false;
                device.charging = false;
                device.percent = -1;
                let _ = tx.send(device.clone());
            }
            false
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Protocol {
    Compx,
    BitMouse,
    Holtek,
    DriverCore,
    Vaxee,
    Thunderobot,
}
use Protocol::*;

struct Model {
    protocol: Protocol,
    name: &'static str,
    canonical: (u16, u16),
    wired: bool,
}

fn model(vid: u16, pid: u16) -> Option<Model> {
    let (protocol, name, rx) = match (vid, pid) {
        (0x046A, 0x0330) => (Compx, "Cherry XTRFY wireless mouse", pid),
        (0x3299, 0x00A7) => (Compx, "ENDORFY LIV Plus Wireless", pid),
        (0x1B1C, 0x2B2A) => (Compx, "Corsair Sabre V2 Pro Ultralight", pid),
        (0x1B1C, 0x2B34) => (Compx, "Corsair Sabre V2 Pro Wireless MG", pid),
        (0x3554, 0xF58A | 0xF58C) => (Compx, "VXE Dragonfly R1", 0xF58A),
        (0x3554, 0xF58E) => (Compx, "VXE Dragonfly R1", pid),
        (0x3554, 0xF505 | 0xF506) => (Compx, "VXE Dragonfly R1 4K", 0xF505),
        (0x373B, 0x1272) => (Compx, "VXE Dragonfly R1 Pro", 0xF58A),
        (0x373B, 0x1085) | (0x3554, 0xF58F) => (Compx, "VXE Dragonfly R1 SE+", 0x1085),
        (0x373B, 0x103F | 0x104D) => (Compx, "VXE Mad R", 0x104D),
        (0x3554, 0xF55D | 0xF55E) => (Compx, "Redragon wireless mouse", 0xF55D),
        (0x3554, 0xF5D5) => (Compx, "Redragon wireless mouse", pid),
        (0x3554, 0xFB43 | 0xFB44) => (Compx, "Attack Shark R11 Ultra", 0xFB44),
        (0x3770, 0x0200) => (Compx, "Hitscan Hyperlight", pid),
        (0x3710, 0x5406) => (Compx, "Pulsar 8K Gen.2", pid),
        (0x35BB, 0xD3FA..=0xD3FD) => (Compx, "HECATE wireless mouse", 0xD3FB),
        (0x379A, 0x3328 | 0x0CEC | 0x3319) => (Compx, "HATOR Quasar 3", pid),
        (0x373B, 0x1216 | 0x124C) => (BitMouse, "ATK / VXE NK mouse", 0x1216),
        (0x373B, 0x124F | 0x1154) => (BitMouse, "ATK Zero", 0x124F),
        (0x373B, 0x1155) => (BitMouse, "ATK Zero", 0x124F),
        (0x373B, 0x1178) => (Holtek, "ATK 8K Nano mouse", pid),
        (0x369B, 0x0024 | 0x0114 | 0x0134) => (Thunderobot, "Thunderobot ML903", pid),
        (0x3057, 0x1002) => (Vaxee, "VAXEE wireless mouse", pid),
        (0x3057, 0x2001) => (Vaxee, "VAXEE 4K Wireless", pid),
        (0x3057, 0x2002) => (Vaxee, "VAXEE 8K Wireless", pid),
        (0x3057, 0x1011) => (Vaxee, "ZYGEN NP-01S V2 Wireless", pid),
        (0x3057, 0x1013..=0x1015) => (Vaxee, "VAXEE wireless mouse", pid),
        (0x373E, 0x0009 | 0x000A) => (DriverCore, "Arbiter Studio Akitsu", 0x000A),
        (0x373E, 0x0038 | 0x0039) => (DriverCore, "Arbiter Studio Akitsu 3950", 0x0039),
        (0x373E, 0x0066 | 0x0067) => (DriverCore, "Arbiter Studio Akitsu Medium", 0x0067),
        (0x36A7, 0xA856) => (DriverCore, "WLMouse Beast X V2", pid),
        (0x36A7, 0xA866 | 0xA867) => (DriverCore, "WLMouse mouse", pid),
        (0x36A7, 0xA860 | 0xA861) => (DriverCore, "WLMouse Beast G", 0xA860),
        (0x36A7, 0xA868 | 0xA869) => (DriverCore, "WLMouse Beast X Mini Pro", 0xA868),
        (0x36A7, 0xA870 | 0xA871) => (DriverCore, "WLMouse Beast X Pro", 0xA870),
        (0x36A7, 0xA874) => (DriverCore, "WLMouse YING", pid),
        (0x36A7, 0xA878 | 0xA879) => (DriverCore, "WLMouse Sword X 8K", 0xA878),
        (0x36A7, 0xA880) => (DriverCore, "WLMouse Beast MAX", pid),
        (0x36A7, 0xA882) => (DriverCore, "WLMouse 1K", pid),
        (0x36A7, 0xA883 | 0xA884) => (DriverCore, "WLMouse Beast X 8K", 0xA883),
        (0x36A7, 0xA885 | 0xA886) => (DriverCore, "WLMouse Beast X Mini", 0xA885),
        (0x258A, 0x2022 | 0x2011) => (DriverCore, "Glorious Model O Wireless", 0x2022),
        (0x258A, 0x2023 | 0x2012) => (DriverCore, "Glorious Model D Wireless", 0x2023),
        (0x258A, 0x2024 | 0x2013) => (DriverCore, "Glorious Model O- Wireless", 0x2024),
        (0x258A, 0x2025 | 0x2014) => (DriverCore, "Glorious Model D- Wireless", 0x2025),
        (0x258A, 0x2033) => (DriverCore, "Glorious Model O 2 Wireless", pid),
        (0x258A, 0x2034 | 0x2036 | 0x201A) => (DriverCore, "Glorious Model D 2 PRO", 0x2034),
        (0x3770, 0x0136) => (DriverCore, "Hitscan Hyperlight X", pid),
        (0x3770, 0x0194) => (DriverCore, "Hitscan Hyperlight N", pid),
        (0x3770, 0x0300 | 0xF101 | 0xF301) => (DriverCore, "Hitscan Hyperlight", pid),
        (0x33E4, 0x3808 | 0x3817) => (DriverCore, "G-Wolves HTM Plus", 0x3817),
        (0x33E4, 0x6808 | 0x6817) => (DriverCore, "G-Wolves HSK Pro 2.0", 0x6817),
        (0x33E4, 0x5608 | 0x5617 | 0x5618 | 0x5619) => (DriverCore, "G-Wolves HTXU", 0x5617),
        (0x33E4, 0x3608 | 0x3617 | 0x3619) => (DriverCore, "G-Wolves Fenrir Pro", 0x3617),
        (0x33E4, 0x3908 | 0x3917) => (DriverCore, "G-Wolves VUK", 0x3917),
        (0x33E4, 0x7904 | 0x7913) => (DriverCore, "G-Wolves HT-S2", 0x7913),
        (0x33E4, 0x3708 | 0x3717) => (DriverCore, "G-Wolves Fenrir Max", 0x3717),
        (0x33E4, 0x5308 | 0x5317) => (DriverCore, "G-Wolves HTS Ultra", 0x5317),
        (0x33E4, 0x7704 | 0x7713) => (DriverCore, "G-Wolves HTR", 0x7713),
        (0x33E4, 0x3508 | 0x3517) => (DriverCore, "G-Wolves Fenrir", 0x3517),
        (0x33E4, 0x7908 | 0x7917) => (DriverCore, "G-Wolves HT-S2 Pro", 0x7917),
        (0x33E4, 0x5808 | 0x5817) => (DriverCore, "G-Wolves HSK Pro", 0x5817),
        (0x33E4, 0x2708 | 0x2717 | 0x2719) => (DriverCore, "G-Wolves HTX Mini", 0x2717),
        (0x33E4, 0x5408 | 0x5417 | 0x5418 | 0x5419) => (DriverCore, "G-Wolves HTS Plus", 0x5417),
        (0x33E4, 0x5708 | 0x5717) => (DriverCore, "G-Wolves HTX", 0x5717),
        (0x33E4, 0x5908 | 0x5917) => (DriverCore, "G-Wolves HSK Plus", 0x5917),
        (0x33E4, 0x7204 | 0x7203) => (DriverCore, "G-Wolves HSK Lite", 0x7203),
        (0x33E4, 0x7708 | 0x7717) => (DriverCore, "G-Wolves HTR Pro", 0x7717),
        (0x33E4, 0x5804 | 0x5803) => (DriverCore, "G-Wolves HSK Pro ACE", 0x5803),
        (0x33E4, 0x5404 | 0x5403) => (DriverCore, "G-Wolves HTS Plus ACE", 0x5403),
        (0x33E4, 0x5704 | 0x5703) => (DriverCore, "G-Wolves HTX ACE", 0x5703),
        (0x33E4, 0x5904 | 0x5903) => (DriverCore, "G-Wolves HSK Plus ACE", 0x5903),
        (0x33E4, 0x4718 | 0x4719) => (DriverCore, "G-Wolves Lycan", 0x4718),
        (0x33E4, 0x4219) => (DriverCore, "G-Wolves WARG", 0x4219),
        (0x33E4, 0x5219) => (DriverCore, "G-Wolves HTS Plus Pro", 0x5219),
        (0x33E4, 0x3519) => (DriverCore, "G-Wolves Fenrir Asym", 0x3519),
        (0x33E4, 0x2619) => (DriverCore, "G-Wolves HTX Mini Asym", 0x2619),
        (0x33E4, 0x1619) => (DriverCore, "G-Wolves Fenrir Max Asym", 0x1619),
        (0x33E4, 0x2119) => (DriverCore, "G-Wolves VUK Mini", 0x2119),
        (0x373E, 0x001C..=0x001E) => (DriverCore, "LAMZU Maya X", 0x001D),
        (0x373E, 0x0016) => (DriverCore, "LAMZU Maya X V2", pid),
        (0x37B0, 0x001F) => (DriverCore, "LAMZU Maya X V2", 0x0016),
        (0x37B0, 0x0030 | 0x0032 | 0x0040) => (DriverCore, "LAMZU Thorn V2", 0x0032),
        (0x37B0, 0x003E | 0x003F) => (DriverCore, "LAMZU Atlantis Mini", 0x003F),
        (0x37B0, 0x002C | 0x0052) => (DriverCore, "LAMZU Maya M", 0x002C),
        (0x37B0, 0x003A | 0x003B | 0x0044) => (DriverCore, "LAMZU Maya X", 0x003B),
        (0x37B0, 0x003C | 0x0050) => (DriverCore, "LAMZU Maya", 0x003C),
        (0x37B0, 0x0042 | 0x0056) => (DriverCore, "LAMZU Orcus", 0x0042),
        (0x37B0, 0x0046 | 0x0054) => (DriverCore, "LAMZU Mini", 0x0054),
        (0x37B0, 0x0034 | 0x0038) => (DriverCore, "LAMZU wireless mouse", pid),
        (0x37B0, 0x0005 | 0x000B | 0x000C) => (DriverCore, "LAMZU Tachi", 0x000B),
        (0x37B0, 0x001C | 0x001E) => (DriverCore, "LAMZU Tachi Lite", 0x001E),
        (0x37B0, 0x0009 | 0x000F | 0x0010) => (DriverCore, "LAMZU Inca", 0x000F),
        (0x37B0, 0x0011 | 0x0013 | 0x0015) => (DriverCore, "LAMZU Maya", 0x0013),
        (0x37B0, 0x0007 | 0x000D | 0x000E) => (DriverCore, "LAMZU Paro", 0x000D),
        (0x37B0, 0x0017 | 0x0019 | 0x001B) => (DriverCore, "LAMZU Thorn", 0x0019),
        (0x37B0, 0x0021 | 0x0003 | 0x0023) => (DriverCore, "LAMZU Thorn V2", 0x0023),
        (0x37B0, 0x0025 | 0x0027) => (DriverCore, "LAMZU Atlantis OG Champion", 0x0027),
        (0x37B0, 0x0028 | 0x002A | 0x002B) => (DriverCore, "LAMZU Atlantis Mini", 0x002A),
        _ => return None,
    };
    let rx_vid = match (vid, pid) {
        (0x37B0, 0x001F) => 0x373E,
        (0x373B, 0x1272) => 0x3554,
        (0x3554, 0xF58F) => 0x373B,
        _ => vid,
    };
    let wired = match (vid, protocol) {
        (0x3057, Vaxee) => (0x1011..=0x1015).contains(&pid),
        (0x373E, DriverCore) if (0x001C..=0x001E).contains(&pid) => pid == 0x001C,
        (0x37B0, DriverCore) => matches!(
            pid,
            5 | 7
                | 9
                | 0x11
                | 0x17
                | 0x1C
                | 0x1F
                | 0x21
                | 0x25
                | 0x28
                | 0x2C
                | 0x30
                | 0x34
                | 0x38
                | 0x3A
                | 0x3C
                | 0x3E
                | 0x40
                | 0x42
                | 0x44
                | 0x46
                | 0x50
                | 0x52
                | 0x56
        ),
        (0x373B, BitMouse) => matches!(pid, 0x1154 | 0x124C),
        (0x36A7, DriverCore) if matches!(pid, 0xA866 | 0xA867) => true,
        (0x3770, DriverCore) => matches!(pid, 0x0136 | 0x0194),
        (0x258A, DriverCore) => matches!(pid, 0x2011..=0x2014 | 0x201A),
        (0x33E4, DriverCore) => matches!(
            pid,
            0x1619
                | 0x2119
                | 0x2619
                | 0x2708
                | 0x2719
                | 0x3508
                | 0x3519
                | 0x3608
                | 0x3619
                | 0x3708
                | 0x3808
                | 0x3908
                | 0x4219
                | 0x4718
                | 0x4719
                | 0x5219
                | 0x5308
                | 0x5404
                | 0x5408
                | 0x5418
                | 0x5419
                | 0x5608
                | 0x5618
                | 0x5619
                | 0x5704
                | 0x5708
                | 0x5804
                | 0x5808
                | 0x5904
                | 0x5908
                | 0x6808
                | 0x7204
                | 0x7704
                | 0x7708
                | 0x7904
                | 0x7908
        ),
        _ => rx != pid,
    };
    Some(Model {
        protocol,
        name,
        canonical: (rx_vid, rx),
        wired,
    })
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    model(vid, pid).is_some()
}

pub(super) fn compx_battery(r: &[u8]) -> Option<Reading> {
    if !vgn::valid_da_reply(r, 4) || r[5] == 0 {
        return None;
    }
    Some(Reading::new(r[6], r[7] != 0)?.voltage(u16::from_be_bytes([r[8], r[9]])))
}

fn bit_request(command: u8, zero: bool, cable: bool) -> [u8; 8] {
    let mut q = [8, 0, 0x72, 2, 0, u8::from(!zero || !cable), command, 1];
    q[1] = if zero {
        0x7D
    } else {
        q[2..].iter().copied().fold(0u8, u8::wrapping_add)
    };
    q
}

pub(super) fn bitmouse(d: &HidDevice, pid: u16, wired: bool) -> Option<Reading> {
    let zero = !matches!(pid, 0x1216 | 0x124C);
    let ask = |command| {
        query(d, &bit_request(command, zero, wired), 700, |r| match r {
            [8, 0x72, status, _, _, cmd, n, value, ..]
                if *cmd == command && *status != 255 && (!zero || (*status == 0 && *n == 1)) =>
            {
                Some(*value)
            }
            _ => None,
        })
    };
    let level = ask(7)?;
    if level > 100 || (level == 0 && !zero) {
        return None;
    }
    let charging = if zero {
        wired && ask(8) == Some(2)
    } else {
        wired || ask(0x0F) == Some(1)
    };
    Reading::new(level, charging)
}

fn driver_core_reading(r: &[u8], wired: bool) -> Option<Reading> {
    let p = r.strip_prefix(&[0]).unwrap_or(r);
    match p {
        [0xA1 | 0xA2, _, _, 2, _, 0x83, charging, pct, ..] if *pct > 0 || wired => {
            Reading::new(*pct, *charging == 1)
        }
        _ => None,
    }
}

pub(super) fn driver_core(d: &HidDevice, wired: bool) -> Option<Reading> {
    d.send_feature_report(&[0, 0, 0, 2, 2, 0, 0x83]).ok()?;
    for wait in [100, 60, 60] {
        thread::sleep(Duration::from_millis(wait));
        let mut r = [0u8; 65];
        let len = d.get_feature_report(&mut r).ok()?;
        if let Some(value) = driver_core_reading(r.get(..len)?, wired) {
            return Some(value);
        }
    }
    None
}

fn vaxee(d: &HidDevice) -> Option<Reading> {
    let ask = |command| {
        d.send_feature_report(&[0x0E, 0xA5, command, 1, 1]).ok()?;
        thread::sleep(Duration::from_millis(100));
        let mut r = [0; 64];
        r[0] = 0x0E;
        let size = d.get_feature_report(&mut r).ok()?;
        (size >= 6 && r[0..3] == [0x0E, 0xA5, command] && r[4] == 1).then_some(r[5])
    };
    let level = (0..2).find_map(|_| ask(0x0B).filter(|&v| v <= 20))?;
    Reading::new(level * 5, ask(0x10).is_some_and(|state| state != 0))
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    let m = model(info.vendor_id(), pid)?;
    let (input, output, feature) = lengths(info)?;
    let open = || info.open_device(api).ok();
    let value = match (m.protocol, usage) {
        (Compx, (0xFF02, 2)) if input >= 17 && output >= 17 => {
            let d = open()?;
            if !m.wired && query(&d, &vgn::da_request(3), 500, vgn::online) == Some(false) {
                return None;
            }
            query(&d, &vgn::da_request(4), 500, compx_battery)?
        }
        (BitMouse, (0xFF05, 1))
            if (input, output) == (64, 64)
                || (matches!(pid, 0x1216 | 0x124C) && input >= 8 && output >= 64) =>
        {
            bitmouse(&open()?, pid, m.wired)?
        }
        (Holtek, (0xFF10, 1)) if input >= 11 && (9..=128).contains(&feature) => {
            let d = open()?;
            d.send_feature_report(&[0, 0x82]).ok()?;
            read_until(&d, 700, |r| {
                if r.len() < 10 || r[0] != 0x82 || r[9] == 0 || r[8] & 0x7F == 0 {
                    return None;
                }
                Reading::new(r[8] & 0x7F, r[8] & 0x80 != 0)
            })?
        }
        (DriverCore, (0xFFFF, 0)) if feature == 65 => driver_core(&open()?, m.wired)?,
        (Vaxee, (0xFF05, 1)) if feature == 64 => vaxee(&open()?)?,
        (Thunderobot, (0xFFA0, 2)) if input == 64 && output == 64 => {
            query(&open()?, &[0xA0, 2], 1000, |r| {
                if r.len() != 64 || !r.starts_with(&[0xA1, 2]) || r[20..22] != [2, 37] {
                    return None;
                }
                Reading::new(r[22], false)
            })?
        }
        _ => return None,
    };
    let (vid, rx) = m.canonical;
    let mut device = value.device(
        format!("mouse:{vid:04X}:{rx:04X}"),
        m.name,
        "mouse",
        m.wired,
    );
    if m.protocol == Vaxee {
        device.grace_sec = 1800;
        if let Ok(mut last) = VAXEE.lock() {
            last.insert(pid, device.clone());
        }
    }
    if m.protocol == BitMouse && pid == 0x124C {
        device.name = super::product(info, m.name);
    }
    if !m.wired && m.protocol == Thunderobot {
        device.via = "NearLink receiver".into();
    }
    Some(device)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compx_cherry_xtrfy_capture() {
        // Upstream cherry.cpp, XTRFY 1K receiver.
        let mut r = [
            8, 4, 0, 0, 0, 2, 0x5F, 0, 0x0F, 0xF4, 0, 0, 0, 0, 0, 0, 0xE5,
        ];
        assert_eq!(
            compx_battery(&r),
            Some(Reading {
                percent: 95,
                charging: false,
                mv: 4084
            })
        );
        r[6] = 10;
        assert!(compx_battery(&r).is_none());
        assert!(compx_battery(&vgn::da_request(4)).is_none());
        assert!(compx_battery(&r[..6]).is_none());
    }
    #[test]
    fn dongle_and_cable_have_one_identity() {
        for (v1, p1, v2, p2) in [
            (0x3554, 0xF58A, 0x373B, 0x1272),
            (0x373B, 0x1085, 0x3554, 0xF58F),
            (0x36A7, 0xA868, 0x36A7, 0xA869),
            (0x373B, 0x1216, 0x373B, 0x124C),
            (0x373B, 0x1155, 0x373B, 0x1154),
            (0x373E, 0x0016, 0x37B0, 0x001F),
            (0x33E4, 0x5417, 0x33E4, 0x5419),
        ] {
            let rx = model(v1, p1).unwrap();
            let cable = model(v2, p2).unwrap();
            assert_eq!(rx.canonical, cable.canonical);
            assert!(!rx.wired && cable.wired);
        }
        assert!(!matched(0x3554, 0xFA09)); // keyboard, same VID
        assert!(!matched(0x35BB, 0xA009)); // headset, same collection
    }
    #[test]
    fn driver_core_rejects_echo_and_sleeping_receiver() {
        for status in [0, 0xA0, 0xA4] {
            assert!(driver_core_reading(&[0, status, 0, 2, 2, 0, 0x83, 0, 0], false).is_none());
        }
        assert_eq!(
            driver_core_reading(&[0, 0xA1, 0, 2, 2, 0, 0x83, 1, 50], false),
            Reading::new(50, true)
        );
        assert!(driver_core_reading(&[0xA1, 0, 2, 2, 0, 0x83, 0, 0], false).is_none());
    }
    #[test]
    fn bitmouse_read_requests_are_model_specific() {
        assert_eq!(bit_request(7, false, false), [8, 0x7D, 0x72, 2, 0, 1, 7, 1]);
        assert_eq!(
            bit_request(15, false, false),
            [8, 0x85, 0x72, 2, 0, 1, 15, 1]
        );
        assert_eq!(bit_request(8, true, true), [8, 0x7D, 0x72, 2, 0, 0, 8, 1]);
    }
}
