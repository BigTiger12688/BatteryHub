//! Shared discovery for the monitor only. hidapi on Windows opens every HID
//! interface (including unrelated keyboards and mice) to read its strings.
//! A timer for one receiver must not do this to every peripheral on every tick.
use crate::windows_devices::HidRequestCaps;
use hidapi::{DeviceInfo, HidApi, HidResult};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::Devices::{
    DeviceAndDriverInstallation::*, HumanInterfaceDevice::GUID_DEVINTERFACE_HID,
};

mod receiver;
pub(super) use receiver::Receiver;

type Sizes = (u16, u16, u16);
type Paths = BTreeSet<String>;

struct Entry {
    index: usize,
    unit: String,
    sizes: OnceLock<Sizes>,
    request: Mutex<Option<Arc<HidRequestCaps>>>,
    descriptor: Arc<Descriptor>,
}

impl Entry {
    // This lock is private to support requests. Neither the steady-state
    // monitor nor a different interface waits for metadata collection.
    fn request_caps(
        &self,
        read: impl FnOnce() -> Option<HidRequestCaps>,
    ) -> Option<Arc<HidRequestCaps>> {
        let mut cache = self.request.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(data) = &*cache {
            return Some(Arc::clone(data));
        }
        let data = Arc::new(read()?);
        if *self.sizes.get_or_init(|| data.sizes) != data.sizes {
            return None;
        }
        if !data.incomplete {
            *cache = Some(Arc::clone(&data));
        }
        Some(data)
    }
}

/// Descriptor facts belong to this particular inventory, not to a VID/PID
/// or a path which can be reused after a hotplug. Never cache a battery value,
/// a denied read, or a failed descriptor lookup as an absent usage.
#[derive(Default)]
pub(crate) struct Descriptor {
    pub product: Product,
    pub usage: (u16, u16),
    absent: OnceLock<Box<[[u16; 2]]>>,
    pub(super) report_ids: OnceLock<super::flow::ReportIds>,
}

impl Descriptor {
    pub fn excludes(&self, usages: &[[u16; 2]]) -> bool {
        self.absent.get().is_some_and(|v| v.as_ref() == usages)
    }

    pub fn remember_absent(&self, usages: &[[u16; 2]]) {
        if !usages.is_empty() {
            self.absent.get_or_init(|| usages.into());
        }
    }
}
struct Inventory {
    epoch: u64,
    api: Arc<HidApi>,
    entries: BTreeMap<String, Entry>,
    paths: Paths,
    missing: BTreeMap<String, Unavailable>,
    unseen: Vec<(Product, Option<String>)>,
    retry: Mutex<Retry>,
    sessions: super::session::Pool,
}

/// Windows still lists this exact path, but the zero-access open used by
/// hidapi failed. Previous metadata can only veto a read or a disconnect.
/// It must never authorize opening a device, reusing a handle or a reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Unavailable {
    pub product: Product,
    pub collection: (u16, u16),
    pub release: u16,
    pub token: u64,
}

impl Inventory {
    fn hints(&self) -> BTreeMap<String, Unavailable> {
        let mut hints = self.missing.clone();
        for d in self.api.device_list() {
            hints.insert(
                d.path().to_string_lossy().to_ascii_lowercase(),
                Unavailable {
                    product: (d.vendor_id(), d.product_id()),
                    collection: (d.usage_page(), d.usage()),
                    release: d.release_number(),
                    token: super::path_token(d.path().to_bytes()),
                },
            );
        }
        hints
    }
}

pub(super) fn unavailable(api: &HidApi) -> Vec<Unavailable> {
    current()
        .filter(|c| std::ptr::eq(api, &*c.api))
        .map(|c| c.missing.values().cloned().collect())
        .unwrap_or_default()
}

// Multiple pollers can share a discovery pass. Do not repeat a failed
// CreateFile for each of them. No timer or extra scan is started here.
#[derive(Default)]
struct Retry {
    after: Option<Instant>,
    failures: u32,
}
impl Retry {
    fn due(&mut self, now: Instant) -> bool {
        if self.after.is_some_and(|deadline| now < deadline) {
            return false;
        }
        self.after = Some(now + Duration::from_millis(250 << self.failures.min(3)));
        self.failures = self.failures.saturating_add(1);
        true
    }
}
static CURRENT: RwLock<Option<Arc<Inventory>>> = RwLock::new(None);
static REBUILD: Mutex<()> = Mutex::new(());
static EPOCH: AtomicU64 = AtomicU64::new(0);
static WATCHERS: AtomicUsize = AtomicUsize::new(0);
static HOTPLUG: AtomicU64 = AtomicU64::new(0);
static WINDOWS_CHANGED: AtomicBool = AtomicBool::new(false);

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

/// A generic Windows device message can also mean a display, an audio
/// endpoint or a Bluetooth change. The independent HID callback remains
/// authoritative, including a replacement reusing the very same path.
pub fn windows_broadcast() {
    if WATCHERS.load(Ordering::Acquire) == 0 {
        device_broadcast();
    } else {
        WINDOWS_CHANGED.store(true, Ordering::Release);
    }
}

pub fn take_windows_change() -> bool {
    WINDOWS_CHANGED.swap(false, Ordering::AcqRel)
}

/// Called only on the poll thread, outside the monitor lock. If a
/// collection was inaccessible last time, let normal discovery retry it.
pub fn same_hid_inventory() -> bool {
    let Some(c) = current() else { return false };
    c.entries.len() == c.paths.len()
        && paths().is_some_and(|now| c.paths == now)
        && c.epoch == EPOCH.load(Ordering::Acquire)
        && WATCHERS.load(Ordering::Acquire) != 0
}

pub fn invalidate_inventory() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
}

/// An automatic resume can reset the USB transport without a path change.
/// Leave a gap in the change journal so readers discard pre-suspend handles
/// and replies. A manual refresh alone is not a physical disconnect.
pub fn resume_inventory() {
    invalidate_inventory();
    HOTPLUG.fetch_add(1, Ordering::AcqRel);
}

type Product = (u16, u16);
const HISTORY: usize = 64;
#[derive(Default)]
struct Changes(std::collections::VecDeque<(u64, Option<Product>)>);
static CHANGES: Mutex<Changes> = Mutex::new(Changes(std::collections::VecDeque::new()));
#[derive(Default, Clone)]
pub struct Refresh {
    all: bool,
    products: BTreeSet<Product>,
}
impl From<bool> for Refresh {
    fn from(all: bool) -> Self {
        Self {
            all,
            ..Default::default()
        }
    }
}
impl Refresh {
    pub fn with_retries(mut self, pairs: BTreeSet<Product>) -> Self {
        self.products.extend(pairs);
        self
    }
    pub fn since(force: bool, before: u64, after: u64) -> Self {
        if force || before == after {
            return force.into();
        }
        CHANGES
            .lock()
            .map_or_else(|_| true.into(), |events| events.since(before, after))
    }
    pub(super) fn includes(&self, pair: Product) -> bool {
        self.all || self.products.contains(&pair)
    }
    // Called on the standard worker, without the monitor lock. Full discovery
    // still owns the interface inventory. Only the set of queried receivers
    // is restricted, and only between two regular inventory deadlines.
    pub fn inventory_targets(&self) -> Option<BTreeSet<Product>> {
        if self.all
            || self.products.is_empty()
            || WATCHERS.load(Ordering::Acquire) == 0
            || crate::headset::configured()
        {
            return None;
        }
        let known: BTreeSet<_> = {
            // The previous inventory may already have been invalidated by the
            // callback. Use it for dependency expansion only, never for I/O.
            let cache = CURRENT.read().ok()?;
            let inventory = cache.as_ref()?;
            if inventory.entries.len() != inventory.paths.len() {
                return None;
            }
            inventory
                .entries
                .values()
                .map(|e| e.descriptor.product)
                .collect()
        };
        self.related(
            &known,
            |id| {
                let name = super::custom::native::binding(id);
                super::engine::with_config(&name, |c| {
                    c.flows
                        .iter()
                        .any(|f| f.power_peer.is_some_and(|[v, p]| self.includes((v, p))))
                })
            },
            |(v, p)| super::mice::family_candidate(v, p),
        )
    }
    fn related(
        &self,
        known: &BTreeSet<Product>,
        depends: impl Fn(Product) -> bool,
        grouped: impl Fn(Product) -> bool,
    ) -> Option<BTreeSet<Product>> {
        if self.all || self.products.is_empty() {
            return None;
        }
        // A cable and its radio can share one logical device across different
        // product IDs. Also include explicit charging peers across vendors.
        let vendors: BTreeSet<_> = self.products.iter().map(|p| p.0).collect();
        let mut targets = self.products.clone();
        for &pair in known {
            if vendors.contains(&pair.0) || depends(pair) {
                targets.insert(pair);
            }
        }
        // Grouped reports may be combined by name across physical IDs. Keep
        // their existing full-pass merge whenever that group could change.
        (!targets.iter().copied().any(grouped)).then_some(targets)
    }
    pub(super) fn stable_transports(
        &self,
        current: impl Iterator<Item = (Product, String)>,
    ) -> BTreeSet<String> {
        current
            .filter(|(pair, _)| !self.includes(*pair))
            .map(|(_, key)| key)
            .collect()
    }
}

/// Long-lived input handles may outlast a rapid removal and reinsertion.
/// Most checks need only two atomic loads. Unrelated hardware notifications
/// advance the checkpoint without reopening other receivers.
#[derive(Default)]
pub(super) struct Attachment {
    product: Product,
    checked: AtomicU64,
}
impl Attachment {
    pub(super) fn capture(product: Product) -> Self {
        Self {
            product,
            checked: AtomicU64::new(hotplug_revision()),
        }
    }
    pub(super) fn current(&self) -> bool {
        let before = self.checked.load(Ordering::Acquire);
        let after = hotplug_revision();
        before == after || self.advance(before, after, &Refresh::since(false, before, after))
    }
    fn advance(&self, before: u64, after: u64, changes: &Refresh) -> bool {
        if changes.includes(self.product) {
            return false;
        }
        // A slower reader must never roll back a newer checkpoint.
        let _ = self
            .checked
            .compare_exchange(before, after, Ordering::AcqRel, Ordering::Acquire);
        true
    }
}
impl Changes {
    fn record(&mut self, seq: u64, pair: Option<Product>) {
        if self.0.len() == HISTORY {
            self.0.pop_front();
        }
        self.0.push_back((seq, pair));
    }
    fn since(&self, before: u64, after: u64) -> Refresh {
        let mut scope = Refresh::default();
        let mut n = 0;
        for &(seq, id) in &self.0 {
            if seq > before && seq <= after {
                let Some(id) = id else { return true.into() };
                scope.products.insert(id);
                n += 1;
            }
        }
        // An overflow, fallback broadcast or concurrent callback can leave a
        // gap. Keep the original full refresh in every ambiguous case.
        if after.checked_sub(before) == Some(n) {
            scope
        } else {
            true.into()
        }
    }
}
// Only consume the fixed VID/PID prefix, never keep a serial number.
fn interface_product(path: &[u16]) -> Option<Product> {
    let mut prefix = [0u8; 26];
    for (out, &unit) in prefix.iter_mut().zip(path) {
        *out = u8::try_from(unit).ok()?.to_ascii_uppercase();
    }
    let text = std::str::from_utf8(&prefix).ok()?;
    let rest = text.strip_prefix(r"\\?\HID#VID_")?;
    let (vid, rest) = rest.split_once("&PID_")?;
    let pid = rest.get(..4)?;
    if vid.len() != 4
        || !vid
            .bytes()
            .chain(pid.bytes())
            .all(|b| b.is_ascii_hexdigit())
        || !matches!(rest.as_bytes().get(4), Some(b'&' | b'#' | 0))
    {
        return None;
    }
    Some((
        u16::from_str_radix(vid, 16).ok()?,
        u16::from_str_radix(pid, 16).ok()?,
    ))
}
unsafe extern "system" fn changed(
    _: HCMNOTIFICATION,
    _: *const c_void,
    _: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    size: u32,
) -> u32 {
    // Even removal and reinsertion at the same path invalidate identity,
    // release number, report lengths and HID collections. No I/O in callbacks.
    invalidate_inventory();
    let offset = std::mem::offset_of!(CM_NOTIFY_EVENT_DATA, u)
        + std::mem::offset_of!(CM_NOTIFY_EVENT_DATA_0_0, SymbolicLink);
    let product = if !data.is_null() && size as usize >= offset + 26 * 2 {
        // SAFETY: this subscription receives only device-interface events.
        // The callback's byte count covers all 26 WCHARs, including the
        // product delimiter. Read no variable-length tail outside that span.
        let path =
            unsafe { std::slice::from_raw_parts(data.cast::<u8>().add(offset).cast::<u16>(), 26) };
        interface_product(path)
    } else {
        None
    };
    if let Ok(mut changes) = CHANGES.try_lock() {
        let seq = HOTPLUG.fetch_add(1, Ordering::Release).wrapping_add(1);
        changes.record(seq, product);
    } else {
        HOTPLUG.fetch_add(1, Ordering::Release);
    }
    // The revision wakes every feed. A second, unscoped CHANGED signal
    // would promote this targeted event to a full poll (sometimes twice).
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
            crate::windows_devices::pnp::peripheral_container(&id)
                .then(|| (path.to_ascii_lowercase(), super::opaque(id.as_bytes())))
        })
        .collect()
}
fn label(d: &DeviceInfo) -> String {
    super::engine::key((d.vendor_id(), d.product_id()))
}

// Resolve all collections of a support request against the same enumeration.
// Owner tokens stay in memory and are never part of the public report.
pub(super) fn request_owners(api: &HidApi) -> impl Fn(&DeviceInfo) -> (Option<String>, bool) {
    let snapshot = current().filter(|c| std::ptr::eq(api, &*c.api));
    let standalone = snapshot.is_none().then(containers);
    move |d| {
        let path = d.path().to_string_lossy().to_ascii_lowercase();
        let Some(c) = &snapshot else {
            let owner = standalone.as_ref().and_then(|m| m.get(&path)).cloned();
            return (owner, false);
        };
        let owner = c
            .entries
            .get(&path)
            .and_then(|entry| entry.unit.split_once('@'))
            .map(|(_, id)| id.to_owned());
        let partial =
            receiver::uncertain((d.vendor_id(), d.product_id()), owner.as_deref(), &c.unseen);
        (owner, partial)
    }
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum UnitScope {
    Receivers,
    Products,
    Pending,
}

fn unit_scope(watching: bool, snapshot: Option<u64>, epoch: u64) -> UnitScope {
    match (watching, snapshot) {
        (true, Some(observed)) if observed == epoch => UnitScope::Receivers,
        (false, None) => UnitScope::Products,
        _ => UnitScope::Pending,
    }
}

pub(super) fn units() -> (UnitScope, BTreeMap<String, String>) {
    let watching = WATCHERS.load(Ordering::Acquire) != 0;
    let Some(c) = current() else {
        let scope = unit_scope(
            watching || WATCHERS.load(Ordering::Acquire) != 0,
            None,
            EPOCH.load(Ordering::Acquire),
        );
        return (scope, BTreeMap::new());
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
    // Hotplug may have invalidated this snapshot while collecting names.
    // A missing snapshot must not be mistaken for product-only support.
    let scope = unit_scope(
        WATCHERS.load(Ordering::Acquire) != 0,
        Some(c.epoch),
        EPOCH.load(Ordering::Acquire),
    );
    if scope != UnitScope::Receivers {
        names.clear();
    }
    (scope, names)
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
        && c.paths == now
        && (c.entries.len() == now.len()
            || !c
                .retry
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .due(Instant::now())
            || valid(&c.paths, &now, &c.entries, |path| {
                crate::windows_devices::pnp::open(path, 0).is_some()
            }))
        && epoch == EPOCH.load(Ordering::Acquire)
    {
        return Ok(c.api.clone());
    }
    // Drop the old session pool before opening anything. Retain just enough
    // metadata to tell an unavailable collection from a removed one.
    let previous = CURRENT.write().unwrap_or_else(|e| e.into_inner()).take();
    let mut missing = previous.map(|c| c.hints()).unwrap_or_default();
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
                    request: Mutex::default(),
                    descriptor: Arc::new(Descriptor {
                        product: (d.vendor_id(), d.product_id()),
                        usage: (d.usage_page(), d.usage()),
                        ..Default::default()
                    }),
                },
            )
        })
        .collect();
    if entries.keys().all(|p| now.contains(p)) && epoch == EPOCH.load(Ordering::Acquire) {
        missing.retain(|path, _| now.contains(path) && !entries.contains_key(path));
        let unseen = receiver::unseen(&now, &entries, &missing, &containers);
        let snapshot = Inventory {
            sessions: Default::default(),
            epoch,
            api: api.clone(),
            entries,
            paths: now,
            missing,
            unseen,
            retry: Default::default(),
        };
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(snapshot));
    }
    Ok(api)
}

// Never reuse a handle for an independently enumerated API, a previous
// inventory, or a different collection of a composite USB device.
fn with_live_entry<T>(
    info: &DeviceInfo,
    api: &HidApi,
    f: impl FnOnce(&Inventory, &Entry) -> T,
) -> Option<T> {
    let inventory = current()?;
    if !std::ptr::eq(api, &*inventory.api) {
        return None;
    }
    let entry = inventory
        .entries
        .get(&info.path().to_str().ok()?.to_ascii_lowercase())?;
    if !std::ptr::eq(inventory.api.device_list().nth(entry.index)?, info) {
        return None;
    }
    Some(f(&inventory, entry))
}

pub(super) fn session(info: &DeviceInfo, api: &HidApi) -> Option<super::session::Slot> {
    with_live_entry(info, api, |inventory, entry| {
        inventory.sessions.slot(entry.index)
    })
}

pub(super) fn live_descriptor(info: &DeviceInfo, api: &HidApi) -> Option<Arc<Descriptor>> {
    with_live_entry(info, api, |_, entry| entry.descriptor.clone())
}

/// Only consult the descriptor belonging to this exact enumeration. This
/// path must not open a device that is not due to be queried.
pub(super) fn cached_lengths(info: &DeviceInfo, api: &HidApi) -> Option<Sizes> {
    with_live_entry(info, api, |_, entry| entry.sizes.get().copied()).flatten()
}

/// Collect sizes and declared fields with one metadata-only handle. Cache
/// successes only for this exact enumeration, including a verified absence.
pub(super) fn request_caps(info: &DeviceInfo, api: &HidApi) -> Option<Arc<HidRequestCaps>> {
    let path = info.path().to_str().ok()?;
    let read = || crate::windows_devices::hid_request_caps(path, (info.usage_page(), info.usage()));
    with_live_entry(info, api, |_, entry| entry.request_caps(read))
        .unwrap_or_else(|| read().map(Arc::new))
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
    // A failed path-list check may legitimately rebuild the inventory during
    // enumeration. A hotplug or a rule change cannot be adopted that way.
    pub fn matches_source(self, hardware: u64, rules: u64) -> bool {
        self.hardware == hardware && self.rules == rules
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

pub(crate) fn descriptor(path: &str) -> Option<Arc<Descriptor>> {
    let c = current()?;
    let d = &c.entries.get(&path.to_ascii_lowercase())?.descriptor;
    (d.usage.0 != 0 && d.product.0 != 0).then(|| Arc::clone(d))
}

pub(crate) fn identity(path: &str) -> Option<((u16, u16), (u16, u16))> {
    descriptor(path).map(|d| (d.product, d.usage))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalidated_units_never_become_a_product_wide_selection() {
        use UnitScope::*;
        assert_eq!(unit_scope(false, None, 11), Products);
        assert_eq!(unit_scope(true, None, 11), Pending);
        assert_eq!(unit_scope(false, Some(11), 11), Pending);
        assert_eq!(unit_scope(true, Some(10), 11), Pending);
        assert_eq!(unit_scope(true, Some(11), 11), Receivers);
    }

    #[test]
    fn discovery_may_rebuild_handles_but_cannot_adopt_a_new_device_or_rules() {
        for inventory in [9, 10, 11] {
            let stamp = ReadStamp {
                inventory,
                hardware: 7,
                rules: 3,
            };
            assert!(stamp.matches_source(7, 3));
            for (hardware, rules) in [(6, 3), (5, 3), (7, 2), (6, 2)] {
                assert!(!stamp.matches_source(hardware, rules));
            }
        }
    }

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
    #[test]
    fn hotplug_targets_only_known_products_and_falls_back_on_gaps() {
        let parse = |s: &str| interface_product(&s.encode_utf16().collect::<Vec<_>>());
        assert_eq!(
            parse(r"\\?\hid#vid_aBcD&pid_0001&mi_02#serial"),
            Some((0xabcd, 1))
        );
        assert_eq!(
            parse(r"\\?\HID#VID_1234&PID_5678#device"),
            Some((0x1234, 0x5678))
        );
        for bad in [
            r"\\?\HID#VID_1234&PID_56789",
            r"\\?\HID#VID_1234&PID_00ZZ",
            r"\\?\HID#BTHENUM",
            "",
        ] {
            assert!(parse(bad).is_none());
        }
        let mut events = Changes::default();
        events.record(1, Some((1, 2)));
        events.record(2, Some((1, 2)));
        events.record(3, Some((1, 3)));
        let scope = events.since(0, 3);
        assert!(scope.includes((1, 2)) && scope.includes((1, 3)) && !scope.includes((1, 4)));
        assert!(!events.since(2, 3).includes((1, 2)));
        events.record(4, None);
        assert!(events.since(3, 4).all && events.since(4, 5).all);
        for i in 5..75 {
            events.record(i, Some((2, 1)))
        }
        assert!(events.since(4, 74).all);
        assert!(!events.since(70, 74).all);
        assert!(Refresh::since(true, 3, 3).all);
    }

    #[test]
    fn physical_changes_include_cable_variants_but_not_independent_peripherals() {
        let mut events = Changes::default();
        events.record(1, Some((1, 10)));
        events.record(2, Some((1, 10)));
        events.record(3, Some((4, 40)));
        let known = [(1, 11), (2, 10), (3, 30), (4, 41)].into();
        let peers = |p| p == (3, 30);
        let plain = |_| false;
        let scope = events.since(0, 3);
        assert_eq!(
            scope.related(&known, peers, plain),
            Some([(1, 10), (1, 11), (3, 30), (4, 40), (4, 41)].into())
        );
        assert!(scope.related(&known, peers, |p| p == (1, 11)).is_none());
        assert!(scope.related(&known, peers, |p| p == (3, 30)).is_none());
        assert!(events.since(0, 4).related(&known, peers, plain).is_none());
        assert!(events.since(3, 3).related(&known, peers, plain).is_none());
        assert!(Refresh::from(true).related(&known, peers, plain).is_none());
    }
    #[test]
    fn rapid_reattach_discards_reused_transport_paths_only_for_changed_products() {
        let mut events = Changes::default();
        let current = || [((1, 2), "reused".into()), ((1, 3), "sibling".into())].into_iter();
        assert_eq!(events.since(0, 0).stable_transports(current()).len(), 2);
        events.record(1, Some((1, 2)));
        events.record(2, Some((1, 2)));
        assert_eq!(
            events.since(0, 2).stable_transports(current()),
            BTreeSet::from(["sibling".into()])
        );
        assert_eq!(events.since(2, 2).stable_transports(current()).len(), 2);
        assert!(events.since(2, 3).stable_transports(current()).is_empty());
    }

    #[test]
    fn listener_survives_unrelated_churn_but_not_rapid_reuse_or_resume() {
        let mut events = Changes::default();
        let watch = Attachment::default();
        for seq in 1..=200 {
            events.record(seq, Some((7, 9)));
            assert!(watch.advance(seq - 1, seq, &events.since(seq - 1, seq)));
        }
        assert!(watch.advance(198, 199, &events.since(198, 199)));
        assert_eq!(watch.checked.load(Ordering::Acquire), 200);
        events.record(201, Some(watch.product));
        events.record(202, Some(watch.product));
        assert!(!watch.advance(200, 202, &events.since(200, 202)));
        assert_eq!(watch.checked.load(Ordering::Acquire), 200);
        // A resume, journal overflow or an unknown interface loses continuity.
        assert!(!watch.advance(202, 203, &events.since(202, 203)));
        assert!(!watch.advance(0, 198, &events.since(0, 198)));
    }

    #[test]
    fn queued_hid_measurements_are_checked_after_the_other_sources_finish() {
        use crate::{Device, hid::ScanResult};
        let mut events = Changes::default();
        for seq in [1, 2] {
            events.record(seq, Some((1, 2)));
        }
        let batch = || ScanResult {
            hardware: hotplug_revision(),
            complete: true,
            rows: vec![
                Device {
                    key: "removed".into(),
                    usb_id: Some((1, 2)),
                    percent: 0,
                    ..Device::default()
                },
                Device {
                    key: "sibling".into(),
                    input_id: Some((1, 3)),
                    percent: 0,
                    ..Device::default()
                },
                Device {
                    key: "unknown".into(),
                    percent: 100,
                    full: true,
                    ..Device::default()
                },
            ],
        };
        assert_eq!(batch().with_fallback(Vec::new).len(), 3);
        let mut ready = batch();
        ready.discard_changed(&events.since(0, 2));
        let rows = ready.with_fallback(|| {
            ["removed", "sibling"]
                .map(|key| Device::deferred(key.into()))
                .into()
        });
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].key, "sibling");
        assert!(rows[0].live() && rows[0].percent == 0 && !rows[0].replayed);
        assert_eq!(rows[1].key, "removed");
        assert!(rows[1].inventory_incomplete && rows[1].poll_deferred && !rows[1].live());
        let mut gap = batch();
        gap.discard_changed(&events.since(0, 3));
        assert!(gap.with_fallback(Vec::new).is_empty());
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
                        request: Mutex::default(),
                        descriptor: Default::default(),
                    },
                )
            })
            .collect()
    }

    #[test]
    fn support_caps_repeat_only_after_failure_or_reenumeration() {
        let paths = Paths::from(["touch".into(), "mouse".into()]);
        let entries = known(&paths);
        let entry = &entries["mouse"];
        assert!(entry.request_caps(|| None).is_none());
        let read = |incomplete| {
            Some(HidRequestCaps {
                sizes: (47, 0, 2),
                incomplete,
                ..Default::default()
            })
        };
        assert!(entry.request_caps(|| read(true)).unwrap().incomplete);
        assert_eq!(entry.sizes.get(), Some(&(47, 0, 2)));
        let data = entry.request_caps(|| read(false)).unwrap();
        assert!(!data.incomplete && data.fields.is_empty());
        assert!(Arc::ptr_eq(
            &data,
            &entry.request_caps(|| panic!("reopened")).unwrap()
        ));
        assert!(entries["touch"].request_caps(|| None).is_none());
        assert!(known(&paths)["mouse"].request_caps(|| None).is_none());
    }

    #[test]
    fn negative_usage_evidence_cannot_cross_an_interface_rule_or_reattachment() {
        let paths: Paths = ["control", "meter"].map(String::from).into();
        let old = known(&paths);
        let d = &old["control"].descriptor;
        let wanted = [[6, 32], [133, 101]];
        d.remember_absent(&[]);
        assert!(!d.excludes(&[]));
        assert!(!d.excludes(&wanted));
        d.remember_absent(&wanted);
        assert!(d.excludes(&wanted));
        assert!(!d.excludes(&[[6, 32], [133, 105]]));
        assert!(!old["meter"].descriptor.excludes(&wanted));
        let replacement = known(&paths);
        assert!(!replacement["control"].descriptor.excludes(&wanted));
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
    fn concurrent_pollers_do_not_hammer_an_unreadable_interface() {
        let now = Instant::now();
        let mut gate = Retry::default();
        let mut touches = Vec::new();
        for ms in (0..=6000).step_by(10) {
            for _ in 0..3 {
                if gate.due(now + Duration::from_millis(ms)) {
                    touches.push(ms);
                }
            }
        }
        assert_eq!(touches, [0, 250, 750, 1750, 3750, 5750]);
        assert!(Retry::default().due(now));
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
        assert_eq!(cached_lengths(first, &initial), Some(sizes));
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
                        assert_eq!(cached_lengths(first, &initial), Some(sizes));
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
