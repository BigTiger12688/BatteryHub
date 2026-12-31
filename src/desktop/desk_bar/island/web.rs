//! Non-activating WebView host. Only the desk bar thread decides what to show.
//! The WebView acknowledges a committed DOM before the HWND is revealed.
use super::super::{Bar, Bounds, ISLAND_INPUT, post};
use super::{Hit, Island, absolute, quick};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows_sys::Win32::Foundation::HWND;

#[derive(Default)]
pub(in crate::desktop::desk_bar) struct Bridge(Mutex<State>);

#[derive(Default)]
struct State {
    starting: Option<Instant>,
    ready: bool,
    failed: bool,
    ticket: u32,
    frame: Option<(Bounds, bool, Value)>,
    pending: Option<Instant>,
    // A frame request can be superseded before its UI-thread callback runs.
    // Track the last HWND placement separately from the desired frame.
    placed: Option<Bounds>,
    invalidated: bool,
    exiting: bool,
    input: VecDeque<Input>,
}

enum Input {
    Enter,
    Leave,
    Hit(Hit),
    Scroll(i16),
}

impl State {
    fn invalidate(&mut self) {
        self.input.clear();
        if self.frame.is_some() && !self.invalidated {
            self.ticket = self.ticket.wrapping_add(1);
            self.invalidated = true;
            self.pending = None;
        }
    }

    fn needs_release(&self, bounds: Bounds, through: bool) -> bool {
        self.placed.is_some_and(|old| {
            through
                || self.invalidated
                || old.x < bounds.x
                || old.y < bounds.y
                || old.x + old.w > bounds.x + bounds.w
                || old.y + old.h > bounds.y + bounds.h
        })
    }

    fn awaiting(&self, ticket: u32) -> bool {
        self.ticket == ticket && !self.failed && !self.invalidated && self.pending.is_some()
    }
}
impl Bridge {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn presenting(&self) -> bool {
        self.state().frame.is_some()
    }

    pub(in crate::desktop::desk_bar) fn invalidate(&self) {
        self.state().invalidate();
    }

    pub(super) fn pointer_left(&self) -> bool {
        let s = self.state();
        !s.invalidated
            && s.pending.is_none()
            && s.frame.is_some()
            && s.placed
                .is_some_and(|b| super::cursor().is_some_and(|p| !b.contains(p)))
    }

    // None while booting, false on failure (use the native renderer).
    pub(super) fn available(&self, app: &AppHandle) -> Option<bool> {
        let mut s = self.state();
        if s.failed {
            return Some(false);
        }
        if s.pending
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
        {
            drop(s);
            fail(app);
            return Some(false);
        }
        if s.ready {
            return Some(true);
        }
        if let Some(t) = s.starting {
            // A slow first launch should not permanently disable the WebView.
            // The native renderer can carry on until the ready event arrives.
            return (t.elapsed() > Duration::from_secs(3)).then_some(false);
        }
        s.starting = Some(Instant::now());
        drop(s);
        let a = app.clone();
        if app
            .run_on_main_thread(move || {
                let result = WebviewWindowBuilder::new(
                    &a,
                    "island",
                    WebviewUrl::App("index.html#island".into()),
                )
                .title("BatteryHub")
                .inner_size(142., 36.)
                .decorations(false)
                .resizable(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible(false)
                .focused(false)
                .focusable(false)
                .build();
                if result.is_err() {
                    fail(&a)
                }
            })
            .is_err()
        {
            fail(app);
            return Some(false);
        }
        None
    }

    fn show(&self, app: &AppHandle, bounds: Bounds, through: bool, frame: Value) {
        let mut s = self.state();
        if s.failed
            || !s.invalidated
                && s.frame
                    .as_ref()
                    .is_some_and(|(r, t, v)| *r == bounds && *t == through && *v == frame)
        {
            return;
        }
        // The outgoing WebView retains its old size while it dissolves.
        // Release the desktop now. The matching painted ticket restores
        // hit testing on the new handle, including on a rapid reversal.
        let release = s.needs_release(bounds, through);
        let reposition = std::mem::take(&mut s.invalidated);
        s.exiting = false;
        s.ticket = s.ticket.wrapping_add(1);
        let ticket = s.ticket;
        let payload = json!({"ticket":ticket,"frame":frame,"reposition":reposition});
        s.frame = Some((bounds, through, frame));
        s.pending.get_or_insert_with(Instant::now);
        drop(s);
        if !app.get_webview_window("island").is_some_and(|w| {
            (!release || release_pointer(&w, ticket))
                && w.emit_to("island", "island-frame", payload).is_ok()
        }) {
            fail(app)
        }
    }

    pub(super) fn hide(&self, app: &AppHandle, animate: bool) {
        let mut s = self.state();
        if s.frame.is_none() && (!s.exiting || animate) {
            return;
        }
        let animate = animate && !s.failed && !s.invalidated && s.pending.is_none();
        s.ticket = s.ticket.wrapping_add(1);
        let ticket = s.ticket;
        s.frame = None;
        s.pending = None;
        s.invalidated = false;
        s.input.clear();
        s.exiting = true;
        drop(s);
        if let Some(w) = app.get_webview_window("island") {
            if animate {
                // Stop intercepting the desktop immediately, even if the page has stalled.
                if !release_pointer(&w, ticket) {
                    return fail(app);
                }
                let win = w.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(900)).await;
                    let _ = win.clone().run_on_main_thread(move || finish(&win, ticket));
                });
            } else {
                let win = w.clone();
                let _ = w.run_on_main_thread(move || finish(&win, ticket));
            }
            let _ = w.emit_to(
                "island",
                "island-frame",
                json!({"ticket":ticket,"frame":null,"exit":animate}),
            );
        }
    }
}

// quick::place shows this non-activating HWND directly. Tao still considers
// it hidden, so its ignore-cursor setter rewrites GWL_STYLE without WS_VISIBLE
// and makes the entire exit invisible. Change only the two hit-test flags.
fn passthrough(hwnd: HWND, enabled: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongW, SetWindowLongW, WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };
    // SAFETY: this is our undecorated WebView, on its owning thread. It
    // starts non-layered and only uses WS_EX_LAYERED for click-through.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let mask = WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let next = if enabled { style | mask } else { style & !mask };
        if style != next {
            SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
        }
        GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & mask == next & mask
    }
}

fn release_pointer(window: &WebviewWindow, ticket: u32) -> bool {
    let win = window.clone();
    window
        .run_on_main_thread(move || {
            let bar = win.state::<Bar>();
            let current = {
                let s = bar.island_web.state();
                s.ticket == ticket && (s.exiting || s.pending.is_some())
            };
            if current && !win.hwnd().is_ok_and(|h| passthrough(h.0 as HWND, true)) {
                fail(win.app_handle());
            }
        })
        .is_ok()
}

fn fail(app: &AppHandle) {
    let bar = app.state::<Bar>();
    bar.island_web.state().failed = true;
    bar.island_web.hide(app, false);
    post(&bar, ISLAND_INPUT);
}

fn finish(w: &WebviewWindow, ticket: u32) {
    let bar = w.state::<Bar>();
    let mut s = bar.island_web.state();
    if s.ticket == ticket && s.exiting {
        s.exiting = false;
        s.placed = None;
        drop(s);
        // SWP_SHOWWINDOW bypasses Tao's visibility cache. A cached hide can
        // leave a transparent HWND intercepting the next pointer gesture.
        if let Ok(hwnd) = w.hwnd() {
            use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
            // SAFETY: all completion paths execute on the owner UI thread.
            unsafe {
                ShowWindow(hwnd.0 as HWND, SW_HIDE);
            }
        }
    }
}

pub(in crate::desktop::desk_bar) fn input(
    w: &WebviewWindow,
    action: String,
    ticket: u32,
    key: Option<String>,
) {
    let bar = w.state::<Bar>();
    let bridge = &bar.island_web;
    let mut s = bridge.state();
    if s.failed {
        return;
    }
    if action == "ready" {
        s.ready = true;
        s.invalidate();
    } else if ticket != s.ticket || s.invalidated {
        return;
    } else if action == "hidden" {
        drop(s);
        let win = w.clone();
        let _ = w.run_on_main_thread(move || finish(&win, ticket));
        return;
    } else if action == "failed" {
        drop(s);
        return fail(w.app_handle());
    } else if let Some((rect, through, _)) = &s.frame {
        if action == "painted" {
            let (rect, through) = (*rect, *through);
            if !s.awaiting(ticket) {
                return;
            }
            drop(s);
            let win = w.clone();
            if w.run_on_main_thread(move || {
                let bar = win.state::<Bar>();
                let bridge = &bar.island_web;
                let valid = || bridge.state().awaiting(ticket);
                if !valid() {
                    return;
                }
                // Do not hold the mutex over a synchronous Windows message.
                // Keep the previous frame click-through until the move succeeds.
                let shown = win.hwnd().is_ok_and(|h| {
                    let hwnd = h.0 as HWND;
                    (!through || passthrough(hwnd, true))
                        && quick::place(hwnd, rect, valid)
                        && valid()
                        && (through || passthrough(hwnd, false))
                });
                let mut state = bridge.state();
                if !state.awaiting(ticket) {
                    return;
                }
                if !shown {
                    drop(state);
                    return fail(win.app_handle());
                }
                state.placed = Some(rect);
                state.pending = None;
            })
            .is_err()
            {
                fail(w.app_handle());
            }
            return;
        }
        if *through || (s.pending.is_some() && action != "leave" && action != "enter") {
            return;
        }
        let gesture = match action.as_str() {
            "enter" => Input::Enter,
            "leave" => Input::Leave,
            "toggle" => Input::Hit(Hit::Toggle),
            "overview" => Input::Hit(Hit::Overview),
            "settings" => Input::Hit(Hit::Settings),
            "previous" => Input::Hit(Hit::Previous),
            "next" => Input::Hit(Hit::Next),
            "up" => Input::Scroll(120),
            "down" => Input::Scroll(-120),
            "device" => {
                if let Some(k) = key {
                    Input::Hit(Hit::Device(k))
                } else {
                    return;
                }
            }
            _ => return,
        };
        if s.input.len() >= 24 {
            s.input.pop_front();
        }
        s.input.push_back(gesture);
    } else {
        return;
    }
    drop(s);
    post(&bar, ISLAND_INPUT);
}

impl Island {
    pub(super) fn web_input(&mut self, bridge: &Bridge, now: Instant) {
        let Some(view) = &self.view else { return };
        let items = std::mem::take(&mut bridge.state().input);
        if view.config.interaction == "through" {
            return;
        }
        let hover_ms = (view.config.interaction == "hover").then_some(view.config.hover_ms);
        for item in items {
            match item {
                Input::Enter => self.ui.enter(now, hover_ms),
                Input::Leave => self.pointer_left(now),
                Input::Hit(hit) if self.ui.open || hit == Hit::Toggle => self.pending = Some(hit),
                Input::Scroll(d) => {
                    if let Some(g) = self.geometry {
                        self.ui.scroll(d, self.page, g.pages)
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn show_web(&mut self, app: &AppHandle, bridge: &Bridge, refreshed: bool) {
        let (Some(g), Some(screen), Some(view)) = (self.geometry, &self.screen, &self.view) else {
            return;
        };
        self.surface = None;
        self.art = None;
        let (stage, rect) = if self.ui.open {
            ("expanded", g.panel)
        } else if self.ui.pulsing() {
            ("event", g.peek)
        } else if g.transient {
            bridge.hide(app, true);
            self.ui = Default::default();
            return;
        } else {
            ("compact", g.compact)
        };
        // Dragging a taskbar item or an unrelated shortcut also drives this loop.
        // Reuse stationary layouts without allocating JSON on every input tick.
        let bounds = absolute(screen.work, rect);
        if !refreshed && !self.ui.pulsing() {
            let state = bridge.state();
            if !state.invalidated
                && state.frame.as_ref().is_some_and(|(r, _, data)| {
                    *r == bounds && data["stage"] == stage && data["page"] == self.page
                })
            {
                return;
            }
        }
        let frame = view.web_frame(&g, stage, self.page, self.pulse.as_ref(), false);
        bridge.show(app, bounds, view.config.interaction == "through", frame)
    }
}

#[cfg(test)]
#[test]
fn web_replacement_frames_release_the_last_visible_rect_and_discard_old_gestures() {
    let panel = Bounds {
        x: -356,
        y: 0,
        w: 356,
        h: 150,
    };
    let tab = Bounds {
        x: -6,
        y: 45,
        w: 6,
        h: 60,
    };
    let mut state = State {
        placed: Some(panel),
        frame: Some((tab, false, json!({"stage":"compact"}))),
        ticket: 8,
        pending: Some(Instant::now()),
        ..Default::default()
    };
    // A second compact frame arrived before the first one was painted.
    assert!(state.needs_release(tab, false));
    assert!(state.needs_release(panel, true));
    assert!(!state.needs_release(panel, false));
    assert!(state.awaiting(8));
    state.input.push_back(Input::Hit(Hit::Overview));
    state.invalidate();
    assert!(state.invalidated && state.input.is_empty());
    assert!(!state.awaiting(8));
    assert_ne!(state.ticket, 8);
    assert!(state.needs_release(panel, false));
    // Still keep a handle to the outgoing frame so hide() can dismiss it.
    assert!(state.frame.is_some());
}

#[cfg(test)]
#[test]
fn web_leave_only_waits_for_the_gap_of_an_inset_edge_pill() {
    use super::{Content, Screen};
    let work = Bounds {
        x: -1920,
        y: 0,
        w: 1920,
        h: 1040,
    };
    let now = Instant::now();
    let mut monitor = batteryhub::monitor::Monitor::default();
    for (shape, mode, inset, waits) in [
        ("pill", "edge", 24, true),
        ("notch", "edge", 24, false),
        ("pill", "edge", 0, false),
        ("pill", "always", 24, false),
    ] {
        let config = &mut monitor.settings.island;
        config.visibility = mode.into();
        config.shape = shape.into();
        config.edge_inset = inset;
        config.hover_ms = 0;
        let bridge = Bridge::default();
        let mut bar = Island {
            view: Some(Content::capture(&monitor, "en")),
            screen: Some(Screen {
                id: "external".into(),
                name: "DISPLAY2".into(),
                primary: false,
                area: work,
                work,
                dpi: 120,
                host: None,
            }),
            ..Default::default()
        };
        assert!(bar.position());
        bridge.state().input.push_back(Input::Enter);
        bar.web_input(&bridge, now);
        assert_eq!(bar.advance(now).0, 1.);
        bridge.state().input.push_back(Input::Leave);
        bar.web_input(&bridge, now);
        assert_eq!(bar.ui.crossing, waits);
        bridge.state().input.push_back(Input::Enter);
        bar.web_input(&bridge, now + Duration::from_millis(200));
        assert!(!bar.ui.crossing);
        assert_eq!(bar.advance(now + Duration::from_secs(1)), (1., u32::MAX));
    }
}

#[cfg(test)]
#[test]
#[ignore = "Shows the real non-activating, local WebView2 island with demo data"]
fn island_webview_roundtrip() {
    use super::{Content, Geometry, screens, target};
    use crate::desktop::{self, desk_bar};
    use std::thread;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let mut monitor = batteryhub::monitor::Monitor::open(true);
    monitor.settings.island.enabled = true;
    monitor.settings.island.visibility = "edge".into();
    monitor.settings.island.shape = "pill".into();
    monitor.settings.island.edge = "top".into();
    monitor.settings.island.edge_inset = 32;
    monitor.settings.island.interaction = "click".into();
    monitor.settings.motion = "full".into();
    let view = Content::capture(&monitor, "zh-CN");
    let app = desktop::desktop_builder()
        .any_thread()
        .manage(Bar::default())
        .invoke_handler(tauri::generate_handler![desk_bar::island_input])
        .setup(move |app| {
            let handle = app.handle().clone();
            thread::spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let bar = handle.state::<Bar>();
                    let bridge = &bar.island_web;
                    let start = Instant::now();
                    let wait = |test: &dyn Fn() -> bool| {
                        let t = Instant::now();
                        while !test() {
                            assert!(
                                t.elapsed() < Duration::from_secs(7),
                                "WebView response timed out"
                            );
                            thread::sleep(Duration::from_millis(15))
                        }
                    };
                    wait(&|| bridge.available(&handle).is_some());
                    assert_eq!(
                        bridge.available(&handle),
                        Some(true),
                        "island renderer failed to boot"
                    );
                    let window = handle.get_webview_window("island").unwrap();
                    let hwnd = window.hwnd().unwrap().0 as HWND;
                    let displays = screens::list(false);
                    let screen = target(&displays, "").unwrap();
                    let g = Geometry::fit(
                        &view.config,
                        view.len(),
                        screen.dpi,
                        screen.work.w,
                        screen.work.h,
                    )
                    .unwrap();
                    // SAFETY: read-only queries of this test's own top-level window.
                    let visible = || unsafe { IsWindowVisible(hwnd) != 0 };
                    for (stage, rect, through) in [
                        ("compact", g.compact, false),
                        ("expanded", g.panel, false),
                        ("compact", g.compact, false),
                        ("event", g.peek, true),
                        ("compact", g.compact, false),
                        ("event", g.peek, true),
                    ] {
                        let placement = absolute(screen.work, rect);
                        let frame = view.web_frame(&g, stage, 0, None, false);
                        bridge.show(&handle, placement, through, frame.clone());
                        wait(&|| {
                            visible()
                                && window
                                    .outer_position()
                                    .is_ok_and(|p| p.x == placement.x && p.y == placement.y)
                                && window.inner_size().is_ok_and(|s| {
                                    s.width == rect.w as u32 && s.height == rect.h as u32
                                })
                        });
                        let ticket = bridge.state().ticket;
                        bridge.show(&handle, placement, through, frame);
                        assert_eq!(
                            bridge.state().ticket,
                            ticket,
                            "unchanged telemetry must not restart the animation"
                        );
                        // SAFETY: read-only checks of this test's window, without injecting any input.
                        unsafe {
                            assert_ne!(GetForegroundWindow(), hwnd);
                            assert_eq!(
                                GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0,
                                through
                            );
                        }
                        eprintln!("Island {stage} in {:?} at {placement:?}", start.elapsed());
                        thread::sleep(Duration::from_millis(1100));
                        if stage == "expanded" {
                            bridge.show(
                                &handle,
                                absolute(screen.work, g.compact),
                                false,
                                view.web_frame(&g, "compact", 0, None, false),
                            );
                            // SAFETY: only observe this test WebView; it must
                            // be simultaneously visible and click-through.
                            wait(&|| unsafe {
                                GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
                            });
                            assert!(visible(), "pointer handoff hid the exit animation");
                        }
                    }
                    bridge.hide(&handle, true);
                    wait(&|| !visible());
                    input(&window, "painted".into(), 1, None);
                    assert!(!visible());
                    bridge.show(
                        &handle,
                        absolute(screen.work, g.compact),
                        false,
                        view.web_frame(&g, "compact", 0, None, false),
                    );
                    wait(&visible);
                    // Interrupt the old panel's exit. Its late completion may
                    // neither shrink this panel nor leave it click-through.
                    let panel = absolute(screen.work, g.panel);
                    let opened = view.web_frame(&g, "expanded", 0, None, false);
                    bridge.show(&handle, panel, false, opened.clone());
                    wait(&|| bridge.state().pending.is_none());
                    thread::sleep(Duration::from_millis(230));
                    bridge.show(
                        &handle,
                        absolute(screen.work, g.compact),
                        false,
                        view.web_frame(&g, "compact", 0, None, false),
                    );
                    thread::sleep(Duration::from_millis(95));
                    bridge.show(&handle, panel, false, opened);
                    wait(&|| bridge.state().pending.is_none());
                    thread::sleep(Duration::from_millis(950));
                    assert!(visible());
                    assert_eq!(window.inner_size().unwrap().width, g.panel.w as u32);
                    // SAFETY: read-only check of the test's own window style.
                    assert_eq!(
                        unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT,
                        0
                    );
                    // Traverse real monitor seams in both directions. A narrow
                    // tab can belong to a different HWND DPI than the panel.
                    let mut sample = view;
                    sample.motion = "off".into();
                    for screen in displays.iter().chain(displays.iter().rev()) {
                        let work = screen.work;
                        eprintln!("island test screen {work:?}, DPI {}", screen.dpi);
                        for (edge, shape) in [
                            ("right", "pill"),
                            ("left", "notch"),
                            ("bottom", "pill"),
                            ("top", "notch"),
                        ] {
                            sample.config.edge = edge.into();
                            sample.config.shape = shape.into();
                            let g = Geometry::fit(
                                &sample.config,
                                sample.len(),
                                screen.dpi,
                                work.w,
                                work.h,
                            )
                            .unwrap();
                            for (stage, rect, through) in [
                                ("compact", g.compact, false),
                                ("event", g.peek, true),
                                ("expanded", g.panel, false),
                            ] {
                                let pos = absolute(work, rect);
                                let frame = sample.web_frame(&g, stage, 0, None, false);
                                bridge.show(&handle, pos, through, frame);
                                wait(&|| bridge.state().pending.is_none());
                                assert!(!bridge.state().failed && visible());
                                let at = window.outer_position().unwrap();
                                let size = window.inner_size().unwrap();
                                assert_eq!(
                                    (at.x, at.y, size.width, size.height),
                                    (pos.x, pos.y, pos.w as u32, pos.h as u32),
                                    "{edge} {shape} {stage}"
                                );
                                // SAFETY: inspect only this test's own HWND.
                                unsafe {
                                    assert_eq!(
                                        windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd),
                                        screen.dpi
                                    );
                                    assert_ne!(GetForegroundWindow(), hwnd);
                                    assert_eq!(
                                        GetWindowLongW(hwnd, GWL_EXSTYLE) as u32
                                            & WS_EX_TRANSPARENT
                                            != 0,
                                        through
                                    );
                                }
                            }
                        }
                    }
                    // A shell rearrangement can move an HWND even when the
                    // work area reported afterwards is identical to before.
                    let (last, through, frame) = bridge.state().frame.clone().unwrap();
                    let stale = bridge.state().ticket;
                    window
                        .set_position(tauri::PhysicalPosition::new(last.x + 4, last.y + 4))
                        .unwrap();
                    bridge.invalidate();
                    input(&window, "toggle".into(), stale, None);
                    assert!(bridge.state().input.is_empty());
                    bridge.show(&handle, last, through, frame);
                    wait(&|| bridge.state().pending.is_none());
                    assert_ne!(bridge.state().ticket, stale);
                    let at = window.outer_position().unwrap();
                    assert_eq!((at.x, at.y), (last.x, last.y));
                    bridge.hide(&handle, false);
                    wait(&|| !visible());
                }));
                handle.exit(i32::from(result.is_err()));
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap();
    assert_eq!(app.run_return(|_, _| {}), 0);
}
