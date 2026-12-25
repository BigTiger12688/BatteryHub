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
        let valid = group.starts_with('{') && group != "{00000000-0000-0000-FFFF-FFFFFFFFFFFF}";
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
            let Tracker { inventory, recent } = &mut *t;
            recent.retain(|(path, _), at| {
                at.elapsed() < FRESH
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
}
impl Tracker {
    fn active(&self, devices: &[Device], now: Instant) -> HashSet<String> {
        let mut active = self.recent_keys(devices, now);
        active.retain(|k| devices.iter().any(|d| d.key == *k && !d.live()));
        active
    }
    fn recent_keys(&self, devices: &[Device], now: Instant) -> HashSet<String> {
        let mut active = HashSet::new();
        for ((path, kind), at) in &self.recent {
            if now.saturating_duration_since(*at) >= FRESH {
                continue;
            }
            let Some(group) = self.inventory.paths.get(path) else {
                continue;
            };
            let mut matched = devices
                .iter()
                .filter(|d| d.kind == *kind && self.inventory.group(d) == Some(group.as_str()));
            // A receiver may have several slots. Even a live sibling counts.
            if let Some(d) = matched.next()
                && matched.next().is_none()
            {
                active.insert(d.key.clone());
            }
        }
        active
    }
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

/// Check input on this particular physical group. Input headers
/// are sampled at most once per 250 ms. No mouse coordinates or keys are read.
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
pub fn changed() -> bool {
    CHANGED.swap(false, Ordering::AcqRel)
}

/// Only used by the desktop control window. Never request RID_INPUT.
#[derive(Default)]
pub struct Sources {
    handles: HashMap<usize, (String, Instant)>,
}
impl Sources {
    pub fn remove(&mut self, handle: usize) {
        if let Some((path, _)) = self.handles.remove(&handle)
            && let Ok(mut t) = TRACKER.lock()
        {
            t.recent.retain(|(p, _), _| p != &path);
        }
    }

    pub fn observe(&mut self, message: isize) {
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
            RIM_TYPEKEYBOARD => "keyboard",
            _ => return,
        };
        let now = Instant::now();
        let handle = header.hDevice as usize;
        use std::collections::hash_map::Entry;
        let path = match self.handles.entry(handle) {
            Entry::Occupied(e) => {
                let (path, at) = e.into_mut();
                if now.duration_since(*at) < Duration::from_millis(250) {
                    return;
                }
                *at = now;
                path
            }
            Entry::Vacant(e) => {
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
                let Some(name) = buf.get(..len as usize) else {
                    return;
                };
                let path = path_key(String::from_utf16_lossy(name).trim_end_matches('\0'));
                &mut e.insert((path, now)).0
            }
        };
        if let Ok(mut t) = TRACKER.lock() {
            t.recent
                .retain(|_, at| now.saturating_duration_since(*at) < FRESH);
            t.recent.insert((path.clone(), kind), now);
            CHANGED.store(true, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests;
