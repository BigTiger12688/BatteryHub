//! Battery queries for known HID collections. Never open an arbitrary device to
//! guess a protocol. See README.md for transport assumptions and attribution.

mod controllers;
mod headsets;
mod keyboards;
mod keychron;
mod logitech;
mod mice;
mod playstation;
mod rapoo;
mod receivers;
mod vendor;
mod vgn;

use crate::Device;
use hidapi::{DeviceInfo, HidApi, HidDevice};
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
const WIRELESS: &str = "2.4 GHz receiver";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reading {
    percent: u8,
    charging: bool,
    mv: u16,
}

impl Reading {
    fn new(percent: u8, charging: bool) -> Option<Self> {
        (percent <= 100).then_some(Self {
            percent,
            charging,
            mv: 0,
        })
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
            grace_sec: if wired { 60 } else { 1800 },
            ..Device::default()
        }
    }
}

/// Skip unrelated status events without extending the reply deadline.
fn read_until<T>(d: &HidDevice, timeout_ms: u64, decode: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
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
    vgn::model(vid, pid).is_some()
        || (vid == 0x3434 && keychron::known(pid))
        || (vid == 0x054C && playstation::model(pid).is_some())
        || (vid == 0x046D && logitech::known(pid))
        || vendor::matched(vid, pid)
        || mice::matched(vid, pid)
        || headsets::matched(vid, pid)
        || keyboards::matched(vid, pid)
        || controllers::matched(vid, pid)
        || rapoo::matched(vid, pid)
        || receivers::matched(vid, pid)
}

fn single(api: &HidApi, info: &DeviceInfo) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    let usage = (info.usage_page(), info.usage());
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
    if vid == 0x3434 {
        return keychron::poll(api, info, usage);
    }
    if controllers::matched(vid, pid) {
        return controllers::poll(api, info, usage);
    }
    if keyboards::matched(vid, pid) {
        return keyboards::poll(api, info, usage);
    }
    if headsets::matched(vid, pid) {
        return headsets::poll(api, info, usage);
    }
    if vid == 0x054C {
        return playstation::poll(api, info);
    }
    if vendor::matched(vid, pid) {
        return vendor::poll(api, info, usage);
    }
    if mice::matched(vid, pid) {
        return mice::poll(api, info, usage);
    }
    if receivers::matched(vid, pid) {
        return receivers::poll(api, info, usage);
    }
    None
}

fn poll(tx: mpsc::Sender<Device>) {
    let Ok(api) = HidApi::new() else { return };
    for info in api.device_list() {
        if matched(info.vendor_id(), info.product_id())
            && let Some(device) = single(&api, info)
            && tx.send(device).is_err()
        {
            return;
        }
    }
    logitech::poll(&api, &tx);
    vendor::poll_receivers(&api, &tx);
    // Passive reports can arrive several seconds apart. Collect them last
    // so a sleeping Rapoo device cannot delay the active queries.
    for info in api.device_list() {
        if rapoo::matched(info.vendor_id(), info.product_id())
            && let Some(d) = rapoo::poll(&api, info, (info.usage_page(), info.usage()))
            && tx.send(d).is_err()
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
        let key = device.key.clone();
        if device.via == CABLE {
            devices.insert(key, device);
        } else {
            devices.entry(key).or_insert(device);
        }
    }
    devices.into_values().collect()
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
