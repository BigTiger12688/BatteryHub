//! Initial placement and recovery only. Windows owns the interactive move,
//! resize, snap and per-monitor DPI loops, including pauses during a drag.
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

type Rect = (i32, i32, u32, u32);

fn work(screen: &tauri::Monitor) -> Rect {
    let area = screen.work_area();
    (
        area.position.x,
        area.position.y,
        area.size.width,
        area.size.height,
    )
}

pub(super) struct Placement {
    rect: Rect,
    scale: f64,
    area: Option<Rect>,
    contained: bool,
}

impl Placement {
    pub(super) fn remember(window: &WebviewWindow) -> tauri::Result<Self> {
        let p = window.outer_position()?;
        let s = window.inner_size()?;
        let rect = (p.x, p.y, s.width, s.height);
        let scale = window.scale_factor()?;
        Ok(Self {
            rect,
            scale,
            area: window.current_monitor()?.as_ref().map(work),
            contained: reachable(
                rect,
                window.available_monitors()?.iter().map(work),
                scale,
                true,
            ),
        })
    }

    fn on(&self, area: Rect, scale: f64) -> Rect {
        // A normal reopen should not move a deliberately straddling window.
        if self.area == Some(area) && self.scale == scale {
            return self.rect;
        }
        let (x, y, w, h) = self.rect;
        let scaled = |n| (f64::from(n) * scale / self.scale).round() as u32;
        let (x, w) = fit_axis(area.0, area.2, x, scaled(w), 0);
        let (y, h) = fit_axis(area.1, area.3, y, scaled(h), 0);
        (x, y, w, h)
    }

    pub(super) fn restore(mut self, window: &WebviewWindow) -> tauri::Result<()> {
        // A freshly built webview still has the default size. Its largest
        // overlap can be on a different display than the saved window's.
        let screens = window.available_monitors()?;
        let screen = match screens.iter().find(|s| Some(work(s)) == self.area) {
            Some(s) => s.clone(),
            None => {
                let (x, y, w, h) = self.rect;
                let target = window.monitor_from_point(
                    f64::from(x) + f64::from(w) / 2.,
                    f64::from(y) + f64::from(h) / 2.,
                )?;
                let Some(s) = target.or(window.primary_monitor()?) else {
                    return Ok(());
                };
                s
            }
        };
        // The webview can be absent for hours. Its main monitor may still be
        // there even though the other half of a spanning window is now lost.
        if self.contained && !reachable(self.rect, screens.iter().map(work), self.scale, true) {
            self.area = None;
        }
        let (x, y, w, h) = self.on(work(&screen), screen.scale_factor());
        // Move first so Windows handles any change of DPI before we set size.
        window.set_position(PhysicalPosition::new(x, y))?;
        window.set_size(PhysicalSize::new(w, h))
    }
}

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
    recover_in(window, false)
}

pub(super) fn display_changed(window: &WebviewWindow) -> tauri::Result<()> {
    recover_in(window, true)
}

fn recover_in(window: &WebviewWindow, changed: bool) -> tauri::Result<()> {
    if window.is_minimized()? || window.is_maximized()? {
        return Ok(());
    }
    let pos = window.outer_position()?;
    let size = window.outer_size()?;
    let scale = window.scale_factor()?;
    let rect = (pos.x, pos.y, size.width, size.height);
    let screens = window.available_monitors()?;
    if reachable(rect, screens.iter().map(work), scale, changed) {
        return Ok(());
    }
    fit(window)
}

fn reachable(rect: Rect, areas: impl Iterator<Item = Rect>, scale: f64, changed: bool) -> bool {
    let (x, y, w, h) = rect;
    let mut title = false;
    let (mut min_x, mut min_y) = (i32::MAX, i32::MAX);
    let (mut max_x, mut max_y) = (i32::MIN, i32::MIN);
    for area @ (left, top, width, height) in areas {
        let right = left.saturating_add(width as i32);
        let bottom = top.saturating_add(height as i32);
        if x < right
            && x.saturating_add(w as i32) > left
            && y < bottom
            && y.saturating_add(h as i32) > top
        {
            min_x = min_x.min(left);
            min_y = min_y.min(top);
            max_x = max_x.max(right);
            max_y = max_y.max(bottom);
            title |= title_reachable(rect, area, scale);
        }
    }
    // A second display alongside the first can accommodate extra width,
    // but cannot rescue controls below the bottom of both work areas.
    title
        && max_x.abs_diff(min_x) >= w
        && max_y.abs_diff(min_y) >= h
        && (!changed
            || (x >= min_x
                && y >= min_y
                && x.saturating_add(w as i32) <= max_x
                && y.saturating_add(h as i32) <= max_y))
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
    fn idle_restore_converts_physical_size_once_and_fits_the_new_work_area() {
        let old = (0, 0, 3840, 2080);
        let saved = Placement {
            rect: (0, 0, 2240, 1516),
            scale: 2.,
            area: Some(old),
            contained: true,
        };
        assert_eq!(saved.on(old, 2.), saved.rect);
        assert_eq!(saved.on((0, 0, 1920, 1040), 1.), (0, 0, 1120, 758));
        assert_eq!(
            saved.on((-1600, -80, 1600, 900), 1.5),
            (-1600, -80, 1600, 900)
        );
        let screen = (0, 0, 1920, 1040);
        assert!(!reachable(saved.rect, [screen].into_iter(), 1., false));
        let across = (-700, 24, 2500, 900);
        assert!(reachable(
            across,
            [screen, (-1920, 0, 1920, 1040)].into_iter(),
            1.,
            false
        ));
        assert!(!reachable(across, [screen].into_iter(), 1., false));
    }
    #[test]
    fn monitor_removal_recovers_clipped_controls_but_not_a_valid_span() {
        let primary = (0, 0, 1920, 1040);
        let both = [primary, (1920, 0, 1920, 1040)];
        let span = (1400, 100, 1120, 758);
        assert!(reachable(span, both.into_iter(), 1., true));
        assert!(reachable(span, [primary].into_iter(), 1., false));
        assert!(!reachable(span, [primary].into_iter(), 1., true));
        assert!(!reachable(
            (1400, 0, 1120, 1500),
            both.into_iter(),
            1.,
            false
        ));
    }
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
