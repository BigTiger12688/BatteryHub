//! Windows notification icons share one menu and one on-demand preview.
//! The first icon remains registered for the lifetime of the process so
//! system notifications work even while the device list is empty.
mod artwork;
pub(crate) mod canvas;
mod composition;
pub(crate) mod dock;
mod icons;
pub(crate) mod island;
mod lettering;
mod optical;
mod overflow;
mod slots;
pub(crate) mod visibility;
use crate::desktop::window_lifecycle;
use batteryhub::alerts::{DEFAULT_LEVELS, Severity};
use batteryhub::localize::translate;
pub(crate) use icons::symbol as device_symbol;
pub(crate) use slots::refresh_icons;
pub(super) use slots::{TrayState, hover_target, popup_layouts};
use std::{
    cell::{Cell, RefCell},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder,
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
        Shell::{
            NIF_INFO, NIIF_INFO, NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME, NIM_MODIFY,
            NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
        },
        WindowsAndMessaging::{
            GetCursorPos, GetWindowRect, HWND_TOPMOST, IsWindowVisible, KillTimer, SW_HIDE,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetTimer,
            SetWindowPos, ShowWindow,
        },
    },
};

const ID: &str = "batteryhub";
const TIMER: usize = 0x42485452;
const SHOW_DELAY: Duration = Duration::from_millis(250);
const HIDE_DELAY: Duration = Duration::from_millis(450);
const PREVIEW_CACHE: Duration = Duration::from_secs(30);
#[cfg(test)]
const SIDE: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Meter {
    pct: Option<u8>,
    severity: Severity,
}

impl Meter {
    fn from_level(level: Option<i32>, levels: [i32; 3]) -> Self {
        let pct = level.filter(|v| (0..=100).contains(v)).map(|n| n as u8);
        Self {
            pct,
            severity: Severity::at(level.unwrap_or(-1), levels),
        }
    }

    // A 16-unit grid keeps the edges crisp on 100% scale. Four samples per
    // axis anti-alias both the outline and the continuously varying fill.
    fn image(self, side: usize) -> Image<'static> {
        fn rounded(x: f32, y: f32, half_w: f32, half_h: f32, r: f32) -> bool {
            let dx = (x.abs() - half_w + r).max(0.);
            let dy = (y.abs() - half_h + r).max(0.);
            dx * dx + dy * dy <= r * r
        }
        let mut pixels = Vec::with_capacity(side * side * 4);
        let samples_per_unit = side as f32 / 4.;
        // A dark outside edge and a white well keep the battery legible on
        // both light and dark taskbars, independent of the app theme.
        let end = 2. + 10.5 * f32::from(self.pct.unwrap_or_default()) / 100.;
        for row in 0..side {
            for col in 0..side {
                let mut hits = 0u16;
                let mut gray = 0u16;
                for j in 0..4 {
                    for i in 0..4 {
                        let x = ((col * 4 + i) as f32 + 0.5) / samples_per_unit;
                        let y = ((row * 4 + j) as f32 + 0.5) / samples_per_unit - 8.;
                        // Use the entire 16 px slot but keep a landscape
                        // silhouette. Reusing a square outline squeezes the fill.
                        let shell = rounded(x - 7.25, y, 7.25, 6., 2.);
                        let tip = rounded(x - 15.25, y, 0.75, 2.5, 0.6);
                        if !shell && !tip {
                            continue;
                        }
                        let well = rounded(x - 7.25, y, 6.25, 5., 1.1);
                        // Only the ordinary battery uses the entire width for
                        // fill. Low keeps a left-hand gauge and a small mark.
                        // Critical uses a centered, bold mark. Emergency flips
                        // the well to black, retaining a white insulating ring.
                        let dark = 24;
                        let white = 255;
                        let ink = if tip {
                            126
                        } else if !well {
                            dark
                        } else {
                            let fill = rounded(x - 7.25, y, 5.25, 4., 0.7);
                            let large = rounded(x - 7., y + 1.4, 1.55, 2.1, 0.5)
                                || rounded(x - 7., y - 2.65, 1.3, 1., 0.85);
                            let small = rounded(x - 10., y + 1.25, 1., 1.8, 0.4)
                                || rounded(x - 10., y - 2.35, 1., 0.85, 0.7);
                            let reversed = rounded(x - 7., y + 1.15, 1.2, 1.45, 0.35)
                                || rounded(x - 7., y - 1.95, 1.2, 0.75, 0.65);
                            match self.severity {
                                Severity::Emergency => {
                                    if reversed || !rounded(x - 7.25, y, 5.5, 3.25, 0.65) {
                                        white
                                    } else {
                                        dark
                                    }
                                }
                                Severity::Critical => {
                                    if large {
                                        dark
                                    } else {
                                        white
                                    }
                                }
                                Severity::Low => {
                                    if small || (fill && x < end.min(6.5)) {
                                        dark
                                    } else {
                                        white
                                    }
                                }
                                Severity::Normal if self.pct.is_none() => {
                                    if (x - 7.25 + y * 1.27).abs() < 1.1 && y.abs() < 2.85 {
                                        dark
                                    } else {
                                        white
                                    }
                                }
                                Severity::Normal => {
                                    if fill && x < end {
                                        dark
                                    } else {
                                        white
                                    }
                                }
                            }
                        };
                        gray += ink;
                        hits += 1;
                    }
                }
                let value = (gray / hits.max(1)) as u8;
                pixels.extend_from_slice(&[value, value, value, ((hits * 255 + 8) / 16) as u8]);
            }
        }
        Image::new_owned(pixels, side as u32, side as u32)
    }
}

pub(crate) use slots::tray_light;

// Explorer accepts a single HICON. Supply the exact small-icon raster for
// the notification area's monitor rather than asking Explorer to shrink
// already hinted digits, or using the settings window's DPI.
pub(crate) fn tray_side() -> usize {
    use windows_sys::Win32::UI::{
        HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi},
        WindowsAndMessaging::SM_CXSMICON,
    };
    // SAFETY: these functions read display metrics only. Explorer can
    // restart between lookup and use, in which case the DPI query fails.
    let side = unsafe {
        let dpi = GetDpiForWindow(visibility::shell());
        let dpi = if dpi == 0 { GetDpiForSystem() } else { dpi };
        GetSystemMetricsForDpi(SM_CXSMICON, dpi)
    };
    side.clamp(16, 128) as usize
}

#[cfg(test)]
pub(super) fn preview_meters(
    levels: [i32; 3],
    style: &str,
    color: &str,
    percent: Option<i32>,
    kind: Option<&str>,
) -> Vec<Vec<u8>> {
    preview_meters_at(
        false,
        Default::default(),
        levels,
        style,
        color,
        percent,
        kind,
        true,
        icons::REFERENCE_SIDE,
    )
}

// Only the actual shell preview uses tray_side(). The style chooser lives
// in a different window and can be on a monitor with another scale factor.
#[allow(clippy::too_many_arguments)]
pub(super) fn preview_meters_at(
    taskbar: bool,
    metrics: canvas::RingMetrics,
    levels: [i32; 3],
    style: &str,
    color: &str,
    percent: Option<i32>,
    kind: Option<&str>,
    light: bool,
    side: usize,
) -> Vec<Vec<u8>> {
    let side = side.clamp(16, 128);
    let symbol = icons::symbol(kind.unwrap_or("mouse"));
    let sample = |pct| {
        let meter = Meter::from_level(Some(pct), levels);
        if taskbar && style == "glyph" {
            let ink = icons::warning_stroke(meter.severity, light)
                .unwrap_or_else(|| icons::accent(color));
            let ink = icons::fine_stroke(ink, if light { [244; 3] } else { [32; 3] });
            return dock::symbol::draw(side, symbol, ink, metrics.stroke, metrics.rounded)
                .rgba()
                .to_vec();
        }
        icons::Face::new(meter, style, color, false, Some(symbol))
            .on_light(light)
            .with_metrics(side, icons::Signal::Normal, metrics)
            .rgba()
            .to_vec()
    };
    match percent {
        Some(pct) => vec![sample(pct)],
        None => levels.map(sample).into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl From<RECT> for Bounds {
    fn from(r: RECT) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

impl Bounds {
    fn tray(r: tauri::Rect) -> Self {
        // tray-icon supplies physical coordinates, including negative origins
        // on monitors placed above or to the left of the primary display.
        let origin = r.position.to_physical::<i32>(1.);
        let size = r.size.to_physical::<u32>(1.);
        Self {
            left: origin.x,
            top: origin.y,
            right: origin.x + size.width as i32,
            bottom: origin.y + size.height as i32,
        }
    }
    fn center(self) -> POINT {
        POINT {
            x: self.left + (self.right - self.left) / 2,
            y: self.top + (self.bottom - self.top) / 2,
        }
    }
    fn contains(self, p: POINT) -> bool {
        (self.left..self.right).contains(&p.x) && (self.top..self.bottom).contains(&p.y)
    }
}

fn cursor() -> Option<POINT> {
    let mut p = POINT::default();
    // SAFETY: p is writable and valid for the duration of the call.
    (unsafe { GetCursorPos(&mut p) } != 0).then_some(p)
}
fn window_bounds(hwnd: HWND) -> Option<Bounds> {
    let mut r = RECT::default();
    // SAFETY: the caller uses the hover HWND, and Windows validates its lifetime.
    (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then(|| r.into())
}

fn display(point: POINT) -> Option<(Bounds, u32)> {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut x, mut y) = (96, 96);
    // SAFETY: both calls refer to the monitor selected by the current point.
    unsafe {
        let m = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        if m.is_null() || GetMonitorInfoW(m, &mut monitor) == 0 {
            return None;
        }
        if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) != 0 {
            x = 96;
        }
    }
    Some((monitor.rcWork.into(), x.clamp(48, 768)))
}

// All sizes are logical pixels. Lists and old detail cards keep their
// header, footer and borders. Canvas sizes exclude the transparent inset.
const HOVER_INSET: i32 = 8;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PopupSize {
    Framed(i32),
    Canvas { width: i32, height: i32 },
}

impl PopupSize {
    fn logical(self) -> (i32, i32) {
        match self {
            Self::Framed(content) => (344, 104 + content),
            Self::Canvas { width, height } => (width, height),
        }
    }

    fn fit(self, dpi: u32, max_width: i32, max_height: i32) -> (i32, i32) {
        let (w, h) = self.logical();
        match self {
            Self::Framed(_) => {
                // Round up the total only once so fractional DPI never clips
                // the last row. Long lists scroll inside the available space.
                let width = (w * dpi as i32 + 48) / 96;
                let height = (h * dpi as i32 + 95) / 96;
                (width.min(max_width), height.min(max_height))
            }
            Self::Canvas { .. } => {
                // Keep the design proportions when the work area is smaller.
                let scale = (f64::from(dpi) / 96.)
                    .min(f64::from(max_width) / f64::from(w))
                    .min(f64::from(max_height) / f64::from(h));
                let px = |n| (f64::from(n) * scale).round().max(1.) as i32;
                (px(w), px(h))
            }
        }
    }
}

fn placement(
    anchor: Bounds,
    work: Bounds,
    dpi: u32,
    size: PopupSize,
    keep: Option<Bounds>,
) -> Bounds {
    let available_w = (work.right - work.left).max(1);
    let available_h = (work.bottom - work.top).max(1);
    // The gap separates the window from its anchor and monitor edges.
    let gap = ((8 * dpi as i32 + 48) / 96).min((available_w.min(available_h) - 1) / 2);
    let (width, height) = size.fit(dpi, available_w - 2 * gap, available_h - 2 * gap);
    let c = anchor.center();
    let (x, y) = if let Some(old) = keep {
        (old.left, old.top)
    } else if c.x < work.left || c.x >= work.right {
        // A vertical Windows taskbar.
        (
            if c.x < work.left {
                work.left + gap
            } else {
                work.right - gap - width
            },
            c.y - height / 2,
        )
    } else {
        // The taskbar can be at the top, or this may be an overflow icon
        // inside the work area. Prefer the side with room for the full list.
        let above = anchor.top - gap - height;
        let below = anchor.bottom + gap;
        let y = if above >= work.top || below + height > work.bottom {
            above
        } else {
            below
        };
        (c.x - width / 2, y)
    };
    let left = x.clamp(
        work.left + gap,
        (work.right - width - gap).max(work.left + gap),
    );
    let top = y.clamp(
        work.top + gap,
        (work.bottom - height - gap).max(work.top + gap),
    );
    Bounds {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

// The WebView clips painting at its physical bounds. Let it paint into
// the existing 8 DIP gap, keeping the face, anchor and controls unchanged.
// A pinned HWND already includes that inset: do not accumulate it on reflow.
fn hover_placement(
    anchor: Bounds,
    work: Bounds,
    dpi: u32,
    size: PopupSize,
    keep: Option<Bounds>,
) -> Bounds {
    let inset = (HOVER_INSET * dpi as i32 + 48) / 96;
    let face = placement(
        anchor,
        work,
        dpi,
        size,
        keep.map(|old| Bounds {
            left: old.left + inset,
            top: old.top + inset,
            ..old
        }),
    );
    Bounds {
        left: (face.left - inset).max(work.left),
        top: (face.top - inset).max(work.top),
        right: (face.right + inset).min(work.right),
        bottom: (face.bottom + inset).min(work.bottom),
    }
}

// TrackPopupMenu pumps nested messages. Enter and Move can arrive during the
// menu, or be dispatched after it has already closed. A click is not a leave.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Popup {
    #[default]
    Ready,
    Pending {
        since: Instant,
    },
    Menu,
    // Defer restoration by one UI timer turn to let the menu command (notably
    // Unpin or Exit) and queued pre-menu pointer messages finish dispatching.
    Closing {
        preserve_pin: bool,
    },
    UntilLeave,
    Exiting,
}

impl Popup {
    fn blocks(self, pinned: bool) -> bool {
        match self {
            Self::Ready => false,
            Self::Pending { .. } | Self::UntilLeave => !pinned,
            Self::Menu | Self::Closing { .. } | Self::Exiting => true,
        }
    }

    fn after_timer(self, outside: bool) -> Self {
        match self {
            Self::Closing { .. } | Self::UntilLeave if outside => Self::Ready,
            Self::Closing { .. } => Self::UntilLeave,
            other => other,
        }
    }
}

// All mutations run on Tauri's UI thread. No worker or app lock is held
// through the native menu loop.
#[derive(Clone, Copy)]
struct Panel {
    popup: Popup,
    pin_preference: bool,
    shortcuts_enabled: bool,
    size: PopupSize,
    enabled: bool,
    pinned: bool,
    suspended_pin: Option<Bounds>,
    anchor: Option<Bounds>,
    left: Option<Instant>,
}

impl Panel {
    fn may_preview(self, anchor: Bounds, current: Option<POINT>) -> bool {
        self.enabled
            && !self.pinned
            && matches!(self.popup, Popup::Ready | Popup::Pending { .. })
            && current.is_some_and(|p| anchor.contains(p))
    }

    // Measure dwell from the first entry, not from the most recent Move.
    fn begin_preview(&mut self, anchor: Bounds, now: Instant) -> bool {
        if matches!(self.popup, Popup::Pending { .. }) && self.anchor == Some(anchor) {
            return false;
        }
        self.anchor = Some(anchor);
        self.left = None;
        self.popup = Popup::Pending { since: now };
        true
    }

    fn cancel_preview(&mut self) -> bool {
        if matches!(self.popup, Popup::Pending { .. }) {
            self.popup = Popup::Ready;
            return true;
        }
        false
    }

    fn preview_due(&mut self, current: Option<POINT>, now: Instant) -> bool {
        let Popup::Pending { since } = self.popup else {
            return false;
        };
        if !self.anchor.is_some_and(|a| self.may_preview(a, current)) {
            self.popup = Popup::Ready;
            return false;
        }
        if now.saturating_duration_since(since) < SHOW_DELAY {
            return false;
        }
        self.popup = Popup::Ready;
        true
    }
}

thread_local! {
    static TRAY_LANGUAGE: RefCell<String> = const { RefCell::new(String::new()) };
    static PANEL: Cell<Panel> = const { Cell::new(Panel {
        popup: Popup::Ready,
        pin_preference: false,
        shortcuts_enabled: true,
        size: PopupSize::Framed(slots::DEFAULT_ROW),
        enabled: true,
        pinned: false,
        suspended_pin: None,
        anchor: None,
        left: None,
    }) };
    static TIMER_SEQUENCE: Cell<usize> = const { Cell::new(TIMER) };
    static ACTIVE_TIMER: Cell<usize> = const { Cell::new(0) };
    static CREATING: Cell<bool> = const { Cell::new(false) };
    static PREVIEW_WINDOW: RefCell<Option<tauri::WebviewWindow>> = const { RefCell::new(None) };
    static HIDDEN_AT: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn stop_timer(hwnd: HWND) {
    let timer = ACTIVE_TIMER.replace(0);
    if timer != 0 {
        // SAFETY: only a timer registered on our hover window is cancelled.
        unsafe {
            KillTimer(hwnd, timer);
        }
    }
}

fn start_timer(hwnd: HWND) -> bool {
    stop_timer(hwnd);
    // KillTimer cannot retract an already queued WM_TIMER. Give each new
    // timer a fresh ID so an old callback cannot dismiss or reopen a panel.
    let id = TIMER_SEQUENCE.get().wrapping_add(1).max(TIMER);
    TIMER_SEQUENCE.set(id);
    // A first Enter may be the only event. Check the cursor even in the
    // absence of Move/Leave, using the shorter interval only during dwell.
    let interval = if matches!(PANEL.get().popup, Popup::Pending { .. }) {
        25
    } else {
        75
    };
    // SAFETY: static callback, no borrowed data, tied to this window's lifetime.
    if unsafe { SetTimer(hwnd, id, interval, Some(check_pointer)) } == 0 {
        return false;
    }
    ACTIVE_TIMER.set(id);
    true
}

fn hide(hwnd: HWND) {
    window_lifecycle::cancel_exit("hover");
    slots::clear_focus();
    stop_timer(hwnd);
    hide_now(hwnd);
}

pub(crate) fn dismiss_hover(hwnd: HWND) {
    let Some(window) = PREVIEW_WINDOW.with_borrow(Clone::clone) else {
        hide(hwnd);
        return;
    };
    // The menu and shutdown paths still hide synchronously. Normal dismissals
    // leave the last rendered target intact until the exit has finished.
    stop_timer(hwnd);
    window_lifecycle::exit(&window, |window| {
        if let Ok(hwnd) = window.hwnd() {
            slots::clear_focus();
            hide_now(hwnd.0);
        }
    });
}

fn hide_now(hwnd: HWND) {
    // SAFETY: only the hover window is hidden.
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
    cache_hidden();
}

// Avoid keeping a browser alive indefinitely for a read-only preview. Debounce
// repeated visits, and never retire a timer's owner during menu interaction.
fn cache_hidden() {
    let Some(window) = PREVIEW_WINDOW.with_borrow(Clone::clone) else {
        return;
    };
    let hidden = Instant::now();
    HIDDEN_AT.set(Some(hidden));
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(PREVIEW_CACHE).await;
        let app = window.app_handle().clone();
        let _ = app.run_on_main_thread(move || {
            let panel = PANEL.get();
            if HIDDEN_AT.get() != Some(hidden) || panel.pinned || panel.popup == Popup::Exiting {
                return;
            }
            if !matches!(panel.popup, Popup::Ready | Popup::UntilLeave) {
                cache_hidden();
                return;
            }
            if let Ok(hwnd) = window.hwnd()
                && unsafe { IsWindowVisible(hwnd.0) } == 0
            {
                stop_timer(hwnd.0);
                PREVIEW_WINDOW.take();
                if let Err(e) = window.destroy() {
                    batteryhub::trace(&format!("window hover release failed: {e}"));
                }
            }
        });
    });
}

fn hide_due(outside: &mut Option<Instant>, inside: bool, now: Instant) -> bool {
    if inside {
        *outside = None;
        return false;
    }
    now.saturating_duration_since(*outside.get_or_insert(now)) >= HIDE_DELAY
}

unsafe extern "system" fn check_pointer(hwnd: HWND, _msg: u32, timer: usize, _time: u32) {
    if timer != ACTIVE_TIMER.get() || timer == 0 {
        return;
    }
    let mut panel = PANEL.get();
    let previous = panel.popup;
    if matches!(previous, Popup::Pending { .. }) {
        let show = panel.preview_due(cursor(), Instant::now());
        if panel.popup == Popup::Ready {
            PANEL.set(panel);
            stop_timer(hwnd);
            if show {
                present(hwnd, panel, false);
            } else {
                slots::clear_focus();
            }
        }
        return;
    }
    if matches!(previous, Popup::Closing { .. } | Popup::UntilLeave) {
        let outside = cursor().is_some_and(|p| panel.anchor.is_none_or(|r| !r.contains(p)));
        panel.popup = previous.after_timer(outside || panel.pinned);
        PANEL.set(panel);
        if panel.popup == Popup::Ready || panel.pinned {
            stop_timer(hwnd)
        }
        if let Popup::Closing { preserve_pin } = previous
            && panel.pinned
        {
            present(hwnd, panel, preserve_pin);
        }
        return;
    }
    if panel.popup.blocks(panel.pinned) || panel.pinned || unsafe { IsWindowVisible(hwnd) } == 0 {
        stop_timer(hwnd);
        return;
    }
    let inside = cursor().is_some_and(|p| {
        panel.anchor.is_some_and(|r| r.contains(p))
            || window_bounds(hwnd).is_some_and(|r| r.contains(p))
    });
    let due = hide_due(&mut panel.left, inside, Instant::now());
    PANEL.set(panel);
    if due {
        dismiss_hover(hwnd);
    }
}

fn present(hwnd: HWND, panel: Panel, preserve: bool) {
    if panel.popup.blocks(panel.pinned) {
        return;
    }
    let old = preserve
        .then(|| window_bounds(hwnd))
        .flatten()
        .or(panel.suspended_pin.filter(|_| panel.pinned));
    // At sign-in Explorer can hide the icon in a closed overflow panel.
    // A pinned list then belongs at the corner of the primary work area.
    let Some(anchor) = panel
        .anchor
        .filter(|a| a.left < a.right && a.top < a.bottom)
        .or_else(|| {
            let (area, _) = display(POINT::default())?;
            Some(Bounds {
                left: area.right - 1,
                top: area.bottom,
                right: area.right,
                bottom: area.bottom + 1,
            })
        })
    else {
        return;
    };
    let Some((work, dpi)) = display(old.unwrap_or(anchor).center()) else {
        return;
    };
    let anchor = overflow::placement_anchor(anchor);
    let r = hover_placement(anchor, work, dpi, panel.size, old);
    // SWP_NOACTIVATE is important for a preview: focus stays with the user's
    // current application, but the preview remains scrollable and clickable.
    unsafe {
        // A preview can jump directly between icons on different monitors
        // while visible. Move first, letting WM_DPICHANGED settle before
        // applying the target monitor's physical dimensions.
        let hidden = IsWindowVisible(hwnd) == 0;
        if hidden
            || window_bounds(hwnd).is_some_and(|old| {
                MonitorFromPoint(old.center(), MONITOR_DEFAULTTONEAREST)
                    != MonitorFromPoint(r.center(), MONITOR_DEFAULTTONEAREST)
            })
        {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                r.left,
                r.top,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
        if SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        ) == 0
        {
            return;
        }
        HIDDEN_AT.set(None);
        if let Some(window) = PREVIEW_WINDOW.with_borrow(Clone::clone) {
            window_lifecycle::enter(&window, hidden);
            let _ = window.emit_to(
                "hover",
                "hover-target",
                if panel.pinned { None } else { hover_target() },
            );
        }
        if panel.pinned {
            stop_timer(hwnd);
        } else if !start_timer(hwnd) {
            // Without a working leave timer, do not strand an unpinned panel.
            hide(hwnd);
        }
    }
}

fn hover(app: &AppHandle) -> Option<HWND> {
    Some(app.get_webview_window("hover")?.hwnd().ok()?.0)
}

// Let WM_DPICHANGED settle before rechecking the current target. A pinned
// panel follows the user's drag, so only its size is corrected during a drag.
fn watch_scale(window: &tauri::WebviewWindow) {
    let app = window.app_handle().clone();
    window.on_window_event(move |event| {
        if !matches!(event, tauri::WindowEvent::ScaleFactorChanged { .. }) {
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || reflow(&handle, true));
        });
    });
}

fn recovered_panel(old: Bounds, work: Bounds, target: Bounds, pinned: bool) -> Bounds {
    // Keep a manually chosen edge position if it is still usable. Unplugging
    // a monitor or moving a taskbar can change the work area without a DPI event.
    if pinned
        && old.left >= work.left
        && old.top >= work.top
        && old.left + (target.right - target.left) <= work.right
        && old.top + (target.bottom - target.top) <= work.bottom
    {
        return Bounds {
            left: old.left,
            top: old.top,
            right: old.left + (target.right - target.left),
            bottom: old.top + (target.bottom - target.top),
        };
    }
    target
}

// UI thread only. Reflow existing panels without creating, raising or showing one.
pub(super) fn display_changed(app: &AppHandle) {
    refresh_icons(app);
    reflow(app, false);
}

fn reflow(app: &AppHandle, may_be_dragging: bool) {
    let panel = PANEL.get();
    let Some(hwnd) = hover(app) else { return };
    if panel.popup.blocks(panel.pinned) || unsafe { IsWindowVisible(hwnd) } == 0 {
        return;
    }
    let Some(old) = window_bounds(hwnd) else {
        return;
    };
    let anchor = if panel.pinned {
        old
    } else {
        panel.anchor.unwrap_or(old)
    };
    let Some((work, dpi)) = display(anchor.center()) else {
        return;
    };
    let target = hover_placement(
        overflow::placement_anchor(anchor),
        work,
        dpi,
        panel.size,
        panel.pinned.then_some(old),
    );
    let r = recovered_panel(old, work, target, panel.pinned);
    if r == old {
        return;
    }
    let mut flags = SWP_NOACTIVATE | SWP_NOZORDER;
    // SAFETY: the visible preview HWND belongs to this UI thread.
    unsafe {
        if may_be_dragging && panel.pinned && GetAsyncKeyState(VK_LBUTTON as i32) < 0 {
            flags |= SWP_NOMOVE;
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            flags,
        );
    }
}

fn create_hover(app: &AppHandle) {
    if CREATING.replace(true) {
        return;
    }
    let title = TRAY_LANGUAGE.with_borrow(|locale| hover_title(locale));
    let (width, height) = PANEL.get().size.logical();
    let result =
        WebviewWindowBuilder::new(app, "hover", WebviewUrl::App("index.html#hover".into()))
            .title(title)
            .inner_size(
                f64::from(width + 2 * HOVER_INSET),
                f64::from(height + 2 * HOVER_INSET),
            )
            .resizable(false)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .visible(false)
            .focused(false)
            .build();
    CREATING.set(false);
    // Creating WebView2 pumps messages. A click, menu, or leave can
    // invalidate the original preview while it is being created.
    let mut panel = PANEL.get();
    let show = panel.preview_due(cursor(), Instant::now()) || panel.pinned;
    PANEL.set(panel);
    if !show && panel.popup == Popup::Ready {
        slots::clear_focus();
    }
    match result {
        Ok(window) => {
            watch_scale(&window);
            PREVIEW_WINDOW.set(Some(window));
            cache_hidden();
            if show && let Some(hwnd) = hover(app) {
                present(hwnd, panel, false);
            }
        }
        Err(e) => {
            if panel.popup == Popup::Ready {
                slots::clear_focus();
            }
            batteryhub::trace(&format!("window hover creation failed: {e}"))
        }
    }
}

// Cold previews have no HWND on which to install the native dwell timer.
// Require the same pending visit and verify the live pointer before building.
fn cold_preview(app: AppHandle, pending: Popup) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SHOW_DELAY).await;
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let mut panel = PANEL.get();
            if panel.popup != pending {
                return;
            }
            if !panel.anchor.is_some_and(|r| panel.may_preview(r, cursor())) {
                panel.cancel_preview();
                slots::clear_focus();
                PANEL.set(panel);
            } else if let Some(hwnd) = hover(&handle) {
                if !start_timer(hwnd) {
                    panel.cancel_preview();
                    slots::clear_focus();
                    PANEL.set(panel);
                }
            } else {
                create_hover(&handle);
            }
        });
    });
}

fn open_menu(tray: &TrayIcon<tauri::Wry>, anchor: Bounds) {
    track_menu(
        || hover(tray.app_handle()),
        anchor,
        || {
            // tray-icon releases its borrow and calls TrackPopupMenu synchronously
            // on Windows. This returns on selection, Esc, outside click or failure.
            let _ = tray.show_menu();
        },
    );
}

fn track_menu(lookup: impl Fn() -> Option<HWND>, anchor: Bounds, show: impl FnOnce()) {
    let mut panel = PANEL.get();
    if matches!(panel.popup, Popup::Menu | Popup::Exiting) {
        return;
    }
    let window = lookup();
    let preserve_pin = panel.pinned
        && (matches!(panel.popup, Popup::Closing { preserve_pin: true })
            || window.is_some_and(|hwnd| unsafe { IsWindowVisible(hwnd) } != 0));
    panel.popup = Popup::Menu;
    slots::clear_focus();
    panel.anchor = Some(anchor);
    panel.left = None;
    PANEL.set(panel);
    if let Some(hwnd) = window {
        hide(hwnd)
    }

    show();

    // Pin/exit or a data refresh could have run during the nested event loop.
    let mut panel = PANEL.get();
    if panel.popup != Popup::Menu {
        return;
    }
    panel.popup = Popup::Closing { preserve_pin };
    PANEL.set(panel);
    let Some(hwnd) = lookup() else {
        // A cold tray has no timer owner. A menu selection may already have
        // consumed Leave, so honor a pointer that is now outside the icon.
        panel.popup = panel
            .popup
            .after_timer(panel.pinned || cursor().is_some_and(|p| !anchor.contains(p)));
        PANEL.set(panel);
        return;
    };
    if !start_timer(hwnd) {
        panel.popup = Popup::UntilLeave;
        PANEL.set(panel);
        if panel.pinned {
            present(hwnd, panel, preserve_pin)
        }
    }
}

// Both native sources use the same dwell, monitor choice and leave timer.
// Only the UI thread may touch PANEL or create a preview window.
fn preview_at(app: &AppHandle, rect: Bounds, source: slots::Source<'_>) {
    let mut panel = PANEL.get();
    let point = cursor();
    // A badge can be dragged across another monitor's notification area.
    // Never start a second preview while either mouse button is down.
    // SAFETY: these calls read the current button states only.
    if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) < 0 || GetAsyncKeyState(VK_RBUTTON as i32) < 0 }
    {
        return;
    }
    if panel.popup == Popup::UntilLeave
        && point.is_some_and(|p| panel.anchor.is_none_or(|old| !old.contains(p)))
    {
        panel.popup = Popup::Ready;
    }
    if !panel.may_preview(rect, point) {
        return;
    }
    let Some((size, switched)) = slots::focus(source) else {
        return;
    };
    let changed = switched || panel.anchor != Some(rect) || panel.size != size;
    panel.size = size;
    if switched {
        panel.cancel_preview();
    }
    let window = hover(app);
    if let Some(hwnd) = window
        && unsafe { IsWindowVisible(hwnd) } != 0
    {
        panel.anchor = Some(rect);
        panel.left = None;
        PANEL.set(panel);
        if changed || window_lifecycle::exiting("hover") {
            present(hwnd, panel, false);
        }
    } else if panel.begin_preview(rect, Instant::now()) {
        PANEL.set(panel);
        if let Some(hwnd) = window {
            if !start_timer(hwnd) {
                panel.cancel_preview();
                slots::clear_focus();
                PANEL.set(panel);
            }
        } else {
            cold_preview(app.clone(), panel.popup);
        }
    }
}

fn leave_preview(app: &AppHandle) {
    let mut panel = PANEL.get();
    let left_after_menu = panel.popup == Popup::UntilLeave
        && cursor().is_some_and(|p| panel.anchor.is_none_or(|r| !r.contains(p)));
    if !matches!(panel.popup, Popup::Pending { .. }) && !left_after_menu {
        // A visible preview has its own leave timer, allowing the pointer
        // to cross the gap between the badge and its contents.
        return;
    }
    slots::clear_focus();
    panel.popup = Popup::Ready;
    PANEL.set(panel);
    if let Some(hwnd) = hover(app) {
        stop_timer(hwnd)
    }
}

pub(super) enum BadgeHover {
    Enter {
        key: String,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Leave(String),
    Press,
}

pub(super) fn on_badge(app: &AppHandle, event: BadgeHover) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || match event {
        BadgeHover::Enter {
            key,
            x,
            y,
            width,
            height,
        } => {
            let rect = Bounds {
                left: x,
                top: y,
                right: x + width,
                bottom: y + height,
            };
            preview_at(&handle, rect, slots::Source::Taskbar(&key));
        }
        BadgeHover::Leave(key) => {
            if slots::over_badge(Some(&key)) {
                leave_preview(&handle);
            }
        }
        BadgeHover::Press => {
            let mut panel = PANEL.get();
            if panel.pinned || !matches!(panel.popup, Popup::Ready | Popup::Pending { .. }) {
                return;
            }
            panel.cancel_preview();
            panel.left = None;
            panel.anchor = None;
            PANEL.set(panel);
            slots::clear_focus();
            if let Some(hwnd) = hover(&handle) {
                dismiss_hover(hwnd);
            }
        }
    });
}

fn on_tray(tray: &TrayIcon<tauri::Wry>, event: TrayIconEvent) {
    let app = tray.app_handle();
    let mut panel = PANEL.get();
    if matches!(panel.popup, Popup::Menu | Popup::Exiting) {
        return;
    }
    match event {
        TrayIconEvent::Enter { rect, .. } | TrayIconEvent::Move { rect, .. } => {
            preview_at(
                app,
                Bounds::tray(rect),
                slots::Source::Tray(tray.id().as_ref()),
            );
        }
        TrayIconEvent::Leave { rect, .. } => {
            // Windows detects Leave using a separate timer on each icon.
            // A late Leave from A must not cancel B's pending preview.
            if panel.anchor == Some(Bounds::tray(rect)) && !slots::over_badge(None) {
                leave_preview(app);
            }
        }
        TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            rect,
            ..
        } => {
            open_menu(tray, Bounds::tray(rect));
        }
        TrayIconEvent::Click {
            button,
            button_state,
            rect,
            ..
        } => {
            if !panel.pinned && !matches!(panel.popup, Popup::Closing { .. }) {
                slots::clear_focus();
                panel.anchor = Some(Bounds::tray(rect));
                panel.popup = Popup::UntilLeave;
                panel.left = None;
                PANEL.set(panel);
                if let Some(hwnd) = hover(app) {
                    dismiss_hover(hwnd);
                    start_timer(hwnd);
                }
            }
            if button == MouseButton::Left && button_state == MouseButtonState::Up {
                if let Some(key) = slots::device_key(tray.id().as_ref()) {
                    crate::desktop::tray_action(app, &format!("device:{key}"));
                } else {
                    crate::desktop::tray_action(app, "open");
                }
            }
        }
        _ => (),
    }
}

struct TrayItems {
    handles: [MenuItem<tauri::Wry>; 6],
    shortcuts: MenuItem<tauri::Wry>,
    menu: Menu<tauri::Wry>,
    demo: bool,
    updates: Updates,
}

struct Frame {
    state: TrayState,
    pinned: bool,
    show_hover: bool,
    locale: String,
}

#[derive(Default)]
struct Updates(Mutex<Option<Frame>>);

impl Updates {
    // The first writer schedules the GUI task. Later writers replace only
    // its payload, so an old frame can't overwrite a newer user action.
    fn stage(&self, frame: Frame) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(frame)
            .is_none()
    }

    fn take(&self) -> Option<Frame> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

fn menu_labels(locale: &str, pinned: bool) -> [&'static str; 6] {
    [
        translate(locale, "打开 BatteryHub", "Open BatteryHub"),
        translate(locale, "立即刷新", "Refresh now"),
        translate(locale, "设置", "Settings"),
        if pinned {
            translate(locale, "取消固定浮窗", "Unpin device list")
        } else {
            translate(locale, "固定浮窗", "Pin device list")
        },
        translate(locale, "申请设备支持", "Request device support"),
        translate(locale, "退出 BatteryHub", "Exit BatteryHub"),
    ]
}

pub(super) fn main_title(locale: &str, demo: bool) -> String {
    if demo {
        format!("BatteryHub · {}", translate(locale, "演示", "Demo"))
    } else {
        "BatteryHub".into()
    }
}

pub(super) fn hover_title(locale: &str) -> String {
    format!("BatteryHub · {}", translate(locale, "电量", "Battery"))
}

// Keep the original menu and event handlers. Only mutate native handles on
// the UI thread, and never hold the monitor or language borrow across a call.
fn shortcut_label(locale: &str, enabled: bool) -> &'static str {
    if enabled {
        translate(locale, "停用全部快捷键", "Disable all shortcuts")
    } else {
        translate(locale, "启用快捷键", "Enable shortcuts")
    }
}

fn relabel(app: &AppHandle, locale: &str, pinned: bool, enabled: bool, pin_changed: bool) {
    let changed = TRAY_LANGUAGE.with_borrow(|old| old != locale);
    if !changed && !pin_changed {
        return;
    }
    let Some(menu) = app.try_state::<TrayItems>() else {
        return;
    };
    let mut ok = true;
    ok &= menu
        .shortcuts
        .set_text(shortcut_label(locale, enabled))
        .is_ok();
    for (item, label) in menu.handles.iter().zip(menu_labels(locale, pinned)) {
        ok &= item.set_text(label).is_ok();
    }
    if changed {
        if menu.demo
            && let Some(main) = app.get_webview_window("main")
        {
            ok &= main.set_title(&main_title(locale, true)).is_ok();
        }
        if let Some(hover) = app.get_webview_window("hover") {
            ok &= hover.set_title(&hover_title(locale)).is_ok();
        }
    }
    // Retry failed shell calls on the next read.
    TRAY_LANGUAGE.with_borrow_mut(|old| {
        old.clear();
        if ok {
            old.push_str(locale);
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Visibility {
    Keep,
    Show,
    Hide,
}

fn visibility(old: Panel, next: Panel, visible: bool) -> Visibility {
    if next.popup.blocks(next.pinned) {
        return if visible {
            Visibility::Hide
        } else {
            Visibility::Keep
        };
    }
    // Unpin dismisses the floating list where the user left it. Moving the
    // pointer over the tray will open a fresh preview at the tray position.
    if visible && !next.pinned && (old.pinned || !next.enabled) {
        Visibility::Hide
    } else if next.pinned && (!visible || !old.pinned) || visible && next.size != old.size {
        Visibility::Show
    } else {
        Visibility::Keep
    }
}

pub fn setup(app: &AppHandle, locale: &str, demo: bool) -> tauri::Result<()> {
    if app.tray_by_id(ID).is_some() {
        return Ok(());
    }
    let [open, refresh, settings, pin, support, exit] = menu_labels(locale, false);
    let item = |id: &str, label: &str| MenuItem::with_id(app, id, label, true, None::<&str>);
    let open = item("tray.open", open)?;
    let refresh = item("tray.refresh", refresh)?;
    let settings = item("tray.settings", settings)?;
    let pin = item("tray.pin", pin)?;
    let shortcuts = item("tray.shortcuts", shortcut_label(locale, true))?;
    let support = item("tray.support", support)?;
    let exit = item("tray.exit", exit)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &open, &refresh, &settings, &pin, &shortcuts, &support, &sep, &exit,
        ],
    )?;
    TrayIconBuilder::with_id(ID)
        .icon(Meter::from_level(None, DEFAULT_LEVELS).image(tray_side()))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .show_menu_on_right_click(false)
        .on_menu_event(|app, event| {
            if let Some(action) = event.id().as_ref().strip_prefix("tray.")
                && matches!(
                    action,
                    "open" | "refresh" | "settings" | "pin" | "shortcuts" | "support" | "exit"
                )
            {
                if action == "exit" {
                    let mut panel = PANEL.get();
                    panel.popup = Popup::Exiting;
                    PANEL.set(panel);
                    if let Some(hwnd) = hover(app) {
                        hide(hwnd)
                    }
                }
                crate::desktop::tray_action(app, action);
            }
        })
        .on_tray_icon_event(on_tray)
        .build(app)?;
    app.manage(TrayItems {
        handles: [open, refresh, settings, pin, support, exit],
        shortcuts,
        menu,
        demo,
        updates: Updates::default(),
    });
    TRAY_LANGUAGE.set(locale.to_owned());
    Ok(())
}

// Call in monitor order. No window or tray operation runs under either lock.
pub(super) fn stage(
    app: &AppHandle,
    state: TrayState,
    pinned: bool,
    show_hover: bool,
    locale: String,
) -> bool {
    app.state::<TrayItems>().updates.stage(Frame {
        state,
        pinned,
        show_hover,
        locale,
    })
}

pub(super) fn update(app: &AppHandle) {
    let app_handle = app.clone();
    let dispatch = app.run_on_main_thread(move || {
        let app = &app_handle;
        let Some(Frame {
            state,
            pinned,
            show_hover,
            locale,
        }) = app.state::<TrayItems>().updates.take()
        else {
            return;
        };
        let Some(tray) = app.tray_by_id(ID) else {
            return;
        };
        let previous = PANEL.get();
        let mut panel = previous;
        let (size, lost_target) = state.preview_size(show_hover && !pinned);
        overflow::sync(app, show_hover && !pinned);
        panel.size = size;
        panel.pin_preference = state.pin_preference;
        panel.shortcuts_enabled = state.shortcuts_enabled;
        if !panel.pin_preference {
            panel.suspended_pin = None;
        }
        state.sync(app);
        panel.enabled = show_hover;
        panel.pinned = pinned;
        let cancelled = (!show_hover || pinned || lost_target) && panel.cancel_preview();
        if previous.pinned != pinned {
            panel.left = None;
        }
        relabel(
            app,
            &locale,
            panel.pin_preference,
            panel.shortcuts_enabled,
            previous.pin_preference != panel.pin_preference
                || previous.shortcuts_enabled != panel.shortcuts_enabled,
        );
        let Some(hwnd) = hover(app) else {
            if pinned && panel.anchor.is_none() {
                panel.anchor = tray.rect().ok().flatten().map(Bounds::tray);
            }
            PANEL.set(panel);
            if pinned && panel.popup != Popup::Exiting {
                create_hover(app);
            }
            return;
        };
        // A refresh may change the preferred size during dismissal. Only a
        // fresh pointer visit or an explicit pin may cancel that dismissal.
        let showing = unsafe { IsWindowVisible(hwnd) } != 0;
        let visible = showing && !window_lifecycle::exiting("hover");
        // Game mode may hide the panel long enough for the WebView to be
        // retired. Remember the dragged position without changing settings.
        if previous.pinned && !pinned && panel.pin_preference {
            panel.suspended_pin = window_bounds(hwnd);
        }
        if cancelled {
            stop_timer(hwnd);
        }
        if pinned && !visible && panel.anchor.is_none() {
            panel.anchor = tray.rect().ok().flatten().map(Bounds::tray);
        }
        PANEL.set(panel);
        if showing && (lost_target || !show_hover && !pinned && crate::desktop::game_quiet(app)) {
            hide(hwnd);
            return;
        }
        match visibility(previous, panel, visible) {
            Visibility::Hide if panel.popup == Popup::Ready => dismiss_hover(hwnd),
            Visibility::Hide => hide(hwnd),
            Visibility::Show => present(hwnd, panel, visible && pinned),
            Visibility::Keep => (),
        }
    });
    if dispatch.is_err() {
        app.state::<TrayItems>().updates.take();
    }
}

// Reserve the trailing NUL and never split a UTF-16 surrogate pair.
fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0; N];
    let mut n = 0;
    for ch in text.chars() {
        if ch == '\0' || n + ch.len_utf16() >= N {
            break;
        }
        n += ch.encode_utf16(&mut out[n..]).len();
    }
    out
}

/// NIM_MODIFY never registers a second icon. The Tauri tray handle is public,
/// while the numeric shell ID isn't. Verify each candidate against that HWND.
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    if !crate::desktop::game_quiet(app) {
        balloon(app, title, body, false);
    }
}

pub(crate) fn battery_notification(app: &AppHandle, title: &str, body: &str) {
    if !crate::desktop::game_quiet(app) {
        balloon(app, title, body, true);
    }
}

pub(crate) fn dismiss_notification(app: &AppHandle) {
    balloon(app, "", "", true);
}

fn balloon(app: &AppHandle, title: &str, body: &str, silent: bool) {
    let Some(tray) = app.tray_by_id(ID) else {
        return;
    };
    let title = wide(title);
    let body = wide(body);
    let handle = app.clone();
    let _ = tray.with_inner_tray_icon(move |icon| {
        // The main-thread callback may run after switching to a game.
        if body[0] != 0 && crate::desktop::game_quiet(&handle) {
            return;
        }
        let hwnd = icon.window_handle();
        // A closed overflow area may not provide any rectangle. In that case
        // tray-icon 0.27 assigns the permanent first Windows icon ID 1.
        let uid = (1..=8)
            .find(|&uid| {
                let id = NOTIFYICONIDENTIFIER {
                    cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                    hWnd: hwnd,
                    uID: uid,
                    ..Default::default()
                };
                let mut rect = RECT::default();
                // SAFETY: HWND is borrowed from the live icon on the UI thread.
                unsafe { Shell_NotifyIconGetRect(&id, &mut rect) == 0 }
            })
            .unwrap_or(1);
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: uid,
            uFlags: NIF_INFO,
            szInfoTitle: title,
            szInfo: body,
            dwInfoFlags: NIIF_INFO
                | NIIF_RESPECT_QUIET_TIME
                | if silent { NIIF_NOSOUND } else { 0 },
            ..Default::default()
        };
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    });
}

#[cfg(test)]
mod native_test;

#[cfg(test)]
mod tests {
    use super::PopupSize::{Canvas, Framed};
    use super::*;

    #[test]
    fn pending_tray_render_uses_latest_readings_and_game_state_as_one_frame() {
        let updates = Updates::default();
        let mut m = batteryhub::monitor::Monitor::open(true);
        m.settings.pinned = true;
        let frame = |playing: bool, locale: &str| Frame {
            state: TrayState::from_monitor(&m),
            pinned: !playing,
            show_hover: !playing,
            locale: locale.into(),
        };
        assert!(updates.stage(frame(false, "en")));
        assert!(!updates.stage(frame(true, "zh-CN")));
        let game = updates.take().unwrap();
        assert!(game.state.pin_preference && !game.pinned && !game.show_hover);
        assert_eq!(game.locale, "zh-CN");
        assert!(updates.take().is_none());
        assert!(updates.stage(frame(true, "zh-CN")));
        assert!(!updates.stage(frame(false, "de")));
        let restored = updates.take().unwrap();
        assert!(restored.pinned && restored.show_hover);
        assert_eq!(restored.locale, "de");
        assert!(updates.take().is_none());
    }

    fn bounds(left: i32, top: i32, right: i32, bottom: i32) -> Bounds {
        Bounds {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn an_unknown_level_is_crossed_out_and_zero_is_an_alert() {
        let unknown = Meter::from_level(None, DEFAULT_LEVELS);
        assert_eq!(unknown, Meter::from_level(Some(-1), DEFAULT_LEVELS));
        assert_eq!(unknown, Meter::from_level(Some(101), DEFAULT_LEVELS));
        let zero = Meter::from_level(Some(0), DEFAULT_LEVELS);
        assert_eq!(zero.severity, Severity::Emergency);
        assert_eq!(unknown.severity, Severity::Normal);
        let img = unknown.image(SIDE);
        let pixel = |x: usize, y: usize| &img.rgba()[4 * (y * SIDE + x)..][..4];
        assert_eq!(pixel(14, 16)[0], 24);
        assert_eq!(pixel(7, 16)[0], 255);
        assert_eq!(pixel(30, 16)[3], 255);
        assert_eq!(pixel(0, 0)[3], 0);
        assert_ne!(zero.image(SIDE).rgba(), img.rgba());
    }

    #[test]
    fn tray_labels_use_the_application_locale_and_pin_state() {
        let zh = menu_labels("zh-CN", false);
        let en = menu_labels("en", false);
        assert_eq!(
            zh,
            [
                "打开 BatteryHub",
                "立即刷新",
                "设置",
                "固定浮窗",
                "申请设备支持",
                "退出 BatteryHub"
            ]
        );
        assert_eq!(
            en,
            [
                "Open BatteryHub",
                "Refresh now",
                "Settings",
                "Pin device list",
                "Request device support",
                "Exit BatteryHub"
            ]
        );
        assert_eq!(menu_labels("en", true)[3], "Unpin device list");
        assert_eq!(menu_labels("zh-CN", true)[3], "取消固定浮窗");
        assert_eq!(menu_labels("ja-JP", false)[2], "設定");
        assert_eq!(shortcut_label("zh-CN", true), "停用全部快捷键");
        assert_eq!(shortcut_label("en", false), "Enable shortcuts");
        assert_eq!(shortcut_label("ja-JP", false), "ショートカットを有効にする");
        assert_eq!(main_title("en", true), "BatteryHub · Demo");
        assert_eq!(main_title("zh-CN", false), "BatteryHub");
        assert_eq!(hover_title("en"), "BatteryHub · Battery");
    }

    #[test]
    fn the_monochrome_meter_fills_as_the_battery_charges() {
        let mut last = 0;
        for pct in [21, 25, 50, 75, 100] {
            let image = Meter::from_level(Some(pct), DEFAULT_LEVELS).image(SIDE);
            let pixels = image.rgba().as_chunks::<4>().0;
            assert!(pixels.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
            let ink = pixels[18 * SIDE..19 * SIDE]
                .iter()
                .map(|p| u32::from(p[3]) * u32::from(255 - p[0]))
                .sum::<u32>();
            assert!(ink > last);
            last = ink;
        }
    }

    #[test]
    fn chooser_redraws_each_style_at_its_own_physical_size() {
        let meter = Meter::from_level(Some(76), DEFAULT_LEVELS);
        for (requested, side) in [
            (0, 16),
            (26, 26),
            (33, 33),
            (39, 39),
            (52, 52),
            (usize::MAX, 128),
        ] {
            for style in [
                "device", "halo", "glyph", "number", "classic", "battery", "ring",
            ] {
                let actual = preview_meters_at(
                    false,
                    Default::default(),
                    DEFAULT_LEVELS,
                    style,
                    "#7049cd",
                    Some(76),
                    Some("keyboard"),
                    false,
                    requested,
                );
                let expected = icons::Face::new(
                    meter,
                    style,
                    "#7049cd",
                    false,
                    Some(icons::symbol("keyboard")),
                )
                .on_light(false)
                .image(side);
                assert_eq!(actual[0].len(), side * side * 4);
                assert!(actual[0] == expected.rgba(), "{style} at {side}px");
            }
        }
    }

    #[test]
    fn previews_use_the_actual_distinct_grayscale_icons() {
        let levels = [35, 16, 7];
        let previews = preview_meters(levels, "classic", "", None, None);
        assert_eq!(previews.len(), 3);
        for (index, pct) in levels.into_iter().enumerate() {
            let pixels = &previews[index];
            assert_eq!(
                pixels.len(),
                icons::REFERENCE_SIDE * icons::REFERENCE_SIDE * 4
            );
            assert_eq!(
                pixels.as_slice(),
                Meter::from_level(Some(pct), levels)
                    .image(icons::REFERENCE_SIDE)
                    .rgba()
            );
            assert!(
                pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[0] == p[1] && p[1] == p[2])
            );
        }
        for (left, right) in [(0, 1), (1, 2), (0, 2)] {
            let changed = previews[left]
                .as_chunks::<4>()
                .0
                .iter()
                .zip(previews[right].as_chunks::<4>().0)
                .filter(|(a, b)| a[0].abs_diff(b[0]) > 100)
                .count();
            assert!(changed > 90, "only {changed} high-contrast pixels changed");
        }
    }

    #[test]
    fn tray_respects_configured_boundaries_and_preserves_landscape_aspect() {
        let severity = |n| Meter::from_level(Some(n), [30, 18, 8]).severity;
        assert_eq!(severity(31), Severity::Normal);
        assert_eq!(severity(30), Severity::Low);
        assert_eq!(severity(18), Severity::Critical);
        assert_eq!(severity(8), Severity::Emergency);
        let image = Meter::from_level(Some(0), DEFAULT_LEVELS).image(SIDE);
        let center_rows: Vec<_> = (0..SIDE)
            .filter(|y| image.rgba()[(y * SIDE + 14) * 4 + 3] != 0)
            .collect();
        assert_eq!(center_rows.first(), Some(&4));
        assert_eq!(center_rows.last(), Some(&27));
    }

    #[test]
    fn pinned_panel_returns_to_work_area_even_if_dpi_and_dimensions_are_unchanged() {
        let work = Bounds {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        for left in [-1000, 1800, 0, 1450] {
            let old = Bounds {
                left,
                top: 40,
                right: left + 344,
                bottom: 244,
            };
            let target = placement(old, work, 96, PopupSize::Framed(100), Some(old));
            let next = recovered_panel(old, work, target, true);
            assert!(next.left >= 0 && next.right <= work.right);
            assert_eq!(next.right - next.left, 344);
            assert_eq!(next == old, matches!(left, 0 | 1450));
            assert_eq!(recovered_panel(old, work, target, false), target);
        }
    }
    #[test]
    fn negative_monitor_origin_and_dpi() {
        let icon = bounds(-40, 1030, -16, 1054);
        let area = bounds(-1920, 0, 0, 1024);
        let list = placement(icon, area, 144, Framed(7 * 62), None);
        assert_eq!(list.right, -12);
        assert_eq!(list.right - list.left, 516);
        assert_eq!(list.bottom - list.top, 807);
        assert_eq!(list.bottom, 1012);
        assert!(list.contains(list.center()));
    }

    #[test]
    fn custom_layout_resizes_a_pinned_preview_and_scales_once_on_nonprimary_monitors() {
        let old = Panel {
            pinned: true,
            ..PANEL.get()
        };
        let next = Panel {
            size: Framed(2 * 108),
            ..old
        };
        assert_eq!(visibility(old, next, true), Visibility::Show);
        let work = bounds(-2560, -1440, 0, -44);
        let anchor = bounds(-122, -35, -96, -8);
        for dpi in [96, 120, 144, 168, 192, 240, 288, 384] {
            let px = |n| (n * dpi as i32 + 48) / 96;
            let rect = placement(anchor, work, dpi, next.size, None);
            assert_eq!(rect.right - rect.left, px(344));
            assert_eq!(rect.bottom - rect.top, px(320));
            let tall = placement(anchor, work, dpi, Framed(7 * 228), Some(rect));
            assert!(tall.left >= work.left && tall.right <= work.right);
            assert!(tall.top >= work.top && tall.bottom <= work.bottom);
        }
    }

    #[test]
    fn canvas_uses_the_entire_popup_and_reflows_on_width_only_edits() {
        let work = bounds(-3840, -2160, 0, -60);
        let anchor = bounds(-227, -58, -195, -26);
        let old = Panel {
            size: Canvas {
                width: 64,
                height: 32,
            },
            ..PANEL.get()
        };
        let next = Panel {
            size: Canvas {
                width: 377,
                height: 32,
            },
            ..old
        };
        assert_eq!(visibility(old, next, false), Visibility::Keep);
        assert_eq!(visibility(old, next, true), Visibility::Show);
        assert_eq!(visibility(next, next, true), Visibility::Keep);
        for dpi in [96, 120, 144, 168, 192, 240, 288, 384] {
            let px = |n| (n * dpi as i32 + 48) / 96;
            for size in [old.size, next.size] {
                let r = placement(anchor, work, dpi, size, None);
                let (w, h) = size.logical();
                assert_eq!((r.right - r.left, r.bottom - r.top), (px(w), px(h)));
                assert!(r.left >= work.left && r.right <= work.right);
                assert!(r.top >= work.top && r.bottom <= work.bottom);
            }
        }
        // Even a design the exact same outer size as a framed detail
        // changes presentation and must signal the active preview.
        let framed = Panel {
            size: Framed(184),
            ..old
        };
        let canvas = Panel {
            size: Canvas {
                width: 344,
                height: 288,
            },
            ..old
        };
        assert_eq!(framed.size.logical(), canvas.size.logical());
        assert_eq!(visibility(framed, canvas, true), Visibility::Show);
    }

    #[test]
    fn large_canvas_fits_both_axes_without_distorting_its_aspect_ratio() {
        let size = Canvas {
            width: 1280,
            height: 960,
        };
        let monitor = bounds(-960, -1440, 0, 0);
        let vertical = bounds(-998, -895, -966, -863);
        let r = placement(vertical, monitor, 192, size, None);
        assert_eq!((r.left, r.right), (-944, -16));
        assert_eq!(r.bottom - r.top, 696);
        let work = bounds(0, 48, 1920, 832);
        let top = bounds(1000, 8, 1032, 40);
        let r = placement(top, work, 192, size, None);
        assert_eq!((r.top, r.bottom), (64, 816));
        assert_eq!(r.right - r.left, 1003);
        assert_eq!(size.fit(96, 1500, 1100), (1280, 960));
    }

    #[test]
    fn mixed_rows_resize_around_the_tray_or_preserve_the_dragged_pin() {
        let anchor = bounds(-420, -35, -392, -7);
        let work = bounds(-2560, -1440, 0, -44);
        let old = Panel {
            size: Framed(62 + 56 + 109),
            ..PANEL.get()
        };
        let next = Panel {
            size: Framed(62 + 56 + 109 + 62),
            ..old
        };
        assert_eq!(visibility(old, next, false), Visibility::Keep);
        assert_eq!(visibility(old, next, true), Visibility::Show);
        let first = placement(anchor, work, 120, old.size, None);
        let resized = placement(anchor, work, 120, next.size, None);
        assert_eq!(first.bottom, resized.bottom);
        assert_eq!(resized.bottom - resized.top, 492); // ceil(393 * 1.25)
        let dragged = bounds(-1810, -1230, -1380, -816);
        let pinned = placement(anchor, work, 168, next.size, Some(dragged));
        assert_eq!((pinned.left, pinned.top), (dragged.left, dragged.top));
        assert_eq!(pinned.bottom - pinned.top, 688); // ceil(393 * 1.75)
        let capped = placement(anchor, work, 192, Framed(7 * 228), Some(dragged));
        assert_eq!(
            (capped.top, capped.bottom),
            (work.top + 16, work.bottom - 16)
        );
    }

    #[test]
    fn top_and_side_taskbars_keep_preview_in_work_area() {
        let area = bounds(0, 50, 1920, 1080);
        let list = placement(
            bounds(1850, 10, 1880, 40),
            area,
            96,
            Framed(slots::DEFAULT_ROW),
            None,
        );
        assert_eq!(list, bounds(1568, 58, 1912, 224));
        let area = bounds(54, 0, 1024, 768);
        let list = placement(bounds(10, 510, 42, 542), area, 96, Framed(2 * 62), None);
        assert_eq!(list.left, 62);
        let old = bounds(134, 160, 478, 388);
        let resized = placement(list, area, 96, Framed(3 * 62), Some(old));
        assert_eq!(resized, bounds(134, 160, 478, 450));
    }

    #[test]
    fn hover_shadows_keep_the_full_face_and_never_drift_a_pinned_window() {
        let work = bounds(-1920, -400, 0, 640);
        for dpi in [96, 120, 144, 168, 192] {
            let pad = HOVER_INSET * dpi as i32 / 96;
            for icon in [
                bounds(-20, 640, 0, 670),
                bounds(-1920, -430, -1880, -400),
                bounds(-1950, 200, -1920, 240),
                bounds(0, 333, 30, 363),
            ] {
                for size in [
                    Canvas {
                        width: 344,
                        height: 348,
                    },
                    Framed(156),
                    Framed(1999),
                ] {
                    let face = placement(icon, work, dpi, size, None);
                    let r = hover_placement(icon, work, dpi, size, None);
                    assert_eq!(
                        r,
                        bounds(
                            face.left - pad,
                            face.top - pad,
                            face.right + pad,
                            face.bottom + pad
                        )
                    );
                    assert!(
                        r.left >= work.left
                            && r.top >= work.top
                            && r.right <= work.right
                            && r.bottom <= work.bottom
                    );
                    assert_eq!(r, hover_placement(icon, work, dpi, size, Some(r)));
                }
            }
        }
    }

    #[test]
    fn hover_waits_250_ms_without_restarting_on_motion_or_refresh() {
        let icon = bounds(-32, 20, -8, 44);
        let now = Instant::now();
        let mut panel = PANEL.get();
        assert!(panel.begin_preview(icon, now));
        let almost = now + Duration::from_millis(249);
        assert!(!panel.begin_preview(icon, almost));
        assert!(!panel.preview_due(Some(icon.center()), almost));
        let next = Panel {
            size: Framed(5 * 62),
            ..panel
        };
        assert_eq!(visibility(panel, next, false), Visibility::Keep);
        assert!(panel.preview_due(Some(icon.center()), now + Duration::from_millis(250)));
        assert_eq!(panel.popup, Popup::Ready);
        assert!(!panel.preview_due(Some(icon.center()), now + SHOW_DELAY * 2));
    }

    #[test]
    fn passing_over_the_icon_or_losing_the_cursor_cancels_the_preview() {
        let icon = bounds(10, 10, 34, 34);
        let now = Instant::now();
        for point in [None, Some(POINT { x: 34, y: 10 })] {
            let mut panel = PANEL.get();
            assert!(panel.begin_preview(icon, now));
            assert!(!panel.preview_due(point, now + SHOW_DELAY));
            assert_eq!(panel.popup, Popup::Ready);
            assert!(panel.begin_preview(icon, now + SHOW_DELAY));
            assert!(!panel.preview_due(Some(icon.center()), now + SHOW_DELAY));
            assert!(panel.cancel_preview());
            assert!(!panel.preview_due(Some(icon.center()), now + SHOW_DELAY * 2));
        }
    }

    #[test]
    fn moving_the_icon_restarts_dwell_and_settings_can_interrupt_it() {
        let first = bounds(4, 4, 24, 24);
        let next = bounds(80, 4, 100, 24);
        let now = Instant::now();
        let mut panel = PANEL.get();
        assert!(panel.begin_preview(first, now));
        assert!(panel.begin_preview(next, now + Duration::from_millis(200)));
        assert!(!panel.preview_due(Some(next.center()), now + SHOW_DELAY));
        for pinned in [true, false] {
            let mut edited = Panel {
                enabled: false,
                pinned,
                ..panel
            };
            assert!(edited.cancel_preview());
            let expected = if pinned {
                Visibility::Show
            } else {
                Visibility::Keep
            };
            assert_eq!(visibility(panel, edited, false), expected);
            assert!(!edited.preview_due(Some(next.center()), now + SHOW_DELAY * 2));
        }
        for popup in [Popup::Menu, Popup::UntilLeave, Popup::Exiting] {
            let mut blocked = Panel { popup, ..panel };
            assert!(!blocked.cancel_preview());
            assert!(!blocked.preview_due(Some(next.center()), now + SHOW_DELAY * 2));
            assert_eq!(blocked.popup, popup);
        }
    }

    #[test]
    fn travelling_between_icon_and_preview_does_not_close_it() {
        let mut left = None;
        let now = Instant::now();
        assert!(!hide_due(&mut left, false, now));
        assert!(!hide_due(&mut left, true, now + Duration::from_millis(300)));
        assert!(!hide_due(&mut left, false, now + HIDE_DELAY));
        assert!(hide_due(&mut left, false, now + HIDE_DELAY * 2));
    }

    #[test]
    fn pin_opens_and_unpin_dismisses_with_or_without_hover() {
        for enabled in [true, false] {
            let plain = Panel {
                enabled,
                pinned: false,
                ..PANEL.get()
            };
            let pin = Panel {
                pinned: true,
                ..plain
            };
            assert_eq!(visibility(plain, plain, false), Visibility::Keep);
            assert_eq!(visibility(plain, pin, false), Visibility::Show);
            assert_eq!(visibility(plain, pin, true), Visibility::Show);
            assert_eq!(visibility(pin, pin, true), Visibility::Keep);
            assert_eq!(visibility(pin, plain, true), Visibility::Hide);
            assert_eq!(visibility(pin, plain, false), Visibility::Keep);
        }
    }

    #[test]
    fn cold_menu_runs_without_creating_a_preview_or_needing_a_timer() {
        let _guard = slots::TARGET_TEST.lock().unwrap();
        let old = PANEL.get();
        let anchor = bounds(10, 10, 34, 34);
        PANEL.set(Panel {
            popup: Popup::Pending {
                since: Instant::now(),
            },
            ..old
        });
        let mut opened = 0;
        track_menu(
            || None,
            anchor,
            || {
                opened += 1;
                assert_eq!(PANEL.get().popup, Popup::Menu);
                track_menu(|| None, anchor, || panic!("nested menu"));
            },
        );
        assert_eq!(opened, 1);
        assert!(matches!(
            PANEL.get().popup,
            Popup::Ready | Popup::UntilLeave
        ));
        assert_eq!(ACTIVE_TIMER.get(), 0);
        PANEL.set(old);
    }

    #[test]
    fn menu_blocks_nested_motion_refresh_and_pin_updates() {
        let anchor = bounds(10, 10, 34, 34);
        let old = PANEL.get();
        for popup in [
            Popup::Menu,
            Popup::Closing { preserve_pin: true },
            Popup::Closing {
                preserve_pin: false,
            },
            Popup::Exiting,
        ] {
            for pinned in [true, false] {
                let next = Panel {
                    popup,
                    pinned,
                    size: Framed(6 * 62),
                    ..old
                };
                assert!(!next.may_preview(anchor, Some(anchor.center())));
                assert_eq!(visibility(old, next, true), Visibility::Hide);
                assert_eq!(visibility(old, next, false), Visibility::Keep);
            }
        }
        // No timer, no matter how late, can end a still-open native menu.
        for popup in [Popup::Menu, Popup::Exiting] {
            assert_eq!(popup.after_timer(false), popup);
            assert_eq!(popup.after_timer(true), popup);
        }
    }

    #[test]
    fn escape_over_icon_needs_real_departure_not_a_timeout() {
        let anchor = bounds(-170, 30, -145, 55);
        let mut panel = Panel {
            popup: Popup::Closing {
                preserve_pin: false,
            },
            ..PANEL.get()
        };
        for _ in 0..500 {
            panel.popup = panel.popup.after_timer(false);
            assert_eq!(panel.popup, Popup::UntilLeave);
            assert!(!panel.may_preview(anchor, Some(anchor.center())));
        }
        panel.popup = panel.popup.after_timer(true);
        assert!(panel.may_preview(anchor, Some(anchor.center())));
    }

    #[test]
    fn outside_click_does_not_replay_an_old_enter_and_pin_is_restored_only_if_requested() {
        let anchor = bounds(100, 100, 124, 124);
        let mut panel = Panel {
            popup: Popup::Closing { preserve_pin: true },
            pinned: true,
            ..PANEL.get()
        };
        let closed = panel.popup.after_timer(true);
        assert_eq!(closed, Popup::Ready);
        let pinned = Panel {
            popup: closed,
            ..panel
        };
        assert_eq!(visibility(panel, pinned, false), Visibility::Show);
        assert!(!pinned.may_preview(anchor, Some(anchor.center())));
        panel.pinned = false;
        panel.popup = closed;
        assert_eq!(visibility(pinned, panel, false), Visibility::Keep);
        assert!(!panel.may_preview(anchor, None));
        assert!(!panel.may_preview(anchor, Some(POINT { x: 124, y: 100 })));
        assert!(panel.may_preview(anchor, Some(anchor.center())));
    }

    #[test]
    fn cancelled_timer_cannot_restore_or_dismiss_the_next_panel() {
        let original = PANEL.get();
        let closing = Popup::Closing { preserve_pin: true };
        PANEL.set(Panel {
            popup: closing,
            pinned: true,
            ..original
        });
        ACTIVE_TIMER.set(TIMER + 2);
        // SAFETY: the expired ID must return before using the window handle.
        unsafe {
            check_pointer(std::ptr::null_mut(), 0, TIMER + 1, 0);
        }
        assert_eq!(PANEL.get().popup, closing);
        assert_eq!(ACTIVE_TIMER.replace(0), TIMER + 2);
        PANEL.set(original);
    }

    #[test]
    fn balloon_text_keeps_a_terminator_and_complete_characters() {
        assert_eq!(wide::<3>("a🔋"), [97, 0, 0]);
        let name = wide::<4>("a🔋z");
        assert_eq!(String::from_utf16(&name[..3]).unwrap(), "a🔋");
        assert_eq!(name[3], 0);
    }
}
