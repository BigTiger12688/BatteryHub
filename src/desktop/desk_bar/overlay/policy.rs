//! Game keys only exist on this thread for the duration of an active game.
//! No hooks, input injection, or writes to game processes are needed.
use batteryhub::{
    alerts::Severity,
    monitor::{GameOverlay, parse_shortcut},
};
use std::{
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
    WindowsAndMessaging::{MSG, WM_HOTKEY},
};

const HOTKEY_ID: i32 = 0x4247;

#[derive(Default)]
pub(super) struct Hotkey {
    requested: Option<(u32, u32)>,
    bound: bool,
}

impl Hotkey {
    pub fn update(&mut self, config: Option<&GameOverlay>, retry: bool) {
        let key = config
            .and_then(|c| c.shortcut.as_deref())
            .and_then(parse_shortcut);
        if self.requested == key && (!retry || self.bound) {
            return;
        }
        self.unbind();
        self.requested = key;
        if let Some((mods, key)) = key {
            // SAFETY: bind to this thread's message queue, not a foreign window.
            self.bound =
                unsafe { RegisterHotKey(null_mut(), HOTKEY_ID, mods | MOD_NOREPEAT, key) != 0 };
        }
    }

    pub fn matches(&self, msg: &MSG) -> bool {
        msg.message == WM_HOTKEY
            && msg.hwnd.is_null()
            && msg.wParam == HOTKEY_ID as usize
            && self.bound
            && self.requested.is_some_and(|(mods, k)| {
                let p = msg.lParam as u32;
                p >> 16 == k && (p & 0xffff & !MOD_NOREPEAT) == mods
            })
    }

    pub fn key_down(&self) -> bool {
        self.bound
            && self.requested.is_some_and(|(_, code)| {
                // SAFETY: virtual key of the user-configured shortcut.
                unsafe {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(code as i32)
                        < 0
                }
            })
    }
    pub fn bound(&self) -> bool {
        self.bound
    }
    pub fn conflict(&self) -> bool {
        self.requested.is_some() && !self.bound
    }
    fn unbind(&mut self) {
        if self.bound {
            // SAFETY: only called for our own successful registration.
            unsafe {
                UnregisterHotKey(null_mut(), HOTKEY_ID);
            }
            self.bound = false;
        }
    }
}
impl Drop for Hotkey {
    fn drop(&mut self) {
        self.unbind();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Preview,
    TestEdge(Severity),
    Place,
    Cancel,
    Retry,
}

#[derive(Default)]
pub(super) struct Policy {
    manual: Option<(bool, Instant)>,
    // Start and expiry belong to one key press. A concurrent settings
    // change must not reclassify a tap as a hold or underflow an Instant.
    peek: Option<(Instant, Instant)>,
    sample_edge: Option<Severity>,
    held: bool,
    pub suppressed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Content {
    Hide,
    All,
    Edge,
}

impl Policy {
    pub fn reset_key(&mut self) {
        self.suppressed = false;
        self.peek = None;
    }

    pub fn key(&mut self, c: &GameOverlay, now: Instant) {
        if self.manual.take().is_some() {
            return;
        }
        if c.mode == "always" {
            self.suppressed = !self.suppressed;
        } else if self.peek.take().is_none() {
            self.held = false;
            self.peek = Some((now, now + Duration::from_secs(c.seconds.into())));
        }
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
            Action::Cancel => self.manual = None,
            Action::Retry => {}
        }
    }

    pub fn expire(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if self.manual.is_some_and(|(_, end)| end <= now) {
            self.manual = None;
            changed = true;
        }
        if self.peek.is_some_and(|(_, end)| end <= now) {
            self.peek = None;
            changed = true;
        }
        changed
    }

    pub fn deadline_ms(&self, now: Instant) -> u32 {
        self.manual
            .map(|(_, end)| end)
            .or(self.peek.map(|(_, end)| end))
            .map_or(u32::MAX, |end| {
                end.saturating_duration_since(now).as_millis().max(1) as u32
            })
    }

    // A tap peeks for the configured time. A deliberate hold can be released
    // early. Only check the registered key while the peek is visible.
    pub fn poll_release(&mut self, now: Instant, down: impl FnOnce() -> bool) -> bool {
        let Some((start, _)) = self.peek else {
            return false;
        };
        if now.saturating_duration_since(start) < Duration::from_millis(350) {
            return false;
        }
        if down() {
            self.held = true;
        } else if self.held {
            self.peek = None;
            return true;
        }
        false
    }

    pub fn peeking(&self) -> bool {
        self.peek.is_some()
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
            self.manual = None;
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

    pub fn content(&self, c: &GameOverlay, active: bool) -> Content {
        if self.testing() {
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
        assert!(p.peeking());
        assert!(!p.poll_release(now + Duration::from_millis(450), || true));
        assert!(p.poll_release(now + Duration::from_millis(500), || false));
        assert_eq!(p.content(&c, true), Content::Edge);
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
