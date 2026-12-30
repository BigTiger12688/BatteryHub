//! Coalesce battery and connection changes before the next paint.
//! Animation runs without locking the monitor or opening any device.
use super::*;
use crate::desktop::battery_alerts::Notice;

pub(super) type Alert = (u8, Notice);

pub(super) struct Queued {
    pulse: Pulse,
    alert: Option<Alert>,
    remaining: Option<Duration>,
}

impl Queued {
    fn priority(&self) -> u8 {
        self.alert.as_ref().map_or(u8::MAX, |a| a.0)
    }
}

impl Island {
    pub(super) fn refresh_alerts(
        &mut self,
        next: &mut Content,
        now: Instant,
        pending: Vec<(Instant, u8, Notice)>,
        m: &batteryhub::monitor::Monitor,
        locale: &str,
    ) {
        let duration = Duration::from_secs(u64::from(next.config.duration_sec));
        let changes = self
            .view
            .as_ref()
            .map(|old| next.changes_from(old))
            .unwrap_or_default();
        if self.ui.missed_slot(now, duration) {
            self.changes.clear();
        }
        let from_notice = |n: &Notice| {
            let (d, name, title) = n.island_reading(m)?;
            Some(Pulse::notice(&m.settings, locale, &d, &name, &title))
        };
        let mut pulse = None;
        if !self.ui.open {
            if self.ui.active_at(now) {
                pulse = match &self.alert {
                    Some((_, notice)) => from_notice(notice),
                    None => self.pulse.as_ref().and_then(|p| p.refreshed(next)),
                };
            }
            if pulse.is_none() {
                self.alert = None;
            }
            // Refresh queued percentages and labels, and discard warnings for
            // devices which have recovered, disconnected or been muted.
            self.changes.retain_mut(|item| {
                let current = match &item.alert {
                    Some((_, notice)) => from_notice(notice),
                    None => item.pulse.refreshed(next),
                };
                if let Some(current) = current {
                    item.pulse = current;
                    true
                } else {
                    false
                }
            });
            for (at, priority, notice) in pending {
                if at + duration <= now {
                    continue;
                }
                let Some(candidate) = from_notice(&notice) else {
                    continue;
                };
                if self.alert.is_some() && pulse.as_ref().is_some_and(|p| p.same_source(&candidate))
                {
                    continue;
                }
                // A queued warning that still applies was just refreshed.
                // Repeated reports must not reset its remaining time or order.
                if self
                    .changes
                    .iter()
                    .any(|item| item.alert.is_some() && item.pulse.same_source(&candidate))
                {
                    continue;
                }
                self.changes
                    .retain(|item| !item.pulse.same_source(&candidate));
                // Keep FIFO order among peers. State changes never displace
                // a battery warning, and every component has its own turn.
                let i = self
                    .changes
                    .partition_point(|item| item.priority() <= priority);
                self.changes.insert(
                    i,
                    Queued {
                        pulse: candidate,
                        alert: Some((priority, notice)),
                        remaining: None,
                    },
                );
            }
            for change in changes {
                if pulse.as_ref().is_none_or(|p| !p.same_source(&change))
                    && !self.changes.iter().any(|q| q.pulse.same_source(&change))
                {
                    self.changes.push_back(Queued {
                        pulse: change,
                        alert: None,
                        remaining: None,
                    });
                }
            }
            let priority = self.alert.as_ref().map_or(u8::MAX, |a| a.0);
            if self.ui.can_show()
                && self
                    .changes
                    .front()
                    .is_some_and(|q| pulse.is_none() || q.priority() < priority)
                && let Some(item) = self.changes.pop_front()
            {
                // A higher priority warning can arrive before the previous
                // device has even painted. Resume that device before peers
                // of equal urgency, without granting it a second full slot.
                if let Some(interrupted) = pulse.take()
                    && !interrupted.same_source(&item.pulse)
                    && let Some(remaining) = self.ui.remaining(now)
                {
                    let index = self.changes.partition_point(|q| q.priority() < priority);
                    self.changes.insert(
                        index,
                        Queued {
                            pulse: interrupted,
                            alert: self.alert.take(),
                            remaining: Some(remaining),
                        },
                    );
                }
                pulse = Some(item.pulse);
                self.alert = item.alert;
                self.ui
                    .show(now, now + item.remaining.unwrap_or(duration), self.animate);
            }
        }

        if pulse.is_none() && self.ui.pulsing() {
            self.ui.dismiss_pulse(now, self.animate)
        }
        if self.ui.pulsing() && self.pulse != pulse {
            self.pulse = pulse;
            self.art = None;
        }
    }
    pub(super) fn advance(&mut self, now: Instant) -> (f32, u32) {
        if !self.changes.is_empty()
            && self.view.as_ref().is_some_and(|v| {
                self.ui
                    .missed_slot(now, Duration::from_secs(u64::from(v.config.duration_sec)))
            })
        {
            self.changes.clear();
        }
        let frame = self.ui.update(now, self.animate);
        if self.ui.open {
            self.changes.clear();
        } else if !self.ui.pulsing()
            && let Some(first) = self.changes.front()
            && let Some(view) = &self.view
        {
            let duration = first
                .remaining
                .unwrap_or_else(|| Duration::from_secs(u64::from(view.config.duration_sec)));
            self.ui.show(now, now + duration, self.animate);
            if self.ui.pulsing() {
                let change = self.changes.pop_front().unwrap();
                self.pulse = Some(change.pulse);
                self.art = None;
                self.alert = change.alert;
                return self.ui.update(now, self.animate);
            }
        }
        frame
    }
}
