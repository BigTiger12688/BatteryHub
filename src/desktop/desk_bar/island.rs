//! The optional island shares the taskbar's message queue. Only display or
//! monitor events capture a new view; animation never takes the monitor lock.
mod interaction;
#[cfg(test)]
mod native_test;
pub(super) mod quick;
mod surface;
use super::{Bounds, Runtime, Screen, game, reveal, screens};
use crate::shell_tray::island::{Artwork, Content, Geometry, Hit, Placement, Pulse};
use interaction::Interaction;
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use surface::Surface;
use tauri::{AppHandle, Manager};
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{Controls::WM_MOUSELEAVE, WindowsAndMessaging::*},
};

fn target<'a>(screens: &'a [Screen], saved: &str) -> Option<&'a Screen> {
    screens
        .iter()
        .find(|s| !saved.is_empty() && s.matches(saved))
        .or_else(|| screens.iter().find(|s| s.primary))
        .or_else(|| screens.first())
}

fn motion(choice: &str) -> bool {
    match choice {
        "full" => true,
        "auto" => {
            let mut enabled = 0i32;
            // SAFETY: SPI_GETCLIENTAREAANIMATION writes a single BOOL.
            unsafe {
                SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
                    != 0
                    && enabled != 0
            }
        }
        _ => false,
    }
}

pub(super) fn preview(view: &Content, dpi: u32, stage: &str) -> Option<Vec<u8>> {
    let dpi = dpi.clamp(96, 768);
    let monitors = screens::list(false);
    let work = target(&monitors, &view.config.monitor);
    // Respect the target's logical work area while rasterizing at the
    // settings window's own pixel density, even across mixed-DPI screens.
    let (w, h) = work.map_or((1920, 1040), |s| {
        let at_dpi = |v: i32| (i64::from(v) * i64::from(dpi) / i64::from(s.dpi.max(1))) as i32;
        (at_dpi(s.work.w), at_dpi(s.work.h))
    });
    let g = Geometry::fit(&view.config, view.len(), dpi, w, h)?;
    Artwork::preview(view, &g, stage)
}

fn absolute(work: Bounds, local: Placement) -> Bounds {
    Bounds {
        x: work.x + local.x,
        y: work.y + local.y,
        w: local.w,
        h: local.h,
    }
}

#[derive(Default)]
pub(super) struct Island {
    view: Option<Content>,
    initialized: bool,
    screen: Option<Screen>,
    geometry: Option<Geometry>,
    surface: Option<Surface>,
    art: Option<Artwork>,
    pulse: Option<Pulse>,
    changes: std::collections::VecDeque<Pulse>,
    alert: Option<(u8, super::super::battery_alerts::Notice)>,
    panel: bool,
    phase: Option<f32>,
    animate: bool,
    ui: Interaction,
    page: usize,
    tracking: bool,
    pending: Option<Hit>,
    check: Option<Instant>,
    fullscreen: bool,
}

impl Island {
    fn close(&mut self) {
        self.surface = None;
        self.reset_interaction();
    }

    fn reset_interaction(&mut self) {
        self.pulse = None;
        self.changes.clear();
        self.alert = None;
        self.ui = Interaction::default();
        self.pending = None;
        self.tracking = false;
        self.page = 0;
        self.art = None;
        self.phase = None;
    }

    pub fn display_changed(&mut self) {
        self.screen = None;
        self.geometry = None;
        self.check = None;
        self.close();
    }

    pub fn foreground_changed(&mut self) {
        self.invalidate_pointer();
    }

    fn invalidate_pointer(&mut self) {
        self.check = None;
        // A press or queued activation belongs to the previous foreground
        // window. In particular it must not open BatteryHub over a new game.
        self.pending = None;
        self.tracking = false;
        if self.ui.inside {
            self.hover(None);
            self.ui.leave(Instant::now());
        }
    }

    pub fn metrics_changed(&mut self) {
        self.screen = None;
        self.geometry = None;
        if let Some(surface) = &mut self.surface {
            surface.rect = Bounds::default();
        }
        // The old hit target may have moved to a different point or screen.
        // Preserve keyboard timeouts and alerts that have no pointer owner.
        self.invalidate_pointer();
        self.invalidate_page();
    }

    fn target_at(&self, pt: POINT) -> Option<Hit> {
        let s = self.surface.as_ref()?;
        if !s.rect.contains(pt) {
            return None;
        }
        if !self.ui.open && self.phase.is_some() {
            return Some(Hit::Toggle);
        }
        if !self.ui.open || self.phase != Some(1.) {
            return None;
        }
        self.geometry?.hit(
            self.view.as_ref()?,
            self.page,
            pt.x - s.rect.x,
            pt.y - s.rect.y,
        )
    }

    fn hover(&mut self, hit: Option<Hit>) {
        if self.ui.hover != hit {
            self.ui.hover = hit;
            if self.ui.open {
                self.art = None
            }
        }
    }

    pub fn handle(&mut self, msg: &MSG) -> bool {
        let (Some(s), Some(view)) = (&self.surface, &self.view) else {
            return false;
        };
        if msg.hwnd != s.handle || s.through {
            return false;
        }
        let now = Instant::now();
        match msg.message {
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                if !self.tracking {
                    self.tracking = s.track_leave();
                }
                self.ui.enter(
                    now,
                    (view.config.interaction == "hover").then_some(view.config.hover_ms),
                );
                let hit = self.target_at(msg.pt);
                match msg.message {
                    WM_LBUTTONDOWN => self.ui.press(hit),
                    WM_LBUTTONUP => {
                        if let Some(action) = self.ui.release(hit) {
                            self.pending = Some(action)
                        }
                    }
                    _ => self.hover(hit),
                }
            }
            WM_CANCELMODE | WM_CAPTURECHANGED | WM_MOUSELEAVE => {
                self.tracking = false;
                self.hover(None);
                self.ui.leave(now);
            }
            WM_MOUSEWHEEL if self.ui.open && self.phase == Some(1.) => {
                let delta = (msg.wParam >> 16) as i16;
                if delta != 0 {
                    self.pending = Some(if delta > 0 { Hit::Previous } else { Hit::Next });
                }
            }
            _ => return false,
        }
        true
    }

    fn invalidate_page(&mut self) {
        self.ui.cancel_press();
        self.art = None;
    }

    fn activate(&mut self, app: &AppHandle, now: Instant) {
        let (Some(hit), Some(g), Some(view)) = (self.pending.take(), self.geometry, &self.view)
        else {
            return;
        };
        match hit {
            Hit::Toggle => {
                self.ui.set_open(now, !self.ui.open, self.animate);
                self.art = None;
            }
            Hit::Next if self.ui.open && self.page + 1 < g.pages => {
                self.page += 1;
                self.invalidate_page();
            }
            Hit::Previous if self.ui.open && self.page > 0 => {
                self.page -= 1;
                self.invalidate_page();
            }
            Hit::Next | Hit::Previous => {}
            action => {
                let route = match action {
                    Hit::Overview => "overview".into(),
                    Hit::Settings => "island".into(),
                    Hit::Device(k) if view.has_key(&k) => format!("device:{k}"),
                    _ => return,
                };
                self.ui.set_open(now, false, self.animate);
                reveal(app, &route);
            }
        }
    }

    fn refresh(&mut self, rt: &Runtime, bar: &super::Bar, now: Instant) {
        // Never wait for the monitor while holding the pending-event lock.
        let pending = bar
            .island_notice
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let m = rt.guard();
        if !m.settings.island.enabled || game::hide_all_outputs(rt, &m.settings) {
            drop(m);
            *self = Self {
                initialized: true,
                ..Default::default()
            };
            return;
        }
        let locale = super::super::language(&m.settings);
        let mut next = Content::capture(&m, &locale);
        let was = self.view.as_ref();
        let duration = Duration::from_secs(u64::from(next.config.duration_sec));
        let mut fresh = false;
        let mut until = now + duration;
        let mut pulse = None;
        let mut active = None;
        let mut restart = true;
        if let Some(old) = was {
            let changes = next.changes_from(old);
            restart = old.config != next.config;
            if !restart && !self.ui.open {
                let from_notice = |n: &super::super::battery_alerts::Notice| {
                    let (d, name, title) = n.island_reading(&m)?;
                    Some(Pulse::notice(&m.settings, &locale, &d, &name, &title))
                };
                if self.ui.pulsing() {
                    if let Some((priority, notice)) = &self.alert {
                        pulse = from_notice(notice);
                        if pulse.is_some() {
                            active = Some((*priority, notice.clone()))
                        }
                    } else {
                        pulse = self.pulse.as_ref().and_then(|p| p.refreshed(&next))
                    }
                }
                if let Some((time, priority, notice)) = pending
                    && time + duration > now
                    && active
                        .as_ref()
                        .is_none_or(|(current, _)| priority <= *current)
                    && let Some(p) = from_notice(&notice)
                {
                    fresh = true;
                    pulse = Some(p);
                    until = time + duration;
                    active = Some((priority, notice));
                }
                // A burst of device changes must not replace the current warning.
                // Keep only events which are still true and refresh their readings.
                self.changes.retain_mut(|queued| {
                    if let Some(current) = queued.refreshed(&next) {
                        *queued = current;
                        true
                    } else {
                        false
                    }
                });
                self.changes.extend(changes);
                if let Some(current) = &pulse {
                    self.changes.retain(|queued| !queued.same_source(current));
                } else if let Some(change) = self.changes.pop_front() {
                    pulse = Some(change);
                    fresh = true;
                }
            }
        }
        drop(m);
        self.initialized = true;
        if restart {
            self.close();
            self.screen = None;
            self.geometry = None;
            self.check = None;
        }
        if fresh {
            self.ui.show(now, until, self.animate)
        }
        if pulse.is_none() && self.ui.pulsing() {
            self.ui.dismiss_pulse(now, self.animate)
        }
        self.alert = active;
        if self.ui.pulsing() && self.pulse != pulse {
            self.pulse = pulse;
            self.art = None;
        }
        if self.view.as_ref() == Some(&next) {
            return;
        }
        if self.ui.open
            || self.panel
            || self
                .view
                .as_ref()
                .is_none_or(|old| !old.same_compact(&next))
        {
            self.art = None;
        }
        self.view = Some(next);
    }

    fn covered_by_game(&self, client: Option<Bounds>, fallback: impl FnOnce() -> bool) -> bool {
        let Some(client) = client else {
            return fallback();
        };
        // A borderless game can extend a few pixels onto a second screen.
        // Use the whole expanded panel, which encloses every animation
        // frame. No part of an interactive island may cover the game.
        match (&self.screen, self.geometry) {
            (Some(screen), Some(g)) => absolute(screen.work, g.panel).overlaps(client),
            _ => true,
        }
    }

    fn position(&mut self) -> bool {
        let Some(view) = &self.view else { return false };
        if self.screen.is_none() {
            self.screen = target(&screens::list(false), &view.config.monitor).cloned();
        }
        let Some(screen) = self.screen.as_ref() else {
            return false;
        };
        let Some(mut g) = Geometry::fit(
            &view.config,
            view.len(),
            screen.dpi,
            screen.work.w,
            screen.work.h,
        ) else {
            return false;
        };
        g.transient = view.transient();
        if self.geometry != Some(g) {
            self.check = None;
            self.geometry = Some(g);
            self.page = self.page.min(g.pages - 1);
            self.invalidate_page();
        }
        true
    }

    fn paint(&mut self, phase: f32) -> bool {
        let (Some(g), Some(screen), Some(view)) = (self.geometry, &self.screen, &self.view) else {
            return false;
        };
        let panel = phase > 0.;
        if !panel && g.transient {
            self.surface = None;
            self.phase = None;
            self.art = None;
            self.tracking = false;
            if !self.ui.open && !self.ui.pulsing() {
                self.ui = Interaction::default();
            }
            return true;
        }
        let through = view.config.interaction == "through";
        if self.surface.is_none() {
            self.surface = Surface::new(through);
            self.phase = None;
        }
        let Some(s) = &mut self.surface else {
            return false;
        };
        let changed = self.art.is_none() || self.panel != panel;
        if changed {
            self.panel = panel;
            self.art = Artwork::prepare(
                view,
                &g,
                panel,
                self.page,
                self.ui.hover.as_ref(),
                self.pulse.as_ref(),
            );
        }
        let Some(art) = &self.art else { return false };
        let bounds = absolute(screen.work, g.at(phase));
        let pixels = if changed || self.phase != Some(phase) {
            let Some(bytes) = art.pixels(&g, phase) else {
                return false;
            };
            self.phase = Some(phase);
            Some(bytes)
        } else {
            None
        };
        let alpha = if g.transient {
            (f32::from(view.config.opacity) * (phase * 2.).min(1.)).round() as u8
        } else {
            view.config.opacity
        };
        s.present(bounds, pixels.as_deref(), alpha)
    }

    fn advance(&mut self, now: Instant) -> (f32, u32) {
        let frame = self.ui.update(now, self.animate);
        if self.ui.open {
            self.changes.clear();
        } else if !self.ui.pulsing()
            && !self.changes.is_empty()
            && let Some(view) = &self.view
        {
            let duration = Duration::from_secs(u64::from(view.config.duration_sec));
            self.ui.show(now, now + duration, self.animate);
            if self.ui.pulsing() {
                self.pulse = self.changes.pop_front();
                self.art = None;
                self.alert = None;
                return self.ui.update(now, self.animate);
            }
        }
        frame
    }

    pub fn tick(&mut self, app: &AppHandle, notified: bool, toggle: bool) -> u32 {
        let now = Instant::now();
        let rt = app.state::<Runtime>();
        if notified || !self.initialized {
            self.refresh(&rt, &app.state::<super::Bar>(), now)
        }
        let Some(view) = &self.view else {
            return u32::MAX;
        };
        let transient = view.transient();
        if transient && !toggle && !self.ui.pulsing() && !self.ui.open && self.surface.is_none() {
            return u32::MAX;
        }
        let duration = view.config.duration_sec;
        if self.geometry.is_none() || self.screen.is_none() || notified {
            self.animate = motion(&view.motion);
            if !self.position() {
                self.close();
                self.screen = None;
                self.geometry = None;
                self.check = None;
                return 1000;
            }
        }
        let due = self.check.is_none_or(|at| now >= at);
        if due || self.pending.is_some() || toggle || (self.surface.is_none() && self.ui.pulsing())
        {
            self.fullscreen = self.covered_by_game(
                game::fullscreen_bounds().map(Bounds::from),
                game::d3d_fullscreen,
            );
            self.check = Some(now + Duration::from_secs(1));
        }
        let delay = self.check.map_or(1000, |at| {
            at.saturating_duration_since(now).as_millis().max(1) as u32
        });
        if self.fullscreen || rt.stopped.load(Ordering::Acquire) {
            if self.surface.is_some() || self.ui.pulsing() || self.ui.open {
                self.close()
            }
            return delay;
        }
        if toggle {
            self.ui.toggle_keyboard(now, duration, self.animate);
            self.art = None;
        }
        self.activate(app, now);
        if self.ui.inside
            && !self.tracking
            && let Some(s) = &self.surface
        {
            // Only retry a failed leave registration while the pointer is over
            // this surface. There is no idle cursor sampling on a desktop.
            let mut point = POINT::default();
            // SAFETY: the POINT is initialized before use.
            if unsafe { GetCursorPos(&mut point) } == 0 || !s.rect.contains(point) {
                self.hover(None);
                self.ui.leave(now);
            } else {
                self.tracking = s.track_leave();
            }
        }
        let (phase, transition) = self.advance(now);
        if (phase == 0. && !self.ui.pulsing()) || self.ui.open {
            if phase == 0. {
                self.page = 0
            }
            if self.pulse.take().is_some() {
                self.art = None;
                self.alert = None
            }
        }
        if !self.paint(phase) {
            self.display_changed();
            return delay;
        }
        if transient && phase == 0. && !self.ui.pulsing() && !self.ui.open {
            return u32::MAX;
        }
        let retry = if self.ui.inside && !self.tracking {
            100
        } else {
            u32::MAX
        };
        delay.min(transition).min(retry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_reflow_keeps_the_open_panel_and_running_alert() {
        let mut island = Island::default();
        let now = Instant::now();
        island.ui.set_open(now, true, false);
        island.metrics_changed();
        assert!(island.ui.open);
        island.ui.set_open(now, false, false);
        island.ui.show(now, now + Duration::from_secs(10), false);
        island.metrics_changed();
        assert!(island.ui.pulsing());
        island.display_changed();
        assert!(!island.ui.pulsing());
    }

    #[test]
    fn foreground_and_dpi_transitions_cancel_stale_mouse_gestures() {
        for change in [Island::foreground_changed, Island::metrics_changed] {
            let now = Instant::now();
            let mut island = Island {
                check: Some(now + Duration::from_secs(1)),
                tracking: true,
                ..Default::default()
            };
            island.ui.enter(now, Some(140));
            change(&mut island);
            assert!(island.check.is_none() && !island.tracking && !island.ui.inside);
            assert_eq!(
                island.ui.update(now + Duration::from_millis(200), false).0,
                0.
            );
            island.ui.set_open(now, true, false);
            island.ui.enter(now, None);
            island.ui.press(Some(Hit::Settings));
            island.pending = Some(Hit::Overview);
            change(&mut island);
            assert_eq!(island.ui.release(Some(Hit::Settings)), None);
            assert!(island.pending.is_none());
            assert_eq!(island.ui.update(now + Duration::from_secs(1), false).0, 0.);
        }
    }

    #[test]
    fn keyboard_panel_keeps_its_timeout_across_dpi_and_focus_changes() {
        let now = Instant::now();
        let mut island = Island::default();
        island.ui.toggle_keyboard(now, 5, false);
        island.metrics_changed();
        island.foreground_changed();
        assert_eq!(
            island.ui.update(now + Duration::from_secs(1), false),
            (1., 4000)
        );
        assert_eq!(island.ui.update(now + Duration::from_secs(5), false).0, 0.);
    }

    #[test]
    fn adjacent_fullscreen_only_blocks_the_island_where_it_can_actually_expand() {
        let mut m = batteryhub::monitor::Monitor::default();
        let work = Bounds {
            x: -2560,
            y: -180,
            w: 2560,
            h: 1392,
        };
        let mut screen = Screen {
            id: "DP-left".into(),
            name: "DISPLAY3".into(),
            primary: false,
            area: Bounds { h: 1440, ..work },
            work,
            dpi: 96,
            host: None,
        };
        let adjacent = Bounds {
            x: -1,
            y: 0,
            w: 3841,
            h: 2160,
        };
        for dpi in [96, 120, 144, 168, 192, 240, 288] {
            screen.dpi = dpi;
            for edge in ["top", "bottom", "left", "right"] {
                m.settings.island.edge = edge.into();
                m.settings.island.offset = 50;
                let mut bar = Island {
                    view: Some(Content::capture(&m, "en")),
                    screen: Some(screen.clone()),
                    ..Default::default()
                };
                assert!(bar.position());
                let g = bar.geometry.unwrap();
                let overlap = |client| {
                    bar.covered_by_game(Some(client), || {
                        panic!("known geometry needs no second lookup")
                    })
                };
                let touches = |region| {
                    [g.compact, g.peek, g.panel]
                        .iter()
                        .any(|&p| absolute(work, p).overlaps(region))
                };
                assert_eq!(overlap(adjacent), touches(adjacent), "{edge} {dpi}");
                assert!(overlap(work));
                assert!(!overlap(Bounds { x: 0, ..adjacent }));
                // Every point occupied in a transition is protected too.
                for pct in 0..=100 {
                    let rect = absolute(work, g.at(pct as f32 / 100.0));
                    assert!(overlap(Bounds { w: 1, h: 1, ..rect }));
                    assert!(overlap(Bounds {
                        x: rect.x + rect.w - 1,
                        y: rect.y + rect.h - 1,
                        w: 1,
                        h: 1
                    }));
                }
                assert!(bar.covered_by_game(None, || true));
                assert!(!bar.covered_by_game(None, || false));
            }
        }
    }

    #[test]
    fn detached_display_uses_primary_and_returns_to_the_same_physical_screen() {
        let base = Screen {
            id: "primary".into(),
            name: "DISPLAY1".into(),
            primary: true,
            area: Bounds {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            work: Bounds {
                x: 0,
                y: 0,
                w: 1920,
                h: 1040,
            },
            dpi: 96,
            host: None,
        };
        let left = Screen {
            id: "DP-alt".into(),
            name: "DISPLAY7".into(),
            primary: false,
            area: Bounds {
                x: -2560,
                y: -720,
                w: 2560,
                h: 1440,
            },
            work: Bounds {
                x: -2512,
                y: -720,
                w: 2512,
                h: 1440,
            },
            dpi: 144,
            host: None,
        };
        let list = [left.clone(), base.clone()];
        assert_eq!(target(&[], "DP-alt"), None);
        assert_eq!(target(&list, ""), Some(&base));
        assert_eq!(target(&list, "DP-ALT"), Some(&left));
        assert_eq!(target(&list[1..], "DP-alt"), Some(&base));
        let mut m = batteryhub::monitor::Monitor::default();
        m.settings.island.monitor = left.id.clone();
        for edge in ["top", "left", "bottom", "right"] {
            m.settings.island.edge = edge.into();
            let mut island = Island {
                view: Some(Content::capture(&m, "en")),
                screen: Some(left.clone()),
                ..Default::default()
            };
            assert!(island.position());
            let g = island.geometry.unwrap();
            for r in [g.compact, g.panel] {
                let rect = absolute(left.work, r);
                assert!(rect.x >= left.work.x && rect.y >= left.work.y);
                assert!(rect.x + rect.w <= 0 && rect.y + rect.h <= 720);
            }
            island.display_changed();
            assert_eq!(island.view.unwrap().config.monitor, "DP-alt");
        }
    }
}
