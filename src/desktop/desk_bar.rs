//! Independent per-device taskbar children. A dedicated event loop owns all
//! native badges so neither Explorer nor drawing can block the WebView thread.
mod placement;
mod screens;
mod window;
use super::{Runtime, game, reveal};
use crate::shell_tray::{BadgeHover, dock::Badge, on_badge};
use batteryhub::monitor::DockPosition;
use placement::{Place, Target};
use screens::{Bounds, Screen};
use std::{
    collections::BTreeMap,
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use window::Window;
use windows_sys::Win32::{
    Foundation::POINT,
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::*,
    },
};

#[derive(Default)]
pub(super) struct Bar {
    thread: AtomicU32,
    reading: AtomicBool,
    buttons: Mutex<Vec<(isize, Bounds)>>,
    status: Mutex<BTreeMap<String, Status>>,
}

#[derive(Clone, PartialEq, Eq, serde::Serialize)]
pub(super) struct Status {
    display: usize,
    floating: bool,
    temporary: bool,
}

impl Bar {
    pub(super) fn status(&self) -> BTreeMap<String, Status> {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    // Report the actual parent, including the space/host fallback. Do not
    // overwrite the user's intended position when a display goes away.
    fn publish(&self, app: &AppHandle, desktop: &Desktop) {
        let next = desktop
            .entries
            .iter()
            .filter_map(|(key, entry)| {
                let actual = &entry.placement.saved.monitor;
                let index = desktop.screens.iter().position(|s| &s.id == actual)?;
                let floating = entry.win.parent == 0;
                let temporary = (floating && !entry.item.floating)
                    || entry
                        .item
                        .anchor
                        .as_ref()
                        .is_some_and(|p| &p.monitor != actual);
                Some((
                    key.clone(),
                    Status {
                        display: index + 1,
                        floating,
                        temporary,
                    },
                ))
            })
            .collect();
        let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if *status != next {
            *status = next;
            drop(status);
            let _ = app.emit_to("main", "changed", ());
        }
    }
}

#[derive(Clone)]
struct Item {
    key: String,
    title: String,
    badge: Badge,
    anchor: Option<DockPosition>,
    floating: bool,
}

fn items(app: &AppHandle) -> Vec<Item> {
    let rt = app.state::<Runtime>();
    let m = rt.guard();
    let s = &m.settings;
    if game::hide_overlays(&rt, s) || rt.stopped.load(Ordering::Acquire) {
        return vec![];
    }
    m.visible()
        .filter(|d| s.on_taskbar(d))
        .map(|d| {
            let pref = s.devices.get(&d.key);
            Item {
                key: d.key.clone(),
                title: format!("BatteryHub · {}", s.name(d)),
                badge: Badge::new(d, s),
                anchor: pref.and_then(|p| p.dock_position.clone()),
                floating: pref.is_some_and(|p| p.dock_floating),
            }
        })
        .collect()
}

#[tauri::command]
pub(super) fn taskbars() -> Vec<serde_json::Value> {
    screens::list()
        .into_iter()
        .map(|s| {
            serde_json::json!({
                "monitor": s.id,
                "primary": s.primary,
                "available": s.host.is_some(),
                "width": s.area.w,
                "height": s.area.h
            })
        })
        .collect()
}

const WAKE: u32 = WM_APP + 81;

fn wake(bar: &Bar) {
    let id = bar.thread.load(Ordering::Acquire);
    if id != 0 && id != u32::MAX {
        // SAFETY: simple wake-up. No borrowed data crosses threads.
        unsafe {
            PostThreadMessageW(id, WAKE, 0, 0);
        }
    }
}

pub(super) fn sync(app: &AppHandle) {
    let bar = app.state::<Bar>();
    if bar.thread.load(Ordering::Acquire) != 0 {
        wake(&bar);
        return;
    }
    if items(app).is_empty()
        || bar
            .thread
            .compare_exchange(0, u32::MAX, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return;
    }
    let handle = app.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("taskbar-devices".into())
        .spawn(move || run(handle))
    {
        bar.thread.store(0, Ordering::Release);
        let _ = app.emit_to("main", "notice", e.to_string());
    }
}

fn refresh_buttons(app: &AppHandle, screens: &[Screen]) {
    let hosts: Vec<_> = screens
        .iter()
        .filter_map(|s| s.host.as_ref().map(|h| h.hwnd))
        .collect();
    if hosts.is_empty() || app.state::<Bar>().reading.swap(true, Ordering::AcqRel) {
        return;
    }
    // UIA providers may synchronously contact a taskbar child. Never wait on
    // the window thread, even if the accessibility service is unresponsive.
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = screens::buttons(&hosts);
        let bar = app.state::<Bar>();
        *bar.buttons.lock().unwrap_or_else(|e| e.into_inner()) = result;
        bar.reading.store(false, Ordering::Release);
        wake(&bar);
    });
}

struct Entry {
    win: Window,
    item: Item,
    placement: Place,
}

struct Drag {
    key: String,
    origin: POINT,
    source: Bounds,
    dpi: u32,
    ghost: Option<Window>,
}

impl Drag {
    fn moved(&self, pt: POINT) -> bool {
        let threshold = (4 * self.dpi + 48) / 96;
        self.ghost.is_some()
            || pt
                .x
                .abs_diff(self.origin.x)
                .max(pt.y.abs_diff(self.origin.y))
                >= threshold
    }

    // Keep the original grab point under the cursor across monitors. The
    // preview is allowed to cross taskbar buttons and neighbouring devices.
    fn preview(&self, pt: POINT, dpi: u32) -> Bounds {
        let scale = |n: i32| (n * dpi as i32 + self.dpi as i32 / 2) / self.dpi as i32;
        Bounds {
            x: pt.x - scale(self.origin.x - self.source.x),
            y: pt.y - scale(self.origin.y - self.source.y),
            w: scale(self.source.w).max(1),
            h: scale(self.source.h).max(1),
        }
    }

    fn drop_point(&self, pt: POINT) -> (POINT, f64, f64) {
        (
            pt,
            f64::from(self.origin.x - self.source.x) / f64::from(self.source.w),
            f64::from(self.origin.y - self.source.y) / f64::from(self.source.h),
        )
    }
}

#[derive(Default)]
struct Desktop {
    entries: BTreeMap<String, Entry>,
    screens: Vec<Screen>,
    buttons: Vec<(isize, Bounds)>,
    scanned: Option<Instant>,
    light: bool,
    hover: Option<String>,
    hover_rect: Option<Bounds>,
    suppressed: Option<String>,
    drag: Option<Drag>,
}

impl Desktop {
    fn update(&mut self, app: &AppHandle) {
        let mut desired = items(app);
        if desired.is_empty() {
            if let Some(key) = self.hover.take() {
                on_badge(app, BadgeHover::Leave(key));
            }
            *self = Self::default();
            return;
        }
        self.light = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
            .map_or(self.light, |v| v != 0);
        let screens = screens::list();
        if screens != self.screens
            || self
                .scanned
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(12))
        {
            refresh_buttons(app, &screens);
            self.scanned = Some(Instant::now());
        }
        self.screens = screens;
        self.buttons = app
            .state::<Bar>()
            .buttons
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        // Keep unchanged entries in their own slots even if a neighbour
        // disappears, changes size or is dragged to a different screen.
        desired.sort_by_key(|item| {
            let changed = self
                .entries
                .get(&item.key)
                .is_none_or(|e| e.item.anchor != item.anchor || e.item.floating != item.floating);
            (changed, item.anchor.is_none())
        });
        let mut previous = std::mem::take(&mut self.entries);
        let mut taken = Vec::new();
        for item in desired {
            let Some(primary) = self.screens.first() else {
                break;
            };
            let old = previous.remove(&item.key);
            let prior = old
                .as_ref()
                .filter(|e| e.item.anchor.is_none() && e.placement.parent != 0)
                .map(|e| e.placement.saved.clone());
            let anchor = item.anchor.as_ref().or(prior.as_ref());
            let screen = anchor
                .and_then(|a| self.screens.iter().find(|s| s.id == a.monitor))
                .unwrap_or(primary);
            let target = Target {
                screen,
                buttons: &self.buttons,
                taken: &taken,
            };
            let mut place = target.place(&item, anchor, None, item.floating);
            let mut win = match old {
                Some(e)
                    if e.win.parent == place.parent
                        && e.win.valid()
                        && e.item.title == item.title =>
                {
                    e.win
                }
                _ => Window::create(place.parent, &item.title, false),
            };
            let hover = self.hover.as_ref() == Some(&item.key);
            if !win.show(place.rect, &item.badge, self.light, hover) {
                if place.parent == 0 {
                    continue;
                }
                batteryhub::trace("Taskbar unavailable, retrying with desktop badge");
                place = Target {
                    screen: &Screen {
                        host: None,
                        ..screen.clone()
                    },
                    buttons: &[],
                    taken: &taken,
                }
                .place(&item, anchor, None, false);
                win = Window::create(0, &item.title, false);
                if !win.show(place.rect, &item.badge, self.light, hover) {
                    continue;
                }
            }
            taken.push(place.rect);
            self.entries.insert(
                item.key.clone(),
                Entry {
                    win,
                    item,
                    placement: place,
                },
            );
        }
    }

    fn press(
        &mut self,
        app: &AppHandle,
        hwnd: windows_sys::Win32::Foundation::HWND,
        point: Option<POINT>,
    ) {
        let Some((key, entry)) = self.entries.iter().find(|(_, e)| e.win.hwnd == hwnd) else {
            return;
        };
        // A click or drag cancels even a cold, still-pending preview. Do not
        // reopen it over the drop position until the user leaves the badge.
        self.suppressed = Some(key.clone());
        on_badge(app, BadgeHover::Press);
        let Some(p) = point else { return };
        self.drag = Some(Drag {
            key: key.clone(),
            origin: p,
            source: entry.win.rect,
            dpi: self
                .screens
                .iter()
                .find(|s| s.area.contains(p))
                .map_or(96, |s| s.dpi),
            ghost: None,
        });
    }

    fn tick_drag(&mut self, app: &AppHandle, released: Option<POINT>) -> bool {
        let Some(mut drag) = self.drag.take() else {
            return false;
        };
        // Prefer the actual release position. Outside our non-activating child
        // the release may go to another process, so keep polling as a fallback.
        let mut pt = released.unwrap_or_default();
        // SAFETY: Win32 writes to a live POINT and returns current button state.
        let down = unsafe {
            if GetAsyncKeyState(VK_ESCAPE as i32) < 0 {
                return true;
            }
            if released.is_some() {
                false
            } else {
                if GetCursorPos(&mut pt) == 0 {
                    return true;
                }
                let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                    VK_RBUTTON
                } else {
                    VK_LBUTTON
                };
                GetAsyncKeyState(key as i32) < 0
            }
        };
        if !drag.moved(pt) {
            if !down {
                reveal(app, &format!("device:{}", drag.key));
                return true;
            }
            self.drag = Some(drag);
            return false;
        }
        let Some(entry) = self.entries.get(&drag.key) else {
            return true;
        };
        let Some(screen) = self.screens.iter().find(|s| s.area.contains(pt)) else {
            return true;
        };
        if down {
            let rect = drag.preview(pt, screen.dpi);
            let first = drag.ghost.is_none();
            let ghost = drag
                .ghost
                .get_or_insert_with(|| Window::create(0, "BatteryHub · Drag", true));
            if ghost.rect != rect && !ghost.show(rect, &entry.item.badge, self.light, true) {
                return true;
            }
            if first {
                entry.win.hide();
            }
            self.drag = Some(drag);
            return false;
        }

        // Fit, avoid controls and resolve collisions only once, at release.
        let floating = !screen.host.as_ref().is_some_and(|h| h.area.contains(pt));
        let taken: Vec<_> = self
            .entries
            .values()
            .filter(|e| e.item.key != drag.key)
            .map(|e| e.win.rect)
            .collect();
        let place = Target {
            screen,
            buttons: &self.buttons,
            taken: &taken,
        }
        .place(&entry.item, None, Some(drag.drop_point(pt)), floating);
        let rt = app.state::<Runtime>();
        let mut m = rt.guard();
        if !game::hide_overlays(&rt, &m.settings)
            && m.visible()
                .any(|d| d.key == drag.key && m.settings.on_taskbar(d))
        {
            let pref = m.settings.edit(&drag.key);
            if pref.dock_position.as_ref() == Some(&place.saved) && pref.dock_floating == floating {
                return true;
            }
            pref.dock_position = Some(place.saved);
            pref.dock_floating = floating;
            m.persist(true);
            let error = m.error.clone();
            drop(m);
            if let Some(error) = error {
                let _ = app.emit_to("main", "notice", error);
            }
            let _ = app.emit("changed", ());
        }
        true
    }

    fn check_hover(&mut self, app: &AppHandle) {
        let mut p = POINT::default();
        // SAFETY: only compare the returned handle with our own live windows.
        let key = unsafe {
            if GetCursorPos(&mut p) == 0 {
                return;
            }
            let h = WindowFromPoint(p);
            self.entries
                .iter()
                .find_map(|(key, e)| (e.win.hwnd == h).then(|| key.clone()))
        };
        if key != self.suppressed {
            self.suppressed = None;
        }
        let rect = key
            .as_ref()
            .and_then(|k| self.entries.get(k))
            .map(|e| e.win.rect);
        if key != self.hover || rect != self.hover_rect {
            let old = std::mem::replace(&mut self.hover, key);
            self.hover_rect = rect;
            if let (Some(key), Some(r)) = (&self.hover, rect) {
                if self.suppressed.is_none() {
                    on_badge(
                        app,
                        BadgeHover::Enter {
                            key: key.clone(),
                            x: r.x,
                            y: r.y,
                            width: r.w,
                            height: r.h,
                        },
                    );
                }
            } else if let Some(key) = &old {
                on_badge(app, BadgeHover::Leave(key.clone()));
            }
            for k in [old.as_ref(), self.hover.as_ref()].into_iter().flatten() {
                if let Some(e) = self.entries.get_mut(k) {
                    e.win.show(
                        e.win.rect,
                        &e.item.badge,
                        self.light,
                        self.hover.as_ref() == Some(k),
                    );
                }
            }
        }
    }
}

fn run(app: AppHandle) {
    let bar = app.state::<Bar>();
    let rt = app.state::<Runtime>();
    let mut desktop = Desktop::default();
    let mut msg = MSG::default();
    // SAFETY: only this thread consumes messages from its own queue.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        window::register();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        bar.thread.store(GetCurrentThreadId(), Ordering::Release);
    }
    let mut dirty = true;
    let mut last = Instant::now();
    while !rt.stopped.load(Ordering::Acquire) {
        let mut notified = false;
        let mut released = None;
        // SAFETY: messages are dispatched only on this GUI thread. No monitor
        // lock or UIA call is held while calling window procedures.
        while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            match msg.message {
                WAKE | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => notified = true,
                WM_QUIT => return,
                WM_LBUTTONDOWN if desktop.drag.is_none() => {
                    desktop.press(&app, msg.hwnd, Some(msg.pt))
                }
                WM_LBUTTONUP if desktop.drag.is_some() => {
                    released = Some(msg.pt);
                    // Finish this gesture before another queued button-down.
                    break;
                }
                WM_RBUTTONDOWN if desktop.drag.is_none() => desktop.press(&app, msg.hwnd, None),
                WM_RBUTTONUP => {
                    if let Some((key, _)) =
                        desktop.entries.iter().find(|(_, e)| e.win.hwnd == msg.hwnd)
                    {
                        reveal(&app, &format!("taskbar:{key}"));
                    }
                }
                _ => unsafe {
                    DispatchMessageW(&msg);
                },
            }
        }
        // A deferred refresh stays dirty while dragging. Check settings only
        // on a new notification, never on every movement tick.
        if notified
            && desktop.drag.is_some()
            && rt.game_active.load(Ordering::Acquire)
            && game::hide_overlays(&rt, &rt.guard().settings)
        {
            desktop.drag = None;
        }
        dirty |= notified;
        dirty |= desktop.tick_drag(&app, released);
        let delay = if desktop.drag.is_some() {
            8
        } else {
            if dirty || last.elapsed() >= Duration::from_secs(1) {
                desktop.update(&app);
                bar.publish(&app, &desktop);
                last = Instant::now();
                dirty = false;
            }
            desktop.check_hover(&app);
            if desktop.entries.is_empty() && desktop.screens.is_empty() {
                u32::MAX
            } else if desktop.hover.is_some() {
                90
            } else {
                1000
            }
        };
        // SAFETY: no event handles are supplied. Wake on queued input, IPC
        // updates, or the next display/Explorer check while badges exist.
        unsafe {
            MsgWaitForMultipleObjectsEx(0, null(), delay, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example_drag() -> Drag {
        Drag {
            key: "mouse".into(),
            source: Bounds {
                x: 400,
                y: 100,
                w: 120,
                h: 32,
            },
            origin: POINT { x: 430, y: 108 },
            dpi: 96,
            ghost: None,
        }
    }

    #[test]
    fn preview_tracks_each_pixel_even_between_distant_taskbar_gaps() {
        let drag = example_drag();
        assert_eq!(drag.preview(drag.origin, 96), drag.source);
        for x in [739, 740] {
            let rect = drag.preview(POINT { x: x + 30, y: 1050 }, 96);
            assert_eq!((rect.x, rect.y), (x, 1042));
        }
        let pt = POINT { x: -800, y: -190 };
        let rect = drag.preview(pt, 144);
        assert_eq!(
            rect,
            Bounds {
                x: -845,
                y: -202,
                w: 180,
                h: 48
            }
        );
        let (_, fx, fy) = drag.drop_point(pt);
        assert_eq!((fx, fy), (0.25, 0.25));
    }

    #[test]
    fn click_slop_scales_with_the_source_display() {
        let mut drag = example_drag();
        for dpi in [96, 120, 144, 192, 384] {
            drag.dpi = dpi;
            let threshold = dpi as i32 / 24;
            let POINT { x, y } = drag.origin;
            assert!(!drag.moved(POINT {
                x: x - threshold + 1,
                y: y + threshold - 1
            }));
            assert!(drag.moved(POINT {
                x: x - threshold,
                y
            }));
            assert!(drag.moved(POINT {
                x,
                y: y + threshold
            }));
        }
    }
}
