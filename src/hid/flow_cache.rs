//! Per-collection polling cache. Failed initial reads and a sleeping device that
//! previously answered are different cases. Never hold the cache during HID I/O.
use super::{Device, Flow};
use std::{collections::BTreeMap, sync::Mutex, time::Instant};

struct Cached {
    flow: Flow,
    at: Instant,
    delay: u16,
    value: Option<Device>,
    // After a timeout keep only the key needed to identify skipped polls.
    last_key: Option<String>,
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
    let mut last_key = None;
    if let Some(saved) = CACHE.lock().ok()?.get(&path)
        && &saved.flow == flow
    {
        if saved.at.elapsed().as_secs() < u64::from(saved.delay) {
            let until = saved.at + std::time::Duration::from_secs(saved.delay.into());
            return match replay(&saved.value) {
                Some(mut d) => {
                    d.recheck_at = Some(until);
                    Some(d)
                }
                None => saved
                    .last_key
                    .clone()
                    .map(|key| Device::cooldown(key, until)),
            };
        }
        last_key = saved
            .value
            .as_ref()
            .map(|d| &d.key)
            .filter(|k| !k.is_empty())
            .or(saved.last_key.as_ref())
            .cloned();
        unanswered = saved.unanswered;
        if hit > 0 && flow.first_attempts.is_some() {
            last = replay(&saved.value);
        }
    }
    let value = read();
    // A denied step is not a new polling interval or a failed attempt.
    // A partial reading can still be delivered without replacing the cache.
    if crate::hid::traffic::denied() {
        return value.or(last);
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
    if value.is_some() {
        last_key = None;
    }
    CACHE.lock().ok()?.insert(
        path,
        Cached {
            flow: flow.clone(),
            at: Instant::now(),
            delay,
            last_key,
            value: value.clone(),
            unanswered,
        },
    );
    value
}

pub(super) fn sync(present: impl Fn(&String) -> bool) {
    if let Ok(mut cache) = CACHE.lock() {
        cache.retain(|p, _| present(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::engine;
    use std::time::Duration;

    #[test]
    fn denied_control_does_not_cache_partial_results_or_count_misses() {
        use crate::{
            energy::{Interaction, PowerPolicy},
            hid::traffic,
        };
        let flow = engine::BASE.configs.load("320F:5048").unwrap().flows[0].clone();
        let key = "test-denied-partial";
        let guard = traffic::known(
            (0x320F, 0x5048),
            key,
            PowerPolicy {
                interaction: Interaction::Passive,
                ..Default::default()
            },
        );
        assert!(!traffic::io(true));
        for result in [None, Some(Device::default())] {
            assert_eq!(poll(key.into(), &flow, || result.clone()), result);
            assert!(!CACHE.lock().unwrap().contains_key(key));
        }
        traffic::finish(Some(key), traffic::Report::Missing);
        drop(guard);
        traffic::forget(Some(key));
    }

    #[test]
    fn same_path_replug_drops_initial_backoff_and_cached_readings() {
        let flow = engine::BASE.configs.load("320F:5048").unwrap().flows[0].clone();
        let path = "test-reused-collection".to_owned();
        for first in [None, Some(Device::default())] {
            poll(path.clone(), &flow, || first);
            sync(|p| p != &path);
            assert!(!CACHE.lock().unwrap().contains_key(&path));
        }
    }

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
    fn cache_miss_cannot_be_recounted_on_each_early_scan() {
        let flow = engine::BASE.configs.load("320F:5048").unwrap().flows[0].clone();
        let path = String::from("test-periodic-miss");
        let d = Device {
            key: flow.key.clone(),
            percent: 63,
            charging: true,
            ..Default::default()
        };
        poll(path.clone(), &flow, || Some(d.clone())).unwrap();
        CACHE.lock().unwrap().get_mut(&path).unwrap().at -= Duration::from_secs(601);
        assert!(poll(path.clone(), &flow, || None).is_none());
        let wait =
            poll(path.clone(), &flow, || panic!("not due")).expect("remember a timed-out query");
        assert_eq!(wait.key, d.key);
        assert!(wait.replayed && !wait.live() && !wait.charging);
        assert_eq!(wait.percent, -1);
        assert_eq!(CACHE.lock().unwrap().remove(&path).unwrap().delay, 600);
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
