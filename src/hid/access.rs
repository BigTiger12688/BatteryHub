//! In-process HID counters. Never persist paths, serials, report contents or names.
//! A discovery counts one sighting per product, not a physical USB transfer.
use super::{DeviceInfo, HidApi};
use serde::Serialize;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
type Product = (u16, u16);
const LIMIT: usize = 512;

#[derive(Default, Copy, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counters {
    enumerations: u64,
    opens: u64,
    open_failures: u64,
    slow_opens: u64,
    reads: u64,
    writes: u64,
}
#[derive(Default)]
struct Trial {
    attempts: u64,
    successes: u64,
    deferred: u64,
    last: i64,
    last_ms: u64,
    bad: u8,
    until: Option<Instant>,
}
impl Trial {
    fn complete(&mut self, now: Instant, duration: Duration, ok: bool, abnormal: bool) {
        self.attempts += 1;
        self.last = chrono::Utc::now().timestamp();
        self.last_ms = duration.as_millis() as u64;
        self.successes += u64::from(ok);
        // Never slow an established battery route, even after a missed sample.
        if ok || self.successes != 0 || !abnormal {
            self.bad = 0;
            self.until = None;
            return;
        }
        self.bad = self.bad.saturating_add(1);
        if self.bad >= 2 {
            self.until = Some(now + Duration::from_secs((30u64 << (self.bad - 2).min(4)).min(300)));
        }
    }
    fn waiting(&self, now: Instant) -> u64 {
        self.until
            .map_or(0, |t| t.saturating_duration_since(now).as_millis() as u64)
    }
}
// Do not let two failed sibling collections suppress the first attempt on a
// third one. The exclusion covers the receiver, the cooldown only this route.
type Route = (String, String, String);
struct State {
    counters: BTreeMap<Product, Counters>,
    trials: BTreeMap<Route, Trial>,
    excluded: BTreeSet<String>,
}
static STATE: Mutex<State> = Mutex::new(State {
    counters: BTreeMap::new(),
    trials: BTreeMap::new(),
    excluded: BTreeSet::new(),
});
fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}
fn count(pair: Product, f: impl FnOnce(&mut Counters)) {
    let mut s = state();
    if s.counters.len() < LIMIT || s.counters.contains_key(&pair) {
        f(s.counters.entry(pair).or_default());
    }
}
pub fn counters(pair: Product) -> Option<Counters> {
    state().counters.get(&pair).copied()
}
pub(super) fn enumerate(api: &HidApi) {
    let products: BTreeSet<_> = api.device_list().map(product).collect();
    for pair in products {
        count(pair, |m| m.enumerations += 1)
    }
}
fn product(info: &DeviceInfo) -> Product {
    (info.vendor_id(), info.product_id())
}

pub(crate) fn opening<T>(
    pair: Product,
    run: impl FnOnce() -> T,
    failed: impl FnOnce(&T) -> bool,
) -> Option<T> {
    if !super::traffic::may_transfer() {
        return None;
    }
    let start = Instant::now();
    let result = run();
    let slow = start.elapsed() >= Duration::from_millis(500);
    let failure = failed(&result);
    count(pair, |m| {
        m.opens += 1;
        m.open_failures += u64::from(failure);
        m.slow_opens += u64::from(slow);
    });
    if slow || failure {
        abnormal();
    }
    Some(result)
}
pub(super) fn open(info: &DeviceInfo, api: &HidApi) -> hidapi::HidResult<hidapi::HidDevice> {
    opening(product(info), || info.open_device(api), Result::is_err)
        .unwrap_or(Err(hidapi::HidError::HidApiErrorEmpty))
}

pub(crate) fn configure(excluded: &[String]) {
    state().excluded = excluded.iter().cloned().collect();
}
fn blocked(excluded: &BTreeSet<String>, id: &str) -> bool {
    let base = id.split('@').next().unwrap_or(id);
    excluded.contains(base) || excluded.contains(id)
        // If Windows cannot identify the specific receiver, fail closed for this product.
        || (base == id && excluded.iter().any(|s| s.split_once('@').is_some_and(|(p, _)| p == base)))
}
fn enabled() -> bool {
    super::safety::EXPERIMENTAL.load(std::sync::atomic::Ordering::Acquire)
}
pub(super) fn permitted(info: &DeviceInfo) -> bool {
    if !enabled() {
        return false;
    }
    let unit = super::discovery::unit(info);
    !blocked(&state().excluded, &unit)
}
struct Attempt {
    key: Route,
    started: Instant,
    transferred: bool,
    abnormal: bool,
    ok: bool,
}
thread_local! { static CURRENT:RefCell<Option<Attempt>>=const {RefCell::new(None)}; }
pub(super) fn probing() -> bool {
    CURRENT.with_borrow(Option::is_some)
}
pub(super) struct Probe(Option<Attempt>, std::marker::PhantomData<std::rc::Rc<()>>);
impl Probe {
    pub(super) fn start(info: &DeviceInfo, rule: &str) -> Option<Self> {
        if !enabled() {
            return None;
        }
        let id = super::discovery::unit(info);
        let mut st = state();
        if blocked(&st.excluded, &id) {
            return None;
        }
        let endpoint = format!(
            "IF {} · {:04X}:{:04X}",
            info.interface_number(),
            info.usage_page(),
            info.usage()
        );
        let key = (id, rule.to_owned(), endpoint);
        if let Some(t) = st.trials.get_mut(&key)
            && t.waiting(Instant::now()) > 0
        {
            t.deferred += 1;
            return None;
        }
        let previous = CURRENT.replace(Some(Attempt {
            key,
            started: Instant::now(),
            transferred: false,
            abnormal: false,
            ok: false,
        }));
        Some(Self(previous, std::marker::PhantomData))
    }
    pub(super) fn success(&self) {
        CURRENT.with_borrow_mut(|cur| {
            if let Some(c) = cur {
                c.ok = true;
            }
        });
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        let Some(c) = CURRENT.replace(self.0.take()) else {
            return;
        };
        if !c.transferred && !c.abnormal {
            return;
        }
        let mut st = state();
        if st.trials.len() < LIMIT || st.trials.contains_key(&c.key) {
            let elapsed = c.started.elapsed();
            st.trials.entry(c.key).or_default().complete(
                Instant::now(),
                elapsed,
                c.ok,
                c.abnormal || elapsed >= Duration::from_millis(500),
            );
        }
    }
}
pub(super) fn abnormal() {
    CURRENT.with_borrow_mut(|cur| {
        if let Some(c) = cur {
            c.abnormal = true;
        }
    });
}
pub(super) fn still_allowed() -> bool {
    CURRENT.with_borrow(|cur| {
        cur.as_ref()
            .is_none_or(|c| enabled() && !blocked(&state().excluded, &c.key.0))
    })
}
pub(super) fn admitted(pair: Product, write: bool) {
    CURRENT.with_borrow_mut(|cur| {
        if let Some(c) = cur {
            c.transferred = true;
        }
    });
    count(pair, |m| if write { m.writes += 1 } else { m.reads += 1 });
}

pub fn diagnostics() -> serde_json::Value {
    let (scope, devices) = super::discovery::units();
    let st = state();
    let now = Instant::now();
    let mut rows = vec![];
    for ((unit, rule, endpoint), t) in &st.trials {
        rows.push(serde_json::json!({"unit":unit,"rule":rule,"endpoint":endpoint,"attempts":t.attempts,"successes":t.successes,
            "last":t.last,"durationMs":t.last_ms,"deferred":t.deferred,"backoffMs":t.waiting(now)}));
    }
    serde_json::json!({"scope":scope,"devices":devices,"probes":rows})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_unproven_abnormal_attempts_back_off_and_skips_never_extend_it() {
        let start = Instant::now();
        let mut t = Trial::default();
        let elapsed = Duration::from_secs(2);
        for _ in 0..10 {
            t.complete(start, elapsed, true, true);
        }
        assert_eq!(t.waiting(start), 0);
        t.complete(start, elapsed, false, true);
        t.complete(start, elapsed, false, true);
        assert_eq!(t.waiting(start), 0);
        let mut t = Trial::default();
        for _ in 0..5 {
            t.complete(start, elapsed, false, false);
        }
        assert_eq!(t.waiting(start), 0);
        t.complete(start, elapsed, false, true);
        assert_eq!(t.waiting(start), 0);
        t.complete(start, elapsed, false, true);
        assert_eq!(t.waiting(start), 30000);
        assert_eq!(t.waiting(start + Duration::from_secs(30)), 0);
        for _ in 0..12 {
            t.complete(start, elapsed, false, true);
        }
        assert_eq!(t.waiting(start), 300000);
        t.complete(start, elapsed, true, false);
        assert_eq!(t.waiting(start), 0);
    }
    #[test]
    fn exclusion_is_per_container_and_safe_when_container_is_unknown() {
        let one = BTreeSet::from(["1234:ABCD@receiver1".to_owned()]);
        assert!(blocked(&one, "1234:ABCD@receiver1"));
        assert!(blocked(&one, "1234:ABCD"));
        assert!(!blocked(&one, "1234:ABCD@receiver2"));
        assert!(!blocked(&one, "1234:ABCE@receiver1"));
        assert!(blocked(
            &BTreeSet::from(["1234:ABCD".into()]),
            "1234:ABCD@receiver2"
        ));
        let settings: crate::monitor::Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.probe_exclusions.is_empty());
        assert!(!settings.experimental);
    }
    #[test]
    fn admission_is_not_a_read_or_write_and_denied_io_is_not_counted() {
        let pair = (0xFFFA, 0x01AC);
        let _s = super::super::traffic::known(pair, "access:test", Default::default());
        assert!(super::super::traffic::reserve());
        assert!(counters(pair).is_none());
        assert!(super::super::traffic::io(true));
        assert!(super::super::traffic::io(false));
        assert_eq!(opening(pair, || None::<()>, Option::is_none), Some(None));
        let c = counters(pair).unwrap();
        assert_eq!((c.reads, c.writes, c.opens, c.open_failures), (1, 1, 1, 1));
        drop(_s);
        let _pause = super::super::traffic::known(
            pair,
            "access:pause",
            crate::energy::PowerPolicy {
                interaction: crate::energy::Interaction::Passive,
                ..Default::default()
            },
        );
        assert!(!super::super::traffic::io(true));
        assert_eq!(counters(pair).unwrap().writes, 1);
    }
    #[test]
    #[ignore = "One normal read of configured devices with all experimental probes excluded"]
    fn attached_regular_reads_while_excluded() {
        use super::super::{discovery, safety};
        let _watch = discovery::watch_inventory();
        let api = discovery::api().unwrap();
        let units: Vec<_> = api.device_list().map(discovery::unit).collect();
        configure(&units);
        safety::set_experimental(true);
        assert!(api.device_list().all(|d| !permitted(d)));
        let devices = super::super::scan();
        let mut live = 0;
        for d in devices.iter().filter(|d| d.live()) {
            let Some(c) = d.usb_id.and_then(counters) else {
                continue;
            };
            println!(
                "{} live. opens={} reads={} writes={} enumerations={}",
                d.kind, c.opens, c.reads, c.writes, c.enumerations
            );
            assert_eq!(c.enumerations, 1);
            live += 1;
        }
        assert!(live > 0);
        assert_eq!(diagnostics()["probes"], serde_json::json!([]));
        // A confirmation for a different receiver must not open even a
        // read-only handle or consume a pending frame on these devices.
        let inventory_io = || {
            api.device_list()
                .map(product)
                .map(|id| {
                    let c = counters(id).unwrap_or_default();
                    (id, (c.opens, c.reads, c.writes))
                })
                .collect::<BTreeMap<_, _>>()
        };
        let before = inventory_io();
        let mut focus = super::super::traffic::Focus::default();
        let absent = (1..=u16::MAX)
            .map(|pid| (0xfffe, pid))
            .find(|pair| !before.contains_key(pair))
            .unwrap();
        focus.pairs.insert(absent);
        let pass = super::super::scan_focused(Some(focus));
        assert!(pass.complete && pass.rows.is_empty());
        assert_eq!(inventory_io(), before);
        safety::set_experimental(false);
        configure(&[]);
    }
    #[test]
    #[ignore = "Physical HID monitor comparison. Run alone, with other monitors stopped."]
    fn attached_monitor_cadence() {
        use super::super::{self as hid, discovery, traffic};
        let _watch = discovery::watch_inventory();
        hid::set_experimental(false);
        traffic::configure(&crate::monitor::Settings {
            adaptive_poll: true,
            interval: 60,
            ..Default::default()
        });
        hid::enable_power_events();
        let plan = crate::idle::QueryPlan::default();
        let mut scheduled = hid::ReceiverSchedule::default();
        let mut keys = BTreeMap::new();
        let start = Instant::now();
        let mut next = start;
        let mut rounds = 0;
        loop {
            scheduled.wake_requested();
            let mut rows = scheduled.poll(&plan, false);
            if Instant::now() >= next {
                let t = Instant::now();
                rows.extend(hid::scan());
                println!("standard={} ms", t.elapsed().as_millis());
                next = t + Duration::from_secs(60);
                rounds += 1;
            }
            for row in rows.iter().filter(|r| !r.replayed) {
                let Some(pair) = row.usb_id else { continue };
                keys.insert(row.key.clone(), pair);
                println!(
                    "{}s {:04X}:{:04X} live={} online={} charge={}",
                    start.elapsed().as_secs(),
                    pair.0,
                    pair.1,
                    row.live(),
                    row.connected,
                    row.charging
                );
            }
            if rounds >= 3 {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        assert!(!keys.is_empty());
        for (key, pair) in keys {
            let c = counters(pair).unwrap();
            let diag = serde_json::to_value(traffic::snapshot(&key)).unwrap();
            println!(
                "{:04X}:{:04X} opens={} reads={} writes={} retries={} timeouts={} failures={}",
                pair.0,
                pair.1,
                c.opens,
                c.reads,
                c.writes,
                diag["retries"],
                diag["timeouts"],
                diag["failures"]
            );
            assert_eq!(c.open_failures, 0);
        }
    }
    #[test]
    #[ignore = "Uses only attached HID metadata. No probe command or device write."]
    fn attached_probe_isolation() {
        use super::super::{discovery, safety};
        let _watch = discovery::watch_inventory();
        let api = discovery::api().unwrap();
        let d = api
            .device_list()
            .find(|d| discovery::unit(d).contains('@'))
            .unwrap();
        let pair = product(d);
        let id = discovery::unit(d);
        assert_eq!(diagnostics()["scope"], "receivers");
        assert!(diagnostics()["devices"].get(&id).is_some());
        let before = counters(pair).unwrap();
        safety::set_experimental(true);
        let attempt = Probe::start(d, "test").unwrap();
        assert!(still_allowed());
        configure(std::slice::from_ref(&id));
        assert!(!still_allowed());
        drop(attempt);
        assert!(!permitted(d));
        assert!(Probe::start(d, "test").is_none());
        assert!(still_allowed());
        assert!(!safety::ignored(pair.0, pair.1));
        configure(&[]);
        for _ in 0..2 {
            let _attempt = Probe::start(d, "simulated").unwrap();
            abnormal();
        }
        assert!(Probe::start(d, "simulated").is_none());
        assert!(Probe::start(d, "other").is_some());
        if let Some(sibling) = api
            .device_list()
            .find(|other| discovery::unit(other) == id && other.usage_page() != d.usage_page())
        {
            assert!(Probe::start(sibling, "simulated").is_some());
        }
        assert!(still_allowed());
        for _ in 0..100 {
            let _ = diagnostics();
        }
        let report = diagnostics();
        assert_eq!(report["probes"][0]["attempts"], 2);
        assert_eq!(report["probes"][0]["deferred"], 1);
        assert!(
            !report
                .to_string()
                .contains(&d.path().to_string_lossy().to_string())
        );
        let after = counters(pair).unwrap();
        assert_eq!(
            (
                before.enumerations,
                before.opens,
                before.reads,
                before.writes
            ),
            (after.enumerations, after.opens, after.reads, after.writes)
        );
        println!(
            "{} HID units, diagnostics x100 added 0 enumerations, opens, GETs, writes. Synthetic slow probe isolated.",
            discovery::units().1.len()
        );
        safety::set_experimental(false);
    }
}
