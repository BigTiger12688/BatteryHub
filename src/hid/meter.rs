//! Count logical reads, not setup packets, retries or HID enumerations. The
//! final key may be decoded from the last packet (including the paired slot).
use super::{Device, DeviceInfo, identity};
use crate::energy::{Event, observe};
use std::{cell::Cell, collections::BTreeMap, sync::Mutex};

type Bindings = BTreeMap<(String, u8), String>;
static KEYS: Mutex<Bindings> = Mutex::new(BTreeMap::new());

// Only use prior routing for failed requests on the same collection and
// slot. Never assign an unknown failure by vendor/product ID alone.
pub(super) fn retain(present: &std::collections::BTreeSet<String>) {
    if let Ok(mut keys) = KEYS.lock() {
        keys.retain(|(path, _), _| present.contains(path));
    }
}

pub(super) fn result(info: &DeviceInfo, slot: u8, reply: Option<&Device>) {
    if super::traffic::denied() {
        return;
    }
    if let Some(d) = reply {
        super::traffic::classify(d);
    }
    let key = reply
        .map(|d| super::custom::native::device_key((info.vendor_id(), info.product_id()), &d.key));
    super::traffic::finish(key.as_deref(), reply.is_some());
    let binding = (identity::cache_key(info), slot);
    if let Some(key) = key {
        if key.is_empty() {
            return;
        }
        if let Ok(mut keys) = KEYS.lock() {
            keys.insert(binding, key.to_string());
        }
        observe(&key, Event::Query);
    } else {
        let last = KEYS
            .lock()
            .ok()
            .and_then(|keys| keys.get(&binding).cloned());
        if let Some(key) = last {
            observe(&key, Event::Query);
            observe(&key, Event::Failed);
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum Transfer {
    #[default]
    None,
    Listening,
    Active,
}

thread_local! {
    // A scanner worker executes a complete flow synchronously on one thread.
    // Marker stays disabled outside an instrumented flow (e.g. manual I/O).
    static FLOW: Cell<Option<Transfer>> = const { Cell::new(None) };
}

pub(super) fn active() {
    if FLOW.get().is_some() {
        FLOW.set(Some(Transfer::Active))
    }
}
pub(super) fn listening() {
    if FLOW.get() == Some(Transfer::None) {
        FLOW.set(Some(Transfer::Listening))
    }
}

fn measure<T>(run: impl FnOnce() -> T) -> (Transfer, T) {
    struct Guard(Option<Transfer>);
    impl Drop for Guard {
        fn drop(&mut self) {
            FLOW.set(self.0);
        }
    }
    let _guard = Guard(FLOW.replace(Some(Transfer::None)));
    let reply = run();
    (FLOW.get().unwrap_or_default(), reply)
}

pub(super) fn flow(info: &DeviceInfo, run: impl FnOnce() -> Option<Device>) -> Option<Device> {
    let _batch = super::traffic::begin(info, 0, None, None);
    measured_flow(info, run)
}
pub(super) fn measured_flow(
    info: &DeviceInfo,
    run: impl FnOnce() -> Option<Device>,
) -> Option<Device> {
    let (transfer, row) = measure(run);
    match transfer {
        Transfer::Active => result(info, 0, row.as_ref()),
        Transfer::Listening => {
            if let Some(d) = &row
                && !d.replayed
                && d.live()
            {
                let key = super::custom::native::device_key(
                    (info.vendor_id(), info.product_id()),
                    &d.key,
                );
                observe(&key, Event::Passive);
            }
        }
        Transfer::None => {}
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires an attached HID peripheral with a configured battery query"]
    fn attached_hid_reads_use_the_final_device_key() {
        let rows = crate::hid::scan();
        let mut measured = 0;
        for d in rows {
            if let Some(stats) = crate::energy::report(&d.key) {
                let query = stats["active"].as_u64().unwrap();
                let failed = stats["failed"].as_u64().unwrap();
                let passive = stats["passive"].as_u64().unwrap();
                println!(
                    "{}: queries={query} failed={failed} passive={passive} live={}",
                    d.kind,
                    d.live()
                );
                assert!(failed <= query);
                measured += query;
            }
        }
        assert!(measured > 0, "no matching active HID peripheral");
    }
    #[test]
    fn count_only_attempted_transfers_and_group_retries_with_their_query() {
        active(); // another route cannot contaminate this cycle
        assert_eq!(measure(|| ()).0, Transfer::None);
        assert_eq!(measure(listening).0, Transfer::Listening);
        let (kind, value) = measure(|| {
            listening();
            active();
            active();
            listening();
            42
        });
        assert_eq!((kind, value), (Transfer::Active, 42));
        assert_eq!(measure(|| ()).0, Transfer::None);
    }
}
