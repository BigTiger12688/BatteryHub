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
            let waking = prior.is_some_and(|(kind, _)| kind == Reason::Wake);
            let reason = if confirming {
                Reason::Confirm
            } else if (retrying && (waking || m.link_wakes.contains(&d.key)))
                || (eligible && (waking || (resumed && sources.is_none_or(|s| s.contains(&d.key)))))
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
