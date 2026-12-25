//! Read-only Windows battery sources. Device discovery is local and synchronous.
//! Keep this on the poll thread, off the UI thread.
mod aap;
mod atk_serial;
mod bluetooth;
mod controllers;
mod earbuds;
mod gatt;
mod generic;
mod parts;
mod phonelink;
pub(crate) mod pnp;
pub(crate) mod policy;
mod protocols;
mod reception;
mod rfcomm;
mod sessions;
/// Keep the desktop poller's MTA alive between short inventory workers.
/// Never move this thread-bound guard to another apartment.
pub fn enable_broadcasts() -> Option<impl Drop> {
    let apt = Apartment::new()?;
    earbuds::enable_broadcasts();
    Some(apt)
}
pub use reception::{Reception, Sample};
pub use sessions::{pending_events, shutdown};
pub(crate) mod spec;

use crate::Device;
use std::{
    fmt::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

pub(crate) use generic::hid_lengths;

/// Local chooser only. Do not forward PnP paths, addresses or container IDs.
pub(crate) fn bluetooth_request_names() -> Vec<String> {
    bluetooth::enumerate(&mut bluetooth::Receivers::default())
        .into_values()
        .map(|g| g.name)
        .filter(|name| !name.trim().is_empty())
        .collect()
}

pub fn scan() -> Vec<Device> {
    poll(false, None).0
}
pub(crate) type Targets = std::collections::BTreeMap<String, Option<String>>;
pub(crate) fn scan_for(targets: Targets) -> Vec<Device> {
    poll(false, Some(targets)).0
}

/// Include paired devices without any battery reading. Avoid names, Bluetooth
/// addresses, interface paths and container IDs in diagnostics.
pub fn dump() -> String {
    poll(true, None).1
}

// Some HID class drivers never finish a synchronous feature read. Bound the
// time spent waiting and prevent a stuck driver from accumulating threads.
fn poll(diagnostic: bool, targets: Option<Targets>) -> (Vec<Device>, String) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release);
        }
    }
    if BUSY.swap(true, Ordering::AcqRel) {
        return (Vec::new(), "Windows battery reader busy\n".into());
    }
    let guard = Guard;
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::Builder::new()
        .name("battery-windows".into())
        .spawn(move || {
            let result = collect(diagnostic, targets.as_ref());
            drop(guard);
            let _ = tx.send(result);
        });
    if worker.is_err() {
        return (
            Vec::new(),
            "Unable to start Windows battery reader\n".into(),
        );
    }
    rx.recv_timeout(Duration::from_secs(6)).unwrap_or_else(|_| {
        (
            Vec::new(),
            "Windows battery reader timed out or stopped\n".into(),
        )
    })
}

struct Apartment(std::marker::PhantomData<std::rc::Rc<()>>);
impl Apartment {
    fn new() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .ok()
            .map(|()| Self(Default::default()))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balanced on the same thread after dropping all WinRT references.
        unsafe { RoUninitialize() };
    }
}
/// Only retain the fixed-width product fields. The remainder of a device
/// instance ID can contain the serial number or a machine-specific path.
fn usb_product(instance: &str) -> Option<(u16, u16)> {
    let fields = instance.strip_prefix("USB\\VID_")?;
    let (vendor, rest) = fields.split_once("&PID_")?;
    if vendor.len() != 4 || !matches!(rest.as_bytes().get(4), Some(b'\\' | b'&')) {
        return None;
    }
    Some((
        u16::from_str_radix(vendor, 16).ok()?,
        u16::from_str_radix(rest.get(..4)?, 16).ok()?,
    ))
}

fn requested(targets: Option<&Targets>, provider: &str) -> bool {
    targets.is_none_or(|keys| {
        crate::hid::system::provider_id(provider).is_some_and(|id| {
            keys.iter()
                .any(|(k, rule)| rule.as_deref() == Some(id) || k.split(':').next() == Some(id))
        })
    })
}
fn collect(diagnostic: bool, targets: Option<&Targets>) -> (Vec<Device>, String) {
    let stop = std::time::Instant::now() + Duration::from_millis(4300);
    let runtime = Apartment::new();
    let mut receivers = bluetooth::Receivers::default();
    let mut bluetooth = bluetooth::enumerate(&mut receivers);
    let mut devices = generic::scan(&mut bluetooth, !diagnostic, targets);
    let mut out = String::new();
    if diagnostic {
        if let Some(list) = pnp::Devices::present(None) {
            let usb = list
                .nodes()
                .filter_map(|n| usb_product(&n.instance()?))
                .collect::<std::collections::BTreeSet<_>>();
            let _ = writeln!(out, "USB products (including non-HID): {}", usb.len());
            for (vid, pid) in usb {
                let _ = writeln!(out, "  {vid:04X}:{pid:04X}");
            }
        }
        let _ = writeln!(out, "Accessory interfaces: {}", aap::diagnostics());
        let _ = writeln!(out, "Bluetooth containers: {}", bluetooth.len());
        for (i, group) in bluetooth.values().enumerate() {
            let _ = writeln!(out, "  #{} {}", i + 1, group.summary());
        }
        let _ = writeln!(
            out,
            "Standard HID / battery class readings: {}",
            devices.len()
        );
    } else {
        if requested(targets, "adaptiveCard")
            && let Some(phone) = phonelink::read()
        {
            devices.push(phone);
        }
        if runtime.is_some() {
            sessions::collect(&mut bluetooth, &mut devices, stop, &receivers, targets);
        }
    }
    devices.extend(bluetooth.into_iter().filter_map(|(id, group)| {
        let pad = receivers.paired(&group.name);
        let model = if pad.is_some() {
            None
        } else {
            rfcomm::identify(&group)
        };
        if let Some(pad) = pad {
            let mut d = group.device(id)?;
            d.library_id = Some(pad.id.clone());
            return Some(d);
        }
        audio_device(id, group, model.as_ref().map(|m| m.rule()))
    }));
    let n = devices.len();
    if requested(targets, "gamingInput") || requested(targets, "xInput") {
        controllers::append(&mut devices, runtime.is_some(), targets);
    }
    if diagnostic {
        let _ = writeln!(out, "Gaming.Input / XInput readings: {}", devices.len() - n);
    }
    if let Some(keys) = targets {
        devices.retain(|d| keys.contains_key(&d.key));
    }
    (devices, out)
}

fn audio_device(id: String, group: bluetooth::Group, model: Option<&str>) -> Option<Device> {
    let rule = model.or_else(|| crate::hid::system::provider_id("bluetooth"))?;
    let parts = group.parts;
    let mut d = group.device(id)?;
    if let Some(parts) = parts {
        if model.is_some() {
            parts.value.configure(rule, &mut d)?
        }
        parts.describe(rule, d.reception.get_or_insert_default());
    }
    d.library_id = Some(rule.into());
    Some(d)
}

/// Stable, non-secret identity for devices without a Windows container ID.
/// Never store the raw hardware path or serial in the history.
fn opaque_id(id: &str) -> String {
    let hash = id.bytes().fold(0xcbf29ce484222325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn early_check_limits_windows_providers_by_emitted_key_or_rule() {
        let mut keys = super::Targets::new();
        keys.insert("bt:other".to_string(), None);
        assert!(!super::requested(Some(&keys), "adaptiveCard"));
        assert!(!super::requested(Some(&keys), "gamingInput"));
        assert!(!super::requested(Some(&keys), "xInput"));
        let id = crate::hid::system::provider_id("adaptiveCard").unwrap();
        keys.insert("any".into(), Some(id.to_owned()));
        assert!(super::requested(Some(&keys), "adaptiveCard"));
        assert!(super::requested(None, "xInput"));
        let slots = crate::hid::system::provider_id("xInput").unwrap();
        keys.insert(format!("{slots}:1:0"), None);
        assert!(super::requested(Some(&keys), "xInput"));
    }
    #[test]
    fn usb_inventory_only_parses_product_fields() {
        assert_eq!(
            usb_product(r"USB\VID_ABCD&PID_1234&MI_02\private"),
            Some((0xabcd, 0x1234))
        );
        assert_eq!(
            usb_product(r"USB\VID_ABCD&PID_1234\private"),
            Some((0xabcd, 0x1234))
        );
        assert_eq!(usb_product(r"USB\VID_ABCD&PID_12345\private"), None);
        assert_eq!(usb_product(r"BTH\VID_ABCD&PID_1234\private"), None);
    }

    #[test]
    #[ignore = "Enumerates hardware on this Windows computer"]
    fn desktop_subscription_lifecycle() {
        let _apt = enable_broadcasts().expect("WinRT");
        let first = scan();
        let mut count = 0;
        for _ in 0..15 {
            std::thread::sleep(Duration::from_millis(200));
            for event in pending_events() {
                assert!(event.reception.is_some());
                assert!((-1..=100).contains(&event.percent));
                count += 1;
            }
        }
        let second = scan();
        println!(
            "Windows inventory {} -> {}, live notifications {}, BLE subscription {}",
            first.len(),
            second.len(),
            count,
            earbuds::running()
        );
        shutdown();
        assert!(!earbuds::running());
        assert!(pending_events().is_empty());
    }

    #[test]
    #[ignore = "Enumerates hardware on this Windows computer"]
    fn local_scan() {
        println!("{}", dump());
        let devices = scan();
        for d in &devices {
            println!(
                "{}/{} online={} percent={} level={}",
                d.via, d.kind, d.connected, d.percent, d.level
            );
            assert!(!d.key.is_empty() && !d.name.is_empty());
            assert!((-1..=100).contains(&d.percent));
        }
    }
}
