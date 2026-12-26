//! Screen-aware quiet mode. Never enumerate processes, install input hooks,
//! or change a device's polling/notification preferences.
use super::{Runtime, Settings, battery_alerts, present};
use batteryhub::monitor::Monitor;
use std::{
    collections::BTreeMap,
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use windows_sys::Win32::{
    Foundation::{POINT, RECT, S_OK},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow,
    },
    UI::{
        Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
        WindowsAndMessaging::{
            GetClassNameW, GetClientRect, GetDesktopWindow, GetForegroundWindow, GetShellWindow,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        },
    },
};

#[derive(Default)]
pub(super) struct Session {
    started: Option<Instant>,
    finished: Option<Instant>,
    readings: BTreeMap<String, Charge>,
}

#[derive(serde::Serialize)]
struct Charge {
    start: i32,
    last: i32,
    charged: bool,
}

impl Session {
    fn update(&mut self, m: &Monitor, active: bool, now: Instant) {
        if active && (self.started.is_none() || self.finished.is_some()) {
            self.started = Some(now);
            self.finished = None;
            self.readings.clear();
        }
        if self.started.is_none() || self.finished.is_some() {
            return;
        }
        for d in m.visible().filter(|d| d.live() && d.level.is_empty()) {
            let charge = self.readings.entry(d.key.clone()).or_insert(Charge {
                start: d.percent,
                last: d.percent,
                charged: false,
            });
            charge.last = d.percent;
            charge.charged |= d.charging;
        }
        if !active {
            self.finished = Some(now);
        }
    }

    fn view(&self, now: Instant) -> serde_json::Value {
        let Some(start) = self.started else {
            return serde_json::Value::Null;
        };
        let duration = self
            .finished
            .unwrap_or(now)
            .saturating_duration_since(start);
        serde_json::json!({
            "seconds": duration.as_secs(),
            "active": self.finished.is_none(),
            "readings": self.readings,
        })
    }
}

// Kept only for the current process. This does not start a second poller,
// request foreground process names or turn on persistent battery history.
pub(super) fn record(rt: &Runtime, m: &Monitor, active: bool) {
    rt.game_session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update(m, active, Instant::now());
}

pub(super) fn session(rt: &Runtime) -> serde_json::Value {
    rt.game_session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .view(Instant::now())
}

pub(super) fn hide_overlays(rt: &Runtime, s: &Settings) -> bool {
    rt.game_active.load(Ordering::Acquire) && s.game_hide
}

fn covers_screen(r: RECT, screen: RECT) -> bool {
    r.left <= screen.left
        && r.top <= screen.top
        && r.right >= screen.right
        && r.bottom >= screen.bottom
}

fn fullscreen() -> bool {
    let mut state = 0;
    // SAFETY: read-only Win32 queries, all output buffers live for each call.
    // Use the client area, excluding invisible resize borders and title bars.
    // On auto-hidden taskbars a maximized frame can cover the whole monitor.
    unsafe {
        if SHQueryUserNotificationState(&mut state) == S_OK && state == QUNS_RUNNING_D3D_FULL_SCREEN
        {
            return true;
        }
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        if hwnd.is_null()
            || hwnd == GetDesktopWindow()
            || hwnd == GetShellWindow()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid == std::process::id()
        {
            return false;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if matches!(
            String::from_utf16_lossy(&class[..len as usize]).as_str(),
            "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut rect = RECT::default();
        let mut origin = POINT::default();
        if monitor.is_null()
            || GetMonitorInfoW(monitor, &mut info) == 0
            || GetClientRect(hwnd, &mut rect) == 0
            || ClientToScreen(hwnd, &mut origin) == 0
        {
            return false;
        }
        covers_screen(
            RECT {
                left: origin.x,
                top: origin.y,
                right: origin.x.saturating_add(rect.right),
                bottom: origin.y.saturating_add(rect.bottom),
            },
            info.rcMonitor,
        )
    }
}

fn active(mode: &str, detect: impl FnOnce() -> bool) -> bool {
    mode == "on" || (mode == "auto" && detect())
}

pub(super) fn refresh(app: &AppHandle) -> bool {
    let rt = app.state::<Runtime>();
    let mode = rt.guard().settings.game_mode.clone();
    let enabled = active(&mode, fullscreen);
    {
        let m = rt.guard();
        if mode != m.settings.game_mode || rt.game_active.swap(enabled, Ordering::AcqRel) == enabled
        {
            return false;
        }
        record(&rt, &m, enabled);
    }
    if enabled {
        recheck_alerts(app);
    } else {
        battery_alerts::resume(app);
    }
    true
}

pub(super) fn recheck_alerts(app: &AppHandle) {
    battery_alerts::suspend(app);
}

// Only auto mode needs a watcher. Superseded workers exit without retaining
// their AppHandle or competing with later settings changes.
pub(super) fn watch(app: AppHandle) {
    let rt = app.state::<Runtime>();
    let epoch = rt.game_epoch.fetch_add(1, Ordering::AcqRel) + 1;
    if rt.guard().settings.game_mode != "auto" {
        return;
    }
    thread::spawn(move || {
        let rt = app.state::<Runtime>();
        loop {
            thread::sleep(Duration::from_secs(1));
            if rt.stopped.load(Ordering::Acquire) || rt.game_epoch.load(Ordering::Acquire) != epoch
            {
                break;
            }
            if refresh(&app) {
                present(&app);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_uses_live_numeric_samples_and_freezes_on_exit() {
        let mut m = Monitor::open(true);
        m.devices = batteryhub::demo();
        let first = m.devices[0].key.clone();
        let named = m.devices[1].key.clone();
        m.devices[1].level = "Low".into();
        let mut session = Session::default();
        let start = Instant::now();
        assert!(session.view(start).is_null());
        m.devices[0].percent = 82;
        session.update(&m, true, start);
        m.devices[0].percent = 74;
        session.update(&m, true, start + Duration::from_secs(70));
        m.devices[0].cached_at = Some(123);
        m.devices[0].percent = 65;
        session.update(&m, false, start + Duration::from_secs(81));
        let report = session.view(start + Duration::from_secs(999));
        assert_eq!(report["seconds"], 81);
        assert_eq!(report["active"], false);
        assert_eq!(report["readings"][&first]["start"], 82);
        assert_eq!(report["readings"][&first]["last"], 74);
        assert!(report["readings"][&named].is_null());
        m.devices[0].cached_at = None;
        m.devices[0].charging = true;
        session.update(&m, true, start + Duration::from_secs(1000));
        let next = session.view(start + Duration::from_secs(1005));
        assert_eq!(next["seconds"], 5);
        assert_eq!(next["readings"][&first]["start"], 65);
        assert_eq!(next["readings"][&first]["charged"], true);
    }

    #[test]
    fn manual_modes_do_not_poll_the_foreground() {
        assert!(!active("off", || panic!()));
        assert!(active("on", || panic!()));
        assert!(active("auto", || true));
        assert!(!active("auto", || false));
    }

    #[test]
    fn full_screen_is_relative_to_the_foreground_monitor() {
        let monitor = RECT {
            left: -2560,
            top: -220,
            right: 0,
            bottom: 1220,
        };
        assert!(covers_screen(monitor, monitor));
        assert!(!covers_screen(
            RECT {
                top: -188,
                ..monitor
            },
            monitor
        ));
        assert!(!covers_screen(
            RECT {
                bottom: 1160,
                ..monitor
            },
            monitor
        ));
        assert!(!covers_screen(
            RECT {
                left: 0,
                right: 2560,
                ..monitor
            },
            monitor
        ));
    }
}
