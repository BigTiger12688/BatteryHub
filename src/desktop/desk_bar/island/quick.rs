//! The shortcut worker owns the hold. A separate, passive host renders the
//! same React tray list without taking over a pinned or hovered window.
use super::super::{Bar, Bounds, Runtime, shortcuts::DesktopKeys};
use super::{screens, target};
use crate::desktop::window_lifecycle;
use batteryhub::monitor::QuickView;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

#[derive(Clone, PartialEq, Eq)]
pub(in crate::desktop::desk_bar) struct Request {
    ticket: u32,
    work: Bounds,
    dpi: u32,
    config: QuickView,
}

impl Request {
    fn placement(&self, width: u32, height: u32) -> Bounds {
        let scale = |n: u32| {
            (u64::from(n) * u64::from(self.dpi))
                .div_ceil(96)
                .min(i32::MAX as u64) as i32
        };
        let work = self.work;
        let w = scale(width).clamp(1, work.w.max(1));
        let h = scale(height).clamp(1, work.h.max(1));
        let align = |space: i32, pos: u8| {
            let pad = scale(12).min(space / 2);
            pad + ((i64::from(space - 2 * pad) * i64::from(pos.min(100)) + 50) / 100) as i32
        };
        Bounds {
            x: work.x + align(work.w - w, self.config.x),
            y: work.y + align(work.h - h, self.config.y),
            w,
            h,
        }
    }
}

fn current(app: &AppHandle) -> Option<Request> {
    app.state::<Bar>()
        .quick
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub(in crate::desktop::desk_bar) fn viewport(app: &AppHandle) -> Option<serde_json::Value> {
    let req = current(app)?;
    let logical = |v: i32| (i64::from(v) * 96 / i64::from(req.dpi)).max(1);
    Some(
        serde_json::json!({"ticket":req.ticket, "width":logical(req.work.w), "height":logical(req.work.h)}),
    )
}

// A wide panel moving to a six-pixel tab at a monitor seam would still
// belong to the old screen if the first move kept its old size. Apply the
// full destination twice, since WM_DPICHANGED may adjust the first rectangle.
pub(super) fn place(hwnd: HWND, rect: Bounds, valid: impl Fn() -> bool) -> bool {
    // SAFETY: the caller borrows the host on its owner thread. Neither move
    // activates the window. A late response cannot show a released hold.
    unsafe {
        if !valid()
            || SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            ) == 0
        {
            return false;
        }
        valid()
            && SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            ) != 0
    }
}

pub(in crate::desktop::desk_bar) fn present(
    window: &WebviewWindow,
    ticket: u32,
    width: u32,
    height: u32,
) {
    let app = window.app_handle();
    let Some(req) = current(app).filter(|r| r.ticket == ticket) else {
        return;
    };
    if let Ok(handle) = window.hwnd() {
        // SAFETY: inspect the live non-activating host on its UI thread.
        let hidden = unsafe { IsWindowVisible(handle.0 as HWND) == 0 };
        place(handle.0 as HWND, req.placement(width, height), || {
            current(app).is_some_and(|r| r.ticket == ticket)
        });
        if current(app).is_some_and(|r| r.ticket == ticket) {
            window_lifecycle::enter(window, hidden);
        }
    }
}

fn host(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(window) = app.get_webview_window("quick") {
        return Some(window);
    }
    let window =
        WebviewWindowBuilder::new(app, "quick", WebviewUrl::App("index.html#quick".into()))
            .title("BatteryHub")
            .inner_size(344., 116.)
            .decorations(false)
            .resizable(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .focused(false)
            .focusable(false)
            .build()
            .ok()?;
    // Never display a host that could absorb clicks from the foreground game.
    if window.set_ignore_cursor_events(true).is_err() {
        let _ = window.destroy();
        return None;
    }
    Some(window)
}

#[derive(Default)]
pub(in crate::desktop::desk_bar) struct QuickOverlay {
    bound: bool,
    held: bool,
    ticket: u32,
    dirty: bool,
    screen: Option<super::Screen>,
}

impl QuickOverlay {
    pub fn display_changed(&mut self) {
        self.screen = None;
        self.dirty = true;
    }

    fn release(&mut self, app: &AppHandle) {
        self.held = false;
        self.screen = None;
        *app.state::<Bar>()
            .quick
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if current(&handle).is_none()
                && let Some(window) = handle.get_webview_window("quick")
            {
                // The request is already invalid. Keep React's last box mounted
                // for the exit only. This host never accepts clicks or focus.
                window_lifecycle::exit(&window, |window| {
                    if current(window.app_handle()).is_some() {
                        return;
                    }
                    if let Ok(hwnd) = window.hwnd() {
                        // SAFETY: pair SWP_SHOWWINDOW with a direct hide. Tao
                        // can still consider this non-activating window hidden.
                        unsafe { ShowWindow(hwnd.0 as HWND, SW_HIDE) };
                    }
                    let _ = window.emit_to("quick", "quick-change", ());
                });
            }
        });
    }

    pub fn check_release(&mut self, app: &AppHandle, keys: &DesktopKeys) {
        if self.held && !keys.quick_down() {
            self.release(app)
        }
    }

    fn publish(&mut self, app: &AppHandle, keys: &DesktopKeys) -> bool {
        let config = {
            let rt = app.state::<Runtime>();
            let Ok(m) = rt.monitor.try_lock() else {
                return false;
            };
            m.settings.quick_view.clone()
        };
        let previous = current(app);
        if self.screen.is_none()
            || previous
                .as_ref()
                .is_none_or(|r| r.config.monitor != config.monitor)
        {
            self.screen = target(&screens::list(false), &config.monitor).cloned();
        }
        let Some(screen) = &self.screen else {
            self.release(app);
            return true;
        };
        if !keys.quick_down() {
            self.release(app);
            return true;
        }
        let req = Request {
            ticket: self.ticket.wrapping_add(1),
            work: screen.work,
            dpi: screen.dpi.max(1),
            config,
        };
        if !self.dirty
            && previous
                .as_ref()
                .is_some_and(|r| r.work == req.work && r.dpi == req.dpi && r.config == req.config)
        {
            return true;
        }
        self.ticket = req.ticket;
        *app.state::<Bar>()
            .quick
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(req);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if current(&handle).is_some()
                && let Some(window) = host(&handle)
            {
                // The next keyed React tree owns its entrance. Do not animate
                // the released key's cached layout while awaiting quick-change.
                window_lifecycle::cancel_exit("quick");
                let _ = window.emit_to("quick", "quick-change", ());
            }
        });
        true
    }

    pub fn tick(
        &mut self,
        app: &AppHandle,
        keys: &DesktopKeys,
        notified: bool,
        pressed: bool,
    ) -> u32 {
        self.check_release(app, keys);
        let bound = keys.quick_bound();
        if self.bound != bound {
            self.bound = bound;
            // Only the explicitly enabled shortcut needs a warm webview.
            // No snapshots, listeners for readings or timers run while hidden.
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                if bound {
                    host(&handle);
                } else if let Some(window) = handle.get_webview_window("quick") {
                    window_lifecycle::cancel_exit("quick");
                    let _ = window.destroy();
                }
            });
        }
        if pressed && !self.held && keys.quick_down() {
            self.held = true;
            self.dirty = true;
        }
        if !self.held {
            return u32::MAX;
        }
        if self.dirty || notified {
            self.dirty = !self.publish(app, keys)
        }
        if !super::super::LAST_RAISED
            .replace(std::ptr::null_mut())
            .is_null()
        {
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(window) = handle.get_webview_window("quick")
                    && let Ok(hwnd) = window.hwnd()
                {
                    // SAFETY: only restore Z order, never show a hidden window.
                    unsafe {
                        SetWindowPos(
                            hwnd.0 as HWND,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE,
                        );
                    }
                }
            });
        }
        8
    }
}

// Use an isolated passive surface to exercise the real Windows placement path.
#[cfg(test)]
pub(super) fn verify_quick_window() {
    use windows_sys::Win32::Foundation::RECT;
    // SAFETY: only query foreground state on the isolated test desktop.
    let before = unsafe { GetForegroundWindow() };
    for (dpi, x, y, w, h) in [
        (96, 0, 0, 1920, 1040),
        (120, -1536, -368, 1536, 824),
        (144, 1920, -720, 1080, 1860),
        (216, 0, -1440, 2560, 1440),
    ] {
        let work = Bounds { x, y, w, h };
        let window = super::Surface::new(true).unwrap();
        for (x, y) in [(0, 100), (100, 0), (50, 50), (63, 25)] {
            let req = Request {
                ticket: 1,
                dpi,
                work,
                config: QuickView {
                    x,
                    y,
                    ..Default::default()
                },
            };
            let rect = req.placement(344, 302);
            assert!(
                rect.x >= work.x
                    && rect.y >= work.y
                    && rect.x + rect.w <= work.x + w
                    && rect.y + rect.h <= work.y + h
            );
            if x == 50 {
                assert!((2 * (rect.x - work.x) + rect.w - w).abs() <= 1)
            }
            if y == 50 {
                assert!((2 * (rect.y - work.y) + rect.h - h).abs() <= 1)
            }
            place(window.handle, rect, || false);
            // SAFETY: the isolated window belongs to this thread.
            unsafe { assert_eq!(IsWindowVisible(window.handle), 0) }
            place(window.handle, rect, || true);
            let mut actual = RECT::default();
            // SAFETY: test-only queries and hide on the same window.
            unsafe {
                assert_ne!(GetWindowRect(window.handle, &mut actual), 0);
                assert_eq!(Bounds::from(actual), rect);
                assert_eq!(
                    SendMessageW(window.handle, WM_NCHITTEST, 0, 0),
                    HTTRANSPARENT as isize
                );
                assert_eq!(GetForegroundWindow(), before);
                ShowWindow(window.handle, SW_HIDE);
            }
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "briefly shows the actual passive WebView2 shortcut with demo devices"]
fn quick_webview_roundtrip() {
    use crate::desktop::{self, desk_bar};
    use std::{
        thread,
        time::{Duration, Instant},
    };
    let monitor = batteryhub::monitor::Monitor::open(true);
    let app = desktop::desktop_builder()
        .any_thread()
        .manage(desktop::desktop_runtime(monitor, false))
        .manage(Bar::default())
        .invoke_handler(tauri::generate_handler![
            desktop::snapshot,
            desk_bar::quick_viewport,
            desk_bar::quick_ready,
            window_lifecycle::finish_window_exit
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let window = host(&handle).expect("create passive quick host");
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut overlay = QuickOverlay::default();
                    let hwnd = window.hwnd().unwrap().0 as HWND;
                    let wait = |visible: bool| {
                        let start = Instant::now();
                        // SAFETY: inspect this test's top level window only.
                        while unsafe { IsWindowVisible(hwnd) != 0 } != visible {
                            assert!(
                                start.elapsed() < Duration::from_secs(10),
                                "visibility did not reach {visible}"
                            );
                            thread::sleep(Duration::from_millis(10));
                        }
                    };
                    wait(false);
                    let displays = screens::list(false);
                    let screen = target(&displays, "").unwrap();
                    for ticket in 1..=2 {
                        let start = Instant::now();
                        *handle.state::<Bar>().quick.lock().unwrap() = Some(Request {
                            ticket,
                            work: screen.work,
                            dpi: screen.dpi,
                            config: QuickView::default(),
                        });
                        window.emit_to("quick", "quick-change", ()).unwrap();
                        wait(true);
                        // SAFETY: read only window attributes and focus.
                        unsafe {
                            assert_ne!(GetForegroundWindow(), hwnd);
                            assert_ne!(
                                GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT,
                                0
                            );
                        }
                        let size = window.inner_size().unwrap();
                        eprintln!(
                            "quick {ticket} visible in {:?}, size {size:?}",
                            start.elapsed()
                        );
                        assert!(size.height > 116);
                        overlay.release(&handle);
                        wait(false);
                        // A late frame from the previous press must be ignored.
                        present(&window, ticket, 344, 116);
                        wait(false);
                    }
                }));
                handle.exit(i32::from(result.is_err()));
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap();
    assert_eq!(app.run_return(|_, _| {}), 0);
}
