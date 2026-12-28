//! A single layered window owned by the existing taskbar thread. It has
//! no activation, keyboard hook, timer or independent message pump.
use super::super::{Bounds, WAKE, foreground, game, window};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{
            Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const CLASS: *const u16 = w!("BatteryHub.DesktopIsland");

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if super::super::defer_metrics(message) {
        return 0;
    }
    match message {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_NCHITTEST => {
            // SAFETY: only inspect the live HWND supplied by Windows.
            let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
            if style & WS_EX_TRANSPARENT != 0 {
                return HTTRANSPARENT as LRESULT;
            }
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            if let Some(full) = game::fullscreen_bounds()
                && (unsafe { GetWindowRect(hwnd, &mut rect) } == 0
                    || Bounds::from(rect).overlaps(Bounds::from(full)))
            {
                foreground::request();
                return HTTRANSPARENT as LRESULT;
            }
            HTCLIENT as LRESULT
        }
        WM_SETTINGCHANGE if wp == SPI_SETCLIENTAREAANIMATION as usize => {
            // SAFETY: re-read the motion preference without dismissing an
            // active alert or resetting unrelated windows.
            unsafe {
                PostThreadMessageW(GetCurrentThreadId(), WAKE, 0, 0);
            }
            0
        }
        WM_CONTEXTMENU | WM_CLOSE => 0,
        // SAFETY: forward parameters unchanged to the default procedure.
        _ => unsafe { DefWindowProcW(hwnd, message, wp, lp) },
    }
}

pub(super) struct Surface {
    pub handle: HWND,
    pub rect: Bounds,
    pub through: bool,
    foreground: HWND,
}

impl Surface {
    pub fn new(through: bool) -> Option<Self> {
        // SAFETY: the class name is static and the module and procedure
        // remain loaded for the lifetime of this thread's private HWND.
        let handle = unsafe {
            let module = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                lpszClassName: CLASS,
                ..Default::default()
            });
            let style = WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_LAYERED
                | if through { WS_EX_TRANSPARENT } else { 0 };
            CreateWindowExW(
                style,
                CLASS,
                w!("BatteryHub"),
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
        (!handle.is_null()).then_some(Self {
            handle,
            rect: Bounds::default(),
            through,
            foreground: null_mut(),
        })
    }

    pub fn track_leave(&self) -> bool {
        let mut event = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.handle,
            dwHoverTime: 0,
        };
        // SAFETY: the OS copies the tracking request for our live window.
        unsafe { TrackMouseEvent(&mut event) != 0 }
    }

    pub fn present(&mut self, rect: Bounds, data: Option<&[u8]>, opacity: u8) -> bool {
        let first = self.rect.w == 0;
        // SAFETY: no keyboard focus or input capture. Always place on
        // the selected display before publishing the first bitmap.
        unsafe {
            let foreground = GetForegroundWindow();
            let raise = self.rect != rect || self.foreground != foreground;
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
            if let Some(pixels) = data {
                let alpha = ((u32::from(opacity.min(100)) * 255 + 50) / 100) as u8;
                if !window::paint(self.handle, rect, pixels, alpha) {
                    return false;
                }
            } else if first {
                return false;
            }
            if first {
                ShowWindow(self.handle, SW_SHOWNOACTIVATE);
            }
        }
        self.rect = rect;
        true
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: created on and confined to the desktop window thread.
        if !self.handle.is_null() {
            unsafe {
                DestroyWindow(self.handle);
            }
        }
    }
}
