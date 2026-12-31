//! Local, short-lived link evidence. Never read a key, button or coordinate.
//! Raw Input and the battery interface can be different HID collections.
use crate::Device;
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
            self.paths.insert(path_key(path), group.to_owned());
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
        if let Ok(mut t) = TRACKER.lock() {
            let old = std::mem::replace(&mut t.inventory, self);
            let Tracker {
                inventory,
                recent,
                observed,
            } = &mut *t;
            observed.retain(|path, _| {
                inventory
                    .paths
                    .get(path)
                    .is_some_and(|group| old.paths.get(path) == Some(group))
            });
            recent.retain(|(path, _), at| {
                at.elapsed() < SCAN_WAKE
                    && (old.paths.is_empty() || old.paths.get(path) == inventory.paths.get(path))
            });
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
    recent: HashMap<(String, &'static str), Instant>,
    // Only retain whether the current attachment has produced Raw Input.
    // An inventory entry alone does not prove that wake hints are available.
    observed: HashMap<String, &'static str>,
}
impl Tracker {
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
        self.observed.iter().any(|(path, kind)| {
            *kind == device.kind && self.resolve(devices, path, kind) == Some(device.key.as_str())
        })
    }

    // Before the first raw event, only a unique physical receiver can rely
    // on the coarser session clock. Never downgrade an ambiguous raw path.
    fn unobserved_receiver(&self, d: &Device, devices: &[Device], now: Instant) -> bool {
        let Some(group) = self.inventory.group(d) else {
            return false;
        };
        !devices
            .iter()
            .any(|other| d.key != other.key && self.inventory.group(other) == Some(group))
            && !self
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

pub(crate) fn recent_keys(devices: &[Device]) -> HashSet<String> {
    TRACKER
        .lock()
        .map(|t| t.recent_keys(devices, Instant::now()))
        .unwrap_or_default()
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
pub(crate) fn quiet_source(pair: Product, kind: &str) -> bool {
    TRACKER
        .try_lock()
        .is_ok_and(|t| t.quiet_source(pair, kind, Instant::now()))
}
pub(crate) fn can_identify(device: &Device, devices: &[Device]) -> bool {
    TRACKER
        .try_lock()
        .is_ok_and(|t| t.can_identify(device, devices))
}
pub(crate) fn unobserved_receiver(device: &Device, devices: &[Device]) -> bool {
    TRACKER
        .try_lock()
        .is_ok_and(|t| t.unobserved_receiver(device, devices, Instant::now()))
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
}
impl Sources {
    pub fn remove(&mut self, handle: usize) {
        if let Some((Some(path), _)) = self.handles.remove(&handle)
            && let Ok(mut t) = TRACKER.lock()
        {
            t.recent.retain(|(p, _), _| p != &path);
            t.observed.remove(&path);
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
        let Some(path) = self.sampled_path(handle, now, || {
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            // SAFETY: RIDI_DEVICENAME sizes are in UTF-16 code units.
            let len = unsafe {
                GetRawInputDeviceInfoW(
                    header.hDevice,
                    RIDI_DEVICENAME,
                    buf.as_mut_ptr().cast(),
                    &mut n,
                )
            };
            let name = buf.get(..len as usize)?;
            Some(path_key(
                String::from_utf16_lossy(name).trim_end_matches('\0'),
            ))
        }) else {
            return;
        };
        if let Ok(mut t) = TRACKER.lock() {
            t.recent
                .retain(|_, at| now.saturating_duration_since(*at) < SCAN_WAKE);
            if t.inventory.paths.contains_key(path) && t.observed.get(path) != Some(&kind) {
                t.observed.insert(path.to_owned(), kind);
            }
            t.recent.insert((path.to_owned(), kind), now);
            CHANGED.store(true, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests;
