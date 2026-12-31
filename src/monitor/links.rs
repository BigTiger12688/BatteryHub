//! Deadlines for the standard reader. A radio event can interrupt the
//! wait, but must not consume another device's confirmation or retry.
use super::{Device, Feed, Monitor};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    time::{Duration, Instant},
};

const WAKE_DELAY: Duration = Duration::from_millis(400);

#[derive(PartialEq, Eq, Clone, Copy)]
enum Reason {
    Confirm,
    Retry,
    Wake,
}

#[derive(Default)]
pub struct LinkSchedule {
    pending: BTreeMap<String, (Reason, Instant)>,
}

impl LinkSchedule {
    /// Consume input transitions once, retaining deadlines across passive
    /// patches, unrelated hub events and changes to the regular interval.
    pub fn next(
        &mut self,
        monitor: &mut Monitor,
        now: Instant,
        resumed: bool,
        inventory: Instant,
    ) -> Instant {
        if !resumed
            && self.pending.is_empty()
            && monitor.link_wakes.is_empty()
            && monitor.link_retries.is_empty()
            && !monitor.needs_confirmation(Feed::Standard)
        {
            return inventory;
        }
        let sources = if resumed {
            crate::activity::wake_sources(&monitor.devices)
        } else {
            None
        };
        self.update(monitor, now, resumed, sources.as_ref(), inventory)
    }

    fn update(
        &mut self,
        m: &mut Monitor,
        now: Instant,
        resumed: bool,
        sources: Option<&HashSet<String>>,
        inventory: Instant,
    ) -> Instant {
        let mut earliest = inventory;
        let retry = Duration::from_secs(m.settings.interval.clamp(1, 15));
        let mut retained = 0;
        for d in &m.devices {
            if Feed::of(&d.key) != Feed::Standard {
                continue;
            }
            let prior = self.pending.get(&d.key).copied();
            let confirming = m.confirming(Feed::Standard, &d.key);
            if prior.is_none() && !confirming && !resumed && !m.retrying_link(&d.key) {
                continue;
            }
            let visible = m.settings.visible(d);
            let retrying = visible && m.retrying_link(&d.key);
            let eligible = visible && !d.live() && m.observed_inputs.contains(&d.key);
            // A quiet receiver can already have a targeted wake queued when
            // the user switches it to passive monitoring. Drop the timer as
            // well as refusing the actual write.
            if !confirming && (retrying || eligible || prior.is_some()) && m.passive_query(d) {
                self.pending.remove(&d.key);
                m.link_retries.remove(&d.key);
                continue;
            }
            let waking = prior.is_some_and(|(kind, _)| kind == Reason::Wake);
            // A global wake may come from another mouse. Keep the fallback
            // for ordinary offline rows, but require this guarded input's ID.
            let resumed_here =
                resumed && sources.map_or(!d.idle_guarded, |keys| keys.contains(&d.key));
            let reason = if confirming {
                Reason::Confirm
            } else if (retrying && (waking || m.link_wakes.contains(&d.key)))
                || (eligible && (waking || resumed_here))
            {
                Reason::Wake
            } else if retrying {
                Reason::Retry
            } else {
                self.pending.remove(&d.key);
                continue;
            };
            let delay = match reason {
                Reason::Confirm => Duration::from_secs(2),
                Reason::Retry => retry,
                Reason::Wake => WAKE_DELAY,
            };
            let due = match prior {
                Some((old, at)) if old == reason || reason == Reason::Wake => at.min(now + delay),
                _ => now + delay,
            };
            // A timed reader could not yet repeat a missing observation.
            // Leave inventory and physical changes free to run meanwhile.
            let due = match (reason, d.recheck_at) {
                (Reason::Confirm, Some(at)) => due.max(at),
                _ => due,
            };
            if prior != Some((reason, due)) {
                self.pending.insert(d.key.clone(), (reason, due));
            }
            earliest = earliest.min(due);
            retained += 1;
        }
        if retained != self.pending.len() {
            let seen = super::Positions::new(&m.devices);
            self.pending
                .retain(|key, _| seen.find(&m.devices, key).is_some());
        }
        m.link_wakes.clear();
        earliest
    }

    /// A real link change or physical arrival is immediate. An unrelated
    /// device waiting for a timer remains untouched, including its clock.
    pub fn plan(
        &mut self,
        m: &Monitor,
        now: Instant,
        changes: &BTreeSet<(u16, u16)>,
        discover_windows: bool,
    ) -> crate::FollowUp {
        let plan = m.follow_up_matching(changes, discover_windows, |d: &Device| {
            self.pending.get(&d.key).is_some_and(|(_, at)| now >= *at)
        });
        self.pending.retain(|key, (reason, at)| {
            plan.hid.untouched.contains(key) || (*reason == Reason::Confirm && *at > now)
        });
        plan
    }

    /// A full inventory covers every route. A deferred query will rearm a
    /// normal retry on the next pass instead of spinning on an expired timer.
    pub fn inventory(&mut self, now: Instant) {
        self.pending
            .retain(|_, (reason, at)| *reason == Reason::Confirm && *at > now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet(key: &str, kind: &str, slot: u16) -> Device {
        Device {
            key: key.into(),
            kind: kind.into(),
            usb_id: Some((7, slot)),
            input_id: Some((7, slot)),
            connected: false,
            radio_silent: true,
            percent: 0,
            low_signal: true,
            charging: true,
            ..Default::default()
        }
    }

    #[test]
    fn switching_to_passive_cancels_an_already_queued_wake() {
        let mut m = Monitor::default();
        let mut jobs = LinkSchedule::default();
        let t = Instant::now();
        let regular = t + Duration::from_secs(60);
        let key = "wake-before-pause";
        m.devices.push(quiet(key, "keyboard", 1));
        m.link_retries.insert(key.into());
        m.link_wakes.insert(key.into());
        assert_eq!(jobs.next(&mut m, t, false, regular), t + WAKE_DELAY);
        m.settings.edit(key).query_mode = crate::energy::Interaction::Passive;
        assert_eq!(jobs.next(&mut m, t, false, regular), regular);
        assert!(!m.retrying_link(key));
        assert!(jobs.pending.is_empty());
    }

    #[test]
    fn first_quiet_reply_is_not_removal_or_a_battery_sample() {
        for kind in ["mouse", "keyboard", "controller", "headset"] {
            let mut m = Monitor::default();
            let mut jobs = LinkSchedule::default();
            let t = Instant::now();
            let regular = t + Duration::from_secs(60);
            assert!(
                m.receive_with_activity(
                    Feed::Standard,
                    vec![quiet("a", kind, 0)],
                    100,
                    |_| HashSet::new(),
                    |_| false
                )
                .is_empty()
            );
            let d = &m.devices[0];
            assert!(!d.live() && !d.connected && !d.low_signal && !d.charging);
            assert_eq!((d.percent, m.minimum()), (-1, None));
            let public = &m.status()["devices"][0];
            assert_eq!(public["readingState"], "unknown");
            assert_eq!(public["readingReason"], "radioSilent");
            assert!(public["lastReadingAt"].is_null());
            assert_eq!(jobs.next(&mut m, t, false, regular), regular);
            let mut removed = vec![];
            m.include_detached(&mut removed, |_| crate::hid::Absence::Removed);
            assert_eq!(removed.len(), 1);
            m.accept(removed, 102);
            assert_eq!(m.status()["devices"][0]["readingReason"], "disconnected");
        }
    }

    #[test]
    fn first_matching_input_during_discovery_only_accelerates_its_own_route_once() {
        for kind in ["mouse", "keyboard"] {
            let mut m = Monitor::default();
            m.settings.interval = 60;
            let mut jobs = LinkSchedule::default();
            let t = Instant::now();
            let regular = t + Duration::from_secs(60);
            let a = quiet("a", kind, 0);
            let b = quiet("b", kind, 1);
            let active = |_: &[Device]| HashSet::from(["a".into()]);
            assert!(
                m.receive_with_activity(
                    Feed::Standard,
                    vec![a.clone(), b.clone()],
                    100,
                    active,
                    |_| false
                )
                .is_empty()
            );
            assert_eq!(m.minimum(), None);
            assert!(m.last.is_empty());
            assert_eq!(jobs.next(&mut m, t, false, regular), t + WAKE_DELAY);
            let due = jobs.plan(&m, t + WAKE_DELAY, &BTreeSet::new(), false);
            assert_eq!(due.hid.pairs, [(7, 0)].into());
            assert!(due.hid.untouched.contains("b"));
            m.receive_with_activity(
                Feed::Standard,
                vec![a.clone(), b.clone()],
                101,
                active,
                |_| false,
            );
            assert!(
                jobs.next(&mut m, t + WAKE_DELAY, false, regular) >= t + Duration::from_secs(2)
            );
            assert!(m.last.is_empty());
            let good = Device {
                connected: true,
                radio_silent: false,
                low_signal: false,
                charging: false,
                percent: 58,
                ..a
            };
            m.receive_with_activity(Feed::Standard, vec![good, b], 103, active, |_| false);
            assert_eq!(m.minimum(), Some(58));
            assert_eq!(
                jobs.next(&mut m, t + Duration::from_secs(3), false, regular),
                regular
            );
        }
    }

    fn setup() -> (Monitor, LinkSchedule, Instant) {
        let mut m = Monitor::default();
        m.settings.interval = 60;
        for (slot, key) in ["a", "b", "c"].into_iter().enumerate() {
            m.devices.push(Device {
                key: key.into(),
                kind: "keyboard".into(),
                connected: false,
                usb_id: Some((7, slot as u16)),
                ..Default::default()
            });
            m.observed_inputs.insert(key.into());
        }
        (m, LinkSchedule::default(), Instant::now())
    }

    #[test]
    fn recovering_link_gets_a_targeted_follow_up_without_inventing_battery_data() {
        let (mut m, mut jobs, start) = setup();
        let at = |s| start + Duration::from_secs(s);
        let mut row = Device {
            key: "a".into(),
            name: "Wireless".into(),
            kind: "keyboard".into(),
            connected: true,
            usb_id: Some((7, 0)),
            recheck_at: Some(at(6)),
            ..Device::default()
        };
        assert!(m.accept(vec![row.clone()], 100).is_empty());
        assert!(m.confirming(Feed::Standard, "a"));
        assert_eq!(jobs.next(&mut m, start, false, at(60)), at(6));
        assert!(m.accept(vec![row.clone()], 102).is_empty());
        assert_eq!(jobs.next(&mut m, at(2), false, at(60)), at(6));
        assert!(!m.last.contains_key("a"));
        let due = jobs.plan(&m, at(6), &BTreeSet::new(), false);
        assert_eq!(due.hid.pairs, [(7, 0)].into());
        row.recheck_at = None;
        row.percent = 74;
        m.accept(vec![row], 106);
        assert!(!m.confirming(Feed::Standard, "a"));
        assert_eq!(m.last["a"].percent, 74);
        assert_eq!(jobs.next(&mut m, at(7), false, at(60)), at(60));
    }

    #[test]
    fn recheck_deadline_is_local_to_a_confirmation_and_never_hides_hardware_events() {
        let (mut m, mut jobs, start) = setup();
        let at = |s| start + Duration::from_secs(s);
        let a = (7, 0);
        let b = (7, 1);
        for key in ["a", "b"] {
            m.checking[Feed::Standard as usize].insert(key.into(), 100);
        }
        let exposed = m.devices[0].external_reading();
        m.devices[0].recheck_at = Some(at(120));
        assert_eq!(m.devices[0].external_reading(), exposed);
        assert_eq!(jobs.next(&mut m, start, false, at(60)), at(2));
        let first = jobs.plan(&m, at(2), &BTreeSet::new(), false);
        assert_eq!(first.hid.pairs, [b].into());
        m.checking[Feed::Standard as usize].remove("b");
        for sec in 3..60 {
            assert_eq!(jobs.next(&mut m, at(sec), false, at(60)), at(60));
        }
        jobs.inventory(at(60));
        assert_eq!(jobs.next(&mut m, at(61), false, at(150)), at(120));
        let explicit = jobs.plan(&m, at(62), &[a].into(), false);
        assert_eq!(explicit.hid.pairs, [a].into());
        assert_eq!(jobs.next(&mut m, at(63), false, at(150)), at(120));
        assert_eq!(
            jobs.plan(&m, at(120), &BTreeSet::new(), false).hid.pairs,
            [a].into()
        );
    }

    #[test]
    fn event_storm_cannot_accelerate_or_starve_other_links() {
        let (mut m, mut jobs, start) = setup();
        let at = |ms| start + Duration::from_millis(ms);
        m.checking[Feed::Standard as usize].insert("a".into(), 100);
        m.link_retries.insert("b".into());
        let next =
            |jobs: &mut LinkSchedule, m: &mut Monitor, ms| jobs.next(m, at(ms), false, at(120_000));
        assert_eq!(next(&mut jobs, &mut m, 0), at(2000));
        for ms in (1..2000).step_by(50) {
            let plan = jobs.plan(&m, at(ms), &[(7, 2)].into(), true);
            assert_eq!(plan.hid.pairs, [(7, 2)].into());
            assert_eq!(next(&mut jobs, &mut m, ms), at(2000));
        }
        let plan = jobs.plan(&m, at(2000), &[(7, 2)].into(), false);
        assert_eq!(plan.hid.pairs, [(7, 0), (7, 2)].into());
        m.checking[Feed::Standard as usize].clear();
        assert_eq!(next(&mut jobs, &mut m, 2300), at(15_000));
        for ms in (2400..15_000).step_by(200) {
            let plan = jobs.plan(&m, at(ms), &[(7, 0)].into(), false);
            assert!(plan.hid.untouched.contains("b"));
            assert_eq!(next(&mut jobs, &mut m, ms), at(15_000));
        }
        assert_eq!(
            jobs.plan(&m, at(15_000), &BTreeSet::new(), false).hid.pairs,
            [(7, 1)].into()
        );
        assert_eq!(next(&mut jobs, &mut m, 15_100), at(30_100));
    }

    #[test]
    fn known_input_and_unidentified_resume_use_different_scopes() {
        let (mut m, mut jobs, now) = setup();
        let inventory = now + Duration::from_secs(90);
        let sources = HashSet::from(["a".into()]);
        m.settings.edit("c").hidden = true;
        m.apply_activity(&sources);
        let first = jobs.update(&mut m, now, true, Some(&sources), inventory);
        assert_eq!(first, now + WAKE_DELAY);
        assert!(m.link_wakes.is_empty());
        assert!(
            jobs.plan(&m, now, &BTreeSet::new(), true)
                .hid
                .pairs
                .is_empty()
        );
        assert_eq!(
            jobs.plan(&m, first, &BTreeSet::new(), false).hid.pairs,
            [(7, 0)].into()
        );
        m.link_retries.clear();
        let fallback = jobs.update(&mut m, first, true, None, inventory);
        assert_eq!(fallback, first + WAKE_DELAY);
        assert_eq!(
            jobs.plan(&m, fallback, &BTreeSet::new(), false).hid.pairs,
            [(7, 0), (7, 1)].into()
        );
    }

    #[test]
    fn idle_guarded_links_ignore_ambiguous_wakes_but_accept_their_own_input() {
        for asleep in [false, true] {
            let (mut m, mut jobs, now) = setup();
            m.devices.truncate(2);
            for d in &mut m.devices {
                d.connected = true;
                d.asleep = asleep;
                d.idle_guarded = true;
                d.poll_deferred = !asleep;
                d.cached_at = Some(100);
                d.percent = 64;
            }
            let inventory = now + Duration::from_secs(90);
            assert!(m.needs_wake_scan());
            assert!(m.follow_up(true).hid.pairs.is_empty());
            assert_eq!(jobs.update(&mut m, now, true, None, inventory), inventory);
            assert!(jobs.pending.is_empty());
            let keys = HashSet::from(["a".into()]);
            let due = jobs.update(&mut m, now, true, Some(&keys), inventory);
            assert_eq!(due, now + WAKE_DELAY);
            let plan = jobs.plan(&m, due, &BTreeSet::new(), false);
            assert_eq!(plan.hid.pairs, [(7, 0)].into());
            assert!(plan.hid.untouched.contains("b"));
            assert_eq!(m.minimum(), None);
        }
    }

    #[test]
    fn recovery_removal_and_a_deferred_full_scan_do_not_leave_expired_jobs() {
        let (mut m, mut jobs, now) = setup();
        m.settings.interval = 5;
        m.link_retries.extend(["a".into(), "b".into()]);
        let full = now + Duration::from_secs(5);
        assert_eq!(jobs.next(&mut m, now, false, full), full);
        assert_eq!(
            jobs.next(&mut m, now, false, full + Duration::from_secs(55)),
            full
        );
        jobs.inventory(full);
        let later = full + Duration::from_secs(60);
        assert_eq!(
            jobs.next(&mut m, full, false, later),
            full + Duration::from_secs(5)
        );
        m.link_retries.remove("b");
        m.devices.remove(0);
        assert_eq!(jobs.next(&mut m, full, false, later), later);
        assert!(jobs.pending.is_empty());
        m.checking[Feed::Standard as usize].insert("c".into(), 123);
        assert_eq!(jobs.next(&mut m, full, false, full), full);
        jobs.inventory(full);
        assert_eq!(
            jobs.next(&mut m, full, false, later),
            full + Duration::from_secs(2)
        );
    }
}
