//! Reuse only validated request/reply endpoints owned by the monitor.
//! Unsolicited reports and handshakes have their own session owners.
use super::{DeviceInfo, HidApi, HidDevice, access, custom, discovery};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Pool(Mutex<BTreeMap<usize, Slot>>);
type Stored<T> = (u64, Instant, T);
#[derive(Default)]
pub(super) struct Handles {
    pub(super) pacing: Mutex<RetryPacing>,
    input: Mutex<Option<Stored<HidDevice>>>,
    control: Mutex<Option<Stored<std::os::windows::io::OwnedHandle>>>,
}
/// A successful first answer, late response, slow retry, unplug or rule change
/// cancels the learned split. The total reply budget remains unchanged.
#[derive(Default)]
pub(super) struct RetryPacing {
    revision: u64,
    request: Vec<u8>,
    consecutive: u8,
    last: Option<Instant>,
}
impl RetryPacing {
    fn same(&self, revision: u64, q: &[u8]) -> bool {
        self.revision == revision
            && self.request == q
            && self
                .last
                .is_some_and(|at| at.elapsed() < Duration::from_secs(300))
    }
    pub(super) fn credit(&self, revision: u64, q: &[u8], ms: u64) -> u64 {
        if ms >= 1000 && self.consecutive >= 2 && self.same(revision, q) {
            ms / 3
        } else {
            0
        }
    }
    pub(super) fn observe(&mut self, revision: u64, q: &[u8], fast_retry: bool) {
        if !fast_retry {
            *self = Self::default();
            return;
        }
        self.consecutive = if self.same(revision, q) {
            self.consecutive.saturating_add(1)
        } else {
            1
        };
        self.revision = revision;
        self.last = Some(Instant::now());
        self.request = q.to_vec();
    }
}
pub(super) type Slot = Arc<Handles>;
impl Pool {
    pub(super) fn slot(&self, index: usize) -> Slot {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(index)
            .or_default()
            .clone()
    }
}

// A HID file has a per-handle input queue. Pre-arm the overlapped read before
// writing, so fast replies are not lost. Never interpret old bytes as a reply.
// On overflow use a fresh handle rather than chasing a continuous producer.
fn clean(mut read: impl FnMut() -> Option<usize>) -> bool {
    for _ in 0..32 {
        match read() {
            Some(0) => return true,
            None => return false,
            _ => {}
        }
    }
    false
}
pub(super) fn ready(device: &HidDevice) -> bool {
    let mut buf = [0; 1024];
    clean(|| device.read_timeout(&mut buf, 0).ok())
}

/// Count consecutive independent samples. Never generate a value or infer a
/// link from missing data.
#[derive(Default)]
pub(super) struct Stability<T> {
    last: Option<T>,
    repeats: u8,
}
impl<T: PartialEq> Stability<T> {
    pub(super) fn observe(&mut self, value: T, urgent: bool) {
        self.repeats = if !urgent && self.last.as_ref() == Some(&value) {
            self.repeats.saturating_add(1)
        } else {
            0
        };
        self.last = Some(value);
    }
    pub(super) fn gap(&self, base: Duration, limit: Option<Duration>) -> Duration {
        let Some(limit) = limit else { return base };
        base.saturating_mul(1 << (self.repeats / 2).min(4))
            .min(limit)
            .max(base)
    }
    // The listener runs alongside inventory. Keep a quick confirmation on
    // a new/changed gauge. After one match wait half an inventory interval,
    // then let inventory lead after a second independent match.
    // Only the write deadline changes. Incoming frames never wait on it.
    pub(super) fn stream_gap(
        &self,
        base: Duration,
        timing: Option<(Duration, Duration)>,
    ) -> Duration {
        let Some((limit, floor)) = timing else {
            return base;
        };
        match self.repeats {
            0 => base,
            1 => base.max(limit / 2),
            _ => base.max(limit).max(floor),
        }
    }
}

impl Handles {
    pub(super) fn take_ready(&self, revision: u64) -> Option<HidDevice> {
        let cached = self.input.lock().ok()?.take();
        cached
            .filter(|(rev, last, d)| {
                *rev == revision && last.elapsed() <= Duration::from_secs(300) && ready(d)
            })
            .map(|(_, _, d)| d)
    }
    pub(super) fn keep(&self, revision: u64, dev: HidDevice) {
        if let Ok(mut guard) = self.input.lock() {
            *guard = Some((revision, Instant::now(), dev));
        }
    }
}

pub(super) fn transaction<T>(
    info: &DeviceInfo,
    api: &HidApi,
    reusable: bool,
    execute: impl FnOnce(&HidDevice) -> Option<T>,
) -> Option<T> {
    let slot = (reusable && !access::probing())
        .then(|| discovery::session(info, api))
        .flatten();
    let revision = custom::native::revision();
    let cached = slot.as_ref().and_then(|s| s.take_ready(revision));
    let dev = match cached {
        Some(d) => d,
        _ => {
            let d = access::open(info, api).ok()?;
            if slot.is_some() && !ready(&d) {
                drop(d);
                return execute(&access::open(info, api).ok()?);
            }
            d
        }
    };
    let value = execute(&dev)?;
    if let Some(s) = slot {
        s.keep(revision, dev);
    }
    Some(value)
}

// A feature GET reads synchronously; unlike an interrupt read it has no
// accumulated input queue. A valid transfer can represent an empty slot.
pub(super) fn control<T>(
    info: &DeviceInfo,
    api: &HidApi,
    run: impl FnOnce(&mut Option<std::os::windows::io::OwnedHandle>) -> Option<T>,
) -> Option<T> {
    let slot = (!access::probing())
        .then(|| discovery::session(info, api))
        .flatten();
    let revision = custom::native::revision();
    let mut handle = slot
        .as_ref()
        .and_then(|s| s.control.lock().ok()?.take())
        .filter(|(rev, last, _)| *rev == revision && last.elapsed() <= Duration::from_secs(300))
        .map(|(_, _, d)| d);
    let value = run(&mut handle);
    if let (Some(s), Some(h)) = (slot, handle)
        && let Ok(mut guard) = s.control.lock()
    {
        *guard = Some((revision, Instant::now(), h));
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_requires_repeated_evidence_and_is_request_scoped() {
        let mut pacing = RetryPacing::default();
        pacing.observe(4, &[1, 2], true);
        assert_eq!(pacing.credit(4, &[1, 2], 1200), 0);
        pacing.observe(4, &[1, 2], true);
        assert_eq!(pacing.credit(4, &[1, 2], 1200), 400);
        assert_eq!(pacing.credit(4, &[1, 2], 400), 0);
        assert_eq!(pacing.credit(4, &[2, 2], 1200), 0);
        assert_eq!(pacing.credit(5, &[1, 2], 1200), 0);
        pacing.observe(4, &[1, 2], false);
        assert_eq!(pacing.credit(4, &[1, 2], 1200), 0);
    }
    #[test]
    fn adaptive_stability_only_spaces_unchanged_samples() {
        let mut state = Stability::default();
        let base = Duration::from_secs(3);
        let cap = Some(Duration::from_secs(15));
        for expected in [3, 3, 6, 6, 12, 12, 15, 15] {
            state.observe(83, false);
            assert_eq!(state.gap(base, cap).as_secs(), expected);
        }
        assert_eq!(state.gap(base, None), base);
        assert_eq!(state.gap(Duration::from_secs(60), cap).as_secs(), 60);
        state.observe(82, false);
        assert_eq!(state.gap(base, cap), base);
        for _ in 0..10 {
            state.observe(82, true);
        }
        assert_eq!(state.gap(base, cap), base);
    }
    #[test]
    fn clean_before_request_or_discard_handle() {
        let mut q = [Some(8), Some(8), Some(0)].into_iter();
        assert!(clean(|| q.next().unwrap()));
        assert!(!clean(|| None));
        let mut n = 0;
        assert!(!clean(|| {
            n += 1;
            Some(1)
        }));
        assert_eq!(n, 32);
    }
}
