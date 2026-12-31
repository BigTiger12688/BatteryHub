//! Local, short-lived link evidence. Never read a key, button or coordinate.
//! Raw Input and the battery interface can be different HID collections.
mod listener;
use crate::Device;
pub use listener::CHECK_LISTENER;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

type Product = (u16, u16);
const FRESH: Duration = Duration::from_secs(5);
// The standard scan may spend up to 12 s finishing a different receiver.
// Retain one timestamp per source across it, without extending live evidence.
const SCAN_WAKE: Duration = Duration::from_secs(15);
const SAMPLE: Duration = Duration::from_millis(250);
static CHANGED: AtomicBool = AtomicBool::new(false);
static TRACKER: LazyLock<Mutex<Tracker>> = LazyLock::new(Default::default);

#[derive(Default)]
pub(crate) struct Inventory {
    paths: HashMap<String, String>,
    products: HashMap<Product, Option<String>>,
    // A product must identify one physical container and vice versa
    // before we can exclude it from a hotplug notification.
    owners: HashMap<String, Option<Product>>,
}

fn path_key(path: &str) -> String {
    let path = path.split("#{").next().unwrap_or(path);
    path.trim_start_matches(r"\\?\")
        .trim_start_matches(r"\??\")
        .to_ascii_lowercase()
}

impl Inventory {
    pub(crate) fn add(&mut self, path: &str, group: &str, product: Option<Product>) {
        let valid = crate::windows_devices::pnp::peripheral_container(group);
        if valid {
            self.owners
                .entry(group.to_owned())
                .and_modify(|old| {
                    if *old != product {
                        *old = None;
                    }
                })
                .or_insert(product);
            // Never let the last duplicate path silently take ownership.
            // An empty group cannot match any validated peripheral.
            self.paths
                .entry(path_key(path))
                .and_modify(|old| {
                    if old != group {
                        self.owners.insert(old.clone(), None);
                        self.owners.insert(group.to_owned(), None);
                        old.clear()
                    }
                })
                .or_insert_with(|| group.to_owned());
        }
        if let Some(id) = product {
            // Multiple physical units of one product cannot be told apart
            // by a VID:PID-bound driver. Fail closed, including missing IDs.
            self.products
                .entry(id)
                .and_modify(|old| {
                    if old.as_deref() != Some(group) || !valid {
                        *old = None;
                    }
                })
                .or_insert_with(|| valid.then(|| group.to_owned()));
        }
    }

    pub(crate) fn install(self) {
        // Query user32 outside the tracker lock. The control window may
        // receive input or a removal while the inventory is being built.
        let sources = listener::capture(&self);
        if let Ok(mut t) = TRACKER.lock() {
            t.install(
                self,
                sources,
                Instant::now(),
                crate::hid::hotplug_revision(),
            );
        }
    }

    fn group<'a>(&'a self, d: &Device) -> Option<&'a str> {
        if !matches!(d.kind.as_str(), "mouse" | "keyboard") {
            return None;
        }
        if let Some(id) = d.input_id {
            return self.products.get(&id)?.as_deref();
        }
        let group = crate::idle::container(&d.key)?;
        self.paths
            .values()
            .find(|c| **c == group)
            .map(String::as_str)
    }
}

#[derive(Default)]
struct Tracker {
    inventory: Inventory,
    listener: listener::Listener,
    recent: HashMap<(String, &'static str), Instant>,
    // Short-lived identity for events which preceded HID enumeration.
    early: HashMap<String, (usize, u64)>,
    // Only retain whether the current attachment has produced Raw Input.
    // An inventory entry alone does not prove that wake hints are available.
    observed: HashMap<String, &'static str>,
}
impl Tracker {
    fn record(
        &mut self,
        path: &str,
        kind: &'static str,
        handle: usize,
        now: Instant,
        hardware: u64,
    ) {
        self.sync_hardware(hardware);
        self.recent
            .retain(|_, at| now.saturating_duration_since(*at) < SCAN_WAKE);
        if self.current_route(path, kind, handle, hardware) {
            self.early.remove(path);
            if self.observed.get(path) != Some(&kind) {
                self.observed.insert(path.to_owned(), kind);
            }
        } else {
            self.observed.remove(path);
            self.early
                .retain(|p, _| self.recent.keys().any(|(r, _)| p == r));
            self.early.insert(path.to_owned(), (handle, hardware));
        }
        self.recent.insert((path.to_owned(), kind), now);
    }

    // Absence of input is useful evidence only after we have actually
    // seen this attachment generate an identifiable input event.
    fn recent_activity(&self, pair: Product, now: Instant) -> Option<bool> {
        let group = self.inventory.products.get(&pair)?.as_ref()?;
        let mut ambiguous = false;
        for ((path, _), at) in &self.recent {
            if now.saturating_duration_since(*at) < FRESH {
                match self.inventory.paths.get(path) {
                    Some(other) if other == group => return Some(true),
                    None => ambiguous = true,
                    _ => {}
                }
            }
        }
        (!ambiguous
            && self
                .observed
                .keys()
                .any(|path| self.inventory.paths.get(path) == Some(group)))
        .then_some(false)
    }

    fn can_identify(&self, device: &Device, devices: &[Device]) -> bool {
        self.single_device(device, devices)
            && self.observed.iter().any(|(path, kind)| {
                *kind == device.kind
                    && self.resolve(devices, path, kind) == Some(device.key.as_str())
            })
    }

    // Before the first raw event, only a unique physical receiver can rely
    // on the coarser session clock. Never downgrade an ambiguous raw path.
    fn unobserved_receiver(&self, d: &Device, devices: &[Device], now: Instant) -> bool {
        if !self.listener.allows(&d.kind) {
            return false;
        }
        let Some(group) = self.inventory.group(d) else {
            return false;
        };
        self.single_device(d, devices) && self.unobserved_group(group, now)
    }

    fn unobserved_group(&self, group: &str, now: Instant) -> bool {
        !self
            .observed
            .keys()
            .any(|path| self.inventory.paths.get(path).is_some_and(|id| id == group))
            && self.recent.iter().all(|((path, _), at)| {
                now.saturating_duration_since(*at) >= FRESH
                    || self.inventory.paths.get(path).is_some_and(|id| id != group)
            })
    }

    fn quiet_source(&self, pair: Product, kind: &str, now: Instant) -> bool {
        let Some(Some(group)) = self.inventory.products.get(&pair) else {
            return false;
        };
        self.observed
            .iter()
            .any(|(path, seen)| *seen == kind && self.inventory.paths.get(path) == Some(group))
            && self.recent.iter().all(|((path, _), at)| {
                now.saturating_duration_since(*at) >= FRESH
                    || self
                        .inventory
                        .paths
                        .get(path)
                        .is_some_and(|other| other != group)
            })
    }

    fn active(&self, devices: &[Device], now: Instant) -> HashSet<String> {
        let mut active = self.recent_keys(devices, now);
        active.retain(|k| devices.iter().any(|d| d.key == *k && !d.live()));
        active
    }
    fn resolve<'a>(&self, devices: &'a [Device], path: &str, kind: &str) -> Option<&'a str> {
        let group = self.inventory.paths.get(path)?;
        let mut matched = devices
            .iter()
            .filter(|d| d.kind == kind && self.inventory.group(d) == Some(group.as_str()));
        // A receiver may have several slots. Even a live sibling counts.
        let d = matched.next()?;
        matched.next().is_none().then_some(d.key.as_str())
    }
    fn recent_keys(&self, devices: &[Device], now: Instant) -> HashSet<String> {
        self.recent
            .iter()
            .filter(|(_, at)| now.saturating_duration_since(**at) < FRESH)
            .filter_map(|((path, kind), _)| self.resolve(devices, path, kind).map(str::to_owned))
            .collect()
    }
    fn input_times(&self, devices: &[Device], now: Instant) -> HashMap<String, Instant> {
        let mut times = HashMap::new();
        for ((path, kind), &at) in &self.recent {
            if now.saturating_duration_since(at) < SCAN_WAKE
                && let Some(key) = self.resolve(devices, path, kind)
            {
                let t = times.entry(key.to_owned()).or_insert(at);
                *t = (*t).max(at);
            }
        }
        times
    }
    // WakeScan only fires after a gap of at least 3 s. A previous input may
    // still be valid link evidence for 5 s but cannot identify this wake.
    fn wake_sources(&self, devices: &[Device], now: Instant) -> Option<HashSet<String>> {
        let mut keys = HashSet::new();
        for ((path, kind), at) in &self.recent {
            if now.saturating_duration_since(*at) < Duration::from_secs(2) {
                // If any source is ambiguous, keep the ordinary fallback.
                keys.insert(self.resolve(devices, path, kind)?.to_owned());
            }
        }
        (!keys.is_empty()).then_some(keys)
    }
}

pub(crate) fn wake_sources(devices: &[Device]) -> Option<HashSet<String>> {
    TRACKER.lock().ok()?.wake_sources(devices, Instant::now())
}

pub(crate) fn active(devices: &[Device]) -> HashSet<String> {
    TRACKER
        .lock()
        .map(|t| t.active(devices, Instant::now()))
        .unwrap_or_default()
}

pub(crate) fn recent_keys(
    devices: &[Device],
    used: &mut std::collections::BTreeMap<String, Instant>,
) -> HashSet<String> {
    let now = Instant::now();
    listener::check(now);
    input_times(devices)
        .into_iter()
        .filter_map(|(key, at)| {
            // An input can become attributable only after a slow first
            // inventory. Anchor the idle window without reviving the link.
            if now.saturating_duration_since(at) < FRESH {
                Some(key)
            } else {
                used.entry(key)
                    .and_modify(|old| *old = (*old).max(at))
                    .or_insert(at);
                None
            }
        })
        .collect()
}

pub(crate) fn input_times(devices: &[Device]) -> HashMap<String, Instant> {
    TRACKER
        .lock()
        .map(|t| t.input_times(devices, Instant::now()))
        .unwrap_or_default()
}

/// Input activity is recorded at most once per handle every 250 ms.
/// No mouse coordinates or keys are read.
pub(crate) fn busy(pair: Product) -> bool {
    TRACKER.lock().is_ok_and(|t| {
        let Some(Some(group)) = t.inventory.products.get(&pair) else {
            return false;
        };
        t.recent.iter().any(|((path, _), at)| {
            at.elapsed() < Duration::from_millis(280) && t.inventory.paths.get(path) == Some(group)
        })
    })
}
// An unrelated plug/unplug can precede the scheduler tick that checks
// listener health. Reconcile the local journal before declaring a loss.
fn current_listener() -> Option<std::sync::MutexGuard<'static, Tracker>> {
    let mut t = TRACKER.lock().ok()?;
    t.sync_hardware(crate::hid::hotplug_revision());
    Some(t)
}

pub(crate) fn quiet_source(pair: Product, kind: &str) -> bool {
    // Tracker mutations only edit in-memory maps. All Win32 lookups and
    // message posting run outside the lock. A transient input callback
    // racing this check should not cause an otherwise unnecessary query.
    current_listener().is_some_and(|t| {
        t.listener_since(pair, kind, crate::hid::hotplug_revision())
            .is_some()
            && t.quiet_source(pair, kind, Instant::now())
    })
}
pub(crate) fn can_identify(device: &Device, devices: &[Device]) -> bool {
    current_listener().is_some_and(|t| {
        device.input_id.is_some_and(|pair| {
            t.listener_since(pair, &device.kind, crate::hid::hotplug_revision())
                .is_some()
        }) && t.can_identify(device, devices)
    })
}
pub(crate) fn unobserved_receiver(device: &Device, devices: &[Device]) -> bool {
    current_listener().is_some_and(|t| t.unobserved_receiver(device, devices, Instant::now()))
}
/// A route exists even before its first event. This is a scheduling
/// hint only: it cannot establish that a device is awake or connected.
pub(crate) fn listening_since(device: &Device, devices: &[Device]) -> Option<Instant> {
    current_listener()?.listening_since(
        device,
        devices,
        Instant::now(),
        crate::hid::hotplug_revision(),
    )
}

pub(crate) fn quiet_listener(pair: Product, kind: &str, since: Instant) -> bool {
    current_listener().is_some_and(|t| {
        t.quiet_listener(pair, kind, Instant::now(), crate::hid::hotplug_revision()) == Some(since)
    })
}
/// A cold start may use a prior dated gauge only while this unambiguous
/// receiver is actually listened to and has not shown any activity.
pub(crate) fn listener_ready(pair: Product, kind: &str) -> bool {
    current_listener().is_some_and(|t| {
        t.quiet_listener(pair, kind, Instant::now(), crate::hid::hotplug_revision())
            .is_some()
    })
}
pub(crate) fn listener_healthy(pair: Product, kind: &str) -> bool {
    current_listener().is_some_and(|t| {
        t.listener_since(pair, kind, crate::hid::hotplug_revision())
            .is_some()
    })
}
pub(crate) fn recent_activity(pair: Product) -> Option<bool> {
    TRACKER
        .try_lock()
        .ok()?
        .recent_activity(pair, Instant::now())
}
pub fn changed() -> bool {
    CHANGED.swap(false, Ordering::AcqRel)
}

/// Only used by the desktop control window. Never request RID_INPUT.
#[derive(Default)]
pub struct Sources {
    handles: HashMap<usize, (Option<String>, Instant)>,
    window: usize,
}
impl Sources {
    /// Call after registering Raw Input on the control window. Registration
    /// is checked per usage; another window's subscription cannot qualify.
    pub fn bind_window(&mut self, window: usize, subscriptions: [bool; 2]) {
        self.window = window;
        if let Ok(mut t) = TRACKER.lock() {
            t.bind(window, subscriptions);
        }
    }

    pub fn remove(&mut self, handle: usize) {
        let path = self.handles.remove(&handle).and_then(|(path, _)| path);
        if let Ok(mut t) = TRACKER.lock() {
            t.remove(handle, path.as_deref());
        }
    }

    // A device can disappear between reading its header and resolving the
    // interface name. Throttle failed lookups too, independently per handle.
    fn sampled_path(
        &mut self,
        handle: usize,
        now: Instant,
        resolve: impl FnOnce() -> Option<String>,
    ) -> Option<&str> {
        use std::collections::hash_map::Entry;
        let path = match self.handles.entry(handle) {
            Entry::Occupied(e) => {
                let (path, at) = e.into_mut();
                if now.saturating_duration_since(*at) < SAMPLE {
                    return None;
                }
                *at = now;
                path
            }
            Entry::Vacant(e) => &mut e.insert((None, now)).0,
        };
        if path.is_none() {
            *path = resolve().filter(|s| !s.is_empty());
        }
        path.as_deref()
    }

    pub fn observe(&mut self, message: isize) {
        self.observe_with_keyboard(message, || {});
    }

    /// Notify the local shortcut handler before per-device sampling. Only the
    /// header is read, and the callback receives no device or key data.
    pub fn observe_with_keyboard(&mut self, message: isize, keyboard: impl FnOnce()) {
        use windows_sys::Win32::UI::Input::*;
        let mut header = RAWINPUTHEADER::default();
        let size = size_of::<RAWINPUTHEADER>() as u32;
        let mut bytes = size;
        // SAFETY: user32 validates the message handle, and the only output
        // buffer is exactly the size of a header, without a payload.
        if unsafe {
            GetRawInputData(
                message as _,
                RID_HEADER,
                (&raw mut header).cast(),
                &mut bytes,
                size,
            )
        } != size
            || header.hDevice.is_null()
        {
            return;
        }
        let kind = match header.dwType {
            RIM_TYPEMOUSE => "mouse",
            RIM_TYPEKEYBOARD => {
                keyboard();
                "keyboard"
            }
            _ => return,
        };
        let now = Instant::now();
        crate::screen::human_input();
        let handle = header.hDevice as usize;
        let Some(path) = self.sampled_path(handle, now, || listener::name(handle)) else {
            return;
        };
        if let Ok(mut t) = TRACKER.lock() {
            t.record(path, kind, handle, now, crate::hid::hotplug_revision());
            CHANGED.store(true, Ordering::Release);
        }
    }
}

impl Drop for Sources {
    fn drop(&mut self) {
        if self.window != 0
            && let Ok(mut t) = TRACKER.lock()
            && t.listener.window == self.window
        {
            t.bind(0, [false; 2]);
        }
    }
}

#[cfg(test)]
mod tests;
