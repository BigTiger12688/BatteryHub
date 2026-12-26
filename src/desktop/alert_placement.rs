//! Position the battery card without changing the foreground application.
use tauri::{Manager, WebviewWindow};
use windows_sys::Win32::{
    Foundation::{POINT, RECT, S_OK},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
        MonitorFromPoint, MonitorFromRect, MonitorFromWindow,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Shell::{
            QUERY_USER_NOTIFICATION_STATE, QUNS_ACCEPTS_NOTIFICATIONS, SHQueryUserNotificationState,
        },
        WindowsAndMessaging::{
            GetWindowRect, HWND_TOPMOST, IsIconic, IsWindowVisible, SW_HIDE, SWP_NOACTIVATE,
            SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, ShowWindow,
        },
    },
};

fn accepts(result: i32, state: QUERY_USER_NOTIFICATION_STATE) -> bool {
    result == S_OK && state == QUNS_ACCEPTS_NOTIFICATIONS
}

pub(super) fn allowed() -> bool {
    let mut state = 0;
    // SAFETY: the shell writes one notification state into this local variable.
    let result = unsafe { SHQueryUserNotificationState(&mut state) };
    accepts(result, state)
}

fn placement(work: RECT, dpi: u32, width: u32, height: u32, hover: Option<RECT>) -> Option<RECT> {
    if dpi == 0 || width == 0 || height == 0 {
        return None;
    }
    let px = |n: u32| i32::try_from((u64::from(n) * u64::from(dpi) + 48) / 96).ok();
    let (w, h) = (px(width)?, px(height)?);
    // The webview already includes 12 logical pixels of transparent padding.
    let gap = px(16 - 12)?;
    let right = work.right.checked_sub(gap)?;
    let bottom = work.bottom.checked_sub(gap)?;
    let fit = |right: i32, bottom: i32| {
        let left = right.checked_sub(w)?;
        let top = bottom.checked_sub(h)?;
        (left >= work.left.checked_add(gap)? && top >= work.top.checked_add(gap)?).then_some(RECT {
            left,
            top,
            right,
            bottom,
        })
    };
    let corner = fit(right, bottom)?;
    let Some(panel) = hover else {
        return Some(corner);
    };
    if panel.right <= corner.left
        || panel.bottom <= corner.top
        || panel.left >= corner.right
        || panel.top >= corner.bottom
    {
        return Some(corner);
    }
    // Stack above a pinned list, or move left if a tall list fills the screen.
    // If neither fits, let the native notification system handle this alert.
    fit(right, panel.top.saturating_sub(gap))
        .or_else(|| fit(panel.left.saturating_sub(gap), bottom))
}

/// Called on the UI thread. All Win32 coordinates below are physical pixels.
pub(super) fn place(window: &WebviewWindow, width: u32, height: u32, show: bool) -> bool {
    let Ok(hwnd) = window.hwnd() else {
        return false;
    };
    let hover = window.get_webview_window("hover");
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut dpi_y) = (0, 0);
    // SAFETY: the windows are borrowed from the running application. All output
    // buffers are stack locals and Windows validates the monitor and window handles.
    unsafe {
        let mut panel = None;
        if let Some(hover) = hover {
            let Ok(other) = hover.hwnd() else {
                return false;
            };
            if IsWindowVisible(other.0) != 0 && IsIconic(other.0) == 0 {
                let mut bounds = RECT::default();
                if GetWindowRect(other.0, &mut bounds) == 0 {
                    return false;
                }
                panel = Some(bounds);
            }
        }
        let monitor = match panel {
            Some(ref bounds) => MonitorFromRect(bounds, MONITOR_DEFAULTTONEAREST),
            None => MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
        };
        if monitor.is_null()
            || GetMonitorInfoW(monitor, &mut info) == 0
            || GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) != S_OK
        {
            return false;
        }
        let Some(r) = placement(info.rcWork, dpi, width, height, panel) else {
            return false;
        };
        // The user may have entered a presentation since the webview started loading.
        if !allowed() {
            return false;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        // Let WM_DPICHANGED run before applying the final physical dimensions.
        if MonitorFromWindow(hwnd.0, MONITOR_DEFAULTTONEAREST) != monitor
            && SetWindowPos(
                hwnd.0,
                std::ptr::null_mut(),
                r.left,
                r.top,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            ) == 0
        {
            return false;
        }
        // Repositioning must never redisplay a notice dismissed during a
        // display switch, or bring it above another topmost window again.
        let flags = if show { SWP_SHOWWINDOW } else { SWP_NOZORDER };
        SetWindowPos(
            hwnd.0,
            HWND_TOPMOST,
            r.left,
            r.top,
            w,
            h,
            SWP_NOACTIVATE | flags,
        ) != 0
    }
}

/// Win32 made the window visible directly. Hide it the same way before reuse,
/// otherwise the framework may still consider this transparent window hidden.
pub(super) fn hide(window: &WebviewWindow) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let w = window.clone();
    window
        .run_on_main_thread(move || {
            let hidden = w.hwnd().is_ok_and(|h| {
                // SAFETY: same live notification HWND and UI thread as place().
                unsafe {
                    ShowWindow(h.0, SW_HIDE);
                    IsWindowVisible(h.0) == 0
                }
            });
            let _ = tx.send(hidden);
        })
        .is_ok()
        && rx.recv_timeout(std::time::Duration::from_secs(2)) == Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Shell::{
        QUNS_APP, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_QUIET_TIME,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    };

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn shell_must_explicitly_allow_notifications() {
        assert!(accepts(S_OK, QUNS_ACCEPTS_NOTIFICATIONS));
        assert!(!accepts(-1, QUNS_ACCEPTS_NOTIFICATIONS));
        for state in [
            0,
            QUNS_APP,
            QUNS_BUSY,
            QUNS_NOT_PRESENT,
            QUNS_PRESENTATION_MODE,
            QUNS_QUIET_TIME,
            QUNS_RUNNING_D3D_FULL_SCREEN,
            99,
        ] {
            assert!(!accepts(S_OK, state));
        }
    }

    #[test]
    fn margin_includes_shadow_on_scaled_secondary_display() {
        let work = rect(-1920, -1080, 0, -60);
        let r = placement(work, 144, 360, 128, None).unwrap();
        assert_eq!((r.left, r.top, r.right, r.bottom), (-546, -258, -6, -66));
        assert_eq!(work.bottom - r.bottom + 18, 24);
    }

    #[test]
    fn visible_panel_only_moves_an_overlapping_alert() {
        let work = rect(48, 0, 1280, 720);
        let position = |panel| {
            let r = placement(work, 96, 360, 128, Some(panel)).unwrap();
            (r.right, r.bottom)
        };
        assert_eq!(position(rect(56, 20, 400, 558)), (1276, 716));
        assert_eq!(position(rect(928, 300, 1272, 712)), (1276, 296));
        assert_eq!(position(rect(928, 100, 1272, 712)), (924, 716));
    }

    #[test]
    fn no_room_or_invalid_dimensions_fall_back_to_windows() {
        let work = rect(0, 0, 500, 400);
        assert!(placement(work, 96, 360, 128, Some(rect(112, 80, 456, 392))).is_none());
        assert!(placement(work, 192, 360, 128, None).is_none());
        assert!(placement(work, 96, 0, 128, None).is_none());
        assert!(placement(work, 0, 360, 128, None).is_none());
        assert!(placement(work, 144, u32::MAX, 128, None).is_none());
    }
}
