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
        (0x3710, 0x5406 | 0x5407 | 0x5501) => (Compx, "Pulsar 8K Gen.2", pid),
        (0x3710, 0x3510) => (Compx, "Pulsar X2N CrazyLight", pid),
        (0x35BB, 0xD3FA..=0xD3FD) => (Compx, "HECATE wireless mouse", 0xD3FB),
        (0x379A, 0x3328) => (Compx, "HATOR Quasar 3 PRO", pid),
        (0x379A, 0x0CEC) => (Compx, "HATOR Quasar 3 Ultra", pid),
        (0x379A, 0x3319) => (Compx, "HATOR Quasar 3 Ultima", pid),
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
        (0x33E4, 0x0017) => (DriverCore, "G-Wolves wireless mouse", pid),
        (0x33E4, 0x5407) => (DriverCore, "G-Wolves HTS Plus", 0x5417),
        (0x33E4, 0x5707) => (DriverCore, "G-Wolves HTX", 0x5717),
        (0x33E4, 0x5807) => (DriverCore, "G-Wolves HSK Pro", 0x5817),
        (0x33E4, 0x5907) => (DriverCore, "G-Wolves HSK Plus", 0x5917),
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
        (0x3710, Compx) => pid >> 12 != 5,
        (0x33E4, DriverCore) if matches!(pid, 0x5407 | 0x5707 | 0x5807 | 0x5907) => false,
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

type ProductId = (u16, u16);

// CID 87, product names and numeric IDs from upstream pulsar_models.h.
fn pulsar_name(cid: u8, mid: u8) -> Option<&'static str> {
    if cid != 87 {
        return None;
    }
    Some(match mid {
        1 | 2 | 3 | 4 | 5 | 6 | 9 | 10 | 12 | 13 | 14 | 15 | 16 | 43 | 44 | 82 | 85 | 86 | 95
        | 96 | 130 | 131 | 132 => "Pulsar X2 CrazyLight Mini",
        27 | 70 | 79 | 80 | 81 | 83 | 84 | 87 | 88 | 89 | 90 | 109 => "Pulsar X2 CrazyLight Medium",
        41 => "Pulsar X2 CrazyLight 5th Anniversary Edition",
        42 => "Pulsar X2 CrazyLight WildScape Desert Edition",
        139 | 146 => "Pulsar X2 CrazyLight 2 Mini",
        140 | 147 => "Pulsar X2 CrazyLight 2 Medium",
        23 | 24 | 97 | 117 => "Pulsar X2H CrazyLight Mini",
        29 | 76 | 98 | 119 => "Pulsar X2H CrazyLight Medium",
        25 | 26 | 105 => "Pulsar X2N CrazyLight Mini",
        77 | 78 | 106 => "Pulsar X2N CrazyLight Medium",
        126 => "Pulsar X2F CrazyLight",
        19 | 20 | 102 => "Pulsar X3 CrazyLight Mini",
        72 | 73 | 103 => "Pulsar X3 CrazyLight Medium",
        21 | 22 => "Pulsar X3 LHD CrazyLight Mini",
        74 | 75 | 104 => "Pulsar X3 LHD CrazyLight Medium",
        17 | 18 | 116 => "Pulsar Xlite CrazyLight Mini",
        34 | 71 | 118 => "Pulsar Xlite CrazyLight Medium",
        28 => "Pulsar X2 Mini By You XS-1",
        30 => "Pulsar X2H Medium By You XS-1",
        31 => "Pulsar X2A Medium By You XS-1",
        32 => "Pulsar X2A Mini By You XS-1",
        33 => "Pulsar Xlite Mini By You XS-1",
        35 => "Pulsar Xlite Large By You XS-1",
        36 | 67 => "Pulsar Lab. X2F",
        91 | 127 | 128 | 129 => "Pulsar eS FS-1",
        101 => "Pulsar Feinmann F01",
        7 | 8 | 37 | 40 => "Pulsar TenZ",
        107 | 123 => "Pulsar TenZ 2.0",
        110 | 122 => "Pulsar TenZ Signature Edition 2.0",
        68 | 69 | 100 => "Pulsar ZywOo The Chosen Mouse Gen.2",
        133..=136 => "Pulsar ZywOo The Chosen Mouse Gen.3",
        38 => "Pulsar JV-X",
        39 => "Pulsar Susanto-X",
        112 | 120 | 124 | 125 => "Pulsar Susanto-X 2.0",
        92 => "Pulsar BUZZ-X",
        93 => "Pulsar STA-X",
        94 => "Pulsar CARPE-X",
        99 => "Pulsar Jinggg-X",
        11 | 45 | 46 | 47 | 48 | 49 | 50 | 51 | 52 | 53 | 54 | 55 | 56 | 57 | 58 | 59 | 60 | 61
        | 62 | 63 | 64 | 65 | 66 => "Pulsar X VSPO!",
        _ => return None,
    })
}

fn paired_pulsar(d: &HidDevice, pid: u16, awake: bool) -> Option<&'static str> {
    #[derive(Default)]
    struct Pairing {
        silent: bool,
        name: Option<&'static str>,
    }
    static KNOWN: Mutex<BTreeMap<u16, Pairing>> = Mutex::new(BTreeMap::new());
    let mut map = KNOWN.lock().ok()?;
    let pairing = map.entry(pid).or_default();
    if awake && !pairing.silent {
        match query(d, &vgn::da_request(0x10), 500, |r| {
            (vgn::valid_da_reply(r, 0x10) && r[5] >= 2).then(|| pulsar_name(r[6], r[7]))
        }) {
            Some(name) => pairing.name = name,
            None => pairing.silent = true,
        }
    }
    pairing.name
}

fn family_allowed(vid: u16, pid: u16, exp: bool) -> bool {
    if pid == 0xffff || pid == 0 {
        return false;
    }
    if let Some(m) = model(vid, pid) {
        return matches!(m.protocol, DriverCore | Compx)
            && matches!(
                vid,
                0x3554
                    | 0x373b
                    | 0x3770
                    | 0x33e4
                    | 0x3710
                    | 0x35bb
                    | 0x379a
                    | 0x258a
                    | 0x37b0
                    | 0x373e
                    | 0x36a7
            )
            && !(vid == 0x373e && matches!(pid, 9 | 10 | 0x38 | 0x39 | 0x66 | 0x67));
    }
    if (vid, pid) == (0x3554, 0xfb40) {
        return true;
    }
    exp && matches!(
        vid,
        0x3554 | 0x373b | 0x3770 | 0x33e4 | 0x3710 | 0x258a | 0x37b0 | 0x373e
    ) && !super::matched(vid, pid)
}

pub(super) fn family_candidate(vid: u16, pid: u16) -> bool {
    family_allowed(
        vid,
        pid,
        super::safety::EXPERIMENTAL.load(std::sync::atomic::Ordering::Acquire),
    )
}

fn permits_compx(vid: u16, pid: u16) -> bool {
    matches!(
        vid,
        0x3554 | 0x373b | 0x3770 | 0x33e4 | 0x3710 | 0x35bb | 0x379a
    ) && (vid != 0x35bb || matches!(pid, 0xd3fa..=0xd3fd))
        && (vid != 0x379a || matches!(pid, 0x3328 | 0xcec | 0x3319))
        && super::autodetect::NOT_COMPX
            .binary_search(&(u32::from(vid) << 16 | u32::from(pid)))
            .is_err()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Core {
    Glorious,
    Lamzu,
    Wl,
}
fn driver(vid: u16, pid: u16, usage: (u16, u16), len: u16) -> Option<Core> {
    match (vid, pid, usage, len) {
        (0x36a7, 0xa874, (0xffff, 0), 65) => Some(Core::Glorious),
        (0x36a7, 0xa874, _, _) => None,
        (0x36a7, _, (0xffff, _), 65..=4096) => Some(Core::Wl),
        (0x373e | 0x37b0, _, _, 65) => Some(Core::Lamzu),
        (0x258a | 0x3770 | 0x33e4, _, _, 65) => Some(Core::Glorious),
        _ => None,
    }
}

fn decode_core(proto: Core, r: &[u8], wired: bool) -> Option<Device> {
    let mut s = Device::default();
    match proto {
        Core::Glorious => {
            if r.len() < 9 || r[1] & 0xf0 != 0xa0 || r[6] != 0x83 {
                return None;
            }
            s.charging = wired || r[7] == 1;
            if r[1] == 0xa1 && r[8] <= 100 {
                s.percent = i32::from(r[8].max(1));
            } else {
                s.asleep = true;
            }
        }
        Core::Lamzu => {
            if r.len() < 10 {
                return None;
            }
            let p = r.strip_prefix(&[0]).unwrap_or(r);
            if p[0] != 0xa1 || p[3] != 2 || p[5] != 0x83 || p[7] > 100 {
                return None;
            }
            s.charging = p[6] == 1;
            s.connected = wired || p[7] != 0;
            if p[7] > 0 {
                s.percent = p[7].into();
            }
        }
        Core::Wl => {
            if r.len() < 9 || r[3..5] != [2, 2] || r[6] != 0x83 {
                return None;
            }
            match r[1] {
                0xa0 => s.asleep = true,
                0xa1 | 0xa2 if r[8] <= 100 => {
                    s.percent = r[8].into();
                    s.charging = r[7] == 1;
                }
                _ => return None,
            }
        }
    }
    Some(s)
}

fn core_status(d: &HidDevice, proto: Core, len: u16, vid: u16, wired: bool) -> Option<Device> {
    let mut req = vec![0; usize::from(len)];
    req[3..7].copy_from_slice(&[2, 2, 0, 0x83]);
    let wait = match (proto, vid) {
        (Core::Wl, _) => 60,
        (_, 0x258a) => 50,
        (_, 0x3770) => 200,
        _ => 100,
    };
    for attempt in 0..if proto == Core::Lamzu { 1 } else { 2 } {
        d.send_feature_report(&req).ok()?;
        for _ in 0..if proto == Core::Wl { 6 } else { 1 } {
            thread::sleep(Duration::from_millis(wait));
            let mut r = vec![0; usize::from(len)];
            let n = d.get_feature_report(&mut r).ok()?;
            let r = r.get(..n)?;
            if proto == Core::Wl
                && r.len() >= 9
                && (r[3..5] != [2, 2] || r[6] != 0x83 || !matches!(r[1], 0xa0..=0xa2))
            {
                continue;
            }
            let s = decode_core(proto, r, wired)?;
            if proto == Core::Glorious && r[1] == 0xa0 && attempt == 0 {
                thread::sleep(Duration::from_millis(400));
                break;
            }
            return Some(s);
        }
    }
    None
}

fn compx_status(d: &HidDevice) -> Option<Device> {
    let link = vgn::da_link(d, 500);
    if !link.allows_battery() {
        return Some(Device {
            connected: link != vgn::DaLink::Offline,
            asleep: link == vgn::DaLink::Unconfirmed,
            ..Device::default()
        });
    }
    let battery = query(d, &vgn::da_request(4), 500, |r| {
        (vgn::valid_da_reply(r, 4) && r[5] != 0).then(|| Device {
            percent: if r[6] <= 100 { i32::from(r[6]) } else { -1 },
            charging: r[7] != 0,
            millivolts: i32::from(u16::from_be_bytes([r[8], r[9]])),
            ..Device::default()
        })
    });
    battery.or_else(|| (link == vgn::DaLink::Online).then(Device::default))
}

type Collection<'a> = (&'a DeviceInfo, (u16, u16, u16));
fn compx_channel(id: ProductId, c: Collection<'_>, all: &[Collection<'_>]) -> bool {
    let (dev, (i, o, _)) = c;
    let usage = (dev.usage_page(), dev.usage());
    if id == (0x3554, 0xfb40) {
        // Shared BY keyboard PID. Only the IO mouse has BOTH of these pages.
        return dev.interface_number() == 1
            && usage == (0xff02, 2)
            && (i, o) == (17, 17)
            && all.iter().any(|(d, size)| {
                d.interface_number() == 1
                    && (d.usage_page(), d.usage()) == (0xff04, 2)
                    && *size == (0, 0, 8)
            });
    }
    (i, o) == (17, 17) || (usage.0 >= 0xff00 && i >= 17 && o >= 17)
}

fn display_name(name: &str) -> &str {
    [" Wireless Receiver", " Receiver", " Dongle", " 2.4G"]
        .into_iter()
        .fold(name, |s, suffix| {
            s.strip_suffix(suffix)
                .filter(|n| !n.is_empty())
                .unwrap_or(s)
        })
}

fn family_device(
    api: &HidApi,
    id: ProductId,
    all: &mut [Collection<'_>],
) -> Option<(Device, bool)> {
    let (vid, pid) = id;
    let known = model(vid, pid);
    let wired = known
        .as_ref()
        .map_or(vid == 0x3710 && pid >> 12 != 5, |m| m.wired);
    let (v, p) = known.as_ref().map_or(id, |m| m.canonical);
    let mut key = format!("mouse:{v:04X}:{p:04X}");
    let keyboard = all
        .iter()
        .filter(|(c, _)| (c.usage_page(), c.usage()) == (1, 6))
        .count();
    let mouse = all
        .iter()
        .any(|(c, _)| (c.usage_page(), c.usage()) == (1, 2));
    for compx in [false, true] {
        if compx && !permits_compx(vid, pid) {
            continue;
        }
        all.sort_by_key(|(c, _)| {
            if compx {
                (c.usage_page(), c.usage()) != (0xff02, 2)
            } else {
                c.usage() != 0
            }
        });
        for &(info, sizes) in all.iter() {
            let usage = (info.usage_page(), info.usage());
            let proto = driver(vid, pid, usage, sizes.2);
            if compx {
                if !compx_channel(id, (info, sizes), all) {
                    continue;
                }
            } else if proto.is_none() {
                continue;
            }
            let Ok(d) = info.open_device(api) else {
                continue;
            };
            let Some(mut s) = (if compx {
                compx_status(&d)
            } else {
                core_status(&d, proto?, sizes.2, vid, wired)
            }) else {
                continue;
            };
            let product = super::product(info, "");
            let fallback = match vid {
                0x33e4 => "G-Wolves wireless mouse",
                0x3770 => "Hitscan Hyperlight",
                0x37b0 | 0x373e => "LAMZU wireless mouse",
                _ if !product.is_empty() => display_name(&product),
                0x373b => "ATK wireless mouse",
                _ => "Wireless mouse",
            };
            let name = if vid == 0x3710 {
                paired_pulsar(&d, pid, s.connected && !s.asleep)
            } else {
                None
            };
            if let Some(model) = name {
                key = format!("mouse:pulsar:{}", super::opaque(model.as_bytes()));
            }
            s.name = name
                .or_else(|| known.as_ref().map(|m| m.name))
                .unwrap_or(fallback)
                .into();
            s.key = key;
            s.kind = if id != (0x3554, 0xfb40)
                && known.is_none()
                && (s.name.to_ascii_lowercase().contains("keyboard")
                    || keyboard >= 2
                    || (!mouse && keyboard == 1))
            {
                "keyboard"
            } else {
                "mouse"
            }
            .into();
            s.via = if wired { super::CABLE } else { super::WIRELESS }.into();
            s.grace_sec = if wired && !compx { 60 } else { 1800 };
            super::safety::detected(vid, pid);
            return Some((s, compx));
        }
    }
    None
}

type FamilyMap = BTreeMap<String, Device>;
fn hide_silent(live: &FamilyMap, off: &mut FamilyMap, last: &mut FamilyMap) {
    if live.is_empty() {
        off.clear();
        return;
    }
    for (key, s) in last.iter() {
        off.entry(key.clone()).or_insert_with(|| s.clone());
    }
    off.retain(|key, _| !live.contains_key(key));
    for s in off.values_mut() {
        s.connected = false;
        s.charging = false;
        s.percent = -1;
    }
    last.clone_from(live);
}

/// Group collections by product before querying so a receiver is asked only
/// once, on its preferred endpoint, even when it exposes several report pages.
pub(super) fn poll_families(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    static LAST: Mutex<FamilyMap> = Mutex::new(BTreeMap::new());
    let mut families: BTreeMap<ProductId, Vec<Collection<'_>>> = BTreeMap::new();
    for c in api.device_list() {
        let id = (c.vendor_id(), c.product_id());
        if !super::blocked(c)
            && family_candidate(id.0, id.1)
            && !super::custom::configured(id.0, id.1)
            && !matches!(c.bus_type(), hidapi::BusType::Bluetooth)
            && let Some(sz) = lengths(c)
        {
            families.entry(id).or_default().push((c, sz));
        }
    }
    let mut live = FamilyMap::new();
    let mut off = FamilyMap::new();
    for (id, mut all) in families {
        let Some((s, compx)) = family_device(api, id, &mut all) else {
            continue;
        };
        let s = s.with_product(id);
        if !compx {
            let _ = tx.send(s);
        } else if !s.connected {
            off.insert(s.key.clone(), s);
        } else if let Some(prev) = live
            .values_mut()
            .find(|prev| prev.name == s.name && prev.key != s.key)
        {
            prev.charging |= s.charging;
        } else {
            super::combine(&mut live, s);
        }
    }
    if let Ok(mut last) = LAST.lock() {
        hide_silent(&live, &mut off, &mut last);
    } else {
        off.clear();
    }
    for (_, s) in live.into_iter().chain(off) {
        let _ = tx.send(s);
    }
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let pid = info.product_id();
    if family_candidate(info.vendor_id(), pid) {
        return None;
    }
    let m = model(info.vendor_id(), pid)?;
    let (input, output, feature) = lengths(info)?;
    let open = || info.open_device(api).ok();
    let value = match (m.protocol, usage) {
        (Compx, (0xFF02, 2)) if input >= 17 && output >= 17 => {
            let d = open()?;
            if !m.wired && !vgn::da_link(&d, 500).allows_battery() {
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
            last.insert(pid, device.clone().with_product((info.vendor_id(), pid)));
        }
    }
    if m.protocol == BitMouse && pid == 0x124C {
        device.name = super::product(info, m.name);
    }
    if !m.wired && m.protocol == Thunderobot {
        device.via = "NearLink".into();
    }
    Some(device)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glorious_distinguishes_wake_and_empty_battery() {
        let mut r = [0, 0xa0, 0, 2, 2, 0, 0x83, 0, 0];
        let sleeping = decode_core(Core::Glorious, &r, false).unwrap();
        assert!(sleeping.asleep);
        assert_eq!(sleeping.percent, -1);
        r[1] = 0xa1;
        let cable = decode_core(Core::Glorious, &r, true).unwrap();
        assert_eq!(cable.percent, 1);
        assert!(cable.charging);
        r[6] = 0x84;
        assert!(decode_core(Core::Glorious, &r, true).is_none());
        assert_eq!(
            driver(0x258A, 0x2022, (0xff01, 1), 65),
            Some(Core::Glorious)
        );
        assert_eq!(driver(0x36a7, 0xa874, (0xffff, 1), 65), None);
    }
    #[test]
    fn lamzu_accepts_both_offsets_and_preserves_offline() {
        let mut r = [0, 0xa1, 0, 2, 2, 0, 0x83, 1, 0, 0, 0];
        assert!(!decode_core(Core::Lamzu, &r, false).unwrap().connected);
        let cable = decode_core(Core::Lamzu, &r, true).unwrap();
        assert!(cable.connected && cable.charging);
        assert_eq!(cable.percent, -1);
        r[8] = 87;
        for data in [&r[..], &r[1..]] {
            assert_eq!(decode_core(Core::Lamzu, data, false).unwrap().percent, 87);
        }
        r[1] = 0xa2;
        assert!(decode_core(Core::Lamzu, &r, false).is_none());
    }
    #[test]
    fn wlmouse_permits_vendor_usage_and_zero() {
        assert_eq!(driver(0x36a7, 0xa883, (0xffff, 1), 129), Some(Core::Wl));
        assert!(driver(0x36a7, 0xa883, (0xff00, 1), 65).is_none());
        let mut r = [0, 0xa2, 0, 2, 2, 0, 0x83, 0, 0];
        assert_eq!(decode_core(Core::Wl, &r, false).unwrap().percent, 0);
        r[1] = 0xa0;
        assert!(decode_core(Core::Wl, &r, false).unwrap().asleep);
        r[3] = 4;
        assert!(decode_core(Core::Wl, &r, false).is_none());
    }
    #[test]
    fn kysona_exclusions_and_model_ids() {
        for id in [
            (0x35bb, 0xa009),
            (0x373b, 0x1154),
            (0x3710, 0x2403),
            (0x379a, 0x1804),
            (0x3554, 0xfa09),
            (0x33e4, 0x3817),
        ] {
            assert!(!permits_compx(id.0, id.1));
        }
        assert!(permits_compx(0x33e4, 0x3519));
        assert!(family_allowed(0x3554, 0xfb40, false));
        assert!(!family_allowed(0x3554, 0xfffe, false));
        assert!(!family_allowed(0x3554, 0xffff, true));
        assert_eq!(pulsar_name(87, 77), Some("Pulsar X2N CrazyLight Medium"));
        assert_eq!(pulsar_name(87, 147), Some("Pulsar X2 CrazyLight 2 Medium"));
        assert!(pulsar_name(86, 77).is_none());
        assert!(pulsar_name(87, 0).is_none());
        assert_eq!(display_name("Kysona Wireless Receiver"), "Kysona");
    }
    #[test]
    fn sleeping_kysona_is_held_until_a_live_device_replaces_it() {
        let old = Device {
            key: "old".into(),
            percent: 81,
            charging: true,
            ..Device::default()
        };
        let mut last = FamilyMap::from([(old.key.clone(), old)]);
        let mut off = last.clone();
        hide_silent(&FamilyMap::new(), &mut off, &mut last);
        assert!(off.is_empty());
        let new = Device {
            key: "new".into(),
            ..Device::default()
        };
        hide_silent(
            &FamilyMap::from([(new.key.clone(), new)]),
            &mut off,
            &mut last,
        );
        assert!(!off["old"].connected && !off["old"].charging);
        assert_eq!(off["old"].percent, -1);
        assert!(last.contains_key("new"));
    }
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
