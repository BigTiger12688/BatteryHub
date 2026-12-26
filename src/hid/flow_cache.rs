//! Per-collection polling cache. Failed initial reads and a sleeping device that
//! previously answered are different cases. Never hold the cache during HID I/O.
use super::{Device, Flow, HidApi};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
    time::Instant,
};

struct Cached {
    flow: Flow,
    at: Instant,
    delay: u16,
    value: Option<Device>,
    // None after the first reply, even if a later request times out.
    unanswered: Option<u8>,
}
static CACHE: Mutex<BTreeMap<String, Cached>> = Mutex::new(BTreeMap::new());

fn replay(value: &Option<Device>) -> Option<Device> {
    value.clone().map(|mut d| {
        d.replayed = true;
        d
    })
}

pub(super) fn poll(
    path: String,
    flow: &Flow,
    read: impl FnOnce() -> Option<Device>,
) -> Option<Device> {
    let [hit, miss] = flow.cache?;
    let mut unanswered = Some(0u8);
    let mut last = None;
    if let Some(saved) = CACHE.lock().ok()?.get(&path)
        && &saved.flow == flow
    {
        if saved.at.elapsed().as_secs() < u64::from(saved.delay) {
            return replay(&saved.value);
        }
        unanswered = saved.unanswered;
        if hit > 0 && flow.first_attempts.is_some() {
            last = replay(&saved.value);
        }
    }
    let value = read();
    if value.is_none() && crate::hid::traffic::denied() {
        return last;
    }
    let delay = match flow.first_attempts {
        None => {
            if value.as_ref().is_some_and(|d| d.percent >= 0) {
                hit
            } else {
                miss
            }
        }
        Some(_) if value.is_some() => {
            unanswered = None;
            hit
        }
        Some(limit) => {
            if let Some(n) = unanswered.as_mut() {
                *n = n.saturating_add(1);
                if *n >= limit { miss } else { 0 }
            } else {
                // The scheduled GET failed. Let the monitor age out the last
                // sample instead of replaying a live value indefinitely.
                hit
            }
        }
    };
    CACHE.lock().ok()?.insert(
        path,
        Cached {
            flow: flow.clone(),
            at: Instant::now(),
            delay,
            value: value.clone(),
            unanswered,
        },
    );
    value
}

pub(super) fn sync(api: &HidApi) {
    if let Ok(mut cache) = CACHE.lock()
        && !cache.is_empty()
    {
        let present: BTreeSet<_> = api
            .device_list()
            .filter(|c| !crate::hid::blocked(c))
            .map(crate::hid::identity::cache_key)
            .collect();
        cache.retain(|p, _| present.contains(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::engine;
    use std::time::Duration;

    #[test]
    fn initial_backoff_resets_on_unplug_and_after_a_valid_answer() {
        let flow = engine::BASE.configs.load("260D:1175").unwrap().flows[0].clone();
        let path = "test-receiver".to_owned();
        for _ in 0..5 {
            let mut asked = false;
            assert!(
                poll(path.clone(), &flow, || {
                    asked = true;
                    None
                })
                .is_none()
            );
            assert!(asked);
        }
        assert!(poll(path.clone(), &flow, || panic!("premature retry")).is_none());
        assert_eq!(CACHE.lock().unwrap().remove(&path).unwrap().delay, 600);
        assert!(poll(path.clone(), &flow, || Some(Device::default())).is_some());
        for _ in 0..7 {
            let mut asked = false;
            poll(path.clone(), &flow, || {
                asked = true;
                None
            });
            assert!(asked);
        }
        CACHE.lock().unwrap().remove(&path);
    }

    #[test]
    fn a_sleeping_keyboard_replays_a_previous_sample_without_hid_traffic() {
        let flow = engine::BASE.configs.load("320F:5048").unwrap().flows[0].clone();
        let path = "test-keyboard".to_owned();
        let d = poll(path.clone(), &flow, || {
            Some(Device {
                percent: 58,
                ..Default::default()
            })
        })
        .unwrap();
        assert!(!d.replayed);
        assert!(
            poll(path.clone(), &flow, || panic!("keyboard woke"))
                .unwrap()
                .replayed
        );
        CACHE.lock().unwrap().get_mut(&path).unwrap().at -= Duration::from_secs(601);
        assert!(poll(path.clone(), &flow, || None).is_none());
        assert!(poll(path.clone(), &flow, || panic!("backoff")).is_none());
        assert_eq!(CACHE.lock().unwrap().remove(&path).unwrap().delay, 600);
    }
}
