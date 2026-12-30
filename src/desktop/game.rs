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
    Foundation::{HWND, LPARAM, POINT, RECT, S_OK},
    Graphics::Gdi::{
        ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONULL,
        MONITORINFO, MonitorFromWindow,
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
    readings: BTreeMap<String, Vec<Charge>>,
}

#[derive(serde::Serialize)]
struct Charge {
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<String>,
    start: i32,
    last: i32,
    charged: bool,
}

impl Session {
    fn sample(&mut self, key: &str, part: Option<&str>, percent: Option<i32>, charging: bool) {
        // Coarse levels can confirm charging during a recorded session, but
        // their sort weights must never become numeric start or end samples.
        if let Some(charge) = self
            .readings
            .get_mut(key)
            .and_then(|v| v.iter_mut().find(|c| c.part.as_deref() == part))
        {
            if let Some(percent) = percent {
                charge.last = percent;
            }
            charge.charged |= charging;
        } else if let Some(percent) = percent {
            self.readings
                .entry(key.to_owned())
                .or_default()
                .push(Charge {
                    part: part.map(str::to_owned),
                    start: percent,
                    last: percent,
                    charged: charging,
                });
        }
    }

    fn update(&mut self, m: &Monitor, active: bool, now: Instant) {
        if active && (self.started.is_none() || self.finished.is_some()) {
            self.started = Some(now);
            self.finished = None;
            self.readings.clear();
        }
        if self.started.is_none() || self.finished.is_some() {
            return;
        }
        for d in m.visible() {
            if d.fresh_charge_only() {
                self.sample(&d.key, None, None, true);
            }
            for reading in d.current_batteries() {
                self.sample(
                    &d.key,
                    reading.component.map(|(_, part)| part.name.as_str()),
                    reading.level.is_empty().then_some(reading.percent),
                    reading.charging,
                );
            }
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
/// The web view already has the gauges. Only send indices and decisions
/// for this snapshot, without duplicating names, values or theme data.
pub(super) fn preflight(d: &batteryhub::Device, levels: [i32; 3]) -> serde_json::Value {
    if d.fresh_charge_only() {
        return serde_json::json!([{"chargeOnly": true}]);
    }
    serde_json::Value::Array(
        d.current_batteries()
            .map(|reading| {
                serde_json::json!({
                    "index": reading.component.map(|(index, _)| index),
                    "low": reading.low_severity(levels) != batteryhub::alerts::Severity::Normal,
                    "hardwareLow": reading.hardware_low,
                })
            })
            .collect(),
    )
}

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

// An identified foreground rectangle can be excluded per output. Keep the
// global fallback for manual mode and D3D sessions without reliable geometry.
pub(super) fn hide_all_outputs(rt: &Runtime, s: &Settings) -> bool {
    hide_overlays(rt, s) && (s.game_mode != "auto" || fullscreen_bounds().is_none())
}

fn covers_screen(r: RECT, screen: RECT) -> bool {
    r.left <= screen.left
        && r.top <= screen.top
        && r.right >= screen.right
        && r.bottom >= screen.bottom
}

pub(super) fn d3d_fullscreen() -> bool {
    let mut state = 0;
    // SAFETY: the shell writes a single enumeration to this local value.
    unsafe {
        SHQueryUserNotificationState(&mut state) == S_OK && state == QUNS_RUNNING_D3D_FULL_SCREEN
    }
}

pub(super) fn fullscreen() -> bool {
    d3d_fullscreen() || foreground_covers_display()
}

// Also used at the island's input boundary. A switch to a full-screen
// application must not wait for the next game watcher tick to pass clicks.
pub(super) fn foreground_covers_display() -> bool {
    fullscreen_bounds().is_some()
}

// A desktop badge can be on a different screen. Keep the covered client
// rectangle in physical coordinates, including games spanning two screens.
pub(super) fn fullscreen_bounds() -> Option<RECT> {
    // SAFETY: the window is only queried and may disappear at any point.
    fullscreen_geometry(unsafe { GetForegroundWindow() }).map(|(client, _)| client)
}

// MonitorFromWindow chooses the largest intersection, which may be a
// partially covered 4K panel next to a fully covered smaller display.
fn covered_output(
    client: RECT,
    nearest: RECT,
    others: impl FnOnce() -> Option<RECT>,
) -> Option<RECT> {
    if covers_screen(client, nearest) {
        Some(nearest)
    } else if covers_screen(nearest, client) {
        None
    } else {
        others()
    }
}

struct Coverage {
    client: RECT,
    found: Option<RECT>,
}

unsafe extern "system" fn check_output(_: HMONITOR, _: HDC, area: *mut RECT, data: LPARAM) -> i32 {
    // SAFETY: our synchronous call below supplies a valid exclusive context
    // and no clip region, so area describes the whole physical monitor.
    let coverage = unsafe { &mut *(data as *mut Coverage) };
    if !area.is_null() && covers_screen(coverage.client, unsafe { *area }) {
        coverage.found = Some(unsafe { *area });
        return 0;
    }
    1
}

/// Return both the full client (for hit testing) and covered output (for HUD routing).
pub(super) fn fullscreen_geometry(hwnd: HWND) -> Option<(RECT, RECT)> {
    // SAFETY: read-only Win32 queries, all output buffers live for each call.
    // Use the client area, excluding invisible resize borders and title bars.
    // On auto-hidden taskbars a maximized frame can cover the whole monitor.
    unsafe {
        let mut pid = 0;
        if hwnd.is_null()
            || hwnd == GetDesktopWindow()
            || hwnd == GetShellWindow()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid == std::process::id()
        {
            return None;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if matches!(
            String::from_utf16_lossy(&class[..len as usize]).as_str(),
            "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return None;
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
            return None;
        }
        let client = RECT {
            left: origin.x,
            top: origin.y,
            right: origin.x.saturating_add(rect.right),
            bottom: origin.y.saturating_add(rect.bottom),
        };
        covered_output(client, info.rcMonitor, || {
            let mut coverage = Coverage {
                client,
                found: None,
            };
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(check_output),
                (&mut coverage as *mut Coverage) as LPARAM,
            );
            coverage.found
        })
        .map(|output| (client, output))
    }
}

fn active(mode: &str, detect: impl FnOnce() -> bool) -> bool {
    mode == "on" || (mode == "auto" && detect())
}

// Losing the foreground for a single observation is common when a game
// switches video modes or briefly raises a launcher. Enter immediately, but
// require a second clear sample before resuming alerts and desktop widgets.
#[derive(Default)]
struct AutoExit {
    first_clear: Option<Instant>,
}

impl AutoExit {
    fn sample(&mut self, playing: bool, full: bool, now: Instant) -> bool {
        if playing && !full {
            let since = *self.first_clear.get_or_insert(now);
            if now.saturating_duration_since(since) < Duration::from_secs(1) {
                return true;
            }
        }
        self.first_clear = None;
        full
    }
}

pub(super) fn refresh(app: &AppHandle) -> bool {
    let rt = app.state::<Runtime>();
    let mode = rt.guard().settings.game_mode.clone();
    apply(app, &mode, active(&mode, fullscreen))
}

// The foreground can become full screen between two watcher ticks. Delivery
// paths can enter quiet mode immediately, but only the watcher confirms exit.
pub(super) fn quiet(app: &AppHandle) -> bool {
    let Some(rt) = app.try_state::<Runtime>() else {
        return false;
    };
    if rt.game_active.load(Ordering::Acquire) {
        return true;
    }
    let auto = rt.guard().settings.game_mode == "auto";
    if auto && fullscreen() && apply(app, "auto", true) {
        present(app);
    }
    rt.game_active.load(Ordering::Acquire)
}

fn apply(app: &AppHandle, mode: &str, enabled: bool) -> bool {
    let rt = app.state::<Runtime>();
    {
        let m = rt.guard();
        if rt.stopped.load(Ordering::Acquire)
            || mode != m.settings.game_mode
            || rt.game_active.swap(enabled, Ordering::AcqRel) == enabled
        {
            return false;
        }
        // Cancel in-flight idle timers on entry and start fresh on exit.
        // Neither transition requires a device scan or another battery query.
        super::update_idle(&rt, &m);
        record(&rt, &m, enabled);
    }
    rt.reschedule();
    app.state::<super::sounds::Sounds>().stop();
    if enabled {
        battery_alerts::suspend(app);
    } else {
        battery_alerts::resume(app);
    }
    true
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
        let mut exit = AutoExit::default();
        loop {
            thread::sleep(Duration::from_secs(1));
            if rt.stopped.load(Ordering::Acquire) || rt.game_epoch.load(Ordering::Acquire) != epoch
            {
                break;
            }
            let playing = rt.game_active.load(Ordering::Acquire);
            let enabled = exit.sample(playing, fullscreen(), Instant::now());
            if playing != enabled
                && rt.game_epoch.load(Ordering::Acquire) == epoch
                && apply(&app, "auto", enabled)
            {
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
        m.devices[1].batteries.clear();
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
        assert_eq!(
            report["readings"][&first],
            serde_json::json!([
                {"start":82, "last":74, "charged":false}
            ])
        );
        assert!(report["readings"][&named].is_null());
        m.devices[0].cached_at = None;
        m.devices[0].charging = true;
        session.update(&m, true, start + Duration::from_secs(1000));
        let next = session.view(start + Duration::from_secs(1005));
        assert_eq!(next["seconds"], 5);
        assert_eq!(next["readings"][&first][0]["start"], 65);
        assert_eq!(next["readings"][&first][0]["charged"], true);
    }

    #[test]
    fn session_never_compares_different_batteries_or_counts_inactive_cells() {
        let mut m = Monitor::open(true);
        m.devices = batteryhub::demo();
        let d = &mut m.devices[1];
        let key = d.key.clone();
        d.percent = 10;
        d.charging = false;
        let [a, b, c] = d.batteries.as_mut_slice() else {
            panic!()
        };
        a.percent = 10;
        a.charging = false;
        b.percent = 90;
        b.charging = true;
        c.level = "High".into();
        let mut session = Session::default();
        let start = Instant::now();
        session.update(&m, true, start);
        let d = &mut m.devices[1];
        d.percent = 89;
        d.batteries[0].online = false;
        d.batteries[0].percent = 0;
        d.batteries[1].charging = false;
        d.batteries[1].percent = 89;
        d.batteries.reverse();
        session.update(&m, false, start + Duration::from_secs(120));
        assert_eq!(
            session.view(start)["readings"][&key],
            serde_json::json!([
                {"part":"L", "start":10, "last":10, "charged":false},
                {"part":"R", "start":90, "last":89, "charged":true},
            ])
        );
    }

    #[test]
    fn sparse_sessions_keep_live_components_separate_from_missing_aggregates() {
        use batteryhub::{Component, Device};
        let mut m = Monitor::open(true);
        m.devices = vec![Device {
            key: "pair".into(),
            percent: -1,
            batteries: vec![
                Component {
                    name: "A".into(),
                    online: false,
                    percent: 0,
                    ..Default::default()
                },
                Component {
                    name: "B".into(),
                    percent: 61,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }];
        let mut s = Session::default();
        let t = Instant::now();
        s.update(&m, true, t);
        m.devices[0].batteries[1].percent = 56;
        s.update(&m, false, t + Duration::from_secs(70));
        assert_eq!(
            s.view(t)["readings"]["pair"],
            serde_json::json!([
                {"part":"B","start":61,"last":56,"charged":false}
            ])
        );
    }

    #[test]
    fn session_gaps_do_not_change_the_last_sample_or_imply_a_charge() {
        use batteryhub::Device;
        let mut m = Monitor::open(true);
        let t = Instant::now();
        for gap in [
            Device {
                replayed: true,
                ..Default::default()
            },
            Device {
                inventory_incomplete: true,
                ..Default::default()
            },
            Device {
                poll_deferred: true,
                ..Default::default()
            },
            Device {
                radio_silent: true,
                ..Default::default()
            },
        ] {
            let mut s = Session::default();
            m.devices = vec![Device {
                key: "sample".into(),
                percent: 72,
                ..Default::default()
            }];
            s.update(&m, true, t);
            m.devices = vec![Device {
                key: "sample".into(),
                percent: 0,
                charging: true,
                ..gap
            }];
            s.update(&m, false, t + Duration::from_secs(2));
            assert_eq!(
                s.view(t)["readings"]["sample"],
                serde_json::json!([
                    {"start":72,"last":72,"charged":false}
                ])
            );
        }
    }

    #[test]
    fn session_can_note_charging_without_treating_a_level_weight_as_a_percent() {
        use batteryhub::Device;
        let mut m = Monitor::open(true);
        let t = Instant::now();
        let mut s = Session::default();
        m.devices = vec![Device {
            key: "sample".into(),
            percent: 33,
            ..Default::default()
        }];
        s.update(&m, true, t);
        m.devices[0].level = "Charging".into();
        m.devices[0].percent = 100;
        s.update(&m, false, t + Duration::from_secs(5));
        assert_eq!(
            s.view(t)["readings"]["sample"],
            serde_json::json!([
                {"start":33,"last":33,"charged":true}
            ])
        );
    }

    #[test]
    fn independent_charge_report_survives_grace_but_never_refreshes_a_gauge() {
        use batteryhub::Device;
        let t = Instant::now();
        for ttl in [0, 240] {
            let read = |percent, charging| Device {
                key: "route".into(),
                percent,
                charging,
                grace_sec: ttl,
                ..Device::default()
            };
            let mut m = Monitor::default();
            let mut session = Session::default();
            m.accept(vec![read(32, false)], 100);
            session.update(&m, true, t);
            m.accept(vec![read(-1, true)], 103);
            assert!(m.devices[0].fresh_charge_only());
            assert!(!m.devices[0].current_battery_report());
            session.update(&m, true, t + Duration::from_secs(3));
            m.accept(vec![read(32, false)], 106);
            session.update(&m, false, t + Duration::from_secs(6));
            assert_eq!(
                session.view(t)["readings"]["route"],
                serde_json::json!([{"start":32,"last":32,"charged":true}])
            );
        }
    }

    #[test]
    fn a_charge_flag_alone_never_creates_or_overwrites_a_session_gauge() {
        use batteryhub::Device;
        let mut m = Monitor::open(true);
        let t = Instant::now();
        m.devices = vec![Device {
            key: "sample".into(),
            percent: -1,
            charging: true,
            ..Default::default()
        }];
        let mut s = Session::default();
        s.update(&m, true, t);
        assert!(s.readings.is_empty());
        m.devices[0].percent = 38;
        m.devices[0].charging = false;
        s.update(&m, true, t + Duration::from_secs(1));
        m.devices[0].charging = true;
        m.devices[0].percent = -1;
        m.devices[0].inventory_incomplete = true;
        s.update(&m, true, t + Duration::from_secs(2));
        assert!(!s.readings["sample"][0].charged);
        m.devices[0].inventory_incomplete = false;
        s.update(&m, false, t + Duration::from_secs(3));
        assert_eq!(
            s.view(t)["readings"]["sample"],
            serde_json::json!([
                {"start":38,"last":38,"charged":true}
            ])
        );
    }

    #[test]
    fn game_check_and_warnings_use_only_the_live_cells_and_their_own_flags() {
        use batteryhub::{Component, Device, alerts::Severity};
        let cell = |name: &str, percent| Component {
            name: name.to_owned(),
            percent,
            ..Default::default()
        };
        let mut d = Device {
            percent: -1,
            charging: true,
            batteries: vec![
                Component {
                    charging: true,
                    low_signal: true,
                    ..cell("dock", 1)
                },
                Component {
                    online: false,
                    ..cell("left", 0)
                },
                cell("right", 12),
                Component {
                    status: "unknown".into(),
                    ..cell("remote", 4)
                },
                Component {
                    low_signal: true,
                    ..cell("pack", 72)
                },
                Component {
                    inferred_full: true,
                    low_signal: true,
                    ..cell("spare", 100)
                },
            ],
            ..Default::default()
        };
        let levels = [15, 10, 5];
        assert_eq!(
            preflight(&d, levels),
            serde_json::json!([
                {"index":0,"low":false,"hardwareLow":false},
                {"index":2,"low":true,"hardwareLow":false},
                {"index":4,"low":true,"hardwareLow":true},
                {"index":5,"low":false,"hardwareLow":false}
            ])
        );
        assert_eq!(d.low_severity(levels), Severity::Low);
        assert_eq!(preflight(&d, [9, 6, 3])[1]["low"], false);
        d.percent = 1;
        for stale in [
            Device {
                inventory_incomplete: true,
                ..d.clone()
            },
            Device {
                cached_at: Some(2),
                ..d.clone()
            },
            Device {
                radio_silent: true,
                ..d.clone()
            },
            Device {
                poll_deferred: true,
                ..d.clone()
            },
            Device {
                replayed: true,
                ..d.clone()
            },
            Device {
                asleep: true,
                ..d.clone()
            },
        ] {
            assert_eq!(preflight(&stale, levels), serde_json::json!([]));
            assert_eq!(stale.low_severity(levels), Severity::Normal);
        }
    }

    #[test]
    fn game_check_never_displays_a_cached_percentage_for_charge_only_or_uses_rank_as_a_threshold() {
        let levels = [20, 10, 5];
        let mut d = batteryhub::Device {
            charging: true,
            percent: -1,
            ..Default::default()
        };
        assert_eq!(
            preflight(&d, levels),
            serde_json::json!([{"chargeOnly":true}])
        );
        d.cached_at = Some(10);
        d.charge_with_retained_level = true;
        d.percent = 1;
        assert_eq!(
            preflight(&d, levels),
            serde_json::json!([{"chargeOnly":true}])
        );
        d.cached_at = None;
        d.charging = false;
        d.level = "High".into();
        assert_eq!(
            preflight(&d, levels),
            serde_json::json!([{"index":null,"low":false,"hardwareLow":false}])
        );
        d.level = "Low".into();
        d.percent = 42;
        assert_eq!(preflight(&d, levels)[0]["low"], true);
    }

    #[test]
    fn manual_modes_do_not_poll_the_foreground() {
        assert!(!active("off", || panic!()));
        assert!(active("on", || panic!()));
        assert!(active("auto", || true));
        assert!(!active("auto", || false));
    }

    #[test]
    fn a_transient_loss_of_fullscreen_does_not_end_the_session() {
        let start = Instant::now();
        let mut exit = AutoExit::default();
        let mut playing = false;
        let mut changes = Vec::new();
        for (ms, full) in [
            (0, false),
            (1000, true),
            (2000, false),
            (3000, true),
            (4000, false),
            (4500, false),
            (5000, false),
            (6000, false),
            (7000, true),
            (8000, false),
        ] {
            let next = exit.sample(playing, full, start + Duration::from_millis(ms));
            if playing != next {
                changes.push((ms, next));
            }
            playing = next;
        }
        assert_eq!(changes, [(1000, true), (5000, false), (7000, true)]);
    }

    #[test]
    fn spanning_game_can_cover_a_smaller_output_but_not_the_largest_intersection() {
        let left = RECT {
            left: -1280,
            top: 320,
            right: 0,
            bottom: 1040,
        };
        let right = RECT {
            left: 0,
            top: 0,
            right: 3840,
            bottom: 2160,
        };
        let client = RECT {
            right: 1600,
            ..left
        };
        let pick = |client| {
            covered_output(client, right, || {
                let mut coverage = Coverage {
                    client,
                    found: None,
                };
                let mut screen = left;
                // SAFETY: mirror a synchronous enumeration on our own stack.
                unsafe {
                    check_output(
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        &mut screen,
                        (&mut coverage as *mut Coverage) as LPARAM,
                    );
                }
                coverage.found
            })
        };
        assert_eq!(pick(client).unwrap().left, left.left);
        assert!(pick(RECT { top: 321, ..client }).is_none());
        assert!(
            covered_output(
                RECT {
                    bottom: 2100,
                    ..right
                },
                right,
                || panic!()
            )
            .is_none()
        );
        assert_eq!(
            covered_output(
                RECT {
                    left: -1280,
                    ..right
                },
                right,
                || panic!()
            )
            .unwrap()
            .left,
            0
        );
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
