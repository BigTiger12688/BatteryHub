//! Read-only Windows battery sources. Device discovery is local and synchronous.
//! Keep this on the poll thread, off the UI thread.
mod aap;
mod atk_serial;
mod bluetooth;
mod controller_service;
mod controllers;
mod earbuds;
mod gatt;
mod generic;
pub mod host;
pub(crate) mod pairings;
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
pub use bluetooth::BluetoothSources;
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

pub(crate) use generic::{HidRequestCaps, hid_lengths, hid_request_caps};

/// Local chooser only. Do not forward PnP paths, addresses or container IDs.
pub(crate) fn bluetooth_request_info() -> Vec<(String, String)> {
    bluetooth::enumerate(&mut bluetooth::Receivers::default())
        .unwrap_or_default()
        .into_values()
        .filter(|g| !g.name.trim().is_empty())
        .map(|g| (g.name.clone(), g.request_info()))
        .collect()
}

pub fn scan() -> Vec<Device> {
    try_scan().unwrap_or_default()
}
/// Only a completed inventory can establish that a device disappeared.
pub(crate) fn try_scan() -> Option<Vec<Device>> {
    poll(false, None).ok().map(|(devices, _)| devices)
}
pub(crate) type Targets = std::collections::BTreeMap<String, Option<String>>;
pub(crate) fn scan_for(targets: Targets) -> Option<Vec<Device>> {
    poll(false, Some(targets)).ok().map(|(devices, _)| devices)
}

/// Include paired devices without any battery reading. Avoid names, Bluetooth
/// addresses, interface paths and container IDs in diagnostics.
pub fn dump() -> String {
    poll(true, None).map_or_else(String::from, |(_, output)| output)
}

// Some HID class drivers never finish a synchronous feature read. Bound the
// time spent waiting and prevent a stuck driver from accumulating threads.
type Inventory = (Vec<Device>, String);
type PendingInventory = (
    Inventory,
    Option<phonelink::Pending>,
    Option<pairings::Inventory>,
);
fn poll(diagnostic: bool, targets: Option<Targets>) -> Result<Inventory, &'static str> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    run_inventory(&BUSY, Duration::from_secs(6), move || {
        collect(diagnostic, targets.as_ref())
    })
}

fn run_inventory(
    busy: &'static AtomicBool,
    timeout: Duration,
    read: impl FnOnce() -> Option<PendingInventory> + Send + 'static,
) -> Result<Inventory, &'static str> {
    struct Guard(&'static AtomicBool);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    if busy.swap(true, Ordering::AcqRel) {
        return Err("Windows battery reader busy\n");
    }
    let guard = Guard(busy);
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("battery-windows".into())
        .spawn(move || {
            let _ = tx.send((read(), guard));
        })
        .map_err(|_| "Unable to start Windows battery reader\n")?;
    // Keep the guard until the caller accepts the result. A timed-out
    // worker drops its pending card without consuming that file version.
    let (inventory, _guard) = rx
        .recv_timeout(timeout)
        .map_err(|_| "Windows battery reader timed out or stopped\n")?;
    let ((mut devices, output), phone, peers) =
        inventory.ok_or("Windows PnP enumeration failed\n")?;
    // A worker that exceeded its deadline must not replace live identity
    // evidence, even if it eventually returns a complete list.
    if let Some(snapshot) = peers {
        pairings::publish(snapshot);
    }
    if let Some(device) = phone.and_then(phonelink::Pending::deliver) {
        devices.push(device);
    }
    Ok((devices, output))
}

// Both BLE watchers and characteristic notifications can stay silent during
// shutdown. Bound cancellation latency without extending the original deadline.
fn receive_until<T>(
    rx: &mpsc::Receiver<T>,
    until: std::time::Instant,
    stopped: impl Fn() -> bool,
) -> Option<T> {
    while !stopped() {
        let left = until.checked_duration_since(std::time::Instant::now())?;
        match rx.recv_timeout(left.min(Duration::from_millis(200))) {
            Ok(value) => return (!stopped()).then_some(value),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        }
    }
    None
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
    let product = rest.get(..4)?;
    if vendor.len() != 4
        || !vendor
            .bytes()
            .chain(product.bytes())
            .all(|b| b.is_ascii_hexdigit())
        || !matches!(rest.as_bytes().get(4), Some(b'\\' | b'&'))
    {
        return None;
    }
    Some((
        u16::from_str_radix(vendor, 16).ok()?,
        u16::from_str_radix(product, 16).ok()?,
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
fn collect(diagnostic: bool, targets: Option<&Targets>) -> Option<PendingInventory> {
    let stop = std::time::Instant::now() + Duration::from_millis(4300);
    let runtime = Apartment::new();
    let mut receivers = bluetooth::Receivers::default();
    // An unavailable PnP list must not retire active sessions or their watcher.
    let mut bluetooth = bluetooth::enumerate(&mut receivers)?;
    // Targets filter readings below. The PnP enumeration above always
    // includes every container, even paired peripherals with no level.
    let peers = (!diagnostic).then(|| pairings::collect(&bluetooth));
    let mut devices = generic::scan(&mut bluetooth, !diagnostic, targets);
    let mut out = String::new();
    let mut phone = None;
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
        if requested(targets, "adaptiveCard") {
            phone = phonelink::read(targets);
        }
        if runtime.is_some() {
            sessions::collect(&mut bluetooth, &mut devices, stop, &receivers, targets);
        }
    }
    devices.extend(bluetooth.into_iter().filter_map(|(id, group)| {
        let pad = receivers.controller_rule(&group);
        let model = if pad.is_some() {
            None
        } else {
            rfcomm::identify(&group)
        };
        if let Some(pad) = pad {
            let mut d = group.device(id)?;
            d.library_id = Some(pad);
            return Some(d);
        }
        audio_device(id, group, model.as_ref().map(|m| m.rule()))
    }));
    let n = devices.len();
    if requested(targets, "gamingInput")
        || requested(targets, "xInput")
        || requested(targets, "controllerService")
    {
        controllers::append(&mut devices, runtime.is_some(), targets);
    }
    if diagnostic {
        let _ = writeln!(out, "Gaming.Input / XInput readings: {}", devices.len() - n);
    }
    if let Some(keys) = targets {
        devices.retain(|d| keys.contains_key(&d.key));
    }
    Some(((devices, out), phone, peers))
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
fn test_revision() -> u64 {
    // Initializing personal rules advances the library revision. Complete the
    // read-only setup before creating a simulated subscription in parallel tests.
    crate::hid::custom::next_due(std::time::Instant::now(), &Default::default());
    crate::hid::system::revision()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bluetooth_wait_rejects_cancelled_expired_and_disconnected_events() {
        let (tx, rx) = mpsc::channel();
        let now = std::time::Instant::now();
        let later = now + Duration::from_secs(2);
        tx.send(12).unwrap();
        assert_eq!(receive_until(&rx, later, || true), None);
        assert_eq!(
            receive_until(&rx, now - Duration::from_secs(1), || false),
            None
        );
        assert_eq!(receive_until(&rx, later, || false), Some(12));
        drop(tx);
        assert_eq!(receive_until(&rx, later, || false), None);
    }
    #[test]
    fn empty_inventory_is_success_and_releases_the_worker() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        for _ in 0..2 {
            let (rows, msg) = run_inventory(&BUSY, Duration::from_secs(3), || {
                Some(((vec![], "completed".into()), None, None))
            })
            .unwrap();
            assert!(rows.is_empty());
            assert_eq!(msg, "completed");
            assert!(!BUSY.load(Ordering::Acquire));
        }
    }

    #[test]
    fn failed_pnp_inventory_is_not_a_disconnect_and_allows_recovery() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        let failed = run_inventory(&BUSY, Duration::from_secs(3), || None);
        assert_eq!(failed.unwrap_err(), "Windows PnP enumeration failed\n");
        assert!(!BUSY.load(Ordering::Acquire));
        let empty = run_inventory(&BUSY, Duration::from_secs(3), || Some(Default::default()));
        assert!(empty.unwrap().0.is_empty());
    }

    #[test]
    fn timed_out_inventory_stays_busy_and_cannot_publish_late_rows() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        let (release, wait) = mpsc::channel();
        let timeout = run_inventory(&BUSY, Duration::ZERO, move || {
            wait.recv().unwrap();
            Some(((vec![Device::default()], "stale".into()), None, None))
        });
        assert_eq!(
            timeout.unwrap_err(),
            "Windows battery reader timed out or stopped\n"
        );
        let overlap = run_inventory(&BUSY, Duration::ZERO, || unreachable!());
        assert_eq!(overlap.unwrap_err(), "Windows battery reader busy\n");
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while BUSY.load(Ordering::Acquire) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        let fresh =
            run_inventory(&BUSY, Duration::from_secs(3), || Some(Default::default())).unwrap();
        assert!(fresh.0.is_empty() && fresh.1.is_empty());
    }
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
        assert_eq!(usb_product(r"USB\VID_+ABC&PID_1234\private"), None);
        assert_eq!(usb_product(r"USB\VID_ABCD&PID_+234\private"), None);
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
