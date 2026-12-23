//! Receive-only HID handles. Only product-specific vendor collections or
//! the explicit Halo96 status channel may register here. The receiver does
//! not need to be configured to enable notifications.
use super::{
    Device, DeviceInfo, HidApi, blocked, ignored, lengths, logitech, notify_change, opaque,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Listener {
    event: Option<Notification>,
    sample: Mutex<Option<(Instant, Device)>>,
    changed: Condvar,
    stop: AtomicBool,
}
static WATCHERS: Mutex<BTreeMap<String, Arc<Listener>>> = Mutex::new(BTreeMap::new());

/// Drop decoders bound to a previous rule snapshot. In-flight reads check
/// the flag again before publishing or scheduling a notification.
pub(super) fn invalidate() {
    if let Ok(mut watchers) = WATCHERS.lock() {
        for listener in watchers.values() {
            listener.stop.store(true, Ordering::Release);
            listener.changed.notify_all();
        }
        watchers.clear();
    }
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
    let key = opaque(c.path().to_bytes());
    let mut watchers = WATCHERS.lock().ok()?;
    if let Some(w) = watchers.get(&key)
        && !w.stop.load(Ordering::Acquire)
    {
        if w.event == event {
            return Some(w.clone());
        }
        w.stop.store(true, Ordering::Release);
    }
    let (v, p) = (c.vendor_id(), c.product_id());
    let d = c.open_device(api).ok()?;
    let watcher = Arc::new(Listener {
        event,
        ..Listener::default()
    });
    if let Some(id) = initial
        && let Some((n, _, _)) = super::lengths(c)
        && n <= 1024
        && let Some(r) = super::sound_pad::Control::open(api, c).and_then(|h| h.input(id, n.into()))
        && let Some(d) = decode(&r)
    {
        *watcher.sample.lock().ok()? = Some((Instant::now(), d))
    }
    let worker = watcher.clone();
    thread::Builder::new()
        .name("battery-input".into())
        .spawn(move || {
            let mut frame = [0; 1024];
            while !worker.stop.load(Ordering::Acquire) && !ignored(v, p) {
                let n = match d.read_timeout(&mut frame, 300) {
                    Ok(0) => continue,
                    Ok(n) => n,
                    Err(_) => break,
                };
                if worker.stop.load(Ordering::Acquire) {
                    break;
                }
                if let Some(value) = decode(&frame[..n])
                    && let Ok(mut guard) = worker.sample.lock()
                {
                    if guard.as_ref().is_none_or(|(_, last)| *last != value) {
                        notify_change();
                    }
                    *guard = Some((Instant::now(), value));
                    worker.changed.notify_all();
                }
            }
            worker.stop.store(true, Ordering::Release);
            worker.changed.notify_all();
        })
        .ok()?;
    watchers.insert(key, watcher.clone());
    Some(watcher)
}

pub(super) fn sample(
    api: &HidApi,
    c: &DeviceInfo,
    first_ms: u64,
    decode: impl FnMut(&[u8]) -> Option<Device> + Send + 'static,
) -> Option<Device> {
    configured(api, c, first_ms, None, decode)
}
pub(super) fn configured(
    api: &HidApi,
    c: &DeviceInfo,
    first_ms: u64,
    initial: Option<u8>,
    decode: impl FnMut(&[u8]) -> Option<Device> + Send + 'static,
) -> Option<Device> {
    let ttl = if initial.is_some() { u64::MAX } else { 35 };
    let w = start(api, c, initial, None, decode)?;
    let sample = w.sample.lock().ok()?;
    let (sample, _) = w
        .changed
        .wait_timeout_while(sample, Duration::from_millis(first_ms), |value| {
            !w.stop.load(Ordering::Acquire)
                && value
                    .as_ref()
                    .is_none_or(|(t, _)| t.elapsed().as_secs() > ttl)
        })
        .ok()?;
    if w.stop.load(Ordering::Acquire) {
        return None;
    }
    sample
        .as_ref()
        .filter(|(t, _)| t.elapsed().as_secs() <= ttl)
        .map(|(_, d)| d.clone())
}

pub(super) fn sync_receivers(api: &HidApi) {
    let present: BTreeSet<_> = api
        .device_list()
        .filter(|c| !blocked(c))
        .map(|c| opaque(c.path().to_bytes()))
        .collect();
    if let Ok(mut watchers) = WATCHERS.lock() {
        watchers.retain(|path, w| {
            if !present.contains(path) {
                w.stop.store(true, Ordering::Release);
            }
            !w.stop.load(Ordering::Acquire)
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
        active.insert(opaque(c.path().to_bytes()));
        let mut slots = [None; 256];
        start(api, c, None, Some(policy.clone()), move |r| {
            let (idx, up) = policy.decode(r)?;
            if slots[idx as usize].replace(up) != Some(up) {
                notify_change();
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
