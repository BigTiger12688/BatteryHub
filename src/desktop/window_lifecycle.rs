//! Main window activation runs on the UI thread. The monitor and the tray
//! remain usable before the first WebView exists and after a renderer exit.
use super::*;
use tauri::WebviewWindow;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, ProcessFailedEventHandler};
use windows::core::Interface;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindowVisible, SW_HIDE, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, ShowWindow,
};

#[derive(Default)]
struct Activation {
    opening: bool,
    retiring: bool,
    ready: bool,
    pending: Option<String>,
    pending_shortcut: Option<String>,
    history_selection: Option<String>,
    reopen: bool,
    last_recovery: Option<Instant>,
    placement: Option<display::Placement>,
}

impl Activation {
    fn request(&mut self, route: &str) {
        if route != "open" {
            self.pending = Some(route.to_owned());
        }
    }

    fn take_route(&mut self) -> Option<String> {
        if self.ready {
            self.pending.take()
        } else {
            None
        }
    }

    // WebView construction pumps messages. Keep a hotkey request provisional
    // until we can recheck the foreground, without replacing a restored page
    // or a direct click that arrived during construction.
    fn begin(&mut self, route: String, shortcut: bool) -> bool {
        if shortcut {
            if (self.opening || self.reopen) && self.pending_shortcut.is_none() {
                return false;
            }
            self.pending_shortcut = Some(route);
        } else {
            self.pending_shortcut = None;
            self.request(&route);
        }
        if self.retiring {
            self.reopen = true;
            return false;
        }
        !std::mem::replace(&mut self.opening, true)
    }

    fn finish(&mut self, shortcuts_allowed: bool) -> bool {
        self.opening = false;
        if let Some(route) = self.pending_shortcut.take() {
            if !shortcuts_allowed {
                return false;
            }
            self.request(&route);
        }
        true
    }

    fn after_destroy(&mut self) -> Option<(String, bool)> {
        self.retiring = false;
        self.ready = false;
        if !std::mem::take(&mut self.reopen) {
            return None;
        }
        Some(match self.pending_shortcut.take() {
            Some(route) => (route, true),
            None => ("open".into(), false),
        })
    }
}

#[derive(Default)]
pub(super) struct Main(Mutex<Activation>);

impl Main {
    fn lock(&self) -> MutexGuard<'_, Activation> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn dispatch(window: &WebviewWindow) {
    let main = window.state::<Main>();
    let route = main.lock().take_route();
    if let Some(route) = route
        && let Err(e) = window.emit_to("main", "route", &route)
    {
        main.lock().pending.get_or_insert(route);
        batteryhub::trace(&format!("window route failed: {e}"));
    }
}

// A cold start can receive a history, support, settings or device request
// before React has subscribed to events and applied the initial snapshot.
#[tauri::command]
pub(super) fn window_ready(window: WebviewWindow) -> Option<String> {
    if window.label() == "main" {
        let selected = {
            let main = window.state::<Main>();
            let mut state = main.lock();
            state.ready = true;
            state.history_selection.take()
        };
        dispatch(&window);
        batteryhub::trace("window main ready");
        return selected;
    }
    None
}

// Accessibility focus can move out of WebView2 without leaving the native
// window. Only report whether the caller itself is still in front.
#[tauri::command]
pub(super) fn window_in_foreground(window: WebviewWindow) -> bool {
    window.hwnd().is_ok_and(|handle| {
        // SAFETY: GetForegroundWindow takes no arguments. We compare handles
        // without dereferencing them or changing the foreground window.
        unsafe { GetForegroundWindow() == handle.0 }
    })
}

// React opts in only for a restorable read-only page. Never close a
// minimized, maximized or newly reactivated window due to a stale timeout.
#[tauri::command]
pub(super) fn window_release(window: WebviewWindow, page: String, selected: Option<String>) {
    if window.label() != "main"
        || !matches!(page.as_str(), "overview" | "history")
        || window.is_visible().unwrap_or(true)
        || window.is_minimized().unwrap_or(true)
        || window.is_maximized().unwrap_or(true)
    {
        return;
    }
    let Ok(placement) = display::Placement::remember(&window) else {
        return;
    };
    let main = window.state::<Main>();
    {
        let mut state = main.lock();
        if state.opening || state.retiring || !state.ready || state.pending.is_some() {
            return;
        }
        state.retiring = true;
        state.placement = Some(placement);
        // Retain only an opaque device key, in memory, until the next WebView
        // subscribes. Never persist searches, drafts or captured packets.
        state.history_selection = selected.filter(|key| !key.is_empty());
        state.pending = Some(page);
    }
    if let Err(e) = window.destroy() {
        let mut state = main.lock();
        state.retiring = false;
        state.pending = None;
        state.placement = None;
        state.history_selection = None;
        batteryhub::trace(&format!("window main idle release failed: {e}"));
    } else {
        batteryhub::trace("window main idle release");
    }
}

fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let rt = app.state::<Runtime>();
    let title = {
        let m = rt.guard();
        crate::shell_tray::main_title(&language(&m.settings), m.demo)
    };
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .initialization_script(if cfg!(feature = "ms-store") {
            "window.__BATTERYHUB_STORE__ = true;"
        } else {
            ""
        })
        .title(title)
        .decorations(false)
        .shadow(false)
        .inner_size(1120., 758.)
        .min_inner_size(480., 360.)
        .prevent_overflow()
        .center()
        .visible(false)
        .build()?;
    platform::style_frame(&window);
    let placement = app.state::<Main>().lock().placement.take();
    if !placement.is_some_and(|saved| saved.restore(&window).is_ok()) {
        let _ = display::fit(&window);
    }
    let app = app.clone();
    if let Err(e) = window.with_webview(move |view| {
        // SAFETY: the controller and the callback are both used on their STA.
        unsafe {
            let Ok(core) = view.controller().CoreWebView2() else {
                return;
            };
            let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                args.ProcessFailedKind(&mut kind)?;
                batteryhub::trace(&format!(
                    "window main WebView2 process failure kind={}",
                    kind.0
                ));
                // A slow renderer can still have unsaved work. Only an actual
                // browser or top-level renderer exit warrants replacing the page.
                if matches!(
                    kind,
                    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                        | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                ) {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let handle = app.clone();
                        let _ = app.run_on_main_thread(move || recover(&handle));
                    });
                }
                Ok(())
            }));
            if let Err(e) = core.add_ProcessFailed(&handler, &mut 0) {
                batteryhub::trace(&format!("window process listener failed: {e}"));
            }
        }
    }) {
        batteryhub::trace(&format!("window WebView2 access failed: {e}"));
    }
    Ok(window)
}

fn recover(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let visible = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true);
    let main = app.state::<Main>();
    {
        let mut state = main.lock();
        if state.retiring {
            return;
        }
        state.retiring = true;
        state.ready = false;
        // Stop a crash loop. A manual tray click always gets another attempt.
        state.reopen = visible
            && state
                .last_recovery
                .is_none_or(|t| t.elapsed() > Duration::from_secs(30));
        state.last_recovery = Some(Instant::now());
    }
    if let Err(e) = window.destroy() {
        {
            let mut state = main.lock();
            state.retiring = false;
            state.reopen = false;
        }
        batteryhub::trace(&format!("window destroy failed: {e}"));
        let _ = window.reload();
    }
}

pub(super) fn destroyed(app: &AppHandle) {
    let reopen = app.state::<Main>().lock().after_destroy();
    if let Some((route, shortcut)) = reopen {
        activate(app, &route, shortcut);
    }
}

// Lower the engine's memory target without freezing JS. USB capture and update
// callbacks must be able to finish while the same React tree holds draft edits.
fn foreground(window: &WebviewWindow, visible: bool) {
    if let Err(e) = window.with_webview(move |view| {
        // SAFETY: use COM interfaces strictly within the UI-thread callback.
        unsafe {
            let controller = view.controller();
            if let Err(e) = controller.SetIsVisible(visible) {
                batteryhub::trace(&format!("window controller visibility failed: {e}"));
            }
            if let Ok(view) = controller
                .CoreWebView2()
                .and_then(|v| v.cast::<ICoreWebView2_19>())
            {
                let target = if visible {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                };
                if let Err(e) = view.SetMemoryUsageTargetLevel(target) {
                    batteryhub::trace(&format!("window memory target failed: {e}"));
                }
            }
        }
    }) {
        batteryhub::trace(&format!("window controller unavailable: {e}"));
    }
}

pub(super) fn hide(window: &tauri::Window) {
    if let Err(e) = window.hide() {
        batteryhub::trace(&format!("window hide failed: {e}"));
    }
    if let Ok(hwnd) = window.hwnd() {
        // SAFETY: an external ShowWindow can desynchronize Tao's visible flag.
        unsafe {
            if IsWindowVisible(hwnd.0) != 0 {
                ShowWindow(hwnd.0, SW_HIDE);
            }
        }
    }
    if let Some(main) = window.get_webview_window("main") {
        foreground(&main, false);
    }
}

fn show(window: &WebviewWindow) -> tauri::Result<()> {
    let hwnd = window.hwnd()?.0;
    foreground(window, true);
    // Keep Tao's cached visibility flag in sync so the next close really
    // hides the window. Fall back to Win32 if its cache was out of date.
    window.show()?;
    // SAFETY: all operations target this live top-level window on its owner
    // thread. SW_RESTORE on a maximized window would lose the maximized state.
    unsafe {
        if IsIconic(hwnd) != 0 {
            window.unminimize()?;
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
        }
        if IsWindowVisible(hwnd) == 0 {
            ShowWindow(hwnd, SW_SHOW);
        }
        let _ = display::recover(window);
        SetForegroundWindow(hwnd);
        window.set_focus()?;
        batteryhub::trace(&format!(
            "window main visible={} minimized={} foreground={}",
            IsWindowVisible(hwnd) != 0,
            IsIconic(hwnd) != 0,
            GetForegroundWindow() == hwnd
        ));
    }
    Ok(())
}

fn shortcut_allowed(app: &AppHandle) -> bool {
    !app.state::<Runtime>().game_active.load(Ordering::Acquire) && !game::fullscreen()
}

pub(super) fn toggle_shortcut(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if handle.state::<Runtime>().stopped.load(Ordering::Acquire) || !shortcut_allowed(&handle) {
            return;
        }
        if let Some(main) = handle.get_webview_window("main")
            && let Ok(hwnd) = main.hwnd()
            // SAFETY: the window belongs to this application on this thread.
            && unsafe { IsWindowVisible(hwnd.0) != 0 && IsIconic(hwnd.0) == 0 }
        {
            hide(&main.as_ref().window());
        } else {
            reveal_shortcut(&handle, "open");
        }
    });
}

pub(super) fn reveal(app: &AppHandle, route: &str) {
    activate(app, route, false);
}

pub(super) fn reveal_shortcut(app: &AppHandle, route: &str) {
    activate(app, route, true);
}

fn activate(app: &AppHandle, route: &str, shortcut: bool) {
    let handle = app.clone();
    let route = route.to_owned();
    if let Err(e) = app.run_on_main_thread(move || {
        let rt = handle.state::<Runtime>();
        if rt.stopped.load(Ordering::Acquire) || (shortcut && !shortcut_allowed(&handle)) {
            return;
        }
        let main = handle.state::<Main>();
        if !main.lock().begin(route, shortcut) {
            return;
        }
        // WebView2 creation pumps native messages. Never hold the activation
        // lock through it, and coalesce reentrant opens into one window.
        let window = handle
            .get_webview_window("main")
            .map_or_else(|| build(&handle), Ok);
        // A game may have entered full screen during a cold start. The new
        // WebView starts hidden and can be reused by the next explicit open.
        let allowed = !shortcut || shortcut_allowed(&handle);
        if !main.lock().finish(allowed) || rt.stopped.load(Ordering::Acquire) {
            return;
        }
        if let Err(e) = window.and_then(|w| {
            show(&w)?;
            dispatch(&w);
            Ok(())
        }) {
            batteryhub::trace(&format!("window main activation failed: {e}"));
            crate::shell_tray::notify(&handle, "BatteryHub", &e.to_string());
        }
    }) {
        batteryhub::trace(&format!("window activation dispatch failed: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_fullscreen_switch_cancels_only_the_shortcut_and_preserves_history() {
        let mut state = Activation::default();
        state.request("history");
        assert!(state.begin("settings".into(), true));
        assert!(!state.begin("device:test".into(), true));
        assert!(!state.finish(false));
        assert!(!state.opening && state.pending_shortcut.is_none());
        assert!(state.begin("open".into(), false));
        assert!(state.finish(false));
        state.ready = true;
        assert_eq!(state.take_route().as_deref(), Some("history"));
        assert!(state.begin("settings".into(), true));
        assert!(state.finish(true));
        assert_eq!(state.take_route().as_deref(), Some("settings"));
    }

    #[test]
    fn tray_click_wins_over_queued_hotkeys_in_either_order_during_creation() {
        for hotkey_first in [false, true] {
            let mut state = Activation::default();
            let click = ("history", false);
            let key = ("settings", true);
            let (first, second) = if hotkey_first {
                (key, click)
            } else {
                (click, key)
            };
            assert!(state.begin(first.0.into(), first.1));
            assert!(!state.begin(second.0.into(), second.1));
            assert!(state.finish(false));
            state.ready = true;
            assert_eq!(state.take_route().as_deref(), Some("history"));
        }
    }

    #[test]
    fn deferred_hotkey_stays_conditional_when_the_hidden_webview_is_retiring() {
        let mut state = Activation {
            retiring: true,
            ..Default::default()
        };
        assert!(!state.begin("settings".into(), true));
        assert_eq!(state.after_destroy(), Some(("settings".into(), true)));
        assert!(state.after_destroy().is_none());
        state.retiring = true;
        assert!(!state.begin("settings".into(), true));
        assert!(!state.begin("overview".into(), false));
        assert_eq!(state.after_destroy(), Some(("open".into(), false)));
        state.ready = true;
        assert_eq!(state.take_route().as_deref(), Some("overview"));
    }

    #[test]
    fn cold_start_defers_explicit_route_until_the_page_subscribes() {
        let mut state = Activation::default();
        state.request("settings");
        state.request("device:test");
        state.request("open");
        assert_eq!(state.take_route(), None);
        state.ready = true;
        assert_eq!(state.take_route().as_deref(), Some("device:test"));
        assert_eq!(state.take_route(), None);
        state.request("history");
        assert_eq!(state.take_route().as_deref(), Some("history"));
        state.request("open");
        assert_eq!(state.take_route(), None);
    }
}
