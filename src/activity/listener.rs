//! A HID interface alone does not mean our window receives its input.
//! Match the registered window, Raw Input type and physical path. Keep
//! this evidence separate from actual WM_INPUT events.
use super::*;
use windows_sys::Win32::UI::Input::*;

#[derive(Default)]
pub(super) struct Listener {
    pub(super) window: usize,
    pub(super) subscriptions: [bool; 2],
    revision: u64,
    hardware: u64,
    paths: HashMap<String, Route>,
}

pub(super) struct Route {
    pub(super) handle: usize,
    pub(super) kind: &'static str,
    pub(super) since: Instant,
}

pub(super) struct Snapshot {
    pub(super) revision: u64,
    pub(super) hardware: u64,
    pub(super) paths: HashMap<String, Route>,
}

impl Listener {
    pub(super) fn bind(&mut self, window: usize) {
        self.window = window;
        self.subscriptions = [false; 2];
        self.revision += 1;
        self.paths.clear();
    }
}

pub(super) fn name(handle: usize) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    // SAFETY: RIDI_DEVICENAME sizes are in UTF-16 code units. A stale
    // handle or insufficient buffer yields UINT_MAX, rejected by get().
    let len = unsafe {
        GetRawInputDeviceInfoW(
            handle as _,
            RIDI_DEVICENAME,
            buf.as_mut_ptr().cast(),
            &mut n,
        )
    };
    let name = buf.get(..len as usize)?;
    Some(path_key(
        String::from_utf16_lossy(name).trim_end_matches('\0'),
    ))
}

fn registered(devices: &[RAWINPUTDEVICE], window: usize, usage: u16) -> bool {
    // Windows can return 0x100 for a successful 0x2100 registration.
    // DEVNOTIFY is checked at registration, not inferred from readback.
    window != 0
        && devices.iter().any(|d| {
            d.usUsagePage == 1
                && d.usUsage == usage
                && d.hwndTarget as usize == window
                && d.dwFlags & RIDEV_INPUTSINK != 0
        })
}

#[test]
fn only_background_registration_for_our_window_can_supply_wakes() {
    let mut d = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
        hwndTarget: 2usize as _,
    };
    assert!(registered(&[d], 2, 6));
    assert!(!registered(&[d], 2, 2));
    assert!(!registered(&[d], 3, 6));
    d.dwFlags = RIDEV_INPUTSINK;
    assert!(registered(&[d], 2, 6));
    d.dwFlags = RIDEV_DEVNOTIFY;
    assert!(!registered(&[d], 2, 6));
}

pub(super) fn capture(inventory: &Inventory) -> Option<Snapshot> {
    let (window, revision, [mouse, keyboard]) = {
        let t = TRACKER.lock().ok()?;
        (
            t.listener.window,
            t.listener.revision,
            t.listener.subscriptions,
        )
    };
    if window == 0 || !(mouse || keyboard) {
        return None;
    }
    let hardware = crate::hid::hotplug_revision();
    let mut devices = [RAWINPUTDEVICE::default(); 32];
    let mut n = devices.len() as u32;
    // SAFETY: both arrays have n writable entries and the corresponding
    // Win32 element size. Overflow and failures disable this hint.
    let count = unsafe {
        GetRegisteredRawInputDevices(
            devices.as_mut_ptr(),
            &mut n,
            size_of::<RAWINPUTDEVICE>() as u32,
        )
    };
    let devices = devices.get(..count as usize)?;
    let mouse = mouse && registered(devices, window, 2);
    let keyboard = keyboard && registered(devices, window, 6);
    if !mouse && !keyboard {
        return None;
    }
    let mut inputs = [RAWINPUTDEVICELIST::default(); 256];
    let mut n = inputs.len() as u32;
    // SAFETY: inputs holds n RAWINPUTDEVICELIST entries.
    let count = unsafe {
        GetRawInputDeviceList(
            inputs.as_mut_ptr(),
            &mut n,
            size_of::<RAWINPUTDEVICELIST>() as u32,
        )
    };
    let mut paths = HashMap::new();
    let mut ambiguous = HashSet::new();
    let since = Instant::now();
    for item in inputs.get(..count as usize)? {
        let kind = match item.dwType {
            RIM_TYPEMOUSE if mouse => "mouse",
            RIM_TYPEKEYBOARD if keyboard => "keyboard",
            _ => continue,
        };
        let handle = item.hDevice as usize;
        let Some(path) = name(handle) else {
            continue;
        };
        let Some(group) = inventory.paths.get(&path) else {
            continue;
        };
        if paths
            .insert(
                path,
                Route {
                    handle,
                    kind,
                    since,
                },
            )
            .is_some()
        {
            // A collision in a composite interface must not suppress
            // reliable hints from unrelated receivers.
            ambiguous.insert(group);
        }
    }
    if !ambiguous.is_empty() {
        paths.retain(|path, _| !ambiguous.contains(&inventory.paths[path]));
    }
    Some(Snapshot {
        revision,
        hardware,
        paths,
    })
}

impl Tracker {
    pub(super) fn install(
        &mut self,
        inventory: Inventory,
        sources: Option<Snapshot>,
        now: Instant,
        hardware: u64,
    ) {
        let old = std::mem::replace(&mut self.inventory, inventory);
        let listener = &mut self.listener;
        let mut paths = sources
            .filter(|s| s.hardware == hardware && s.revision == listener.revision)
            .map(|s| s.paths)
            .unwrap_or_default();
        let same_group = |path: &str| {
            self.inventory
                .paths
                .get(path)
                .is_some_and(|group| old.paths.get(path) == Some(group))
        };
        paths.retain(|path, route| {
            if listener.hardware == hardware
                && same_group(path)
                && let Some(prev) = listener.paths.get(path)
                && prev.handle == route.handle
                && prev.kind == route.kind
            {
                route.since = prev.since;
            }
            self.inventory.paths.contains_key(path)
        });
        let unchanged = |path: &str| {
            same_group(path)
                && !matches!((listener.paths.get(path), paths.get(path)), (Some(a), Some(b))
                    if a.handle != b.handle || a.kind != b.kind)
        };
        self.observed.retain(|path, _| unchanged(path));
        self.recent.retain(|(path, kind), at| {
            if now.saturating_duration_since(*at) >= SCAN_WAKE {
                return false;
            }
            if !old.paths.contains_key(path) && self.inventory.paths.contains_key(path) {
                // WM_INPUT can precede the first HID enumeration. Require
                // the same currently registered path and kind before using
                // that event. Keep its original time even on a slow scan.
                if paths.get(path).is_some_and(|r| {
                    r.kind == *kind && self.early.get(path) == Some(&(r.handle, hardware))
                }) {
                    self.observed.insert(path.clone(), kind);
                    return true;
                }
                return false;
            }
            unchanged(path) || !old.paths.contains_key(path)
        });
        self.early.retain(|path, _| {
            !self.inventory.paths.contains_key(path) && self.recent.keys().any(|(p, _)| path == p)
        });
        listener.paths = paths;
        listener.hardware = hardware;
    }

    pub(super) fn remove(&mut self, handle: usize, sampled: Option<&str>) {
        // A handle can disappear before its first WM_INPUT. Invalidate
        // in-flight enumeration even if that handle had no cached name.
        self.listener.revision += 1;
        self.listener.paths.retain(|path, r| {
            if r.handle == handle {
                self.recent.retain(|(p, _), _| p != path);
                self.early.remove(path);
                self.observed.remove(path);
                return false;
            }
            true
        });
        if let Some(path) = sampled {
            self.recent.retain(|(p, _), _| p != path);
            self.early.remove(path);
            self.observed.remove(path);
        }
    }

    pub(super) fn listening_since(
        &self,
        device: &Device,
        devices: &[Device],
        now: Instant,
        hardware: u64,
    ) -> Option<Instant> {
        let group = self.inventory.group(device)?;
        if devices.iter().any(|d| {
            d.key != device.key
                && (self.inventory.group(d) == Some(group)
                    || [d.input_id, d.usb_id].into_iter().flatten().any(|id| {
                        self.inventory.products.get(&id).and_then(Option::as_deref) == Some(group)
                    }))
        }) {
            return None;
        }
        self.quiet_listener(device.input_id?, &device.kind, now, hardware)
    }

    pub(super) fn quiet_listener(
        &self,
        pair: Product,
        kind: &str,
        now: Instant,
        hardware: u64,
    ) -> Option<Instant> {
        let group = self.inventory.products.get(&pair)?.as_ref()?;
        if self.listener.hardware != hardware || !self.unobserved_group(group, now) {
            return None;
        }
        self.listener
            .paths
            .iter()
            .filter(|(p, r)| r.kind == kind && self.inventory.paths.get(*p) == Some(group))
            .map(|(_, r)| r.since)
            .max()
    }
}
