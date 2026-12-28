//! A tiny layered child per device. Only a desktop badge or a drag preview is
//! a top-level window. Recreate our own HWND when switching parents, avoiding
//! cross-process SetParent and changes to the shell's DPI context.
use super::{Badge, Bounds, foreground, game};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

const CLASS: *const u16 = w!("BatteryHub.DeviceMeter");

fn pass_through(parent: isize, badge: Bounds, fullscreen: Option<Bounds>) -> bool {
    parent == 0 && fullscreen.is_some_and(|area| area.overlaps(badge))
}

#[test]
fn only_floating_badges_overlapping_the_game_pass_input_through() {
    let left = Bounds {
        x: -1920,
        y: -400,
        w: 1920,
        h: 1080,
    };
    let mut badge = Bounds {
        x: -26,
        y: 0,
        w: 26,
        h: 24,
    };
    assert!(pass_through(0, badge, Some(left)));
    assert!(!pass_through(12, badge, Some(left)));
    assert!(!pass_through(0, badge, None));
    badge.x = 0;
    assert!(!pass_through(0, badge, Some(left)));
    badge.x = -1;
    assert!(pass_through(0, badge, Some(left)));
}

// A borderless game can occupy the screen without changing foreground HWND.
// Reject a hit on a floating badge even before the next layout pass.
fn protected_hit(hwnd: HWND) -> bool {
    // SAFETY: Windows supplies this live badge HWND during hit testing.
    unsafe {
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 {
            return true;
        }
        if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD != 0 {
            return false;
        }
        let mut rect = windows_sys::Win32::Foundation::RECT::default();
        if GetWindowRect(hwnd, &mut rect) != 0
            && pass_through(0, rect.into(), game::fullscreen_bounds().map(Into::into))
        {
            foreground::request();
            return true;
        }
        false
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if super::defer_metrics(msg) {
        return 0;
    }
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_NCHITTEST if protected_hit(hwnd) => HTTRANSPARENT as LRESULT,
        WM_NCHITTEST => HTCLIENT as LRESULT,
        WM_CONTEXTMENU | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_LBUTTONDOWN | WM_LBUTTONUP => 0,
        // SAFETY: forward the original arguments from Windows.
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

pub(super) fn register() {
    // SAFETY: the window procedure and UTF-16 class name have process lifetime.
    unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            lpszClassName: CLASS,
            ..Default::default()
        });
    }
}

pub(super) struct Window {
    pub hwnd: HWND,
    pub parent: isize,
    pub rect: Bounds,
    paint: Option<(Badge, bool, bool)>,
}

impl Drop for Window {
    fn drop(&mut self) {
        if self.ours() {
            // SAFETY: only the owner thread holds and drops a Window.
            unsafe {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

impl Window {
    fn ours(&self) -> bool {
        // Explorer can destroy the child when recreating its taskbar.
        // SAFETY: handle lookup accepts a stale HWND.
        unsafe {
            !self.hwnd.is_null()
                && GetWindowThreadProcessId(self.hwnd, null_mut())
                    == windows_sys::Win32::System::Threading::GetCurrentThreadId()
        }
    }

    pub fn valid(&self) -> bool {
        // SAFETY: querying a potentially orphaned child on its owner thread.
        self.ours() && unsafe { GetParent(self.hwnd) as isize == self.parent }
    }

    pub fn create(parent: isize, title: &str, preview: bool) -> Self {
        let title: Vec<_> = title.encode_utf16().chain([0]).collect();
        let mut ex = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_NOPARENTNOTIFY | WS_EX_TOOLWINDOW;
        if preview {
            ex |= WS_EX_TRANSPARENT;
        }
        let style = if parent == 0 { WS_POPUP } else { WS_CHILD };
        // SAFETY: create only this process's own class, on its only GUI thread
        // for these windows. The optional taskbar is a parent, never an owner.
        let hwnd = unsafe {
            let old = if parent != 0 {
                SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(parent as HWND))
            } else {
                null_mut()
            };
            let h = CreateWindowExW(
                ex,
                CLASS,
                title.as_ptr(),
                style,
                0,
                0,
                1,
                1,
                parent as HWND,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if !old.is_null() {
                SetThreadDpiAwarenessContext(old);
            }
            h
        };
        Self {
            hwnd,
            parent,
            rect: Bounds::default(),
            paint: None,
        }
    }

    pub fn hide(&self) {
        if self.valid() {
            // SAFETY: this is our live window.
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    pub fn accepts_input(&self) -> bool {
        self.valid() && !protected_hit(self.hwnd)
    }

    pub fn sync_input(&self, rect: Bounds, fullscreen: Option<Bounds>) -> bool {
        if self.parent != 0 {
            return true;
        }
        if !self.valid() {
            return false;
        }
        // SAFETY: update only our own layered popup, never Explorer's window.
        // WS_EX_TRANSPARENT on the layer passes mouse input across processes.
        unsafe {
            let style = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let next = if pass_through(self.parent, rect, fullscreen) {
                style | WS_EX_TRANSPARENT
            } else {
                style & !WS_EX_TRANSPARENT
            };
            style == next || SetWindowLongW(self.hwnd, GWL_EXSTYLE, next as i32) != 0
        }
    }

    pub fn show(&mut self, rect: Bounds, badge: &Badge, light: bool, hover: bool) -> bool {
        if !self.valid() {
            return false;
        }
        let resized = rect.w != self.rect.w || rect.h != self.rect.h;
        let dirty = resized
            || self
                .paint
                .as_ref()
                .is_none_or(|(b, l, h)| b != badge || *l != light || *h != hover);
        // SAFETY: coordinates are physical on the owning per-monitor-aware thread.
        unsafe {
            let mut point = POINT {
                x: rect.x,
                y: rect.y,
            };
            let parent = self.parent as HWND;
            if self.parent != 0 && ScreenToClient(parent, &mut point) == 0 {
                return false;
            }
            let z = if self.parent == 0 {
                HWND_TOPMOST
            } else {
                HWND_TOP
            };
            let hidden = IsWindowVisible(self.hwnd) == 0;
            // Preserve the paint surface and stacking order for position-only
            // moves. A new or previously hidden badge still needs its z-order.
            let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            if !hidden && !resized {
                flags |= SWP_NOSIZE | SWP_NOZORDER;
            }
            if (self.rect != rect || hidden)
                && SetWindowPos(self.hwnd, z, point.x, point.y, rect.w, rect.h, flags) == 0
            {
                return false;
            }
            if self.parent == 0 && (hidden || resized) {
                super::LAST_RAISED.set(self.hwnd);
            }
            if dirty {
                let pixels = badge.render(rect.w, rect.h, light, hover, self.parent == 0);
                if !paint(self.hwnd, rect, &pixels, 255) {
                    return false;
                }
                self.paint = Some((badge.clone(), light, hover));
            }
            if hidden {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        self.rect = rect;
        true
    }
}

pub(super) fn paint(hwnd: HWND, bounds: Bounds, pixels: &[u8], opacity: u8) -> bool {
    let (w, h) = (bounds.w, bounds.h);
    if w <= 0 || h <= 0 || pixels.len() != w as usize * h as usize * 4 {
        return false;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: opacity,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: a top-down 32-bit DIB has exactly width*height*4 bytes. Windows
    // copies the surface before return. Deselect the bitmap before deleting it.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return false;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return false;
        }
        let old = SelectObject(dc, bitmap);
        let ok = if !bits.is_null() && !old.is_null() {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast(), pixels.len());
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                null(),
                &SIZE { cx: w, cy: h },
                dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        } else {
            false
        };
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ok
    }
}
