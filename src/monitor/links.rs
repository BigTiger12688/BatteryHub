//! Deadlines for the standard reader. A radio event can interrupt the
//! wait, but must not consume another device's confirmation or retry.
use super::{Device, Feed, Monitor};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    time::{Duration, Instant},
};

const WAKE_DELAY: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LevelWake {
    Waiting,
    Used(Instant),
}

impl Monitor {
    // Only the reader can establish an online link with a missing gauge.
    // Use its pre-cache verdict so a dated percentage doesn't hide that case.
    pub(super) fn track_level_wakes(
        &mut self,
        pending: &HashSet<String>,
        replayed: &HashSet<String>,
        before: &[Device],
    ) {
        self.level_wakes
            .retain(|key, _| replayed.contains(key) || pending.contains(key));
        for d in &self.devices {
            if !pending.contains(&d.key) {
                continue;
            }
            if d.input_id.is_none()
                || !matches!(d.kind.as_str(), "mouse" | "keyboard")
                || d.receiver_only
                || d.no_response
                || d.poll_deferred
                || d.inventory_incomplete
                || d.recheck_at.is_some()
                || !d.connected
                || d.asleep
                || d.live()
            {
                self.level_wakes.remove(&d.key);
                continue;
            }
            if !before
                .iter()
                .any(|old| old.key == d.key && super::same_route(old, d))
            {
                self.level_wakes.remove(&d.key);
            }
            self.level_wakes
                .entry(d.key.clone())
                .or_insert(LevelWake::Waiting);
        }
    }

    pub(super) fn wake_pending_levels(&mut self, active: &HashSet<String>) {
        for key in active {
            if self.level_wakes.get(key) != Some(&LevelWake::Waiting)
                || self.confirming(Feed::Standard, key)
            {
                continue;
            }
            // Consume the hint even if the next real query is also pending.
            // Repeated key presses must not turn into a polling loop.
            if !self.devices.iter().any(|d| d.key == *key && d.idle_guarded)
                && self.queue_input_wake(key.clone())
            {
                self.level_wakes
                    .insert(key.clone(), LevelWake::Used(Instant::now()));
            }
        }
    }

    // WakeScan already debounces independent session resumes. Bridge only the
    // overlap with the extra, source-specific read, which can happen without
    // any session-wide idle gap. Expiry alone never schedules a query.
    pub(super) fn recent_level_wake(&self, key: &str, now: Instant) -> bool {
        matches!(self.level_wakes.get(key), Some(LevelWake::Used(at))
            if now.saturating_duration_since(*at) < Duration::from_secs(15))
    }
}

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
            let eligible =
                visible && !d.live() && !d.receiver_only && m.observed_inputs.contains(&d.key);
            // A quiet receiver can already have a targeted wake queued when
            // the user switches it to passive monitoring. Drop the timer as
            // well as refusing the actual write.
            if !confirming
                && (m.retrying_link(&d.key) || eligible || prior.is_some())
                && (!visible || m.passive_query(d))
            {
                self.pending.remove(&d.key);
                m.link_retries.remove(&d.key);
                continue;
            }
            let waking = prior.is_some_and(|(kind, _)| kind == Reason::Wake);
            // A global wake may come from another mouse. Keep the fallback
            // for ordinary offline rows, but require this guarded input's ID.
            let resumed_here = resumed
                && !m.recent_level_wake(&d.key, now)
                && sources.map_or(!d.idle_guarded, |keys| keys.contains(&d.key));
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
                // Keep the regular clock fixed. Only merge an ordinary follow-up
                // into it when doing so costs at most one wake settling delay.
                (Reason::Wake | Reason::Retry, _)
                    if due < inventory
                        && inventory.duration_since(due) <= WAKE_DELAY
                        && !d.charging
                        && !d.low_signal
                        && d.pending_until.is_none()
                        && !m.pending_gauge(&d.key) =>
                {
                    inventory
                }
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

    fn waiting(key: &str, kind: &str, slot: u16) -> Device {
        Device {
            connected: true,
            radio_silent: false,
            charging: false,
            low_signal: false,
            percent: -1,
            grace_sec: 1800,
            ..quiet(key, kind, slot)
        }
    }

    #[test]
    fn online_input_recovers_only_its_own_missing_level_once() {
        for kind in ["keyboard", "mouse"] {
            let mut m = Monitor::default();
            let mut jobs = LinkSchedule::default();
            let t = Instant::now();
            let inventory = t + Duration::from_secs(60);
            let a = waiting("a", kind, 0);
            let b = waiting("b", kind, 1);
            let active = |_: &[Device]| HashSet::from(["a".into()]);
            m.receive_with_activity(
                Feed::Standard,
                vec![a.clone(), b.clone()],
                100,
                active,
                |_| false,
            );
            assert!(m.last.is_empty() && m.minimum().is_none());
            assert_eq!(m.inventory_rechecks(), HashSet::from(["a".into()]));
            let due = jobs.next(&mut m, t, false, inventory);
            assert_eq!(due, t + WAKE_DELAY);
            let plan = jobs.plan(&m, due, &BTreeSet::new(), false);
            assert_eq!(plan.hid.pairs, [(7, 0)].into());
            assert!(plan.hid.untouched.contains("b"));
            m.receive_with_activity(
                Feed::Standard,
                plan.complete(vec![a.clone()]),
                101,
                active,
                |_| false,
            );
            assert!(!m.needs_link_retry());
            let sources = active(&m.devices);
            assert_eq!(
                jobs.update(&mut m, due, true, Some(&sources), inventory),
                inventory
            );
            assert!(!m.apply_activity(&active(&m.devices)));
            assert_eq!(jobs.next(&mut m, due, false, inventory), inventory);
            assert!(m.last.is_empty() && m.minimum().is_none());

            // A new loss after genuine recovery may arm one new follow-up.
            let fresh = Device {
                percent: 68,
                ..a.clone()
            };
            m.accept(vec![fresh, b.clone()], 102);
            m.accept(vec![a, b], 103);
            assert!(!m.apply_activity(&HashSet::from(["a".into()])));
            assert_eq!(jobs.next(&mut m, due, false, inventory), due + WAKE_DELAY);
            let row = m.devices.iter().find(|d| d.key == "a").unwrap();
            assert_eq!(row.cached_at, Some(102));
            assert!(!row.live());
            assert_eq!(m.last["a"].time, Some(102));
        }
    }

    #[test]
    fn pending_levels_ignore_unrelated_input_and_obey_existing_policies() {
        let mut m = Monitor::default();
        let mut jobs = LinkSchedule::default();
        let t = Instant::now();
        let inventory = t + Duration::from_secs(60);
        let mut rows: Vec<_> = ["a", "b", "c", "d", "e"]
            .into_iter()
            .enumerate()
            .map(|(slot, key)| waiting(key, "keyboard", slot as u16))
            .collect();
        m.settings.edit("b").query_mode = crate::energy::Interaction::Passive;
        m.settings.edit("c").hidden = true;
        rows[3].receiver_only = true;
        rows[4].recheck_at = Some(t + Duration::from_secs(6));
        m.receive_with_activity(Feed::Standard, rows, 100, |_| HashSet::new(), |_| false);
        assert_eq!(
            jobs.update(&mut m, t, true, Some(&["other".into()].into()), inventory),
            t + Duration::from_secs(6)
        );
        let others = ["b", "c", "d", "e"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert!(!m.apply_activity(&others));
        assert!(!m.needs_link_retry());
        assert!(!m.apply_activity(&["a".into()].into()));
        assert_eq!(jobs.next(&mut m, t, false, inventory), t + WAKE_DELAY);
        let plan = jobs.plan(&m, t + WAKE_DELAY, &BTreeSet::new(), false);
        assert_eq!(plan.hid.pairs, [(7, 0)].into());
        assert!(plan.hid.untouched.contains("e"));
    }

    #[test]
    fn missing_levels_keep_the_session_fallback_without_unique_raw_input() {
        for ambiguous in [false, true] {
            let mut m = Monitor::default();
            let mut jobs = LinkSchedule::default();
            let t = Instant::now();
            let inventory = t + Duration::from_secs(60);
            let mut rows = vec![waiting("a", "keyboard", 0), waiting("guarded", "mouse", 1)];
            if ambiguous {
                rows.push(waiting("second", "keyboard", 0));
            }
            m.receive_with_activity(Feed::Standard, rows, 100, |_| HashSet::new(), |_| false);
            m.devices
                .iter_mut()
                .find(|d| d.key == "guarded")
                .unwrap()
                .idle_guarded = true;
            assert!(m.needs_wake_scan());
            assert!(!m.needs_link_retry());
            assert_eq!(m.follow_up(true).hid.pairs, [(7, 0)].into());
            assert_eq!(jobs.next(&mut m, t, false, inventory), inventory);
            // A debounced session resume with no attributable Raw Input is
            // still a recovery opportunity. It supplies no gauge or identity.
            let due = jobs.update(&mut m, t, true, None, inventory);
            assert_eq!(due, t + WAKE_DELAY);
            assert_eq!(jobs.next(&mut m, t, false, inventory), due);
            let plan = jobs.plan(&m, due, &BTreeSet::new(), false);
            assert_eq!(plan.hid.pairs, [(7, 0)].into());
            assert!(plan.hid.untouched.contains("guarded"));
            assert_eq!(plan.hid_keys.len(), if ambiguous { 2 } else { 1 });
            assert!(m.last.is_empty() && m.minimum().is_none());
        }
    }

    #[test]
    fn failed_input_recovery_allows_a_later_resume_but_never_polls_on_cooldown_expiry() {
        let mut m = Monitor::default();
        let mut jobs = LinkSchedule::default();
        let row = waiting("a", "keyboard", 0);
        let active = |_: &[Device]| HashSet::from(["a".into()]);
        m.receive_with_activity(Feed::Standard, vec![row.clone()], 100, active, |_| false);
        let LevelWake::Used(t) = m.level_wakes["a"] else {
            panic!("not queued")
        };
        let inventory = t + Duration::from_secs(60);
        let due = jobs.next(&mut m, t, false, inventory);
        assert_eq!(due, t + WAKE_DELAY);
        let plan = jobs.plan(&m, due, &BTreeSet::new(), false);
        m.receive_with_activity(
            Feed::Standard,
            plan.complete(vec![row]),
            101,
            active,
            |_| false,
        );
        assert!(m.needs_wake_scan() && !m.needs_link_retry());
        assert_eq!(
            jobs.update(&mut m, t + Duration::from_secs(14), true, None, inventory),
            inventory
        );
        let later = t + Duration::from_secs(15);
        assert!(!m.apply_activity(&active(&m.devices)));
        assert_eq!(jobs.next(&mut m, later, false, inventory), inventory);
        assert_eq!(
            jobs.update(&mut m, later, true, None, inventory),
            later + WAKE_DELAY
        );
        assert!(m.last.is_empty() && m.minimum().is_none());
    }

    #[test]
    fn adjacent_inventory_absorbs_a_wake_without_moving_a_confirmation_or_hotplug() {
        let mut m = Monitor::default();
        let mut jobs = LinkSchedule::default();
        let t = Instant::now();
        let inventory = t + Duration::from_millis(700);
        m.accept(
            vec![waiting("a", "mouse", 0), waiting("b", "keyboard", 1)],
            100,
        );
        assert!(!m.apply_activity(&["a".into()].into()));
        assert_eq!(jobs.next(&mut m, t, false, inventory), inventory);
        let event = jobs.plan(&m, t + WAKE_DELAY, &[(7, 1)].into(), false);
        assert_eq!(event.hid.pairs, [(7, 1)].into());
        assert!(event.hid.untouched.contains("a"));
        assert_eq!(m.inventory_rechecks(), ["a".to_owned()].into());
        jobs.inventory(inventory);
        m.accept(
            vec![
                Device {
                    percent: 65,
                    ..waiting("a", "mouse", 0)
                },
                waiting("b", "keyboard", 1),
            ],
            101,
        );
        assert!(!m.needs_link_retry());
        m.checking[Feed::Standard as usize].insert("b".into(), 101);
        assert_eq!(
            jobs.next(&mut m, t, false, t + Duration::from_millis(2200)),
            t + Duration::from_secs(2)
        );
    }

    #[test]
    fn an_idle_wake_respects_a_policy_changed_while_waiting() {
        for key in ["idle-input", "custom:abcd1234"] {
            for hidden in [false, true] {
                let mut m = Monitor::default();
                m.devices.push(waiting(key, "keyboard", 0));
                assert!(m.queue_input_wake(key.into()));
                if hidden {
                    m.settings.edit(key).hidden = true;
                } else {
                    m.settings.edit(key).query_mode = crate::energy::Interaction::Passive;
                }
                assert!(!m.queue_input_wake(key.into()));
                assert!(m.link_wakes.is_empty() && m.link_retries.is_empty());
                assert!(m.custom_wakes.is_empty());
            }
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
