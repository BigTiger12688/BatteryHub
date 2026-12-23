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
    sample: Mutex<Option<(Instant, Device)>>,
    changed: Condvar,
    stop: AtomicBool,
}
static WATCHERS: Mutex<BTreeMap<String, Arc<Listener>>> = Mutex::new(BTreeMap::new());

fn hidpp(r: &[u8]) -> Option<(u8, bool)> {
    match r {
        [0x10 | 0x11, slot @ 1..=6, 0x41, _, flags, _, _, ..] => Some((*slot, flags & 0x40 == 0)),
        _ => None,
    }
}

fn start(
    api: &HidApi,
    c: &DeviceInfo,
    initial: Option<u8>,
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
        return Some(w.clone());
    }
    let (v, p) = (c.vendor_id(), c.product_id());
    let d = c.open_device(api).ok()?;
    let watcher = Arc::new(Listener::default());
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
    let w = start(api, c, initial, decode)?;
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
    for c in api.device_list().filter(|c| {
        c.vendor_id() == 0x046D
            && logitech::known(c.product_id())
            && (0xC000..=0xCFFF).contains(&c.product_id())
            && c.usage_page() == 0xFF00
            && matches!(c.usage(), 1 | 2)
            && !blocked(c)
    }) {
        if !lengths(c).is_some_and(|(i, _, _)| (7..=128).contains(&i)) {
            continue;
        }
        let mut slots = [None; 7];
        start(api, c, None, move |r| {
            let (idx, up) = hidpp(r)?;
            if slots[idx as usize].replace(up) != Some(up) {
                notify_change();
            }
            None
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notifications_exclude_replies() {
        assert_eq!(hidpp(&[16, 1, 0x41, 0, 0x40, 0, 0]), Some((1, false)));
        assert_eq!(hidpp(&[17, 6, 0x41, 4, 1, 0, 0]), Some((6, true)));
        assert!(hidpp(&[16, 0, 0x41, 4, 1, 0, 0]).is_none());
        assert!(hidpp(&[16, 1, 0x81, 0, 1, 0, 0]).is_none());
        assert!(hidpp(&[17, 1, 0x41, 4]).is_none());
    }
}
