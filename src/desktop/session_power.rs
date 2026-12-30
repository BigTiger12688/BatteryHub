//! Listen on the existing controller only. WM_DISPLAYCHANGE is a topology
//! change, not evidence that the user's last display went dark.
use batteryhub::screen::{self, AWAY, LOCK, OFF, START, SUSPEND};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{Power::*, RemoteDesktop::*, SystemServices::GUID_SESSION_DISPLAY_STATUS},
    UI::WindowsAndMessaging::*,
};

pub(super) struct Notifications {
    window: HWND,
    wts: bool,
    display: HPOWERNOTIFY,
}
impl Notifications {
    pub(super) fn register(window: HWND) -> Self {
        // SAFETY: both registrations are owned by this window's message thread.
        let (wts, display) = unsafe {
            (
                WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) != 0,
                RegisterPowerSettingNotification(
                    window,
                    &GUID_SESSION_DISPLAY_STATUS,
                    DEVICE_NOTIFY_WINDOW_HANDLE,
                ),
            )
        };
        if wts {
            refresh();
        }
        screen::set(START, 0);
        Self {
            window,
            wts,
            display,
        }
    }
    #[cfg(test)]
    pub(super) fn complete(&self) -> bool {
        self.wts && self.display != 0
    }
}
impl Drop for Notifications {
    fn drop(&mut self) {
        // SAFETY: release only successfully registered handles, once.
        unsafe {
            if self.wts {
                WTSUnRegisterSessionNotification(self.window);
            }
            if self.display != 0 {
                UnregisterPowerSettingNotification(self.display);
            }
        }
    }
}
fn refresh() {
    let mut buf = std::ptr::null_mut();
    let mut bytes = 0;
    // SAFETY: WTS owns the returned buffer until WTSFreeMemory. Read only a
    // complete v1 payload. Failure leaves the last observed state unchanged.
    unsafe {
        if WTSQuerySessionInformationW(
            std::ptr::null_mut(),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buf,
            &mut bytes,
        ) == 0
            || buf.is_null()
        {
            return;
        }
        if bytes as usize >= size_of::<WTSINFOEXW>() {
            let info = buf.cast::<WTSINFOEXW>().read_unaligned();
            if info.Level == 1 {
                let session = info.Data.WTSInfoExLevel1;
                // A console/remote hand-off can connect to a locked desktop.
                // Publish both flags together, without a spurious resume.
                let away = if session.SessionState == WTSDisconnected {
                    AWAY
                } else {
                    0
                };
                match session.SessionFlags as u32 {
                    WTS_SESSIONSTATE_LOCK => screen::set(AWAY | LOCK, away | LOCK),
                    WTS_SESSIONSTATE_UNLOCK => screen::set(AWAY | LOCK, away),
                    _ => screen::set(AWAY, away),
                }
            }
        }
        WTSFreeMemory(buf.cast());
    }
}
pub(super) unsafe fn handle(msg: u32, kind: u32, data: isize) -> bool {
    match (msg, kind) {
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => screen::set(LOCK, LOCK),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => screen::set(LOCK, 0),
        (WM_WTSSESSION_CHANGE, WTS_REMOTE_DISCONNECT | WTS_CONSOLE_DISCONNECT) => {
            screen::set(AWAY, AWAY)
        }
        (WM_WTSSESSION_CHANGE, WTS_REMOTE_CONNECT | WTS_CONSOLE_CONNECT) => {
            refresh();
            screen::set(AWAY, 0);
        }
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => screen::set(SUSPEND, SUSPEND),
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => {
            refresh();
            screen::set(SUSPEND, 0);
        }
        (WM_POWERBROADCAST, PBT_POWERSETTINGCHANGE) if data != 0 => {
            // SAFETY: synchronous Windows notification. The payload is
            // variable-length and can be unaligned. Never post the pointer.
            let p = data as *const POWERBROADCAST_SETTING;
            let (guid, len) = unsafe {
                (
                    (&raw const (*p).PowerSetting).read_unaligned(),
                    (&raw const (*p).DataLength).read_unaligned(),
                )
            };
            let id = GUID_SESSION_DISPLAY_STATUS;
            if guid.data1 == id.data1
                && guid.data2 == id.data2
                && guid.data3 == id.data3
                && guid.data4 == id.data4
                && len == 4
            {
                let value = unsafe { (&raw const (*p).Data).cast::<u32>().read_unaligned() };
                match value {
                    0 => screen::set(OFF, OFF),
                    1 | 2 => screen::set(OFF, 0),
                    _ => {}
                }
                return true;
            }
        }
        _ => {}
    }
    false
}

// Read only on the host power worker, never on a HID path or game thread.
pub(super) fn read_timeout() {
    use windows_sys::Win32::System::SystemServices::{
        GUID_VIDEO_POWERDOWN_TIMEOUT, GUID_VIDEO_SUBGROUP,
    };
    let mut scheme = std::ptr::null_mut();
    let mut status = SYSTEM_POWER_STATUS::default();
    let mut seconds = 0;
    // SAFETY: all output buffers are live until the calls return. The active
    // scheme is allocated by Windows and released with LocalFree.
    unsafe {
        if GetSystemPowerStatus(&mut status) == 0
            || status.ACLineStatus > 1
            || PowerGetActiveScheme(std::ptr::null_mut(), &mut scheme) != 0
            || scheme.is_null()
        {
            return;
        }
        let read = if status.ACLineStatus == 1 {
            PowerReadACValueIndex
        } else {
            PowerReadDCValueIndex
        };
        let result = read(
            std::ptr::null_mut(),
            scheme,
            &GUID_VIDEO_SUBGROUP,
            &GUID_VIDEO_POWERDOWN_TIMEOUT,
            &mut seconds,
        );
        windows_sys::Win32::Foundation::LocalFree(scheme.cast());
        if result == 0 {
            screen::display_timeout(seconds);
        }
    }
}
