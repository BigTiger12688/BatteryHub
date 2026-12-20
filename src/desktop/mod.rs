//! BatteryHub Windows shell. The monitor owns the state. Both Tauri windows
//! consume the same snapshot and the tray only receives its aggregate.
mod platform;
use batteryhub::{
    Device,
    alerts::Alert,
    audio,
    monitor::{Feed, Monitor, Settings, data_dir},
};
use chrono::Utc;
pub use platform::{quit, request_support};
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

struct Runtime {
    monitor: Mutex<Monitor>,
    refresh: AtomicU64,
    polling: AtomicBool,
    stopped: AtomicBool,
    idle: Mutex<batteryhub::idle::Watcher>,
    track: Mutex<Option<audio::Track>>,
    launch_history: bool,
}
impl Runtime {
    fn guard(&self) -> MutexGuard<'_, Monitor> {
        self.monitor.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn request(&self) {
        self.refresh.fetch_add(1, Ordering::Relaxed);
    }
}
fn present(app: &AppHandle) {
    let rt = app.state::<Runtime>();
    let (min, count, pinned, hover, low) = {
        let m = rt.guard();
        (
            m.minimum(),
            m.visible().count(),
            m.settings.pinned,
            m.settings.hover,
            m.settings.tray_low,
        )
    };
    crate::shell_tray::update(app, min, count, pinned, hover, low);
    let _ = app.emit("changed", ());
}
fn reveal(app: &AppHandle, route: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        if route != "open" {
            let _ = w.emit("route", route);
        }
    }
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
            state.request();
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
        "open" | "settings" | "history" | "audio" => reveal(app, action),
        _ => {}
    }
}

fn handle_readings(app: &AppHandle, feed: Feed, rows: Vec<Device>) {
    let rt = app.state::<Runtime>();
    let (alerts, changed) = {
        let mut m = rt.guard();
        if rt.stopped.load(Ordering::Acquire) {
            return;
        }
        let before = m.devices.clone();
        let events = m.receive(feed, rows, Utc::now().timestamp());
        if feed == Feed::Standard {
            let targets = m
                .devices
                .iter()
                .filter(|d| {
                    d.connected
                        && d.kind == "gamepad"
                        && d.key.starts_with("bt:{")
                        && !m.settings.pref(&d.key).keep_connected
                })
                .map(|d| d.key.clone())
                .collect();
            rt.idle
                .lock()
                .unwrap()
                .configure(m.settings.idle_minutes, targets);
        }
        let alerts = events
            .into_iter()
            .map(|(d, event)| {
                let title = match event {
                    Alert::Low => "电量偏低",
                    Alert::Critical | Alert::Emergency => "电量即将耗尽",
                    Alert::Today => "预计续航不足 8 小时",
                    Alert::Full => "已充满",
                    Alert::ChargeLimit => "已达到充电目标",
                };
                (
                    title,
                    format!("{} · {}", m.settings.name(&d), d.display_level()),
                )
            })
            .collect::<Vec<_>>();
        (alerts, before != m.devices)
    };
    if feed == Feed::Standard || changed {
        present(app)
    }
    for (title, text) in alerts {
        crate::shell_tray::notify(app, title, &text)
    }
}
fn poller(app: AppHandle, feed: Feed) {
    thread::spawn(move || {
        let rt = app.state::<Runtime>();
        let mut next = Instant::now();
        let mut revision = 0;
        while !rt.stopped.load(Ordering::Acquire) {
            let tick = rt.refresh.load(Ordering::Relaxed);
            if tick == revision
                && Instant::now() < next
                && !(feed == Feed::Standard && batteryhub::hid::take_change())
            {
                thread::sleep(Duration::from_millis(200));
                continue;
            }
            revision = tick;
            let start = Instant::now();
            if feed == Feed::Standard {
                rt.polling.store(true, Ordering::Relaxed);
                let _ = app.emit("changed", ());
            }
            let query = match feed {
                Feed::Standard => batteryhub::scan_slow,
                Feed::Lark => batteryhub::hid::poll_lark,
                Feed::Custom => batteryhub::hid::custom::poll,
            };
            let result = std::panic::catch_unwind(query);
            if feed == Feed::Standard {
                rt.polling.store(false, Ordering::Relaxed);
            }
            if let Ok(rows) = result {
                handle_readings(&app, feed, rows)
            } else {
                let _ = app.emit("notice", "本次设备读取失败，稍后将重试");
            }
            next = match feed {
                Feed::Standard => {
                    Instant::now() + Duration::from_secs(rt.guard().settings.interval)
                }
                Feed::Lark | Feed::Custom => start + batteryhub::hid::LARK_INTERVAL,
            };
        }
    });
}
fn services(app: AppHandle) {
    thread::spawn(move || {
        let rt = app.state::<Runtime>();
        let mut previous = std::collections::BTreeSet::new();
        let mut last_check = None::<Instant>;
        while !rt.stopped.load(Ordering::Acquire) {
            let (remember, auto) = {
                let m = rt.guard();
                (m.settings.remember_volumes, m.settings.auto_update)
            };
            if auto && last_check.is_none_or(|t| t.elapsed() > Duration::from_secs(86400)) {
                last_check = Some(Instant::now());
                if let Ok(Some(r)) = batteryhub::update::check() {
                    crate::shell_tray::notify(
                        &app,
                        "BatteryHub",
                        &format!("发现新版本 {}，请在设置中查看", r.version),
                    );
                }
            }
            if remember {
                let sessions = audio::sessions();
                let mut next = std::collections::BTreeSet::new();
                let mut restore = vec![];
                {
                    let mut m = rt.guard();
                    let mut dirty = false;
                    if m.settings.remember_volumes {
                        for s in sessions.into_iter().filter(|s| s.key.starts_with("app:")) {
                            next.insert(s.key.clone());
                            if !previous.contains(&s.key)
                                && let Some(&v) = m.settings.volume_levels.get(&s.key)
                                && v != s.volume
                            {
                                restore.push((s.key, v));
                                continue;
                            }
                            dirty |=
                                m.settings.volume_levels.insert(s.key, s.volume) != Some(s.volume);
                        }
                    }
                    if dirty {
                        m.persist(true)
                    }
                }
                previous = next;
                for (key, v) in restore {
                    audio::set_volume(&key, v);
                }
            } else {
                previous.clear()
            }
            thread::sleep(Duration::from_secs(3));
        }
    });
}

#[tauri::command]
fn snapshot(state: State<'_, Runtime>) -> Value {
    let m = state.guard();
    let locale = m
        .settings
        .language
        .clone()
        .unwrap_or_else(batteryhub::localize::system);
    let devices: Vec<_> = m
        .devices
        .iter()
        .map(|d| {
            let mut row = json!(d);
            row["title"] = m.settings.name(d).into();
            row["health"] = d.health().into();
            row["live"] = d.live().into();
            row["pref"] = json!(m.settings.pref(&d.key));
            row["choices"] = json!(
                batteryhub::headset::choices(&d.key)
                    .iter()
                    .map(|c| json!({"setting":c.setting,"value":c.value}))
                    .collect::<Vec<_>>()
            );
            row
        })
        .collect();
    let mut settings = json!(m.settings);
    // Application paths are only needed for Core Audio in the Rust process.
    settings.as_object_mut().unwrap().remove("volume_levels");
    json!({"devices":devices,"minimum":m.minimum(),"settings":settings,"updated":m.updated,
        "demo":m.demo,"error":m.error,"polling":state.polling.load(Ordering::Relaxed),
        "version":env!("CARGO_PKG_VERSION"),"startup":!m.demo&&platform::startup(),
        "locale":locale,"languages":batteryhub::localize::languages(),"history":state.launch_history,
    })
}
#[tauri::command]
fn history(state: State<'_, Runtime>, key: String, days: i64) -> Result<Value, String> {
    let m = state.guard();
    let d = m
        .devices
        .iter()
        .find(|d| d.key == key)
        .ok_or("设备已移除")?;
    Ok(json!(m.history.summary(d, m.updated, days.clamp(1, 30))))
}
#[tauri::command]
fn phrases(locale: String, labels: Vec<(String, String)>) -> Vec<String> {
    labels
        .into_iter()
        .map(|(cn, en)| batteryhub::localize::translate(&locale, &cn, &en).to_owned())
        .collect()
}
fn patch_settings(m: &mut Monitor, patch: &Value) -> Result<(), String> {
    let mut obj = json!(m.settings);
    for (k, v) in patch.as_object().ok_or("无效的设置")? {
        if k == "devices" || k == "volume_levels" || obj.get(k).is_none() {
            return Err(format!("无效的配置项 {k}"));
        }
        obj[k] = v.clone();
    }
    let mut s: Settings = serde_json::from_value(obj).map_err(|e| e.to_string())?;
    s.interval = s.interval.clamp(5, 3600);
    s.threshold = s.threshold.clamp(0, 100);
    s.tray_low = s.tray_low.clamp(1, 100);
    if !s.remember_volumes {
        s.volume_levels.clear()
    }
    if !m.demo {
        s.configure_drivers();
    }
    m.settings = s;
    Ok(())
}
#[tauri::command]
fn settings(app: AppHandle, state: State<'_, Runtime>, patch: Value) -> Result<(), String> {
    let (demo, error) = {
        let mut m = state.guard();
        patch_settings(&mut m, &patch)?;
        m.persist(true);
        (m.demo, m.error.clone())
    };
    if !demo && (patch.get("hotkeys").is_some() || patch.get("shortcuts").is_some()) {
        platform::rebind(false)
    }
    if ["experimental", "ignored", "interval", "idle_minutes"]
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
        if obj.get(k).is_some() {
            obj[k] = v.clone();
        }
    }
    let mut p: batteryhub::monitor::Preference =
        serde_json::from_value(obj).map_err(|e| e.to_string())?;
    p.alias = p.alias.trim().chars().take(64).collect();
    p.caption = p.caption.trim().chars().take(4).collect();
    p.charge_limit = p.charge_limit.clamp(0, 100);
    p.threshold = p.threshold.map(|t| t.clamp(0, 100));
    *m.settings.edit(&key) = p;
    m.persist(true);
    let error = m.error.clone();
    drop(m);
    if patch.get("keep_connected").is_some() {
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
                "list" | "candidates" => return Ok(json!([])),
                "validate" | "preview" => {}
                _ => return Err("演示模式不访问硬件或写入配置".into()),
            }
        }
        let result = batteryhub::hid::custom::command(&action, data)?;
        if matches!(action.as_str(), "save" | "delete" | "toggle" | "read") {
            state.request();
            let _ = app.emit("changed", ());
        }
        Ok(result)
    })
    .await
}
fn endpoints(capture: bool) -> Value {
    json!(
        audio::endpoints(capture)
            .into_iter()
            .map(|e| json!({"id":e.id,"name":e.name,"selected":e.selected}))
            .collect::<Vec<_>>()
    )
}
#[tauri::command]
async fn sound(app: AppHandle, action: String, key: String, value: i32) -> Result<Value, String> {
    background(move || sound_blocking(app, action, key, value)).await
}
fn sound_blocking(
    app: AppHandle,
    action: String,
    key: String,
    value: i32,
) -> Result<Value, String> {
    let rt = app.state::<Runtime>();
    let media = {
        let m = rt.guard();
        if m.demo {
            return Err("演示模式不访问音频设备".into());
        }
        m.settings.media
    };
    let result = match action.as_str() {
        "list" => {
            let mut current = rt.track.lock().unwrap();
            *current = if media {
                audio::playing(current.as_ref())
            } else {
                None
            };
            let track=current.as_ref().map(|t|json!({"label":t.label,"source":t.source,"paused":t.paused,"art":t.art.as_deref()}));
            drop(current);
            let sessions = audio::sessions()
                .into_iter()
                .map(|s| json!({"name":s.name,"key":s.key,"volume":s.volume,"muted":s.muted}))
                .collect::<Vec<_>>();
            return Ok(
                json!({"sessions":sessions,"mic":audio::mic_muted(),"inputs":endpoints(true),"outputs":endpoints(false),"track":track}),
            );
        }
        "endpoint" => audio::choose_endpoint(&key),
        "mute" => audio::toggle_mute(&key),
        "volume" => audio::set_volume(&key, value.clamp(0, 100)),
        "media" if media => audio::control(&key),
        _ => return Err("音频操作不可用".into()),
    };
    Ok(json!(result))
}
#[tauri::command]
async fn action(app: AppHandle, name: String, data: Value) -> Result<Value, String> {
    background(move || action_blocking(app, name, data)).await
}
fn action_blocking(app: AppHandle, name: String, data: Value) -> Result<Value, String> {
    let rt = app.state::<Runtime>();
    let key = data["key"].as_str();
    let demo = rt.guard().demo;
    match name.as_str(){
            "refresh"|"exit"|"pin"|"open"|"settings"|"history"|"audio"=>tray_action(&app,&name),
            "inspect"=>reveal(&app,&format!("device:{}",key.ok_or("请选择设备")?)),
            "clear"=>{rt.guard().clear(key);present(&app);}
            "forget"=>{
                if !rt.guard().forget(key.ok_or("请选择设备")?){return Err("只能移除未连接的设备".into())}
                present(&app);
            }
            "sources"|"ids" if demo=>return Ok(json!([])),
            _ if demo=>return Err("此操作需要退出演示模式".into()),
            "startup"=>{platform::toggle_startup().map_err(|e|e.to_string())?;present(&app);}
            "sources"=>return Ok(json!(batteryhub::legacy::sources(Utc::now().timestamp())?.into_iter().map(|s|json!({"key":s.key,"count":s.count,"last_time":s.last_time,"last_percent":s.last_percent})).collect::<Vec<_>>())),
            "import"=>{
                let n=rt.guard().import(data["source"].as_str().ok_or("请选择原设备")?,key.ok_or("请选择设备")?)?;
                present(&app);
                return Ok(json!(n))
            }
            "headset"=>{
                batteryhub::headset::apply(key.ok_or("请选择设备")?,data["setting"].as_str().ok_or("缺少设置项")?,data["value"].as_i64().and_then(|v|v.try_into().ok()).ok_or("设置值无效")?)?;
                rt.request();
            }
            "ids"=>{
                let api=hidapi::HidApi::new().map_err(|e|e.to_string())?;
                let mut seen=std::collections::BTreeSet::new();
                return Ok(json!(api.device_list().filter(|d|seen.insert((d.vendor_id(),d.product_id()))).map(|d|json!({"name":d.product_string().unwrap_or("USB HID"),"vid":d.vendor_id(),"pid":d.product_id()})).collect::<Vec<_>>()))
            }
            "report"|"support"=>{
                let path=std::env::temp_dir().join("BatteryHub-Rust-dump.txt");
                std::fs::write(&path,batteryhub::diagnostics()).map_err(|e|e.to_string())?;
                if name=="report"{platform::open_report(&path)}else{platform::request_support(&path)}.map_err(|e|e.to_string())?;
            }
            "folder"=>{
                std::fs::create_dir_all(data_dir()).map_err(|e|e.to_string())?;
                std::process::Command::new(std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows 目录不可用")?).join("explorer.exe")).arg(data_dir()).spawn().map_err(|e|e.to_string())?;
            }
            "check"=>return Ok(json!(batteryhub::update::check()?.map(|u|json!({"version":u.version,"trusted":u.trusted()})))),
            "install"=>{
                let update=batteryhub::update::check()?.filter(|u|data["version"]==u.version).ok_or("版本已变化，请重新检查")?;
                update.install()?;
            }
            "downloads"=>batteryhub::update::open_downloads(),
            _=>return Err("未知操作".into()),
        }
    Ok(Value::Null)
}

pub fn run(demo: bool, tray: bool, launch_history: bool) -> io::Result<()> {
    if platform::active(demo, tray, launch_history) {
        return Ok(());
    }
    let m = Monitor::open(demo);
    if !demo {
        m.settings.configure_drivers()
    }
    let rt = Runtime {
        monitor: Mutex::new(m),
        refresh: AtomicU64::new(1),
        polling: AtomicBool::new(false),
        stopped: AtomicBool::new(false),
        idle: Mutex::default(),
        track: Mutex::default(),
        launch_history,
    };
    tauri::Builder::default()
        .manage(rt)
        .invoke_handler(tauri::generate_handler![
            snapshot, history, phrases, settings, device, action, sound, profiles
        ])
        .setup(move |app| {
            let main = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title(if demo {
                    "BatteryHub · 演示"
                } else {
                    "BatteryHub"
                })
                .decorations(false)
                .inner_size(1120., 758.)
                .min_inner_size(875., 590.)
                .center()
                .visible(false)
                .build()?;
            WebviewWindowBuilder::new(app, "hover", WebviewUrl::App("index.html#hover".into()))
                .title("BatteryHub · 电量")
                .inner_size(344., 166.)
                .resizable(false)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible(false)
                .focused(false)
                .build()?;
            let handle = app.handle();
            crate::shell_tray::setup(handle)?;
            platform::listen(handle.clone(), demo);
            present(handle);
            if !demo {
                for feed in [Feed::Lark, Feed::Custom, Feed::Standard] {
                    poller(handle.clone(), feed)
                }
                services(handle.clone());
            }
            if !tray {
                main.show()?;
            }
            Ok(())
        })
        .on_window_event(|win, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if win.label() == "hover" && win.state::<Runtime>().guard().settings.pinned {
                    tray_action(win.app_handle(), "pin");
                }
                let _ = win.hide();
            }
        })
        .build(tauri::generate_context!())
        .map_err(io::Error::other)?
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                let rt = app.state::<Runtime>();
                rt.stopped.store(true, Ordering::Release);
                rt.guard().close();
            }
        });
    Ok(())
}
