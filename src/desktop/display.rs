//! Keep ordinary windows inside the selected work area. Sizes returned by
//! Win32/Tao are already physical pixels. Only scale the logical minimum.
use tauri::{Manager, PhysicalPosition, PhysicalSize, WebviewWindow, Window};

fn fit_axis(origin: i32, available: u32, start: i32, length: u32, frame: u32) -> (i32, u32) {
    let inner = length.min(available.saturating_sub(frame)).max(1);
    let travel = available.saturating_sub(inner).saturating_sub(frame);
    (
        start.clamp(origin, origin.saturating_add(travel as i32)),
        inner,
    )
}

pub(super) fn fit(window: &WebviewWindow) -> tauri::Result<()> {
    if window.is_minimized()? || window.is_maximized()? {
        return Ok(());
    }
    let Some(screen) = window.current_monitor()?.or(window.primary_monitor()?) else {
        return Ok(());
    };
    let area = screen.work_area();
    if window.label() == "main" {
        let px = |n: f64| (n * screen.scale_factor()).round() as u32;
        window.set_min_size(Some(PhysicalSize::new(
            px(620.).min(area.size.width),
            px(430.).min(area.size.height),
        )))?;
    }
    let pos = window.outer_position()?;
    let outer = window.outer_size()?;
    let inner = window.inner_size()?;
    let (x, w) = fit_axis(
        area.position.x,
        area.size.width,
        pos.x,
        inner.width,
        outer.width.saturating_sub(inner.width),
    );
    let (y, h) = fit_axis(
        area.position.y,
        area.size.height,
        pos.y,
        inner.height,
        outer.height.saturating_sub(inner.height),
    );
    if (w, h) != (inner.width, inner.height) {
        window.set_size(PhysicalSize::new(w, h))?;
    }
    if (x, y) != (pos.x, pos.y) {
        window.set_position(PhysicalPosition::new(x, y))?;
    }
    Ok(())
}

pub(super) fn refit(win: &Window) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static MAIN: AtomicU64 = AtomicU64::new(0);
    static SPONSOR: AtomicU64 = AtomicU64::new(0);
    static SETUP: AtomicU64 = AtomicU64::new(0);
    let counter = match win.label() {
        "main" => &MAIN,
        "sponsor" => &SPONSOR,
        "setup" => &SETUP,
        _ => return,
    };
    let seq = counter.fetch_add(1, Ordering::Relaxed) + 1;
    if seq != 1 {
        return;
    }
    // One task per burst. Moving between equally scaled displays with
    // different resolutions need not send a WM_DPICHANGED message.
    let handle = win.app_handle().clone();
    let label = win.label().to_owned();
    tauri::async_runtime::spawn(async move {
        let mut seen = seq;
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(240)).await;
            match counter.compare_exchange(seen, 0, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(new) => seen = new,
            }
        }
        if let Some(w) = handle.get_webview_window(&label) {
            let _ = fit(&w);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_work_areas_and_negative_origins_keep_controls_visible() {
        assert_eq!(fit_axis(-1920, 1920, -2000, 2240, 0), (-1920, 1920));
        assert_eq!(fit_axis(48, 1032, 781, 758, 34), (288, 758));
        assert_eq!(fit_axis(0, 1440, 150, 1120, 0), (150, 1120));
    }
}
