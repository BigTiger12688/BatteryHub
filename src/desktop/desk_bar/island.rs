//! The optional island shares the taskbar's message queue. Only display or
//! monitor events capture a new view; animation never takes the monitor lock.
mod alerts;
#[cfg(test)]
mod alerts_tests;
mod interaction;
use crate::desktop::{Feed, INITIAL_FEEDS, feed_bit};
use alerts::{Alert, Queued};
#[cfg(test)]
mod native_test;
pub(super) mod quick;
mod surface;
pub(super) mod web;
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
    Artwork::preview(view, &preview_geometry(view, dpi)?, stage)
}

pub(super) fn preview_geometry(view: &Content, dpi: u32) -> Option<Geometry> {
    let dpi = dpi.clamp(96, 768);
    let monitors = screens::list(false);
    let work = target(&monitors, &view.config.monitor);
    // Respect the target's logical work area while rasterizing at the
    // settings window's own pixel density, even across mixed-DPI screens.
    let (w, h) = work.map_or((1920, 1040), |s| {
        let at_dpi = |v: i32| (i64::from(v) * i64::from(dpi) / i64::from(s.dpi.max(1))) as i32;
        (at_dpi(s.work.w), at_dpi(s.work.h))
    });
    Geometry::fit(&view.config, view.len(), dpi, w, h)
}

fn absolute(work: Bounds, local: Placement) -> Bounds {
    Bounds {
        x: work.x + local.x,
        y: work.y + local.y,
        w: local.w,
        h: local.h,
    }
}

fn cursor() -> Option<POINT> {
    let mut point = POINT::default();
    // SAFETY: the desk bar and both renderers use physical screen coordinates.
    (unsafe { GetCursorPos(&mut point) } != 0).then_some(point)
}

// Keep a short-lived notice or an open panel on the same HWND until it
// finishes. The bridge can finish booting in parallel without replacing it.
fn use_native(available: Option<bool>, showing_native: bool, active: bool) -> bool {
    match available {
        Some(false) => true,
        Some(true) => showing_native && active,
        None => active,
    }
}

#[derive(Default)]
pub(super) struct Island {
    view: Option<Content>,
    session: Option<u64>,
    initialized: bool,
    starting_until: Option<Instant>,
    pending_feeds: u64,
    screen: Option<Screen>,
    retry_screen: Option<Instant>,
    geometry: Option<Geometry>,
    surface: Option<Surface>,
    art: Option<Artwork>,
    pulse: Option<Pulse>,
    changes: std::collections::VecDeque<Queued>,
    alert: Option<Alert>,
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
    fn sync_session(&mut self, epoch: u64, paused: bool, pending_feeds: u64) -> bool {
        // A complete lock/unlock can be coalesced into a single desk-bar wake.
        let changed = self.session.replace(epoch).is_some_and(|old| old != epoch);
        if paused || changed {
            *self = Self {
                session: Some(epoch),
                initialized: self.initialized && self.starting_until.is_none(),
                pending_feeds,
                ..Default::default()
            };
        }
        paused || changed
    }

    fn close(&mut self) {
        self.surface = None;
        self.reset_interaction();
    }

    fn reset_interaction(&mut self) {
        self.pulse = None;
        if let Some(view) = &mut self.view {
            view.welcome = false;
        }
        self.changes.clear();
        self.alert = None;
        self.ui = Interaction::default();
        self.reset_surface_interaction();
    }

    fn reset_surface_interaction(&mut self) {
        self.ui.detach();
        self.pending = None;
        self.tracking = false;
        self.page = 0;
        self.art = None;
        self.phase = None;
    }

    pub fn display_changed(&mut self) {
        self.screen = None;
        self.retry_screen = None;
        self.geometry = None;
        self.check = None;
        // Windows can briefly enumerate zero displays when a cable, dock or
        // output mode changes. Lose the old HWND and every gesture, but keep
        // real device notices against their original clock. Fullscreen
        // suppression still calls close() and never defers a stale alert.
        if self.ui.pulsing() && self.pulse.is_some() {
            self.surface = None;
            self.reset_surface_interaction();
        } else {
            self.close();
        }
    }

    pub fn foreground_changed(&mut self) {
        self.invalidate_pointer();
    }

    fn invalidate_pointer(&mut self) {
        self.check = None;
        // A press or queued activation belongs to the previous foreground
        // window. In particular it must not open BatteryHub over a new game.
        self.pending = None;
        self.ui.reset_scroll();
        self.tracking = false;
        if self.ui.inside || self.ui.crossing {
            self.hover(None);
            self.ui.leave(Instant::now());
        }
    }

    pub fn metrics_changed(&mut self) {
        self.screen = None;
        self.retry_screen = None;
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

    // The pointer can reach its destination before WebView2 has moved the
    // window. Include the panel in the route, without expanding hit testing.
    fn edge_path(&self) -> Option<(Bounds, Bounds)> {
        let c = &self.view.as_ref()?.config;
        if c.visibility != "edge" || c.shape != "pill" || c.edge_inset == 0 {
            return None;
        }
        let work = self.screen.as_ref()?.work;
        let g = self.geometry?;
        let panel = absolute(work, g.panel);
        let tab = absolute(work, g.compact);
        let x = panel.x.min(tab.x);
        let y = panel.y.min(tab.y);
        let path = Bounds {
            x,
            y,
            w: (panel.x + panel.w).max(tab.x + tab.w) - x,
            h: (panel.y + panel.h).max(tab.y + tab.h) - y,
        };
        (path != panel).then_some((path, panel))
    }

    fn pointer_left(&mut self, now: Instant) {
        if self.ui.open && self.edge_path().is_some() {
            self.ui.leave_edge(now);
        } else {
            self.ui.leave(now);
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
                if msg.message != WM_MOUSELEAVE {
                    self.pending = None;
                    self.ui.reset_scroll();
                }
                self.tracking = false;
                self.hover(None);
                if msg.message == WM_MOUSELEAVE {
                    self.pointer_left(now);
                } else {
                    self.ui.leave(now);
                }
            }
            WM_MOUSEWHEEL if self.ui.open && self.phase == Some(1.) => {
                if self.pending.is_none()
                    && s.rect.contains(msg.pt)
                    && let Some(g) = self.geometry
                {
                    self.ui
                        .scroll((msg.wParam >> 16) as i16, self.page, g.pages);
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

    fn apply_scroll(&mut self) {
        if let Some(page) = self.ui.wheel_page.take()
            && self.ui.open
            && self.geometry.is_some_and(|g| page < g.pages)
            && self.page != page
        {
            self.page = page;
            self.invalidate_page();
        }
    }

    fn activate(&mut self, app: &AppHandle, now: Instant) {
        self.apply_scroll();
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
        // Match publication order so states, warnings and inventory completion
        // describe the same frame, even when workers finish concurrently.
        let m = rt.guard();
        let mut pending =
            std::mem::take(&mut *bar.island_notices.lock().unwrap_or_else(|e| e.into_inner()));
        let (links, resolved) = {
            let mut reports = bar.island_links.lock().unwrap_or_else(|e| e.into_inner());
            (
                std::mem::take(&mut reports.history),
                std::mem::take(&mut reports.resolved),
            )
        };
        let waiting = rt.initial_feeds.load(Ordering::Acquire);
        if !m.settings.island.enabled || game::hide_all_outputs(rt, &m.settings) {
            drop(m);
            *self = Self {
                session: self.session,
                initialized: true,
                pending_feeds: waiting,
                ..Default::default()
            };
            return;
        }
        let locale = super::super::language(&m.settings);
        let mut next = Content::capture(&m, &locale);
        // Cache the effective choice so a game transition takes effect even
        // on an unchanged secondary display and survives a system settings wake.
        if rt.game_active.load(Ordering::Acquire) && matches!(next.motion.as_str(), "auto" | "full")
        {
            next.motion = "reduced".into();
        }
        if !self.initialized && !m.demo && rt.island_at_launch {
            self.starting_until = Some(now + Duration::from_secs(6));
            self.pending_feeds = INITIAL_FEEDS;
        }
        if self.view.as_ref().is_none_or(|v| v.motion != next.motion) {
            self.animate = motion(&next.motion);
        }
        self.initialized = true;
        let reconfigure = self
            .view
            .as_ref()
            .is_some_and(|old| old.config != next.config);
        // A conditional compact view can disappear without changing settings.
        // No final mouse leave arrives once we stop presenting its window.
        let compact_hidden = !self.ui.open
            && !self.ui.pulsing()
            && next.transient()
            && self.view.as_ref().is_some_and(|v| !v.transient());
        if reconfigure || compact_hidden {
            // Pointer state belongs to the old window. Battery warnings and
            // their original deadlines belong to the monitored devices.
            self.reset_surface_interaction();
        }
        // The greeting has a deadline. Each worker keeps its own baseline
        // even if it reports after that deadline, or has no devices at all.
        let previous = std::mem::replace(&mut self.pending_feeds, waiting);
        let initializing = |key: &str| {
            (previous != 0 && previous & feed_bit(Feed::of(key)) != 0) || resolved.contains(key)
        };
        let changes = next.changes_since(self.view.as_ref(), &links, now, initializing);
        if previous != 0 || !resolved.is_empty() {
            let first = |key: &str| {
                initializing(key) && self.view.as_ref().is_none_or(|v| !v.confirmed_link(key))
            };
            pending.retain(|(_, _, n)| !first(n.device_key()));
            pending.extend(super::super::battery_alerts::Notice::startup_low(
                &m, &locale, now, first,
            ));
        }
        self.refresh_alerts(&mut next, now, pending, &m, &locale, changes);
        if self.ui.open || self.ui.pulsing() || !self.changes.is_empty() {
            self.starting_until = None;
        } else if self
            .starting_until
            .is_some_and(|end| now >= end || waiting == 0)
        {
            self.starting_until = None;
            if self.ui.can_show() {
                next.welcome = true;
                let duration = Duration::from_secs(u64::from(next.config.duration_sec.min(3)));
                self.ui.show(now, now + duration, self.animate);
                self.art = None;
            }
        }
        drop(m);
        if reconfigure {
            self.screen = None;
            self.retry_screen = None;
        }
        if reconfigure || compact_hidden {
            self.surface = None;
            self.geometry = None;
            self.check = None;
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
        // An inset panel no longer contains the tab or its opening frames.
        match (&self.screen, self.geometry) {
            (Some(screen), Some(g)) => {
                [g.panel, g.peek, g.compact]
                    .into_iter()
                    .any(|r| absolute(screen.work, r).overlaps(client))
                    || self
                        .edge_path()
                        .is_some_and(|(path, _)| path.overlaps(client))
            }
            _ => true,
        }
    }

    fn select_screen(&mut self, now: Instant, list: impl FnOnce() -> Vec<Screen>) {
        if self.screen.is_some() && self.retry_screen.is_none_or(|at| now < at) {
            return;
        }
        let Some(view) = &self.view else { return };
        let saved = &view.config.monitor;
        let available = list();
        let selected = target(&available, saved);
        let preferred = selected.is_some_and(|s| {
            if saved.is_empty() {
                s.primary
            } else {
                s.matches(saved)
            }
        });
        // A dock can publish only the primary screen during WM_DISPLAYCHANGE.
        // Retry once after it settles, never poll a permanently detached output.
        if self.screen.is_some() {
            self.retry_screen = None;
            if !preferred {
                return;
            }
            self.display_changed();
        } else {
            self.retry_screen =
                (!preferred && selected.is_some()).then_some(now + Duration::from_secs(2));
        }
        self.screen = selected.cloned();
    }

    fn position(&mut self) -> bool {
        let Some(view) = &self.view else { return false };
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
            self.ui.reset_scroll();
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
        let bounds = absolute(screen.work, art.placement(&g, phase));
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

    pub fn tick(&mut self, app: &AppHandle, notified: bool, toggle: bool) -> u32 {
        let now = Instant::now();
        let rt = app.state::<Runtime>();
        let bar = app.state::<super::Bar>();
        let bridge = &bar.island_web;
        let epoch = batteryhub::screen::epoch();
        let paused = batteryhub::screen::paused();
        let reset = self.sync_session(epoch, paused, rt.initial_feeds.load(Ordering::Acquire));
        if reset {
            bridge.hide(app, false);
        }
        if paused {
            // The first normal inventory refresh after resume will rebuild
            // the baseline. Never play a locked session's queue on unlock.
            let _m = rt.guard();
            bar.island_notices
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            *bar.island_links.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
            drop(_m);
            return u32::MAX;
        }
        let refreshed = reset
            || notified
            || !self.initialized
            || self.starting_until.is_some_and(|end| now >= end);
        if refreshed {
            self.refresh(&rt, &bar, now)
        }
        let Some(view) = &self.view else {
            bridge.hide(app, false);
            return u32::MAX;
        };
        let transient = view.transient();
        let duration = view.config.duration_sec;
        let startup_wait = self.starting_until.map_or(u32::MAX, |end| {
            end.saturating_duration_since(now).as_millis().max(1) as u32
        });
        if transient
            && !toggle
            && !self.ui.pulsing()
            && !self.ui.open
            && self.surface.is_none()
            && self.changes.is_empty()
        {
            // A later shortcut can arrive without a new inventory event.
            // Refit to the current row count before opening it.
            self.geometry = None;
            self.reset_interaction();
            bridge.hide(app, true);
            return startup_wait;
        }
        self.select_screen(now, || screens::list(false));
        if self.geometry.is_none() {
            // A reconfigured island must not inherit hits from the previous
            // position, even if the new work area has the same dimensions.
            bridge.invalidate();
        }
        if self.geometry.is_none() || self.screen.is_none() || notified {
            self.animate = self.view.as_ref().is_some_and(|v| motion(&v.motion));
            if !self.position() {
                bridge.hide(app, false);
                self.display_changed();
                return 1000;
            }
        }
        self.web_input(bridge, now);
        let due = self.check.is_none_or(|at| now >= at);
        if due && self.ui.inside && bridge.pointer_left() {
            // A leave event can race a telemetry update and carry an older
            // ticket. Verify the committed HWND on the existing check only.
            self.pointer_left(now);
        }
        if due
            || self.pending.is_some()
            || self.ui.wheel_page.is_some()
            || toggle
            || (self.surface.is_none() && self.ui.pulsing() && !bridge.presenting())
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
            bridge.hide(app, false);
            if self.surface.is_some() || self.ui.pulsing() || self.ui.open || self.ui.inside {
                self.close()
            }
            return delay;
        }
        let renderer = bridge.available(app);
        // Motion owns web transitions. Also show the very first native frame
        // immediately if a short alert or a hotkey beats WebView startup.
        let animate = self.animate;
        if renderer != Some(false) && self.surface.is_none() {
            self.animate = false;
        }
        let was_open = self.ui.open;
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
            if !cursor().is_some_and(|point| s.rect.contains(point)) {
                self.hover(None);
                self.pointer_left(now);
            } else {
                self.tracking = s.track_leave();
            }
        }
        if self.ui.crossing {
            let path = self.edge_path();
            self.ui.check_crossing(now, || {
                path.is_some_and(|(r, _)| cursor().is_some_and(|p| r.contains(p)))
            });
        }
        let (phase, mut transition) = self.advance(now);
        self.animate = animate;
        if phase == 0.
            && (was_open || self.phase.is_some_and(|p| p > 0.))
            && self.edge_path().is_some()
            && let (Some(screen), Some(g)) = (&self.screen, self.geometry)
        {
            let tab = absolute(screen.work, g.compact);
            self.ui
                .settle_close(now, || cursor().is_some_and(|p| tab.contains(p)));
            if !self.ui.inside {
                self.tracking = false;
            }
        }
        // A stationary pointer may get no leave when the WebView changes
        // tickets or the native window jumps straight to its final bounds.
        if !was_open
            && self.ui.open
            && self.ui.inside
            && self.edge_path().is_some_and(|(path, panel)| {
                cursor().is_some_and(|p| path.contains(p) && !panel.contains(p))
            })
        {
            transition = transition.min(self.ui.leave_edge(now));
        }
        // Keep the narrower status layer until the transition reaches the
        // panel. Dropping it on the first hover frame jumps to normal width.
        let opening_status = phase < 1. && self.pulse.as_ref().is_some_and(Pulse::status_only);
        if (phase == 0. && !self.ui.pulsing()) || (self.ui.open && !opening_status) {
            if phase == 0. {
                self.page = 0
            }
            if let Some(view) = &mut self.view
                && std::mem::take(&mut view.welcome)
            {
                self.art = None;
            }
            if self.pulse.take().is_some() {
                self.art = None;
                self.alert = None
            }
        }
        let active = self.ui.open || self.ui.pulsing() || phase > 0.;
        if use_native(renderer, self.surface.is_some(), active) {
            if !self.paint(phase) {
                self.display_changed();
                return delay;
            }
        } else {
            if self.surface.take().is_some() {
                // A held mouse button belongs to the outgoing HWND. Keep
                // deliberate close suppression across the handoff.
                self.ui.cancel_press();
                self.tracking = false;
                self.art = None;
                self.phase = None;
            }
            if renderer.is_none() {
                return delay.min(transition).min(startup_wait);
            }
            self.show_web(app, bridge, refreshed);
        }
        if transient && phase == 0. && !self.ui.pulsing() && !self.ui.open {
            return startup_wait;
        }
        let retry = if self.surface.is_some() && self.ui.inside && !self.tracking {
            100
        } else {
            u32::MAX
        };
        delay.min(transition).min(retry).min(startup_wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_motion_stops_an_opening_panel_and_restores_the_saved_preference() {
        let mut m = batteryhub::monitor::Monitor::default();
        m.demo = true;
        m.settings.island.enabled = true;
        m.settings.game_hide = false;
        m.settings.motion = "full".into();
        let rt = crate::desktop::desktop_runtime(m, false);
        let bar = super::super::Bar::default();
        let mut island = Island::default();
        let now = Instant::now();
        island.refresh(&rt, &bar, now);
        island.ui.set_open(now, true, island.animate);
        let during = now + Duration::from_millis(50);
        assert!(island.advance(during).0 < 1.);

        rt.game_active.store(true, Ordering::Release);
        island.refresh(&rt, &bar, during);
        assert_eq!(island.advance(during), (1., u32::MAX));
        assert!(!motion(&island.view.as_ref().unwrap().motion));
        assert_eq!(rt.guard().settings.motion, "full");

        rt.game_active.store(false, Ordering::Release);
        island.refresh(&rt, &bar, during);
        assert!(island.animate);
        assert!(island.ui.open);

        rt.game_active.store(true, Ordering::Release);
        for (saved, effective) in [("auto", "reduced"), ("reduced", "reduced"), ("off", "off")] {
            rt.guard().settings.motion = saved.into();
            island.refresh(&rt, &bar, during);
            assert_eq!(island.view.as_ref().unwrap().motion, effective);
            assert!(!island.animate);
        }
    }

    #[test]
    fn a_complete_sleep_cycle_between_ticks_cancels_old_input_and_deadlines() {
        let now = Instant::now();
        let mut island = Island {
            initialized: true,
            tracking: true,
            pending: Some(Hit::Settings),
            page: 2,
            ..Default::default()
        };
        assert!(!island.sync_session(64, false, 0));
        island.ui.toggle_keyboard(now, 4, false);
        assert!(!island.sync_session(64, false, 0));
        assert!(island.ui.open && island.pending.is_some());
        assert!(island.sync_session(128, false, 3));
        assert!(island.initialized && !island.tracking);
        assert!(island.pending.is_none());
        assert_eq!(island.pending_feeds, 3);
        assert_eq!(island.page, 0);
        assert_eq!(island.advance(now), (0., u32::MAX));
        island.ui.show(now, now + Duration::from_secs(2), false);
        assert!(island.sync_session(161, true, 0));
        assert!(island.sync_session(192, false, 0));
        assert!(!island.ui.pulsing());
    }

    #[test]
    fn a_hidden_conditional_island_forgets_pending_hover_and_activation() {
        for mode in ["charging", "low"] {
            let mut m = batteryhub::monitor::Monitor::default();
            m.demo = true;
            m.devices = batteryhub::demo();
            m.devices.truncate(1);
            m.settings.island.enabled = true;
            m.settings.island.visibility = mode.into();
            m.settings.island.on_charge = false;
            m.settings.island.on_low = false;
            let d = &mut m.devices[0];
            d.batteries.clear();
            d.connected = true;
            d.asleep = false;
            d.charging = mode == "charging";
            d.percent = if d.charging { 65 } else { 3 };
            let rt = crate::desktop::desktop_runtime(m, false);
            let bar = super::super::Bar::default();
            let mut island = Island::default();
            let now = Instant::now();
            island.refresh(&rt, &bar, now);
            assert!(!island.view.as_ref().unwrap().transient());
            island.geometry = Geometry::fit(&rt.guard().settings.island, 1, 96, 1920, 1040);
            island.ui.enter(now, Some(150));
            island.pending = Some(Hit::Toggle);
            island.tracking = true;
            {
                let mut m = rt.guard();
                m.devices[0].charging = false;
                m.devices[0].percent = 65;
            }
            island.refresh(&rt, &bar, now);
            assert!(island.view.as_ref().unwrap().transient());
            assert!(island.geometry.is_none());
            assert!(!island.tracking && !island.ui.inside && island.pending.is_none());
            assert_eq!(island.advance(now + Duration::from_secs(1)), (0., u32::MAX));
        }
    }

    #[test]
    fn cold_start_shows_short_notices_and_shortcuts_without_a_mid_frame_handoff() {
        let now = Instant::now();
        for shortcut in [false, true] {
            let mut island = Island::default();
            assert!(!use_native(None, false, false));
            if shortcut {
                island.ui.toggle_keyboard(now, 2, false);
            } else {
                island.ui.show(now, now + Duration::from_secs(2), true);
            }
            let (phase, delay) = island.advance(now);
            assert_eq!(phase, if shortcut { 1. } else { 0.5 });
            assert_eq!(delay, 2000);
            assert!(use_native(None, false, phase > 0.));
            let (phase, _) = island.advance(now + Duration::from_secs(1));
            assert!(use_native(Some(true), true, phase > 0.));
            assert!(!use_native(Some(true), false, phase > 0.));
            let (phase, _) = island.advance(now + Duration::from_secs(2));
            assert!(!use_native(Some(true), true, phase > 0.));
            assert!(use_native(Some(false), true, false));
        }
    }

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
    fn an_inset_panel_protects_its_tab_and_opening_path_on_the_selected_monitor() {
        let work = Bounds {
            x: -2512,
            y: -720,
            w: 2512,
            h: 1440,
        };
        let mut m = batteryhub::monitor::Monitor::default();
        m.settings.island.visibility = "edge".into();
        m.settings.island.edge_inset = 64;
        for edge in ["top", "bottom", "left", "right"] {
            m.settings.island.edge = edge.into();
            for (dpi, offset) in [(96, 0), (144, 50), (192, 100)] {
                m.settings.island.offset = offset;
                let mut bar = Island {
                    view: Some(Content::capture(&m, "en")),
                    screen: Some(Screen {
                        id: "DP-left".into(),
                        name: "DISPLAY3".into(),
                        primary: false,
                        area: Bounds {
                            x: -2560,
                            w: 2560,
                            ..work
                        },
                        work,
                        dpi,
                        host: None,
                    }),
                    ..Default::default()
                };
                assert!(bar.position());
                let g = bar.geometry.unwrap();
                let (path, panel) = bar.edge_path().unwrap();
                let tab = absolute(work, g.compact);
                assert!(!panel.overlaps(tab) && panel.overlaps(path));
                let (x, y) = g.compact.center();
                assert!(path.contains(POINT {
                    x: x + work.x,
                    y: y + work.y
                }));
                assert!(!bar.covered_by_game(Some(Bounds { x: 0, ..work }), || true));
                for frame in 0..=20 {
                    let r = absolute(work, g.at(frame as f32 / 20.));
                    let point = Bounds {
                        x: r.x + r.w / 2,
                        y: r.y + r.h / 2,
                        w: 1,
                        h: 1,
                    };
                    assert!(bar.covered_by_game(Some(point), || false));
                }
                let now = Instant::now();
                bar.ui.enter(now, Some(0));
                bar.ui.update(now, false);
                bar.pointer_left(now);
                assert!(bar.ui.crossing);
                bar.metrics_changed();
                assert!(!bar.ui.crossing);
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
        let mut island = Island {
            view: Some(Content::capture(&m, "en")),
            ..Default::default()
        };
        let now = Instant::now();
        island.select_screen(now, || vec![base.clone()]);
        assert!(island.position());
        assert_eq!(island.screen.as_ref(), Some(&base));
        island.pending = Some(Hit::Toggle);
        island.select_screen(now + Duration::from_secs(1), || panic!("too early"));
        let restored = Screen {
            name: "DISPLAY5".into(),
            dpi: 168,
            ..left.clone()
        };
        island.select_screen(now + Duration::from_secs(2), || {
            vec![base.clone(), restored.clone()]
        });
        assert_eq!(island.screen.as_ref(), Some(&restored));
        assert!(island.geometry.is_none() && island.pending.is_none());
        assert!(island.position());
        let view = island.view.as_ref().unwrap();
        assert_eq!(
            island.geometry,
            Geometry::fit(&view.config, view.len(), 168, 2512, 1440)
        );
        island.display_changed();
        island.select_screen(now, || vec![base.clone()]);
        island.select_screen(now + Duration::from_secs(2), || vec![base.clone()]);
        island.select_screen(now + Duration::from_secs(60), || panic!("no more retries"));
        assert_eq!(island.screen.as_ref(), Some(&base));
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
