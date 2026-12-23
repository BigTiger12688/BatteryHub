//! Battery queries for known HID collections. Never open an arbitrary device to
//! guess a protocol. See README.md for transport assumptions and attribution.

mod autodetect;
mod boards;
pub mod custom;
mod dareu;
mod engine;
mod events;
mod flow;
mod flow_stream;
mod gaming;
mod headsets;
mod keyboards;
mod keychron;
mod logitech;
mod mice;
pub(crate) mod models;

mod power;
mod scheduled;
pub use power::{enable_power_events, power_events};
mod profile_policy;
mod rapoo;
mod receivers;
mod requests;
mod safety;
pub use requests::{RequestInterface, request_kind, request_match, support_candidates};
mod shared;
mod sound_pad;
mod special;
mod vendor;
mod vgn;

use crate::Device;
pub(crate) use headsets::{sony_body, sony_request};
use hidapi::{DeviceInfo, HidApi, HidDevice};
pub(crate) use scheduled::scheduled_key;
pub use scheduled::{poll_scheduled, receiver_interval};
fn blocked(info: &DeviceInfo) -> bool {
    let pair = (info.vendor_id(), info.product_id());
    safety::blocked(info) || custom::native::disabled(pair) || custom::replaced(pair)
}
pub(crate) use safety::detached;
pub use safety::{ignore, ignored, set_experimental, unsupported};
use std::{
    collections::BTreeMap,
    fmt::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const CABLE: &str = "USB cable";
pub(crate) const WIRELESS: &str = "2.4 GHz";
pub(crate) const WIRELESS_OR_USB: &str = "2.4 GHz / USB";

static CHANGED: AtomicBool = AtomicBool::new(false);

/// Coalesce multiple connection events until the next UI tick.
pub fn take_change() -> bool {
    CHANGED.swap(false, Ordering::AcqRel)
}

fn notify_change() {
    CHANGED.store(true, Ordering::Release);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reading {
    percent: u8,
    charging: bool,
    full: Option<bool>,
    mv: u16,
}

impl Reading {
    fn new(percent: u8, charging: bool) -> Option<Self> {
        (percent <= 100).then_some(Self {
            percent,
            charging,
            full: None,
            mv: 0,
        })
    }

    fn completed(mut self) -> Self {
        self.full = Some(true);
        self.charging = false;
        self
    }

    fn voltage(mut self, mv: u16) -> Self {
        self.mv = mv;
        self
    }

    fn device(self, key: String, name: &str, kind: &str, wired: bool) -> Device {
        Device {
            key,
            name: name.to_owned(),
            kind: kind.to_owned(),
            via: if wired { CABLE } else { WIRELESS }.into(),
            percent: self.percent.into(),
            millivolts: self.mv.into(),
            charging: self.charging,
            full_signal: self.full.is_some(),
            full: self.full.unwrap_or(false),
            grace_sec: if wired { 60 } else { 1800 },
            ..Device::default()
        }
    }
}

/// Skip unrelated status events without extending the reply deadline.
fn read_until<T>(
    d: &HidDevice,
    timeout_ms: u64,
    mut decode: impl FnMut(&[u8]) -> Option<T>,
) -> Option<T> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut frame = [0u8; 1024];
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        let size = d
            .read_timeout(&mut frame, left.as_millis().max(1) as i32)
            .ok()?;
        if size == 0 {
            return None;
        }
        if let Some(value) = decode(&frame[..size]) {
            return Some(value);
        }
    }
}

// Windows hidapi pads the output to the collection's longest report. A
// synchronous write can return Ok(0), which is still a successful submission.
fn query<T>(
    d: &HidDevice,
    request: &[u8],
    timeout_ms: u64,
    decode: impl Fn(&[u8]) -> Option<T>,
) -> Option<T> {
    d.write(request).ok()?;
    read_until(d, timeout_ms, decode)
}

fn product(info: &DeviceInfo, fallback: &str) -> String {
    let name = info.product_string().unwrap_or("").trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return fallback.to_owned();
    }
    name.chars().take(100).collect()
}

fn lengths(info: &DeviceInfo) -> Option<(u16, u16, u16)> {
    crate::windows_devices::hid_lengths(info.path().to_str().ok()?)
}

// Same non-secret FNV-1a identifier format as the generic Windows reader.
fn opaque(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf29ce484222325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}

pub(crate) fn matched(vid: u16, pid: u16) -> bool {
    custom::native::registered((vid, pid))
        || models::lookup(vid, pid).is_some()
        || scheduled::reserved(vid, pid)
        || vgn::model(vid, pid).is_some()
        || (vid == 0x3434 && keychron::known(pid))
        || (vid == 0x046D && logitech::known(pid))
        || vendor::matched(vid, pid)
        || mice::matched(vid, pid)
        || headsets::matched(vid, pid)
        || keyboards::matched(vid, pid)
        || dareu::matched(vid, pid)
        || rapoo::matched(vid, pid)
        || receivers::matched(vid, pid)
        || boards::matched(vid, pid)
        || gaming::matched(vid, pid)
        || shared::matched(vid, pid)
        || special::matched(vid, pid)
        || sound_pad::matched(vid, pid)
}

fn single(api: &HidApi, info: &DeviceInfo) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    // Independent schedules and their exclusions never use the generic fallback.
    if scheduled::reserved(vid, pid) {
        return None;
    }
    let usage = (info.usage_page(), info.usage());
    // Composite keyboard/mouse receivers expose distinct control and raw interfaces.
    if vid == 0x3434 {
        return keychron::poll(api, info, usage);
    }
    let id = engine::key((vid, pid));
    if engine::snapshot()
        .configs
        .get(&id)
        .is_some_and(|c| !c.flows.is_empty())
    {
        let d = flow::poll(api, info, &engine::config(&id).flows)?;
        mice::remember(info, &d);
        return Some(d);
    }
    if (vid, pid) == (0xA8A5, 0x2255) && usage == (0xFF01, 16) {
        let name = product(info, "").to_ascii_lowercase();
        if shared::mouse_protocol(&name).is_some() {
            return shared::poll(api, info, usage);
        }
        if !name.contains("vgn") && !name.contains("n87") && !name.contains("keyboard") {
            return None;
        }
    }
    if let Some(model) = vgn::model(vid, pid) {
        if usage != model.family.usage() {
            return None;
        }
        let (input, output, feature) = lengths(info)?;
        if !model.family.supports(input, output, feature) {
            return None;
        }
        return model.poll(&info.open_device(api).ok()?, info);
    }
    // Exact bindings select their reviewed engine(s). Keep dynamic discovery
    // and the signed model catalog on their existing layout-aware predicates.
    let engine = custom::native::engine((vid, pid));
    let routes = |name: &str, predicate: fn(u16, u16) -> bool| {
        engine
            .as_deref()
            .is_none_or(|key| key.split('+').any(|e| e == name))
            && predicate(vid, pid)
    };
    if routes("Keyboard", keyboards::matched) {
        return keyboards::poll(api, info, usage);
    }
    if routes("Headset", headsets::matched) {
        return headsets::poll(api, info, usage);
    }
    if routes("SoundPad", sound_pad::matched) {
        return sound_pad::poll(api, info, usage);
    }

    if routes("Vendor", vendor::matched) {
        return vendor::poll(api, info, usage);
    }
    if routes("Mouse", mice::matched) {
        return mice::poll(api, info, usage);
    }
    if routes("Receiver", receivers::matched)
        && let Some(d) = receivers::poll(api, info, usage)
    {
        return Some(d);
    }
    if routes("Board", boards::matched) {
        return boards::poll(api, info, usage);
    }
    if routes("Shared", shared::matched) {
        return shared::poll(api, info, usage);
    }
    if routes("Gaming", gaming::matched) {
        return gaming::poll(api, info, usage);
    }
    if routes("Special", special::matched) {
        return special::poll(api, info, usage);
    }
    None
}

fn poll(tx: mpsc::Sender<Device>) {
    let Ok(api) = HidApi::new() else { return };
    let excluded = safety::inventory(&api);
    events::sync_receivers(&api);
    power::sync(&api);
    gaming::sync_handles(&api);
    keyboards::sync_receivers(&api);
    mice::track_vaxee(&api, &tx);
    mice::poll_families(&api, &tx);
    for info in api.device_list() {
        if !blocked(info)
            && (matched(info.vendor_id(), info.product_id()) || keychron::candidate(info))
            && let Some(device) = single(&api, info)
            && tx
                .send(device.with_product((info.vendor_id(), info.product_id())))
                .is_err()
        {
            return;
        }
    }
    logitech::poll(&api, &tx);
    vendor::poll_receivers(&api, &tx);
    shared::poll_slots(&api, &tx);
    dareu::poll(&api, &tx);
    autodetect::poll(&api, &tx, &excluded);
    // Passive reports can arrive several seconds apart. Collect them last
    // so a sleeping Rapoo device cannot delay the active queries.
    for info in api.device_list() {
        if !blocked(info)
            && rapoo::matched(info.vendor_id(), info.product_id())
            && let Some(d) = rapoo::poll(&api, info, (info.usage_page(), info.usage()))
            && tx
                .send(d.with_product((info.vendor_id(), info.product_id())))
                .is_err()
        {
            return;
        }
    }
}

/// Bound total wait time, including synchronous feature reports inside the OS
/// driver. If a driver stalls, return prior successes and never stack workers.
pub fn scan() -> Vec<Device> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Vec::new();
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }
    let guard = Guard;
    let (tx, rx) = mpsc::channel();
    let deadline = Instant::now() + Duration::from_secs(12);
    let worker = thread::Builder::new()
        .name("battery-hid".into())
        .spawn(move || {
            let _guard = guard;
            poll(tx);
        });
    if worker.is_err() {
        return Vec::new();
    }
    let mut devices = BTreeMap::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(device) = rx.recv_timeout(left) else {
            break;
        };
        combine(&mut devices, device);
    }
    devices.into_values().collect()
}

fn combine(devices: &mut BTreeMap<String, Device>, device: Device) {
    use std::collections::btree_map::Entry;
    match devices.entry(device.key.clone()) {
        Entry::Vacant(slot) => {
            slot.insert(device);
        }
        Entry::Occupied(mut slot) => {
            let previous = slot.get_mut();
            let mut incoming = device;
            // A second collection can still have a live reading even when
            // the first reported a sleeping or disconnected radio.
            if incoming.connected
                && (!previous.connected
                    || incoming.via == CABLE
                    || (previous.via != CABLE && !previous.live() && incoming.live()))
            {
                std::mem::swap(previous, &mut incoming);
            }
            // Some cables only report charging. The other endpoint still
            // carries the percentage for this same physical device.
            if previous.percent < 0 && incoming.live() {
                previous.percent = incoming.percent;
                previous.level = incoming.level;
            }
        }
    }
}

/// Metadata only. Do not include path, serial number, or input report payloads.
pub fn dump() -> String {
    let Ok(api) = HidApi::new() else {
        return "HID enumeration unavailable\n".into();
    };
    let mut text =
        String::from("HID collections (VID:PID  page:usage  in/out/feature  transport)\n");
    for info in api.device_list() {
        let sizes = lengths(info)
            .map(|(i, o, f)| format!("{i}/{o}/{f}"))
            .unwrap_or_else(|| "-".into());
        let _ = writeln!(
            text,
            "{:04X}:{:04X}  {:04X}:{:04X}  {}  {:?}",
            info.vendor_id(),
            info.product_id(),
            info.usage_page(),
            info.usage(),
            sizes,
            info.bus_type()
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_collection_wins_over_offline_or_stale_in_both_orders() {
        let active = Device {
            key: "mouse".into(),
            via: WIRELESS.into(),
            percent: 55,
            ..Device::default()
        };
        for mut stale in [
            Device {
                connected: false,
                ..Device::default()
            },
            Device {
                asleep: true,
                percent: 12,
                ..Device::default()
            },
        ] {
            stale.key = active.key.clone();
            stale.via = WIRELESS.into();
            for pair in [[active.clone(), stale.clone()], [stale, active.clone()]] {
                let mut devices = BTreeMap::new();
                for d in pair {
                    combine(&mut devices, d);
                }
                assert_eq!(devices["mouse"], active);
            }
        }
    }

    #[test]
    fn cable_plus_receiver_in_any_order() {
        let cable = Device {
            via: CABLE.into(),
            charging: true,
            ..Device::default()
        };
        let receiver = Device {
            via: WIRELESS.into(),
            percent: 39,
            ..Device::default()
        };
        for pair in [[cable.clone(), receiver.clone()], [receiver, cable]] {
            let mut devices = BTreeMap::new();
            for d in pair {
                combine(&mut devices, d);
            }
            assert_eq!(devices.len(), 1);
            assert_eq!(devices[""].percent, 39);
            assert!(devices[""].charging);
            assert_eq!(devices[""].via, CABLE);
        }
    }

    #[test]
    #[ignore = "Enumerates local HID and sends allowlisted battery queries"]
    fn attached() {
        println!("{}", dump());
        for d in scan() {
            println!(
                "{} ({}) {}: {} mV={} {}",
                d.name,
                d.kind,
                d.via,
                d.display_level(),
                d.millivolts,
                d.detail
            );
            assert!(!d.key.is_empty() && !d.name.is_empty());
            assert!((-1..=100).contains(&d.percent));
        }
    }

    #[test]
    fn real_zero_is_distinct_from_unknown() {
        assert_eq!(Reading::new(0, false).unwrap().percent, 0);
        assert!(Reading::new(101, false).is_none());
        assert!(Reading::new(255, false).is_none());
    }

    #[test]
    fn reject_unknown_products_even_for_known_vendors() {
        for vid in [0x3554, 0x3434, 0x391D] {
            assert!(!matched(vid, 0xFFFF));
        }
    }
}
