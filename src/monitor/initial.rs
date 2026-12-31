//! Some receivers signal a live link one report before the gauge is ready.
//! A bare zero at that boundary needs a second independent observation.
use super::{BTreeMap, DEFAULT_LEVELS, Device};

// None is the device gauge, Some(name) is a component. Keep the source
// timestamp when available so a cached packet cannot confirm itself.
pub(super) type Pending = BTreeMap<Option<String>, i64>;

// A newly asserted low flag can confirm an initial zero in the same
// second. An older low warning cannot validate a new connection.
pub(super) fn confirms_low(d: &Device, waiting: Option<&Pending>) -> bool {
    let (Some(waiting), Some(r)) = (waiting, &d.reception) else {
        return false;
    };
    r.samples
        .iter()
        .any(|s| confirmed(s, d.low_signal, &d.batteries, waiting))
}
fn confirmed(
    s: &crate::windows_devices::Sample,
    low: bool,
    parts: &[crate::Component],
    waiting: &Pending,
) -> bool {
    if s.raw != 0 {
        return false;
    }
    if s.name.is_empty() {
        return low && waiting.get(&None) == Some(&s.at);
    }
    parts
        .iter()
        .any(|c| c.name == s.name && c.reporting() && c.low_signal)
        && waiting.get(&Some(s.name.clone())) == Some(&s.at)
}

pub(super) fn screen(d: &mut Device, old: Option<&Device>, previous: Pending, now: i64) -> Pending {
    let mut waiting = Pending::new();
    if (!d.live() && !d.current_battery_report())
        || d.replayed
        || d.voltage_only
        || d.key == crate::windows_devices::host::KEY
    {
        return waiting;
    }
    // A previously withheld zero becomes a first real sample on independent
    // confirmation. Only clear the repeated bit for that particular gauge.
    if !previous.is_empty()
        && let Some(r) = &mut d.reception
    {
        for s in &mut r.samples {
            if s.repeated && confirmed(s, d.low_signal, &d.batteries, &previous) {
                s.repeated = false;
            }
        }
    }
    // An ordinal low bucket, a voltage estimate or the former aggregate
    // of several cells cannot corroborate a new exact zero.
    let live = old.filter(|o| (o.live() || o.current_battery_report()) && !o.voltage_only);
    let mut hold = |name: Option<&str>, prior: Option<i32>| {
        // Do not let a coarse report, fallback provider or unrelated
        // time base validate the first zero from another gauge.
        let find = |s: &&crate::windows_devices::Sample| s.name == name.unwrap_or_default();
        let sample = d
            .reception
            .as_ref()
            .and_then(|r| r.samples.iter().find(find));
        let before = old
            .and_then(|o| o.reception.as_ref())
            .and_then(|r| r.samples.iter().find(find));
        let same = match (sample, before) {
            (None, None) => true,
            (Some(a), Some(b)) => a.source == b.source && a.step == b.step,
            _ => false,
        };
        // A previously low, continuously reporting gauge can really reach 0.
        if same && prior.is_some_and(|p| (0..=DEFAULT_LEVELS[0]).contains(&p)) {
            return false;
        }
        let stamp = sample.map_or(now, |s| s.at);
        let key = name.map(str::to_owned);
        if let Some(first) = previous.get(&key).filter(|_| same) {
            if stamp > *first && !sample.is_some_and(|s| s.repeated) {
                return false;
            }
            // An unstamped report uses the local clock. After a rollback
            // require one more observation in the new time base. Never
            // rebase on a late packet that carries its own sample time.
            waiting.insert(
                key,
                if sample.is_none() {
                    stamp.min(*first)
                } else {
                    *first
                },
            );
        } else {
            waiting.insert(key, stamp);
        }
        true
    };
    if d.batteries.is_empty() {
        if d.percent == 0
            && !d.low_signal
            && d.level.is_empty()
            && (old.is_some()
                || d.usb_id.is_some()
                || d.input_id.is_some()
                || d.library_id.is_some()
                || super::Feed::of(&d.key) != super::Feed::Standard
                || d.reception.is_some())
            && hold(
                None,
                live.filter(|o| o.batteries.is_empty() && o.level.is_empty())
                    .map(|o| o.percent),
            )
        {
            d.percent = -1;
            d.charging = false;
            d.full = false;
            d.inferred_full = false;
            d.full_signal = false;
            d.millivolts = 0;
            d.detail.clear();
        }
    } else {
        for cell in &mut d.batteries {
            if !cell.reporting() || cell.percent != 0 || !cell.level.is_empty() || cell.low_signal {
                continue;
            }
            let prior = live.and_then(|o| {
                o.batteries
                    .iter()
                    .find(|b| b.name == cell.name && b.reporting() && b.level.is_empty())
                    .map(|b| b.percent)
            });
            if hold(Some(&cell.name), prior) {
                cell.percent = -1;
                cell.status = "unknown".into();
                cell.charging = false;
                cell.full = false;
                cell.inferred_full = false;
                cell.full_signal = false;
                cell.millivolts = 0;
            }
        }
        if !waiting.is_empty() {
            d.detail.clear();
            d.summarize_batteries();
        }
    }
    waiting
}

#[cfg(test)]
mod tests {
    use crate::{
        Component, Device,
        monitor::{Feed, Monitor},
    };
    const T: i64 = 1_798_203_321;
    fn row(key: &str, percent: i32) -> Device {
        Device {
            key: key.into(),
            percent,
            usb_id: Some((1, 2)),
            batteries: vec![Component {
                name: "A".into(),
                percent,
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn case_report(key: &str, percent: i32, grace: u32) -> Device {
        let mut d = row(key, -1);
        d.battery_summary = crate::BatterySummary::Buds;
        d.batteries[0].name = "Case".to_owned();
        d.batteries[0].percent = percent;
        d.grace_sec = grace;
        d
    }

    #[test]
    fn part_only_sample_survives_aggregate_grace_without_reusing_a_bud() {
        for key in ["custom:pair", "receiver"] {
            let mut m = Monitor::default();
            let feed = Feed::of(key);
            let mut first = row(key, 64);
            first.grace_sec = 60;
            first.battery_summary = crate::BatterySummary::Buds;
            m.receive(feed, vec![first], T);
            let notices = m.receive(feed, vec![case_report(key, 9, 60)], T + 5);
            let d = &m.devices[0];
            assert!(d.current_battery_report() && !d.live());
            assert_eq!((d.percent, d.cached_at), (-1, None));
            assert!(d.batteries[0].reporting() && m.low_reading(d));
            assert_eq!(notices.len(), 1);
            assert_eq!(notices[0].0.percent, 9);
            assert_eq!(m.minimum(), None);
            assert_eq!(m.history.last_sample(key).unwrap().percent, 64);
            let item = &m.status()["devices"][0];
            assert_eq!(item["batteries"][0]["percent"], 9);
            assert_eq!(item["low"], true);
            assert_eq!(item["live"], false);
            for offset in [20, 80] {
                let notices = m.receive(feed, vec![Device::deferred(key.into())], T + offset);
                assert!(notices.is_empty());
                let d = &m.devices[0];
                assert_eq!((d.presentation().percent, d.cached_at), (-1, None));
                assert!(!d.live() && !d.current_battery_report());
                assert_eq!(m.history.last_sample(key).unwrap().time, T);
            }
        }
    }

    #[test]
    fn part_only_zero_requires_evidence_on_first_connection() {
        for (key, low) in [("custom:a", false), ("receiver", true)] {
            let feed = Feed::of(key);
            let mut m = Monitor::default();
            let mut empty = case_report(key, 0, 60);
            empty.batteries[0].low_signal = low;
            let notices = m.receive(feed, vec![empty.clone()], T);
            assert_eq!(!notices.is_empty(), low);
            assert_eq!(m.low_reading(&m.devices[0]), low);
            assert_eq!(m.devices[0].batteries[0].reporting(), low);
            let repeat = m.receive(feed, vec![empty.clone()], T);
            assert!(repeat.is_empty());
            assert_eq!(m.low_reading(&m.devices[0]), low);
            let confirmed = m.receive(feed, vec![empty], T + 1);
            assert_eq!(confirmed.len(), usize::from(!low));
            assert!(m.low_reading(&m.devices[0]));
            assert_eq!(m.minimum(), None);
        }
    }

    #[test]
    fn part_only_sample_is_not_a_new_low_when_deferred() {
        let mut m = Monitor::default();
        let key = "custom:pair";
        let d = case_report(key, 9, 60);
        m.receive(Feed::Custom, vec![d.clone()], T);
        assert!(m.low_reading(&m.devices[0]));
        let skipped = Device {
            replayed: true,
            poll_deferred: true,
            ..d.clone()
        };
        m.receive(Feed::Custom, vec![skipped], T + 1);
        assert!(!m.low_reading(&m.devices[0]));
        assert!(m.devices[0].poll_deferred && !m.devices[0].current_battery_report());
        let again = m.receive(Feed::Custom, vec![d], T + 2);
        assert!(m.low_reading(&m.devices[0]));
        assert!(again.is_empty());
    }

    #[test]
    fn part_only_sample_beats_link_placeholders_in_either_order() {
        let key = "custom:pair";
        let part = case_report(key, 8, 60);
        let mut link = row(key, -1);
        link.batteries.clear();
        for rows in [vec![link.clone(), part.clone()], vec![part, link]] {
            let mut m = Monitor::default();
            let notices = m.receive(Feed::Custom, rows, T);
            assert_eq!(notices.len(), 1);
            assert!(m.low_reading(&m.devices[0]));
            assert!(!m.devices[0].live());
        }
    }

    #[test]
    fn part_only_sample_cannot_resurrect_a_forgotten_device() {
        use crate::windows_devices::{Reception, Sample};
        let key = "receiver";
        let mut m = Monitor::default();
        m.retired_at.insert(key.into(), T);
        for offset in [-1, 0, 1] {
            let mut d = case_report(key, 6, 0);
            d.reception = Some(Reception {
                state: "received".into(),
                bridge: None,
                samples: vec![Sample {
                    name: "Case".into(),
                    raw: 6,
                    charging: false,
                    repeated: false,
                    source: "example".into(),
                    at: T + offset,
                    step: Some(1),
                    status_at: None,
                    status_source: None,
                }],
            });
            let notices = m.receive(Feed::Standard, vec![d], T + 10);
            assert_eq!(m.devices.len(), usize::from(offset > 0));
            assert_eq!(notices.len(), usize::from(offset > 0));
        }
    }

    #[test]
    fn reconnect_zero_never_reaches_alert_history_study_or_tray() {
        for key in ["lark:a2:sample", "custom:sample", "receiver"] {
            let feed = Feed::of(key);
            let mut m = Monitor::default();
            m.receive(feed, vec![row(key, 66)], T);
            for delta in [3, 6] {
                let mut off = row(key, -1);
                off.connected = false;
                m.receive(feed, vec![off], T + delta);
            }
            assert!(!m.devices[0].connected);
            assert!(m.receive(feed, vec![row(key, 0)], T + 24).is_empty());
            let d = &m.devices[0];
            assert!(d.connected && !d.live());
            assert_eq!((d.percent, d.cached_at), (66, Some(T)));
            assert_eq!(m.minimum(), None);
            assert_eq!(m.status()["devices"][0]["low"], false);
            assert_eq!(m.history.last_sample(key).unwrap().percent, 66);
            assert!(m.receive(feed, vec![row(key, 66)], T + 27).is_empty());
            assert_eq!(m.minimum(), Some(66));
            assert!(!m.analysis(key).to_string().contains("\"raw\":0,"));
            assert!(m.initial_zeros.is_empty());
        }
    }

    #[test]
    fn one_unready_cell_does_not_mask_a_sibling_or_confirm_from_replay() {
        let mut m = Monitor::default();
        let mut d = row("custom:pair", 0);
        d.batteries.push(Component {
            name: "B".into(),
            percent: 72,
            ..Default::default()
        });
        let poll = |m: &mut Monitor, delta| m.receive(Feed::Custom, vec![d.clone()], T + delta);
        assert!(poll(&mut m, 0).is_empty());
        assert_eq!(m.minimum(), Some(72));
        assert!(!m.devices[0].batteries[0].reporting());
        let mut replay = d.clone();
        replay.replayed = true;
        assert!(m.receive(Feed::Custom, vec![replay], T + 1).is_empty());
        assert_eq!(m.minimum(), Some(72));
        assert_eq!(poll(&mut m, 3).len(), 1);
        assert_eq!(m.minimum(), Some(0));
        assert!(poll(&mut m, 6).is_empty());
    }

    #[test]
    fn single_gauge_requires_distinct_observations_but_accepts_hardware_low() {
        let mut m = Monitor::default();
        let zero = |at| {
            Device {
            key:"bt:sample".into(), percent:0,
            reception:Some(serde_json::from_value(serde_json::json!({"state":"listening","samples":[{"name":"","source":"GATT","raw":0,"at":at}]})).unwrap()),
            ..Default::default()
        }
        };
        assert!(m.accept(vec![zero(T)], T).is_empty());
        assert!(m.accept(vec![zero(T)], T + 4).is_empty());
        assert_eq!(m.minimum(), None);
        assert_eq!(m.accept(vec![zero(T + 5)], T + 5).len(), 1);
        assert_eq!(m.minimum(), Some(0));
        let mut m = Monitor::default();
        let mut low = zero(T);
        low.low_signal = true;
        assert_eq!(m.accept(vec![low], T).len(), 1);
        assert_eq!(m.minimum(), Some(0));
        let mut m = Monitor::default();
        m.accept(vec![row("low", 2)], T);
        m.accept(vec![row("low", 0)], T + 3);
        assert_eq!(m.minimum(), Some(0));
    }
}
