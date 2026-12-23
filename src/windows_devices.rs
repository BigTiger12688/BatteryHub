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
mod protocols;
mod rfcomm;
mod sessions;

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
    poll(false).0
}

/// Include paired devices without any battery reading. Avoid names, Bluetooth
/// addresses, interface paths and container IDs in diagnostics.
pub fn dump() -> String {
    poll(true).1
}

// Some HID class drivers never finish a synchronous feature read. Bound the
// time spent waiting and prevent a stuck driver from accumulating threads.
fn poll(diagnostic: bool) -> (Vec<Device>, String) {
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
            let result = collect(diagnostic);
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

struct Apartment;
impl Apartment {
    fn new() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .ok()
            .map(|()| Self)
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

fn collect(diagnostic: bool) -> (Vec<Device>, String) {
    let stop = std::time::Instant::now() + Duration::from_millis(4300);
    let runtime = Apartment::new();
    let mut receivers = bluetooth::Receivers::default();
    let mut bluetooth = bluetooth::enumerate(&mut receivers);
    let mut devices = generic::scan(&mut bluetooth);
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
        if let Some(phone) = phonelink::read() {
            devices.push(phone);
        }
        if runtime.is_some() {
            sessions::collect(&mut bluetooth, &mut devices, stop, receivers);
        }
    }
    let pad_prefix = crate::hid::system::source("gamesir").map(|v| v.prefix);
    devices.extend(bluetooth.into_iter().filter_map(|(id, group)| {
        let pad = pad_prefix
            .as_ref()
            .is_some_and(|p| group.name.to_ascii_lowercase().starts_with(p));
        let model = if pad { None } else { rfcomm::identify(&group) };
        let rule = model
            .as_ref()
            .map_or(if pad { "gamesir" } else { "bt" }, |m| m.rule());
        let parts = group.parts;
        let mut d = group.device(id)?;
        if let Some(parts) = parts
            && model.is_some()
        {
            parts.configure(rule, &mut d)?;
        }
        d.library_id = Some(rule.to_owned());
        Some(d)
    }));
    let n = devices.len();
    controllers::append(&mut devices, runtime.is_some());
    if diagnostic {
        let _ = writeln!(out, "Gaming.Input / XInput readings: {}", devices.len() - n);
    }
    (devices, out)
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
