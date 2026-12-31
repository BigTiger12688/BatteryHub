//! The game overlay shares only a GUI thread with taskbar devices. It stays
//! top-level, never attaches to a game or changes the foreground application.
pub(super) mod game_bar;
mod layout;
mod placement;
mod policy;
mod surface;
use super::shortcuts::{DesktopKeys, Hotkey};
use super::{Badge, Bar, Bounds, Runtime, Screen, screens};
use batteryhub::{
    alerts::Severity,
    monitor::{GameOverlay, Monitor},
};
use layout::Frame;
use placement::Placement;
use policy::{Action, Content, Policy};
use std::{
    sync::{Mutex, atomic::Ordering},
    time::{Duration, Instant},
};
use surface::Surface;
use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::{
    Foundation::POINT,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::*,
    },
};

#[derive(Default, serde::Serialize, PartialEq, Eq)]
struct Status {
    game_bar: bool,
    game_bar_edge: bool,
    strip_pinned: bool,
    click_through: Option<bool>,
    positioning: bool,
    visible: bool,
    preview: bool,
    strip_preview: bool,
    editing: bool,
    edge: bool,
    suppressed: bool,
    hotkey: bool,
    conflict: bool,
    display: Option<usize>,
    edge_displays: Vec<usize>,
    edge_fallback: bool,
    fallback: bool,
    shown: usize,
    total: usize,
    failed: bool,
}

#[derive(Default)]
pub(super) struct Shared {
    opening: std::sync::atomic::AtomicU8,
    command: Mutex<Option<Action>>,
    state: Mutex<Status>,
}

const OPEN_HUD: u8 = 1;
const OPEN_STRIP: u8 = 2;

impl Shared {
    pub fn open_widget(&self, strip: bool) {
        self.opening
            .fetch_or(if strip { OPEN_STRIP } else { OPEN_HUD }, Ordering::Release);
    }

    pub fn request(&self, s: &str) -> Result<(), String> {
        let action = match s {
            "preview" => Action::Preview,
            "place" => Action::Place,
            "signal" | "signal-critical" => Action::TestEdge(Severity::Critical),
            "signal-low" => Action::TestEdge(Severity::Low),
            "signal-emergency" => Action::TestEdge(Severity::Emergency),
            "cancel" => Action::Cancel,
            "retry" => Action::Retry,
            _ => return Err("invalid overlay action".into()),
        };
        *self.command.lock().unwrap_or_else(|e| e.into_inner()) = Some(action);
        Ok(())
    }

    pub fn needed(&self, app: &AppHandle) -> bool {
        if self
            .command
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
        {
            return true;
        }
        let rt = app.state::<Runtime>();
        let m = rt.guard();
        let c = &m.settings.game_overlay;
        self.opening.load(Ordering::Acquire) != 0
            || c.watches_game_bar()
            || (rt.game_active.load(Ordering::Acquire) && (c.enabled || c.edge))
    }

    pub fn status(&self) -> serde_json::Value {
        serde_json::json!(&*self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn publish(&self, app: &AppHandle, status: Status) {
        let mut old = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if *old != status {
            *old = status;
            drop(old);
            let _ = app.emit_to("main", "changed", ());
        }
    }
}

pub(super) fn badges(m: &Monitor) -> Vec<Badge> {
    let palette = crate::shell_tray::dock::GamePalette::resolve(&m.settings);
    // Keep HUD tiles stable across skipped polls. Edge warnings below use
    // only actual reports from the monitor.
    m.visible()
        .map(batteryhub::Device::presentation)
        .filter(|d| d.live() && m.settings.game_overlay.includes(&d.key))
        .map(|d| Badge::game(d, m, palette))
        .collect()
}

fn warnings(m: &Monitor) -> impl Iterator<Item = Severity> + '_ {
    let s = &m.settings;
    m.visible()
        .filter(|d| {
            s.low_alerts
                && s.game_overlay.edge_includes(&d.key)
                && s.devices
                    .get(&d.key)
                    .is_none_or(|p| p.levels != Some([0; 3]))
        })
        .map(|d| d.low_severity(s.display_levels(&d.key)))
        .filter(|level| *level != Severity::Normal)
}

pub(super) fn preview(
    config: GameOverlay,
    badges: Vec<Badge>,
    dpi: u32,
    width: u32,
    signal: Option<Severity>,
) -> Vec<u8> {
    // A card can be much narrower than the display. Wrap at the same
    // boundary as the live HUD and let the card scroll its native image.
    let dpi = dpi.clamp(96, 768);
    let fallback = Bounds {
        w: width.clamp(128, 4096) as i32,
        h: 4096,
        ..Default::default()
    };
    let backend = if signal.is_some() {
        &config.edge_backend
    } else {
        &config.backend
    };
    if backend == "gamebar" {
        return game_bar::preview(&config, &badges, dpi, fallback, signal);
    }
    // The settings window and the foreground game can have different DPIs.
    // Use one output for both the pixel scale and wrapping boundary.
    let outputs = screens::list(false);
    let monitor = if config.backend == "desktop" {
        config.monitor.as_str()
    } else {
        ""
    };
    let front = monitor.is_empty().then(foreground).flatten();
    let (dpi, area) = if signal.is_some() {
        let (hud, _) = target(&outputs, monitor, front);
        let (targets, _) = edge_targets(&outputs, config.edge_monitors.as_deref(), hud);
        targets.first().map(|&i| (outputs[i].dpi, outputs[i].area))
    } else {
        preview_target(&outputs, monitor, front)
    }
    .unwrap_or((dpi, fallback));
    preview_on(&config, &badges, dpi, area, signal)
}

fn preview_target(
    outputs: &[Screen],
    monitor: &str,
    front: Option<Bounds>,
) -> Option<(u32, Bounds)> {
    let (index, _) = target(outputs, monitor, front);
    outputs.get(index).map(|s| (s.dpi, s.area))
}

fn preview_on(
    config: &GameOverlay,
    badges: &[Badge],
    dpi: u32,
    area: Bounds,
    signal: Option<Severity>,
) -> Vec<u8> {
    let drawn = if let Some(level) = signal {
        Frame::signal(config, dpi, area, level)
    } else {
        Frame::build(config, badges, dpi, area, false)
    };
    let Some(frame) = drawn else {
        return vec![];
    };
    Badge::preview_pixels(frame.size.0, frame.size.1, &frame.draw())
}

fn foreground() -> Option<Bounds> {
    // SAFETY: read only monitor bounds. Neither the handle nor its title is retained.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        if let Some((_, covered)) = super::game::fullscreen_geometry(hwnd) {
            return Some(covered.into());
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        (!monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0)
            .then(|| info.rcMonitor.into())
    }
}

fn target(screens: &[Screen], monitor: &str, front: Option<Bounds>) -> (usize, bool) {
    let found = screens.iter().position(|s| {
        if monitor.is_empty() {
            Some(s.area) == front
        } else {
            s.matches(monitor)
        }
    });
    (
        found
            .or_else(|| screens.iter().position(|s| s.primary))
            .unwrap_or(0),
        found.is_none() && !monitor.is_empty(),
    )
}

// Preserve a disconnected selection and resolve it against a fresh snapshot.
fn edge_targets(screens: &[Screen], ids: Option<&[String]>, hud: usize) -> (Vec<usize>, bool) {
    if screens.is_empty() {
        return (vec![], false);
    }
    let Some(ids) = ids else {
        return (vec![hud], false);
    };
    let indexes: Vec<_> = screens
        .iter()
        .enumerate()
        .filter_map(|(i, s)| (ids.is_empty() || ids.iter().any(|id| s.matches(id))).then_some(i))
        .collect();
    if indexes.is_empty() {
        (vec![target(screens, "", None).0], true)
    } else {
        (indexes, false)
    }
}

struct Drag {
    grab: (f64, f64),
    origin: String,
    release: Option<POINT>,
}

impl Drag {
    // Always re-read Windows on release. DPI changes on the same monitor
    // are fine. A different output under the pointer must not silently
    // become the user's saved display, even if it reused the same index.
    fn same_target(&self, before: &[Screen], after: &[Screen], point: POINT) -> bool {
        if !after.iter().any(|s| s.id == self.origin) {
            return false;
        }
        let under = |screens: &[Screen]| screens.iter().position(|s| s.area.contains(point));
        match (under(before), under(after)) {
            (Some(old), Some(new)) => before[old].id == after[new].id,
            (None, None) => true, // A drag can cross gaps in the virtual desktop.
            _ => false,
        }
    }
}

// WM_HOTKEY can be delivered ahead of more than one posted copy. Retain
// only recent, unmatched presses of the already registered HUD chord.
// No key codes or unrelated input are stored.
#[derive(Default)]
struct KeyDelivery([Option<(bool, u32)>; 8]);
impl KeyDelivery {
    fn accept(&mut self, backup: bool, time: u32) -> bool {
        // Compare input timestamps, not dispatch time. Pair the closest
        // companion once, including across the Windows millisecond wrap.
        let pending = self
            .0
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let (other, at) = (*slot)?;
                let distance = (time.wrapping_sub(at) as i32).unsigned_abs();
                (backup != other && distance <= 50).then_some((distance, index))
            })
            .min();
        if let Some((_, index)) = pending {
            self.0[index] = None;
            return false;
        }
        self.0.rotate_right(1);
        self.0[0] = Some((backup, time));
        true
    }
}

#[derive(Default)]
pub(super) struct Overlay {
    game_bar: game_bar::Publisher,
    strip: game_bar::Publisher,
    strip_route: game_bar::Route,
    route: game_bar::Route,
    hud_placement: Placement,
    strip_placement: Placement,
    probe_until: Option<Instant>,
    window: Option<Surface>,
    edge_windows: std::collections::HashMap<String, Surface>,
    hotkey: Hotkey,
    delivery: KeyDelivery,
    policy: Policy,
    config: GameOverlay,
    active: bool,
    keys_enabled: bool,
    initialized: bool,
    screens: Vec<Screen>,
    display: usize,
    tiles: Vec<Badge>,
    signal: Severity,
    drag: Option<Drag>,
    changed: bool,
    next: Option<Instant>,
    scanned: Option<Instant>,
}

impl Overlay {
    pub fn foreground_changed(&mut self) {
        // Win+G can cause a foreground event before its widget is activated.
        // Recheck after the shell has created the view. Never query a device.
        if self.config.watches_game_bar() && !self.active {
            self.probe_until
                .get_or_insert(Instant::now() + Duration::from_millis(700));
        }
    }
    pub fn testing(&self) -> bool {
        self.policy.testing()
    }

    pub fn display_changed(&mut self) {
        // A broadcast can arrive via the controller, not the HUD's HWND.
        // Never transfer an interactive placement or a sample to a fallback
        // screen. Real game activity and held shortcuts survive the change.
        self.cancel();
        self.metrics_changed();
    }

    pub fn metrics_changed(&mut self) {
        self.scanned = None;
        self.changed = true;
        // Windows may have moved our HWNDs even if a fast reconnect restores
        // the same monitor list. Retain the grab rectangle mid-drag.
        for surface in self
            .window
            .iter_mut()
            .filter(|_| self.drag.is_none())
            .chain(self.edge_windows.values_mut())
        {
            surface.rect = Bounds::default();
        }
    }

    pub fn handle(&mut self, msg: &MSG) -> bool {
        let backup = msg.message == super::GAME_CHORD && msg.hwnd.is_null();
        if backup || self.hotkey.matches(msg) {
            if backup && (!self.hotkey.bound() || msg.lParam != self.hotkey.chord() as isize) {
                return true;
            }
            let time = if backup { msg.wParam as u32 } else { msg.time };
            if !self.delivery.accept(backup, time) {
                return true;
            }
            self.policy.key(&self.config, Instant::now());
            self.drag = None;
            self.changed = true;
            return true;
        }
        let Some(w) = self.window.as_ref().filter(|w| w.handle == msg.hwnd) else {
            return false;
        };
        if matches!(msg.message, WM_DISPLAYCHANGE) {
            self.scanned = None;
            self.cancel();
            return false;
        }
        if !w.interactive || !self.policy.editing() {
            return false;
        }
        match msg.message {
            WM_LBUTTONDOWN if self.drag.is_none() => {
                let Some(origin) = self.screens.get(self.display) else {
                    return true;
                };
                let r = w.rect;
                self.drag = Some(Drag {
                    grab: (
                        f64::from(msg.pt.x - r.x) / f64::from(r.w.max(1)),
                        f64::from(msg.pt.y - r.y) / f64::from(r.h.max(1)),
                    ),
                    origin: origin.id.clone(),
                    release: None,
                });
            }
            WM_LBUTTONUP => {
                if let Some(d) = &mut self.drag {
                    d.release = Some(msg.pt);
                }
            }
            WM_RBUTTONDOWN => self.cancel(),
            _ => return false,
        }
        true
    }

    fn cancel(&mut self) {
        self.policy.request(Action::Cancel, Instant::now());
        self.drag = None;
        self.changed = true;
    }

    fn sync_preview(&mut self, next: &GameOverlay, command: Option<Action>, now: Instant) {
        // On cold start the stored output may differ from GameOverlay::default().
        // There was no previous backend to cancel a first explicit trial on.
        let old = if self.initialized { &self.config } else { next };
        let disabled = if self.policy.testing_strip() {
            old.edge && !next.edge
        } else {
            old.enabled && !next.enabled
        };
        if disabled && matches!(command, None | Some(Action::Retry)) {
            self.policy.request(Action::Cancel, now);
        }
        if next.backend != "gamebar" || (old.enabled && !next.enabled) {
            self.hud_placement.cancel();
        }
        if next.edge_backend != "gamebar" || (old.edge && !next.edge) {
            self.strip_placement.cancel();
        }
        self.policy.switch_output(old, next);
    }

    fn abandon_preview(&mut self, active: bool) {
        // A placement or sample can fail during a display-mode change.
        // The periodic paint path reuses these values without consulting
        // the policy. Never let it resurrect a sample as a real warning.
        self.cancel();
        self.tiles.clear();
        self.signal = Severity::Normal;
        self.scanned = None;
        self.next = None;
        self.changed =
            (active || self.config.watches_game_bar()) && (self.config.enabled || self.config.edge);
    }

    fn drag_to(&mut self, app: &AppHandle) -> bool {
        let Some(drag) = self.drag.as_ref() else {
            return false;
        };
        let mut point = drag.release.unwrap_or_default();
        let down = if drag.release.is_some() {
            false
        } else {
            // SAFETY: the primary button can be released over a different app.
            unsafe {
                if GetCursorPos(&mut point) == 0 {
                    return false;
                }
                let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                    VK_RBUTTON
                } else {
                    VK_LBUTTON
                };
                GetAsyncKeyState(key as i32) < 0
            }
        };
        let refresh = self.scanned.is_none() || !down;
        if refresh {
            let next = screens::list(false);
            let valid = drag.same_target(&self.screens, &next, point);
            self.screens = next;
            self.scanned = Some(Instant::now());
            if !valid {
                return false;
            }
        }
        let Some(index) = self.screens.iter().position(|s| s.area.contains(point)) else {
            return down;
        };
        let s = &self.screens[index];
        let Some(window) = &mut self.window else {
            return false;
        };
        let mut size = (window.rect.w, window.rect.h);
        let new_frame = if refresh || index != self.display {
            let Some(frame) = Frame::build(&self.config, &self.tiles, s.dpi, s.area, true) else {
                return false;
            };
            size = frame.size;
            Some(frame)
        } else {
            None
        };
        let (x, y) = layout::drop_at(s.area, size, drag.grab, point);
        let rect = layout::place(s.area, size, x, y);
        let placed = if let Some(frame) = new_frame {
            window.update(frame, rect, self.config.opacity.max(70))
        } else {
            window.move_to(rect)
        };
        if !placed {
            return false;
        }
        self.display = index;
        if down {
            return true;
        }
        let rt = app.state::<Runtime>();
        let mut m = rt.guard();
        let c = &mut m.settings.game_overlay;
        // Don't overwrite a newer change made from another view during a drag.
        if *c == self.config {
            c.x = x;
            c.y = y;
            if s.id != drag.origin || (!c.monitor.is_empty() && !s.matches(&c.monitor)) {
                c.monitor = s.id.clone();
            }
            m.persist(true);
            let error = m.error.clone();
            drop(m);
            if let Some(error) = error {
                let _ = app.emit_to("main", "notice", error);
            }
            let _ = app.emit("changed", ());
        }
        false
    }

    fn needs_widget_displays(&self) -> bool {
        // An idle or shortcut-only pin needs a heartbeat, not a display scan.
        // First frames are acknowledged on a later tick, after attachment.
        (self.config.backend == "gamebar" && self.route.connected && !self.tiles.is_empty())
            || (self.config.edge_backend == "gamebar"
                && self.strip_route.connected
                && self.signal != Severity::Normal)
    }

    fn click_through(&self) -> Option<bool> {
        // The two readers sample one global switch asynchronously. Never
        // promise that clicks pass through while either reports otherwise.
        match (self.route.click_through, self.strip_route.click_through) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (hud, strip) => hud.or(strip),
        }
    }

    fn active_widgets(&self, now: Instant) -> (bool, bool) {
        let c = &self.config;
        (
            c.backend == "gamebar" && (c.enabled || self.hud_placement.requested(now)),
            c.edge_backend == "gamebar"
                && (c.edge || self.policy.testing_strip() || self.strip_placement.requested(now)),
        )
    }

    // During an exclusive-mode switch Windows may briefly return no
    // monitors. Retry on an ordinary tick without running a tight scan loop.
    fn refresh_screens(&mut self, now: Instant, read: impl FnOnce() -> Vec<Screen>) {
        let interval = if self.screens.is_empty() {
            Duration::from_millis(500)
        } else {
            Duration::from_secs(10)
        };
        if self
            .scanned
            .is_some_and(|last| now.saturating_duration_since(last) < interval)
        {
            return;
        }
        let next = read();
        // A widget and a desktop window can share the same scan. An output
        // number can change before the queued display notification arrives.
        self.display = self
            .screens
            .get(self.display)
            .and_then(|old| next.iter().position(|s| s.id == old.id))
            .unwrap_or(0);
        self.scanned = Some(now);
        self.screens = next;
        if self.screens.is_empty() {
            self.window = None;
            self.edge_windows.clear();
        }
    }

    fn share(&mut self, app: &AppHandle, now: Instant, refresh: bool) {
        let (hud, strip) = self.active_widgets(now);
        let need_displays = (hud || strip) && self.needs_widget_displays();
        if need_displays {
            self.refresh_screens(now, || screens::list(false));
        }
        // A settings refresh can still discover an inactive pin so users
        // can try the strip before enabling it. Never let the other output's
        // heartbeat bind, publish or refresh a disabled widget.
        if strip || refresh || self.strip_placement.waiting() {
            self.strip_route = self.strip.send(
                game_bar::Output {
                    config: &self.config,
                    strip: true,
                    tiles: &[],
                    level: self.signal,
                    screens: &self.screens,
                },
                game_bar::Transfer::for_tick(strip, refresh),
                Vec::new,
            );
            self.strip_placement
                .observe(now, self.strip_route.positioning);
        }
        if hud || refresh || self.hud_placement.waiting() {
            let out = game_bar::Output {
                config: &self.config,
                strip: false,
                tiles: &self.tiles,
                level: Severity::Normal,
                screens: &self.screens,
            };
            self.route =
                self.game_bar
                    .send(out, game_bar::Transfer::for_tick(hud, refresh), || {
                        // An explicit placement can use live readings on the desktop.
                        // Never query hardware or show sample data there.
                        let rt = app.state::<Runtime>();
                        let m = rt.guard();
                        badges(&m)
                    });
            self.hud_placement.observe(now, self.route.positioning);
        }
    }

    fn paint(&mut self, status: &mut Status, now: Instant) -> bool {
        let pinned_hud = self.config.backend == "gamebar";
        let pinned_strip = self.config.edge_backend == "gamebar";
        if pinned_hud {
            self.window = None;
            if self.route.visible {
                status.game_bar = true;
                status.display = self
                    .route
                    .display
                    .and_then(|i| self.screens.get(i).map(|s| s.number(i)));
                status.shown = self.route.count;
                status.visible = true;
            }
        }
        if pinned_strip {
            self.edge_windows.clear();
            if self.strip_route.visible {
                status.game_bar_edge = true;
                status.edge = true;
                status.visible = true;
                if let Some(i) = self.strip_route.display
                    && let Some(screen) = self.screens.get(i)
                {
                    status.edge_displays.push(screen.number(i));
                }
            }
        }
        if self.signal == Severity::Normal {
            self.edge_windows.clear();
        }
        // Each desktop surface only runs if explicitly selected, never as
        // fallback for a missing pin, including while a sample is in flight.
        if (pinned_hud || self.tiles.is_empty())
            && (pinned_strip || self.signal == Severity::Normal)
        {
            self.window = None;
            return pinned_hud || pinned_strip;
        }
        let pin = self.policy.editing() && self.window.as_ref().is_some_and(|w| w.interactive);
        let pinned = pin
            .then(|| self.screens.get(self.display).map(|s| s.id.clone()))
            .flatten();
        self.refresh_screens(now, || screens::list(false));
        let selected = if pinned_hud {
            ""
        } else {
            pinned.as_deref().unwrap_or(&self.config.monitor)
        };
        let front = if selected.is_empty() {
            foreground()
        } else {
            None
        };
        let (index, fallback) = target(&self.screens, selected, front);
        let Some(s) = self.screens.get(index) else {
            return false;
        };
        self.display = index;
        if !pinned_hud {
            status.display = Some(s.number(index));
            status.fallback = fallback;
        }
        // Resolve and draw each signal at its actual physical origin and DPI.
        if !pinned_strip && self.signal != Severity::Normal {
            let (outputs, missing) =
                edge_targets(&self.screens, self.config.edge_monitors.as_deref(), index);
            status.edge_fallback = missing || (self.config.edge_monitors.is_none() && fallback);
            self.edge_windows
                .retain(|id, _| outputs.iter().any(|&i| &self.screens[i].id == id));
            for i in outputs {
                let output = &self.screens[i];
                let Some(edge) = Frame::signal(&self.config, output.dpi, output.area, self.signal)
                else {
                    self.edge_windows.remove(&output.id);
                    status.failed = true;
                    continue;
                };
                let rect = layout::place_signal(output.area, edge.size, &self.config);
                if !self.edge_windows.contains_key(&output.id)
                    && let Some(window) = Surface::create(false)
                {
                    self.edge_windows.insert(output.id.clone(), window);
                }
                if self
                    .edge_windows
                    .get_mut(&output.id)
                    .is_some_and(|w| w.update(edge, rect, 100))
                {
                    status.edge_displays.push(output.number(i));
                } else {
                    self.edge_windows.remove(&output.id);
                    status.failed = true;
                }
            }
            status.edge = !status.edge_displays.is_empty();
            status.visible |= status.edge;
        }
        if pinned_hud || self.tiles.is_empty() {
            self.window = None;
            return status.visible;
        }
        let editing = self.policy.editing();
        let strip = self.edge_windows.get(&s.id).map(|edge| edge.rect);
        let Some((frame, rect)) =
            Frame::hud(&self.config, &self.tiles, s.dpi, s.area, editing, strip)
        else {
            self.window = None;
            return false;
        };
        if self
            .window
            .as_ref()
            .is_none_or(|w| w.interactive != editing)
        {
            self.window = Surface::create(editing);
        }
        let Some(w) = &mut self.window else {
            return false;
        };
        let shown = frame.count();
        let opacity = if editing {
            self.config.opacity.max(70)
        } else {
            self.config.opacity
        };
        if !w.update(frame, rect, opacity) {
            self.window = None;
            return false;
        }
        status.visible = true;
        status.shown = shown;
        true
    }

    pub fn tick(&mut self, app: &AppHandle, notified: bool, keys: &mut DesktopKeys) -> u32 {
        let bar = app.state::<Bar>();
        let shared = &bar.hud;
        let now = Instant::now();
        let opening = shared.opening.swap(0, Ordering::AcqRel);
        if opening & OPEN_HUD != 0 {
            self.hud_placement.begin(now);
        }
        if opening & OPEN_STRIP != 0 {
            self.strip_placement.begin(now);
        }
        self.changed |= opening != 0;
        let command = shared
            .command
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(action) = command {
            self.policy.request(action, now);
            self.drag = None;
            self.scanned = None;
            self.changed = true;
        }
        self.changed |= self.policy.poll_release(now, || self.hotkey.key_down());
        if self.policy.expire(now) {
            self.drag = None;
            self.changed = true;
        }
        if self.policy.testing() {
            // Do not carry a sample warning or an interactive drag into the
            // game. Real readings and configured game shortcuts stay active.
            // SAFETY: Escape is checked only for explicit placement.
            if !surface::app_in_foreground()
                || (self.policy.editing() && unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } < 0)
            {
                self.cancel();
            }
        }
        if self.drag.is_some() && notified {
            let rt = app.state::<Runtime>();
            let m = rt.guard();
            // A live reading must not disrupt placement. A superseding edit
            // or mode change must release obsolete keys before desktop binds.
            if self.active != rt.game_active.load(Ordering::Acquire)
                || self.keys_enabled != m.settings.shortcuts_enabled
                || self.config != m.settings.game_overlay
            {
                self.cancel();
            }
        }
        if !self.policy.editing() && self.window.as_ref().is_some_and(|w| w.interactive) {
            // Release input before any subsequent layout or monitor work.
            self.window = None;
        }
        if self.drag.is_some() {
            if self.drag_to(app) {
                return 8;
            }
            self.cancel();
        }
        let refresh = !self.initialized || notified || self.changed;
        if refresh || self.next.is_some_and(|t| now >= t) {
            // A foreground move does not require reloading charts, designs or
            // device readings. Only monitor events or an explicit action do.
            if refresh {
                self.changed = false;
                let rt = app.state::<Runtime>();
                let m = rt.guard();
                let c = &m.settings.game_overlay;
                let active = rt.game_active.load(Ordering::Acquire);
                self.active = active;
                let keys_enabled = m.settings.shortcuts_enabled;
                self.keys_enabled = keys_enabled;
                if !keys_enabled
                    || !active
                    || !c.enabled
                    || self.config.mode != c.mode
                    || self.config.shortcut != c.shortcut
                {
                    self.policy.reset_key();
                }
                self.sync_preview(c, command, now);
                self.initialized = true;
                let changed_display =
                    self.config.backend != c.backend || self.config.monitor != c.monitor;
                let changed_edges = self.config.edge_backend != c.edge_backend
                    || self.config.edge_monitors != c.edge_monitors;
                let previous_signal = self.signal;
                self.config = c.clone();
                let content = self.policy.content(c, active);
                self.tiles = if content == Content::All || self.policy.persistent_widget(c) {
                    badges(&m)
                } else {
                    vec![]
                };
                self.policy.cancel_empty_preview(self.tiles.is_empty());
                self.signal = self
                    .policy
                    .signal(c, active, || warnings(&m).max().unwrap_or_default());
                drop(m);
                if changed_display
                    || changed_edges
                    || (previous_signal == Severity::Normal && self.signal != Severity::Normal)
                {
                    self.scanned = None;
                }
                if changed_display {
                    self.window = None;
                }
                if keys_enabled && active && self.config.enabled {
                    keys.release_hud_binding(self.config.shortcut.as_deref());
                }
                let old_chord = self.hotkey.chord();
                self.hotkey.update(
                    (keys_enabled && active && self.config.enabled).then_some(&self.config),
                    command == Some(Action::Retry),
                );
                if self.hotkey.chord() != old_chord {
                    self.delivery = KeyDelivery::default();
                    bar.game_chord.store(self.hotkey.chord(), Ordering::Release);
                }
            }
            let widget = self.config.backend == "gamebar" || self.config.edge_backend == "gamebar";
            let desktop = self.active || self.policy.testing();
            let show = desktop && (!self.tiles.is_empty() || self.signal != Severity::Normal);
            let watch_pin = self.config.watches_game_bar();
            self.share(app, now, refresh);
            let (hud, strip) = self.active_widgets(now);
            let connected = (hud && self.route.connected) || (strip && self.strip_route.connected);
            if !watch_pin || self.probe_until.is_some_and(|until| now >= until) {
                self.probe_until = None;
            }
            let mut status = Status {
                positioning: hud && self.route.positioning,
                strip_pinned: self.strip_route.connected && !self.strip_route.positioning,
                click_through: self.click_through(),
                hotkey: self.hotkey.bound(),
                conflict: self.hotkey.conflict(),
                suppressed: self.policy.suppressed,
                total: self.tiles.len(),
                ..Default::default()
            };
            if (widget || show) && !self.paint(&mut status, now) {
                status.failed = true;
            }
            self.next = if self.route.pending
                || self.strip_route.pending
                || self.probe_until.is_some()
                || self.hud_placement.waiting()
                || self.strip_placement.waiting()
            {
                Some(now + Duration::from_millis(250))
            } else if connected && !show {
                // Win+G can reopen the pinned widget without changing foreground.
                // Check only its shared control header. No hardware or monitor scan.
                Some(now + Duration::from_millis(500))
            } else if watch_pin && !show {
                // Game Bar can restore its pinned view without any focus event.
                Some(now + Duration::from_secs(2))
            } else {
                show.then_some(now + Duration::from_secs(1))
            };
            if !status.visible {
                self.window = None;
                self.edge_windows.clear();
            }
            let sample_live = if self.policy.testing_strip() {
                status.edge || status.strip_pinned
            } else {
                status.shown > 0
            };
            if self.policy.testing() && !sample_live {
                self.abandon_preview(app.state::<Runtime>().game_active.load(Ordering::Acquire));
            }
            status.preview = self.policy.testing();
            status.strip_preview = self.policy.testing_strip();
            status.editing = self.policy.editing();
            shared.publish(app, status);
            if self.changed {
                // Re-evaluate the real HUD once, even if nothing else wakes
                // this thread. Ordinary paint failures keep the 1 s cadence.
                return 1;
            }
        }
        let delay = self.next.map_or(u32::MAX, |t| {
            t.saturating_duration_since(now).as_millis().max(1) as u32
        });
        delay
            .min(self.policy.deadline_ms(now))
            .min(self.policy.input_wake_ms(now))
    }
}

#[cfg(test)]
pub(super) fn verify_game_window(m: &Monitor, screen: Screen) {
    // Run only on the private window test desktop. Deliver queue messages
    // locally without sending any keystrokes to the user's session.
    let mut hud = Overlay::default();
    hud.config.enabled = true;
    hud.config.shortcut = Some("Ctrl+Shift+B".into());
    hud.config.monitor = screen.id.clone();
    hud.screens = vec![screen];
    hud.scanned = Some(Instant::now());
    hud.hotkey.update(Some(&hud.config), false);
    // The live client can own Ctrl+Shift+B even on another desktop.
    // Check its conflict path, then exercise the same delivery with a free chord.
    let expected_chord = if hud.hotkey.conflict() {
        assert!(!hud.hotkey.bound());
        hud.config.shortcut = Some("Ctrl+Alt+Shift+F10".into());
        hud.hotkey.update(Some(&hud.config), false);
        (0x79 << 16) | 7
    } else {
        (0x42 << 16) | 6
    };
    assert!(hud.hotkey.bound());
    let chord = hud.hotkey.chord();
    assert_eq!(chord, expected_chord);
    let show = |hud: &mut Overlay, expected| {
        hud.tiles = if hud.policy.content(&hud.config, true) == Content::All {
            badges(m)
        } else {
            vec![]
        };
        let mut status = Status::default();
        assert_eq!(hud.paint(&mut status, Instant::now()), expected);
        assert_eq!(status.visible, expected);
        assert_eq!(hud.window.is_some(), expected);
    };
    show(&mut hud, true);
    surface::verify_reorder(hud.window.as_mut().unwrap());
    let bar = Bar::default();
    // SAFETY: route only to this test thread on the isolated desktop.
    bar.thread
        .store(unsafe { super::GetCurrentThreadId() }, Ordering::Release);
    for (time, backup, expected) in [
        (120, true, false),
        (125, false, false),
        (200, false, true),
        (202, true, true),
        (600, true, false),
        (800, true, true),
    ] {
        let msg = if backup {
            super::GameKeyEdge::post(&bar, time, chord);
            let mut event = MSG::default();
            // SAFETY: remove only our just-posted notification.
            assert_ne!(
                unsafe {
                    PeekMessageW(
                        &mut event,
                        std::ptr::null_mut(),
                        super::GAME_CHORD,
                        super::GAME_CHORD,
                        PM_REMOVE,
                    )
                },
                0
            );
            event
        } else {
            MSG {
                message: WM_HOTKEY,
                time,
                wParam: super::shortcuts::GAME_ID as usize,
                lParam: chord as isize,
                ..Default::default()
            }
        };
        assert!(hud.handle(&msg));
        show(&mut hud, expected);
    }
    hud.hotkey.update(None, false);
    hud.handle(&MSG {
        message: super::GAME_CHORD,
        lParam: chord as isize,
        ..Default::default()
    });
    assert!(!hud.policy.suppressed);
    // Losing the pin must release the existing desktop HWND, even before
    // the widget acknowledges its first frame. Never steal game focus.
    assert!(hud.window.is_some());
    hud.config.backend = "gamebar".into();
    hud.config.edge_backend = "gamebar".into();
    let mut status = Status::default();
    assert!(hud.paint(&mut status, Instant::now()));
    assert!(!status.visible && hud.window.is_none());
    hud.signal = Severity::Critical;
    hud.config.edge_monitors = Some(vec![]);
    assert!(hud.paint(&mut status, Instant::now()));
    assert!(!status.visible && hud.edge_windows.is_empty());
    hud.strip_route.visible = true;
    hud.strip_route.display = Some(0);
    assert!(hud.paint(&mut status, Instant::now()));
    assert!(status.game_bar_edge && status.visible && hud.edge_windows.is_empty());
    hud.route.visible = true;
    hud.route.display = Some(0);
    hud.route.count = hud.tiles.len();
    assert!(hud.paint(&mut status, Instant::now()));
    assert!(status.visible && status.game_bar && hud.window.is_none());
    // Mixed outputs must only create the specifically requested HWND.
    hud.config.edge_backend = "desktop".into();
    let mut mixed = Status::default();
    assert!(hud.paint(&mut mixed, Instant::now()));
    assert!(mixed.game_bar && mixed.edge && !mixed.game_bar_edge);
    assert!(!hud.edge_windows.is_empty() && hud.window.is_none());
    hud.config.backend = "desktop".into();
    hud.config.edge_backend = "gamebar".into();
    let mut mixed = Status::default();
    assert!(hud.paint(&mut mixed, Instant::now()));
    assert!(!mixed.game_bar && mixed.game_bar_edge && mixed.visible);
    assert!(hud.edge_windows.is_empty() && hud.window.is_some());
    hud.config.backend = "gamebar".into();
    hud.route = game_bar::Route::default();
    hud.strip_route = game_bar::Route::default();
    let mut status = Status::default();
    assert!(hud.paint(&mut status, Instant::now()));
    assert!(!status.visible && hud.window.is_none());
    hud.signal = Severity::Normal;
    hud.config.backend = "desktop".into();
    hud.config.edge_backend = "desktop".into();
    show(&mut hud, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trials_follow_their_own_enable_switch_and_survive_a_cold_start() {
        let now = Instant::now();
        for trial in [
            Action::Preview,
            Action::Place,
            Action::TestEdge(Severity::Low),
        ] {
            let strip = matches!(trial, Action::TestEdge(_));
            let mut overlay = Overlay::default();
            let mut config = GameOverlay {
                enabled: true,
                edge: true,
                edge_backend: "gamebar".into(),
                ..Default::default()
            };
            overlay.policy.request(trial, now);
            overlay.sync_preview(&config, Some(trial), now);
            assert!(overlay.policy.testing());
            overlay.initialized = true;
            overlay.config = config.clone();
            // Turning off the other output must not end this trial.
            config.enabled = !strip;
            config.edge = strip;
            overlay.sync_preview(&config, None, now);
            assert!(overlay.policy.testing());
            overlay.config = config.clone();
            config.enabled = false;
            config.edge = false;
            overlay.sync_preview(&config, None, now);
            assert!(!overlay.policy.testing());
            // Explicit trials remain possible with automatic display off.
            overlay.policy.request(trial, now);
            overlay.sync_preview(&config, Some(trial), now);
            assert!(overlay.policy.testing());
        }
    }

    #[test]
    fn inactive_widgets_only_publish_during_their_own_explicit_trials() {
        let now = Instant::now();
        let mut overlay = Overlay::default();
        let mut c = GameOverlay {
            enabled: false,
            edge: false,
            backend: "gamebar".into(),
            edge_backend: "gamebar".into(),
            ..Default::default()
        };
        overlay.config = c.clone();
        overlay.initialized = true;
        assert_eq!(overlay.active_widgets(now), (false, false));
        overlay.strip_placement.begin(now);
        overlay.hud_placement.observe(now, true);
        assert_eq!(overlay.active_widgets(now), (false, true));
        overlay.strip_placement.observe(now, true);
        overlay.strip_placement.observe(now, false);
        assert_eq!(overlay.active_widgets(now), (false, false));
        overlay.policy.request(Action::TestEdge(Severity::Low), now);
        assert_eq!(overlay.active_widgets(now), (false, true));
        overlay.policy.request(Action::Cancel, now);
        overlay.hud_placement.begin(now);
        overlay.hud_placement.observe(now, true);
        assert_eq!(overlay.active_widgets(now), (true, false));
        c.edge = true;
        c.backend = "desktop".into();
        overlay.sync_preview(&c, None, now);
        overlay.config = c;
        assert_eq!(overlay.active_widgets(now), (false, true));
        overlay.config.backend = "gamebar".into();
        assert_eq!(overlay.active_widgets(now), (false, true));

        let shared = Shared::default();
        shared.open_widget(true);
        shared.open_widget(false);
        shared.open_widget(true);
        assert_eq!(
            shared.opening.swap(0, Ordering::AcqRel),
            OPEN_HUD | OPEN_STRIP
        );
    }

    #[test]
    fn only_connected_widgets_with_visible_content_need_display_scans() {
        let mut overlay = Overlay::default();
        overlay.config.backend = "gamebar".into();
        overlay.config.edge_backend = "gamebar".into();
        overlay.route.connected = true;
        overlay.strip_route.connected = true;
        assert!(!overlay.needs_widget_displays());
        overlay.signal = Severity::Low;
        assert!(overlay.needs_widget_displays());
        overlay.strip_route.connected = false;
        assert!(!overlay.needs_widget_displays());
        overlay.tiles = badges(&Monitor::open(true));
        assert!(overlay.needs_widget_displays());
        overlay.config.backend = "desktop".into();
        assert!(!overlay.needs_widget_displays());
    }

    #[test]
    fn unknown_pin_locations_and_disagreeing_click_states_are_not_guessed() {
        let mut overlay = Overlay::default();
        overlay.config.backend = "gamebar".into();
        overlay.config.edge_backend = "gamebar".into();
        overlay.route.visible = true;
        overlay.route.count = 3;
        overlay.strip_route.visible = true;
        let mut status = Status::default();
        assert!(overlay.paint(&mut status, Instant::now()));
        assert!(status.visible && status.game_bar && status.game_bar_edge && status.edge);
        assert_eq!(status.shown, 3);
        assert!(status.display.is_none() && status.edge_displays.is_empty());
        for (hud, strip, expected) in [
            (None, None, None),
            (None, Some(true), Some(true)),
            (Some(true), Some(false), Some(false)),
            (Some(false), Some(true), Some(false)),
            (Some(true), Some(true), Some(true)),
        ] {
            overlay.route.click_through = hud;
            overlay.strip_route.click_through = strip;
            assert_eq!(overlay.click_through(), expected);
        }
    }

    #[test]
    fn queued_hotkey_copies_cannot_undo_a_later_press() {
        for first in [true, false] {
            // WM_HOTKEY has priority over posted messages. Several real
            // presses may reach the queue before the first companion.
            let mut d = KeyDelivery::default();
            let times = [u32::MAX - 180, u32::MAX - 63, 41, 72];
            for at in times {
                assert!(d.accept(first, at));
            }
            for at in [times[0], times[1], times[3], times[2]] {
                assert!(!d.accept(!first, at.wrapping_add(2)));
            }
            // Each companion can consume only one real delivery.
            assert!(d.accept(!first, 79));
            assert!(!d.accept(first, 81));
            assert!(d.accept(first, 90));
        }
    }

    #[test]
    fn hotkey_delivery_merges_only_the_other_copy_of_each_press() {
        for first in [true, false] {
            let mut d = KeyDelivery::default();
            assert!(d.accept(first, u32::MAX - 5));
            assert!(!d.accept(!first, 3));
            assert!(d.accept(first, 20));
            assert!(d.accept(first, 49));
            assert!(!d.accept(!first, 47));
            assert!(d.accept(first, 60));
            assert!(d.accept(!first, 310));
        }
    }

    #[test]
    fn failed_samples_cannot_return_as_live_warnings_on_the_next_paint() {
        let now = Instant::now();
        for active in [false, true] {
            for edge in [false, true] {
                for enabled in [false, true] {
                    let mut overlay = Overlay::default();
                    overlay.config.enabled = enabled;
                    overlay.config.edge = edge;
                    overlay
                        .policy
                        .request(Action::TestEdge(Severity::Emergency), now);
                    overlay.signal = Severity::Emergency;
                    overlay.next = Some(now + Duration::from_secs(1));
                    overlay.scanned = Some(now);
                    overlay.abandon_preview(active);
                    assert!(!overlay.policy.testing());
                    assert_eq!(overlay.signal, Severity::Normal);
                    assert!(overlay.scanned.is_none() && overlay.next.is_none());
                    assert_eq!(overlay.changed, active && (enabled || edge));
                    let current = overlay
                        .policy
                        .signal(&overlay.config, active, || Severity::Low);
                    assert_eq!(
                        current,
                        if active && edge {
                            Severity::Low
                        } else {
                            Severity::Normal
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn skipped_query_preserves_hud_tiles_without_triggering_an_edge_warning() {
        use batteryhub::Device;
        let mut m = Monitor::default();
        m.devices = vec![
            Device {
                key: "keyboard".into(),
                kind: "keyboard".into(),
                percent: 3,
                ..Default::default()
            },
            Device {
                key: "mouse".into(),
                kind: "mouse".into(),
                percent: 72,
                ..Default::default()
            },
        ];
        let before = badges(&m);
        assert_eq!(before.len(), 2);
        assert_eq!(warnings(&m).count(), 1);
        let d = &mut m.devices[0];
        d.retained_display = Some(std::sync::Arc::new(d.clone()));
        d.poll_deferred = true;
        d.cached_at = Some(100);
        assert_eq!(badges(&m), before);
        assert_eq!(warnings(&m).count(), 0);
        m.settings.game_overlay.devices = Some(vec!["keyboard".into()]);
        assert_eq!(badges(&m), before[..1]);
        m.devices[0].connected = false;
        assert!(badges(&m).is_empty());
    }

    #[test]
    fn game_filter_ignores_hidden_stale_and_charging_but_accepts_hardware_and_named_low() {
        let mut m = Monitor::open(true);
        let mut sample = batteryhub::demo().remove(0);
        sample.batteries.clear();
        sample.level.clear();
        sample.charging = false;
        sample.full = false;
        sample.low_signal = false;
        sample.percent = 85;
        m.devices = (0..8)
            .map(|i| {
                let mut d = sample.clone();
                d.key = i.to_string();
                d
            })
            .collect();
        m.devices[0].percent = 2;
        m.devices[1].level = "Low".into();
        m.devices[2].low_signal = true;
        m.devices[3].percent = 1;
        m.devices[3].charging = true;
        m.devices[4].percent = 1;
        m.devices[4].asleep = true;
        m.devices[5].percent = 1;
        m.devices[5].cached_at = Some(100);
        m.devices[6].percent = 1;
        m.settings.edit("6").hidden = true;
        assert_eq!(badges(&m).len(), 5);
        assert_eq!(warnings(&m).count(), 3);
        m.settings.game_overlay.devices = Some(vec!["1".into(), "7".into()]);
        assert_eq!(badges(&m).len(), 2);
        assert_eq!(warnings(&m).count(), 3);
        m.settings.game_overlay.edge_devices = Some(vec!["0".into()]);
        assert_eq!(warnings(&m).max(), Some(Severity::Emergency));
        m.settings.game_overlay.edge_devices = Some(vec![]);
        assert_eq!(warnings(&m).count(), 0);
        assert_eq!(badges(&m).len(), 2);
        m.settings.game_overlay.edge_devices = Some(vec!["1".into()]);
        assert_eq!(warnings(&m).count(), 1);
        m.settings.edit("1").levels = Some([0; 3]);
        assert_eq!(warnings(&m).count(), 0);
        m.settings.edit("1").levels = None;
        m.settings.low_alerts = false;
        assert_eq!(warnings(&m).count(), 0);
        m.settings.game_overlay.devices = Some(vec![]);
        assert!(badges(&m).is_empty());
    }

    #[test]
    fn primary_and_game_bar_share_the_same_component_evidence_after_grace() {
        use batteryhub::{BatterySummary, Component, Device};
        let mut m = Monitor::default();
        let report = |name: &str, level: i32| Device {
            key: "pair".into(),
            percent: if name == "Case" { -1 } else { level },
            batteries: vec![Component {
                name: name.into(),
                percent: level,
                ..Default::default()
            }],
            battery_summary: BatterySummary::Buds,
            grace_sec: 240,
            ..Device::default()
        };
        m.accept(vec![report("Right", 62)], 100);
        assert_eq!(badges(&m).len(), 1);
        for (i, (level, expected)) in [
            (0, None), // an unconfirmed first byte
            (32, None),
            (6, Some(Severity::Critical)),
            (26, None),
        ]
        .into_iter()
        .enumerate()
        {
            m.accept(vec![report("Case", level)], 110 + i as i64);
            assert_eq!(warnings(&m).max(), expected);
            assert!(badges(&m).is_empty(), "a case is not a new aggregate");
        }
        m.accept(vec![report("Left", 53)], 120);
        assert_eq!(badges(&m).len(), 1);
        assert_eq!(m.devices[0].percent, 53);
    }

    #[test]
    fn game_warnings_and_status_agree_when_only_one_component_is_reporting() {
        use batteryhub::{Component, Device};
        let mut m = Monitor::open(true);
        let pair = Device {
            key: "pair".into(),
            percent: -1,
            batteries: vec![
                Component {
                    name: "A".into(),
                    online: false,
                    percent: 0,
                    ..Default::default()
                },
                Component {
                    name: "B".into(),
                    percent: 7,
                    ..Default::default()
                },
            ],
            ..Device::default()
        };
        m.devices = vec![pair];
        assert_eq!(warnings(&m).max(), Some(Severity::Critical));
        assert!(m.low_reading(&m.devices[0]));
        assert!(badges(&m).is_empty());
        m.devices[0].batteries[1].low_signal = true;
        m.devices[0].batteries[1].level = "Charging".into();
        m.devices[0].percent = 7;
        assert!(!m.low_reading(&m.devices[0]));
        assert_eq!(warnings(&m).next(), None);
    }

    #[test]
    fn game_warnings_and_status_exclude_non_measurements() {
        use batteryhub::{Component, Device};
        let mut m = Monitor::open(true);
        let low = Device {
            key: "group".into(),
            percent: 2,
            low_signal: true,
            ..Default::default()
        };
        for d in [
            Device {
                level: "Charging".into(),
                ..low.clone()
            },
            Device {
                inferred_full: true,
                ..low.clone()
            },
            Device {
                replayed: true,
                ..low.clone()
            },
            Device {
                poll_deferred: true,
                ..low.clone()
            },
            Device {
                inventory_incomplete: true,
                ..low.clone()
            },
            Device {
                batteries: vec![Component {
                    percent: 2,
                    inferred_full: true,
                    ..Default::default()
                }],
                ..low.clone()
            },
        ] {
            m.devices = vec![d];
            assert!(!m.low_reading(&m.devices[0]), "{:?}", m.devices[0]);
            assert_eq!(warnings(&m).max(), None);
        }
    }

    #[test]
    fn signal_does_not_count_charging_part_as_low_aggregate() {
        let mut m = Monitor::open(true);
        let mut d = batteryhub::demo().remove(0);
        d.percent = 2;
        d.charging = false;
        d.batteries = vec![
            batteryhub::Component {
                online: true,
                percent: 2,
                charging: true,
                ..Default::default()
            },
            batteryhub::Component {
                online: true,
                percent: 72,
                ..Default::default()
            },
        ];
        m.devices = vec![d];
        assert_eq!(warnings(&m).count(), 0);
        m.devices[0].batteries[1].low_signal = true;
        assert_eq!(warnings(&m).max(), Some(Severity::Low));
        m.devices[0].batteries[1].online = false;
        assert_eq!(warnings(&m).count(), 0);
    }

    #[test]
    fn previews_match_native_frames_for_game_palettes_and_signal_levels() {
        let mut m = Monitor::open(true);
        m.devices = vec![batteryhub::demo().remove(0)];
        m.settings.dark = Some(false);
        m.settings.theme_light = "lagoon".into();
        let area = Bounds {
            w: 700,
            h: 4096,
            ..Default::default()
        };
        for dpi in [96, 144, 192] {
            for style in [
                "compact", "name", "dock", "ring", "bar", "segments", "minimal",
            ] {
                let mut images = Vec::new();
                for appearance in ["theme", "light", "dark", "custom"] {
                    let c = GameOverlay {
                        style: style.into(),
                        appearance: appearance.into(),
                        background: "#173331".into(),
                        foreground: "#FFFCEC".into(),
                        ..Default::default()
                    };
                    m.settings.game_overlay = c.clone();
                    let tiles = badges(&m);
                    let f = Frame::build(&c, &tiles, dpi, area, false).unwrap();
                    let image = preview_on(&c, &tiles, dpi, area, None);
                    assert!(image == Badge::preview_pixels(f.size.0, f.size.1, &f.draw()));
                    assert!(!image.is_empty());
                    if style != "dock" {
                        assert!(!images.contains(&image));
                    }
                    images.push(image);
                }
            }
            for level in [Severity::Low, Severity::Critical, Severity::Emergency] {
                let c = GameOverlay {
                    edge_side: "left".into(),
                    ..Default::default()
                };
                let f = Frame::signal(&c, dpi, area, level).unwrap();
                let image = preview_on(&c, &[], dpi, area, Some(level));
                assert!(image == Badge::preview_pixels(f.size.0, f.size.1, &f.draw()));
            }
        }
    }

    #[test]
    fn detached_output_falls_back_without_changing_the_saved_monitor() {
        let left = Screen {
            id: "id-left".into(),
            name: r"\\.\DISPLAY3".into(),
            primary: false,
            area: Bounds {
                x: -1536,
                y: -400,
                w: 1536,
                h: 864,
            },
            work: Bounds::default(),
            dpi: 144,
            host: None,
        };
        let primary = Screen {
            id: "id-main".into(),
            name: r"\\.\DISPLAY1".into(),
            primary: true,
            area: Bounds {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            work: Bounds::default(),
            dpi: 96,
            host: None,
        };
        let screens = [left.clone(), primary.clone()];
        let selected = [left.id.clone(), left.name.clone()];
        assert_eq!(edge_targets(&screens, None, 1), (vec![1], false));
        assert_eq!(edge_targets(&screens, Some(&[]), 0), (vec![0, 1], false));
        assert_eq!(edge_targets(&screens, Some(&selected), 1), (vec![0], false));
        assert_eq!(
            edge_targets(&screens[1..], Some(&selected), 0),
            (vec![0], true)
        );
        assert_eq!(edge_targets(&[], Some(&selected), 0), (vec![], false));
        assert_eq!(
            edge_targets(&[primary.clone(), left.clone()], Some(&selected), 0),
            (vec![1], false)
        );
        let config = GameOverlay::default();
        let mut signals = Vec::new();
        for i in edge_targets(&screens, Some(&[]), 1).0 {
            let screen = &screens[i];
            let f = Frame::signal(&config, screen.dpi, screen.area, Severity::Low).unwrap();
            let rect = layout::place_signal(screen.area, f.size, &config);
            assert!(rect.x >= screen.area.x && rect.x + rect.w <= screen.area.x + screen.area.w);
            assert_eq!(rect.y, screen.area.y);
            signals.push(f.size);
        }
        assert!(signals[0].0 > signals[1].0 && signals[0].1 > signals[1].1);
        assert_eq!(
            preview_target(&screens, "", Some(left.area)),
            Some((144, left.area))
        );
        assert_eq!(preview_target(&screens, "", None), Some((96, primary.area)));
        assert_eq!(
            preview_target(&screens, &primary.id, Some(left.area)),
            Some((96, primary.area))
        );
        assert_eq!(preview_target(&[], "", None), None);
        assert_eq!(target(&screens, "", Some(left.area)), (0, false));
        assert_eq!(target(&screens, "", None), (1, false));
        assert_eq!(target(&screens, &left.id, Some(primary.area)), (0, false));
        assert_eq!(target(&screens, &left.name, Some(primary.area)), (0, false));
        assert_eq!(
            target(&screens[1..], &left.id, Some(primary.area)),
            (0, true)
        );
        assert_eq!(target(&screens, &left.id, None), (0, false));
    }

    #[test]
    fn a_mode_switch_recovers_on_the_next_tick_without_scanning_every_frame() {
        let mut hud = Overlay::default();
        let now = Instant::now();
        let monitor = |id: &str, x, dpi| Screen {
            id: id.into(),
            name: id.into(),
            primary: x == 0,
            area: Bounds {
                x,
                y: 0,
                w: 1920,
                h: 1080,
            },
            work: Bounds::default(),
            dpi,
            host: None,
        };
        let left = monitor("DP", -1920, 144);
        let main = monitor("HDMI", 0, 96);
        hud.refresh_screens(now, || vec![left.clone(), main.clone()]);
        hud.refresh_screens(now + Duration::from_secs(9), || panic!("healthy cache"));
        hud.metrics_changed();
        hud.refresh_screens(now + Duration::from_secs(9), || {
            vec![main.clone(), left.clone()]
        });
        assert_eq!(hud.screens[hud.display].id, "DP");
        hud.display_changed();
        let switch = now + Duration::from_secs(10);
        hud.refresh_screens(switch, Vec::new);
        for ms in 0..500 {
            hud.refresh_screens(switch + Duration::from_millis(ms), || {
                panic!("repeated scan")
            });
        }
        hud.refresh_screens(switch + Duration::from_secs(1), || {
            vec![main.clone(), left.clone()]
        });
        assert_eq!(hud.screens[1].dpi, 144);
        let drag = Drag {
            grab: (0.3, 0.7),
            origin: main.id.clone(),
            release: None,
        };
        let pt = POINT { x: -820, y: 205 };
        let updated = monitor("DP", -1920, 192);
        assert!(drag.same_target(&hud.screens, &[updated, main.clone()], pt));
        assert!(!drag.same_target(&hud.screens, std::slice::from_ref(&left), pt));
        let moved = monitor("other", -1920, 144);
        assert!(!drag.same_target(&hud.screens, &[main, moved], pt));
        assert!(!drag.same_target(&hud.screens, &[], pt));
    }

    #[test]
    fn moving_between_scales_does_not_abort_placement_but_detaching_does() {
        let mut overlay = Overlay {
            scanned: Some(Instant::now()),
            drag: Some(Drag {
                grab: (0.2, 0.7),
                origin: "secondary".into(),
                release: None,
            }),
            ..Default::default()
        };
        overlay.policy.request(Action::Place, Instant::now());
        overlay.metrics_changed();
        assert!(overlay.changed && overlay.scanned.is_none());
        assert!(overlay.policy.editing());
        assert_eq!(overlay.drag.as_ref().unwrap().grab, (0.2, 0.7));
        overlay.display_changed();
        assert!(overlay.drag.is_none());
        assert!(!overlay.policy.testing());
        // A sample may never turn into a live warning on the fallback output.
        overlay
            .policy
            .request(Action::TestEdge(Severity::Emergency), Instant::now());
        overlay.display_changed();
        assert_eq!(
            overlay
                .policy
                .signal(&GameOverlay::default(), true, || Severity::Low),
            Severity::Low
        );
    }

    #[test]
    #[ignore = "requires an interactive Windows session with an isolated desktop"]
    fn native_surfaces_fit_every_attached_monitor() {
        use windows_sys::Win32::{
            Foundation::RECT,
            System::StationsAndDesktops::{
                CloseDesktop, CreateDesktopW, DESKTOP_CREATEMENU, DESKTOP_CREATEWINDOW,
                DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, SetThreadDesktop,
            },
            UI::HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
                SetThreadDpiAwarenessContext,
            },
        };

        fn check(surface: &Surface, screen: &Screen) -> Bounds {
            let mut r = RECT::default();
            // SAFETY: this test thread owns the live, non-interactive HWND.
            unsafe {
                assert_ne!(IsWindowVisible(surface.handle), 0);
                assert_ne!(GetWindowRect(surface.handle, &mut r), 0);
                assert_eq!(GetDpiForWindow(surface.handle), screen.dpi);
                let passthrough = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
                let style = GetWindowLongW(surface.handle, GWL_EXSTYLE) as u32;
                assert_eq!(style & passthrough, passthrough);
                assert_eq!(
                    SendMessageW(surface.handle, WM_NCHITTEST, 0, 0),
                    HTTRANSPARENT as isize
                );
                assert_ne!(GetForegroundWindow(), surface.handle);
            }
            let actual = Bounds::from(r);
            let area = screen.area;
            assert_eq!(actual, surface.rect);
            assert!(actual.w > 0 && actual.h > 0);
            assert!(actual.x >= area.x && actual.x + actual.w <= area.x + area.w);
            assert!(actual.y >= area.y && actual.y + actual.h <= area.y + area.h);
            actual
        }

        let name: Vec<_> = format!("BatteryHubOverlayTest-{}\0", std::process::id())
            .encode_utf16()
            .collect();
        let access =
            DESKTOP_CREATEMENU | DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS;
        // SAFETY: no switch permission. Neither the user's input desktop nor
        // its settings are changed. Only the worker below uses this desktop.
        let desktop = unsafe {
            CreateDesktopW(
                name.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                access,
                std::ptr::null(),
            )
        };
        assert!(!desktop.is_null(), "{}", std::io::Error::last_os_error());
        let handle = desktop as usize;
        let result = std::thread::spawn(move || {
            // SAFETY: the worker has no windows. Stop before creating any
            // if it cannot attach to the isolated desktop in per-monitor mode.
            unsafe {
                assert_ne!(SetThreadDesktop(handle as _), 0);
                assert!(
                    !SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
                        .is_null()
                );
            }
            let outputs = screens::list(false);
            assert!(!outputs.is_empty());
            super::super::foreground::verify_on_private_desktop(outputs[0].area);
            let mut overlay = Overlay {
                config: GameOverlay {
                    edge_monitors: Some(vec![]),
                    ..Default::default()
                },
                tiles: badges(&Monitor::open(true)),
                signal: Severity::Critical,
                ..Default::default()
            };
            for (i, s) in outputs.iter().enumerate() {
                overlay.config.monitor = s.id.clone();
                overlay.display_changed();
                let mut status = Status::default();
                assert!(overlay.paint(&mut status, Instant::now()));
                assert!(!status.failed && !status.fallback && !status.edge_fallback);
                assert_eq!(status.display, Some(s.number(i)));
                assert_eq!(status.edge_displays.len(), outputs.len());
                let hud = check(overlay.window.as_ref().unwrap(), s);
                // A quick disconnect/reconnect can leave Windows with a
                // different HWND position but an identical final topology.
                for surface in [
                    overlay.window.as_ref().unwrap(),
                    &overlay.edge_windows[&s.id],
                ] {
                    // SAFETY: only move our own test windows on the hidden desktop.
                    unsafe {
                        assert_ne!(
                            SetWindowPos(
                                surface.handle,
                                std::ptr::null_mut(),
                                s.area.x + 4,
                                s.area.y + 4,
                                0,
                                0,
                                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                            ),
                            0
                        );
                    }
                }
                overlay.display_changed();
                assert!(overlay.paint(&mut Status::default(), Instant::now()));
                assert_eq!(check(overlay.window.as_ref().unwrap(), s), hud);
                check(&overlay.edge_windows[&s.id], s);
                super::super::tests::expect_dpi_refresh(overlay.window.as_ref().unwrap().handle);
                eprintln!(
                    "{} primary={} dpi={} area={:?} work={:?} HUD={hud:?}",
                    s.name, s.primary, s.dpi, s.area, s.work
                );
            }
            for side in ["top", "bottom", "left", "right"] {
                overlay.config.edge_side = side.into();
                let mut status = Status::default();
                assert!(overlay.paint(&mut status, Instant::now()));
                assert!(!status.failed);
                assert_eq!(overlay.edge_windows.len(), outputs.len());
                for s in &outputs {
                    let r = check(&overlay.edge_windows[&s.id], s);
                    super::super::tests::expect_dpi_refresh(overlay.edge_windows[&s.id].handle);
                    let frame =
                        Frame::signal(&overlay.config, s.dpi, s.area, overlay.signal).unwrap();
                    assert!(
                        frame
                            .draw()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|pixel| pixel[3] > 0)
                    );
                    assert_eq!(r, layout::place_signal(s.area, frame.size, &overlay.config));
                    eprintln!("{} {side} {r:?}", s.name);
                }
            }
            overlay.signal = Severity::Normal;
            overlay.tiles.clear();
            assert!(!overlay.paint(&mut Status::default(), Instant::now()));
            assert!(overlay.edge_windows.is_empty() && overlay.window.is_none());
        })
        .join();
        // SAFETY: the worker exited, dropping all its surfaces even on panic.
        assert_ne!(unsafe { CloseDesktop(desktop) }, 0);
        result.unwrap();
    }
}
