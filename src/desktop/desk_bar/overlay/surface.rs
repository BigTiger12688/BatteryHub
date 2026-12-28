//! A top-level, no-focus layered window. Its input-transparent style is removed
//! only for an explicit, time-limited placement operation from Game mode.
use super::{Bounds, layout::Frame};
use crate::desktop::game;
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

const CLASS: *const u16 = w!("BatteryHub.GameOverlay");

pub(super) fn app_in_foreground() -> bool {
    let mut owner = 0;
    // SAFETY: query the foreground HWND only. No window is activated, and
    // the local process ID is the only identity we compare against.
    unsafe {
        let foreground = GetForegroundWindow();
        !foreground.is_null()
            && GetWindowThreadProcessId(foreground, &mut owner) != 0
            && owner == std::process::id()
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if super::super::defer_metrics(message) {
        return 0;
    }
    match message {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_NCHITTEST => {
            // SAFETY: Windows is dispatching a message for this live window.
            if unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT != 0
                || !app_in_foreground()
            {
                HTTRANSPARENT as LRESULT
            } else {
                HTCLIENT as LRESULT
            }
        }
        WM_CONTEXTMENU | WM_CLOSE => 0,
        // SAFETY: pass through the original Win32 message.
        _ => unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
}

// A game can move above an existing topmost HUD without changing its
// foreground HWND. Check only overlapping fullscreen windows on the normal
// paint cadence. Never race unrelated overlays or activate our own window.
fn covered_by_game(handle: HWND, foreground: HWND, rect: Bounds) -> bool {
    // SAFETY: read-only window queries. A disappearing HWND ends the check.
    unsafe {
        if foreground.is_null()
            || GetWindowLongW(foreground, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
        {
            return false;
        }
        let Some((client, _)) = game::fullscreen_geometry(foreground) else {
            return false;
        };
        rect.overlaps(client.into()) && above(handle, foreground)
    }
}

fn above(handle: HWND, candidate: HWND) -> bool {
    let mut cursor = handle;
    for _ in 0..64 {
        // SAFETY: read-only and bounded even during concurrent Z-order changes.
        cursor = unsafe { GetWindow(cursor, GW_HWNDPREV) };
        if cursor.is_null() {
            break;
        }
        if cursor == candidate {
            return true;
        }
    }
    false
}

pub(super) struct Surface {
    pub handle: HWND,
    pub rect: Bounds,
    pub interactive: bool,
    painted: Option<Frame>,
    opacity: u8,
    foreground: HWND,
}

impl Surface {
    pub fn create(interactive: bool) -> Option<Self> {
        // SAFETY: class name and window procedure live for the entire process;
        // only the owning desktop thread creates, updates and drops the HWND.
        let handle = unsafe {
            let module = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
                lpszClassName: CLASS,
                ..Default::default()
            });
            let style = WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_LAYERED
                | if interactive { 0 } else { WS_EX_TRANSPARENT };
            CreateWindowExW(
                style,
                CLASS,
                w!("BatteryHub · Game overlay"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                module,
                null(),
            )
        };
        (!handle.is_null()).then(|| Self {
            handle,
            interactive,
            rect: Bounds::default(),
            painted: None,
            opacity: 0,
            foreground: null_mut(),
        })
    }

    pub fn update(&mut self, frame: Frame, rect: Bounds, opacity: u8) -> bool {
        let dirty = self.painted.as_ref() != Some(&frame) || opacity != self.opacity;
        // SAFETY: self owns the live HWND and never activates the overlay.
        unsafe {
            let foreground = GetForegroundWindow();
            let first = self.painted.is_none();
            let raise = rect != self.rect
                || first
                || foreground != self.foreground
                // The OS can drop topmost status while leaving both windows,
                // focus and the last rendered pixels unchanged.
                || GetWindowLongW(self.handle, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
                || covered_by_game(self.handle, foreground, rect);
            if raise && !self.raise(rect) {
                return false;
            }
            self.foreground = foreground;
            if dirty {
                let alpha = (u32::from(opacity.min(100)) * 255 / 100) as u8;
                if !super::super::window::paint(self.handle, rect, &frame.draw(), alpha) {
                    return false;
                }
                self.painted = Some(frame);
                self.opacity = opacity;
            }
            if first {
                ShowWindow(self.handle, SW_SHOWNOACTIVATE);
            }
        }
        self.rect = rect;
        true
    }

    fn raise(&self, rect: Bounds) -> bool {
        // SAFETY: position only our own window and never request focus.
        let ok = unsafe {
            SetWindowPos(
                self.handle,
                HWND_TOPMOST,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            ) != 0
        };
        if ok {
            super::super::LAST_RAISED.set(self.handle);
        }
        ok
    }

    pub fn move_to(&mut self, rect: Bounds) -> bool {
        if self.rect == rect {
            return true;
        }
        // SAFETY: keep the existing DIB for movement without scale changes.
        let ok = unsafe {
            SetWindowPos(
                self.handle,
                null_mut(),
                rect.x,
                rect.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            ) != 0
        };
        if ok {
            self.rect = rect;
        }
        ok
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: this window is private to the desktop's window thread.
        unsafe {
            DestroyWindow(self.handle);
        }
    }
}

#[cfg(test)]
pub(super) fn verify_reorder(hud: &mut Surface) {
    let other = Surface::create(false).unwrap();
    assert!(other.raise(hud.rect));
    // SAFETY: both HWNDs are test-owned on the private desktop.
    unsafe {
        ShowWindow(other.handle, SW_SHOWNOACTIVATE);
    }
    assert!(above(hud.handle, other.handle));
    assert!(hud.raise(hud.rect));
    assert!(!above(hud.handle, other.handle));
    assert!(above(other.handle, hud.handle));

    // Force a real demotion with unchanged pixels, geometry and focus.
    let frame = hud.painted.clone().unwrap();
    let (rect, opacity) = (hud.rect, hud.opacity);
    // SAFETY: reposition only this private test surface.
    unsafe {
        assert_ne!(
            SetWindowPos(
                hud.handle,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER
            ),
            0
        );
        assert_eq!(
            GetWindowLongW(hud.handle, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,
            0
        );
        assert!(hud.update(frame.clone(), rect, opacity));
        assert_ne!(
            GetWindowLongW(hud.handle, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST,
            0
        );
    }
    // A healthy HUD must not continuously displace unrelated topmost tools.
    assert!(other.raise(rect));
    assert!(hud.update(frame, rect, opacity));
    assert!(above(hud.handle, other.handle));
}
