//! Battery queries for known HID collections. Never open an arbitrary device to
//! guess a protocol. See README.md for transport assumptions and attribution.

pub mod access;
mod attached;
mod autodetect;
mod boards;
pub mod custom;
pub(crate) mod discovery;
pub use discovery::{
    Refresh, device_broadcast, hotplug_revision, invalidate_inventory, inventory_ids,
    resume_inventory, same_hid_inventory, take_windows_change, watch_inventory, windows_broadcast,
};
mod endpoints;
mod engine;
mod events;
mod flow;
mod flow_stream;
mod gaming;
#[cfg(test)]
mod headsets;
mod identity;
pub(crate) use identity::distinct as distinct_identity;

mod logitech;
mod meter;
mod mice;
pub(crate) mod models;
pub mod traffic;

mod power;
mod scheduled;
pub(crate) use flow::interval::idle_timers;
pub(crate) use power::conserve_power;
pub use power::{enable_power_events, power_events, take_link_changes};
pub(crate) mod playstation;
mod profile_policy;
mod rapoo;
mod receivers;
mod requests;
mod safety;
mod session;
pub use requests::{
    RequestInterface, request_kind, request_match, request_match_with_release, support_candidates,
};
mod shared;
mod sound_pad;
mod special;
mod vendor;
mod vgn;

use crate::Device;
use crate::hid::traffic::MonitorIo as _;
pub use events::passive_events;
pub(crate) use flow::system;
use hidapi::{DeviceInfo, HidApi, HidDevice};
pub(crate) use scheduled::scheduled_key;
pub use scheduled::{ReceiverSchedule, poll_scheduled, receiver_interval};
fn blocked(info: &DeviceInfo) -> bool {
    let pair = (info.vendor_id(), info.product_id());
    safety::blocked(info) || custom::native::disabled(pair) || custom::replaced(pair)
}
pub(crate) use safety::{Absence, absence};
pub use safety::{ignore, ignored, set_experimental, unsupported};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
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
    low: bool,
    mv: u16,
}

impl Reading {
    fn new(percent: u8, charging: bool) -> Option<Self> {
        (percent <= 100).then_some(Self {
            percent,
            charging,
            full: None,
            low: false,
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
            low_signal: self.low,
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
    decode: impl FnMut(&[u8]) -> Option<T>,
) -> Option<T> {
    listen_until(d, timeout_ms, decode, true)
}
fn listen_until<T>(
    d: &HidDevice,
    timeout_ms: u64,
    mut decode: impl FnMut(&[u8]) -> Option<T>,
    account_timeout: bool,
) -> Option<T> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let mut frame = [0u8; 1024];
    let mut unmatched = false;
    loop {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            if account_timeout {
                traffic::timeout();
            }
            return None;
        };
        let size = d
            .read_timeout(&mut frame, left.as_millis().max(1) as i32)
            .ok()?;
        if size == 0 {
            if account_timeout {
                traffic::timeout();
            }
            return None;
        }
        if let Some(value) = decode(&frame[..size]) {
            return Some(value);
        }
        if !unmatched {
            traffic::unmatched_frame();
            unmatched = true;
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
    meter::active();
    d.monitor_write(request).ok()?;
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
    discovery::lengths(info)
}

// Same non-secret FNV-1a identifier format as the generic Windows reader.
fn path_token(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    })
}
fn opaque(bytes: &[u8]) -> String {
    format!("{:016x}", path_token(bytes))
}

pub(crate) fn matched(vid: u16, pid: u16) -> bool {
    // Exact bindings, including non-HID models, are indexed together.
    // Only descriptor-matched wildcard providers need a second lookup.
    engine::snapshot()
        .configs
        .contains_key(&engine::key((vid, pid)))
        || scheduled::reserved(vid, pid)
        || vendor::matched(vid, pid)
        || special::matched(vid, pid)
}

fn single(api: &HidApi, info: &DeviceInfo) -> Option<Device> {
    let (vid, pid) = (info.vendor_id(), info.product_id());
    // Independent schedules and their exclusions never use the generic fallback.
    if scheduled::reserved(vid, pid) {
        return None;
    }
    let usage = (info.usage_page(), info.usage());
    let id = if (1..=65534).contains(&pid) {
        custom::native::binding((vid, pid))
    } else {
        engine::key((vid, pid))
    };
    let snapshot = engine::snapshot();
    let cfg = snapshot.configs.get(&id)?;
    if logitech::indexed(cfg).is_some() {
        return None;
    }
    if cfg.endpoints.iter().any(|e| e.usb_only) {
        return endpoints::poll(api, info, usage);
    }
    if cfg.has_flows() {
        if let Some(d) = engine::with_config(&id, |c| {
            meter::flow(info, || flow::poll(api, info, &c.flows))
        }) {
            mice::remember(info, &d);
            return Some(d);
        }
        if cfg.reports.is_empty() {
            return None;
        }
    }
    if matches!(cfg.radio.as_deref(), Some(vendor::Radio::Channels(_))) {
        return vendor::poll(api, info, usage);
    }
    if !cfg.endpoints.is_empty() {
        return endpoints::poll(api, info, usage);
    }
    if cfg.wireless.is_some() {
        let binding = models::lookup(vid, pid);
        let name = binding.as_ref().map_or("", |m| m.name.as_str());
        return mice::single(api, info, &id, name);
    }
    None
}

fn sync_transports(api: &HidApi, hardware: u64) {
    // A remove and reattach can reuse the exact same path between polls.
    // Keep the previous scan's revision until enumeration has succeeded.
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let before = LAST.swap(hardware, Ordering::AcqRel);
    let paths = std::cell::LazyCell::new(|| {
        Refresh::since(false, before, hardware).stable_transports(
            api.device_list()
                .filter(|c| !blocked(c))
                .map(|c| ((c.vendor_id(), c.product_id()), identity::cache_key(c))),
        )
    });
    let present = |key: &String| paths.contains(key);
    endpoints::sync(present);
    mice::sync_receivers(&present);
    flow::sessions::sync(present);
    vendor::sync(present);
    gaming::sync_handles(present);
    flow::sync_receivers(api, present);
}

// A follow-up still needs the full list to resolve cable/receiver pairs and
// siblings. Restrict only top-level polling, before opening a handle, starting
// an experimental probe or waiting for an unrelated passive report.
fn poll_targets(api: &HidApi) -> impl Iterator<Item = &DeviceInfo> {
    api.device_list()
        .filter(|d| traffic::targeted((d.vendor_id(), d.product_id())))
}

fn poll(tx: mpsc::Sender<Device>) -> bool {
    let hardware = hotplug_revision();
    let Ok(api) = discovery::api() else {
        return false;
    };
    if !traffic::inventory_live() {
        return false;
    }
    let excluded = safety::inventory(&api, hardware);
    if traffic::refresh_inventory() {
        events::sync_receivers(&api);
        power::sync(&api);
    }
    sync_transports(&api, hardware);
    if !traffic::inventory_live() || hardware != hotplug_revision() {
        return false;
    }
    let Some(notifications) = rapoo::arm(&api, poll_targets(&api)) else {
        return false;
    };
    mice::track_disconnect(&api, &tx);
    mice::poll_families(&api, &tx);
    let mut targets: Vec<_> = poll_targets(&api)
        .filter(|info| {
            !blocked(info)
                && (matched(info.vendor_id(), info.product_id()) || endpoints::candidate(info))
        })
        .collect();
    // Duplicate enumeration entries for the identical collection cannot
    // represent another physical device. Keep alternate interfaces intact.
    let mut seen = std::collections::BTreeSet::new();
    targets.retain(|info| {
        let path = info.path().to_bytes();
        path.is_empty()
            || seen.insert((
                path,
                info.interface_number(),
                info.usage_page(),
                info.usage(),
            ))
    });
    traffic::order_inventory(&mut targets);
    flow::interval::prefer_status_routes(&mut targets);
    for info in targets {
        if !traffic::inventory_live() {
            return false;
        }
        if let Some(device) = single(&api, info)
            && tx.send(device.with_hid(info)).is_err()
        {
            return false;
        }
    }
    logitech::poll(&api, &tx);
    if !traffic::inventory_live() {
        return false;
    }
    vendor::poll_receivers(&api, &tx);
    shared::poll_slots(&api, &tx);
    flow::slots::poll(&api, &tx);
    autodetect::poll(&api, &tx, &excluded);
    // Collect passive reports last without serializing their wait windows.
    notifications.finish(&api, &tx) && hardware == hotplug_revision()
}

#[derive(Default)]
pub(crate) struct ScanResult {
    rows: Vec<Device>,
    complete: bool,
    hardware: u64,
}
impl ScanResult {
    // The HID worker may have finished before another inventory source.
    // A reply from a removed receiver must not become a fresh measurement
    // for its replacement, even when Windows reuses the same path.
    fn discard_changed(&mut self, changes: &Refresh) {
        self.complete = false;
        self.rows.retain(|d| {
            d.usb_id
                .or(d.input_id)
                .is_some_and(|pair| !changes.includes(pair))
        });
    }

    // Only the desktop knows which rows belonged to this scan. Do not
    // consult its monitor until the worker stops delivering measurements.
    pub(crate) fn with_fallback(mut self, missing: impl FnOnce() -> Vec<Device>) -> Vec<Device> {
        let current = hotplug_revision();
        if self.hardware != current {
            self.discard_changed(&Refresh::since(false, self.hardware, current));
        }
        if !self.complete {
            for row in &mut self.rows {
                if row.poll_deferred {
                    row.inventory_incomplete = true;
                }
            }
            for mut row in missing() {
                if !self.rows.iter().any(|d| d.key == row.key) {
                    row.inventory_incomplete = true;
                    self.rows.push(row);
                }
            }
        }
        self.rows
    }
}

/// Bound total wait time, including synchronous feature reports inside the OS
/// driver. If a driver stalls, return prior successes and never stack workers.
pub fn scan() -> Vec<Device> {
    scan_focused(None).with_fallback(Vec::new)
}

/// A broadcast can require a complete inventory without authorizing a
/// battery query on every idle receiver. Only a regular timer may also
/// reuse a recently received stream packet.
#[derive(Default)]
pub struct InventoryChecks {
    startup: bool,
    rechecks: Option<HashSet<String>>,
    regular: bool,
    live: BTreeMap<String, (u16, u16)>,
}
impl InventoryChecks {
    pub fn startup() -> Self {
        Self {
            startup: true,
            ..Default::default()
        }
    }
}

impl From<Option<HashSet<String>>> for InventoryChecks {
    fn from(rechecks: Option<HashSet<String>>) -> Self {
        Self {
            regular: rechecks.is_some(),
            startup: false,
            rechecks,
            live: BTreeMap::new(),
        }
    }
}

impl Refresh {
    pub fn inventory_checks(
        &self,
        monitor: &crate::monitor::Monitor,
        links: &BTreeSet<(u16, u16)>,
        regular: bool,
    ) -> InventoryChecks {
        let mut keys = monitor.inventory_rechecks();
        let mut live = BTreeMap::new();
        if regular {
            for d in &monitor.devices {
                if let Some(pair) = d.usb_id
                    && crate::monitor::Feed::of(&d.key) == crate::monitor::Feed::Standard
                    && !keys.contains(&d.key)
                    && !self.includes(pair)
                    && !links.contains(&pair)
                    && d.live()
                    && d.current_battery_report()
                    && d.batteries.is_empty()
                    && !d.status_only()
                    && !d.charging
                    && !d.low_signal
                    && d.percent > (monitor.settings.display_levels(&d.key)[0] + 2).min(100)
                {
                    live.insert(d.key.clone(), pair);
                }
            }
        }
        if !regular {
            let changed = |pair| self.includes(pair) || links.contains(&pair);
            for d in &monitor.devices {
                let Some(pair) = d.input_id else { continue };
                if crate::monitor::Feed::of(&d.key) != crate::monitor::Feed::Standard {
                    continue;
                }
                // An explicit cable peer may report a charging transition
                // on a different product from the idle wireless input.
                let transport = d.usb_id.unwrap_or(pair);
                if changed(pair)
                    || changed(transport)
                    || engine::with_config(&custom::native::binding(transport), |c| {
                        c.flows
                            .iter()
                            .any(|flow| flow.power_peer.is_some_and(|[v, p]| changed((v, p))))
                    })
                {
                    keys.insert(d.key.clone());
                }
            }
        }
        InventoryChecks {
            startup: false,
            regular,
            rechecks: Some(keys),
            live,
        }
    }
}

pub(crate) fn scan_focused(focus: Option<traffic::Focus>) -> ScanResult {
    scan_pass(focus, InventoryChecks::default())
}
pub(crate) fn scan_pass(focus: Option<traffic::Focus>, checks: InventoryChecks) -> ScanResult {
    static BUSY: AtomicBool = AtomicBool::new(false);
    run_scan(&BUSY, Duration::from_secs(12), move |tx, deadline| {
        traffic::STARTUP_SCAN.set(checks.startup && focus.is_none());
        if focus.is_none()
            && let Some(keys) = checks.rechecks
        {
            if checks.regular {
                power::regular_inventory(keys.clone());
                traffic::live_routes(checks.live);
            }
            traffic::protect_idle(keys);
        }
        traffic::focus(focus);
        traffic::inventory(deadline, Duration::from_secs(3));
        let complete = events::in_scan(|| poll(tx.clone()));
        if complete {
            // Preserve the preceding observation and its original clock. Any
            // actual reply from a sibling wins over this empty placeholder.
            for key in traffic::covered_routes() {
                let _ = tx.send(Device {
                    key,
                    replayed: true,
                    ..Default::default()
                });
            }
        }
        complete
    })
}

fn run_scan(
    busy: &'static AtomicBool,
    timeout: Duration,
    read: impl FnOnce(mpsc::Sender<Device>, Instant) -> bool + Send + 'static,
) -> ScanResult {
    if busy.swap(true, Ordering::AcqRel) {
        return ScanResult::default();
    }
    let hardware = hotplug_revision();
    struct Guard(&'static AtomicBool);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let guard = Guard(busy);
    let (tx, rx) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let deadline = Instant::now() + timeout;
    let worker = thread::Builder::new()
        .name("battery-hid".into())
        .spawn(move || {
            // Keep one sender until the completion verdict is available. A
            // closed stream alone can also mean a worker unwound midway.
            let complete = read(tx.clone(), deadline) && Instant::now() < deadline;
            drop(guard);
            let _ = done.send(complete);
            drop(tx);
        });
    if worker.is_err() {
        return ScanResult::default();
    }
    let mut devices = BTreeMap::new();
    let mut complete = false;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(device) => combine(&mut devices, device),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                complete = finished.try_recv().unwrap_or(false);
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => break,
        }
    }
    ScanResult {
        rows: devices.into_values().collect(),
        complete,
        hardware,
    }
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
            // A listening handle is not a fresh observation. In particular it
            // must not displace even a replayed cable reading or a link-down
            // report from a sibling collection with the same logical key.
            if previous.receiver_only != incoming.receiver_only {
                if previous.receiver_only {
                    *previous = incoming;
                }
                return;
            }
            if identity::distinct(previous, &incoming) {
                // Different physical units may share a logical model key.
                // Never splice a charge flag from one onto another's level.
                // Prefer a real sample, then use a stable tie-breaker.
                let rank = |d: &Device| (d.live() && !d.replayed, d.live(), d.connected);
                if rank(&incoming) > rank(previous)
                    || rank(&incoming) == rank(previous)
                        && (&incoming.battery_identity, &incoming.kind)
                            < (&previous.battery_identity, &previous.kind)
                {
                    *previous = incoming;
                }
                return;
            }
            // Never promote an older level by splicing it onto a current
            // charging indication, or let a replay mask a fresh observation.
            if previous.replayed != incoming.replayed {
                if previous.replayed {
                    *previous = incoming;
                }
                return;
            }
            // A cable without a valid reading or a fresh power transition
            // cannot displace a live radio, regardless of enumeration order.
            let usable_cable = |d: &Device| d.via == CABLE && (d.live() || d.fresh_charge_only());
            if incoming.connected
                && !incoming.asleep
                && !incoming.replayed
                && (!previous.connected
                    || previous.asleep
                    || usable_cable(&incoming)
                    || (!usable_cable(previous) && !previous.live() && incoming.live()))
            {
                std::mem::swap(previous, &mut incoming);
            }
            // Some cables only report charging. The other endpoint still
            // carries the percentage for this same physical device.
            if previous.via == CABLE && previous.fresh_charge_only() && incoming.live() {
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
    fn only_routine_inventory_can_share_a_recent_healthy_hid_reading() {
        let mut m = crate::monitor::Monitor::default();
        let pair = (7, 44);
        let good = Device {
            key: "target-healthy".into(),
            usb_id: Some(pair),
            percent: 75,
            ..Default::default()
        };
        m.devices = vec![
            good.clone(),
            Device {
                key: "target-low".into(),
                percent: 1,
                ..good.clone()
            },
            Device {
                key: "target-charge".into(),
                charging: true,
                ..good.clone()
            },
            Device {
                key: "target-cached".into(),
                cached_at: Some(100),
                ..good.clone()
            },
            Device {
                key: "target-waiting".into(),
                percent: -1,
                ..good.clone()
            },
        ];
        let ordinary = Refresh::default().inventory_checks(&m, &BTreeSet::new(), true);
        assert_eq!(ordinary.live, [(good.key, pair)].into());
        for checks in [
            InventoryChecks::default(),
            Refresh::default().inventory_checks(&m, &BTreeSet::new(), false),
            Refresh::from(true).inventory_checks(&m, &BTreeSet::new(), true),
            Refresh::default().inventory_checks(&m, &[pair].into(), true),
        ] {
            assert!(checks.live.is_empty());
        }
    }

    #[test]
    fn idle_guarded_inventory_only_bypasses_the_matching_event_or_cable_peer() {
        let mut m = crate::monitor::Monitor::default();
        for (key, pair) in [
            ("idle-first", (1, 2)),
            ("idle-second", (1, 3)),
            ("idle-peer", (0x093a, 0x821d)),
        ] {
            m.devices.push(Device {
                key: key.into(),
                usb_id: Some(pair),
                input_id: Some(pair),
                ..Default::default()
            });
        }
        let no_event = Refresh::default();
        let timer = no_event.inventory_checks(&m, &BTreeSet::new(), true);
        assert!(timer.regular && timer.rechecks.unwrap().is_empty());
        let broadcast = no_event.inventory_checks(&m, &BTreeSet::new(), false);
        assert!(!broadcast.regular && broadcast.rechecks.unwrap().is_empty());
        let change = no_event.with_retries([(0x093a, 0x821a)].into());
        let focused = change.inventory_checks(&m, &[(1, 2)].into(), false);
        assert!(!focused.regular);
        assert_eq!(
            focused.rechecks.unwrap(),
            ["idle-first".into(), "idle-peer".into()].into()
        );
        assert!(InventoryChecks::default().rechecks.is_none());
    }

    #[test]
    fn empty_hid_scan_is_complete_but_failed_enumeration_keeps_known_routes() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        let timeout = Duration::from_secs(3);
        let complete = run_scan(&BUSY, timeout, |_, _| true);
        assert!(complete.complete);
        assert!(
            complete
                .with_fallback(|| panic!("unexpected fallback"))
                .is_empty()
        );
        let failed = run_scan(&BUSY, timeout, |_, _| false);
        assert!(!failed.complete && failed.rows.is_empty());
        let rows = failed.with_fallback(|| vec![Device::deferred("known".into())]);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].inventory_incomplete && rows[0].poll_deferred && rows[0].replayed);
        assert!(!BUSY.load(Ordering::Acquire));
    }

    #[test]
    fn interrupted_hid_scan_keeps_actual_results_and_marks_only_unresolved_routes() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        let result = run_scan(&BUSY, Duration::from_secs(3), |tx, _| {
            for d in [
                Device {
                    key: "fresh".into(),
                    percent: 71,
                    ..Default::default()
                },
                Device {
                    key: "gone".into(),
                    connected: false,
                    ..Default::default()
                },
                Device::deferred("busy".into()),
            ] {
                tx.send(d).unwrap();
            }
            false
        });
        assert!(!result.complete);
        assert_eq!(result.rows.len(), 3);
        let rows = result.with_fallback(|| {
            ["fresh", "gone", "busy", "missing"]
                .into_iter()
                .map(|key| Device::deferred(key.into()))
                .collect()
        });
        assert_eq!(rows.len(), 4);
        let row = |key| rows.iter().find(|d| d.key == key).unwrap();
        assert!(row("fresh").live() && !row("fresh").inventory_incomplete);
        assert_eq!(row("fresh").percent, 71);
        assert!(
            !row("gone").connected && !row("gone").replayed && !row("gone").inventory_incomplete
        );
        for key in ["busy", "missing"] {
            let d = row(key);
            assert!(d.inventory_incomplete && d.poll_deferred && d.replayed);
        }
    }

    #[test]
    fn timed_out_hid_worker_rejects_overlap_and_late_reports_until_it_exits() {
        static BUSY: AtomicBool = AtomicBool::new(false);
        let timeout = Duration::from_secs(3);
        let (release, wait) = mpsc::channel();
        let (late, check) = mpsc::channel();
        let result = run_scan(&BUSY, Duration::ZERO, move |tx, _| {
            wait.recv().unwrap();
            late.send(tx.send(Device::default()).is_err()).unwrap();
            true
        });
        assert!(!result.complete && result.rows.is_empty());
        let overlap = run_scan(&BUSY, timeout, |_, _| panic!("duplicate scan"));
        assert!(!overlap.complete && overlap.rows.is_empty());
        release.send(()).unwrap();
        assert!(check.recv_timeout(timeout).unwrap());
        let until = Instant::now() + timeout;
        while BUSY.load(Ordering::Acquire) {
            assert!(Instant::now() < until);
            thread::yield_now();
        }
        assert!(run_scan(&BUSY, timeout, |_, _| true).complete);
    }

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

    fn assert_current_wins(active: Device, stale: Device) {
        for pair in [[active.clone(), stale.clone()], [stale, active.clone()]] {
            let mut out = BTreeMap::new();
            for d in pair {
                combine(&mut out, d);
            }
            assert_eq!(out[&active.key], active);
        }
    }

    #[test]
    fn receiver_presence_never_overrides_a_sibling_report() {
        let waiting = Device {
            key: "dual".into(),
            via: WIRELESS.into(),
            receiver_only: true,
            radio_silent: true,
            connected: false,
            ..Default::default()
        };
        let real = Device {
            key: waiting.key.clone(),
            via: CABLE.into(),
            ..Default::default()
        };
        for report in [
            Device {
                percent: 64,
                replayed: true,
                ..real.clone()
            },
            Device {
                charging: true,
                ..real.clone()
            },
            Device {
                asleep: true,
                ..real.clone()
            },
            Device {
                connected: false,
                ..real
            },
        ] {
            assert_current_wins(report, waiting.clone());
        }
    }

    #[test]
    fn fresh_hid_gauges_beat_replayed_cables_and_receivers_in_either_order() {
        for percent in [0, 37, 100] {
            let active = Device {
                key: "unit".into(),
                via: WIRELESS.into(),
                battery_identity: Some("1234:5678:s=a".into()),
                percent,
                ..Default::default()
            };
            for via in [CABLE, WIRELESS] {
                assert_current_wins(
                    active.clone(),
                    Device {
                        via: via.into(),
                        charging: true,
                        percent: 73,
                        replayed: true,
                        ..active.clone()
                    },
                );
            }
        }
    }

    #[test]
    fn empty_or_deferred_cables_never_relabel_a_live_wireless_gauge() {
        let radio = Device {
            key: "test-cable".into(),
            via: WIRELESS.into(),
            percent: 39,
            ..Default::default()
        };
        let cable = Device {
            key: radio.key.clone(),
            via: CABLE.into(),
            ..Default::default()
        };
        for stale in [
            cable.clone(),
            Device {
                charging: true,
                poll_deferred: true,
                ..cable.clone()
            },
            Device {
                charging: true,
                no_response: true,
                ..cable.clone()
            },
            Device {
                charging: true,
                cached_at: Some(10),
                ..cable
            },
        ] {
            assert_current_wins(radio.clone(), stale);
        }
    }

    #[test]
    fn fresh_charge_only_cable_cannot_restamp_a_replayed_radio_gauge() {
        let cable = Device {
            key: "unit".into(),
            via: CABLE.into(),
            charging: true,
            battery_identity: Some("1234:5678:s=a".into()),
            ..Default::default()
        };
        assert_current_wins(
            cable.clone(),
            Device {
                via: WIRELESS.into(),
                charging: false,
                percent: 73,
                replayed: true,
                ..cable
            },
        );
    }

    #[test]
    fn incompatible_kinds_and_sleeping_cables_cannot_overwrite_a_live_radio() {
        let mouse = Device {
            key: "shared".into(),
            kind: "mouse".into(),
            percent: 31,
            via: WIRELESS.into(),
            ..Default::default()
        };
        for other in [
            Device {
                key: "shared".into(),
                kind: "headset".into(),
                charging: true,
                via: CABLE.into(),
                ..Default::default()
            },
            Device {
                key: "shared".into(),
                kind: "mouse".into(),
                asleep: true,
                via: CABLE.into(),
                ..Default::default()
            },
        ] {
            for pair in [[other.clone(), mouse.clone()], [mouse.clone(), other]] {
                let mut out = BTreeMap::new();
                for d in pair {
                    combine(&mut out, d)
                }
                assert_eq!(out["shared"], mouse);
            }
        }
    }
    #[test]
    fn distinct_units_never_combine_charge_state_and_level() {
        let level = Device {
            key: "unit".into(),
            percent: 32,
            via: WIRELESS.into(),
            battery_identity: Some("1234:5678:s=a".into()),
            ..Default::default()
        };
        let cable = Device {
            key: "unit".into(),
            via: CABLE.into(),
            charging: true,
            battery_identity: Some("1234:5678:s=b".into()),
            ..Default::default()
        };
        for pair in [[level.clone(), cable.clone()], [cable, level.clone()]] {
            let mut out = BTreeMap::new();
            for d in pair {
                combine(&mut out, d);
            }
            assert_eq!(out["unit"], level);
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
    fn wdbm_20261226_every_audited_id_has_an_executable_route() {
        // The first three columns contain the scope, source and unquoted ID.
        let csv = include_str!("../../docs/audits/wdbm-20261226/devices.csv");
        let mut seen = std::collections::BTreeSet::new();
        let mut counts = [0; 3];
        let mut serials = 0;
        for row in csv.lines().skip(1) {
            let mut fields = row.split(',');
            let source = fields.next().unwrap();
            counts[match source {
                "两批申请" => 0,
                "表内单独追加" => 1,
                "表外补充" => 2,
                _ => panic!("{source}"),
            }] += 1;
            let id = fields.nth(1).unwrap();
            let (v, p) = models::pair(id).unwrap();
            assert!(seen.insert((v, p)), "duplicate {id}");
            assert!(!safety::blocked_product((v, p)), "blocked {id}");
            if row.contains(",atk_serial.cpp,") {
                let (rule, f) = system::serial(p).unwrap();
                assert_eq!(rule, "atk-serial");
                assert_eq!(f.serial_product(), Some([v, p]));
                serials += 1;
                continue;
            }
            assert!(matched(v, p), "{id}");
            let cfg = engine::BASE
                .configs
                .load(id)
                .unwrap_or_else(|| panic!("missing {id}"));
            assert!(cfg.valid(), "{id}");
            assert!(
                !cfg.flows.is_empty()
                    || !cfg.endpoints.is_empty()
                    || cfg.notification.is_some()
                    || cfg.wireless.is_some()
                    || cfg.radio.is_some(),
                "empty {id}"
            );
        }
        assert_eq!((counts, serials, seen.len()), ([456, 1, 30], 3, 487));
    }

    #[test]
    fn reject_unknown_products_even_for_known_vendors() {
        for vid in [0x3554, 0x3434, 0x391D] {
            assert!(!matched(vid, 0xFFFF));
        }
    }
}
