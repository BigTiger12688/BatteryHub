//! Optional draggable meter. The shell owns notification icon placement, so
//! the floating meter is an independent, non-activating, frameless window.
use super::{Runtime, game};
use batteryhub::monitor::DockPosition;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, Window, WindowEvent,
};

pub(super) const LABEL: &str = "desk-bar";

#[derive(Default)]
pub(super) struct Bar {
    dragging: AtomicBool,
    pending: AtomicBool,
    dirty: AtomicBool,
}

fn encode(offset: i32, travel: u32) -> u16 {
    if travel == 0 {
        return 0;
    }
    ((f64::from(offset) / f64::from(travel)).clamp(0., 1.) * 10_000.).round() as u16
}

fn decode(origin: i32, travel: u32, fraction: u16) -> i32 {
    origin.saturating_add(
        (f64::from(travel) * f64::from(fraction.min(10000)) / 10000.).round() as i32,
    )
}

fn dimensions(app: &AppHandle) -> Option<(u32, u32, Option<DockPosition>)> {
    let rt = app.state::<Runtime>();
    let m = rt.guard();
    let s = &m.settings;
    if game::hide_overlays(&rt, s) || rt.stopped.load(Ordering::Acquire) {
        return None;
    }
    let count = m.visible().filter(|d| s.on_taskbar(d)).take(6).count() as u32;
    if count == 0 {
        return None;
    }
    let (cell, height) = match s.dock_size.as_str() {
        "compact" => (62, 26),
        "large" => (92, 42),
        _ => (76, 34),
    };
    Some((count * cell + 26, height, s.dock_position.clone()))
}

fn pixels(monitor: &Monitor, w: u32, h: u32) -> PhysicalSize<u32> {
    let scale = |n| (f64::from(n) * monitor.scale_factor()).round() as u32;
    PhysicalSize::new(
        scale(w).min(monitor.size().width),
        scale(h).min(monitor.size().height),
    )
}

fn travel(monitor: &Monitor, size: PhysicalSize<u32>) -> (u32, u32) {
    (
        monitor.size().width.saturating_sub(size.width),
        monitor.size().height.saturating_sub(size.height),
    )
}

fn place(
    win: &WebviewWindow,
    point: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
) -> tauri::Result<()> {
    if win.outer_position()? != point {
        win.set_position(point)?;
    }
    if win.inner_size()? != size {
        win.set_size(size)?;
    }
    Ok(())
}

fn apply(app: &AppHandle) -> tauri::Result<()> {
    let bar = app.state::<Bar>();
    let existing = app.get_webview_window(LABEL);
    let Some((width, height, anchor)) = dimensions(app) else {
        bar.dragging.store(false, Ordering::Release);
        if let Some(w) = existing {
            w.destroy()?;
        }
        return Ok(());
    };
    if bar.dragging.load(Ordering::Acquire) {
        return Ok(());
    }
    let target = anchor.as_ref().and_then(|p| {
        app.available_monitors()
            .ok()?
            .into_iter()
            .find(|m| m.name() == Some(&p.monitor))
    });
    // Preserve the saved display when unplugged. Reconnecting restores it.
    let anchor = anchor.filter(|_| target.is_some());
    let Some(monitor) = target.or(app.primary_monitor()?) else {
        return Ok(());
    };
    let size = pixels(&monitor, width, height);
    let origin = monitor.position();
    let (dx, dy) = travel(&monitor, size);
    let point = if let Some(p) = anchor {
        PhysicalPosition::new(decode(origin.x, dx, p.x), decode(origin.y, dy, p.y))
    } else {
        // Default above the taskbar, clear of its buttons and notification area.
        let area = monitor.work_area();
        let gap = (8. * monitor.scale_factor()).round() as i32;
        PhysicalPosition::new(
            (area.position.x + gap).clamp(origin.x, origin.x + dx as i32),
            (area.position.y + area.size.height as i32 - size.height as i32 - gap)
                .clamp(origin.y, origin.y + dy as i32),
        )
    };
    let w = match existing {
        Some(w) => w,
        None => {
            WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html#desk-bar".into()))
                .title("BatteryHub · Meter")
                .inner_size(f64::from(width), f64::from(height))
                .skip_taskbar(true)
                .decorations(false)
                .resizable(false)
                .always_on_top(true)
                .shadow(false)
                .transparent(true)
                .visible(false)
                .focused(false)
                .focusable(false)
                .build()?
        }
    };
    place(&w, point, size)?;
    if !w.is_visible()? {
        w.show()?;
    }
    Ok(())
}

pub(super) fn sync(app: &AppHandle) {
    let bar = app.state::<Bar>();
    let enabled = dimensions(app).is_some();
    if !enabled && !bar.pending.load(Ordering::Acquire) && app.get_webview_window(LABEL).is_none() {
        return;
    }
    // Never create WebView2 from a synchronous IPC or window event callback.
    // The constructor pumps messages. Pick up settings changed while opening
    // and coalesce WM_MOVE notifications from our own SetWindowPos calls.
    bar.dirty.store(true, Ordering::Release);
    if bar.pending.swap(true, Ordering::AcqRel) {
        return;
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let bar = handle.state::<Bar>();
        loop {
            bar.dirty.store(false, Ordering::Release);
            if let Err(e) = apply(&handle) {
                batteryhub::trace(&format!("desk bar: {e}"));
                let _ = handle.emit_to("main", "notice", e.to_string());
            }
            bar.pending.store(false, Ordering::Release);
            if !bar.dirty.load(Ordering::Acquire) || bar.pending.swap(true, Ordering::AcqRel) {
                break;
            }
        }
    });
}

pub(super) fn event(win: &Window, event: &WindowEvent) {
    if matches!(
        event,
        WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Moved(_)
    ) && !win.state::<Bar>().dragging.load(Ordering::Acquire)
        && !win.state::<Bar>().pending.load(Ordering::Acquire)
    {
        sync(win.app_handle());
    }
}

// Use the physical cursor, not JS screenX (ambiguous across mixed-DPI
// monitors). The drag handle offset arrives in logical units. Commit once,
// after the pointer is released, without writing every intermediate frame.
#[tauri::command]
pub(super) fn move_bar(window: WebviewWindow, x: f64, y: f64, finish: bool) -> Result<(), String> {
    if window.label() != LABEL || !x.is_finite() || !y.is_finite() {
        return Err("Invalid meter drag".into());
    }
    let app = window.app_handle();
    let bar = app.state::<Bar>();
    bar.dragging.store(true, Ordering::Release);
    let result = (|| -> tauri::Result<()> {
        let Some((width, height, _)) = dimensions(app) else {
            return Ok(());
        };
        let cursor = app.cursor_position()?;
        let Some(monitor) = app.monitor_from_point(cursor.x, cursor.y)? else {
            return Ok(());
        };
        let scale = monitor.scale_factor();
        let size = pixels(&monitor, width, height);
        let origin = monitor.position();
        let (dx, dy) = travel(&monitor, size);
        let left = (cursor.x - x.clamp(0., 26.) * scale).round() as i32;
        let top = (cursor.y - y.clamp(0., 42.) * scale).round() as i32;
        let point = PhysicalPosition::new(
            left.clamp(origin.x, origin.x + dx as i32),
            top.clamp(origin.y, origin.y + dy as i32),
        );
        place(&window, point, size)?;
        if finish {
            let rt = app.state::<Runtime>();
            let mut m = rt.guard();
            m.settings.dock_position = Some(DockPosition {
                monitor: monitor.name().cloned().unwrap_or_default(),
                x: encode(point.x - origin.x, dx),
                y: encode(point.y - origin.y, dy),
            });
            m.persist(true);
            drop(m);
            app.emit("changed", ())?;
        }
        Ok(())
    })();
    if finish || result.is_err() {
        bar.dragging.store(false, Ordering::Release);
        sync(app);
    }
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_preserves_physical_points_and_edges_on_mixed_displays() {
        for (origin, pixels) in [(-3840, 3420), (0, 1830), (1920, 2152), (-900, 0)] {
            for offset in 0..=pixels {
                assert_eq!(
                    decode(origin, pixels, encode(offset as i32, pixels)),
                    origin + offset as i32
                );
            }
        }
        assert_eq!(decode(-2560, 2200, 10000), -360);
        assert_eq!(encode(-19, 1800), 0);
        assert_eq!(encode(1980, 1800), 10000);
        assert_eq!(decode(0, 1200, encode(800, 1600)), 600);
    }
}
