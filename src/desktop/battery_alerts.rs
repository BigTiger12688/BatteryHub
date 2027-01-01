//! Serialize battery alerts from all polling threads. A separate, non-activating
//! webview is created on demand and retired after a burst of alerts.
use super::{Runtime, alert_placement, game::quiet, language, reveal};
use batteryhub::{
    Device,
    alerts::{Alert, Severity, fully_charged, part_reading},
    localize::{component_name, translate},
    monitor::{Monitor, Settings, hardware_warning},
};
use serde_json::{Value, json};
use std::{
    sync::{
        Mutex,
        atomic::Ordering,
        mpsc::{self, Sender, SyncSender},
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const WINDOW: &str = "battery-alert";
const WIDTH: u32 = 376;

#[derive(Clone)]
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
            let part_name = component_name(locale, &device.kind, label);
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
            "theme_dark":settings.theme_dark, "theme_light":settings.theme_light,
            "motion":settings.motion,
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
        if !device.live() || !device.current_battery_report() || !settings.visible(device) {
            return false;
        }
        let pref = settings.devices.get(&device.key);
        match self.event {
            Alert::LikelyFull => settings.full && device.inferred_full && !fully_charged(device),
            Alert::Full => settings.full && fully_charged(device),
            Alert::ChargeLimit => {
                device.charging
                    && device.level.is_empty()
                    && !fully_charged(device)
                    && pref.is_some_and(|p| {
                        (1..100).contains(&p.charge_limit) && device.percent >= p.charge_limit
                    })
            }
            event => {
                if device.charging
                    || device.level == "Charging"
                    || device.inferred_full
                    || fully_charged(device)
                    || !settings.low_alerts
                    || pref.is_some_and(|p| p.levels == Some([0; 3]))
                {
                    return false;
                }
                let severity = device.low_severity(settings.display_levels(&device.key));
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

    fn current(&self, m: &Monitor) -> Option<Self> {
        let d = m.devices.iter().find(|d| d.key == self.key)?;
        let notice = self.refreshed(&m.settings, d)?;
        if self.event == Alert::Today {
            // The forecast can change or be cleared during a game.
            let now = if m.demo {
                m.updated
            } else {
                chrono::Utc::now().timestamp()
            };
            if hardware_warning(d) || !m.forecast(d, now).hours.is_some_and(|hours| hours <= 8.) {
                return None;
            }
        }
        Some(notice)
    }

    pub(super) fn sound_event(&self, m: &Monitor) -> Option<(&str, Alert)> {
        if self.preview {
            return None;
        }
        self.current(m)?;
        Some((&self.key, self.event))
    }

    pub(super) fn same_component(&self, other: &Self) -> bool {
        self.key == other.key && self.part == other.part
    }

    pub(super) fn device_key(&self) -> &str {
        &self.key
    }

    // Startup is a visual summary only. Reuse the standard eligibility
    // checks without changing discharge state or playing any extra sounds.
    pub(super) fn startup_low(
        m: &Monitor,
        locale: &str,
        now: std::time::Instant,
        first: impl Fn(&str) -> bool,
    ) -> Vec<(std::time::Instant, u8, Self)> {
        let s = &m.settings;
        let mut result = Vec::new();
        if !s.island.on_low || !s.low_alerts {
            return result;
        }
        for d in m
            .visible()
            .filter(|d| first(&d.key) && s.island.includes(&d.key))
        {
            for reading in d.current_batteries() {
                let event = match reading.low_severity(s.display_levels(&d.key)) {
                    Severity::Normal => continue,
                    Severity::Low => Alert::Low,
                    Severity::Critical => Alert::Critical,
                    Severity::Emergency => Alert::Emergency,
                };
                let part;
                let device = if let Some((_, cell)) = reading.component {
                    part = part_reading(d, cell);
                    &part
                } else {
                    d
                };
                let notice = Self::new(locale, s, device, event);
                if notice.still_applies(s, device) {
                    result.push((now, event.priority(), notice));
                }
            }
        }
        result
    }

    pub(super) fn island_priority(&self, s: &Settings) -> Option<u8> {
        let c = &s.island;
        let selected = match self.event {
            Alert::Emergency | Alert::Critical | Alert::Low => c.on_low,
            Alert::Full | Alert::LikelyFull | Alert::ChargeLimit => c.on_charge,
            _ => false,
        };
        (!self.preview && c.enabled && selected && c.includes(&self.key))
            .then(|| self.event.priority())
    }

    pub(super) fn island_reading(&self, m: &Monitor) -> Option<(Device, String, String)> {
        self.island_priority(&m.settings)?;
        let d = m.devices.iter().find(|d| d.key == self.key)?;
        let current = self.refreshed(&m.settings, d)?;
        let reading = if let Some(part) = &self.part {
            part_reading(d, d.batteries.iter().find(|cell| &cell.name == part)?)
        } else {
            d.clone()
        };
        Some((
            reading,
            current.card["name"].as_str()?.to_owned(),
            current.title,
        ))
    }

    fn native(self, app: &AppHandle) {
        if self.preview {
            return;
        }
        // A cold window may have timed out after the device was plugged
        // in, hidden or removed. Release the monitor before checking focus.
        let rt = app.state::<Runtime>();
        let current = self.current(&rt.guard());
        if let Some(notice) = current.and_then(|notice| defer(app, notice)) {
            crate::shell_tray::battery_notification(app, &notice.title, &notice.fallback);
        }
    }
}

pub(super) fn preview(app: &AppHandle, data: &Value) -> Result<(), String> {
    if quiet(app) {
        return Ok(());
    }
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
    deferred: Mutex<Vec<Notice>>,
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
    waiting.retain(|n| !n.preview && (new.preview || !n.same_component(&new)));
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
    notice: Notice,
    reply: Sender<Signal>,
    phase: Phase,
    height: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Loading,
    Presenting,
    Visible,
    Finished,
    Suppressed,
}

#[derive(Debug, PartialEq, Eq)]
enum Signal {
    Shown,
    Failed,
    Suppressed,
    Finished(bool),
}

impl Pending {
    fn suppress(&mut self) -> Option<Notice> {
        if matches!(self.phase, Phase::Finished | Phase::Suppressed) {
            return None;
        }
        self.phase = Phase::Suppressed;
        let _ = self.reply.send(Signal::Suppressed);
        Some(self.notice.clone())
    }

    fn finish(&mut self, open: bool) {
        if self.phase == Phase::Visible {
            self.phase = Phase::Finished;
            let _ = self.reply.send(Signal::Finished(open));
        }
    }

    fn dismiss(&mut self, preview_only: bool) {
        if preview_only && !self.notice.preview {
            return;
        }
        // A sample can still be loading when a real warning arrives. In
        // that case there won't be a visible card to send Finished for.
        if matches!(self.phase, Phase::Loading | Phase::Presenting) {
            let _ = self.suppress();
        } else {
            self.finish(false);
        }
    }

    fn revalidate(&mut self, m: &Monitor) {
        // A device may start charging, disconnect, or be muted while the
        // WebView is starting or the pointer is keeping this card open.
        if !self.notice.preview
            && !matches!(self.phase, Phase::Finished | Phase::Suppressed)
            && self.notice.current(m).is_none()
        {
            self.dismiss(false);
        }
    }

    fn presented(&mut self, shown: bool) {
        // A game or dismissal can interrupt the nested Windows message loop.
        if self.phase == Phase::Presenting {
            self.phase = if shown {
                Phase::Visible
            } else {
                Phase::Finished
            };
            let _ = self
                .reply
                .send(if shown { Signal::Shown } else { Signal::Failed });
        }
    }
}

fn move_to_quiet_queue(held: &mut Vec<Notice>, interrupted: Option<Notice>, waiting: Vec<Notice>) {
    // The card already on screen is oldest. A newer state of the same
    // component may have arrived just as the game started.
    let recent = std::mem::take(held);
    for notice in interrupted.into_iter().chain(waiting).chain(recent) {
        if !notice.preview {
            hold(held, notice);
        }
    }
}

fn suppress_pending(app: &AppHandle, expected: Option<u32>) {
    let queue = app.state::<Queue>();
    // Resume must see the entire hand-off or leave it to the normal display
    // worker. Never take cards out of the waiting queue and then drop them
    // because game mode changed in the middle of the move.
    let mut held = queue.deferred.lock().unwrap_or_else(|e| e.into_inner());
    if !app.state::<Runtime>().game_active.load(Ordering::Acquire) {
        return;
    }
    let display = app.state::<Display>();
    let interrupted = display
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .filter(|p| expected.is_none_or(|id| id == p.id))
        .and_then(Pending::suppress);
    let waiting = if expected.is_none() {
        std::mem::take(&mut *queue.waiting.lock().unwrap_or_else(|e| e.into_inner()))
    } else {
        Vec::new()
    };
    move_to_quiet_queue(&mut held, interrupted, waiting);
}

pub(super) fn suspend(app: &AppHandle) {
    if !app.state::<Runtime>().game_active.load(Ordering::Acquire) {
        return;
    }
    suppress_pending(app, None);
    crate::shell_tray::dismiss_notification(app);
}

fn defer(app: &AppHandle, notice: Notice) -> Option<Notice> {
    let rt = app.state::<Runtime>();
    if !quiet(app) {
        return Some(notice);
    }
    if notice.preview {
        return None;
    }
    let queue = app.state::<Queue>();
    let mut held = queue.deferred.lock().unwrap_or_else(|e| e.into_inner());
    if !rt.game_active.load(Ordering::Acquire) {
        return Some(notice);
    }
    // One entry per device component. Never overflow into a native balloon.
    hold(&mut held, notice);
    None
}

fn hold(held: &mut Vec<Notice>, notice: Notice) {
    // A late emergency must outrank a full backlog of less urgent cards.
    if let Some(overflow) = enqueue(held, notice)
        && held
            .last()
            .is_some_and(|last| priority(&overflow) < priority(last))
    {
        held.pop();
        let _ = enqueue(held, overflow);
    }
}

pub(super) fn resume(app: &AppHandle) {
    let queue = app.state::<Queue>();
    let rt = app.state::<Runtime>();
    let mut held = {
        let mut pending = queue.deferred.lock().unwrap_or_else(|e| e.into_inner());
        if rt.game_active.load(Ordering::Acquire) {
            return;
        }
        std::mem::take(&mut *pending)
    };
    // Revalidate the most urgent notification using current readings. Don't
    // replay an entire session's alerts, or a warning for a removed device.
    let m = rt.guard();
    let next = held.drain(..).find_map(|n| n.current(&m));
    drop(m);
    if let Some(n) = next {
        submit(app, n);
    }
}

// Only new monitor events may make a sound. A deferred card shown after
// the game, a retry, a native fallback and a sample must not replay it.
pub(super) fn play_new(app: &AppHandle, notices: &[Notice]) {
    if notices.is_empty() {
        return;
    }
    let game = quiet(app);
    if game || alert_placement::allowed() {
        super::sounds::on_alerts(app, notices, game);
    }
}
pub(super) fn submit(app: &AppHandle, notice: Notice) {
    let Some(notice) = defer(app, notice) else {
        return;
    };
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
    let mut guard = display.0.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(current) = guard.as_mut() {
        current.dismiss(preview_only);
    }
}

// Alt+F4 also reaches this host. A native dismissal may race a new sample,
// so keep the same card identity check as the normal React close button.
pub(super) fn close_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window(WINDOW) else {
        close_current(app, false);
        return;
    };
    let id = {
        let display = app.state::<Display>();
        let mut guard = display.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(pending) = guard.as_mut() else {
            return;
        };
        if pending.phase != Phase::Visible {
            pending.dismiss(false);
            return;
        }
        pending.id
    };
    super::window_lifecycle::exit(&window, move |window| {
        let display = window.state::<Display>();
        let mut guard = display.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(current) = guard.as_mut().filter(|p| p.id == id) {
            current.finish(false);
        }
    });
}

// Always acquire the monitor before the display lock, as in take(). The
// worker hides the window outside both locks after receiving the signal.
pub(super) fn revalidate(app: &AppHandle, m: &Monitor) {
    if let Some(display) = app.try_state::<Display>()
        && let Some(current) = display.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
    {
        current.revalidate(m);
    }
}

pub(super) fn display_changed(app: &AppHandle) {
    let display = app.state::<Display>();
    let height = display
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|p| p.phase == Phase::Visible)
        .map(|p| p.height);
    if let Some(height) = height
        && let Some(window) = app.get_webview_window(WINDOW)
    {
        alert_placement::place(&window, WIDTH, height, false);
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
        return pending.notice.card.clone();
    }
    if id != pending.id {
        return Value::Null;
    }
    match name.as_str() {
        "show" if pending.phase == Phase::Loading => {
            pending.height = height;
            pending.phase = Phase::Presenting;
            drop(guard);
            super::window_lifecycle::cancel_exit(WINDOW);
            // A synchronous window call may re-enter an event handler. Check
            // permission on both sides and never hold Display across Win32.
            if quiet(window.app_handle()) {
                suppress_pending(window.app_handle(), Some(id));
            }
            let presenting = display
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(|p| p.id == id && p.phase == Phase::Presenting);
            if !presenting {
                return Value::Null;
            }
            let shown = (90..=300).contains(&height)
                && alert_placement::place(&window, WIDTH, height, true);
            if quiet(window.app_handle()) {
                suppress_pending(window.app_handle(), Some(id));
            }
            let mut guard = display.0.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(current) = guard.as_mut().filter(|p| p.id == id) {
                current.presented(shown);
            }
        }
        "close" | "open" => {
            pending.finish(name == "open");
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
    // Close the gap between removing a queued card and publishing it as
    // pending. After publication, present() validates subsequent changes.
    let rt = (!notice.preview).then(|| app.state::<Runtime>());
    let monitor = rt.as_ref().map(|r| r.guard());
    if let Some(m) = &monitor {
        let Some(updated) = notice.current(m) else {
            return false;
        };
        notice = updated;
    }
    notice.card["id"] = id.into();
    *state.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pending {
        id,
        notice,
        reply: tx,
        phase: Phase::Loading,
        height: 0,
    });
    drop(monitor);
    let win = window(app).ok();
    let shown =
        win.is_some() && matches!(rx.recv_timeout(Duration::from_secs(8)), Ok(Signal::Shown));
    let open = shown
        && matches!(
            rx.recv_timeout(Duration::from_secs(40)),
            Ok(Signal::Finished(true))
        );
    let Some(pending) = state.0.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return false;
    };
    let notice = pending.notice;
    if let Some(w) = win
        && (!shown || !alert_placement::hide(&w))
    {
        let _ = w.destroy();
    }
    if pending.phase == Phase::Suppressed {
        return false;
    } else if !shown {
        notice.native(app);
    } else if open && !notice.preview && !quiet(app) {
        reveal(app, &format!("device:{}", notice.key));
    }
    shown
}

fn next_valid(waiting: &mut Vec<Notice>, m: &Monitor) -> Option<Notice> {
    while !waiting.is_empty() {
        let notice = waiting.remove(0);
        if notice.preview {
            return Some(notice);
        }
        if let Some(current) = notice.current(m) {
            // Only coalesce lower-priority cards from this same snapshot.
            // Never erase a newer emergency arriving after validation.
            waiting.retain(|n| n.key != current.key);
            return Some(current);
        }
    }
    None
}

fn take(app: &AppHandle) -> Option<Notice> {
    let rt = app.state::<Runtime>();
    let queue = app.state::<Queue>();
    let m = rt.guard();
    let mut waiting = queue.waiting.lock().unwrap_or_else(|e| e.into_inner());
    next_valid(&mut waiting, &m)
}

pub(super) fn start(app: &AppHandle) {
    let (wake, rx) = mpsc::sync_channel(1);
    app.manage(Queue {
        waiting: Mutex::default(),
        deferred: Mutex::default(),
        wake,
    });
    app.manage(Display::default());
    let app = app.clone();
    thread::spawn(move || {
        let mut id = 0u32;
        while rx.recv().is_ok() {
            loop {
                while let Some(notice) = take(&app) {
                    let rt = app.state::<Runtime>();
                    if rt.stopped.load(std::sync::atomic::Ordering::Acquire) {
                        return;
                    }
                    let Some(notice) = defer(&app, notice) else {
                        continue;
                    };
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

    fn pending_card(event: Alert, phase: Phase) -> (Pending, mpsc::Receiver<Signal>) {
        let (reply, rx) = mpsc::channel();
        let notice = Notice::new("en", &Settings::default(), &Device::default(), event);
        (
            Pending {
                id: 1,
                notice,
                phase,
                reply,
                height: 170,
            },
            rx,
        )
    }

    #[test]
    fn charging_removal_and_mute_withdraw_stale_cards_but_not_previews() {
        for phase in [Phase::Loading, Phase::Presenting, Phase::Visible] {
            for scenario in 0..4 {
                let mut m = Monitor::default();
                let d = Device {
                    key: "radio".into(),
                    connected: true,
                    percent: 14,
                    ..Default::default()
                };
                let (mut p, rx) = pending_card(Alert::Low, phase);
                p.notice = Notice::new("en", &m.settings, &d, Alert::Low);
                m.devices.push(d);
                assert_eq!(p.notice.sound_event(&m), Some(("radio", Alert::Low)));
                p.revalidate(&m);
                m.devices[0].percent = 13;
                p.revalidate(&m);
                assert_eq!(p.phase, phase);
                assert!(rx.try_recv().is_err());
                match scenario {
                    0 => m.devices[0].charging = true,
                    1 => m.devices.clear(),
                    2 => m.settings.edit("radio").hidden = true,
                    _ => m.settings.low_alerts = false,
                }
                p.notice.preview = true;
                p.revalidate(&m);
                assert_eq!(p.phase, phase);
                p.notice.preview = false;
                assert!(p.notice.sound_event(&m).is_none());
                p.revalidate(&m);
                p.presented(true);
                p.revalidate(&m);
                let expected = if phase == Phase::Visible {
                    Signal::Finished(false)
                } else {
                    Signal::Suppressed
                };
                assert_eq!(rx.try_recv().unwrap(), expected);
                assert!(rx.try_recv().is_err());
            }
        }
    }

    #[test]
    fn real_alert_dismisses_a_preview_even_before_the_webview_is_ready() {
        for phase in [Phase::Loading, Phase::Presenting, Phase::Visible] {
            let (mut p, rx) = pending_card(Alert::Low, phase);
            p.dismiss(true);
            assert_eq!(p.phase, phase);
            assert!(rx.try_recv().is_err());
            p.notice.preview = true;
            p.dismiss(true);
            p.presented(true);
            p.dismiss(false);
            let expected = if phase == Phase::Visible {
                Signal::Finished(false)
            } else {
                Signal::Suppressed
            };
            assert_eq!(rx.try_recv().unwrap(), expected);
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn entering_game_interrupts_loading_presenting_and_visible_cards_once() {
        for phase in [Phase::Loading, Phase::Presenting, Phase::Visible] {
            let (mut p, rx) = pending_card(Alert::Low, phase);
            assert_eq!(p.suppress().unwrap().event, Alert::Low);
            assert_eq!(p.phase, Phase::Suppressed);
            assert!(p.suppress().is_none());
            // A late WebView reply may neither trigger a native fallback nor
            // open the device page after the game has begun.
            p.presented(true);
            p.presented(false);
            p.finish(true);
            assert_eq!(rx.try_recv().unwrap(), Signal::Suppressed);
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn game_mode_silences_both_emergencies_and_samples() {
        for preview in [false, true] {
            let (mut p, rx) = pending_card(Alert::Emergency, Phase::Presenting);
            p.notice.preview = preview;
            assert_eq!(p.suppress().unwrap().preview, preview);
            p.presented(true);
            p.finish(true);
            assert_eq!(rx.try_recv().unwrap(), Signal::Suppressed);
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn entering_game_keeps_the_newest_state_without_replaying_samples() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        let d = &mut m.devices[0];
        d.percent = 2;
        d.batteries.clear();
        d.charging = false;
        let notice = |event| Notice::new("en", &m.settings, d, event);
        let mut preview = notice(Alert::Full);
        preview.preview = true;
        let mut held = vec![notice(Alert::Emergency)];
        move_to_quiet_queue(
            &mut held,
            Some(notice(Alert::Low)),
            vec![notice(Alert::Critical), preview],
        );
        assert_eq!(held.len(), 1);
        assert_eq!(next_valid(&mut held, &m).unwrap().event, Alert::Emergency);
        assert!(held.is_empty());
    }

    #[test]
    fn game_backlog_keeps_the_most_urgent_valid_warning_on_resume() {
        let mut m = Monitor::default();
        m.devices = batteryhub::demo();
        let mut held = Vec::new();
        for i in 0..32 {
            let d = Device {
                key: format!("missing:{i}"),
                percent: 15,
                ..Device::default()
            };
            hold(&mut held, Notice::new("en", &m.settings, &d, Alert::Low));
        }
        m.devices[0].percent = 7;
        m.devices[1].percent = 2;
        m.devices[1].charging = false;
        m.devices[1].batteries.clear();
        hold(
            &mut held,
            Notice::new("en", &m.settings, &m.devices[0], Alert::Critical),
        );
        hold(
            &mut held,
            Notice::new("en", &m.settings, &m.devices[1], Alert::Emergency),
        );
        assert_eq!(held.len(), 32);
        assert_eq!(held[0].event, Alert::Emergency);
        assert!(held[0].current(&m).is_some());
        m.devices[1].charging = true;
        assert_eq!(
            held.iter().find_map(|n| n.current(&m)).unwrap().event,
            Alert::Critical
        );
        m.devices[0].connected = false;
        assert!(held.iter().find_map(|n| n.current(&m)).is_none());
    }

    #[test]
    fn a_deferred_runtime_alert_requires_a_current_forecast() {
        let mut m = Monitor::default();
        m.settings.warn_today = true;
        m.devices = batteryhub::demo();
        let notice = Notice::new("en", &m.settings, &m.devices[0], Alert::Today);
        assert!(notice.still_applies(&m.settings, &m.devices[0]));
        assert!(notice.current(&m).is_none());
    }

    #[test]
    fn game_mode_interrupts_every_kind_of_notification() {
        for event in [
            Alert::Low,
            Alert::Critical,
            Alert::Emergency,
            Alert::Today,
            Alert::Full,
            Alert::LikelyFull,
            Alert::ChargeLimit,
        ] {
            let (mut p, rx) = pending_card(event, Phase::Visible);
            assert_eq!(p.suppress().unwrap().event, event);
            assert_eq!(rx.try_recv().unwrap(), Signal::Suppressed);
        }
    }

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
    fn queued_hardware_warning_does_not_outlive_a_charge_or_an_unavailable_sample() {
        let s = Settings {
            low_alerts: true,
            ..Default::default()
        };
        let low = Device {
            key: "sample".into(),
            low_signal: true,
            percent: 42,
            ..Default::default()
        };
        let n = Notice::new("en", &s, &low, Alert::Low);
        assert!(n.refreshed(&s, &low).is_some());
        for d in [
            Device {
                level: "Charging".into(),
                ..low.clone()
            },
            Device {
                inferred_full: true,
                ..low.clone()
            },
            Device {
                poll_deferred: true,
                ..low.clone()
            },
            Device {
                inventory_incomplete: true,
                ..low.clone()
            },
            Device {
                replayed: true,
                ..low.clone()
            },
        ] {
            assert!(n.refreshed(&s, &d).is_none(), "{d:?}");
        }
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
        assert_eq!(n.card["name"], "Earbuds · Right ear");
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
        let mut m = Monitor::default();
        m.devices.push(d);
        let winner = next_valid(&mut waiting, &m).unwrap();
        assert_eq!(winner.part.as_deref(), Some("TX2"));
        assert!(waiting.is_empty());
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
        settings
            .edit(&d.key)
            .normal_event_tones
            .insert("charge_limit".into(), "pulse".into());
        settings
            .edit(&d.key)
            .normal_event_tones
            .insert("low".into(), "glass".into());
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
        assert_eq!(notice.key, d.key);
        assert_eq!(
            settings.alert_sound(&notice.key, notice.event, false),
            Some(("pulse", 35))
        );
        d.batteries[0].percent = 19;
        let (left, event) = poll(&d).unwrap();
        let low = Notice::new("en", &settings, &left, event);
        assert_eq!(low.key, d.key);
        assert_eq!(low.part.as_deref(), Some("Left"));
        assert_eq!(low.event, Alert::Low);
        assert_eq!(
            settings.alert_sound(&low.key, low.event, false),
            Some(("glass", 35))
        );
        assert_eq!(refreshed.card["percent"], 100);
        assert_eq!(refreshed.card["name"], "Earbuds · Right ear");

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
