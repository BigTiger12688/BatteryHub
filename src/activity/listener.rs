//! A HID interface alone does not mean our window receives its input.
//! Match the registered window, Raw Input type and physical path. Keep
//! this evidence separate from actual WM_INPUT events.
use super::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const CHECK_LISTENER: u32 = WM_APP + 8;
const CHECK_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct Listener {
    pub(super) window: usize,
    pub(super) subscriptions: [bool; 2],
    revision: u64,
    hardware: u64,
    paths: HashMap<String, Route>,
    // Every check is posted by the existing scheduler. No timer, HID
    // enumeration, synchronous cross-thread message or device request.
    last_check: Option<Instant>,
    pending: bool,
    blocked: [bool; 2],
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
        self.last_check = None;
        self.pending = false;
        self.blocked = [false; 2];
    }

    pub(super) fn allows(&self, kind: &str) -> bool {
        match kind {
            "mouse" => !self.blocked[0],
            "keyboard" => !self.blocked[1],
            _ => false,
        }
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
    let mut entries = devices
        .iter()
        .filter(|d| d.usUsagePage == 1 && d.usUsage == usage);
    window != 0
        && entries
            .next()
            .is_some_and(|d| d.hwndTarget as usize == window && d.dwFlags & RIDEV_INPUTSINK != 0)
        && entries.next().is_none()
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
    assert!(!registered(&[d, d], 2, 6));
    assert!(!registered(&[d], 2, 2));
    assert!(!registered(&[d], 3, 6));
    d.dwFlags = RIDEV_INPUTSINK;
    assert!(registered(&[d], 2, 6));
    d.dwFlags = RIDEV_DEVNOTIFY;
    assert!(!registered(&[d], 2, 6));
}

fn subscriptions(window: usize) -> [bool; 2] {
    let mut devices = [RAWINPUTDEVICE::default(); 32];
    let mut n = devices.len() as u32;
    // SAFETY: devices has n writable entries and the Win32 element size.
    // Overflow and failures disable this hint.
    let count = unsafe {
        GetRegisteredRawInputDevices(
            devices.as_mut_ptr(),
            &mut n,
            size_of::<RAWINPUTDEVICE>() as u32,
        )
    };
    let registered_devices = devices.get(..count as usize).unwrap_or_default();
    [2, 6].map(|usage| registered(registered_devices, window, usage))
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
    let [has_mouse, has_keyboard] = subscriptions(window);
    let mouse = mouse && has_mouse;
    let keyboard = keyboard && has_keyboard;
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
    pub(super) fn bind(&mut self, window: usize, subscriptions: [bool; 2]) {
        self.listener.bind(window);
        self.listener.subscriptions = subscriptions;
        self.observed.clear();
        self.recent.clear();
        self.early.clear();
    }

    fn availability(&mut self, current: [bool; 2]) {
        let l = &mut self.listener;
        let blocked = [0, 1].map(|i| l.subscriptions[i] && !current[i]);
        if blocked == l.blocked {
            return;
        }
        l.blocked = blocked;
        l.revision += 1;
        // Drop only affected sources. Restoring a registration doesn't
        // prove that the old attachment is still the one sending input.
        l.paths
            .retain(|_, r| !blocked[usize::from(r.kind == "keyboard")]);
        self.observed.retain(|_, kind| l.allows(kind));
        self.recent.retain(|(_, kind), _| l.allows(kind));
        self.early
            .retain(|path, _| self.recent.keys().any(|(p, _)| path == p));
    }

    pub(super) fn check_due(&mut self, now: Instant) -> Option<usize> {
        let l = &mut self.listener;
        if l.window == 0
            || !l.subscriptions.contains(&true)
            || l.last_check
                .is_some_and(|at| now.saturating_duration_since(at) < CHECK_INTERVAL)
        {
            return None;
        }
        l.last_check = Some(now);
        if l.pending {
            // A posted message was not handled within one whole interval.
            // Don't keep adding messages to a stalled queue.
            self.availability([false; 2]);
            return None;
        }
        l.pending = true;
        Some(l.window)
    }

    pub(super) fn checked(&mut self, window: usize, current: [bool; 2]) {
        if self.listener.window == window && self.listener.pending {
            self.listener.pending = false;
            self.availability(current);
        }
    }

    pub(super) fn sync_hardware(&mut self, hardware: u64) {
        let old = self.listener.hardware;
        if old != hardware {
            self.advance(hardware, &crate::hid::Refresh::since(false, old, hardware));
        }
    }

    // Reuse only confirmed, untouched input routes. A gap in the journal
    // (including resume) reports every product changed. A mixed or unknown
    // container cannot be exonerated by one VID:PID alone.
    pub(super) fn advance(&mut self, hardware: u64, changes: &crate::hid::Refresh) {
        let inventory = &self.inventory;
        self.listener.paths.retain(|path, _| {
            let Some(group) = inventory.paths.get(path) else {
                return false;
            };
            inventory.owners.get(group).is_some_and(|owner| {
                owner.is_some_and(|pair| {
                    inventory.products.get(&pair).and_then(Option::as_ref) == Some(group)
                        && !changes.includes(pair)
                })
            })
        });
        let retained = &self.listener.paths;
        self.observed.retain(|path, _| retained.contains_key(path));
        self.recent
            .retain(|(path, _), _| retained.contains_key(path));
        self.early.clear();
        self.listener.hardware = hardware;
    }

    pub(super) fn current_route(
        &self,
        path: &str,
        kind: &str,
        handle: usize,
        hardware: u64,
    ) -> bool {
        self.listener.hardware == hardware
            && self
                .listener
                .paths
                .get(path)
                .is_some_and(|r| r.kind == kind && r.handle == handle)
    }

    pub(super) fn install(
        &mut self,
        inventory: Inventory,
        sources: Option<Snapshot>,
        now: Instant,
        hardware: u64,
    ) {
        self.sync_hardware(hardware);
        let old = std::mem::replace(&mut self.inventory, inventory);
        let listener = &mut self.listener;
        let mut paths = sources
            .filter(|s| s.hardware == hardware && s.revision == listener.revision)
            .map(|s| s.paths)
            .unwrap_or_default();
        let same_group = |path: &str| {
            self.inventory.paths.get(path).is_some_and(|group| {
                old.paths.get(path) == Some(group)
                    && old.owners.get(group) == self.inventory.owners.get(group)
            })
        };
        let previous = |path: &str, route: &Route| {
            listener.paths.get(path).filter(|prev| {
                listener.hardware == hardware
                    && same_group(path)
                    && prev.handle == route.handle
                    && prev.kind == route.kind
            })
        };
        paths.retain(|path, route| {
            if !listener.allows(route.kind) {
                return false;
            }
            if let Some(prev) = previous(path, route) {
                route.since = prev.since;
            }
            self.inventory.paths.contains_key(path)
        });
        let unchanged = |path: &str| {
            paths
                .get(path)
                .and_then(|route| previous(path, route))
                .is_some()
        };
        self.observed.retain(|path, _| unchanged(path));
        self.recent.retain(|(path, kind), at| {
            if now.saturating_duration_since(*at) >= SCAN_WAKE {
                return false;
            }
            if self.early.contains_key(path) && self.inventory.paths.contains_key(path) {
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

    pub(super) fn single_device(&self, device: &Device, devices: &[Device]) -> bool {
        let Some(group) = self.inventory.group(device) else {
            return false;
        };
        !devices.iter().any(|d| {
            d.key != device.key
                && (self.inventory.group(d) == Some(group)
                    || [d.input_id, d.usb_id].into_iter().flatten().any(|id| {
                        self.inventory.products.get(&id).and_then(Option::as_deref) == Some(group)
                    }))
        })
    }

    pub(super) fn listening_since(
        &self,
        device: &Device,
        devices: &[Device],
        now: Instant,
        hardware: u64,
    ) -> Option<Instant> {
        if !self.single_device(device, devices) {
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
        if !self.unobserved_group(group, now) {
            return None;
        }
        self.listener_since(pair, kind, hardware)
    }

    pub(super) fn listener_since(
        &self,
        pair: Product,
        kind: &str,
        hardware: u64,
    ) -> Option<Instant> {
        let group = self.inventory.products.get(&pair)?.as_ref()?;
        if self.listener.hardware != hardware || !self.listener.allows(kind) {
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

pub(super) fn check(now: Instant) {
    let Some(window) = TRACKER.lock().ok().and_then(|mut t| t.check_due(now)) else {
        return;
    };
    // SAFETY: this private message conveys no pointers or external data.
    // The listener window can disappear during shutdown. Fail closed.
    if unsafe { PostMessageW(window as _, CHECK_LISTENER, 0, 0) } == 0
        && let Ok(mut t) = TRACKER.lock()
    {
        t.checked(window, [false; 2]);
    }
}

impl Sources {
    pub fn check_listener(&self) {
        // The message pump itself is alive. Check process-wide registration
        // outside the tracker lock, independently for mouse and keyboard.
        let live = subscriptions(self.window);
        if let Ok(mut t) = TRACKER.lock() {
            t.checked(self.window, live);
        }
    }
}
