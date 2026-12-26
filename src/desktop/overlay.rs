//! A normal click-through window on the foreground monitor. No injection,
//! game process handles, input hooks or extra device queries.
use super::*;
use batteryhub::{alerts::Alert, localize::translate, monitor::Overlay};
use tauri::WebviewWindow;
use windows_sys::Win32::{
    Foundation::{RECT, S_OK},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect,
            GetWindowThreadProcessId, HWND_TOPMOST, IsIconic, SWP_NOACTIVATE, SWP_SHOWWINDOW,
            SetWindowPos,
        },
    },
};

pub(super) const WINDOW: &str = "battery-overlay";
#[derive(Default)]
pub(super) struct Controller(Mutex<Session>);
#[derive(Default)]
struct Session {
    running: bool,
    until: Option<Instant>,
    data: Value,
}

#[tauri::command]
pub(super) fn overlay_data(window: WebviewWindow, state: State<'_, Controller>) -> Value {
    if window.label() != WINDOW {
        return Value::Null;
    }
    state
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .data
        .clone()
}

// The native game HUD owns the screen while its shortcut or display policy
// is active. The edge indicator alone does not replace the fullscreen list.
fn active(settings: &Settings, game_active: bool, preview: bool) -> bool {
    preview || (settings.overlay.enabled && !(game_active && settings.game_overlay.enabled))
}

fn content(m: &Monitor, preview: bool) -> Value {
    let cfg = &m.settings.overlay;
    let locale = language(&m.settings);
    let mut rows = Vec::new();
    if preview {
        rows.push(json!({"name":translate(&locale,"预览 · 鼠标","Preview · Mouse"),"value":"15%","low":true}));
    } else if cfg.enabled {
        let mut eligible: Vec<_> = m
            .visible()
            .filter(|d| d.live() && !cfg.excluded.contains(&d.key))
            .map(|d| (d, m.low_reading(d)))
            .filter(|(_, low)| !cfg.low_only || *low)
            .collect();
        eligible.sort_by_key(|(d, low)| (!*low, d.percent));
        for (d, low) in eligible.into_iter().take(6) {
            let value = Alert::Low.reading(&locale, d);
            rows.push(json!({"name":m.settings.name(d),"value":value,"low":low}));
        }
    }
    json!({"opacity":cfg.opacity.clamp(35,100),"rows":rows})
}

fn placement(area: RECT, dpi: u32, corner: &str, count: usize) -> Option<[i32; 4]> {
    if !(1..=6).contains(&count) || !(48..=960).contains(&dpi) {
        return None;
    }
    let scale = |v: i32| (v * dpi as i32 + 48) / 96;
    let (width, height, margin) = (scale(236), scale(12 + 32 * count as i32), scale(18));
    if area.right - area.left < width + 2 * margin || area.bottom - area.top < height + 2 * margin {
        return None;
    }
    let left = matches!(corner, "topLeft" | "bottomLeft");
    let bottom = matches!(corner, "bottomLeft" | "bottomRight");
    Some([
        if left {
            area.left + margin
        } else {
            area.right - width - margin
        },
        if bottom {
            area.bottom - height - margin
        } else {
            area.top + margin
        },
        width,
        height,
    ])
}

fn bounds(cfg: &Overlay, preview: bool, n: usize) -> Option<[i32; 4]> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut dy) = (0, 0);
    // SAFETY: Windows validates the borrowed foreground HWND. All writable
    // buffers are local to this call.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() || IsIconic(hwnd) != 0 {
            return None;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null()
            || GetMonitorInfoW(monitor, &mut info) == 0
            || GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy) != S_OK
        {
            return None;
        }
        let area = if preview {
            info.rcWork
        } else {
            let mut rect = RECT::default();
            let mut pid = 0;
            let area = info.rcMonitor;
            if hwnd == GetShellWindow()
                || hwnd == GetDesktopWindow()
                || GetWindowThreadProcessId(hwnd, &mut pid) == 0
                || pid == std::process::id()
                || GetWindowRect(hwnd, &mut rect) == 0
                || rect.left > area.left
                || rect.top > area.top
                || rect.right < area.right
                || rect.bottom < area.bottom
            {
                return None;
            }
            area
        };
        placement(area, dpi, &cfg.corner, n)
    }
}

fn render(app: &AppHandle, preview: bool) -> tauri::Result<()> {
    let frame = {
        let rt = app.state::<Runtime>();
        let m = rt.guard();
        active(&m.settings, rt.game_active.load(Ordering::Acquire), preview)
            .then(|| (m.settings.overlay.clone(), content(&m, preview)))
    };
    let window = app.get_webview_window(WINDOW);
    let Some((cfg, data)) = frame else {
        if let Some(win) = window {
            win.destroy()?
        }
        return Ok(());
    };
    let n = data["rows"].as_array().map_or(0, Vec::len);
    let Some([x, y, w, h]) = bounds(&cfg, preview, n) else {
        if let Some(win) = window
            && win.is_visible()?
        {
            win.hide()?
        }
        return Ok(());
    };
    let changed = {
        let state = app.state::<Controller>();
        let mut s = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let changed = s.data != data;
        s.data = data;
        changed
    };
    let win = if let Some(win) = window {
        if changed {
            win.emit("overlay-refresh", ())?
        }
        win
    } else {
        WebviewWindowBuilder::new(
            app,
            WINDOW,
            WebviewUrl::App("index.html#battery-overlay".into()),
        )
        .title("BatteryHub")
        .inner_size(236., 44.)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .focusable(false)
        .build()?
    };
    win.set_ignore_cursor_events(true)?;
    let handle = win.hwnd()?;
    // SAFETY: owned top-level window. Never activate it or capture input.
    unsafe {
        SetWindowPos(
            handle.0,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
    Ok(())
}

// No timer or WebView while disabled. Preview expires independently of polling.
pub(super) fn refresh(app: &AppHandle, preview: bool) {
    let rt = app.state::<Runtime>();
    let enabled = active(
        &rt.guard().settings,
        rt.game_active.load(Ordering::Acquire),
        preview,
    );
    let ctl = app.state::<Controller>();
    let mut s = ctl.0.lock().unwrap_or_else(|e| e.into_inner());
    if preview {
        s.until = Some(Instant::now() + Duration::from_secs(6))
    }
    if s.running || !enabled {
        return;
    }
    s.running = true;
    let app = app.clone();
    if thread::Builder::new()
        .name("battery-overlay".into())
        .spawn(move || {
            let rt = app.state::<Runtime>();
            let state = app.state::<Controller>();
            while !rt.stopped.load(Ordering::Relaxed) {
                let preview = state
                    .0
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .until
                    .is_some_and(|t| Instant::now() < t);
                if let Err(e) = render(&app, preview) {
                    batteryhub::trace(&format!("overlay: {e}"))
                }
                let m = rt.guard();
                let mut s = state.0.lock().unwrap_or_else(|e| e.into_inner());
                if !active(&m.settings, rt.game_active.load(Ordering::Acquire), preview)
                    && !s.until.is_some_and(|t| Instant::now() < t)
                    && app.get_webview_window(WINDOW).is_none()
                {
                    s.running = false;
                    s.data = Value::Null;
                    return;
                }
                drop(s);
                drop(m);
                thread::sleep(Duration::from_millis(750));
            }
        })
        .is_err()
    {
        s.running = false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_game_display_takes_priority_except_during_explicit_preview() {
        let mut s = Settings::default();
        assert!(!active(&s, false, false));
        assert!(active(&s, false, true));
        s.overlay.enabled = true;
        s.game_overlay.edge = true;
        assert!(active(&s, true, false));
        s.game_overlay.enabled = true;
        assert!(!active(&s, true, false));
        assert!(active(&s, true, true));
        assert!(active(&s, false, false));
    }

    #[test]
    fn overlay_excludes_hidden_stale_and_user_disabled_devices() {
        let mut m = Monitor::default();
        let row = |k: &str, p| Device {
            key: k.into(),
            name: k.into(),
            percent: p,
            ..Default::default()
        };
        m.devices = vec![
            row("hidden", 2),
            row("excluded", 1),
            row("high", 90),
            row("low", 4),
            Device {
                cached_at: Some(1),
                ..row("old", 3)
            },
        ];
        m.settings
            .devices
            .entry("hidden".into())
            .or_default()
            .hidden = true;
        assert_eq!(content(&m, false)["rows"], json!([]));
        assert_eq!(content(&m, true)["rows"][0]["value"], "15%");
        m.settings.overlay.enabled = true;
        m.settings.overlay.excluded.push("excluded".into());
        let data = content(&m, false);
        assert_eq!(data["rows"].as_array().unwrap().len(), 1);
        assert_eq!(data["rows"][0]["name"], "low");
        m.settings.overlay.low_only = false;
        assert_eq!(content(&m, false)["rows"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn corners_scale_and_follow_negative_monitor_origins() {
        let rect = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert_eq!(
            placement(rect, 144, "topLeft", 1),
            Some([-1893, 27, 354, 66])
        );
        assert_eq!(
            placement(rect, 144, "bottomRight", 1),
            Some([-381, 987, 354, 66])
        );
        assert!(placement(rect, 96, "topLeft", 0).is_none());
    }
}
