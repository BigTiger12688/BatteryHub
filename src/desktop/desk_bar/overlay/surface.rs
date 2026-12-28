//! A top-level, no-focus layered window. Its input-transparent style is removed
//! only for an explicit, time-limited placement operation from Game mode.
use super::{Bounds, layout::Frame};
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
            let raise = rect != self.rect || first || foreground != self.foreground;
            if raise
                && SetWindowPos(
                    self.handle,
                    HWND_TOPMOST,
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                ) == 0
            {
                return false;
            }
            if raise {
                super::super::LAST_RAISED.set(self.handle);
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
