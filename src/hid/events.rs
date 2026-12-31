//! Receive-only HID handles. Only product-specific vendor collections or
//! the explicit Halo96 status channel may register here. The receiver does
//! not need to be configured to enable notifications.
use super::{Device, DeviceInfo, HidApi, blocked, ignored, lengths, logitech, notify_change};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Condvar, Mutex, TryLockError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Listener {
    event: Option<Notification>,
    id: (u16, u16),
    attachment: super::discovery::Attachment,
    identity: Option<String>,
    product: String,
    sample: Mutex<Reports>,
    changed: Condvar,
    stop: AtomicBool,
}
#[derive(Default)]
struct Reports {
    frame: Option<Frame>,
    pending: bool,
    ttl: u64,
    needs_peer: bool,
    waited_for_silent_source: bool,
    next_scan: Option<Instant>,
}

impl Reports {
    fn missing(&self) -> bool {
        self.frame
            .as_ref()
            .is_none_or(|frame| frame.expired(self.ttl))
    }

    fn should_wait(&self, async_delivery: bool) -> bool {
        self.missing() && !(async_delivery && self.waited_for_silent_source)
    }

    // A new report with identical contents is still a new measurement for the
    // next poll. Only changes or recovery after silence need an early delivery.
    fn push(&mut self, value: Device) -> bool {
        self.waited_for_silent_source = false;
        let changed = self
            .frame
            .as_ref()
            .is_none_or(|last| last.value != value || last.expired(self.ttl));
        self.pending |= changed;
        self.frame = Some(Frame::new(value));
        changed
    }
    fn full(&mut self, peer: Option<bool>) -> Option<Device> {
        self.pending = false;
        self.frame
            .as_mut()
            .filter(|f| !f.expired(self.ttl))
            .map(|f| f.read(peer))
    }
    // A fallback must leave the frame available to the full scan. Repeated
    // unresolved changes share a deadline instead of polling the entire bus.
    fn partial(&mut self, known: Option<&Device>, now: Instant) -> Result<Option<Device>, Instant> {
        if !std::mem::take(&mut self.pending) {
            return Ok(None);
        }
        let Some(frame) = self
            .frame
            .as_mut()
            .filter(|f| f.delivered.is_none() && !f.expired(self.ttl))
        else {
            return Ok(None);
        };
        if let Some(old) = known
            && (frame.value.current_battery_report()
                || (frame.value.fresh_charge_only()
                    && (old.live() || old.fresh_charge_only() || old.idle_retained())))
            && !self.needs_peer
        {
            let mut row = frame.read(None);
            // Keep the USB product name chosen by the full probe. User
            // overrides will be reapplied by normalize, as for a normal poll.
            row.name
                .clone_from(old.library_base.as_ref().map_or(&old.name, |v| &v.0));
            row.usb_id = old.usb_id;
            row.hid_route = old.hid_route;
            row.input_id = old.input_id;
            row.library_id.clone_from(&old.library_id);
            row.battery_identity.clone_from(&old.battery_identity);
            return Ok(Some(row));
        }
        if let Some(at) = self.next_scan.filter(|t| *t > now) {
            self.pending = true;
            return Err(at);
        }
        self.next_scan = Some(now + Duration::from_secs(10));
        Err(now)
    }
}

struct Frame {
    received: Instant,
    timestamp: i64,
    value: Device,
    delivered: Option<bool>,
}
impl Frame {
    fn new(value: Device) -> Self {
        Self {
            received: Instant::now(),
            timestamp: chrono::Utc::now().timestamp(),
            value,
            delivered: None,
        }
    }
    fn expired(&self, ttl: u64) -> bool {
        self.received.elapsed().as_secs() >= ttl
            || self.value.cached_at.is_some_and(|at| {
                let age = chrono::Utc::now().timestamp().saturating_sub(at);
                age < 0 || age as u64 >= ttl
            })
    }
    fn read(&mut self, peer: Option<bool>) -> Device {
        let mut row = self.value.clone();
        if let Some(charging) = peer {
            row.charging = charging;
        }
        // A cable transition can be new even when the radio level is old.
        // Leave offline/sleep reports available for link debouncing.
        if let Some(charging) = self.delivered.replace(row.charging)
            && row.connected
            && !row.asleep
        {
            if charging != row.charging {
                row.cached_at.get_or_insert(self.timestamp);
            } else {
                row.replayed = true;
            }
        }
        row
    }
}
static WATCHERS: Mutex<BTreeMap<String, Arc<Listener>>> = Mutex::new(BTreeMap::new());
static DUE: Mutex<Option<Instant>> = Mutex::new(None);

// A scan can select a decoder, lose its place to a library update, and
// otherwise reinstall that decoder after invalidate() has cleared the map.
// Bind all registrations on this scan worker to the original generation.
static DECODERS: AtomicU64 = AtomicU64::new(0);
thread_local! {
    static SELECTED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

pub(super) fn in_scan(read: impl FnOnce() -> bool) -> bool {
    with_decoders(&DECODERS, read)
}
fn with_decoders(version: &AtomicU64, read: impl FnOnce() -> bool) -> bool {
    struct Restore(Option<u64>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SELECTED.set(self.0);
        }
    }
    let _scan = Restore(SELECTED.replace(Some(version.load(Ordering::Acquire))));
    read() && selected(version.load(Ordering::Acquire))
}
fn selected(generation: u64) -> bool {
    SELECTED.get().is_none_or(|start| start == generation)
}

fn schedule(at: Instant) {
    if let Ok(mut due) = DUE.lock() {
        *due = Some(due.map_or(at, |t| t.min(at)));
    }
}

impl Listener {
    fn running(&self) -> bool {
        !self.stop.load(Ordering::Acquire) && self.attachment.current()
    }
    fn owner<'a>(&self, devices: &'a [Device], value: &Device) -> Option<&'a Device> {
        let mut matches = devices.iter().filter(|d| d.key == value.key);
        let old = matches.next()?;
        let name = old.library_base.as_ref().map_or(&old.name, |v| &v.0);
        (matches.next().is_none()
            && old.usb_id == Some(self.id)
            && old.battery_identity == self.identity
            && old.kind == value.kind
            && (*name == value.name || *name == self.product)
            && crate::monitor::Feed::of(&old.key) == crate::monitor::Feed::Standard)
            .then_some(old)
    }
}

/// Drain changed passive reports without opening devices or sending queries.
/// Both dispatch paths claim the frame under the same per-listener lock.
pub fn passive_events(devices: &[Device]) -> Vec<Device> {
    let now = Instant::now();
    if !DUE
        .lock()
        .is_ok_and(|mut due| due.take_if(|t| *t <= now).is_some())
    {
        return vec![];
    }
    // Keep the desktop monitor independent of listener registration.
    let listeners: Vec<_> = match WATCHERS.try_lock() {
        Ok(w) => w.values().filter(|w| w.event.is_none()).cloned().collect(),
        Err(TryLockError::WouldBlock) => {
            schedule(now);
            return vec![];
        }
        Err(TryLockError::Poisoned(_)) => return vec![],
    };
    let mut rows = vec![];
    for w in &listeners {
        if ignored(w.id.0, w.id.1)
            || super::custom::native::disabled(w.id)
            || super::custom::replaced(w.id)
        {
            continue;
        }
        let Ok(mut reports) = w.sample.lock() else {
            continue;
        };
        if !reports.pending || !w.running() {
            continue;
        }
        // Multiple collections with indistinguishable hardware must go
        // through the normal cable/radio merge and identity checks.
        let ambiguous = listeners.iter().any(|other| {
            !Arc::ptr_eq(w, other)
                && other.id == w.id
                && other.identity == w.identity
                && other.running()
        });
        let known = reports
            .frame
            .as_ref()
            .filter(|_| !ambiguous)
            .and_then(|f| w.owner(devices, &f.value));
        match reports.partial(known, now) {
            Ok(Some(row)) => rows.push(row),
            Ok(None) => {}
            Err(at) if at > now => schedule(at),
            // Only an ambiguous or cross-product merge needs a full scan.
            // An unseen slot can be discovered on its own receiver.
            Err(_) if ambiguous || reports.needs_peer => notify_change(),
            Err(_) => super::power::notify_link(w.id),
        }
    }
    rows
}

/// Drop decoders bound to a previous rule snapshot. In-flight reads check
/// the flag again before publishing or scheduling a notification.
pub(super) fn invalidate_rules(changed: &BTreeSet<String>) {
    // Fence handles still opening, but let unrelated listeners keep their
    // receive-only handles, pending frames and idle deadlines.
    if changed
        .iter()
        .any(|id| id.contains('*') || id.starts_with("auto:"))
    {
        return invalidate();
    }
    if let Ok(mut watchers) = WATCHERS.lock() {
        DECODERS.fetch_add(1, Ordering::AcqRel);
        watchers.retain(|_, listener| {
            if !changed.contains(&super::engine::key(listener.id)) {
                return true;
            }
            listener.stop.store(true, Ordering::Release);
            listener.changed.notify_all();
            false
        });
    }
}
pub(super) fn invalidate() {
    if let Ok(mut watchers) = WATCHERS.lock() {
        DECODERS.fetch_add(1, Ordering::AcqRel);
        for listener in watchers.values() {
            listener.stop.store(true, Ordering::Release);
            listener.changed.notify_all();
        }
        watchers.clear();
    }
    super::meter::retain(&BTreeSet::new());
    logitech::invalidate();
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Notification {
    usages: Vec<[u16; 2]>,
    input: [u16; 2],
    min_length: u8,
    reports: Vec<u8>,
    slot_offset: u8,
    slot_range: [u8; 2],
    match_byte: [u8; 2],
    state_offset: u8,
    mask: u8,
    online: u8,
}
impl Notification {
    pub(super) fn valid(&self) -> bool {
        (1..=16).contains(&self.usages.len())
            && self.usages.iter().all(|u| u[0] >= 0xff00)
            && (1..=16).contains(&self.reports.len())
            && self.input[0] >= u16::from(self.min_length)
            && self.input[0] <= self.input[1]
            && self.input[1] <= 1024
            && [self.slot_offset, self.state_offset, self.match_byte[0]]
                .iter()
                .all(|&i| i < self.min_length)
            && self.slot_range[0] <= self.slot_range[1]
            && self.mask != 0
            && self.online & self.mask == self.online
    }
    pub(super) fn compatible(&self, b: &Self) -> bool {
        self.usages == b.usages && self.input == b.input
    }
    fn decode(&self, r: &[u8]) -> Option<(u8, bool)> {
        if r.len() < usize::from(self.min_length)
            || !self.reports.contains(r.first()?)
            || *r.get(self.match_byte[0] as usize)? != self.match_byte[1]
        {
            return None;
        }
        let slot = *r.get(self.slot_offset as usize)?;
        (self.slot_range[0]..=self.slot_range[1])
            .contains(&slot)
            .then_some((
                slot,
                *r.get(self.state_offset as usize)? & self.mask == self.online,
            ))
    }
}

fn start(
    api: &HidApi,
    c: &DeviceInfo,
    initial: Option<u8>,
    event: Option<Notification>,
    mut decode: impl FnMut(&[u8]) -> Option<Device> + Send + 'static,
) -> Option<Arc<Listener>> {
    if blocked(c) {
        return None;
    }
    let key = super::identity::cache_key(c);
    let mut watchers = WATCHERS.lock().ok()?;
    let generation = DECODERS.load(Ordering::Acquire);
    if !selected(generation) {
        return None;
    }
    if let Some(w) = watchers.get(&key) {
        if w.running() && w.event == event {
            return Some(w.clone());
        }
        w.stop.store(true, Ordering::Release);
        w.changed.notify_all();
        watchers.remove(&key);
    }
    // Neither opening a HID handle nor a synchronous control transfer may
    // prevent a rule replacement or block updates from another device.
    drop(watchers);
    let current = || generation == DECODERS.load(Ordering::Acquire);
    let (v, p) = (c.vendor_id(), c.product_id());
    let attachment = super::discovery::Attachment::capture((v, p));
    let d = crate::hid::access::open(c, api).ok()?;
    if !attachment.current() || !current() {
        return None;
    }
    let watcher = Arc::new(Listener {
        event,
        id: (v, p),
        attachment,
        identity: super::identity::signature(c),
        product: super::product(c, ""),
        ..Listener::default()
    });
    // Only the optional initial GET is active. A denied snapshot must
    // not prevent the interrupt listener below from being installed.
    let initial_query = initial.map(|_| super::traffic::begin(c, 0, None, None));
    if let Some(id) = initial
        && let Some((n, _, _)) = super::lengths(c)
        && (1..=1024).contains(&n)
        && super::traffic::reserve()
        && watcher.running()
        && current()
        && let Some(h) = super::sound_pad::Control::open(api, c)
        && current()
        && watcher.running()
        && let Some(r) = h.input(id, n.into())
        && current()
        && watcher.running()
        && let Some(d) = decode(&r)
    {
        super::meter::result(c, 0, Some(&d));
        watcher.sample.lock().ok()?.frame = Some(Frame::new(d))
    }
    drop(initial_query);
    if blocked(c) {
        return None;
    }
    let mut watchers = WATCHERS.lock().ok()?;
    if !current() || !watcher.running() || watchers.contains_key(&key) {
        return None;
    }
    let worker = watcher.clone();
    thread::Builder::new()
        .name("battery-input".into())
        .spawn(move || {
            let mut frame = [0; 1024];
            while worker.running() && !ignored(v, p) {
                let n = match d.read_timeout(&mut frame, 300) {
                    Ok(0) => continue,
                    Ok(n) => n,
                    Err(_) => break,
                };
                if !worker.running() {
                    break;
                }
                if let Some(value) = decode(&frame[..n])
                    && !value.replayed
                    && worker.running()
                {
                    if value.current_battery_report() || value.fresh_charge_only() {
                        crate::energy::observe(&value.key, crate::energy::Event::Passive);
                    }
                    if let Ok(mut guard) = worker.sample.lock()
                        && guard.push(value)
                    {
                        schedule(Instant::now());
                        worker.changed.notify_all();
                    }
                }
            }
            worker.stop.store(true, Ordering::Release);
            worker.changed.notify_all();
        })
        .ok()?;
    watchers.insert(key, watcher.clone());
    Some(watcher)
}

// Start passive listeners before waiting for the first frame. Each handle
// gets its own original deadline even when an earlier receiver stays silent.
pub(super) struct Pending {
    listener: Arc<Listener>,
    opened: Instant,
    wait: Duration,
}
impl Pending {
    pub(super) fn finish(self) -> Option<Device> {
        receive(&self.listener, self.opened, self.wait, 35, None, || None)
    }
}
pub(super) fn listen(
    api: &HidApi,
    c: &DeviceInfo,
    first_ms: u64,
    decode: impl FnMut(&[u8]) -> Option<Device> + Send + 'static,
) -> Option<Pending> {
    let listener = start(api, c, None, None, decode)?;
    Some(Pending {
        listener,
        opened: Instant::now(),
        wait: Duration::from_millis(first_ms),
    })
}

pub(super) fn sample(
    api: &HidApi,
    c: &DeviceInfo,
    first_ms: u64,
    decode: impl FnMut(&[u8]) -> Option<Device> + Send + 'static,
) -> Option<Device> {
    listen(api, c, first_ms, decode)?.finish()
}
pub(super) struct ListenerOptions {
    pub first_ms: u64,
    pub initial: Option<u8>,
    pub ttl: u64,
    pub peer: Option<bool>,
}
pub(super) fn configured(
    api: &HidApi,
    c: &DeviceInfo,
    options: ListenerOptions,
    silent: impl FnOnce() -> Option<Device>,
    decode: impl FnMut(&[u8]) -> Option<Device> + Send + 'static,
) -> Option<Device> {
    let w = start(api, c, options.initial, None, decode)?;
    receive(
        &w,
        Instant::now(),
        Duration::from_millis(options.first_ms),
        options.ttl,
        options.peer,
        silent,
    )
}

fn receive(
    w: &Listener,
    opened: Instant,
    wait: Duration,
    ttl: u64,
    peer: Option<bool>,
    silent: impl FnOnce() -> Option<Device>,
) -> Option<Device> {
    let mut sample = w.sample.lock().ok()?;
    sample.ttl = ttl;
    sample.needs_peer = peer.is_some();
    // One configured wait per silent stretch is enough in the desktop:
    // the existing listener will wake the event loop on the next frame.
    // Standalone scans have no event loop and keep their normal wait.
    if !wait.is_zero() && sample.should_wait(super::power::async_delivery()) {
        let left = super::traffic::inventory_wait(wait.saturating_sub(opened.elapsed()));
        if !left.is_zero() {
            sample = w
                .changed
                .wait_timeout_while(sample, left, |value| w.running() && value.missing())
                .ok()?
                .0;
        }
        sample.waited_for_silent_source = sample.missing() && super::traffic::inventory_live();
    }
    // An expired scan must not claim a newly arrived passive frame.
    if !w.running() || !super::traffic::inventory_live() {
        return None;
    }
    // Only a live listener can establish receiver presence. Never store the
    // placeholder as a frame or let it consume the next real notification.
    sample.full(peer).or_else(silent)
}

pub(super) fn sync_receivers(api: &HidApi) {
    let present: BTreeSet<_> = api
        .device_list()
        .filter(|c| !blocked(c))
        .map(super::identity::cache_key)
        .collect();
    super::meter::retain(&present);
    if let Ok(mut watchers) = WATCHERS.lock() {
        watchers.retain(|path, w| {
            if !present.contains(path) || !w.running() {
                w.stop.store(true, Ordering::Release);
                w.changed.notify_all();
                return false;
            }
            true
        });
    }
    let library = super::engine::snapshot();
    let mut active = BTreeSet::new();
    let mut policies = BTreeMap::new();
    for c in api.device_list() {
        let id = super::engine::key((c.vendor_id(), c.product_id()));
        let Some(base) = library
            .configs
            .get(&id)
            .and_then(logitech::indexed)
            .and_then(|i| i.event.as_ref())
        else {
            continue;
        };
        if !base.usages.contains(&[c.usage_page(), c.usage()])
            || blocked(c)
            || !lengths(c).is_some_and(|(i, _, _)| (base.input[0]..=base.input[1]).contains(&i))
        {
            continue;
        }
        let Some(policy) = policies
            .entry(id.clone())
            .or_insert_with(|| {
                logitech::indexed(&super::engine::config(&id)).and_then(|i| i.event.clone())
            })
            .clone()
        else {
            continue;
        };
        active.insert(super::identity::cache_key(c));
        let mut slots = [None; 256];
        let pair = (c.vendor_id(), c.product_id());
        start(api, c, None, Some(policy.clone()), move |r| {
            let (idx, up) = policy.decode(r)?;
            if slots[idx as usize].replace(up) != Some(up) {
                super::power::notify_link(pair);
            }
            None
        });
    }
    if let Ok(mut watchers) = WATCHERS.lock() {
        watchers.retain(|key, w| {
            if w.event.is_some() && !active.contains(key) {
                w.stop.store(true, Ordering::Release);
                return false;
            }
            true
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn sample_row(percent: i32) -> Device {
        Device {
            key: "passive:1".into(),
            name: "Mouse".into(),
            kind: "mouse".into(),
            grace_sec: 1800,
            percent,
            ..Default::default()
        }
    }

    #[test]
    fn a_library_swap_cancels_registration_and_completion_of_the_old_scan() {
        let revision = AtomicU64::new(7);
        assert!(!with_decoders(&revision, || {
            assert!(selected(7));
            revision.store(8, Ordering::Release);
            assert!(!selected(8));
            assert!(with_decoders(&revision, || selected(8)));
            assert!(!selected(8));
            true
        }));
        assert!(with_decoders(&revision, || selected(8)));
        assert!(selected(9));
    }

    #[test]
    fn late_passive_sample_is_left_unclaimed_for_the_next_delivery() {
        let listener = Arc::new(Listener {
            attachment: super::super::discovery::Attachment::capture((0xeaab, 0xda01)),
            ..Default::default()
        });
        let poll = listener.clone();
        thread::spawn(move || {
            super::super::traffic::inventory(Instant::now(), Duration::ZERO);
            assert!(
                receive(&poll, Instant::now(), Duration::ZERO, 35, None, || {
                    panic!("expired inventory must not claim a receiver")
                })
                .is_none()
            );
            let collect = || {
                Pending {
                    listener: poll.clone(),
                    opened: Instant::now(),
                    wait: Duration::from_secs(8),
                }
                .finish()
            };
            assert!(collect().is_none());
            assert!(!poll.sample.lock().unwrap().waited_for_silent_source);
            assert!(poll.sample.lock().unwrap().push(sample_row(65)));
            assert!(collect().is_none());
        })
        .join()
        .unwrap();
        let mut reports = listener.sample.lock().unwrap();
        assert!(reports.pending);
        let first = reports.full(None).unwrap();
        assert_eq!(first.percent, 65);
        assert!(!first.replayed);
    }

    #[test]
    fn receiving_multiple_sources_respects_each_original_wait_and_attachment() {
        let listener = Arc::new(Listener {
            attachment: super::super::discovery::Attachment::capture((0xe00d, 0xbb00)),
            ..Default::default()
        });
        // Another collection has already consumed the first wait. A frame
        // received in the meantime must still be usable without waiting again.
        let expired = || Pending {
            listener: listener.clone(),
            opened: Instant::now() - Duration::from_secs(6),
            wait: Duration::from_secs(5),
        };
        assert!(expired().finish().is_none());
        assert!(listener.sample.lock().unwrap().waited_for_silent_source);
        assert!(listener.sample.lock().unwrap().push(sample_row(65)));
        let value = expired().finish().unwrap();
        assert_eq!(value.percent, 65);
        assert!(!value.replayed);
        assert!(expired().finish().unwrap().replayed);
        assert!(listener.sample.lock().unwrap().push(sample_row(71)));
        listener.stop.store(true, Ordering::Release);
        assert!(expired().finish().is_none());
    }

    #[test]
    fn only_live_silent_receivers_get_placeholders_and_late_reports_win() {
        let w = Listener {
            attachment: super::super::discovery::Attachment::capture((0xeaab, 0xda02)),
            ..Default::default()
        };
        let read = || {
            receive(&w, Instant::now(), Duration::ZERO, 35, None, || {
                Some(Device {
                    connected: false,
                    radio_silent: true,
                    ..sample_row(-1)
                })
            })
        };
        assert!(read().unwrap().radio_silent);
        let mut reports = w.sample.lock().unwrap();
        assert!(reports.frame.is_none() && !reports.pending);
        assert!(reports.push(sample_row(74)));
        drop(reports);
        assert_eq!(read().unwrap().percent, 74);
        assert!(read().unwrap().replayed);
        w.sample.lock().unwrap().frame.as_mut().unwrap().received -= Duration::from_secs(36);
        assert!(read().unwrap().radio_silent);
        assert!(w.sample.lock().unwrap().push(sample_row(74)));
        assert!(!read().unwrap().replayed);
        w.stop.store(true, Ordering::Release);
        assert!(read().is_none());
    }

    #[test]
    fn a_silent_listener_cannot_hold_up_every_desktop_scan() {
        let mut reports = Reports {
            ttl: 35,
            ..Default::default()
        };
        assert!(reports.should_wait(true));
        reports.waited_for_silent_source = true;
        assert!(!reports.should_wait(true));
        assert!(reports.should_wait(false));
        let row = sample_row(83);
        assert!(reports.push(row.clone()));
        assert!(!reports.should_wait(true) && !reports.should_wait(false));
        assert_eq!(
            reports
                .partial(Some(&row), Instant::now())
                .unwrap()
                .unwrap()
                .percent,
            83
        );
        reports.frame.as_mut().unwrap().received -= Duration::from_secs(36);
        assert!(reports.should_wait(true));
        reports.waited_for_silent_source = true;
        assert!(reports.push(row.clone()));
        assert_eq!(reports.full(None).unwrap().percent, 83);
    }

    #[test]
    fn full_and_partial_polls_claim_each_frame_only_once() {
        let now = Instant::now();
        let mut reports = Reports {
            ttl: 35,
            ..Default::default()
        };
        let old = Device {
            usb_id: Some((1, 2)),
            input_id: Some((1, 2)),
            battery_identity: Some("test".into()),
            library_id: Some("0001:0002".into()),
            charging: true,
            ..sample_row(60)
        };
        assert!(reports.push(sample_row(59)));
        assert!(!reports.full(None).unwrap().replayed);
        assert_eq!(reports.partial(Some(&old), now), Ok(None));
        assert!(reports.push(sample_row(58)));
        assert!(reports.push(sample_row(57)));
        assert!(!reports.push(sample_row(57)));
        let row = reports.partial(Some(&old), now).unwrap().unwrap();
        assert_eq!(row.percent, 57);
        assert!(!row.charging && !row.replayed);
        assert_eq!(row.battery_identity, old.battery_identity);
        assert_eq!(row.library_id, old.library_id);
        assert_eq!(row.input_id, old.input_id);
        assert_eq!(reports.partial(Some(&old), now), Ok(None));
        assert!(reports.full(None).unwrap().replayed);
        assert!(!reports.push(sample_row(57)));
        assert_eq!(reports.partial(Some(&old), now), Ok(None));
        assert!(!reports.full(None).unwrap().replayed);
        reports.frame.as_mut().unwrap().received -= Duration::from_secs(36);
        assert!(reports.push(sample_row(57)));
        assert!(reports.partial(Some(&old), now).unwrap().is_some());
    }
    #[test]
    fn independent_charge_event_preserves_level_age_and_requires_a_live_owner() {
        let old = Device {
            usb_id: Some((1, 2)),
            input_id: Some((1, 2)),
            ..sample_row(47)
        };
        let mut reports = Reports {
            ttl: 15,
            ..Default::default()
        };
        let mut m = crate::monitor::Monitor::default();
        m.accept(vec![old.clone()], 100);
        let charge = Device {
            charging: true,
            ..sample_row(-1)
        };
        reports.push(charge.clone());
        let event = reports
            .partial(Some(&old), Instant::now())
            .unwrap()
            .unwrap();
        assert!(reports.next_scan.is_none());
        assert!(m.receive_power(vec![event.clone()], 105).is_empty());
        let observed = &m.devices[0];
        assert_eq!((observed.cached_at, observed.percent), (Some(100), 47));
        assert!(observed.fresh_charge_only() && !observed.live());
        assert!(!m.low_reading(observed));
        assert_eq!(m.minimum(), None);
        let restarted: Device = serde_json::from_value(serde_json::json!(observed)).unwrap();
        assert!(!restarted.fresh_charge_only());
        assert!(!restarted.current_battery_report());
        for unavailable in [
            Device {
                connected: false,
                ..old.clone()
            },
            Device {
                asleep: true,
                ..old.clone()
            },
            Device {
                cached_at: Some(80),
                ..old
            },
        ] {
            let mut r = Reports {
                ttl: 15,
                ..Default::default()
            };
            r.push(charge.clone());
            assert!(r.partial(Some(&unavailable), Instant::now()).is_err());
            m.devices = vec![unavailable.clone()];
            assert!(m.receive_power(vec![event.clone()], 110).is_empty());
            assert_eq!(m.devices[0], unavailable);
        }
    }

    #[test]
    fn part_only_passive_event_updates_only_its_known_route() {
        use crate::{BatterySummary, Component, monitor::Monitor};
        let mut m = Monitor::default();
        let base = Device {
            usb_id: Some((1, 2)),
            input_id: Some((1, 2)),
            battery_summary: BatterySummary::Buds,
            batteries: vec![Component {
                name: "Left".into(),
                percent: 65,
                ..Default::default()
            }],
            grace_sec: 55,
            ..sample_row(65)
        };
        let other = Device {
            key: "other".into(),
            percent: 78,
            ..Default::default()
        };
        m.accept(vec![base.clone(), other.clone()], 100);
        let update = Device {
            percent: -1,
            batteries: vec![Component {
                name: "Case".into(),
                percent: 8,
                ..Default::default()
            }],
            ..base.clone()
        };
        let mut reports = Reports {
            ttl: 35,
            ..Default::default()
        };
        reports.push(update);
        let patch = reports
            .partial(Some(&base), Instant::now())
            .unwrap()
            .unwrap();
        assert!(reports.next_scan.is_none());
        let notices = m.receive_power(vec![patch], 102);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].0.percent, 8);
        assert!(
            m.devices
                .iter()
                .any(|d| d.key == base.key && !d.live() && m.low_reading(d))
        );
        assert_eq!(m.minimum(), Some(78));
        assert!(
            m.accept(vec![reports.full(None).unwrap(), other], 104)
                .is_empty()
        );
        assert!(
            m.devices
                .iter()
                .any(|d| d.key == base.key && m.low_reading(d))
        );
    }

    #[test]
    fn a_partial_report_preserves_siblings_and_full_replay_preserves_its_age() {
        let mut monitor = crate::monitor::Monitor::default();
        let listener = Listener {
            id: (1, 2),
            ..Default::default()
        };
        let old = Device {
            usb_id: Some(listener.id),
            input_id: Some(listener.id),
            ..sample_row(61)
        };
        let other = Device {
            key: "sibling".into(),
            percent: 75,
            ..Default::default()
        };
        monitor.accept(vec![old, other.clone()], 100);
        let mut reports = Reports {
            ttl: 35,
            ..Default::default()
        };
        let updated = sample_row(60);
        let known = listener.owner(&monitor.devices, &updated);
        reports.push(updated);
        let row = reports.partial(known, Instant::now()).unwrap().unwrap();
        monitor.receive_power(vec![row], 102);
        assert_eq!(monitor.minimum(), Some(60));
        assert!(
            monitor
                .devices
                .iter()
                .any(|d| d.key == "sibling" && d.live())
        );
        monitor.accept(vec![reports.full(None).unwrap(), other.clone()], 110);
        monitor.accept(vec![other], 120);
        let mouse = monitor
            .devices
            .iter()
            .find(|d| d.key == "passive:1")
            .unwrap();
        assert_eq!((mouse.percent, mouse.cached_at), (60, Some(102)));
    }
    #[test]
    fn unresolved_reports_keep_the_frame_and_coalesce_retries() {
        let mut reports = Reports {
            ttl: 35,
            ..Default::default()
        };
        let now = Instant::now();
        let old = sample_row(80);
        reports.push(old.clone());
        assert_eq!(reports.partial(None, now), Err(now));
        assert!(!reports.full(None).unwrap().replayed);
        reports.push(sample_row(79));
        let due = now + Duration::from_secs(10);
        assert_eq!(
            reports.partial(None, now + Duration::from_millis(200)),
            Err(due)
        );
        assert_eq!(reports.partial(None, due), Err(due));
        assert_eq!(reports.partial(None, due), Ok(None));
        assert_eq!(reports.full(None).unwrap().percent, 79);
        reports.push(Device {
            connected: false,
            ..old.clone()
        });
        assert!(reports.partial(Some(&old), due).is_err());
        assert!(!reports.full(None).unwrap().connected);
        reports.push(old.clone());
        assert!(reports.partial(Some(&old), due).unwrap().is_some());
        reports.needs_peer = true;
        reports.push(sample_row(78));
        assert!(reports.partial(Some(&old), due).is_err());
        assert!(reports.full(Some(true)).unwrap().charging);
    }
    #[test]
    fn patch_requires_a_unique_matching_device_and_endpoint() {
        let listener = Listener {
            id: (1, 2),
            identity: Some("first".into()),
            ..Default::default()
        };
        let sample = sample_row(50);
        let mut old = Device {
            usb_id: Some(listener.id),
            battery_identity: listener.identity.clone(),
            ..sample_row(51)
        };
        assert!(listener.owner(&[], &sample).is_none());
        assert!(
            listener
                .owner(std::slice::from_ref(&old), &sample)
                .is_some()
        );
        assert!(
            listener
                .owner(&[old.clone(), old.clone()], &sample)
                .is_none()
        );
        old.battery_identity = Some("replacement".into());
        assert!(
            listener
                .owner(std::slice::from_ref(&old), &sample)
                .is_none()
        );
        old.battery_identity = listener.identity.clone();
        old.usb_id = Some((2, 3));
        assert!(listener.owner(&[old], &sample).is_none());
    }
    #[test]
    fn only_another_report_refreshes_the_sample() {
        let d = Device {
            percent: 52,
            ..Default::default()
        };
        let mut frame = Frame::new(d.clone());
        assert!(!frame.read(Some(false)).replayed);
        assert!(frame.read(Some(false)).replayed);
        let plugged = frame.read(Some(true));
        assert!(plugged.charging && !plugged.replayed && !plugged.live());
        assert_eq!(plugged.cached_at, Some(frame.timestamp));
        assert!(frame.read(Some(true)).replayed);
        frame.received -= Duration::from_secs(35);
        assert!(frame.expired(35));
        assert!(!frame.expired(3600));
        frame.value.cached_at = Some(frame.timestamp - 15);
        assert_eq!(
            frame.read(Some(false)).cached_at,
            Some(frame.timestamp - 15)
        );
        assert!(!Frame::new(d).read(None).replayed);
        frame.value.connected = false;
        assert!(!frame.read(None).replayed);
    }
    #[test]
    fn notifications_exclude_replies() {
        let mut event = logitech::indexed(&super::super::engine::BASE.configs["046D:C547"])
            .unwrap()
            .event
            .clone()
            .unwrap();
        let hidpp = |r: &[u8]| event.decode(r);
        assert_eq!(hidpp(&[16, 1, 0x41, 0, 0x40, 0, 0]), Some((1, false)));
        assert_eq!(hidpp(&[17, 6, 0x41, 4, 1, 0, 0]), Some((6, true)));
        assert!(hidpp(&[16, 0, 0x41, 4, 1, 0, 0]).is_none());
        assert!(hidpp(&[16, 1, 0x81, 0, 1, 0, 0]).is_none());
        assert!(hidpp(&[17, 1, 0x41, 4]).is_none());
        event.match_byte = [2, 0x42];
        assert_eq!(
            event.decode(&[16, 1, 0x42, 0, 0x40, 0, 0]),
            Some((1, false))
        );
        assert!(event.decode(&[16, 1, 0x41, 0, 0x40, 0, 0]).is_none());
    }
}
