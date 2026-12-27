//! Configuration-driven HID feature directories, channel selection and retry gates.
mod razer;
mod rog;

use super::{engine, logitech};
use crate::Device;
use hidapi::{DeviceInfo, HidApi};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Radio {
    Directory(Box<razer::Directory>),
    Channels(rog::Channels),
    Indexed(Box<logitech::Indexed>),
    Schedule {
        #[serde(rename = "initialSec")]
        initial_sec: u16,
        #[serde(rename = "retrySec")]
        retry_sec: Vec<u16>,
    },
}
impl Radio {
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Directory(d) => d.valid(),
            Self::Channels(c) => c.valid(),
            Self::Indexed(i) => i.valid(),
            Self::Schedule {
                initial_sec,
                retry_sec,
            } => {
                *initial_sec <= 3600
                    && (1..=16).contains(&retry_sec.len())
                    && retry_sec.iter().all(|s| (1..=3600).contains(s))
            }
        }
    }
    pub(crate) fn valid_for(&self, cfg: &engine::Config) -> bool {
        match self {
            Self::Directory(d) => d.valid_for(cfg),
            Self::Channels(c) => c.valid_for(cfg),
            Self::Indexed(_) => {
                !cfg.flows.is_empty() && cfg.flows.iter().all(|f| f.valid() && f.external())
            }
            Self::Schedule { .. } => !cfg.flows.is_empty(),
        }
    }
    pub(crate) fn compatible(&self, base: &Self) -> bool {
        self.valid()
            && match (self, base) {
                (Self::Directory(d), Self::Directory(b)) => d.compatible(b),
                (Self::Channels(c), Self::Channels(b)) => c.compatible(b),
                (Self::Indexed(i), Self::Indexed(b)) => i.compatible(b),
                (Self::Schedule { .. }, Self::Schedule { .. }) => true,
                _ => false,
            }
    }
}
pub(super) fn text(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 100 && !s.chars().any(char::is_control)
}
pub(super) fn poll_receivers(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    super::flow::bus::poll(api, tx);
    razer::receivers(api, tx);
}
struct Gate {
    next: Instant,
    failures: usize,
    last: Option<Device>,
    policy: (u64, engine::Config),
}
static GATES: Mutex<BTreeMap<String, Gate>> = Mutex::new(BTreeMap::new());
pub(super) fn sync(present: impl Fn(&String) -> bool) {
    if let Ok(mut gates) = GATES.lock() {
        gates.retain(|key, _| present(key));
    }
}
pub(super) fn scheduled(
    info: &DeviceInfo,
    minimum: u64,
    read: impl FnOnce() -> Option<Device>,
) -> Option<Device> {
    let id = super::custom::native::binding((info.vendor_id(), info.product_id()));
    let cfg = engine::config(&id);
    let Radio::Schedule {
        initial_sec,
        retry_sec,
    } = cfg.radio.as_deref()?
    else {
        return None;
    };
    let key = super::identity::cache_key(info);
    let now = Instant::now();
    let mut gates = GATES.lock().ok()?;
    let init = || Gate {
        next: now + Duration::from_secs((*initial_sec).into()),
        failures: 0,
        last: None,
        policy: (minimum, cfg.clone()),
    };
    let g = gates.entry(key).or_insert_with(init);
    if g.policy.0 != minimum || g.policy.1 != cfg {
        *g = init();
    }
    poll_gate(g, now, minimum, retry_sec, read)
}

fn poll_gate(
    g: &mut Gate,
    now: Instant,
    minimum: u64,
    retry_sec: &[u16],
    read: impl FnOnce() -> Option<Device>,
) -> Option<Device> {
    if now >= g.next {
        if let Some(d) = read() {
            g.next = now + Duration::from_secs(minimum);
            g.failures = 0;
            g.last = Some(d.clone());
            return Some(d);
        }
        // The transport did not run. Leave both the deadline and the
        // previous result untouched until the first admitted query.
        if super::traffic::denied() {
            return None;
        }
        let sec = retry_sec.get(g.failures).or_else(|| retry_sec.last())?;
        g.next = now + Duration::from_secs(u64::from(*sec).max(minimum));
        g.failures = g.failures.saturating_add(1);
        // One failed exchange must reach the meter as a failure. Returning
        // a synthetic status here also reused stale charge and signal bits.
        return None;
    }
    let last = g.last.as_ref()?;
    if g.failures > 0 {
        return Some(Device::cooldown(last.key.clone(), g.next));
    }
    let mut last = last.clone();
    last.replayed = true;
    last.recheck_at = Some(g.next);
    Some(last)
}
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    let library = engine::snapshot();
    let id = engine::key((vid, pid));
    library.configs.get(&id).is_some_and(|cfg| {
        matches!(
            cfg.radio.as_deref(),
            Some(Radio::Directory(_) | Radio::Channels(_))
        )
    }) || library
        .adapters
        .get(&id)
        .is_some_and(|a| a.adapter == "Vendor")
        || ((1..=65534).contains(&pid)
            && library
                .configs
                .get(&format!("{vid:04X}:*"))
                .is_some_and(|cfg| cfg.flows.iter().any(|v| v.address_matches(pid))))
}
pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    super::meter::flow(info, || rog::poll(api, info, usage))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passive_vendor_poll_preserves_retry_budget_and_resumes_on_the_first_eligible_scan() {
        use crate::{
            energy::{Interaction, PowerPolicy},
            hid::traffic,
        };
        let now = Instant::now();
        let active = Device {
            key: "test:gate-resume".into(),
            percent: 39,
            ..Default::default()
        };
        let mut gate = Gate {
            next: now,
            failures: 0,
            last: Some(active.clone()),
            policy: (30, Default::default()),
        };
        {
            let _pause = traffic::known(
                (0xbeef, 0xc123),
                &active.key,
                PowerPolicy {
                    interaction: Interaction::Passive,
                    ..Default::default()
                },
            );
            let result = poll_gate(&mut gate, now, 30, &[180], || {
                assert!(!traffic::io(true));
                assert!(traffic::denied());
                None
            });
            assert_eq!((gate.failures, gate.next), (0, now));
            assert!(result.is_none());
        }
        let resumed = Device {
            percent: 41,
            ..active
        };
        assert_eq!(
            poll_gate(&mut gate, now, 30, &[180], || Some(resumed.clone())),
            Some(resumed)
        );
        let next = now + Duration::from_secs(30);
        assert!(poll_gate(&mut gate, next, 30, &[180], || None).is_none());
        assert_eq!(
            (gate.failures, gate.next),
            (1, next + Duration::from_secs(180))
        );
    }
    #[test]
    fn missed_scheduled_reply_is_counted_once_and_cannot_replay_charge_or_confirm_loss() {
        use crate::monitor::{Feed, LinkSchedule, Monitor};
        let start = Instant::now();
        let wall = 1_760_000_000;
        let at = |s| start + Duration::from_secs(s);
        let mut gate = Gate {
            next: start,
            failures: 0,
            last: None,
            policy: (60, Default::default()),
        };
        let level = Device {
            key: "wireless:headset".into(),
            kind: "headset".into(),
            charging: true,
            millivolts: 3990,
            grace_sec: 0,
            percent: 67,
            ..Default::default()
        };
        let mut m = Monitor::default();
        let read = |s, g: &mut Gate, sample: Option<Device>| {
            poll_gate(g, at(s), 60, &[120, 240], || sample)
        };
        let first = read(0, &mut gate, Some(level.clone())).unwrap();
        m.receive(Feed::Standard, vec![first], wall);
        let miss = read(60, &mut gate, None);
        assert!(
            miss.is_none(),
            "a timeout must be metered as a missed HID request"
        );
        m.receive(Feed::Standard, vec![], wall + 60);
        assert!(m.needs_confirmation(Feed::Standard));
        let mut jobs = LinkSchedule::default();
        assert_eq!(jobs.next(&mut m, at(60), false, at(360)), at(62));
        jobs.inventory(at(62));
        for sec in [62, 75, 120, 179] {
            let waiting = poll_gate(&mut gate, at(sec), 60, &[120, 240], || {
                panic!("queried early")
            })
            .unwrap();
            assert!(waiting.replayed && !waiting.live() && !waiting.charging && !waiting.asleep);
            assert_eq!(waiting.millivolts, 0);
            let now = wall + sec as i64;
            assert!(m.receive(Feed::Standard, vec![waiting], now).is_empty());
            let d = &m.devices[0];
            assert!(d.connected && !d.charging && !d.live());
            assert_eq!((d.percent, d.cached_at), (67, Some(wall)));
            assert_eq!(m.history.summary(d, now, 1).count, 1);
            assert!(m.needs_confirmation(Feed::Standard));
            assert_eq!(jobs.next(&mut m, at(sec), false, at(360)), at(180));
        }
        let recovered = read(
            180,
            &mut gate,
            Some(Device {
                charging: false,
                percent: 69,
                ..level.clone()
            }),
        )
        .unwrap();
        m.receive(Feed::Standard, vec![recovered], wall + 180);
        assert!(!m.needs_confirmation(Feed::Standard));
        let report = m.analysis(&m.devices[0].key);
        let recent = report["batteries"][0]["recent"].as_array().unwrap();
        let raw = recent.last().unwrap();
        assert_eq!(recent.len(), 2);
        assert_eq!(raw["raw"], 69);
        assert_eq!(raw["time"], wall + 180);
        assert!(!m.devices[0].charging && m.devices[0].live());
        // This single noncharging uptick must be visible to analysis, not
        // confirmed by any of the earlier scheduler placeholders.
        assert_eq!(raw["reason"], "confirmRise");
        assert_eq!(m.minimum(), Some(67));
        assert_eq!(jobs.next(&mut m, at(181), false, at(360)), at(360));
        let falling = read(
            240,
            &mut gate,
            Some(Device {
                charging: false,
                percent: 66,
                ..level
            }),
        )
        .unwrap();
        m.receive(Feed::Standard, vec![falling], wall + 240);
        assert_eq!(m.minimum(), Some(66));
        assert!(read(300, &mut gate, None).is_none());
        m.receive(Feed::Standard, vec![], wall + 300);
        assert!(read(420, &mut gate, None).is_none());
        m.receive(Feed::Standard, vec![], wall + 420);
        assert!(!m.devices[0].connected);
        assert!(!m.needs_confirmation(Feed::Standard));
        assert_eq!(m.devices[0].cached_at, Some(wall + 240));
        assert_eq!((gate.failures, gate.next), (2, at(660)));
    }

    #[test]
    fn each_radio_file_resolves_locally_and_round_trips() {
        let doc: serde_json::Value =
            serde_json::from_slice(crate::library_files::bundled()).unwrap();
        let mut count = 0;
        for row in doc["rules"].as_array().unwrap() {
            if !row["config"]["radio"].is_object() {
                continue;
            }
            let config: engine::Config = serde_json::from_value(row["config"].clone()).unwrap();
            assert!(
                config.valid() && config.compatible(&config),
                "{:?} {:?}",
                row["product"],
                row["id"]
            );
            for name in &config.reports {
                assert!(row["templates"][name].is_object());
            }
            let serialized = serde_json::to_value(&config.radio).unwrap();
            assert_eq!(serialized, row["config"]["radio"]);
            count += 1;
        }
        assert!(count >= 353);
    }
    #[test]
    fn backoff_is_bounded() {
        let Radio::Schedule {
            initial_sec,
            retry_sec,
        } = engine::BASE.configs["1532:0550"].radio.as_deref().unwrap()
        else {
            panic!()
        };
        assert_eq!(*initial_sec, 15);
        assert_eq!(*retry_sec, [120, 240, 480, 960, 1800]);
        assert!(
            !Radio::Schedule {
                initial_sec: 0,
                retry_sec: vec![]
            }
            .valid()
        );
    }
}
