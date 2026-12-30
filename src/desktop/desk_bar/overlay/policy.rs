//! Input and visibility policy for the game overlay.
use batteryhub::{alerts::Severity, monitor::GameOverlay};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Preview,
    TestEdge(Severity),
    Place,
    Cancel,
    Retry,
}

#[derive(Clone, Copy)]
enum Release {
    Pending(Instant),
    Tapped,
    Held,
}

#[derive(Clone, Copy)]
struct Peek {
    end: Instant,
    release: Release,
}

#[derive(Default)]
pub(super) struct Policy {
    manual: Option<(bool, Instant)>,
    // Both deadlines belong to the originating key press.
    peek: Option<Peek>,
    sample_edge: Option<Severity>,
    pub suppressed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Content {
    Hide,
    All,
    Edge,
}

impl Policy {
    pub fn switch_output(&mut self, old: &GameOverlay, next: &GameOverlay) {
        let changed = old.backend != next.backend;
        if changed {
            self.reset_key();
        }
        // A queued desktop preview or drag must never replace a pinned HUD.
        // A strip sample is valid on either output but stays on its original one.
        if changed
            || old.edge_backend != next.edge_backend
            || (next.backend == "gamebar" && self.sample_edge.is_none())
        {
            self.end_trial();
        }
    }

    pub fn reset_key(&mut self) {
        self.suppressed = false;
        self.peek = None;
    }

    pub fn key(&mut self, c: &GameOverlay, now: Instant) {
        // A queued hotkey may precede the next WM_TIMER / desktop tick.
        self.expire(now);
        if self.testing() {
            let strip = self.testing_strip();
            self.end_trial();
            // During interactive placement the HUD key cancels placement.
            // A strip trial has no claim on the HUD toggle.
            if !strip {
                return;
            }
        }
        if c.mode == "always" {
            self.suppressed = !self.suppressed;
        } else if self.peek.take().is_none() {
            self.peek = Some(Peek {
                release: Release::Pending(now + Duration::from_millis(350)),
                end: now + Duration::from_secs(c.seconds.into()),
            });
        }
    }

    fn end_trial(&mut self) {
        self.manual = None;
        self.sample_edge = None;
    }

    pub fn request(&mut self, action: Action, now: Instant) {
        match action {
            Action::Preview | Action::Place | Action::TestEdge(_) => {
                self.sample_edge = if let Action::TestEdge(level) = action {
                    Some(level)
                } else {
                    None
                };
                let editing = action == Action::Place;
                self.manual = Some((
                    editing,
                    now + Duration::from_secs(if editing { 30 } else { 8 }),
                ));
                self.peek = None;
            }
            Action::Cancel => self.end_trial(),
            Action::Retry => {}
        }
    }

    pub fn expire(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if self.manual.is_some_and(|(_, end)| end <= now) {
            self.end_trial();
            changed = true;
        }
        if self.peek.is_some_and(|peek| peek.end <= now) {
            self.peek = None;
            changed = true;
        }
        changed
    }

    pub fn deadline_ms(&self, now: Instant) -> u32 {
        self.manual
            .map(|(_, end)| end)
            .or(self.peek.map(|peek| peek.end))
            .map_or(u32::MAX, |end| {
                end.saturating_duration_since(now).as_millis().max(1) as u32
            })
    }

    // A tap expires by deadline. Once released, an unrelated key state
    // must not turn that completed tap into a new hold.
    pub fn poll_release(&mut self, now: Instant, down: impl FnOnce() -> bool) -> bool {
        let Some(peek) = self.peek.as_mut() else {
            return false;
        };
        if now >= peek.end {
            return false;
        }
        match peek.release {
            Release::Pending(check) if now >= check => {
                peek.release = if down() {
                    Release::Held
                } else {
                    Release::Tapped
                };
            }
            Release::Held if !down() => {
                self.peek = None;
                return true;
            }
            _ => {}
        }
        false
    }

    // Don't keep the desktop thread ticking every 40 ms for a completed
    // tap. Only an actual hold or interactive placement needs that cadence.
    pub fn input_wake_ms(&self, now: Instant) -> u32 {
        if self.editing() {
            return 40;
        }
        match self.peek.as_ref().map(|p| p.release) {
            Some(Release::Pending(check)) => {
                check.saturating_duration_since(now).as_millis().max(1) as u32
            }
            Some(Release::Held) => 40,
            _ => u32::MAX,
        }
    }

    pub fn editing(&self) -> bool {
        self.manual.is_some_and(|(edit, _)| edit)
    }
    pub fn testing(&self) -> bool {
        self.manual.is_some()
    }
    // If the last selected reading disappears while previewing or positioning
    // the HUD, restore real warnings in this tick. There may be no timer or
    // device event left to wake the thread after the empty HUD is hidden.
    pub fn cancel_empty_preview(&mut self, empty: bool) {
        if empty && self.sample_edge.is_none() {
            self.end_trial();
        }
    }

    /// Manual previews temporarily own both surfaces. During normal play,
    /// warning selection is independent of the HUD's shortcut or device list.
    pub fn signal(
        &self,
        c: &GameOverlay,
        active: bool,
        real: impl FnOnce() -> Severity,
    ) -> Severity {
        if self.testing() {
            self.sample_edge.unwrap_or_default()
        } else if active && c.edge {
            real()
        } else {
            Severity::Normal
        }
    }

    pub fn testing_strip(&self) -> bool {
        self.testing() && self.sample_edge.is_some()
    }

    // Only a pinned Game Bar view can consume this outside a game.
    // It must never enable a desktop window, warning, or keyboard binding.
    pub fn persistent_widget(&self, c: &GameOverlay) -> bool {
        c.enabled
            && c.backend == "gamebar"
            && c.mode == "always"
            && !self.suppressed
            && (!self.testing() || self.testing_strip())
    }

    pub fn content(&self, c: &GameOverlay, active: bool) -> Content {
        if self.testing() && !(c.backend == "gamebar" && self.testing_strip()) {
            return if self.sample_edge.is_some() {
                Content::Edge
            } else {
                Content::All
            };
        }
        if !active {
            return Content::Hide;
        }
        if c.enabled && !self.suppressed && (c.mode == "always" || self.peek.is_some()) {
            return Content::All;
        }
        if c.edge { Content::Edge } else { Content::Hide }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_outputs_cancels_samples_and_drag_but_the_pin_accepts_its_own_strip_test() {
        let mut p = Policy::default();
        let desktop = GameOverlay::default();
        let widget = GameOverlay {
            backend: "gamebar".into(),
            ..Default::default()
        };
        let now = Instant::now();
        for action in [
            Action::Preview,
            Action::Place,
            Action::TestEdge(Severity::Low),
        ] {
            p.request(action, now);
            p.switch_output(&desktop, &widget);
            assert!(!p.testing());
            p.request(action, now);
            p.switch_output(&widget, &widget);
            assert_eq!(p.testing(), matches!(action, Action::TestEdge(_)));
            assert!(!p.editing());
            p.switch_output(&widget, &desktop);
            assert!(!p.testing());
        }
    }

    #[test]
    fn pin_outlives_game_detection_without_waking_the_desktop_overlay() {
        let mut p = Policy::default();
        let mut c = GameOverlay {
            enabled: true,
            edge: true,
            ..Default::default()
        };
        {
            c.backend = "gamebar".into();
            assert!(p.persistent_widget(&c));
            assert_eq!(p.content(&c, false), Content::Hide);
            assert_eq!(
                p.signal(&c, false, || panic!("desktop warning")),
                Severity::Normal
            );
            p.key(&c, Instant::now());
            assert!(!p.persistent_widget(&c));
            p.reset_key();
            p.request(Action::Preview, Instant::now());
            assert!(!p.persistent_widget(&c));
            p.request(Action::TestEdge(Severity::Low), Instant::now());
            assert!(p.persistent_widget(&c));
            assert_eq!(p.content(&c, true), Content::All);
            assert_eq!(p.signal(&c, false, || panic!("manual")), Severity::Low);
            assert!(p.expire(Instant::now() + Duration::from_secs(8)));
            assert!(!p.testing_strip());
            assert_eq!(
                p.signal(&c, true, || Severity::Critical),
                Severity::Critical
            );
            p.request(Action::Cancel, Instant::now());
        }
        c.mode = "shortcut".into();
        assert!(!p.persistent_widget(&c));
        c.mode = "always".into();
        c.enabled = false;
        assert!(!p.persistent_widget(&c));
        c.enabled = true;
        c.backend = "desktop".into();
        assert!(!p.persistent_widget(&c));
    }

    #[test]
    fn game_key_peeks_expire_and_never_resume_a_suppressed_window_by_accident() {
        let mut p = Policy::default();
        let now = Instant::now();
        let mut c = GameOverlay {
            enabled: true,
            edge: false,
            ..Default::default()
        };
        p.key(&c, now);
        assert_eq!(p.content(&c, true), Content::Hide);
        p.request(Action::Preview, now);
        assert_eq!(p.content(&c, false), Content::All);
        assert!(!p.editing());
        assert!(p.expire(now + Duration::from_secs(8)));
        assert_eq!(p.content(&c, true), Content::Hide);
        p.reset_key();
        assert_eq!(p.content(&c, true), Content::All);
        for (edge, baseline) in [(true, Content::Edge), (false, Content::Hide)] {
            c.mode = "shortcut".into();
            c.edge = edge;
            assert_eq!(p.content(&c, true), baseline);
            p.key(&c, now);
            assert_eq!(p.content(&c, true), Content::All);
            assert_eq!(p.deadline_ms(now), 6000);
            assert!(p.expire(now + Duration::from_secs(6)));
            assert_eq!(p.content(&c, true), baseline);
            p.key(&c, now);
            p.key(&c, now);
            assert_eq!(p.content(&c, true), baseline);
        }
    }

    #[test]
    fn edge_is_independent_and_taps_and_holds_have_different_lifetimes() {
        let mut p = Policy::default();
        let mut c = GameOverlay::default();
        let now = Instant::now();
        assert_eq!(p.content(&c, false), Content::Hide);
        assert_eq!(p.content(&c, true), Content::Edge);
        c.mode = "shortcut".into();
        c.enabled = true;
        p.key(&c, now);
        assert!(!p.poll_release(now + Duration::from_millis(400), || false));
        assert_eq!(p.content(&c, true), Content::All);
        assert_eq!(p.input_wake_ms(now + Duration::from_millis(400)), u32::MAX);
        assert!(!p.poll_release(now + Duration::from_millis(450), || true));
        assert!(!p.poll_release(now + Duration::from_millis(500), || false));
        assert_eq!(p.content(&c, true), Content::All);
        // An explicit second tap dismisses the first. A fresh hold still
        // hides on release, independently of the real edge alert.
        p.key(&c, now + Duration::from_millis(550));
        assert_eq!(p.content(&c, true), Content::Edge);
        let pressed = now + Duration::from_secs(1);
        p.key(&c, pressed);
        assert_eq!(p.input_wake_ms(pressed), 350);
        assert_eq!(p.input_wake_ms(pressed + Duration::from_millis(330)), 20);
        assert!(!p.poll_release(pressed + Duration::from_millis(350), || true));
        assert_eq!(p.input_wake_ms(pressed + Duration::from_millis(350)), 40);
        assert!(p.poll_release(pressed + Duration::from_millis(390), || false));
        assert_eq!(
            p.input_wake_ms(pressed + Duration::from_millis(390)),
            u32::MAX
        );
        assert_eq!(p.content(&c, true), Content::Edge);
    }

    #[test]
    fn a_finished_tap_never_polls_for_a_second_hold() {
        let now = Instant::now();
        let c = GameOverlay {
            enabled: true,
            mode: "shortcut".into(),
            seconds: 30,
            ..Default::default()
        };
        let mut p = Policy::default();
        p.key(&c, now);
        assert!(!p.poll_release(now + Duration::from_millis(350), || false));
        for tick in 10..750 {
            assert!(
                !p.poll_release(now + Duration::from_millis(tick * 40), || panic!(
                    "released tap sampled again"
                ))
            );
        }
        assert_eq!(p.content(&c, true), Content::All);
        assert!(p.expire(now + Duration::from_secs(30)));
    }

    #[test]
    fn a_key_delivered_before_the_timer_can_start_a_new_peek() {
        let c = GameOverlay {
            enabled: true,
            mode: "shortcut".into(),
            seconds: 2,
            ..Default::default()
        };
        let mut p = Policy::default();
        let now = Instant::now();
        p.key(&c, now);
        p.key(&c, now + Duration::from_secs(2));
        assert_eq!(p.content(&c, true), Content::All);
        assert_eq!(p.deadline_ms(now + Duration::from_secs(2)), 2000);
        p.request(Action::Preview, now);
        p.key(&c, now + Duration::from_secs(9));
        assert_eq!(p.content(&c, true), Content::All);
        assert!(!p.testing());
    }

    #[test]
    fn strip_trial_does_not_consume_the_hud_key_on_either_output() {
        let now = Instant::now();
        for backend in ["desktop", "gamebar"] {
            for edge_backend in ["desktop", "gamebar"] {
                let c = GameOverlay {
                    enabled: true,
                    edge: true,
                    mode: "shortcut".into(),
                    backend: backend.into(),
                    edge_backend: edge_backend.into(),
                    ..Default::default()
                };
                let mut p = Policy::default();
                p.request(Action::TestEdge(Severity::Emergency), now);
                p.key(&c, now + Duration::from_millis(5));
                assert!(!p.testing());
                assert_eq!(p.content(&c, true), Content::All);
                assert_eq!(p.signal(&c, true, || Severity::Low), Severity::Low);
            }
        }
    }

    #[test]
    fn changing_duration_applies_to_the_next_press_only() {
        let mut p = Policy::default();
        let now = Instant::now();
        let mut c = GameOverlay {
            enabled: true,
            mode: "shortcut".into(),
            seconds: 2,
            ..Default::default()
        };
        p.key(&c, now);
        c.seconds = 30;
        assert!(!p.poll_release(now + Duration::from_millis(200), || panic!()));
        assert_eq!(p.deadline_ms(now), 2000);
        assert!(p.expire(now + Duration::from_secs(2)));
        let later = now + Duration::from_secs(3);
        p.key(&c, later);
        assert_eq!(p.deadline_ms(later), 30000);
    }

    #[test]
    fn signal_is_independent_during_permanent_hud_and_only_samples_on_request() {
        let now = Instant::now();
        let c = GameOverlay {
            enabled: true,
            ..Default::default()
        };
        let mut p = Policy::default();
        assert_eq!(p.content(&c, true), Content::All);
        assert_eq!(
            p.signal(&c, true, || Severity::Emergency),
            Severity::Emergency
        );
        p.request(Action::TestEdge(Severity::Low), now);
        assert_eq!(p.content(&c, true), Content::Edge);
        assert_eq!(p.signal(&c, false, || panic!()), Severity::Low);
        p.request(Action::Place, now);
        assert_eq!(p.signal(&c, true, || panic!()), Severity::Normal);
        p.request(Action::Cancel, now);
        assert_eq!(
            p.signal(&c, true, || Severity::Critical),
            Severity::Critical
        );
        assert_eq!(p.signal(&c, false, || panic!()), Severity::Normal);
    }

    #[test]
    fn losing_the_last_hud_device_restores_real_edge_alerts_without_a_timer() {
        let now = Instant::now();
        let c = GameOverlay {
            enabled: false,
            edge: true,
            ..Default::default()
        };
        let mut p = Policy::default();
        for action in [Action::Preview, Action::Place] {
            p.request(action, now);
            p.cancel_empty_preview(false);
            assert!(p.testing());
            p.cancel_empty_preview(true);
            assert!(!p.testing());
            assert_eq!(
                p.signal(&c, true, || Severity::Emergency),
                Severity::Emergency
            );
        }
        p.request(Action::TestEdge(Severity::Low), now);
        p.cancel_empty_preview(true);
        assert!(p.testing());
        assert_eq!(p.signal(&c, true, || panic!()), Severity::Low);
    }

    #[test]
    fn placement_times_out_even_when_game_mode_is_off() {
        let mut p = Policy::default();
        let c = GameOverlay::default();
        let now = Instant::now();
        p.request(Action::Place, now);
        assert!(p.editing());
        assert_eq!(p.content(&c, false), Content::All);
        assert!(p.expire(now + Duration::from_secs(30)));
        assert!(!p.editing());
        assert_eq!(p.content(&c, false), Content::Hide);
    }
}
