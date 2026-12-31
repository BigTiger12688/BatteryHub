use crate::shell_tray::island::Hit;
use std::time::{Duration, Instant};

const GRACE: Duration = Duration::from_millis(280);
const CROSSING_CHECK: Duration = Duration::from_millis(500);
const DURATION: Duration = Duration::from_millis(296);

#[derive(Default)]
pub(super) struct Interaction {
    pub open: bool,
    pub inside: bool,
    pub hover: Option<Hit>,
    pressed: Option<Hit>,
    /// A deliberate close must not immediately reopen under a stationary mouse.
    suppressed: bool,
    /// The open panel moved away from its tab, leaving no HWND in between.
    pub(super) crossing: bool,
    due: Option<Instant>,
    transition: Option<(Instant, f32)>,
    pulse: Option<Instant>,
    keyboard: Option<Instant>,
    pub wheel_page: Option<usize>,
    wheel_remainder: i32,
}

impl Interaction {
    pub fn enter(&mut self, now: Instant, hover_ms: Option<u16>) {
        if !self.inside {
            self.inside = true;
            self.crossing = false;
            self.keyboard = None;
            self.due = hover_ms
                .filter(|_| !self.open && !self.suppressed)
                .map(|ms| now + Duration::from_millis(u64::from(ms)));
        }
    }

    pub fn leave(&mut self, now: Instant) {
        self.inside = false;
        self.crossing = false;
        self.wheel_remainder = 0;
        self.suppressed = false;
        self.pressed = None;
        self.hover = None;
        self.due = self.open.then_some(now + GRACE);
    }

    pub(super) fn leave_edge(&mut self, now: Instant) -> u32 {
        // A size change may also deliver a delayed leave for the old window.
        // Never restart the grace period or adopt a keyboard-only opening.
        if self.inside {
            self.leave(now);
            self.crossing = self.open;
        }
        GRACE.as_millis() as u32
    }

    pub(super) fn check_crossing(&mut self, now: Instant, in_gap: impl FnOnce() -> bool) {
        if self.crossing && self.due.is_some_and(|t| now >= t) {
            self.crossing = in_gap();
            if self.crossing {
                self.due = Some(now + CROSSING_CHECK);
            }
        }
    }

    pub(super) fn settle_close(&mut self, now: Instant, on_tab: impl FnOnce() -> bool) {
        // There is no window in the gap to send a final leave. Suppress a
        // stationary mouse over the tab, but never its next genuine entry.
        if !self.open && self.suppressed {
            if on_tab() {
                self.inside = true;
            } else {
                self.leave(now);
            }
        }
    }

    /// Windows can deliver a single notch as several fractional deltas
    /// or combine multiple turns in one message. Keep the remainder and
    /// move relative to the last queued page, even before the next paint.
    pub fn scroll(&mut self, delta: i16, page: usize, pages: usize) {
        if !self.open || pages < 2 {
            return;
        }
        const UNIT: i32 = windows_sys::Win32::UI::WindowsAndMessaging::WHEEL_DELTA as i32;
        let amount = self.wheel_remainder + i32::from(delta);
        self.wheel_remainder = amount % UNIT;
        let steps = amount / UNIT;
        if steps != 0 {
            let from = self.wheel_page.unwrap_or(page);
            let to = from.saturating_add_signed(-(steps as isize)).min(pages - 1);
            if to != from {
                self.pressed = None;
                self.wheel_page = (to != page).then_some(to);
            }
        }
    }

    pub fn reset_scroll(&mut self) {
        self.wheel_page = None;
        self.wheel_remainder = 0;
    }

    pub fn press(&mut self, target: Option<Hit>) {
        self.due = None;
        // A queued turn invalidates every row on the old page.
        if self.wheel_page.is_none() {
            self.wheel_remainder = 0;
            self.pressed = target;
        }
    }

    pub fn release(&mut self, target: Option<Hit>) -> Option<Hit> {
        let pressed = self.pressed.take();
        pressed.filter(|p| target.as_ref() == Some(p))
    }

    pub fn detach(&mut self) {
        *self = Self {
            pulse: self.pulse,
            ..Default::default()
        };
    }

    pub fn cancel_press(&mut self) {
        self.pressed = None;
        self.hover = None;
    }

    pub fn set_open(&mut self, now: Instant, open: bool, animate: bool) {
        self.due = None;
        if open != self.open {
            let at = self.phase(now);
            self.transition = animate.then_some((now, at));
            self.open = open;
            self.reset_scroll();
            self.pulse = None;
            self.keyboard = None;
            self.suppressed = (self.inside || self.crossing) && !open;
            self.crossing = false;
            self.cancel_press();
        }
    }

    pub fn can_show(&self) -> bool {
        !self.open && self.pressed.is_none()
    }

    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        // Don't flash the tail of an almost-complete alert after an interruption.
        self.pulse?
            .checked_duration_since(now)
            .filter(|d| *d >= DURATION)
    }

    pub fn active_at(&self, now: Instant) -> bool {
        self.pulse.is_some_and(|t| t > now)
    }

    // The entire next display slot passed without a frame, e.g. while the
    // machine was asleep. Do not start playing the old backlog on resume.
    pub fn missed_slot(&self, now: Instant, duration: Duration) -> bool {
        self.pulse.is_some_and(|t| t + duration <= now)
    }

    pub fn show(&mut self, now: Instant, until: Instant, animate: bool) {
        if !self.can_show() || until <= now {
            return;
        }
        if self.pulse.is_none() {
            self.transition = animate.then(|| (now, self.phase(now)));
        }
        self.pulse = Some(until);
    }

    pub fn pulsing(&self) -> bool {
        self.pulse.is_some()
    }

    pub fn toggle_keyboard(&mut self, now: Instant, seconds: u8, animate: bool) {
        self.set_open(now, !self.open, animate);
        self.keyboard =
            (self.open && !self.inside).then(|| now + Duration::from_secs(u64::from(seconds)));
    }

    pub fn dismiss_pulse(&mut self, now: Instant, animate: bool) {
        if self.pulse.is_some() {
            self.transition = animate.then(|| (now, self.phase(now)));
            self.pulse = None
        }
    }
    fn phase(&self, now: Instant) -> f32 {
        let end = if self.open {
            1.
        } else if self.pulsing() {
            0.5
        } else {
            0.
        };
        let Some((start, from)) = self.transition else {
            return end;
        };
        let t = now.saturating_duration_since(start).as_secs_f32() / DURATION.as_secs_f32();
        if t >= 1. {
            return end;
        }
        let t = t * t * (3. - 2. * t);
        from + (end - from) * t
    }

    pub fn update(&mut self, now: Instant, animate: bool) -> (f32, u32) {
        if self.keyboard.is_some_and(|t| now >= t) {
            self.set_open(now, false, animate);
        }
        if self.pulse.is_some_and(|t| now >= t) {
            self.dismiss_pulse(now, animate)
        }
        if self.due.is_some_and(|t| now >= t) {
            self.set_open(now, self.inside, animate);
        }
        if !animate
            || self
                .transition
                .is_some_and(|(start, _)| now.saturating_duration_since(start) >= DURATION)
        {
            self.transition = None;
        }
        let mut delay = [self.due, self.pulse, self.keyboard]
            .into_iter()
            .flatten()
            .min()
            .map_or(u32::MAX, |t| {
                t.saturating_duration_since(now).as_millis().max(1) as u32
            });
        if self.transition.is_some() {
            delay = delay.min(16)
        }
        (self.phase(now), delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precision_wheel_preserves_partial_deltas_and_limits_rapid_turns() {
        let mut ui = Interaction::default();
        let now = Instant::now();
        ui.scroll(-240, 0, 5);
        assert!(ui.wheel_page.is_none());
        ui.set_open(now, true, false);
        for delta in [-30, -30, -59] {
            ui.scroll(delta, 0, 5);
            assert!(ui.wheel_page.is_none());
        }
        ui.press(Some(Hit::Device("a".into())));
        ui.scroll(-250, 0, 5);
        assert_eq!(ui.wheel_page, Some(2));
        assert_eq!(ui.release(Some(Hit::Device("a".into()))), None);
        ui.press(Some(Hit::Overview));
        ui.scroll(-110, 0, 5);
        assert_eq!(ui.wheel_page, Some(3));
        ui.scroll(360, 0, 5);
        assert_eq!(ui.wheel_page, None);
        assert_eq!(ui.release(Some(Hit::Overview)), None);
        ui.scroll(i16::MIN, 0, 5);
        assert_eq!(ui.wheel_page, Some(4));
        ui.scroll(i16::MAX, 0, 5);
        assert_eq!(ui.wheel_page, None);
        ui.reset_scroll();
        ui.scroll(-110, 0, 5);
        ui.leave(now);
        ui.scroll(-10, 0, 5);
        assert_eq!(ui.wheel_page, None);
        ui.scroll(-110, 0, 5);
        assert_eq!(ui.wheel_page, Some(1));
        ui.set_open(now, false, false);
        assert_eq!(ui.wheel_page, None);
    }

    #[test]
    fn crossing_the_island_does_not_open_it_and_reentry_cancels_close() {
        let mut ui = Interaction::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        ui.enter(t, Some(140));
        ui.leave(at(100));
        assert_eq!(ui.update(at(200), true), (0., u32::MAX));
        ui.enter(at(225), Some(140));
        ui.update(at(365), true);
        assert!(ui.open);
        assert_eq!(ui.update(at(670), true), (1., u32::MAX));
        ui.leave(at(700));
        ui.enter(at(970), Some(140));
        assert_eq!(ui.update(at(980), true), (1., u32::MAX));
        ui.leave(at(995));
        assert_eq!(ui.update(at(1275), false), (0., u32::MAX));
    }

    #[test]
    fn a_stationary_pointer_on_the_old_tab_only_checks_at_close_deadlines() {
        let mut ui = Interaction::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        ui.enter(t, Some(140));
        assert_eq!(ui.update(at(140), false).0, 1.);
        ui.leave_edge(at(140));
        let mut checks = 0;
        for ms in 141..=2000 {
            let now = at(ms);
            ui.leave_edge(now);
            ui.check_crossing(now, || {
                checks += 1;
                true
            });
            assert_eq!(ui.update(now, false).0, 1.);
        }
        assert_eq!(checks, 4);
        ui.enter(at(2001), Some(140));
        ui.check_crossing(at(3000), || panic!("panel owns the pointer"));
        assert_eq!(ui.update(at(3000), false), (1., u32::MAX));
        ui.leave_edge(at(3100));
        ui.check_crossing(at(3380), || false);
        assert_eq!(ui.update(at(3380), false), (0., u32::MAX));
        ui.check_crossing(at(4000), || panic!("collapsed tab has no cursor timer"));
    }

    #[test]
    fn an_explicit_close_over_the_tab_waits_for_a_real_reentry() {
        let mut ui = Interaction::default();
        let t = Instant::now();
        ui.enter(t, Some(0));
        ui.update(t, false);
        ui.leave_edge(t);
        ui.toggle_keyboard(t, 4, false);
        ui.settle_close(t, || true);
        ui.enter(t, Some(0));
        assert_eq!(ui.update(t, false), (0., u32::MAX));
        ui.leave(t);
        ui.enter(t, Some(0));
        assert_eq!(ui.update(t, false), (1., u32::MAX));
        ui.detach();
        ui.toggle_keyboard(t, 4, false);
        ui.leave_edge(t);
        assert_eq!(ui.update(t, false), (1., 4000));
    }

    #[test]
    fn closing_in_the_gap_does_not_consume_the_next_hover() {
        let mut ui = Interaction::default();
        let t = Instant::now();
        ui.enter(t, Some(0));
        ui.update(t, false);
        ui.leave_edge(t);
        ui.toggle_keyboard(t, 4, false);
        ui.settle_close(t, || false);
        assert_eq!(ui.update(t, false), (0., u32::MAX));
        ui.settle_close(t, || panic!("no more cursor checks"));
        ui.enter(t, Some(100));
        assert_eq!(ui.update(t, false), (0., 100));
        assert_eq!(
            ui.update(t + Duration::from_millis(100), false),
            (1., u32::MAX)
        );
    }

    #[test]
    fn click_only_never_opens_on_hover_and_a_reordered_row_cannot_open_a_neighbour() {
        let t = Instant::now();
        let mut ui = Interaction::default();
        ui.enter(t, None);
        assert_eq!(ui.update(t + Duration::from_secs(10), true), (0., u32::MAX));
        ui.press(Some(Hit::Toggle));
        assert_eq!(ui.release(Some(Hit::Toggle)), Some(Hit::Toggle));
        ui.set_open(t, true, false);
        ui.press(Some(Hit::Device("first".into())));
        assert_eq!(ui.release(Some(Hit::Device("second".into()))), None);
        ui.press(Some(Hit::Settings));
        ui.leave(t);
        assert_eq!(ui.release(Some(Hit::Settings)), None);
    }

    #[test]
    fn explicit_close_suppresses_reentry_until_leave_and_motion_can_reverse() {
        let t = Instant::now();
        let mut ui = Interaction::default();
        ui.enter(t, Some(140));
        ui.set_open(t, true, true);
        let mid = t + Duration::from_millis(55);
        let before = ui.phase(mid);
        assert!(before > 0. && before < 1.);
        ui.set_open(mid, false, true);
        assert_eq!(before, ui.phase(mid));
        ui.enter(mid, Some(140));
        assert_eq!(ui.update(t + Duration::from_secs(1), true), (0., u32::MAX));
        ui.leave(t + Duration::from_secs(2));
        ui.enter(t + Duration::from_secs(3), Some(140));
        assert_eq!(ui.update(t + Duration::from_secs(4), false), (1., u32::MAX));
    }

    #[test]
    fn pulses_and_keys_time_out_even_without_pointer_events() {
        let mut ui = Interaction::default();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        ui.show(now, at(3000), true);
        assert!(ui.update(at(70), true).0 > 0.);
        assert_eq!(ui.update(at(300), true), (0.5, 2700));
        ui.enter(at(400), Some(140));
        assert_eq!(ui.update(at(540), true).0, 0.5);
        assert_eq!(ui.update(at(850), true), (1., u32::MAX));
        ui.leave(at(860));
        ui.update(at(1200), true);
        assert_eq!(ui.update(at(1500), true), (0., u32::MAX));
        ui.show(at(1600), at(3700), false);
        assert_eq!(ui.update(at(1700), false), (0.5, 2000));
        assert_eq!(ui.update(at(3710), false), (0., u32::MAX));
        ui.toggle_keyboard(at(4000), 3, false);
        assert_eq!(ui.update(at(4100), false), (1., 2900));
        assert_eq!(ui.update(at(7000), false), (0., u32::MAX));
    }
}
