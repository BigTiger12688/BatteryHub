//! A receiver directory can serve several slots. Pause its active inventory
//! command only after the participating routes are known for this exact
//! hardware snapshot. Unknown slots must remain discoverable.
use super::*;
use crate::hid::discovery::ReadStamp;

#[derive(Clone)]
pub(in crate::hid) struct Directory {
    receiver: String,
    endpoint: String,
    stamp: ReadStamp,
}

pub(super) struct Members {
    stamp: ReadStamp,
    routes: BTreeSet<String>,
}

impl Directory {
    fn new(unit: String, endpoint: String, stamp: ReadStamp) -> Self {
        // Alternate collections on a confirmed physical receiver must not
        // bypass a pause. An unscoped product ID cannot identify a receiver.
        let receiver = if unit.contains('@') {
            unit
        } else {
            endpoint.clone()
        };
        Self {
            receiver,
            endpoint,
            stamp,
        }
    }

    pub(in crate::hid) fn remember(self, slots: impl IntoIterator<Item = u8>) {
        if self.stamp.current() {
            self.save(&mut state(), slots);
        }
    }

    fn save(self, st: &mut State, slots: impl IntoIterator<Item = u8>) {
        let routes: BTreeSet<_> = slots
            .into_iter()
            .map(|slot| format!("{}:{slot}", self.endpoint))
            .collect();
        if routes.is_empty() {
            st.directories.remove(&self.receiver);
            return;
        }
        if st.directories.len() >= LIMIT {
            st.directories.retain(|_, value| value.stamp == self.stamp);
            if st.directories.len() >= LIMIT && !st.directories.contains_key(&self.receiver) {
                return;
            }
        }
        st.directories.insert(
            self.receiver,
            Members {
                stamp: self.stamp,
                routes,
            },
        );
    }

    // Check on reservation, and once more if a pause or unplug happened
    // while Windows was opening a handle. Already-sent requests still drain.
    pub(super) fn blocked(
        &self,
        st: &mut State,
        pair: Product,
        policy: PowerPolicy,
    ) -> Option<Admission> {
        if !self.stamp.current() {
            return Some(Admission::NotDue);
        }
        self.paused(st, pair, policy)
    }

    fn paused(&self, st: &mut State, pair: Product, policy: PowerPolicy) -> Option<Admission> {
        let members = st.directories.get(&self.receiver)?;
        if members.stamp != self.stamp {
            return None;
        }
        let mut paused = BTreeSet::new();
        for route in &members.routes {
            // A new or unresolved sibling may need the directory even when
            // every child visible in the previous UI was paused.
            let key = st.routes.get(route)?;
            if policy.interaction != Interaction::Passive
                && st.prefs.get(key) != Some(&Interaction::Passive)
            {
                return None;
            }
            if due(pair, key) {
                paused.insert(key.clone());
            }
        }
        for key in paused {
            if let Some(m) = st.meter(&key) {
                m.policy = policy;
                m.observed = true;
                m.skipped = true;
                m.deferred += 1;
                m.record(Kind::Pause, None);
            }
        }
        Some(Admission::Pause)
    }
}

// Directory traffic belongs to the receiver itself, never to slot zero.
// Only an admitted directory read may open a Windows handle.
pub(in crate::hid) fn directory(info: &DeviceInfo) -> Option<(Guard, Directory)> {
    let pair = (info.vendor_id(), info.product_id());
    let policy = custom::policy_for_id(&custom::native::binding(pair)).unwrap_or_default();
    let ticket = Directory::new(
        crate::hid::discovery::unit(info),
        super::super::opaque(identity::cache_key(info).as_bytes()),
        ReadStamp::capture(),
    );
    let mut batch = Batch::new(pair, String::new(), None, policy);
    batch.directory = Some(ticket.clone());
    let guard = scope(batch);
    reserve().then_some((guard, ticket))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAIR: Product = (0x1234, 0xABCD);
    fn ticket(unit: &str, endpoint: &str, stamp: ReadStamp) -> Directory {
        Directory::new(unit.into(), endpoint.into(), stamp)
    }

    #[test]
    fn only_a_complete_paused_membership_suppresses_the_receiver() {
        // Each slot may be unresolved, active, gentle, or paused.
        for mut layout in 0..256 {
            let mut st = State::default();
            let d = ticket("1234:ABCD@one", "path", ReadStamp::capture());
            d.clone().save(&mut st, [0, 9, 12, 255]);
            let mut all_paused = true;
            for slot in [0, 9, 12, 255] {
                let state = layout % 4;
                layout /= 4;
                let key = format!("unit-{slot}");
                if state != 0 {
                    st.routes.insert(format!("path:{slot}"), key.clone());
                }
                match state {
                    2 => {
                        st.prefs.insert(key, Interaction::Gentle);
                    }
                    3 => {
                        st.prefs.insert(key, Interaction::Passive);
                    }
                    _ => {}
                }
                all_paused &= state == 3;
            }
            let paused = d.paused(&mut st, PAIR, Default::default());
            assert_eq!(paused == Some(Admission::Pause), all_paused);
            if all_paused {
                assert_eq!(st.stats.len(), 4);
                assert!(
                    st.stats
                        .values()
                        .all(|m| m.skipped && m.sends == 0 && m.failures == 0)
                );
                st.prefs.remove("unit-9");
                assert!(d.paused(&mut st, PAIR, Default::default()).is_none());
            } else {
                assert!(st.stats.is_empty());
            }
        }
    }

    #[test]
    fn a_pause_follows_only_verified_siblings_across_collections() {
        let mut st = State::default();
        let stamp = ReadStamp::capture();
        for (unit, expected) in [("1234:ABCD@one", true), ("1234:ABCD", false)] {
            let d = ticket(unit, "input1", stamp);
            d.clone().save(&mut st, [7]);
            st.routes.insert("input1:7".into(), "child".into());
            st.prefs.insert("child".into(), Interaction::Passive);
            let secondary = ticket(unit, "input2", stamp);
            assert_eq!(
                secondary
                    .paused(&mut st, PAIR, Default::default())
                    .is_some(),
                expected
            );
            let other = ticket("1234:ABCD@two", "input3", stamp);
            assert!(other.paused(&mut st, PAIR, Default::default()).is_none());
            d.clone().save(&mut st, []);
            assert!(d.paused(&mut st, PAIR, Default::default()).is_none());
        }
    }

    #[test]
    fn a_remapped_or_forgotten_slot_does_not_inherit_an_old_pause() {
        let mut st = State::default();
        let d = ticket("1234:ABCD@one", "input", ReadStamp::capture());
        d.clone().save(&mut st, [2]);
        st.routes.insert("input:2".into(), "old".into());
        st.prefs.insert("old".into(), Interaction::Passive);
        assert!(d.paused(&mut st, PAIR, Default::default()).is_some());
        st.routes.insert("input:2".into(), "new".into());
        assert!(d.paused(&mut st, PAIR, Default::default()).is_none());
        st.routes.clear();
        assert!(d.paused(&mut st, PAIR, Default::default()).is_none());
    }
}
