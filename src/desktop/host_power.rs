//! Power notifications and manual refresh only wake the system gauge.
//! There is no call to USB enumeration, input registration or the radio scheduler.
use super::{
    AppHandle, Batch, Duration, Feed, Manager, Ordering, Runtime, handle_readings, thread,
};
use std::sync::{
    OnceLock,
    mpsc::{self, RecvTimeoutError, SyncSender},
};
use windows_sys::Win32::{
    Foundation::HWND,
    System::{
        Power::{
            HPOWERNOTIFY, RegisterPowerSettingNotification, UnregisterPowerSettingNotification,
        },
        SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING},
    },
    UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE,
};

#[derive(Default)]
pub(super) struct Wake(OnceLock<SyncSender<()>>);
impl Wake {
    pub(super) fn signal(&self) {
        if let Some(tx) = self.0.get() {
            let _ = tx.try_send(());
        }
    }
}

pub(super) struct Notifications([HPOWERNOTIFY; 2]);
impl Notifications {
    #[cfg(test)]
    pub(super) fn complete(&self) -> bool {
        self.0.iter().all(|handle| *handle != 0)
    }

    pub(super) fn register(window: HWND) -> Self {
        Self(
            [GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING].map(|guid| {
                // SAFETY: window is the controller HWND on this thread. The guards
                // are dropped before the window is destroyed. Only a wake signal
                // is taken from a broadcast; we never dereference message payloads.
                unsafe {
                    RegisterPowerSettingNotification(window, &guid, DEVICE_NOTIFY_WINDOW_HANDLE)
                }
            }),
        )
    }
}
impl Drop for Notifications {
    fn drop(&mut self) {
        for handle in self.0 {
            if handle != 0 {
                // SAFETY: each successful registration is owned exactly once.
                unsafe {
                    UnregisterPowerSettingNotification(handle);
                }
            }
        }
    }
}

pub(super) fn start(app: AppHandle) {
    let (send, receive) = mpsc::sync_channel(1);
    if app.state::<Runtime>().host_power.0.set(send).is_err() {
        return;
    }
    let _ = thread::Builder::new()
        .name("system-power".into())
        .spawn(move || {
            let rt = app.state::<Runtime>();
            let mut known = false;
            while !rt.stopped.load(Ordering::Acquire) {
                super::session_power::read_timeout();
                let wait = match batteryhub::windows_devices::host::read() {
                    Some(rows) => {
                        let present = !rows.is_empty();
                        if present
                            || known
                            || rt.initial_feeds.load(Ordering::Acquire)
                                & super::feed_bit(Feed::SystemPower)
                                != 0
                        {
                            handle_readings(&app, Feed::SystemPower, rows, Batch::Inventory);
                        }
                        known = present;
                        // Normally the two registered Windows events arrive first.
                        // Cover drivers that miss broadcasts without polling HID.
                        if present { 180 } else { 1800 }
                    }
                    None => {
                        if known {
                            let stale = batteryhub::windows_devices::host::deferred();
                            handle_readings(&app, Feed::SystemPower, vec![stale], Batch::Targeted);
                        }
                        30
                    }
                };
                match receive.recv_timeout(Duration::from_secs(wait)) {
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => (),
                    Ok(()) => {
                        // Coalesce the AC, percentage and resume broadcasts for
                        // one physical event without postponing the first reading.
                        thread::sleep(Duration::from_millis(150));
                        let _ = receive.try_recv();
                    }
                }
            }
        });
}
