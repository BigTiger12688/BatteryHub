//! Shared wire formats. IDs come from upstream vendor tables; product and
//! transport checks precede all HID traffic, including sibling collections.
mod ajazz;
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, mice, product, query,
    special::feature, vgn,
};
use std::{collections::BTreeMap, sync::Mutex, sync::mpsc::Sender, thread, time::Duration};

#[derive(PartialEq, Eq, Copy, Clone, Debug)]
enum Family {
    Rongyuan,
    DriverCore,
}
fn belongs(v: u16, p: u16, f: Family) -> bool {
    super::engine::snapshot()
        .shared
        .get(&super::engine::key((v, p)))
        == Some(&format!("{f:?}"))
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    super::engine::snapshot()
        .shared
        .contains_key(&super::engine::key((vid, pid)))
        || super::flow::adapter(vid, pid, "Shared")
        || matches!((vid,pid),
            (0x1915,0x723|0x725|0x727|0x72D|0x734)
            | (0x248A,0xFF30|0xFF31|0xFF4C|0xFF4E)
            | (0x7768,0x6434|0x6425)
            | (0x088D,0x62E)|(0x089D,0x62F)
            | (0x25A7,0xFA07..=0xFA0A|0xFA34|0xFA48..=0xFA4A|0xFA55|0xFA99|0xFA7B|0xFA7C|0xFA7E)
            | (0x372E,0x1014|0x1015|0x1028|0x1056|0x1026|0x1033|0x103D|0x1055|0x1027|0x1029|0x105E|0x108D|0x1019|0x102A|0x101F|0x1020|0x104F)
            | (0x373B,0x10D8|0x10EC|0x10F0|0x10F1|0x112D)
            | (0x320F,0x22A0)
            | (0x1D57,0xFA60|0xFA61|0xFA65|0xFA55|0x2155|0x2015)
            | (0xA8A4|0xA8A5,0x2255)|(0xA8A5,0x2266)
            | (0x0BDA,0xFFE0|0xFFE1|0xFFE5|0xFFF2|0xFFF1)
        )
}

fn sum(r: &[u8]) -> u8 {
    r.iter().copied().fold(0u8, u8::wrapping_add)
}

#[cfg(test)]
fn decode_slots(r: &[u8]) -> [Option<Reading>; 2] {
    let w = super::engine::report((0, 0), "Slots");
    [0, 1].map(|i| w.frames[i].decode(r))
}
fn slot_status(d: &HidDevice, len: usize, req: &[u8]) -> Option<Vec<u8>> {
    for n in 0..3 {
        if n != 0 {
            thread::sleep(Duration::from_millis(100));
        }
        if let Some(r) = feature(d, len, req, 20)
            && r.len() >= 7
            && r[2..7].iter().any(|&b| b != 0)
        {
            return Some(r);
        }
    }
    None
}

// 3151 docks can relay GET_INFO to the mouse. F6 selects an internal slot
// for the next read. Never change routing while a keyboard is connected.
fn mouse_id(d: &HidDevice, len: usize, status: &[u8]) -> Option<u32> {
    if len < 9 || !matches!(status, [0, _, _, 1..=100, 1..=255, 0, _, ..]) {
        return None;
    }
    let send = |msg: &[u8]| {
        let mut data = vec![0; len];
        data[..msg.len()].copy_from_slice(msg);
        d.send_feature_report(&data).ok()
    };
    let wait = |idx: usize| {
        for _ in 0..5 {
            thread::sleep(Duration::from_millis(100));
            let r = feature(d, len, &[0, 0xF7], 10)?;
            if *r.get(4)? == 0 || *r.get(5)? != 0 {
                return None;
            }
            if *r.get(idx)? == 1 {
                return Some(());
            }
        }
        None
    };
    send(&[0, 0xF6, 5])?;
    wait(6)?;
    send(&[0, 0x8F, 0, 0, 0, 0, 0, 0, 0x70])?;
    wait(1)?;
    let result = feature(d, len, &[0, 0xFC], 10)?;
    if result.get(1) != Some(&0x8F) {
        return None;
    }
    let n = u32::from_le_bytes(result.get(2..6)?.try_into().ok()?);
    (!matches!(n, 0 | u32::MAX)).then_some(n)
}

fn slot_name(v: u16, p: u16, kind: &str, raw: &str, model: Option<u32>, asked: bool) -> String {
    let brand = raw
        .split_whitespace()
        .filter(|word| {
            !matches!(
                word.to_ascii_lowercase().as_str(),
                "2.4g"
                    | "2.4ghz"
                    | "8k"
                    | "4k"
                    | "2k"
                    | "1k"
                    | "receiver"
                    | "wireless"
                    | "dongle"
                    | "usb"
                    | "keyboard"
                    | "mouse"
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    let lower = raw.to_ascii_lowercase();
    match (v, p, kind) {
        (0x3151, 0x5038, "keyboard") => return "MonsGeek keyboard".into(),
        (0x3151, 0x5006, "keyboard") if lower.contains("akko") => return "Akko Air 01".into(),
        (0x3151, _, "mouse") => match model {
            Some(1754 | 3767) => return "AJAZZ AJ159 PRO".into(),
            Some(1755 | 3346 | 3806) => return "AJAZZ AJ159 APEX".into(),
            Some(3407) => return "AJAZZ AJ159P MC PRO".into(),
            Some(1851 | 3766) => return "AJAZZ AJ179 PRO".into(),
            Some(1852 | 3849) => return "AJAZZ AJ179 APEX".into(),
            Some(3441) => return "AJAZZ AJ179P MC PRO".into(),
            _ if p == 0x402D && (brand.is_empty() || lower.contains("attack shark")) => {
                return "Attack Shark R3".into();
            }
            _ => (),
        },
        _ => (),
    }
    if !raw.is_empty()
        && !["receiver", "dongle", "2.4g"]
            .iter()
            .any(|s| lower.contains(s))
    {
        raw.into()
    } else if brand.is_empty() || (asked && kind == "mouse") {
        format!("Wireless {kind}")
    } else {
        format!("{brand} wireless {kind}")
    }
}

pub(super) fn poll_slots(api: &HidApi, tx: &Sender<Device>) {
    ajazz::poll(api, tx);
    static PREVIOUS: Mutex<BTreeMap<String, (Option<u32>, u8)>> = Mutex::new(BTreeMap::new());
    let mut seen = BTreeMap::new();
    for c in api.device_list() {
        let (v, p) = (c.vendor_id(), c.product_id());
        if !belongs(v, p, Family::Rongyuan)
            || vgn::model(v, p).is_some()
            || super::blocked(c)
            || (c.interface_number(), c.usage_page(), c.usage()) != (2, 0xFFFF, 2)
        {
            continue;
        }
        let Some((_, _, len @ 7..=128)) = lengths(c) else {
            continue;
        };
        let Ok(d) = c.open_device(api) else { continue };
        let w = super::engine::report((v, p), "Slots");
        let Some(r) = slot_status(&d, usize::from(len), &w.request) else {
            continue;
        };
        let [keyboard, mouse] = [0, 1].map(|i| w.frames[i].decode(&r));
        let path = super::opaque(c.path().to_bytes());
        let (mut model, mut tries) = (None, 0);
        if v == 0x3151 && mouse.is_some() {
            if let Ok(cache) = PREVIOUS.lock() {
                (model, tries) = cache.get(&path).copied().unwrap_or_default();
            }
            if model.is_none() && r[4] != 0 && tries < 3 && len >= 9 {
                model = mouse_id(&d, usize::from(len), &r);
                tries += 1;
            }
            seen.insert(path.clone(), (model, tries));
        }
        for (kind, level) in [("keyboard", keyboard), ("mouse", mouse)] {
            let Some(level) = level else {
                continue;
            };
            let name = slot_name(v, p, kind, &product(c, ""), model, tries > 0);
            if tx
                .send(
                    level
                        .device(
                            format!("rongyuan:{v:04X}:{p:04X}:{kind}:{path}"),
                            &name,
                            kind,
                            false,
                        )
                        .with_product((v, p)),
                )
                .is_err()
            {
                return;
            }
        }
    }
    if let Ok(mut cache) = PREVIOUS.lock() {
        *cache = seen;
    }
}

// A8A5:2255 is shared with keyboards. Only select a known mouse wire
// format on positive identification, never by probing an unknown receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MouseProtocol {
    Standard,
    Extended,
}

pub(super) fn mouse_protocol(name: &str) -> Option<MouseProtocol> {
    let name = name.trim().to_ascii_lowercase();
    if name == "mchose g7" {
        Some(MouseProtocol::Extended)
    } else if ["ajazz", "aj139", "mouse"].iter().any(|s| name.contains(s)) {
        Some(MouseProtocol::Standard)
    } else {
        None
    }
}

fn extended_battery(report: &[u8]) -> Option<Reading> {
    // Some HID backends preserve the zero report ID.
    match report.strip_prefix(&[0]).unwrap_or(report) {
        [
            0xAA,
            0x30,
            0xA5,
            _,
            0x0A,
            1,
            1,
            1,
            pct @ 0..=100,
            charge @ 0..=1,
            ..,
        ] => Reading::new(*pct, *charge == 1),
        _ => None,
    }
}

pub(super) fn poll(api: &HidApi, c: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let (vid, pid) = (c.vendor_id(), c.product_id());
    let (i, o, f) = lengths(c)?;
    let iface = c.interface_number();
    let open = || c.open_device(api).ok();
    let mut wired = false;
    let key = format!("hid:{vid:04X}:{pid:04X}");
    let mut name = product(c, "Wireless mouse");
    let level = match (vid, pid, usage) {
        (0xA8A5, 0x2255, (0xFF01, 16))
            if mouse_protocol(&name) == Some(MouseProtocol::Extended) =>
        {
            if (iface, i, o) != (2, 65, 65) {
                return None;
            }
            let mut request = [0; 65];
            request[..9].copy_from_slice(&[0, 0x55, 0x30, 0xA5, 0x0B, 0x2E, 1, 1, 1]);
            query(&open()?, &request, 700, extended_battery)?
        }
        (0xA8A4 | 0xA8A5, _, (0xFF01, 16)) if i >= 65 && o >= 65 => {
            wired = vid == 0xA8A4;
            let d = open()?;
            let ask = |q: &[u8]| {
                query(&d, q, 700, |r| match r {
                    [0xAA, 0x30, _, _, _, _, _, _, pct @ 0..=100, charge, ..] => {
                        Reading::new(*pct, *charge != 0)
                    }
                    _ => None,
                })
            };
            ask(&[0, 0x55, 0x30, 0xA5, 0x2E, 0x2E])
                .or_else(|| ask(&[0, 0x55, 0x30, 0xA5, 11, 0x2E, 1, 1]))?
        }
        (0x0BDA, _, (page, _)) if iface == 4 && page >= 0xFF00 && o >= 21 && i >= 21 => {
            name = "Motospeed X6".into();
            let w = super::engine::report((vid, pid), "Motospeed");
            query(
                &open()?,
                &w.request,
                super::engine::timeout((vid, pid), 1000),
                |r| w.decode(r),
            )?
        }
        (_, _, (0xFFFF, 0)) if belongs(vid, pid, Family::DriverCore) && f == 65 => {
            mice::driver_core_for(&open()?, false, (vid, pid))?
        }
        _ => return None,
    };
    let mut device = level.device(key, &name, "mouse", wired);
    if vid == 0xA8A5 && level.percent == 0 {
        device.connected = false;
        device.percent = -1;
    }
    if matches!(vid, 0x088D | 0x089D) && level.charging {
        device.percent = -1;
    }
    Some(device)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_id_routes_known_products_and_replays_extended_reports() {
        assert_eq!(
            mouse_protocol("  MCHOSE G7 "),
            Some(MouseProtocol::Extended)
        );
        assert_eq!(mouse_protocol("AJ139"), Some(MouseProtocol::Standard));
        for name in ["VGN N87", "MCHOSE G75", "USB Receiver", ""] {
            assert_eq!(mouse_protocol(name), None);
        }
        for (seq, pct) in [(0x60, 83), (0x61, 84)] {
            let mut r = [0, 0xAA, 0x30, 0xA5, seq, 10, 1, 1, 1, pct, 0];
            for frame in [&r[..], &r[1..]] {
                let level = extended_battery(frame).unwrap();
                assert_eq!((level.percent, level.charging), (pct, false));
            }
            assert!(extended_battery(&r[..10]).is_none());
            r[9] = 101;
            assert!(extended_battery(&r).is_none());
            r[9] = pct;
            r[5] = 11;
            assert!(extended_battery(&r).is_none());
        }
    }
    #[test]
    fn rongyuan_dual_slot_without_ghosts() {
        assert_eq!(
            slot_name(0x3151, 0x5007, "mouse", "AJAZZ 2.4G 8K", Some(1755), true),
            "AJAZZ AJ159 APEX"
        );
        assert_eq!(
            slot_name(0x3151, 0x402D, "mouse", "AJAZZ 2.4G 8K", None, false),
            "AJAZZ wireless mouse"
        );
        assert_eq!(
            slot_name(0x3151, 0x5007, "mouse", "AJAZZ 2.4G 8K", Some(7), true),
            "Wireless mouse"
        );
        assert_eq!(
            slot_name(0x3151, 0x5038, "keyboard", "2.4G 8K", None, false),
            "MonsGeek keyboard"
        );
        assert_eq!(
            super::super::engine::snapshot()
                .shared
                .values()
                .filter(|f| f.as_str() == "Rongyuan")
                .count(),
            86
        );
        assert_eq!(super::super::engine::snapshot().shared.len(), 235);
        assert_eq!(
            decode_slots(&[0, 0xF7, 44, 66, 0, 0, 1]),
            [Reading::new(44, false), Reading::new(66, false)]
        );
        assert_eq!(decode_slots(&[0, 0xF7, 44, 66, 1, 1, 1]), [None, None]);
    }
}
