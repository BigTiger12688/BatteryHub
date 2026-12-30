//! Access to the two independent Game Bar views. Selecting a backend is
//! not an instruction to send pixels while that output is switched off.
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Placement {
    opening: Option<Instant>,
    editing: bool,
}

impl Placement {
    pub(super) fn begin(&mut self, now: Instant) {
        self.opening = Some(now + Duration::from_secs(8));
    }

    pub(super) fn cancel(&mut self) {
        *self = Self::default();
    }

    pub(super) fn requested(&self, now: Instant) -> bool {
        self.editing || self.opening.is_some_and(|until| until > now)
    }

    pub(super) fn observe(&mut self, now: Instant, positioning: bool) {
        // A reader may still report its previous pin while Win+G opens.
        // Only the requested editor can consume this request. Once it
        // closes, a disabled output must return to idle immediately.
        self.editing = positioning && self.requested(now);
        if self.editing || !self.requested(now) {
            self.opening = None;
        }
    }

    pub(super) fn waiting(&self) -> bool {
        self.opening.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_only_grants_the_requested_editor_until_it_closes() {
        let now = Instant::now();
        let mut a = Placement::default();
        let mut b = Placement::default();
        a.begin(now);
        b.observe(now, true);
        a.observe(now, false);
        assert!(!b.requested(now));
        assert!(a.waiting());
        a.observe(now + Duration::from_secs(1), true);
        assert!(!a.waiting());
        let later = now + Duration::from_secs(20);
        assert!(a.requested(later));
        a.observe(later, false);
        a.observe(later, true);
        assert!(!a.requested(later));
    }

    #[test]
    fn a_late_or_cancelled_activation_cannot_reopen_an_output() {
        let now = Instant::now();
        let mut a = Placement::default();
        a.begin(now);
        let late = now + Duration::from_secs(8);
        assert!(!a.requested(late));
        a.observe(late, true);
        assert!(!a.waiting() && !a.requested(late));
        a.begin(late);
        a.cancel();
        a.observe(late, true);
        assert!(!a.requested(late));
    }
}
