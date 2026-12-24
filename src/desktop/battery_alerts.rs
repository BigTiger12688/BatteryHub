//! Serialize battery alerts from all polling threads. A separate, non-activating
//! webview is created on demand and retired after a burst of alerts.
use super::{Runtime, alert_placement, language, reveal};
use batteryhub::{
    Device,
    alerts::{Alert, Severity, fully_charged, part_reading},
    localize::translate,
    monitor::Settings,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Mutex,
        mpsc::{self, Sender, SyncSender},
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const WINDOW: &str = "battery-alert";
const WIDTH: u32 = 376;

pub(super) struct Notice {
    key: String,
    part: Option<String>,
    event: Alert,
    title: String,
    fallback: String,
    card: Value,
    preview: bool,
    system: bool,
}

impl Notice {
    pub(super) fn new(locale: &str, settings: &Settings, device: &Device, event: Alert) -> Self {
        let part = match device.batteries.as_slice() {
            [cell] if event != Alert::Today => Some(cell.name.clone()),
            _ => None,
        };
        let alias = settings.name(device);
        let name = if let Some(label) = part.as_deref() {
            let part_name = match label {
                _ if device.kind != "headset" => label,
                "Left" => translate(locale, "左耳", "Left"),
                "Right" => translate(locale, "右耳", "Right"),
                "Case" => translate(locale, "充电盒", "Case"),
                _ => label,
            };
            format!("{alias} · {part_name}")
        } else {
            alias.to_owned()
        };
        let (title, fallback) = event.notification(locale, &name, device);
        let stage = match event {
            Alert::Low => "low",
            Alert::Critical => "critical",
            Alert::Emergency => "emergency",
            Alert::Today => "today",
            Alert::Full | Alert::LikelyFull => "full",
            Alert::ChargeLimit => "target",
        };
        // Some drivers map coarse levels to representative percentages for
        // threshold comparisons only. Do not present those as measurements.
        let percent = device.level.is_empty().then_some(device.percent);
        let reading = event.reading(locale, device);
        let reading = reading.trim_start_matches("✓ ").trim_start_matches("⚡ ");
        let card = json!({
            "stage":stage, "name":name, "title":title, "percent":percent,
            "reading":reading, "locale":locale, "dark":settings.dark,
            "dismiss":translate(locale, "关闭", "Dismiss"),
        });
        Self {
            key: device.key.clone(),
            part,
            event,
            title: title.into(),
            fallback,
            card,
            system: settings.system_notifications,
            preview: false,
        }
    }

    fn refreshed(&self, settings: &Settings, device: &Device) -> Option<Self> {
        let selected;
        let reading = if let Some(part) = &self.part {
            let cell = device.batteries.iter().find(|cell| &cell.name == part)?;
            selected = part_reading(device, cell);
            &selected
        } else if self.event == Alert::Today || device.batteries.is_empty() {
            device
        } else {
            return None;
        };
        self.still_applies(settings, reading)
            .then(|| Self::new(&language(settings), settings, reading, self.event))
    }

    fn still_applies(&self, settings: &Settings, device: &Device) -> bool {
        if !device.live() || !settings.visible(device) {
            return false;
        }
        let pref = settings.pref(&device.key);
        match self.event {
            Alert::LikelyFull => settings.full && device.inferred_full && !fully_charged(device),
            Alert::Full => settings.full && fully_charged(device),
            Alert::ChargeLimit => {
                device.charging
                    && device.level.is_empty()
                    && !fully_charged(device)
                    && (1..100).contains(&pref.charge_limit)
                    && device.percent >= pref.charge_limit
            }
            event => {
                if device.charging
                    || fully_charged(device)
                    || !settings.low_alerts
                    || pref.levels == Some([0; 3])
                {
                    return false;
                }
                let severity = Severity::measured(
                    &device.level,
                    device.percent,
                    settings.display_levels(&device.key),
                    device.low_signal,
                );
                match event {
                    Alert::Today => {
                        settings.warn_today
                            && settings.record
                            && device.level.is_empty()
                            && severity == Severity::Normal
                    }
                    Alert::Low => severity == Severity::Low,
                    Alert::Critical => severity == Severity::Critical,
                    Alert::Emergency => severity == Severity::Emergency,
                    _ => false,
                }
            }
        }
    }

    fn native(&self, app: &AppHandle) {
        if !self.preview {
            crate::shell_tray::notify(app, &self.title, &self.fallback);
        }
    }
}

pub(super) fn preview(app: &AppHandle, data: &Value) -> Result<(), String> {
    let stage = match data["stage"].as_str() {
        Some("low") => Alert::Low,
        Some("critical") => Alert::Critical,
        Some("emergency") => Alert::Emergency,
        Some("full") => Alert::Full,
        _ => return Err("无效的设置".into()),
    };
    let rt = app.state::<Runtime>();
    let m = rt.guard();
    let locale = language(&m.settings);
    let sample = Device {
        name: m
            .visible()
            .find(|d| d.live())
            .map(|d| m.settings.name(d).to_owned())
            .unwrap_or_else(|| translate(&locale, "无线键盘", "Wireless keyboard").into()),
        percent: if stage == Alert::Full {
            100
        } else {
            data["percent"]
                .as_i64()
                .filter(|p| (1..=100).contains(p))
                .ok_or("无效的设置")? as i32
        },
        charging: stage == Alert::Full,
        ..Default::default()
    };
    let mut example = Notice::new(&locale, &m.settings, &sample, stage);
    drop(m);
    example.card["preview"] = translate(&locale, "示例", "Sample").into();
    example.preview = true;
    example.system = false;
    if !alert_placement::allowed() {
        return Err("无法显示通知示例，请重新打开设置。".into());
    }
    submit(app, example);
    Ok(())
}

struct Queue {
    waiting: Mutex<Vec<Notice>>,
    wake: SyncSender<()>,
}

fn priority(n: &Notice) -> u8 {
    if n.preview {
        u8::MAX
    } else {
        n.event.priority()
    }
}

fn enqueue(waiting: &mut Vec<Notice>, new: Notice) -> Option<Notice> {
    // Different parts can change while a previous alert is on screen. Keep
    // each part's newest state until we know which one still applies.
    waiting.retain(|n| !n.preview && (new.preview || n.key != new.key || n.part != new.part));
    if waiting.len() >= 32 {
        return Some(new);
    }
    waiting.push(new);
    waiting.sort_by_key(priority);
    None
}
#[derive(Default)]
struct Display(Mutex<Option<Pending>>);
struct Pending {
    id: u32,
    card: Value,
    reply: Sender<Signal>,
    shown: bool,
}
enum Signal {
    Shown,
    Failed,
    Finished(bool),
}

pub(super) fn submit(app: &AppHandle, notice: Notice) {
    if notice.system || !alert_placement::allowed() {
        notice.native(app);
        return;
    }
    let queue = app.state::<Queue>();
    let overflow = enqueue(
        &mut queue.waiting.lock().unwrap_or_else(|e| e.into_inner()),
        notice,
    );
    if let Some(notice) = overflow {
        notice.native(app);
        return;
    }
    // Interrupt only previews. A real device warning stays visible.
    close_current(app, true);
    let _ = queue.wake.try_send(());
}

pub(super) fn close_current(app: &AppHandle, preview_only: bool) {
    let display = app.state::<Display>();
    let guard = display.0.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(current) = guard.as_ref()
        && current.shown
        && (!preview_only || current.card["preview"].is_string())
    {
        let _ = current.reply.send(Signal::Finished(false));
    }
}

// Read after subscribing so the very first alert survives a cold WebView2 start.
// Only the matching card may show, dismiss or navigate to its own device.
#[tauri::command]
pub(super) fn alert_event(window: WebviewWindow, name: String, id: u32, height: u32) -> Value {
    if window.label() != WINDOW {
        return Value::Null;
    }
    let display = window.state::<Display>();
    let mut guard = display.0.lock().unwrap_or_else(|e| e.into_inner());
    let Some(pending) = guard.as_mut() else {
        return Value::Null;
    };
    if name == "read" {
        return pending.card.clone();
    }
    if id != pending.id {
        return Value::Null;
    }
    match name.as_str() {
        "show" if !pending.shown => {
            let shown =
                (90..=300).contains(&height) && alert_placement::show(&window, WIDTH, height);
            pending.shown = shown;
            let _ = pending
                .reply
                .send(if shown { Signal::Shown } else { Signal::Failed });
        }
        "close" | "open" if pending.shown => {
            let _ = pending.reply.send(Signal::Finished(name == "open"));
        }
        _ => {}
    }
    Value::Null
}

fn window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(w) = app.get_webview_window(WINDOW) {
        w.emit("next-alert", ())?;
        return Ok(w);
    }
    WebviewWindowBuilder::new(
        app,
        WINDOW,
        WebviewUrl::App("index.html#battery-alert".into()),
    )
    .title("BatteryHub")
    .inner_size(WIDTH as f64, 150.)
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .visible(false)
    .focused(false)
    .focusable(false)
    .build()
}

fn display(app: &AppHandle, mut notice: Notice, id: u32) -> bool {
    let state = app.state::<Display>();
    let (tx, rx) = mpsc::channel();
    notice.card["id"] = id.into();
    *state.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pending {
        id,
        card: notice.card.take(),
        reply: tx,
        shown: false,
    });
    let win = window(app).ok();
    let shown =
        win.is_some() && matches!(rx.recv_timeout(Duration::from_secs(8)), Ok(Signal::Shown));
    let open = shown
        && matches!(
            rx.recv_timeout(Duration::from_secs(40)),
            Ok(Signal::Finished(true))
        );
    *state.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(w) = win
        && (!shown || !alert_placement::hide(&w))
    {
        let _ = w.destroy();
    }
    if !shown {
        notice.native(app);
    } else if open && !notice.preview {
        reveal(app, &format!("device:{}", notice.key));
    }
    shown
}

fn take(app: &AppHandle) -> Option<Notice> {
    let queue = app.state::<Queue>();
    let mut waiting = queue.waiting.lock().unwrap_or_else(|e| e.into_inner());
    if waiting.is_empty() {
        None
    } else {
        Some(waiting.remove(0))
    }
}

pub(super) fn start(app: &AppHandle) {
    let (wake, rx) = mpsc::sync_channel(1);
    app.manage(Queue {
        waiting: Mutex::default(),
        wake,
    });
    app.manage(Display::default());
    let app = app.clone();
    thread::spawn(move || {
        let mut id = 0u32;
        while rx.recv().is_ok() {
            loop {
                while let Some(mut notice) = take(&app) {
                    let rt = app.state::<Runtime>();
                    if rt.stopped.load(std::sync::atomic::Ordering::Acquire) {
                        return;
                    }
                    if !notice.preview {
                        // Another poll or a settings change may invalidate a queued warning.
                        let m = rt.guard();
                        let Some(d) = m.devices.iter().find(|d| d.key == notice.key) else {
                            continue;
                        };
                        let Some(current) = notice.refreshed(&m.settings, d) else {
                            continue;
                        };
                        notice = current;
                        // The queue is priority-sorted. Merge lower-priority
                        // pending events only after validating the winner.
                        app.state::<Queue>()
                            .waiting
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .retain(|n| n.key != notice.key);
                    }
                    if notice.system || !alert_placement::allowed() {
                        notice.native(&app);
                        continue;
                    }
                    id = id.wrapping_add(1);
                    display(&app, notice, id);
                }
                if rx.recv_timeout(Duration::from_secs(20)).is_err() {
                    break;
                }
            }
            if let Some(w) = app.get_webview_window(WINDOW) {
                let _ = w.destroy();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_previews_cannot_delay_or_replace_device_alerts() {
        let mut s = Settings::default();
        let mut d = Device {
            key: "mouse".into(),
            percent: 15,
            ..Default::default()
        };
        let mut waiting = vec![];
        enqueue(&mut waiting, Notice::new("en", &s, &d, Alert::Low));
        for _ in 0..10 {
            let mut n = Notice::new("en", &s, &d, Alert::Low);
            n.preview = true;
            enqueue(&mut waiting, n);
        }
        assert_eq!(waiting.len(), 2);
        d.key = "keyboard".into();
        enqueue(&mut waiting, Notice::new("en", &s, &d, Alert::Low));
        d.percent = 3;
        enqueue(&mut waiting, Notice::new("en", &s, &d, Alert::Emergency));
        assert_eq!(waiting.len(), 2);
        assert_eq!(waiting[0].key, "keyboard");
        assert!(waiting[0].still_applies(&s, &d));
        d.charging = true;
        assert!(!waiting[0].still_applies(&s, &d));
        d.charging = false;
        s.edit(&d.key).hidden = true;
        assert!(!waiting[0].still_applies(&s, &d));
    }

    #[test]
    fn queued_hardware_warning_tracks_the_live_bit_and_respects_mute() {
        let mut s = Settings {
            low_alerts: true,
            ..Default::default()
        };
        let mut d = Device {
            key: "sample".into(),
            low_signal: true,
            percent: 42,
            ..Default::default()
        };
        let n = Notice::new("en", &s, &d, Alert::Low);
        assert!(n.refreshed(&s, &d).is_some());
        assert_eq!(n.card["title"], "Hardware low signal");
        assert_eq!(n.card["percent"], 42);
        d.low_signal = false;
        assert!(n.refreshed(&s, &d).is_none());
        d.low_signal = true;
        s.edit("sample").levels = Some([0; 3]);
        assert!(n.refreshed(&s, &d).is_none());
    }

    #[test]
    fn uses_live_alias_and_does_not_invent_precise_percentages() {
        let mut s = Settings::default();
        let mut d = Device {
            key: "1".into(),
            name: "Gamepad".into(),
            percent: 5,
            level: "Empty".into(),
            ..Default::default()
        };
        s.edit("1").alias = "  A · B  ".into();
        let n = Notice::new("en", &s, &d, Alert::Emergency);
        assert_eq!(n.card["name"], "A · B");
        assert_eq!(n.card["reading"], "Empty");
        assert!(n.card["percent"].is_null());
        d.level = "~15%".into();
        assert_eq!(
            Notice::new("en", &s, &d, Alert::Low).card["reading"],
            "~15%"
        );
    }

    #[test]
    fn queued_battery_notice_tracks_its_component_and_uses_parent_alias_and_key() {
        let mut settings = Settings {
            language: Some("zh-CN".into()),
            ..Default::default()
        };
        let mut d = Device {
            key: "custom:a".into(),
            name: "Earbuds".into(),
            kind: "headset".into(),
            percent: 1,
            charging: true,
            batteries: vec![
                batteryhub::Component {
                    name: "Left".into(),
                    percent: 1,
                    charging: true,
                    ..Default::default()
                },
                batteryhub::Component {
                    name: "Right".into(),
                    percent: 5,
                    ..Default::default()
                },
            ],
            ..Device::default()
        };
        let right = part_reading(&d, &d.batteries[1]);
        let n = Notice::new("en", &settings, &right, Alert::Emergency);
        assert_eq!(n.card["name"], "Earbuds · Right");
        assert_eq!(n.card["percent"], 5);
        assert_eq!(n.key, d.key);
        settings.edit(&d.key).alias = "耳机".into();
        d.batteries[1].percent = 4;
        d.batteries.reverse();
        let current = n.refreshed(&settings, &d).unwrap();
        assert_eq!(current.card["name"], "耳机 · 右耳");
        assert_eq!(current.card["percent"], 4);
        assert_eq!(current.fallback, "耳机 · 右耳 · 4%");
        let mut split = d.clone();
        split.kind = "keyboard".into();
        let side = part_reading(&split, &split.batteries[0]);
        assert_eq!(
            Notice::new("zh-CN", &settings, &side, Alert::Low).card["name"],
            "耳机 · Right"
        );
        d.batteries[0].online = false;
        assert!(n.refreshed(&settings, &d).is_none());
        d.batteries[0].online = true;
        d.batteries[0].charging = true;
        assert!(n.refreshed(&settings, &d).is_none());
        d.batteries[0].charging = false;
        d.batteries[0].full = true;
        d.batteries[0].percent = 99;
        let done = Notice::new(
            "en",
            &settings,
            &part_reading(&d, &d.batteries[0]),
            Alert::Full,
        );
        assert_eq!(done.refreshed(&settings, &d).unwrap().card["percent"], 99);
        d.batteries.remove(0);
        assert!(n.refreshed(&settings, &d).is_none());
        assert!(done.refreshed(&settings, &d).is_none());
    }

    #[test]
    fn queued_parts_keep_the_most_urgent_valid_alert_first() {
        let settings = Settings::default();
        let mut d = Device {
            key: "custom:b".into(),
            percent: 2,
            batteries: vec![
                batteryhub::Component {
                    name: "TX1".into(),
                    percent: 2,
                    ..Default::default()
                },
                batteryhub::Component {
                    name: "TX2".into(),
                    percent: 17,
                    ..Default::default()
                },
            ],
            ..Device::default()
        };
        let mut waiting = vec![];
        for (part, event) in [(0, Alert::Emergency), (1, Alert::Low), (1, Alert::Low)] {
            enqueue(
                &mut waiting,
                Notice::new(
                    "en",
                    &settings,
                    &part_reading(&d, &d.batteries[part]),
                    event,
                ),
            );
        }
        assert_eq!(waiting.len(), 2);
        assert_eq!(waiting[0].part.as_deref(), Some("TX1"));
        d.batteries[0].online = false;
        assert!(waiting[0].refreshed(&settings, &d).is_none());
        assert!(waiting[1].refreshed(&settings, &d).is_some());
    }

    #[test]
    fn charge_target_survives_a_jump_to_100_until_the_device_confirms_full() {
        let mut settings = Settings {
            language: Some("en".into()),
            ..Default::default()
        };
        let mut d = Device {
            key: "custom:target".into(),
            name: "Earbuds".into(),
            kind: "headset".into(),
            percent: 42,
            batteries: vec![
                batteryhub::Component {
                    name: "Left".into(),
                    percent: 42,
                    ..Default::default()
                },
                batteryhub::Component {
                    name: "Right".into(),
                    percent: 79,
                    status: "charging".into(),
                    charging: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        settings.edit(&d.key).charge_limit = 80;
        let mut alerts = batteryhub::alerts::Alerts::default();
        let mut poll =
            |device: &Device| alerts.evaluate_notice(device, [20, 10, 5], true, true, 80, false);
        assert!(poll(&d).is_none());
        d.batteries[1].percent = 100;
        let (part, event) = poll(&d).unwrap();
        assert_eq!(event, Alert::ChargeLimit);
        let notice = Notice::new("en", &settings, &part, event);
        let refreshed = notice.refreshed(&settings, &d).unwrap();
        assert_eq!(refreshed.card["stage"], "target");
        assert_eq!(refreshed.card["percent"], 100);
        assert_eq!(refreshed.card["name"], "Earbuds · Right");

        // A coarse bar cannot validate a numeric target. A numeric 100% can.
        d.batteries[1].level = "4/4".into();
        assert!(notice.refreshed(&settings, &d).is_none());
        d.batteries[1].level.clear();
        d.batteries[1].status.clear();
        assert!(notice.refreshed(&settings, &d).is_some());
        d.batteries[1].status = "full".into();
        d.batteries[1].charging = false;
        d.batteries[1].full = true;
        assert!(notice.refreshed(&settings, &d).is_none());
        assert_eq!(poll(&d).unwrap().1, Alert::Full);
    }

    #[test]
    fn charging_events_keep_the_actual_reading_and_their_distinct_status() {
        let s = Settings::default();
        let mut d = Device {
            percent: 83,
            charging: true,
            ..Default::default()
        };
        for (event, stage) in [
            (Alert::ChargeLimit, "target"),
            (Alert::Today, "today"),
            (Alert::Low, "low"),
            (Alert::Critical, "critical"),
        ] {
            let n = Notice::new("en", &s, &d, event);
            assert_eq!(n.card["stage"], stage);
            assert_eq!(n.card["percent"], 83);
        }
        d.percent = 100;
        let n = Notice::new("zh-CN", &s, &d, Alert::Full);
        assert_eq!(n.card["title"], "已充满");
        assert_eq!(n.card["percent"], 100);
        assert_eq!(n.card["stage"], "full");
    }
}

#[cfg(test)]
#[test]
#[ignore = "Shows two labelled preview cards on the Windows desktop using the built frontend"]
fn desktop_preview_roundtrip() {
    use std::time::Instant;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible};
    assert!(
        alert_placement::allowed(),
        "Windows is suppressing notifications"
    );
    let app = tauri::Builder::default()
        .any_thread()
        .manage(Display::default())
        .invoke_handler(tauri::generate_handler![alert_event])
        .setup(|app| {
            let handle = app.handle().clone();
            thread::spawn(move || {
                let mut passed = true;
                for (id, pct, event) in [(1, 10, Alert::Critical), (2, 100, Alert::Full)] {
                    let d = Device {
                        name: "Keychron Q10 Max".into(),
                        percent: pct,
                        charging: pct == 100,
                        ..Default::default()
                    };
                    let s = Settings {
                        dark: Some(id == 2),
                        ..Default::default()
                    };
                    let mut n = Notice::new("zh-CN", &s, &d, event);
                    n.preview = true;
                    n.card["preview"] = "示例".into();
                    let start = Instant::now();
                    // Verify on screen while display() waits for the close event.
                    let check = handle.clone();
                    let visible = thread::spawn(move || {
                        while start.elapsed() < Duration::from_secs(8) {
                            if let Some(w) = check.get_webview_window(WINDOW)
                                && let Ok(h) = w.hwnd()
                                // SAFETY: only query the test's own live webview HWND.
                                && unsafe { IsWindowVisible(h.0) != 0 }
                            {
                                return unsafe { GetForegroundWindow() != h.0 };
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                        false
                    });
                    let shown = display(&handle, n, id);
                    let passive = visible.join().unwrap_or(false);
                    let hidden = handle
                        .get_webview_window(WINDOW)
                        .and_then(|w| w.hwnd().ok())
                        .is_none_or(|h| unsafe { IsWindowVisible(h.0) == 0 });
                    passed &= hidden;
                    eprintln!("hidden after close: {hidden}");
                    eprintln!(
                        "card {id}: shown={shown}, passive={passive}, elapsed={:?}",
                        start.elapsed()
                    );
                    passed &= shown && passive && start.elapsed() < Duration::from_secs(28);
                    if !passed {
                        break;
                    }
                }
                handle.exit(i32::from(!passed));
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .unwrap();
    assert_eq!(app.run_return(|_, _| {}), 0);
}
