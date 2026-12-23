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

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize, PartialOrd, Ord,
)]
pub(super) enum Protocol {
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
    name: String,
    canonical: (u16, u16),
    wired: bool,
}

fn model(vid: u16, pid: u16) -> Option<Model> {
    let binding = super::models::lookup(vid, pid)?;
    let super::models::Driver::Mouse {
        protocol,
        canonical,
        wired,
    } = binding.driver
    else {
        return None;
    };
    Some(Model {
        name: binding.name.clone(),
        protocol,
        canonical,
        wired,
    })
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    model(vid, pid).is_some()
}

pub(super) fn compx_battery(r: &[u8]) -> Option<Reading> {
    super::engine::report((0, 0), "Compx").decode(r)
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

#[cfg(test)]
fn driver_core_reading(r: &[u8], wired: bool) -> Option<Reading> {
    let w = super::engine::report((0, 0), "Core");
    w.decode(r.strip_prefix(&[0]).unwrap_or(r))
        .filter(|v| v.percent > 0 || wired)
}
pub(super) fn driver_core(d: &HidDevice, wired: bool) -> Option<Reading> {
    driver_core_for(d, wired, (0, 0))
}
pub(super) fn driver_core_for(d: &HidDevice, wired: bool, id: ProductId) -> Option<Reading> {
    let w = super::engine::report(id, "Core");
    d.send_feature_report(&w.request).ok()?;
    for wait in [100, 60, 60] {
        thread::sleep(Duration::from_millis(wait));
        let mut r = [0; 65];
        let len = d.get_feature_report(&mut r).ok()?;
        let r = r.get(..len)?;
        if let Some(v) = w
            .decode(r.strip_prefix(&[0]).unwrap_or(r))
            .filter(|v| v.percent > 0 || wired)
        {
            return Some(v);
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

fn core_status(d: &HidDevice, proto: Core, len: u16, id: ProductId, wired: bool) -> Option<Device> {
    let mut req = vec![0; usize::from(len)];
    let vid = id.0;
    let w = super::engine::report(id, "Core");
    req.get_mut(..w.request.len())?.copy_from_slice(&w.request);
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
            let mut s = decode_core(proto, r, wired)?;
            if s.percent >= 0 {
                let p = if proto == Core::Lamzu {
                    r.strip_prefix(&[0]).unwrap_or(r)
                } else {
                    r.get(1..)?
                };
                let frame = w.frames.first()?;
                let v = frame.fields(p)?;
                s.percent = i32::from(if proto == Core::Glorious {
                    v.percent.max(1)
                } else {
                    v.percent
                });
                s.charging = v.charging || proto == Core::Glorious && wired;
            }
            if proto == Core::Glorious && r[1] == 0xa0 && attempt == 0 {
                thread::sleep(Duration::from_millis(400));
                break;
            }
            return Some(s);
        }
    }
    None
}

fn compx_status(d: &HidDevice, id: ProductId) -> Option<Device> {
    let link = vgn::da_link(d, 500);
    if !link.allows_battery() {
        return Some(Device {
            connected: link != vgn::DaLink::Offline,
            radio_silent: link == vgn::DaLink::Offline,
            asleep: link == vgn::DaLink::Unconfirmed,
            ..Device::default()
        });
    }
    let w = super::engine::report(id, "Compx");
    let battery = query(d, &w.request, super::engine::timeout(id, 500), |r| {
        if let Some(v) = w.decode(r) {
            return Some(Device {
                percent: v.percent.into(),
                charging: v.charging,
                millivolts: v.mv.into(),
                ..Device::default()
            });
        }
        (vgn::valid_da_reply(r, 4) && r[5] != 0 && r[6] > 100).then(|| Device {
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
                compx_status(&d, id)
            } else {
                core_status(&d, proto?, sizes.2, id, wired)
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
                .or_else(|| known.as_ref().map(|m| m.name.as_str()))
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
    let id = (info.vendor_id(), pid);
    let value = match (m.protocol, usage) {
        (Compx, (0xFF02, 2)) if input >= 17 && output >= 17 => {
            let d = open()?;
            if !m.wired && !vgn::da_link(&d, 500).allows_battery() {
                return None;
            }
            let w = super::engine::report(id, "Compx");
            query(&d, &w.request, super::engine::timeout(id, 500), |r| {
                w.decode(r)
            })?
        }
        (BitMouse, (0xFF05, 1))
            if (input, output) == (64, 64)
                || (matches!(pid, 0x1216 | 0x124C) && input >= 8 && output >= 64) =>
        {
            bitmouse(&open()?, pid, m.wired)?
        }
        (Holtek, (0xFF10, 1)) if input >= 11 && (9..=128).contains(&feature) => {
            let d = open()?;
            let w = super::engine::report(id, "Holtek");
            d.send_feature_report(&w.request).ok()?;
            read_until(&d, super::engine::timeout(id, 700), |r| w.decode(r))?
        }
        (DriverCore, (0xFFFF, 0)) if feature == 65 => driver_core_for(&open()?, m.wired, id)?,
        (Vaxee, (0xFF05, 1)) if feature == 64 => vaxee(&open()?)?,
        (Thunderobot, (0xFFA0, 2)) if input == 64 && output == 64 => {
            let w = super::engine::report(id, "Thunderobot");
            query(
                &open()?,
                &w.request,
                super::engine::timeout(id, 1000),
                |r| w.decode(r),
            )?
        }
        _ => return None,
    };
    let (vid, rx) = m.canonical;
    let mut device = value.device(
        format!("mouse:{vid:04X}:{rx:04X}"),
        &m.name,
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
        device.name = super::product(info, &m.name);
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
                full: None,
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
