//! The game overlay shares only a GUI thread with taskbar devices. It stays
//! top-level, never attaches to a game or changes the foreground application.
mod layout;
mod policy;
mod surface;
use super::{Badge, Bar, Bounds, Runtime, Screen, screens};
use batteryhub::{
    alerts::Severity,
    monitor::{GameOverlay, Monitor},
};
use layout::Frame;
use policy::{Action, Content, Hotkey, Policy};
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
    visible: bool,
    preview: bool,
    editing: bool,
    edge: bool,
    suppressed: bool,
    hotkey: bool,
    conflict: bool,
    display: Option<usize>,
    fallback: bool,
    shown: usize,
    total: usize,
    failed: bool,
}

#[derive(Default)]
pub(super) struct Shared {
    command: Mutex<Option<Action>>,
    state: Mutex<Status>,
}

impl Shared {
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
        if !rt.game_active.load(Ordering::Acquire) {
            return false;
        }
        let m = rt.guard();
        m.settings.game_overlay.enabled || m.settings.game_overlay.edge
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
    m.visible()
        .filter(|d| d.live() && m.settings.game_overlay.includes(&d.key))
        .map(|d| Badge::game(d, m, palette))
        .collect()
}

fn warnings(m: &Monitor) -> impl Iterator<Item = Severity> + '_ {
    let s = &m.settings;
    m.visible()
        .filter(|d| {
            s.low_alerts
                && d.live()
                && s.game_overlay.edge_includes(&d.key)
                && s.devices
                    .get(&d.key)
                    .is_none_or(|p| p.levels != Some([0; 3]))
        })
        .map(|d| {
            let limits = s.display_levels(&d.key);
            if d.batteries.is_empty() {
                return if d.charging || d.level == "Charging" || d.full {
                    Severity::Normal
                } else {
                    Severity::measured(&d.level, d.percent, limits, d.low_signal)
                };
            }
            // The displayed minimum can belong to a charging component.
            // Score live, discharging components individually, as for notifications.
            d.batteries
                .iter()
                .filter(|b| b.reporting() && !b.charging && !b.full && b.level != "Charging")
                .map(|b| Severity::measured(&b.level, b.percent, limits, b.low_signal))
                .max()
                .unwrap_or_default()
        })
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
    // The settings window and the foreground game can have different DPIs.
    // Use one output for both the pixel scale and wrapping boundary.
    let outputs = screens::list(false);
    let front = config.monitor.is_empty().then(foreground).flatten();
    let (dpi, area) = preview_target(&outputs, &config.monitor, front).unwrap_or((dpi, fallback));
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
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        (!monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0)
            .then(|| info.rcMonitor.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            for style in ["compact", "name", "dock"] {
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

struct Drag {
    grab: (f64, f64),
    origin: usize,
    release: Option<POINT>,
}

#[derive(Default)]
pub(super) struct Overlay {
    window: Option<Surface>,
    edge_window: Option<Surface>,
    hotkey: Hotkey,
    policy: Policy,
    config: GameOverlay,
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
    pub fn handle(&mut self, msg: &MSG) -> bool {
        if self.hotkey.matches(msg) {
            self.policy.key(&self.config, Instant::now());
            self.drag = None;
            self.changed = true;
            return true;
        }
        if msg.message == WM_DISPLAYCHANGE
            && self
                .edge_window
                .as_ref()
                .is_some_and(|w| w.handle == msg.hwnd)
        {
            self.scanned = None;
            self.changed = true;
            return false;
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
                let r = w.rect;
                self.drag = Some(Drag {
                    grab: (
                        f64::from(msg.pt.x - r.x) / f64::from(r.w.max(1)),
                        f64::from(msg.pt.y - r.y) / f64::from(r.h.max(1)),
                    ),
                    origin: self.display,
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
        let Some(index) = self.screens.iter().position(|s| s.area.contains(point)) else {
            return down;
        };
        let s = &self.screens[index];
        let Some(window) = &mut self.window else {
            return false;
        };
        let mut size = (window.rect.w, window.rect.h);
        let new_frame = if index != self.display {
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
            if index != drag.origin || (!c.monitor.is_empty() && !s.matches(&c.monitor)) {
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

    fn paint(&mut self, status: &mut Status, now: Instant) -> bool {
        let pin = self.policy.editing() && self.window.as_ref().is_some_and(|w| w.interactive);
        let pinned = pin
            .then(|| self.screens.get(self.display).map(|s| s.id.clone()))
            .flatten();
        if self
            .scanned
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(10))
        {
            self.screens = screens::list(false);
            self.scanned = Some(now);
        }
        let selected = pinned.as_ref().unwrap_or(&self.config.monitor);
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
        status.display = Some(s.number(index));
        status.fallback = fallback;
        // A user can monitor A in the HUD but request an edge alert for B only.
        // Keep both surfaces independent, including opacity and positioning.
        if let Some(edge) = Frame::signal(&self.config, s.dpi, s.area, self.signal) {
            let rect = layout::place_signal(s.area, edge.size, &self.config);
            if self.edge_window.is_none() {
                self.edge_window = Surface::create(false);
            }
            status.visible = self
                .edge_window
                .as_mut()
                .is_some_and(|window| window.update(edge, rect, 100));
            status.edge = status.visible;
            if !status.visible {
                self.edge_window = None;
                status.failed = true;
            }
        } else {
            self.edge_window = None;
        }
        if self.tiles.is_empty() {
            self.window = None;
            return status.visible;
        }
        let editing = self.policy.editing();
        let Some(frame) = Frame::build(&self.config, &self.tiles, s.dpi, s.area, editing) else {
            self.window = None;
            return false;
        };
        let rect = layout::place(s.area, frame.size, self.config.x, self.config.y);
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

    pub fn tick(&mut self, app: &AppHandle, notified: bool) -> u32 {
        let bar = app.state::<Bar>();
        let shared = &bar.hud;
        let now = Instant::now();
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
        self.changed |= self
            .policy
            .poll_release(now, &self.config, || self.hotkey.key_down());
        if self.policy.expire(now) {
            self.drag = None;
            self.changed = true;
        }
        if self.policy.editing() {
            // SAFETY: checked only for the duration of explicit placement.
            if unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } < 0 {
                self.cancel();
            }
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
                self.initialized = true;
                let rt = app.state::<Runtime>();
                let m = rt.guard();
                let c = &m.settings.game_overlay;
                let active = rt.game_active.load(Ordering::Acquire);
                if !active
                    || !c.enabled
                    || self.config.mode != c.mode
                    || self.config.shortcut != c.shortcut
                {
                    self.policy.reset_key();
                }
                if self.config.enabled && !c.enabled && command.is_none() {
                    self.policy.request(Action::Cancel, now);
                }
                let changed_display = self.config.monitor != c.monitor;
                self.config = c.clone();
                let content = self.policy.content(c, active);
                self.tiles = if content == Content::All {
                    badges(&m)
                } else {
                    vec![]
                };
                self.policy.cancel_empty_preview(self.tiles.is_empty());
                self.signal = self
                    .policy
                    .signal(c, active, || warnings(&m).max().unwrap_or_default());
                drop(m);
                if changed_display {
                    self.window = None;
                    self.edge_window = None;
                }
                self.hotkey.update(
                    (active && self.config.enabled).then_some(&self.config),
                    command == Some(Action::Retry),
                );
            }
            let show = !self.tiles.is_empty() || self.signal != Severity::Normal;
            let mut status = Status {
                hotkey: self.hotkey.bound(),
                conflict: self.hotkey.conflict(),
                suppressed: self.policy.suppressed,
                total: self.tiles.len(),
                ..Default::default()
            };
            if show && !self.paint(&mut status, now) {
                status.failed = true;
            }
            if !status.visible {
                self.window = None;
                self.edge_window = None;
                if self.policy.testing() {
                    self.policy.request(Action::Cancel, now);
                }
            }
            status.preview = self.policy.testing();
            status.editing = self.policy.editing();
            self.next = show.then_some(now + Duration::from_secs(1));
            shared.publish(app, status);
        }
        let delay = self.next.map_or(u32::MAX, |t| {
            t.saturating_duration_since(now).as_millis().max(1) as u32
        });
        let delay = delay.min(self.policy.deadline_ms(now));
        if self.policy.editing() || self.policy.peeking() {
            delay.min(40)
        } else {
            delay
        }
    }
}
