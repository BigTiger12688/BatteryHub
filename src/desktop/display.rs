//! Initial placement and recovery only. Windows owns the interactive move,
//! resize, snap and per-monitor DPI loops, including pauses during a drag.
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

type Rect = (i32, i32, u32, u32);

fn title_reachable((x, y, w, _): Rect, (left, top, width, height): Rect, scale: f64) -> bool {
    let px = |v: f64| (v * scale).round() as i32;
    // Leave enough of the draggable strip to grab. The three caption
    // buttons at the right edge are not part of that strip.
    let right = x.saturating_add(w as i32).saturating_sub(px(132.));
    let bottom = y.saturating_add(px(36.));
    let visible_x = right
        .min(left.saturating_add(width as i32))
        .saturating_sub(x.max(left));
    let visible_y = bottom
        .min(top.saturating_add(height as i32))
        .saturating_sub(y.max(top));
    visible_x >= px(48.) && visible_y >= px(12.)
}

// A window restored after a monitor was unplugged may be entirely off-screen.
// A user-selected position spanning two work areas is otherwise intentional.
pub(super) fn recover(window: &WebviewWindow) -> tauri::Result<()> {
    if window.is_minimized()? || window.is_maximized()? {
        return Ok(());
    }
    let pos = window.outer_position()?;
    let size = window.outer_size()?;
    let scale = window.scale_factor()?;
    let rect = (pos.x, pos.y, size.width, size.height);
    if window.available_monitors()?.iter().any(|screen| {
        let a = screen.work_area();
        title_reachable(
            rect,
            (a.position.x, a.position.y, a.size.width, a.size.height),
            scale,
        )
    }) {
        return Ok(());
    }
    fit(window)
}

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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn straddling_visible_windows_survive_reopen_but_lost_title_bars_are_recovered() {
        let primary = (0, 0, 1920, 1040);
        let secondary = (-1920, -100, 1920, 1040);
        for scale in [1., 1.25, 1.5, 2.] {
            let span = (-315, 270, 1120, 758);
            assert!(title_reachable(span, primary, scale));
            assert!(title_reachable(span, secondary, scale));
            assert!(title_reachable((1800, 800, 1120, 758), primary, scale));
            assert!(!title_reachable((-1090, 64, 1120, 758), primary, scale));
            assert!(!title_reachable((-1590, 0, 1120, 758), primary, scale));
            assert!(!title_reachable((240, -90, 1120, 758), primary, scale));
            assert!(!title_reachable((240, 1039, 1120, 758), primary, scale));
        }
    }
    #[test]
    fn small_work_areas_and_negative_origins_keep_controls_visible() {
        assert_eq!(fit_axis(-1920, 1920, -2000, 2240, 0), (-1920, 1920));
        assert_eq!(fit_axis(48, 1032, 781, 758, 34), (288, 758));
        assert_eq!(fit_axis(0, 1440, 150, 1120, 0), (150, 1120));
    }
}
