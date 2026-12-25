//! Shared discovery for the monitor only. hidapi on Windows opens every HID
//! interface (including unrelated keyboards and mice) to read its strings.
//! A timer for one receiver must not do this to every peripheral on every tick.
use hidapi::{DeviceInfo, HidApi, HidResult};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};
use windows_sys::Win32::Devices::{
    DeviceAndDriverInstallation::*, HumanInterfaceDevice::GUID_DEVINTERFACE_HID,
};

type Sizes = (u16, u16, u16);
type Paths = BTreeSet<String>;

struct Entry {
    index: usize,
    unit: String,
    sizes: OnceLock<Sizes>,
}
struct Inventory {
    epoch: u64,
    api: Arc<HidApi>,
    entries: BTreeMap<String, Entry>,
    paths: Paths,
    sessions: super::session::Pool,
}
static CURRENT: RwLock<Option<Arc<Inventory>>> = RwLock::new(None);
static REBUILD: Mutex<()> = Mutex::new(());
static EPOCH: AtomicU64 = AtomicU64::new(0);
static WATCHERS: AtomicUsize = AtomicUsize::new(0);
static HOTPLUG: AtomicU64 = AtomicU64::new(0);

/// Only real interface changes wake independent schedules. Configuration
/// Manager callbacks can arrive several times for a composite receiver.
pub fn hotplug_revision() -> u64 {
    HOTPLUG.load(Ordering::Acquire)
}

pub fn device_broadcast() {
    if WATCHERS.load(Ordering::Acquire) == 0 {
        // Fallback for systems that refused the narrower HID subscription.
        HOTPLUG.fetch_add(1, Ordering::Release);
    }
    super::notify_change();
}

pub fn invalidate_inventory() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
}

unsafe extern "system" fn changed(
    _: HCMNOTIFICATION,
    _: *const c_void,
    _: CM_NOTIFY_ACTION,
    _: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    // Even removal and reinsertion at the same path invalidate identity,
    // release number, report lengths and HID collections. No I/O in callbacks.
    invalidate_inventory();
    HOTPLUG.fetch_add(1, Ordering::Release);
    super::notify_change();
    0
}

struct Watch(HCMNOTIFICATION);
impl Drop for Watch {
    fn drop(&mut self) {
        if !self.0.is_null() {
            WATCHERS.fetch_sub(1, Ordering::AcqRel);
            invalidate_inventory();
            // SAFETY: this thread owns the registration and is not the callback.
            unsafe { CM_Unregister_Notification(self.0) };
        }
    }
}

/// Own the subscription on the desktop controller thread. CLI discovery,
/// explicit probes and sessions without a functioning subscription stay fresh.
pub fn watch_inventory() -> impl Drop {
    let filter = CM_NOTIFY_FILTER {
        cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
        u: CM_NOTIFY_FILTER_0 {
            DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                ClassGuid: GUID_DEVINTERFACE_HID,
            },
        },
        ..Default::default()
    };
    let mut handle = null_mut();
    // SAFETY: valid filter/output storage, callback uses only process statics.
    if unsafe { CM_Register_Notification(&filter, null(), Some(changed), &mut handle) }
        != CR_SUCCESS
    {
        return Watch(null_mut());
    }
    invalidate_inventory();
    WATCHERS.fetch_add(1, Ordering::AcqRel);
    Watch(handle)
}

// Query Configuration Manager's list of paths, without opening any devices.
// This double-check also catches notifications not yet dispatched to us.
fn paths() -> Option<Paths> {
    let class = &GUID_DEVINTERFACE_HID;
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    for _ in 0..3 {
        let mut len = 0;
        // SAFETY: len receives the required number of UTF-16 code units.
        if unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, class, null(), flags) }
            != CR_SUCCESS
        {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: buf contains len writable code units. Retry hotplug races.
        match unsafe { CM_Get_Device_Interface_ListW(class, null(), buf.as_mut_ptr(), len, flags) }
        {
            CR_BUFFER_SMALL => continue,
            CR_SUCCESS => {
                return buf
                    .split(|&c| c == 0)
                    .take_while(|s| !s.is_empty())
                    .map(|p| String::from_utf16(p).ok().map(|p| p.to_ascii_lowercase()))
                    .collect();
            }
            _ => return None,
        }
    }
    None
}

fn current() -> Option<Arc<Inventory>> {
    let cache = CURRENT.read().ok()?;
    cache
        .as_ref()
        .filter(|c| {
            c.epoch == EPOCH.load(Ordering::Acquire) && WATCHERS.load(Ordering::Acquire) != 0
        })
        .cloned()
}

fn valid(
    previous: &Paths,
    now: &Paths,
    known: &BTreeMap<String, Entry>,
    accessible: impl Fn(&str) -> bool,
) -> bool {
    // A busy interface skipped by hidapi must be discovered as soon as it
    // becomes readable, without reopening all its healthy neighbours.
    previous == now && now.iter().all(|p| known.contains_key(p) || !accessible(p))
}

pub fn inventory_ids() -> HidResult<Arc<HidApi>> {
    api()
}
fn enumerate() -> HidResult<Arc<HidApi>> {
    let api = HidApi::new()?;
    super::access::enumerate(&api);
    Ok(Arc::new(api))
}

// SetupAPI's container groups sibling collections. No report or device handle
// is required. Never expose the container GUID, local path or serial number.
fn containers() -> BTreeMap<String, String> {
    let class = GUID_DEVINTERFACE_HID;
    let Some(list) = crate::windows_devices::pnp::Devices::present(Some(&class)) else {
        return BTreeMap::new();
    };
    list.interfaces(class)
        .filter_map(|(path, node)| {
            let id = node.container(&path);
            (id.starts_with('{') && id != "{00000000-0000-0000-FFFF-FFFFFFFFFFFF}")
                .then(|| (path.to_ascii_lowercase(), super::opaque(id.as_bytes())))
        })
        .collect()
}
fn label(d: &DeviceInfo) -> String {
    super::engine::key((d.vendor_id(), d.product_id()))
}
pub(super) fn unit(d: &DeviceInfo) -> String {
    current()
        .and_then(|c| {
            c.entries
                .get(&d.path().to_string_lossy().to_ascii_lowercase())
                .map(|e| e.unit.clone())
        })
        .unwrap_or_else(|| label(d))
}
pub(super) fn units() -> BTreeMap<String, String> {
    let Some(c) = current() else {
        return BTreeMap::new();
    };
    let mut names = BTreeMap::new();
    for d in c.api.device_list() {
        if let Some(e) = c
            .entries
            .get(&d.path().to_string_lossy().to_ascii_lowercase())
        {
            names
                .entry(e.unit.clone())
                .or_insert_with(|| super::product(d, "USB HID"));
        }
    }
    names
}
pub(super) fn api() -> HidResult<Arc<HidApi>> {
    if WATCHERS.load(Ordering::Acquire) == 0 {
        return enumerate();
    }
    // Serialize only discovery, never an exchange, listener or wait for a reply.
    let _guard = REBUILD.lock().unwrap_or_else(|e| e.into_inner());
    let epoch = EPOCH.load(Ordering::Acquire);
    let Some(now) = paths() else {
        invalidate_inventory();
        return enumerate();
    };
    if let Some(c) = current()
        && valid(&c.paths, &now, &c.entries, |path| {
            crate::windows_devices::pnp::open(path, 0).is_some()
        })
        && epoch == EPOCH.load(Ordering::Acquire)
    {
        return Ok(c.api.clone());
    }
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = None;
    let api = enumerate()?;
    let containers = containers();
    let entries: BTreeMap<_, _> = api
        .device_list()
        .enumerate()
        .map(|(index, d)| {
            let path = d.path().to_string_lossy().to_ascii_lowercase();
            let mut unit = label(d);
            if let Some(hash) = containers.get(&path) {
                unit.push('@');
                unit.push_str(hash);
            }
            (
                path,
                Entry {
                    unit,
                    index,
                    sizes: OnceLock::new(),
                },
            )
        })
        .collect();
    if entries.keys().all(|p| now.contains(p)) && epoch == EPOCH.load(Ordering::Acquire) {
        let snapshot = Inventory {
            sessions: Default::default(),
            epoch,
            api: api.clone(),
            entries,
            paths: now,
        };
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(snapshot));
    }
    Ok(api)
}

// Never reuse a handle for an independently enumerated API, a previous
// inventory, or a different collection of a composite USB device.
pub(super) fn session(info: &DeviceInfo, api: &HidApi) -> Option<super::session::Slot> {
    let inventory = current()?;
    if !std::ptr::eq(api, &*inventory.api) {
        return None;
    }
    let index = inventory
        .entries
        .get(&info.path().to_str().ok()?.to_ascii_lowercase())?
        .index;
    if !std::ptr::eq(inventory.api.device_list().nth(index)?, info) {
        return None;
    }
    Some(inventory.sessions.slot(index))
}

// A reused device path and release number do not prove continuity across
// unplug, suspend or a rule replacement. Compare at dispatch and completion.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ReadStamp {
    inventory: u64,
    hardware: u64,
    rules: u64,
}
impl ReadStamp {
    pub fn capture() -> Self {
        Self {
            inventory: generation(),
            hardware: hotplug_revision(),
            rules: super::custom::native::revision(),
        }
    }
    pub fn current(self) -> bool {
        self == Self::capture()
    }
    pub fn reconcile<T>(self, now: Self, attempted: (Option<T>, bool)) -> (Option<T>, bool) {
        if self == now { attempted } else { (None, true) }
    }
}
pub(super) fn generation() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

pub(super) fn lengths(info: &DeviceInfo) -> Option<Sizes> {
    let path = info.path().to_str().ok()?;
    if let Some(c) = current()
        && let Some(entry) = c.entries.get(&path.to_ascii_lowercase())
        && c.api
            .device_list()
            .nth(entry.index)
            .is_some_and(|d| std::ptr::eq(d, info))
    {
        if let Some(sizes) = entry.sizes.get() {
            return Some(*sizes);
        }
        let sizes = crate::windows_devices::hid_lengths(path)?;
        let _ = entry.sizes.set(sizes);
        return Some(sizes);
    }
    crate::windows_devices::hid_lengths(path)
}

pub(crate) fn identity(path: &str) -> Option<((u16, u16), (u16, u16))> {
    let c = current()?;
    let entry = c.entries.get(&path.to_ascii_lowercase())?;
    let d = c.api.device_list().nth(entry.index)?;
    if d.usage_page() == 0 || d.vendor_id() == 0 {
        return None;
    }
    Some(((d.vendor_id(), d.product_id()), (d.usage_page(), d.usage())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_reports_and_timeouts_cannot_cross_inventory_or_decoder_changes() {
        let initial = ReadStamp {
            inventory: 5,
            hardware: 9,
            rules: 3,
        };
        for changed in [
            ReadStamp {
                inventory: 6,
                ..initial
            },
            ReadStamp {
                hardware: 10,
                ..initial
            },
            ReadStamp {
                rules: 4,
                ..initial
            },
        ] {
            for value in [Some(0), Some(79), Some(100), None] {
                assert_eq!(initial.reconcile(changed, (value, false)), (None, true));
                assert_eq!(initial.reconcile(initial, (value, false)), (value, false));
            }
        }
    }
    fn known(paths: &Paths) -> BTreeMap<String, Entry> {
        paths
            .iter()
            .enumerate()
            .map(|(index, p)| {
                (
                    p.clone(),
                    Entry {
                        index,
                        unit: String::new(),
                        sizes: OnceLock::new(),
                    },
                )
            })
            .collect()
    }

    #[test]
    fn timer_ticks_do_not_touch_unrelated_composite_interfaces() {
        let now: Paths = (0..7).map(|i| format!("receiver/collection-{i}")).collect();
        let devices = known(&now);
        for _ in (0..300).step_by(3) {
            assert!(valid(&now, &now, &devices, |_| panic!("unexpected open")));
        }
        let mut changed = now.clone();
        changed.remove("receiver/collection-2");
        assert!(!valid(&now, &changed, &devices, |_| false));
        changed.insert("replacement".to_owned());
        assert!(!valid(&now, &changed, &devices, |_| false));
        assert!(!valid(&now, &Paths::new(), &devices, |_| false));
        assert!(!valid(&Paths::new(), &now, &BTreeMap::new(), |_| false));
    }

    #[test]
    fn only_temporarily_unavailable_interfaces_are_retried() {
        let paths: Paths = ["ready", "busy"].map(String::from).into();
        let mut devices = known(&paths);
        devices.remove("busy");
        for available in [false, true] {
            assert_eq!(
                valid(&paths, &paths, &devices, |path| {
                    assert_eq!(path, "busy");
                    available
                }),
                !available
            );
        }
    }

    #[test]
    #[ignore = "Reads local Windows HID metadata; run alone with a stable set of peripherals"]
    fn attached_inventory_reuse() {
        let watch = watch_inventory();
        assert_ne!(WATCHERS.load(Ordering::Acquire), 0);
        let initial = api().unwrap();
        let count = initial.device_list().count();
        assert!(count > 0);
        let first = initial
            .device_list()
            .find(|d| lengths(d).is_some())
            .unwrap();
        let sizes = lengths(first).unwrap();
        let path = first.path().to_str().unwrap().to_ascii_lowercase();
        assert_eq!(current().unwrap().entries[&path].sizes.get(), Some(&sizes));
        let n = current().unwrap().paths.len();
        let revision = hotplug_revision();
        device_broadcast();
        assert_eq!(hotplug_revision(), revision);
        assert!(Arc::ptr_eq(&initial, &api().unwrap()));
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    for _ in 0..100 {
                        assert!(Arc::ptr_eq(&initial, &api().unwrap()));
                        assert_eq!(lengths(first), Some(sizes));
                    }
                });
            }
        });
        println!(
            "present={n} readable={count} concurrent lookups=300, all reused one HID inventory"
        );
        if std::env::var_os("BATTERYHUB_TEST_STEADY_INVENTORY").is_some() {
            for i in 1..=22 {
                std::thread::sleep(std::time::Duration::from_secs(3));
                assert!(
                    Arc::ptr_eq(&initial, &api().unwrap()),
                    "unexpected rebuild at tick {i}"
                );
            }
            println!("66 s / 22 real discovery ticks: no repeated full enumeration");
        }
        invalidate_inventory();
        assert!(current().is_none());
        let fresh = api().unwrap();
        assert!(!Arc::ptr_eq(&initial, &fresh));
        assert!(Arc::ptr_eq(&fresh, &api().unwrap()));
        // Simulate replug at the exact same path, between two polling rounds.
        // SAFETY: this callback only accesses statics and ignores the event payload.
        unsafe {
            changed(
                null_mut(),
                null(),
                CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL,
                null(),
                0,
            );
        }
        assert_ne!(hotplug_revision(), revision);
        assert!(current().is_none());
        assert!(!Arc::ptr_eq(&fresh, &api().unwrap()));
        drop(watch);
        assert!(current().is_none());
    }
}
