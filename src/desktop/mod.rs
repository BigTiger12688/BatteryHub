//! BatteryHub Windows shell. The monitor owns the state. The main and hover windows
//! consume the same snapshot and the tray only receives its aggregate.
mod alert_placement;
mod battery_alerts;
#[cfg(not(feature = "ms-store"))]
pub(crate) mod login;
mod overlay;
mod platform;
mod profile_export;
#[cfg(not(feature = "ms-store"))]
pub(crate) mod setup;
mod sponsor;
mod updates;
#[cfg(not(feature = "ms-store"))]
mod usb_installer;
mod window_lifecycle;
use batteryhub::{
    Device,
    monitor::{Feed, Monitor, Settings, data_dir},
};
use chrono::Utc;
pub use platform::{quit, repair_library, request_support};
use serde_json::{Value, json};
use std::{
    io,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use window_lifecycle::reveal;

struct Runtime {
    monitor: Mutex<Monitor>,
    checks: Mutex<updates::Checks>,
    refresh: AtomicU64,
    manual: AtomicU64,
    polling: AtomicBool,
    stopped: AtomicBool,
    idle: Mutex<batteryhub::idle::Watcher>,
    launch_history: bool,
}
impl Runtime {
    fn locale(&self) -> String {
        language(&self.guard().settings)
    }
    fn guard(&self) -> MutexGuard<'_, Monitor> {
        self.monitor.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn request(&self) {
        self.refresh.fetch_add(1, Ordering::Relaxed);
    }
}
fn language(settings: &Settings) -> String {
    settings
        .language
        .as_deref()
        .and_then(|tag| batteryhub::localize::supported(tag, batteryhub::localize::languages()))
        .map(str::to_owned)
        .unwrap_or_else(batteryhub::localize::system)
}
fn present(app: &AppHandle) {
    let rt = app.state::<Runtime>();
    let ((min, severity), count, pinned, hover, locale) = {
        let m = rt.guard();
        (
            m.tray_meter(),
            m.visible().count(),
            m.settings.pinned,
            m.settings.hover,
            language(&m.settings),
        )
    };
    overlay::refresh(app, false);
    crate::shell_tray::update(app, min, count, pinned, hover, severity, locale);
    let _ = app.emit("changed", ());
}
pub(crate) fn tray_action(app: &AppHandle, action: &str) {
    let state = app.state::<Runtime>();
    match action {
        "exit" => {
            state.stopped.store(true, Ordering::Release);
            state.guard().close();
            app.exit(0);
        }
        "refresh" => {
            batteryhub::hid::invalidate_inventory();
            batteryhub::hid::traffic::manual_refresh();
            state.manual.fetch_add(1, Ordering::Relaxed);
            let _ = app.emit("changed", ());
        }
        "pin" => {
            {
                let mut m = state.guard();
                m.settings.pinned = !m.settings.pinned;
                m.persist(true);
            }
            present(app);
        }
        route if route.starts_with("device:") => reveal(app, route),
        "open" | "settings" | "history" | "support" => reveal(app, action),
        _ => {}
    }
}

fn update_idle(rt: &Runtime, m: &Monitor) {
    let minutes = if m.demo { 0 } else { m.settings.idle_minutes };
    let devices = m.devices.iter().filter(|d| {
        !m.settings
            .devices
            .get(&d.key)
            .is_some_and(|p| p.keep_connected || p.hidden)
    });
    rt.idle
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .configure(minutes, devices);
}

fn handle_readings(app: &AppHandle, feed: Feed, rows: Vec<Device>, partial: bool) {
    let rt = app.state::<Runtime>();
    let (alerts, changed) = {
        let mut m = rt.guard();
        if rt.stopped.load(Ordering::Acquire) {
            return;
        }
        let before = m.reading_revision();
        let now = Utc::now().timestamp();
        let events = if partial {
            m.receive_power(rows, now)
        } else {
            m.receive(feed, rows, now)
        };
        if feed == Feed::Standard && !partial {
            update_idle(&rt, &m);
        }
        let locale = language(&m.settings);
        let alerts = events
            .into_iter()
            .map(|(d, event)| battery_alerts::Notice::new(&locale, &m.settings, &d, event))
            .collect::<Vec<_>>();
        (alerts, before != m.reading_revision())
    };
    if (feed == Feed::Standard && !partial) || changed {
        present(app)
    }
    for notice in alerts {
        battery_alerts::submit(app, notice);
    }
}

// The idle floor applies to full discovery only. Link retries and disconnect
// confirmations are targeted, and cannot postpone the regular inventory.
fn standard_deadline(
    inventory: Instant,
    now: Instant,
    regular: Duration,
    confirming: bool,
    retrying: bool,
) -> Instant {
    if confirming {
        inventory.min(now + Duration::from_secs(2))
    } else if retrying {
        inventory.min(now + regular.min(Duration::from_secs(15)))
    } else {
        inventory
    }
}

#[test]
fn idle_inventory_never_delays_or_restarts_targeted_link_checks() {
    let now = Instant::now();
    let sec = Duration::from_secs(1);
    let due = |inventory, regular, confirming, retrying| {
        standard_deadline(
            now + sec * inventory,
            now,
            sec * regular,
            confirming,
            retrying,
        )
    };
    assert_eq!(due(120, 60, false, false), now + sec * 120);
    assert_eq!(due(120, 60, false, true), now + sec * 15);
    assert_eq!(due(120, 5, false, true), now + sec * 5);
    assert_eq!(due(120, 60, true, true), now + sec * 2);
    assert_eq!(due(1, 60, true, true), now + sec);
    assert_eq!(due(0, 60, false, true), now);
}

fn poller(app: AppHandle, feed: Feed) {
    thread::spawn(move || {
        let rt = app.state::<Runtime>();
        let mut next = Instant::now();
        let mut normal_deadline = next;
        let mut standard_anchor = None;
        let mut inventory_due = next;
        let mut wake_check = false;
        let mut revision = 0;
        let mut manual = 0;
        let mut hardware = batteryhub::hid::hotplug_revision();
        let mut receivers = batteryhub::hid::ReceiverSchedule::default();
        let mut wake = batteryhub::idle::WakeScan::default();
        let mut watch_input = false;
        let mut budget = batteryhub::idle::PollBudget::default();
        let mut check_budget = Instant::now();
        let _broadcasts = (feed == Feed::Standard).then(|| {
            batteryhub::hid::enable_power_events();
            batteryhub::windows_devices::enable_broadcasts()
        });
        while !rt.stopped.load(Ordering::Acquire) {
            let now = Instant::now();
            if now >= check_budget {
                check_budget = now + Duration::from_secs(1);
                let was = budget.conserving;
                budget.update(now, &rt.guard(), feed);
                if let Some((last, base)) = standard_anchor {
                    // A stream can go silent while Windows remains idle.
                    // Shorten the existing deadline, never push it forward.
                    inventory_due = inventory_due.min(last + budget.delay(feed, base));
                    next = next.min(inventory_due);
                }
                if was && !budget.conserving {
                    // A passive charging notification restores normal cadence,
                    // but is not itself a reason to wake other peripherals.
                    next = next.min(normal_deadline)
                }
            }
            let (changed, retry) = if feed == Feed::Standard {
                let mut m = rt.guard();
                let recovered = batteryhub::activity::changed() && m.reconcile_activity();
                let expired = m.expire_sleep_holds(Utc::now().timestamp());
                (recovered || expired, m.take_link_wake())
            } else {
                (false, false)
            };
            if changed {
                present(&app);
            }
            let resumed = watch_input && wake.resumed();
            if resumed || retry {
                // Global idle/resume is only a retry hint. Per-device activity
                // can restore a link even when the PC was never idle.
                wake_check |= resumed && !retry;
                next = next.min(Instant::now() + Duration::from_millis(400));
            }
            let tick = rt.refresh.load(Ordering::Relaxed);
            let requested = rt.manual.load(Ordering::Relaxed);
            let attached = batteryhub::hid::hotplug_revision();
            // Reconsider offline rules immediately on hotplug, but do not
            // grant manual-refresh priority to an automatic background scan.
            let force = requested != manual || hardware != attached;
            // Consume coalesced device events even when a refresh or a timer
            // already requires a scan. A short circuit here runs it twice.
            let device_changed = feed == Feed::Standard && batteryhub::hid::take_change();
            let links = if feed == Feed::Standard {
                batteryhub::hid::take_link_changes()
            } else {
                Default::default()
            };
            let hint = feed == Feed::Scheduled && receivers.wake_requested();
            if tick == revision
                && !force
                && Instant::now() < next
                && !device_changed
                && links.is_empty()
                && !hint
            {
                if feed == Feed::Standard {
                    let mut rows = {
                        let m = rt.guard();
                        let mut rows = batteryhub::hid::power_events(&m.devices);
                        rows.extend(batteryhub::hid::passive_events(&m.devices));
                        rows
                    };
                    rows.extend(batteryhub::windows_devices::pending_events());
                    if !rows.is_empty() {
                        handle_readings(&app, feed, rows, true);
                    }
                }
                let remaining = next.saturating_duration_since(Instant::now());
                thread::sleep(remaining.min(Duration::from_millis(200)));
                continue;
            }
            let triggers = batteryhub::hid::Refresh::since(
                requested != manual || (feed == Feed::Scheduled && tick != revision),
                hardware,
                attached,
            );
            manual = requested;
            hardware = attached;
            let reconfigured = tick != revision;
            revision = tick;
            let start = Instant::now();
            if feed == Feed::Standard {
                if !watch_input {
                    wake = batteryhub::idle::WakeScan::default();
                    wake.resumed();
                }
                rt.polling.store(true, Ordering::Relaxed);
                let _ = app.emit("changed", ());
            }
            let plan = if feed == Feed::Standard {
                Default::default()
            } else {
                budget.plan(&rt.guard(), feed)
            };
            let early = feed == Feed::Standard
                && !force
                && !reconfigured
                && !device_changed
                && start < inventory_due;
            let targets = early.then(|| rt.guard().follow_up_links(wake_check, &links));
            wake_check = false;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match feed {
                Feed::Standard => targets.map_or_else(
                    || batteryhub::scan_inventory(|source| rt.guard().deferred_inventory(source)),
                    |plan| plan.scan(),
                ),
                Feed::Scheduled => receivers.poll_changes(&plan, triggers),
                Feed::Custom => {
                    // Snapshot only keys; never hold the monitor lock over USB I/O.
                    let known = rt
                        .guard()
                        .devices
                        .iter()
                        .filter_map(|d| d.key.strip_prefix("custom:").map(str::to_owned))
                        .collect();
                    batteryhub::hid::custom::poll_changes(&plan, triggers, known)
                }
            }));
            if feed == Feed::Standard {
                rt.polling.store(false, Ordering::Relaxed);
            }
            if let Ok(rows) = result {
                handle_readings(&app, feed, rows, false)
            } else {
                let text = batteryhub::localize::translate(
                    &rt.locale(),
                    "本次设备读取失败，稍后将重试",
                    "Could not read devices. Retrying shortly.",
                );
                let _ = app.emit("notice", text);
            }
            // Recalculate after processing the new samples, before deciding
            // which device is next. A newly charging device must not wait
            // for a previously scheduled long idle deadline.
            let m = rt.guard();
            budget.update(Instant::now(), &m, feed);
            let plan = if feed == Feed::Standard {
                Default::default()
            } else {
                budget.plan(&m, feed)
            };
            let confirming = m.needs_confirmation(feed);
            if feed == Feed::Standard {
                watch_input = m.needs_wake_scan();
                let regular = Duration::from_secs(m.settings.interval);
                let period = budget.delay(feed, regular);
                // A short confirmation interval belongs only to the affected
                // routes. It must not move the next normal scan in either direction.
                let anchor = Instant::now();
                if !early {
                    standard_anchor = Some((anchor, regular));
                    inventory_due = anchor + period;
                    normal_deadline = anchor + regular;
                }
                for d in m
                    .devices
                    .iter()
                    .filter(|d| d.connected && Feed::of(&d.key) == feed)
                {
                    batteryhub::energy::cadence(&d.key, regular, period);
                }
                next = standard_deadline(
                    inventory_due,
                    anchor,
                    regular,
                    confirming,
                    m.needs_link_retry(),
                );
                continue;
            }
            drop(m);
            let base = if feed == Feed::Scheduled {
                batteryhub::hid::receiver_interval()
            } else {
                Duration::from_secs(3)
            };
            let gap = if confirming {
                base
            } else {
                budget.delay(feed, base)
            };
            normal_deadline = start + base;
            next = match feed {
                Feed::Standard => unreachable!(),
                // Opening and foreground deferral move each receiver's clock.
                // Keep the fallback scan from running just before its send is due.
                Feed::Scheduled => receivers.next_due_after(start, Instant::now() + gap, &plan),
                Feed::Custom => batteryhub::hid::custom::next_due_after(start, start + gap, &plan),
            };
            // Do not spin even if a slow Windows call outlasted the period.
            next = next.max(Instant::now() + Duration::from_millis(200));
        }
    });
}
#[tauri::command]
fn snapshot(state: State<'_, Runtime>, detail_key: Option<String>, page: Option<String>) -> Value {
    let need_startup = page.as_deref().is_none_or(|p| p == "settings");
    let startup = if !need_startup || state.guard().demo {
        "off"
    } else {
        platform::startup_status()
    };
    #[cfg(not(feature = "ms-store"))]
    let startup_path = need_startup
        .then(platform::autostart::startup_path)
        .flatten();
    #[cfg(feature = "ms-store")]
    let startup_path: Option<String> = None;
    let m = state.guard();
    let locale = language(&m.settings);
    let now = if m.demo {
        m.updated
    } else {
        chrono::Utc::now().timestamp()
    };
    let devices: Vec<_> = m
        .devices
        .iter()
        .filter(|d| batteryhub::hid::custom::native::visible(d))
        .map(|d| {
            let mut row = json!(d);
            row["libraryRule"] = json!(batteryhub::hid::custom::native::rule_id(d));
            row.as_object_mut().unwrap().remove("libraryBase");
            if detail_key.as_ref().is_some_and(|key| key != &d.key) {
                row.as_object_mut().unwrap().remove("reception");
            }
            row["pendingReading"] = d.pending_until.is_some_and(|t| t > now).into();
            row["title"] = m.settings.name(d).into();
            if !m.demo && detail_key.as_ref().is_none_or(|key| key == &d.key) {
                let mut report = batteryhub::energy::report(&d.key);
                if let Some(counts) = d
                    .usb_id
                    .or(d.input_id)
                    .and_then(batteryhub::hid::access::counters)
                {
                    if let Some(stats) = report.as_mut() {
                        stats["hidAccess"] = json!(counts);
                    } else {
                        row["hidAccess"] = json!(counts);
                    }
                }
                if let Some(stats) = report {
                    row["energy"] = stats;
                }
            }
            row["health"] = d.health().into();
            if m.settings.record
                && (m.settings.card_runtime
                    || (matches!(page.as_deref(), None | Some("hover"))
                        && m.settings.hover_runtime))
                && d.live()
            {
                row["forecast"] = json!(m.forecast(d, now));
            }
            row["live"] = d.live().into();
            row["hardwareLow"] = batteryhub::monitor::hardware_warning(d).into();
            row["holding"] = d.holding().into();
            m.describe_reading(d, now, &mut row);
            if let Some((v, p)) = d.usb_id.or(d.input_id) {
                row["captureProduct"] = json!(format!("{v:04X}:{p:04X}"));
            }
            row["canCapture"] =
                (!m.demo && d.connected && (d.usb_id.is_some() || d.input_id.is_some())).into();
            row["idleSupported"] = batteryhub::idle::supported(d).into();
            row["pref"] = json!(m.settings.pref(&d.key));
            row
        })
        .collect();
    json!({
        "devices": devices,
        "minimum": m.minimum(),
        "updates": state.checks.lock().unwrap_or_else(|e|e.into_inner()).view(),
        "settings": m.settings,
        "updated": m.updated,
        "demo": m.demo,
        "error": m.error,
        "polling": state.polling.load(Ordering::Relaxed),
        "version": env!("CARGO_PKG_VERSION"),
        "startup": matches!(startup,"on"|"external"|"other"|"duplicate"),
        "startupPath": startup_path,
        "startupStatus": startup,
        "locale": locale,
        "languages": batteryhub::localize::languages(),
        "history": state.launch_history,
    })
}
#[tauri::command]
fn history(
    state: State<'_, Runtime>,
    key: String,
    days: i64,
) -> Result<batteryhub::history::Summary, String> {
    let m = state.guard();
    let d = m
        .devices
        .iter()
        .find(|d| d.key == key)
        .ok_or("设备已移除")?;
    let now = if m.demo {
        m.updated
    } else {
        chrono::Utc::now().timestamp()
    };
    let mut stats = m.history.summary(d, now, days.clamp(1, 30));
    if !m.settings.record {
        stats.forecast = Default::default();
        stats.remaining_hours = None;
        stats.minutes_to_full = None;
        stats.percent_per_hour = None;
        stats.full_hours = None;
    }
    Ok(stats)
}
#[tauri::command]
fn phrases(locale: String, labels: Vec<(String, String)>) -> Vec<String> {
    labels
        .into_iter()
        .map(|(cn, en)| batteryhub::localize::translate(&locale, &cn, &en).to_owned())
        .collect()
}
#[tauri::command]
fn preview_meters(levels: [i32; 3]) -> Result<Vec<Vec<u8>>, String> {
    batteryhub::alerts::validate_levels(levels)?;
    Ok(crate::shell_tray::preview_meters(levels))
}

fn patch_settings(m: &mut Monitor, patch: &Value) -> Result<(), String> {
    let mut obj = json!(m.settings);
    for (k, v) in patch.as_object().ok_or("无效的设置")? {
        if k == "devices" || obj.get(k).is_none() {
            return Err(format!("无效的配置项 {k}"));
        }
        obj[k] = v.clone();
    }
    let mut s: Settings = serde_json::from_value(obj).map_err(|e| e.to_string())?;
    s.interval = s.interval.clamp(5, 3600);
    s.check_hours = s.check_hours.clamp(1, 168);
    if !m.demo {
        s.configure_drivers();
    }
    m.settings = s;
    Ok(())
}
#[tauri::command]
fn settings(app: AppHandle, state: State<'_, Runtime>, patch: Value) -> Result<(), String> {
    let error = {
        let mut m = state.guard();
        patch_settings(&mut m, &patch)?;
        if patch.get("idle_minutes").is_some() {
            update_idle(&state, &m);
        }
        m.persist(true);
        m.error.clone()
    };
    if patch.get("language").is_some() {
        sponsor::language_changed(&app, &state.locale());
    }
    if [
        "experimental",
        "playstation_full_reports",
        "ignored",
        "interval",
        "idle_minutes",
        "adaptive_poll",
    ]
    .iter()
    .any(|k| patch.get(k).is_some())
    {
        state.request()
    }
    present(&app);
    error.map_or(Ok(()), Err)
}
#[tauri::command]
fn device(
    app: AppHandle,
    state: State<'_, Runtime>,
    key: String,
    patch: Value,
) -> Result<(), String> {
    let mut m = state.guard();
    if !m.devices.iter().any(|d| d.key == key) {
        return Err("设备已移除".into());
    }
    let mut obj = json!(m.settings.pref(&key));
    for (k, v) in patch.as_object().ok_or("无效的设备设置")? {
        if k == "query_routes" {
            continue;
        }
        if obj.get(k).is_none() {
            return Err(format!("无效的设备配置项 {k}"));
        }
        obj[k] = v.clone();
    }
    let mut p: batteryhub::monitor::Preference =
        serde_json::from_value(obj).map_err(|e| e.to_string())?;
    p.remember_levels(&m.settings.pref(&key));
    p.alias = p.alias.trim().chars().take(64).collect();
    p.charge_limit = p.charge_limit.clamp(0, 100);
    let changed = p.query_mode != m.settings.pref(&key).query_mode;
    if changed {
        p.query_routes = if p.query_mode == batteryhub::energy::Interaction::Normal {
            Vec::new()
        } else {
            batteryhub::hid::traffic::routes(&key)
        };
    }
    *m.settings.edit(&key) = p;
    if changed && !m.demo {
        batteryhub::hid::traffic::configure(&m.settings);
    }
    update_idle(&state, &m);
    m.persist(true);
    let error = m.error.clone();
    drop(m);
    if changed || patch.get("keep_connected").is_some() {
        state.request()
    }
    present(&app);
    error.map_or(Ok(()), Err)
}

async fn background<F>(job: F) -> Result<Value, String>
where
    F: FnOnce() -> Result<Value, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn profiles(app: AppHandle, action: String, data: Value) -> Result<Value, String> {
    background(move || {
        let state = app.state::<Runtime>();
        if state.guard().demo {
            match action.as_str() {
                "list" | "official" | "candidates" => return Ok(json!([])),
                "ruleIndex" | "ruleFile" | "libraryInfo" | "validate" | "portable" | "preview"
                | "lab" => {}
                _ => return Err("演示模式不访问硬件或写入配置".into()),
            }
        }
        if action == "share" {
            let file = if data["rule"].is_string() {
                batteryhub::hid::custom::command("ruleFile", data)?
            } else {
                let profile = batteryhub::hid::custom::command("export", data.clone())?;
                if data["original"] != profile {
                    return Err("候选结果已变化，请重新核对。".into());
                }
                batteryhub::hid::custom::portable_profile(&json!({"profile":profile}))?
            };
            let url = platform::share_url(&file)?;
            let main = app.get_webview_window("main").ok_or("BatteryHub")?;
            let copied = profile_export::prepare_attachment(
                main.hwnd().map_err(|e| e.to_string())?.0,
                &file,
            )
            .map_err(|e| e.to_string())?;
            platform::open_page(url.as_str()).map_err(|e| e.to_string())?;
            return Ok(json!(copied));
        }
        if action == "exportFile" {
            let main = app.get_webview_window("main").ok_or("BatteryHub")?;
            return profile_export::save(main.hwnd().map_err(|e| e.to_string())?.0, data);
        }
        let revision = batteryhub::hid::custom::native::revision();
        let result = batteryhub::hid::custom::command(&action, data)?;
        if revision == batteryhub::hid::custom::native::revision() && action != "read" {
            // No change to polling ownership or definitions. Do not force an
            // extra inventory or restart the deadlines of unrelated devices.
            return Ok(result);
        }
        if matches!(action.as_str(), "ruleRestore" | "ruleReset" | "ruleEdit") {
            for d in &mut state.guard().devices {
                batteryhub::hid::custom::native::apply(d);
            }
        }
        if matches!(
            action.as_str(),
            "ruleDelete"
                | "ruleRestore"
                | "ruleEdit"
                | "ruleReset"
                | "save"
                | "personalize"
                | "delete"
                | "toggle"
                | "read"
                | "toggleOfficial"
        ) {
            state.request();
            let _ = app.emit("changed", ());
        }
        Ok(result)
    })
    .await
}
#[tauri::command]
async fn assistant(
    app: AppHandle,
    window: tauri::WebviewWindow,
    scope: String,
    action: String,
    data: Value,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("请在主窗口操作".into());
    }
    background(move || {
        let rt = app.state::<Runtime>();
        if rt.guard().demo {
            return Err("演示模式不会访问设备。".into());
        }
        if scope != "task" {
            return Err("未知助手操作".into());
        }
        // Resolve the live preference each time. A resumed task may outlive a language switch.
        let locale = rt.locale();
        let value = batteryhub::assist::command(&action, data, &locale)?;
        if action == "approve" || value["official"] == true {
            rt.request();
            let _ = app.emit("changed", ());
        }
        Ok(value)
    })
    .await
}

#[tauri::command]
async fn action(
    app: AppHandle,
    window: tauri::WebviewWindow,
    name: String,
    data: Value,
) -> Result<Value, String> {
    if name == "previewOverlay" {
        if window.label() != "main" {
            return Err("请在主窗口操作".into());
        }
        overlay::refresh(&app, true);
        return Ok(Value::Null);
    }
    if name == "startupSwitch" && window.label() != "main" {
        return Err("请在主窗口操作".into());
    }
    if name == "donate" {
        if window.label() != "main" || !data.as_object().is_some_and(|obj| obj.is_empty()) {
            return Err("请在主窗口操作".into());
        }
        return background(move || {
            let locale = app.state::<Runtime>().locale();
            sponsor::show(&app, &locale).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        })
        .await;
    }
    if name == "deviceStop" && window.label() == "main" {
        batteryhub::hid::custom::finish_detail_capture();
        return Ok(Value::Null);
    }
    if matches!(
        name.as_str(),
        "deviceCapture" | "deviceReports" | "deviceTargets" | "deviceSend"
    ) {
        if window.label() != "main" || app.state::<Runtime>().guard().demo {
            return Err("USBPcap 不可用".into());
        }
        if name == "deviceTargets" {
            return background(batteryhub::hid::custom::device_targets).await;
        }
        let key = data["key"].as_str().ok_or("请选择设备")?.to_string();
        if name == "deviceReports" {
            return background(move || {
                batteryhub::hid::custom::device_reports(batteryhub::hid::custom::resolve_device(
                    &key,
                )?)
            })
            .await;
        }
        if name == "deviceSend" {
            return background(move || {
                batteryhub::hid::custom::device_send(
                    batteryhub::hid::custom::resolve_device(&key)?,
                    &key,
                    data["send"].clone(),
                )
            })
            .await;
        }
        let ms = data["ms"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or("USB 采集参数无效。")?;
        let session = data["session"]
            .as_str()
            .ok_or("USB 采集参数无效。")?
            .to_owned();
        return background(move || {
            batteryhub::hid::custom::capture_device(
                batteryhub::hid::custom::resolve_device(&key)?,
                ms,
                |progress| {
                    window
                        .emit(
                            "usb-detail",
                            serde_json::json!({"session":session,"progress":progress}),
                        )
                        .map_err(|e| e.to_string())
                },
            )
        })
        .await;
    }
    if name == "usbpcapStatus" {
        if window.label() != "main"
            || app.state::<Runtime>().guard().demo
            || !data.as_object().is_some_and(|obj| obj.is_empty())
        {
            return Err("USBPcap 不可用".into());
        }
        return background(move || Ok(json!(batteryhub::hid::custom::usb_status()))).await;
    }
    #[cfg(not(feature = "ms-store"))]
    if name == "installUSBPcap" {
        let rt = app.state::<Runtime>();
        usb_installer::check_request(window.label(), rt.guard().demo, &data)?;
        let locale = rt.locale();
        return background(move || {
            if batteryhub::hid::custom::usb_status() != "missing" {
                // Another instance might have installed it since the panel opened.
                return Ok(Value::Null);
            }
            let owner = window.hwnd().map_err(|_| usb_installer::START_FAILED)?;
            usb_installer::run(owner.0, &locale)?;
            Ok(Value::Null)
        })
        .await;
    }
    background(move || action_blocking(app, name, data)).await
}
fn action_blocking(app: AppHandle, name: String, data: Value) -> Result<Value, String> {
    let rt = app.state::<Runtime>();
    let key = data["key"].as_str();
    let demo = rt.guard().demo;
    match name.as_str() {
        "refresh" | "exit" | "pin" | "open" | "settings" | "history" | "support" => {
            tray_action(&app, &name)
        }
        "previewAlert" => battery_alerts::preview(&app, &data)?,
        "author" => platform::author().map_err(|e| e.to_string())?,
        "authorSite" => platform::author_site().map_err(|e| e.to_string())?,
        "authorEmail" => platform::author_email().map_err(|e| e.to_string())?,
        "project" => platform::project().map_err(|e| e.to_string())?,
        "helpReference" => platform::help_reference(data["topic"].as_str().unwrap_or_default())
            .map_err(|e| e.to_string())?,
        "helpOnline" => platform::help_online(data["locale"].as_str().unwrap_or("en"))
            .map_err(|e| e.to_string())?,
        "tutorial" => platform::tutorial().map_err(|e| e.to_string())?,
        "inspect" => reveal(&app, &format!("device:{}", key.ok_or("请选择设备")?)),
        "analysis" | "resetLearning" | "analysisCsv" => {
            let key = key.ok_or("请选择设备")?;
            let report = {
                let mut monitor = rt.guard();
                if !monitor.devices.iter().any(|d| d.key == key) {
                    return Err("设备已移除".into());
                }
                if name == "resetLearning" {
                    monitor.reset_learning(key);
                }
                monitor.analysis(key)
            };
            if name == "resetLearning" {
                present(&app);
            }
            if name == "analysisCsv" {
                let part = data["part"].as_str().unwrap_or_default();
                let csv = profile_export::analysis_csv(&report, part)?;
                let main = app.get_webview_window("main").ok_or("BatteryHub")?;
                return profile_export::save_text(
                    main.hwnd().map_err(|e| e.to_string())?.0,
                    "BatteryHub.csv",
                    &csv,
                    true,
                );
            }
            return Ok(report);
        }
        "clear" => {
            rt.guard().clear(key);
            present(&app);
        }
        "forget" => {
            if !rt.guard().forget(key.ok_or("请选择设备")?) {
                return Err("只能移除未连接的设备".into());
            }
            present(&app);
        }
        "communityProfiles" => platform::open_page(
            "https://github.com/BigTiger12688/BatteryHub/discussions/categories/show-and-tell",
        )
        .map_err(|e| e.to_string())?,
        "requestList" => platform::open_page(platform::REQUESTS).map_err(|e| e.to_string())?,
        "requestDevices" if !demo => return Ok(json!(batteryhub::hid::support_candidates())),
        "requestDevices" | "ids" if demo => return Ok(json!([])),
        "requestFeedback" => {
            let issue = data["issue"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or("Invalid issue number")?;
            platform::open_page(&format!(
                "https://github.com/BigTiger12688/BatteryHub/issues/{issue}#issuecomment-new"
            ))
            .map_err(|e| e.to_string())?
        }
        "requestDraft" => platform::open_request(
            data["model"].as_str().unwrap_or_default(),
            data["connection"].as_str().unwrap_or_default(),
            data["info"].as_str().unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?,
        _ if demo => return Err("此操作需要退出演示模式".into()),
        #[cfg(not(feature = "ms-store"))]
        "startupSwitch" => {
            let result = platform::autostart::switch_to_current(
                data["status"].as_str().unwrap_or_default(),
                data["path"].as_str().unwrap_or_default(),
            );
            platform::refresh_startup();
            present(&app);
            result.map_err(|e| e.to_string())?;
        }
        "startup" => {
            let enabled = data["enabled"].as_bool().ok_or("Invalid startup state")?;
            let result = platform::set_startup(enabled);
            platform::refresh_startup();
            present(&app);
            result.map_err(|e| e.to_string())?;
        }
        "startupSettings" => {
            platform::open_startup_settings().map_err(|e| e.to_string())?;
            present(&app);
        }
        "probeDiagnostics" if demo => return Ok(json!({"devices":{},"probes":[]})),
        "probeDiagnostics" => return Ok(batteryhub::hid::access::diagnostics()),
        "ids" => {
            let api = batteryhub::hid::inventory_ids().map_err(|e| e.to_string())?;
            let mut seen = std::collections::BTreeSet::new();
            let items = api
                .device_list()
                .filter(|d| seen.insert((d.vendor_id(), d.product_id())))
                .map(|d| {
                    json!({
                        "name": d.product_string().unwrap_or("USB HID"),
                        "vid": d.vendor_id(),
                        "pid": d.product_id(),
                    })
                })
                .collect::<Vec<_>>();
            return Ok(json!(items));
        }
        "report" => {
            let path = std::env::temp_dir().join("BatteryHub-Rust-dump.txt");
            std::fs::write(&path, batteryhub::diagnostics()).map_err(|e| e.to_string())?;
            platform::open_report(&path).map_err(|e| e.to_string())?;
        }
        "folder" => {
            let root = std::env::var_os("SystemRoot").ok_or("Windows 目录不可用")?;
            let path = data_dir();
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            std::process::Command::new(std::path::PathBuf::from(root).join("explorer.exe"))
                .arg(path)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
        #[cfg(feature = "ms-store")]
        "store" => platform::open_page("ms-windows-store://pdp/?ProductId=9NZNK4HHV1Z3")
            .map_err(|e| e.to_string())?,
        #[cfg(not(feature = "ms-store"))]
        "check" => return updates::run(&app, true, false, false),
        "checkLibrary" | "installLibrary" => {
            return updates::run(&app, false, name == "installLibrary", false);
        }
        #[cfg(not(feature = "ms-store"))]
        "predownload" | "install" => {
            if name == "install" && data["confirm"] != true {
                return Err("请先确认安装版本".into());
            }
            return updates::installer(
                &app,
                data["version"].as_str().ok_or("请重新检查版本")?,
                name == "install",
            );
        }
        #[cfg(not(feature = "ms-store"))]
        "downloads" => batteryhub::update::open_downloads(),
        _ => return Err("未知操作".into()),
    }
    Ok(Value::Null)
}

// Tao otherwise registers its own foreground-only Raw Input target.
// WebView2 still gets normal keyboard and mouse messages. Only our control
// window needs device-level notifications (including while minimized).
fn desktop_builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default().device_event_filter(tauri::DeviceEventFilter::Always)
}

fn intercept_close(label: &str) -> bool {
    matches!(label, "main" | "hover" | "battery-alert")
}

pub fn run(demo: bool, tray: bool, launch_history: bool) -> io::Result<()> {
    #[cfg(not(feature = "ms-store"))]
    let elevate = !demo && platform::elevation::should_relaunch(tray)?;
    if platform::active(demo, tray, launch_history) {
        return Ok(());
    }
    #[cfg(not(feature = "ms-store"))]
    if elevate && !tray {
        // A shortcut always points at the app. Reuse an approved logon task
        // only for a normal launch. CLI clients and diagnostics never use it.
        if !std::env::args_os().any(|arg| arg == "--trace" || arg == "--experimental")
            && login::installed().unwrap_or(false)
            && matches!(login::task(login::Action::Launch), Ok("on"))
        {
            for _ in 0..100 {
                thread::sleep(Duration::from_millis(100));
                if platform::active(false, false, launch_history) {
                    return Ok(());
                }
            }
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "BatteryHub login task did not start",
            ));
        }
        return platform::elevation::relaunch(tray, launch_history);
    }
    // Claim only in the actual desktop process, never in its UAC launcher.
    let Some(_instance) = platform::claim_desktop(demo, tray, launch_history)? else {
        return Ok(());
    };
    let m = Monitor::open(demo);
    let locale = language(&m.settings);
    if !demo {
        batteryhub::energy::start(m.settings.record);
        m.settings.configure_drivers();
        let _ = thread::Builder::new()
            .name("library-recovery".into())
            .spawn(|| {
                if let Err(e) = batteryhub::library_files::prepare_recovery() {
                    eprintln!("BatteryHub: recovery copy unavailable ({e})");
                }
            });
    }
    let rt = Runtime {
        monitor: Mutex::new(m),
        checks: Mutex::new(updates::Checks::load(demo)),
        refresh: AtomicU64::new(1),
        manual: AtomicU64::new(0),
        polling: AtomicBool::new(false),
        stopped: AtomicBool::new(false),
        idle: Mutex::default(),
        launch_history,
    };
    let commands: fn(tauri::ipc::Invoke) -> bool = tauri::generate_handler![
        snapshot,
        history,
        phrases,
        settings,
        device,
        action,
        profiles,
        assistant,
        preview_meters,
        window_lifecycle::window_ready,
        window_lifecycle::window_release,
        overlay::overlay_data,
        battery_alerts::alert_event
    ];
    desktop_builder()
        .manage(rt)
        .manage(overlay::Controller::default())
        .manage(window_lifecycle::Main::default())
        .invoke_handler(move |invoke| {
            // The standalone sponsor page has no access to BatteryHub commands.
            let label = invoke.message.webview_ref().label().to_owned();
            label != sponsor::WINDOW
                && (label != overlay::WINDOW || invoke.message.command() == "overlay_data")
                && commands(invoke)
        })
        .setup(move |app| {
            let handle = app.handle();
            crate::shell_tray::setup(handle, &locale, demo)?;
            battery_alerts::start(handle);
            platform::listen(handle.clone(), demo);
            present(handle);
            if !demo {
                for feed in [Feed::Scheduled, Feed::Custom, Feed::Standard] {
                    poller(handle.clone(), feed)
                }
                updates::schedule(handle.clone());
            }
            if !tray {
                reveal(handle, "open");
            }
            Ok(())
        })
        .on_window_event(|win, event| {
            if win.label() == "main" && matches!(event, tauri::WindowEvent::Focused(true)) {
                platform::refresh_startup();
                let _ = win.emit("changed", ());
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && intercept_close(win.label())
            {
                api.prevent_close();
                if win.label() == "battery-alert" {
                    battery_alerts::close_current(win.app_handle(), false);
                    return;
                }
                if win.label() == "hover" && win.state::<Runtime>().guard().settings.pinned {
                    tray_action(win.app_handle(), "pin");
                }
                if win.label() == "main" {
                    window_lifecycle::hide(win);
                } else {
                    let _ = win.hide();
                }
            }
        })
        .build(tauri::generate_context!())
        .map_err(io::Error::other)?
        .run(|app, event| {
            // A transient alert or hover can be the last WebView in tray mode.
            // Explicit app.exit(code) requests must still reach the normal shutdown.
            if let tauri::RunEvent::ExitRequested {
                code: None,
                ref api,
                ..
            } = event
            {
                api.prevent_exit();
            }
            if let tauri::RunEvent::WindowEvent {
                ref label,
                event: tauri::WindowEvent::Destroyed,
                ..
            } = event
                && label == "main"
            {
                window_lifecycle::destroyed(app);
            }
            if let tauri::RunEvent::Exit = event {
                let rt = app.state::<Runtime>();
                rt.stopped.store(true, Ordering::Release);
                batteryhub::windows_devices::shutdown();
                rt.guard().close();
            }
        });
    Ok(())
}
