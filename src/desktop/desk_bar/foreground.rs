//! Wake the owner queue on focus changes, including switches between monitors.
//! No input events, window titles or process identities are retained. The
//! periodic checks remain necessary for in-place changes such as F11.
use super::{
    EVENT_SYSTEM_FOREGROUND, FOREGROUND_CHANGED, GetCurrentThreadId, PostThreadMessageW,
    WINEVENT_OUTOFCONTEXT,
};
use std::cell::Cell;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};

thread_local! {
    static FOREGROUND_WAKE: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn acknowledge_foreground_change() {
    FOREGROUND_WAKE.set(false);
}

// A borderless transition can keep the same foreground HWND. A hit test
// detects this before the next watchdog tick. Let the owner hide the window
// outside the window procedure, coalescing high-rate mouse events.
fn request_foreground_check(post: impl FnOnce() -> bool) {
    if !FOREGROUND_WAKE.get() {
        FOREGROUND_WAKE.set(post());
    }
}

#[derive(Default)]
pub(super) struct Watch {
    requested: Option<bool>,
    hook: Option<HWINEVENTHOOK>,
}

impl Watch {
    pub fn initialized(&self) -> bool {
        self.requested.is_some()
    }

    pub fn set(&mut self, needed: bool) {
        if self.requested == Some(needed) {
            return;
        }
        self.requested = Some(needed);
        if let Some(hook) = self.hook.take() {
            // SAFETY: private to the thread that registered the subscription.
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
        if needed {
            // SAFETY: the callback runs out of process on this message queue.
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    None,
                    Some(changed),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            self.hook = (!hook.0.is_null()).then_some(hook);
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.set(false);
    }
}

unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: windows::Win32::Foundation::HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    request();
}

pub(super) fn request() {
    // SAFETY: post only a wake-up. The consumer samples the latest state,
    // even if several foreground windows have been activated in quick succession.
    request_foreground_check(|| unsafe {
        PostThreadMessageW(GetCurrentThreadId(), FOREGROUND_CHANGED, 0, 0) != 0
    });
}

// Called only by the isolated-desktop test. Check that a real WinEvent is
// delivered to the owner queue without changing the user's foreground window.
#[cfg(test)]
pub(super) fn verify_on_private_desktop(screen: super::Bounds) {
    use super::{Bounds, GetForegroundWindow, MSG, PM_REMOVE, PeekMessageW, window};
    use std::{
        ptr::null_mut,
        time::{Duration, Instant},
    };
    use windows::Win32::{Foundation::HWND, UI::Accessibility::NotifyWinEvent};
    let mut watch = Watch::default();
    window::register();
    let badge = window::Window::create(0, "BatteryHub badge test", false);
    assert!(badge.valid());
    let rect = Bounds {
        w: 20,
        h: 20,
        ..screen
    };
    // SAFETY: this badge and message queue belong to the isolated desktop.
    unsafe {
        let focus = GetForegroundWindow();
        assert!(badge.sync_input(rect, Some(screen)));
        assert!(!badge.accepts_input());
        assert!(badge.sync_input(rect, None));
        assert!(badge.accepts_input());
        watch.set(true);
        assert!(watch.hook.is_some());
        NotifyWinEvent(EVENT_SYSTEM_FOREGROUND, HWND(badge.hwnd), 0, 0);
        let start = Instant::now();
        let mut msg = MSG::default();
        while PeekMessageW(
            &mut msg,
            null_mut(),
            FOREGROUND_CHANGED,
            FOREGROUND_CHANGED,
            PM_REMOVE,
        ) == 0
        {
            assert!(
                start.elapsed() < Duration::from_secs(2),
                "no foreground wake-up"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((msg.wParam, msg.lParam), (0, 0));
        acknowledge_foreground_change();
        watch.set(false);
        assert!(watch.hook.is_none());
        assert_eq!(focus, GetForegroundWindow());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_mouse_traffic_coalesces_and_a_failed_post_can_retry() {
        let count = Cell::new(0);
        let post = || {
            count.set(count.get() + 1);
            count.get() > 1
        };
        for _ in 0..1000 {
            request_foreground_check(post);
        }
        assert_eq!(count.get(), 2);
        acknowledge_foreground_change();
        request_foreground_check(post);
        assert_eq!(count.get(), 3);
        acknowledge_foreground_change();
    }
}
