//! Session-wide gate for background traffic. No HWND or human input data is persisted.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::*},
    },
    time::Instant,
};

pub const LOCK: u64 = 1;
pub const OFF: u64 = 2;
pub const AWAY: u64 = 4;
pub const SUSPEND: u64 = 8;
pub const START: u64 = 16;
const MASK: u64 = 31;
static PAUSED_MS: AtomicU64 = AtomicU64::new(0);
static PAUSED_SINCE: AtomicU64 = AtomicU64::new(0);
static HOLD_MS: AtomicU64 = AtomicU64::new(300_000);

/// Only affects missing-report grace. Original source timestamps never move.
pub(crate) fn paused_seconds() -> i64 {
    (PAUSED_MS.load(Acquire) / 1000) as i64
}
pub fn display_timeout(seconds: u32) {
    // Give Windows time to finish its configured countdown before probing
    // again. A disabled display timeout does not warrant soft deferrals.
    HOLD_MS.store(
        if seconds == 0 {
            0
        } else {
            u64::from(seconds.clamp(60, 86400) + 10) * 1000
        },
        Release,
    );
}
static RESUMED: std::sync::Condvar = std::sync::Condvar::new();
pub fn wait_for_resume(timeout: std::time::Duration) {
    drop(RESUMED.wait_timeout_while(tracker(), timeout, |_| paused()));
}
static STATE: AtomicU64 = AtomicU64::new(0);
static ENABLED: AtomicBool = AtomicBool::new(false);
static PLAYING: AtomicBool = AtomicBool::new(false);
static HUMAN: AtomicU64 = AtomicU64::new(0);
static TRACKER: LazyLock<Mutex<Tracker>> = LazyLock::new(Default::default);
fn tracker() -> std::sync::MutexGuard<'static, Tracker> {
    TRACKER.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn epoch() -> u64 {
    STATE.load(Acquire)
}
pub fn paused() -> bool {
    epoch() & MASK != 0
}
fn transition(old: u64, mask: u64, bits: u64) -> u64 {
    let new = (old & !mask) | (bits & mask);
    if (new & MASK == 0) != (old & MASK == 0) {
        new.wrapping_add(MASK + 1)
    } else {
        new
    }
}
pub fn set(mask: u64, bits: u64) {
    let mut t = tracker();
    let old = epoch();
    let new = transition(old, mask, bits);
    if old == new {
        return;
    }
    if mask == START && bits == START {
        ENABLED.store(true, Release);
    }
    // SAFETY: no arguments, includes time suspended.
    let now = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
    if old & MASK == 0 {
        PAUSED_SINCE.store(now, Relaxed);
    }
    if new & MASK != 0 {
        STATE.store(new, Release);
        t.reset();
        t.retry = Default::default();
    } else {
        PAUSED_MS.fetch_add(now.saturating_sub(PAUSED_SINCE.load(Relaxed)), Release);
        t.resume = if old & MASK == START {
            None
        } else {
            Some(Instant::now())
        };
        for s in t.devices.values_mut() {
            s.stats.first_live_ms = None;
        }
        STATE.store(new, Release);
        RESUMED.notify_all();
    }
}
pub(crate) fn human_input() {
    HUMAN.fetch_add(1, Relaxed);
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Summary {
    quiet_queries: u64,
    input_matches: u64,
    deferred: u64,
    paused_cycles: u64,
    last_reason: Option<String>,
    first_live_ms: Option<u64>,
}
#[derive(Default)]
struct DeviceState {
    stats: Summary,
    streak: u8,
    latency: u32,
    hold: Option<u32>,
    deferred_pair: Option<(usize, (u16, u16))>,
}
struct Candidate {
    key: String,
    start: u32,
    before: u32,
    window: u32,
}
#[derive(Default)]
struct Tracker {
    devices: HashMap<String, DeviceState>,
    pending: Option<Candidate>,
    human: u64,
    last: Option<u32>,
    overlap: Option<u32>,
    resume: Option<Instant>,
    retry: [std::collections::BTreeSet<(u16, u16)>; 4],
    checking_hold: bool,
}
fn tick() -> u32 {
    // SAFETY: Windows monotonic tick counter has no arguments.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() }
}
fn quiet(now: u32, last: u32) -> bool {
    (30_000..0x80000000).contains(&now.wrapping_sub(last))
}
impl Tracker {
    fn reset(&mut self) {
        self.pending = None;
        self.overlap = None;
        self.last = None;
        self.checking_hold = false;
        for v in self.devices.values_mut() {
            v.deferred_pair = None;
            v.streak = 0;
            v.hold = None;
        }
    }
    fn device(&mut self, k: &str) -> Option<&mut DeviceState> {
        if k.is_empty()
            || k.len() > 1024
            || (self.devices.len() >= 512 && !self.devices.contains_key(k))
        {
            return None;
        }
        Some(self.devices.entry(k.into()).or_default())
    }
    fn user_returned(&mut self) {
        if self.checking_hold {
            for s in self.devices.values_mut() {
                if let Some((feed, pair)) = s.deferred_pair.take() {
                    self.retry[feed].insert(pair);
                }
            }
        }
        self.reset();
    }
    fn sample(&mut self, now: u32, last: u32, human: u64, playing: bool) {
        if playing {
            self.reset();
        } else if self.human != human {
            self.user_returned();
            self.human = human;
        } else if let Some(c) = &self.pending {
            let elapsed = now.wrapping_sub(c.start);
            if last != c.before
                && (!(1..=c.window).contains(&last.wrapping_sub(c.start))
                    || last.wrapping_sub(c.start) > elapsed)
            {
                self.reset();
            } else if elapsed > c.window + 150 {
                let c = self.pending.take().unwrap();
                let d = self.devices.get_mut(&c.key).unwrap();
                if last != c.before {
                    d.stats.input_matches += 1;
                    d.streak = d.streak.saturating_add(1);
                    if d.streak >= 3 {
                        d.hold = Some(now);
                    }
                } else {
                    d.streak = 0;
                    d.hold = None;
                }
            }
        } else if self.last.is_some_and(|x| x != last) {
            self.user_returned();
        }
        self.last = Some(last);
    }
    fn begin(&mut self, k: &str, now: u32, last: u32) {
        // Multiple endpoints in one response window cannot be attributed.
        if self.pending.is_some() || self.overlap.is_some_and(|at| now.wrapping_sub(at) < 1200) {
            self.pending = None;
            self.overlap = Some(now);
            return;
        }
        if k.is_empty() {
            self.overlap = Some(now);
            return;
        }
        if !quiet(now, last) {
            return;
        }
        let Some(d) = self.device(k) else { return };
        d.stats.quiet_queries += 1;
        self.pending = Some(Candidate {
            key: k.into(),
            start: now,
            before: last,
            window: (d.latency.saturating_mul(2) + 100).clamp(250, 1000),
        });
    }
    fn defer(&mut self, k: &str, now: u32) -> bool {
        let Some(d) = self.devices.get_mut(k) else {
            return false;
        };
        if d.hold
            .is_some_and(|at| u64::from(now.wrapping_sub(at)) < HOLD_MS.load(Acquire))
        {
            self.checking_hold = true;
            d.stats.deferred += 1;
            d.stats.last_reason = Some("inputCorrelation".into());
            return true;
        }
        d.hold = None;
        d.deferred_pair = None;
        self.checking_hold = self.devices.values().any(|v| v.deferred_pair.is_some());
        false
    }
}
fn sample(t: &mut Tracker) -> Option<(u32, u32)> {
    let Some(last) = crate::idle::input_stamp() else {
        t.reset();
        return None;
    };
    let now = tick();
    let playing = PLAYING.load(Acquire);
    t.sample(now, last, HUMAN.load(Relaxed), playing);
    (!playing).then_some((now, last))
}
pub fn service(playing: bool) {
    PLAYING.store(playing, Release);
    let mut t = tracker();
    if playing {
        if t.last.is_some() {
            t.reset();
        }
    } else if t.pending.is_some() || t.checking_hold {
        sample(&mut t);
    }
}
pub fn retries(feed: crate::monitor::Feed) -> std::collections::BTreeSet<(u16, u16)> {
    std::mem::take(&mut tracker().retry[feed as usize])
}
pub(crate) fn defer(k: &str, pair: Option<(u16, u16)>) -> bool {
    if !ENABLED.load(Acquire) || paused() {
        return false;
    }
    let mut t = tracker();
    if t.devices.get(k).is_none_or(|d| d.hold.is_none()) {
        return false;
    }
    let held = sample(&mut t).is_some_and(|(now, _)| t.defer(k, now));
    if held && let Some(d) = t.devices.get_mut(k) {
        d.deferred_pair = pair.map(|p| (crate::monitor::Feed::of(k) as usize, p));
    }
    held
}
pub(crate) fn begin(k: &str) {
    if !ENABLED.load(Acquire) || paused() || PLAYING.load(Acquire) {
        return;
    }
    let mut t = tracker();
    if !paused()
        && let Some((now, last)) = sample(&mut t)
    {
        t.begin(k, now, last)
    }
}
pub(crate) fn completed(k: &str, ms: u128) {
    if !ENABLED.load(Acquire) || paused() {
        return;
    }
    let mut t = tracker();
    let Some(d) = t.devices.get_mut(k) else {
        return;
    };
    let latency = ms.min(450) as u32;
    d.latency = if d.latency == 0 {
        latency
    } else {
        (3 * d.latency + latency) / 4
    };
    if let Some(c) = t.pending.as_mut().filter(|c| c.key == k) {
        c.window = c.window.max(2 * latency + 100);
    }
}
pub fn paused_cycle(k: &str) {
    let mut t = tracker();
    let mask = epoch() & MASK;
    if mask == 0 || mask == START {
        return;
    }
    if let Some(d) = t.device(k) {
        d.stats.paused_cycles += 1;
        d.stats.last_reason = Some(
            (if mask & SUSPEND != 0 {
                "suspend"
            } else if mask & LOCK != 0 {
                "locked"
            } else if mask & AWAY != 0 {
                "disconnected"
            } else {
                "displayOff"
            })
            .into(),
        );
    }
}
pub(crate) fn live(k: &str) {
    if !ENABLED.load(Acquire) || paused() {
        return;
    }
    let mut t = tracker();
    if !paused()
        && let Some(at) = t.resume
        && let Some(d) = t.device(k)
    {
        d.stats
            .first_live_ms
            .get_or_insert_with(|| at.elapsed().as_millis() as u64);
    }
}
pub(crate) fn summary(k: &str) -> Option<Summary> {
    tracker().devices.get(k).map(|d| d.stats.clone())
}
pub(crate) fn forget(k: Option<&str>) {
    let mut t = tracker();
    if let Some(k) = k {
        if t.pending.as_ref().is_some_and(|c| c.key == k) {
            t.pending = None;
        }
        t.devices.remove(k);
    } else {
        *t = Tracker::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn any_order_of_lock_off_suspend_and_disconnect_blocks_until_the_last_release() {
        for a in [LOCK, AWAY, OFF, SUSPEND] {
            for b in [LOCK, AWAY, OFF, SUSPEND] {
                let s = transition(0, a, a);
                assert_eq!(transition(s, a, a), s);
                let s = transition(s, b, b);
                assert_eq!(s & MASK, a | b);
                let s = transition(s, a, 0);
                assert_eq!(s & MASK, b & !a);
                let s = transition(s, b, 0);
                assert_eq!(s, 2 * (MASK + 1));
                assert_eq!(transition(s, b, 0), s);
            }
        }
    }
    #[test]
    fn reconnecting_to_a_locked_desktop_does_not_release_the_workers() {
        let away = transition(0, AWAY, AWAY);
        let locked = transition(away, AWAY | LOCK, LOCK);
        assert_eq!(locked & !MASK, away & !MASK);
        assert_eq!(locked & MASK, LOCK);
    }
    fn hits(t: &mut Tracker, start: u32) -> u32 {
        let mut last = start.wrapping_sub(50_000);
        for i in 0..3 {
            let at = start.wrapping_add(i * 60_000);
            t.sample(at, last, 0, false);
            t.begin("one", at, last);
            last = at.wrapping_add(50);
            t.sample(at.wrapping_add(500), last, 0, false);
            assert_eq!(t.defer("one", at.wrapping_add(600)), i == 2);
            assert!(!t.defer("two", at.wrapping_add(600)));
        }
        last
    }
    #[test]
    fn repeated_isolated_matches_are_local_bounded_and_wrap_safe() {
        for start in [100_000, u32::MAX - 10] {
            let mut t = Tracker::default();
            let last = hits(&mut t, start);
            assert_eq!(t.devices["one"].stats.input_matches, 3);
            assert!(!t.defer("one", last.wrapping_add(301_000)));
        }
    }
    #[test]
    fn input_game_and_session_changes_cancel_the_hold() {
        for i in 0..4 {
            let mut t = Tracker::default();
            let last = hits(&mut t, 100_000);
            match i {
                0 => t.sample(last + 900, last, 1, false),
                1 => t.sample(last + 900, last, 0, true),
                2 => t.sample(last + 900, last + 850, 0, false),
                _ => t.reset(),
            }
            assert!(!t.defer("one", last + 1000));
        }
    }
    #[test]
    fn human_input_releases_only_the_deferred_pair_once() {
        let mut t = Tracker::default();
        let last = hits(&mut t, 100_000);
        t.devices.get_mut("one").unwrap().deferred_pair = Some((2, (1, 7)));
        t.sample(last + 3000, last + 2999, 1, false);
        assert_eq!(
            std::mem::take(&mut t.retry[2]),
            std::collections::BTreeSet::from([(1, 7)])
        );
        t.sample(last + 4000, last + 3999, 2, false);
        assert!(t.retry.iter().all(|s| s.is_empty()));
    }
    #[test]
    fn recent_input_ambiguous_bursts_and_unrelated_activity_never_count() {
        for i in 0..6 {
            let mut t = Tracker::default();
            t.begin("a", 60_000, 59_999);
            assert!(t.pending.is_none());
            t.begin("a", 60_000, 5000);
            match i {
                0 => t.begin("b", 60_005, 5000),
                1 => t.sample(60_100, 60_010, 1, false),
                2 => t.sample(60_100, 60_010, 0, true),
                3 => t.sample(60_600, 60_500, 0, false),
                4 => t.sample(60_100, 59_999, 0, false),
                _ => t.sample(60_500, 5000, 0, false),
            }
            t.sample(61_000, 60_010, 0, false);
            assert_eq!(t.devices["a"].stats.input_matches, 0);
        }
    }
    #[test]
    #[ignore = "mutates the real process session gate; run as a separate test process"]
    fn isolated_session_gate() {
        use crate::hid::traffic;
        set(START, START);
        set(START, 0);
        let guard = traffic::named("probe", Default::default());
        assert!(traffic::io(true));
        set(LOCK, LOCK);
        assert!(!traffic::io(true));
        set(OFF, OFF);
        set(LOCK, 0);
        assert!(!traffic::io(false));
        set(OFF, 0);
        assert!(!traffic::io(true));
        drop(guard);
        let _new = traffic::named("probe", Default::default());
        assert!(traffic::io(true));
        live("probe");
        assert!(summary("probe").unwrap().first_live_ms.is_some());
    }
}
