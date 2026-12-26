//! Explorer's XAML overflow can omit tray Enter / Move notifications.
//! Listen for Explorer foreground changes out of process. Only while the
//! flyout is open, hit-test our own registered icons in physical pixels.
use super::{AppHandle, Bounds, PANEL, cursor, preview_at, slots, window_bounds};
use std::{cell::RefCell, ptr::null_mut};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::{
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
    core::w,
};

struct Watch {
    app: AppHandle,
    pid: u32,
    hook: HWINEVENTHOOK,
    timer: usize,
    host: HWND,
}

thread_local! {
    static WATCH: RefCell<Option<Watch>> = const { RefCell::new(None) };
}

impl Watch {
    fn stop_timer(&mut self) {
        if self.timer != 0 {
            // SAFETY: this is a thread timer created on this UI thread.
            unsafe {
                KillTimer(null_mut(), self.timer);
            }
            self.timer = 0;
        }
        self.host = null_mut();
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop_timer();
        // SAFETY: the registration belongs to the same UI thread.
        unsafe {
            let _ = UnhookWinEvent(self.hook);
        }
    }
}

fn flyout(hwnd: HWND) -> bool {
    let mut name = [0u16; 64];
    // SAFETY: GetClassNameW validates the HWND and receives our buffer length.
    let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    matches!(
        String::from_utf16_lossy(&name[..n as usize]).as_str(),
        "TopLevelWindowForOverflowXamlIsland" | "NotifyIconOverflowWindow"
    )
}

pub(super) fn sync(app: &AppHandle, enabled: bool) {
    if !enabled {
        WATCH.set(None);
        return;
    }
    // SAFETY: no input or window contents are accessed. Subscribe only to
    // foreground events for the process currently owning the taskbar.
    unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), std::ptr::null());
        let mut pid = 0;
        GetWindowThreadProcessId(taskbar, &mut pid);
        if pid == 0 || WATCH.with_borrow(|w| w.as_ref().is_some_and(|w| w.pid == pid)) {
            return;
        }
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground),
            pid,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        if !hook.0.is_null() {
            WATCH.set(Some(Watch {
                app: app.clone(),
                pid,
                hook,
                timer: 0,
                host: null_mut(),
            }));
            let current = GetForegroundWindow();
            let mut owner = 0;
            GetWindowThreadProcessId(current, &mut owner);
            if owner == pid {
                enter(current);
            }
        }
    }
}

unsafe extern "system" fn foreground(
    _: HWINEVENTHOOK,
    _: u32,
    hwnd: windows::Win32::Foundation::HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    enter(hwnd.0);
}

fn enter(hwnd: HWND) {
    if !flyout(hwnd) {
        return;
    }
    WATCH.with_borrow_mut(|watch| {
        if let Some(w) = watch {
            w.stop_timer();
            w.host = hwnd;
            // SAFETY: a private thread timer, never installed on Explorer.
            w.timer = unsafe { SetTimer(null_mut(), 0, 95, Some(tick)) };
        }
    });
}

unsafe extern "system" fn tick(_: HWND, _: u32, id: usize, _: u32) {
    let Some((host, app)) = WATCH.with_borrow_mut(|watch| {
        let w = watch.as_mut().filter(|w| w.timer == id)?;
        // SAFETY: the shell owns this window. Never rely on a cached HWND
        // once its flyout has closed or lost its foreground status.
        if unsafe { IsWindowVisible(w.host) == 0 || GetForegroundWindow() != w.host } {
            w.stop_timer();
            return None;
        }
        Some((w.host, w.app.clone()))
    }) else {
        return;
    };
    let panel = PANEL.get();
    let Some(point) = cursor() else { return };
    // SAFETY: compare handles only. Ignore our own panel and other overlays.
    if unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) != host }
        || !panel.enabled
        || panel.pinned
    {
        return;
    }
    for id in slots::icon_ids() {
        if let Some(tray) = app.tray_by_id(&id)
            && let Ok(Some(rect)) = tray.rect()
            && Bounds::tray(rect).contains(point)
        {
            preview_at(&app, Bounds::tray(rect), slots::Source::Tray(&id));
            break;
        }
    }
}

// Keep the panel clear of the other rows of icons in a tall flyout.
pub(super) fn placement_anchor(anchor: Bounds) -> Bounds {
    let Some(host) = WATCH.with_borrow(|w| w.as_ref().filter(|w| w.timer != 0).map(|w| w.host))
    else {
        return anchor;
    };
    match window_bounds(host) {
        Some(bounds) if bounds.contains(anchor.center()) => Bounds {
            top: bounds.top,
            bottom: bounds.bottom,
            ..anchor
        },
        _ => anchor,
    }
}
