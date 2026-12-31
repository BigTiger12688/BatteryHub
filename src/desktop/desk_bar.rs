//! Independent per-device taskbar children. A dedicated event loop owns all
//! native badges so neither Explorer nor drawing can block the WebView thread.
mod foreground;
mod island;
mod overlay;
mod placement;
mod screens;
mod shortcuts;
pub(super) use shortcuts::GameKeyEdge;
mod window;
use super::{Runtime, game, reveal};
use crate::shell_tray::{BadgeHover, dock::Badge, on_badge};
use batteryhub::monitor::DockPosition;
use placement::{Place, Target};
use screens::{Bounds, Screen};
use std::{
    collections::{BTreeMap, BTreeSet},
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use window::Window;
use windows_sys::Win32::{
    Foundation::POINT,
    System::Threading::GetCurrentThreadId,
    UI::{
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON},
        WindowsAndMessaging::*,
    },
};

// All desktop surfaces share this GUI thread. Only restore a held quick
// list after another BatteryHub topmost surface has been raised.
thread_local! {
    static LAST_RAISED: std::cell::Cell<windows_sys::Win32::Foundation::HWND> =
        const { std::cell::Cell::new(null_mut()) };
}

#[derive(Default)]
pub(super) struct Bar {
    hud: overlay::Shared,
    game_chord: AtomicU32,
    quick: Mutex<Option<island::quick::Request>>,
    shortcuts: Mutex<BTreeMap<&'static str, &'static str>>,
    island_links: Mutex<IslandReports>,
    island_web: island::web::Bridge,
    island_notices: Mutex<Vec<(Instant, u8, super::battery_alerts::Notice)>>,
    thread: AtomicU32,
    buttons: Mutex<ButtonScan>,
    status: Mutex<BTreeMap<String, Status>>,
}

// Publish the usable area and its DPI, not the dimensions of the old
// artwork. A larger draft can use more space while respecting Explorer.
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Surface {
    dpi: u32,
    width: i32,
    height: i32,
}

#[derive(Clone, PartialEq, Eq, serde::Serialize)]
pub(super) struct Status {
    surface: Surface,
    display: usize,
    floating: bool,
    temporary: bool,
    position: DockPosition,
}

impl Bar {
    pub(super) fn shortcut_status(&self) -> serde_json::Value {
        serde_json::json!(*self.shortcuts.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(super) fn game_status(&self) -> serde_json::Value {
        self.hud.status()
    }

    pub(super) fn status(&self) -> BTreeMap<String, Status> {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    // Report the actual parent, including the space/host fallback. Do not
    // overwrite the user's intended position when a display goes away.
    fn publish(&self, app: &AppHandle, desktop: &Desktop) {
        let next = desktop
            .entries
            .iter()
            .filter_map(|(key, entry)| {
                let actual = &entry.placement.saved.monitor;
                let index = desktop.screens.iter().position(|s| &s.id == actual)?;
                let screen = &desktop.screens[index];
                let floating = entry.win.parent == 0;
                let temporary = (floating && !entry.item.floating)
                    || entry
                        .item
                        .anchor
                        .as_ref()
                        .is_some_and(|p| !screen.matches(&p.monitor));
                Some((
                    key.clone(),
                    Status {
                        display: screen.number(index),
                        surface: Surface::for_screen(screen, floating),
                        floating,
                        temporary,
                        position: entry.placement.saved.clone(),
                    },
                ))
            })
            .collect();
        let mut status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if *status != next {
            *status = next;
            drop(status);
            let _ = app.emit_to("main", "changed", ());
        }
    }
}

#[derive(Clone)]
struct Item {
    key: String,
    title: String,
    badge: Badge,
    anchor: Option<DockPosition>,
    floating: bool,
    // Automatic badges pack backwards from the notification edge.
    auto: Option<(i32, u8)>,
}

impl Item {
    fn priority(
        &self,
        old: Option<(&Item, usize, &Place)>,
        screens: &[Screen],
        buttons: &[(isize, Bounds)],
    ) -> (bool, bool, bool, usize, bool) {
        // A badge temporarily displaced from another display cannot take
        // the slot of a resident. Place edited badges after unchanged ones
        // so enlarging one canvas only moves that badge.
        let missing = self
            .anchor
            .as_ref()
            .is_some_and(|a| !screens.iter().any(|s| s.matches(&a.monitor)));
        let order = old
            .filter(|(previous, _, _)| {
                previous.anchor == self.anchor
                    && previous.floating == self.floating
                    && previous.badge.size(96, 1024) == self.badge.size(96, 1024)
            })
            .map_or(usize::MAX, |(_, order, _)| order);
        let displaced =
            !self.floating && old.is_some_and(|(_, _, place)| place.displaced(screens, buttons));
        (
            missing,
            order == usize::MAX,
            displaced,
            order,
            self.anchor.is_none(),
        )
    }
}

// A saved position also selects the monitor. It is not a manual override:
// the user can temporarily enable auto-arrange and later restore that position.
fn arrangement(
    global: bool,
    pref: Option<&batteryhub::monitor::Preference>,
    gap: u8,
) -> Option<(i32, u8)> {
    (pref.and_then(|p| p.dock_auto).unwrap_or(global) && !pref.is_some_and(|p| p.dock_floating))
        .then_some((pref.map_or(0, |p| p.order), gap))
}

fn items(app: &AppHandle) -> Vec<Item> {
    let rt = app.state::<Runtime>();
    let m = rt.guard();
    let s = &m.settings;
    if game::hide_all_outputs(&rt, s) || rt.stopped.load(Ordering::Acquire) {
        return vec![];
    }
    let tags = crate::shell_tray::dock::device_tags(m.visible(), s);
    m.visible()
        .filter(|d| s.on_taskbar(d))
        .map(|d| {
            let pref = s.devices.get(&d.key);
            Item {
                key: d.key.clone(),
                title: format!("BatteryHub · {}", s.name(d)),
                badge: Badge::from_monitor(d, &m).tagged(tags.get(&d.key).map(String::as_str)),
                anchor: pref.and_then(|p| p.dock_position.clone()),
                floating: pref.is_some_and(|p| p.dock_floating),
                auto: arrangement(s.dock_auto, pref, s.dock_gap),
            }
        })
        .collect()
}

#[tauri::command]
pub(super) fn taskbars() -> Vec<serde_json::Value> {
    screens::list(false)
        .into_iter()
        .enumerate()
        .map(|(index, s)| {
            serde_json::json!({
                "monitor": s.id,
                "name": s.name,
                "number": s.number(index),
                "primary": s.primary,
                "available": s.host.is_some(),
                "edge": s.edge(),
                "left": s.area.x,
                "top": s.area.y,
                "dpi": s.dpi,
                "workWidth": s.work.w,
                "workHeight": s.work.h,
                "width": s.area.w,
                "height": s.area.h
            })
        })
        .collect()
}

#[tauri::command]
pub(super) fn quick_viewport(window: tauri::WebviewWindow) -> Option<serde_json::Value> {
    if window.label() != "quick" {
        return None;
    }
    island::quick::viewport(window.app_handle())
}

#[tauri::command]
pub(super) fn quick_ready(window: tauri::WebviewWindow, ticket: u32, width: u32, height: u32) {
    if window.label() == "quick" {
        island::quick::present(&window, ticket, width, height);
    }
}

#[tauri::command]
pub(super) fn island_input(
    window: tauri::WebviewWindow,
    action: String,
    ticket: u32,
    key: Option<String>,
) {
    if window.label() == "island" {
        island::web::input(&window, action, ticket, key);
    }
}

#[tauri::command]
pub(super) fn island_model(
    state: tauri::State<'_, Runtime>,
    stage: String,
) -> Option<serde_json::Value> {
    let view = {
        let m = state.guard();
        crate::shell_tray::island::Content::capture(&m, &super::language(&m.settings))
    };
    let g = island::preview_geometry(&view, 96)?;
    Some(view.web_frame(&g, &stage, 0, None, true))
}

#[tauri::command]
pub(super) async fn preview_island(
    state: tauri::State<'_, Runtime>,
    dpi: u32,
    stage: String,
) -> Result<tauri::ipc::Response, String> {
    let view = {
        let m = state.guard();
        crate::shell_tray::island::Content::capture(&m, &super::language(&m.settings))
    };
    let data = tauri::async_runtime::spawn_blocking(move || island::preview(&view, dpi, &stage))
        .await
        .map_err(|e| e.to_string())?
        .ok_or("图标预览失败")?;
    Ok(tauri::ipc::Response::new(data))
}

#[tauri::command]
pub(super) async fn game_bar_widget(
    app: AppHandle,
    action: String,
) -> Result<overlay::game_bar::WidgetState, String> {
    let open = match action.as_str() {
        "open" => Some(false),
        "open-strip" => Some(true),
        _ => None,
    };
    let state = tauri::async_runtime::spawn_blocking(move || overlay::game_bar::manage(&action))
        .await
        .map_err(|_| "unavailable")??;
    if let Some(strip) = open {
        app.state::<Bar>().hud.open_widget(strip);
        sync(&app);
    }
    Ok(state)
}

#[tauri::command]
pub(super) fn game_overlay_action(app: AppHandle, action: String) -> Result<(), String> {
    app.state::<Bar>().hud.request(&action)?;
    sync(&app);
    Ok(())
}

#[tauri::command]
pub(super) async fn preview_game_overlay(
    state: tauri::State<'_, Runtime>,
    dpi: u32,
    width: u32,
    severity: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    use batteryhub::alerts::Severity;
    let signal = match severity.as_deref() {
        None => None,
        Some("low") => Some(Severity::Low),
        Some("critical") => Some(Severity::Critical),
        Some("emergency") => Some(Severity::Emergency),
        _ => return Err("invalid overlay severity".into()),
    };
    let (config, badges) = {
        let m = state.guard();
        let badges = if signal.is_some() {
            vec![]
        } else {
            overlay::badges(&m)
        };
        (m.settings.game_overlay.clone(), badges)
    };
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        overlay::preview(config, badges, dpi, width, signal)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

const WAKE: u32 = WM_APP + 81;
const DISPLAYS_CHANGED: u32 = WM_APP + 82;
const RETRY_SHORTCUTS: u32 = WM_APP + 83;
const METRICS_CHANGED: u32 = WM_APP + 84;
const FOREGROUND_CHANGED: u32 = WM_APP + 85;
const GAME_CHORD: u32 = WM_APP + 86;
const ISLAND_INPUT: u32 = WM_APP + 87;

// A per-window DPI change is sent directly to the window procedure. It may
// never appear in PeekMessage, and the hidden controller may be on another
// monitor. Defer work until after SetWindowPos finishes, without forwarding
// the borrowed suggested RECT. The controller coalesces topology broadcasts.
fn defer_metrics(message: u32) -> bool {
    if !matches!(message, WM_DPICHANGED | WM_DPICHANGED_AFTERPARENT) {
        return false;
    }
    // SAFETY: the owner thread already has a message queue. No pointers.
    unsafe { PostThreadMessageW(GetCurrentThreadId(), METRICS_CHANGED, 0, 0) != 0 }
}

#[tauri::command]
pub(super) fn suggest_shortcut(
    window: tauri::WebviewWindow,
    candidates: Vec<String>,
) -> Option<String> {
    let rt = window.state::<Runtime>();
    let m = rt.guard();
    if window.label() != "main" || m.demo || !m.settings.shortcuts_enabled {
        return None;
    }
    drop(m);
    shortcuts::available_default(candidates)
}

#[tauri::command]
pub(super) fn retry_shortcuts(app: AppHandle) {
    sync(&app);
    post(&app.state::<Bar>(), RETRY_SHORTCUTS);
}

fn wake(bar: &Bar) {
    post(bar, WAKE);
}

#[derive(Default)]
struct IslandReports {
    history: crate::shell_tray::island::LinkHistory,
    deferred: BTreeSet<String>,
    resolved: BTreeSet<String>,
}

impl Bar {
    // The monitor deliberately preserves a saved offline row when an initial
    // query was deferred. Track only those explicit placeholders, not every
    // offline device, until a real report or an inventory confirms absence.
    pub(super) fn note_inventory(
        &self,
        feed: super::Feed,
        batch: super::Batch,
        first: bool,
        rows: &[batteryhub::Device],
    ) {
        let mut reports = self.island_links.lock().unwrap_or_else(|e| e.into_inner());
        let deferred =
            |d: &batteryhub::Device| d.inventory_incomplete || d.replayed || d.poll_deferred;
        let before = reports.resolved.len();
        if first {
            reports
                .deferred
                .extend(rows.iter().filter(|d| deferred(d)).map(|d| d.key.clone()));
        } else if !reports.deferred.is_empty() {
            let IslandReports {
                deferred: waiting,
                resolved,
                ..
            } = &mut *reports;
            waiting.retain(|key| {
                if let Some(d) = rows.iter().find(|d| d.key == *key) {
                    if deferred(d) {
                        return true;
                    }
                    resolved.insert(key.clone());
                    return false;
                }
                batch != super::Batch::Inventory || super::Feed::of(key) != feed
            });
        }
        // An empty inventory still advances startup. A desktop wake suffices,
        // without rebuilding all tray icons or updating the main WebView.
        if first || reports.resolved.len() != before {
            wake(self);
        }
    }
}

// Called under the monitor lock, before another feed can replace this reading.
pub(super) fn record_island_links(app: &AppHandle, rt: &Runtime, m: &batteryhub::monitor::Monitor) {
    let bar = app.state::<Bar>();
    let mut reports = bar.island_links.lock().unwrap_or_else(|e| e.into_inner());
    let c = &m.settings.island;
    if !(c.on_connect || c.on_sleep || c.on_charge)
        || batteryhub::screen::paused()
        || game::hide_all_outputs(rt, &m.settings)
    {
        reports.history = Default::default();
        return;
    }
    let waiting = rt.initial_feeds.load(Ordering::Acquire);
    let IslandReports {
        history, deferred, ..
    } = &mut *reports;
    history.record(m, Instant::now(), |key| {
        (waiting != 0 && waiting & super::feed_bit(super::Feed::of(key)) != 0)
            || deferred.contains(key)
    });
}

pub(super) fn notify_island(
    app: &AppHandle,
    settings: &batteryhub::monitor::Settings,
    notices: &[super::battery_alerts::Notice],
) {
    let bar = app.state::<Bar>();
    if stage_notices(&bar, settings, notices, Instant::now()) {
        wake(&bar);
    }
}

fn stage_notices(
    bar: &Bar,
    settings: &batteryhub::monitor::Settings,
    notices: &[super::battery_alerts::Notice],
    now: Instant,
) -> bool {
    let mut slot = bar.island_notices.lock().unwrap_or_else(|e| e.into_inner());
    let lifespan = Duration::from_secs(u64::from(settings.island.duration_sec));
    slot.retain(|(at, _, _)| *at + lifespan > now);
    let mut added = false;
    for n in notices {
        if let Some(priority) = n.island_priority(settings) {
            // Several feeds can publish before the desktop thread runs.
            // Only replace a notice for the same device and component.
            slot.retain(|(_, _, old)| !old.same_component(n));
            slot.push((now, priority, n.clone()));
            added = true;
        }
    }
    added
}

pub(super) fn display_changed(app: &AppHandle, reset: bool) {
    post(
        &app.state::<Bar>(),
        if reset {
            DISPLAYS_CHANGED
        } else {
            METRICS_CHANGED
        },
    );
}

fn post(bar: &Bar, message: u32) {
    let id = bar.thread.load(Ordering::Acquire);
    if id != 0 && id != u32::MAX {
        // SAFETY: simple wake-up. No borrowed data crosses threads.
        unsafe {
            PostThreadMessageW(id, message, 0, 0);
        }
    }
}

pub(super) fn sync(app: &AppHandle) {
    let bar = app.state::<Bar>();
    if bar.thread.load(Ordering::Acquire) != 0 {
        wake(&bar);
        return;
    }
    if (items(app).is_empty() && !bar.hud.needed(app) && {
        let rt = app.state::<Runtime>();
        let m = rt.guard();
        !m.settings.island.enabled
            && (!m.settings.shortcuts_enabled || !m.settings.shortcuts.configured())
            && m.settings.game_mode != "auto"
    }) || bar
        .thread
        .compare_exchange(0, u32::MAX, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let handle = app.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("taskbar-devices".into())
        .spawn(move || run(handle))
    {
        bar.thread.store(0, Ordering::Release);
        let _ = app.emit_to("main", "notice", e.to_string());
    }
}

// A display mode change can move an existing HWND without replacing it.
// Allow only one UIA call at a time and never publish its previous layout.
#[derive(Default)]
enum ButtonScan {
    #[default]
    Idle,
    Reading,
    Obsolete,
    Ready(screens::ButtonAreas),
}

impl ButtonScan {
    fn collect(&mut self, changed: bool, areas: &mut Vec<(isize, Bounds)>) {
        if changed {
            areas.clear();
            *self = match self {
                Self::Reading | Self::Obsolete => Self::Obsolete,
                _ => Self::Idle,
            };
        } else if let Self::Ready(result) = self {
            // UI Automation can fail for one monitor while another updates.
            // Keep the last known controls only until that host reports again
            // or a topology change makes its physical coordinates obsolete.
            for (host, cells) in std::mem::take(result) {
                areas.retain(|(id, _)| *id != host);
                areas.extend(cells.into_iter().map(|r| (host, r)));
            }
            *self = Self::Idle;
        }
    }

    fn start(&mut self) -> bool {
        if !matches!(self, Self::Idle) {
            return false;
        }
        *self = Self::Reading;
        true
    }

    fn finish(&mut self, result: screens::ButtonAreas) {
        *self = if matches!(self, Self::Reading) {
            Self::Ready(result)
        } else {
            Self::Idle
        };
    }
}

fn refresh_buttons(app: &AppHandle, screens: &[Screen]) -> bool {
    let hosts: Vec<_> = screens
        .iter()
        .filter_map(|s| s.host.as_ref().map(|h| h.hwnd))
        .collect();
    if hosts.is_empty() {
        return true;
    }
    if !app
        .state::<Bar>()
        .buttons
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .start()
    {
        return false;
    }
    // UIA providers may synchronously contact a taskbar child. Never wait on
    // the window thread, even if the accessibility service is unresponsive.
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let result = std::panic::catch_unwind(|| screens::buttons(&hosts)).unwrap_or_default();
        let bar = app.state::<Bar>();
        bar.buttons
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .finish(result);
        wake(&bar);
    });
    true
}

struct Entry {
    win: Window,
    item: Item,
    placement: Place,
    // First successful automatic dock, kept in memory only. Temporary
    // collisions and desktop fallbacks must not redefine this position.
    home: Option<DockPosition>,
    order: usize,
}

struct Drag {
    locked: bool,
    key: String,
    origin: POINT,
    source: Bounds,
    dpi: u32,
    ghost: Option<Window>,
}

impl Drag {
    fn blocked_motion(&self, pt: POINT) -> bool {
        self.locked && self.moved(pt)
    }

    fn moved(&self, pt: POINT) -> bool {
        let threshold = (4 * self.dpi + 48) / 96;
        self.ghost.is_some()
            || pt
                .x
                .abs_diff(self.origin.x)
                .max(pt.y.abs_diff(self.origin.y))
                >= threshold
    }

    // Keep the original grab point under the cursor across monitors. The
    // preview is allowed to cross taskbar buttons and neighbouring devices.
    fn preview(&self, pt: POINT, dpi: u32) -> Bounds {
        let scale = |n: i32| (n * dpi as i32 + self.dpi as i32 / 2) / self.dpi as i32;
        Bounds {
            x: pt.x - scale(self.origin.x - self.source.x),
            y: pt.y - scale(self.origin.y - self.source.y),
            w: scale(self.source.w).max(1),
            h: scale(self.source.h).max(1),
        }
    }

    fn drop_point(&self, pt: POINT) -> (POINT, f64, f64) {
        (
            pt,
            f64::from(self.origin.x - self.source.x) / f64::from(self.source.w),
            f64::from(self.origin.y - self.source.y) / f64::from(self.source.h),
        )
    }
}

// The drag deliberately freezes layout. Never write a preference for an old
// monitor when a display switch and button-up arrive in the same burst.
fn same_drop_target(old: &Screen, current: &Screen) -> bool {
    old.id == current.id
        && old.area == current.area
        && old.work == current.work
        && old.dpi == current.dpi
        && old.host.as_ref().map(|h| (h.hwnd, h.area))
            == current.host.as_ref().map(|h| (h.hwnd, h.area))
}

// The GUI thread can tick at animation speed even without taskbar
// badges. Avoid querying a game's window at every cursor position.
// WindowFromPoint is only useful inside a badge's physical rectangle.
fn pointed_badge<T>(
    entries: impl Iterator<Item = (Bounds, T)>,
    cursor: impl FnOnce() -> Option<POINT>,
    hit: impl Fn(POINT, &T) -> bool,
) -> Option<T> {
    let mut entries = entries.peekable();
    entries.peek()?;
    let point = cursor()?;
    entries.find_map(|(rect, value)| (rect.contains(point) && hit(point, &value)).then_some(value))
}

#[derive(Default)]
struct Desktop {
    entries: BTreeMap<String, Entry>,
    screens: Vec<Screen>,
    buttons: Vec<(isize, Bounds)>,
    scanned: Option<Instant>,
    light: bool,
    hover: Option<String>,
    hover_rect: Option<Bounds>,
    suppressed: Option<String>,
    context_press: Option<(String, isize)>,
    drag: Option<Drag>,
}

impl Desktop {
    fn clear_badges(&mut self) {
        // No polling while hidden. Keep the last Explorer regions for the
        // first frame after wake, but request fresh ones immediately. The
        // topology comparison will discard stale coordinates before use.
        *self = Self {
            screens: std::mem::take(&mut self.screens),
            buttons: std::mem::take(&mut self.buttons),
            ..Self::default()
        };
    }

    // Return demand rather than the number of windows we happened to place.
    // Explorer or a graphics mode change can leave the monitor list empty
    // for a frame without sending another notification when it recovers.
    fn update(&mut self, app: &AppHandle) -> bool {
        let mut desired = items(app);
        if desired.is_empty() {
            if let Some(key) = self.hover.take() {
                on_badge(app, BadgeHover::Leave(key));
            }
            self.clear_badges();
            return false;
        }
        self.light = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
            .map_or(self.light, |v| v != 0);
        let screens = screens::list(true);
        let moved = screens.len() != self.screens.len()
            || screens
                .iter()
                .zip(&self.screens)
                .any(|(a, b)| !same_drop_target(a, b));
        app.state::<Bar>()
            .buttons
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .collect(moved, &mut self.buttons);
        let shell_changed = screens.iter().zip(&self.screens).any(|(a, b)| {
            a.host.as_ref().map(|h| &h.controls) != b.host.as_ref().map(|h| &h.controls)
        });
        if moved
            || shell_changed
            || self
                .scanned
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(12))
        {
            // If an older lookup is still running, its completion wakes this
            // thread. Keep this scan due instead of waiting another 12 s.
            self.scanned = refresh_buttons(app, &screens).then(Instant::now);
        }
        self.screens = screens;
        // Retain allocation order on subsequent ticks. Sorting by the
        // device list again would undo collision resolution a second later.
        desired.sort_by_cached_key(|item| {
            let previous = self
                .entries
                .get(&item.key)
                .map(|e| (&e.item, e.order, &e.placement));
            let priority = item.priority(previous, &self.screens, &self.buttons);
            // Reserve manual placements first. Battery/connection changes must
            // not reorder a row. Resident devices precede display fallbacks.
            let auto = item
                .auto
                .map(|(rank, _)| (priority.0, std::cmp::Reverse((rank, item.key.clone()))));
            (auto, priority)
        });
        let mut previous = std::mem::take(&mut self.entries);
        let mut taken = Vec::new();
        let fullscreen = game::fullscreen_bounds().map(Bounds::from);
        let hidden_region = fullscreen.filter(|_| {
            let rt = app.state::<Runtime>();
            let m = rt.guard();
            m.settings.game_hide && m.settings.game_mode == "auto"
        });
        // Manual entries sort first. Plan each automatic row against their
        // actual rectangles, never against stale windows from the last tick.
        let mut rows = BTreeMap::new();
        let mut pending = desired.into_iter();
        while let Some(item) = pending.next() {
            let order = self.entries.len();
            let Some(primary) = self.screens.first() else {
                break;
            };
            let old = previous.remove(&item.key);
            let prior = old
                .as_ref()
                .filter(|e| item.auto.is_none() && e.item.auto.is_none())
                .and_then(|e| e.home.clone());
            let anchor = item.anchor.as_ref().or(prior.as_ref());
            let output = |pos: Option<&DockPosition>| {
                pos.and_then(|a| self.screens.iter().find(|s| s.matches(&a.monitor)))
                    .unwrap_or(primary)
            };
            let screen = output(anchor);
            let target = Target {
                screen,
                buttons: &self.buttons,
                taken: &taken,
            };
            let planned = item.auto.and_then(|(_, gap)| {
                let host = screen.host.as_ref()?;
                rows.entry(host.hwnd)
                    .or_insert_with(|| {
                        let rest = pending.as_slice().iter().filter(|next| {
                            next.auto.is_some()
                                && std::ptr::eq(output(next.anchor.as_ref()), screen)
                        });
                        target.row(std::iter::once(&item).chain(rest), gap)
                    })
                    .pop()
            });
            let mut place =
                planned.unwrap_or_else(|| target.place(&item, anchor, None, item.floating));
            if place.covered_by(hidden_region) {
                continue;
            }
            let mut win = match old {
                Some(e)
                    if e.win.parent == place.parent
                        && e.win.valid()
                        && e.item.title == item.title =>
                {
                    e.win
                }
                _ => Window::create(place.parent, &item.title, false),
            };
            let hover = self.hover.as_ref() == Some(&item.key);
            if !win.sync_input(place.rect, fullscreen)
                || !win.show(place.rect, &item.badge, self.light, hover)
            {
                if place.parent == 0 {
                    continue;
                }
                batteryhub::trace("Taskbar unavailable, retrying with desktop badge");
                // Keep the host geometry for auto-hide clearance even when
                // Explorer cannot accept a child window.
                place = target.place(&item, anchor, None, true);
                if place.covered_by(hidden_region) {
                    continue;
                }
                win = Window::create(0, &item.title, false);
                if !win.sync_input(place.rect, fullscreen)
                    || !win.show(place.rect, &item.badge, self.light, hover)
                {
                    continue;
                }
            }
            let home = if item.auto.is_none() && item.anchor.is_none() && !item.floating {
                prior.or_else(|| (place.parent != 0).then(|| place.saved.clone()))
            } else {
                None
            };
            taken.push(place.rect);
            self.entries.insert(
                item.key.clone(),
                Entry {
                    win,
                    item,
                    placement: place,
                    home,
                    order,
                },
            );
        }
        true
    }

    fn press(
        &mut self,
        app: &AppHandle,
        hwnd: windows_sys::Win32::Foundation::HWND,
        point: Option<POINT>,
    ) {
        self.context_press = None;
        let Some((key, entry)) = self.entries.iter().find(|(_, e)| e.win.hwnd == hwnd) else {
            return;
        };
        if !entry.win.accepts_input() {
            return;
        }
        // A click or drag cancels even a cold, still-pending preview. Do not
        // reopen it over the drop position until the user leaves the badge.
        self.suppressed = Some(key.clone());
        on_badge(app, BadgeHover::Press);
        let Some(p) = point else {
            self.context_press = Some((key.clone(), hwnd as isize));
            return;
        };
        self.drag = Some(Drag {
            locked: app.state::<Runtime>().guard().settings.dock_locked,
            key: key.clone(),
            origin: p,
            source: entry.win.rect,
            dpi: self
                .screens
                .iter()
                .find(|s| s.area.contains(p))
                .map_or(96, |s| s.dpi),
            ghost: None,
        });
    }

    fn tick_drag(&mut self, app: &AppHandle, released: Option<POINT>) -> bool {
        let Some(mut drag) = self.drag.take() else {
            return false;
        };
        // Prefer the actual release position. Outside our non-activating child
        // the release may go to another process, so keep polling as a fallback.
        let mut pt = released.unwrap_or_default();
        // SAFETY: Win32 writes to a live POINT and returns current button state.
        let down = unsafe {
            if GetAsyncKeyState(VK_ESCAPE as i32) < 0 {
                return true;
            }
            if released.is_some() {
                false
            } else {
                if GetCursorPos(&mut pt) == 0 {
                    return true;
                }
                let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                    VK_RBUTTON
                } else {
                    VK_LBUTTON
                };
                GetAsyncKeyState(key as i32) < 0
            }
        };
        // A locked icon is still clickable. Consume movement past the
        // click threshold without creating a drag preview or persisting a drop.
        if drag.blocked_motion(pt) {
            return true;
        }
        if !drag.moved(pt) {
            if !down {
                // A button-up can be inferred after a focus switch or
                // outside a small badge, while still within click slop.
                if let Some(e) = self.entries.get(&drag.key)
                    && e.win.rect.contains(pt)
                    && e.win.accepts_input()
                    // SAFETY: only compare handles, never post input.
                    && unsafe { WindowFromPoint(pt) } == e.win.hwnd
                {
                    reveal(app, &format!("device:{}", drag.key));
                }
                return true;
            }
            self.drag = Some(drag);
            return false;
        }
        let Some(entry) = self.entries.get(&drag.key) else {
            return true;
        };
        let Some(screen) = self.screens.iter().find(|s| s.area.contains(pt)) else {
            return true;
        };
        if down {
            let rect = drag.preview(pt, screen.dpi);
            let first = drag.ghost.is_none();
            let ghost = drag
                .ghost
                .get_or_insert_with(|| Window::create(0, "BatteryHub · Drag", true));
            if ghost.rect != rect && !ghost.show(rect, &entry.item.badge, self.light, true) {
                return true;
            }
            if first {
                entry.win.hide();
            }
            self.drag = Some(drag);
            return false;
        }

        // Fit, avoid controls and resolve collisions only once, at release.
        // The monitor can stay unchanged while a meter moves or grows
        // during a drag. Use fresh bounds once on release, never per pixel.
        let current = screens::list(true);
        let Some(screen) = current.iter().find(|s| same_drop_target(screen, s)) else {
            return true;
        };
        let floating = !screen.host.as_ref().is_some_and(|h| h.area.contains(pt));
        let taken: Vec<_> = self
            .entries
            .values()
            .filter(|e| e.item.key != drag.key)
            .map(|e| e.win.rect)
            .collect();
        let place = Target {
            screen,
            buttons: &self.buttons,
            taken: &taken,
        }
        .place(&entry.item, None, Some(drag.drop_point(pt)), floating);
        let rt = app.state::<Runtime>();
        let mut m = rt.guard();
        if !m.settings.dock_locked
            && !game::hide_overlays(&rt, &m.settings)
            && m.visible()
                .any(|d| d.key == drag.key && m.settings.on_taskbar(d))
        {
            let pref = m.settings.edit(&drag.key);
            if entry.item.auto.is_none()
                && pref.dock_position.as_ref() == Some(&place.saved)
                && pref.dock_floating == floating
            {
                return true;
            }
            // A deliberate drag out of the automatic row is an explicit
            // manual choice. Do not lose a previous opt-out on subsequent drags.
            if !floating && (entry.item.auto.is_some() || pref.dock_floating) {
                pref.dock_auto = Some(false);
            }
            pref.dock_position = Some(place.saved);
            pref.dock_floating = floating;
            m.persist(true);
            let error = m.error.clone();
            drop(m);
            if let Some(error) = error {
                let _ = app.emit_to("main", "notice", error);
            }
            let _ = app.emit("changed", ());
        }
        true
    }

    fn check_hover(&mut self, app: &AppHandle) {
        let key = pointed_badge(
            self.entries
                .iter()
                .map(|(key, e)| (e.win.rect, (key, &e.win))),
            || {
                let mut p = POINT::default();
                // SAFETY: Windows writes to this stack point.
                (unsafe { GetCursorPos(&mut p) } != 0).then_some(p)
            },
            |point, (_, win)| {
                // SAFETY: only compare with an existing window on this thread.
                win.hwnd == unsafe { WindowFromPoint(point) } && win.accepts_input()
            },
        )
        .map(|(key, _)| key.clone());
        if key != self.suppressed {
            self.suppressed = None;
        }
        let rect = key
            .as_ref()
            .and_then(|k| self.entries.get(k))
            .map(|e| e.win.rect);
        if key != self.hover || rect != self.hover_rect {
            let old = std::mem::replace(&mut self.hover, key);
            self.hover_rect = rect;
            if let (Some(key), Some(r)) = (&self.hover, rect) {
                if self.suppressed.is_none() {
                    on_badge(
                        app,
                        BadgeHover::Enter {
                            key: key.clone(),
                            x: r.x,
                            y: r.y,
                            width: r.w,
                            height: r.h,
                        },
                    );
                }
            } else if let Some(key) = &old {
                on_badge(app, BadgeHover::Leave(key.clone()));
            }
            for k in [old.as_ref(), self.hover.as_ref()].into_iter().flatten() {
                if let Some(e) = self.entries.get_mut(k) {
                    e.win.show(
                        e.win.rect,
                        &e.item.badge,
                        self.light,
                        self.hover.as_ref() == Some(k),
                    );
                }
            }
        }
    }
}

fn run(app: AppHandle) {
    let bar = app.state::<Bar>();
    let rt = app.state::<Runtime>();
    let mut desktop = Desktop::default();
    let mut hud = overlay::Overlay::default();
    let mut island = island::Island::default();
    let mut quick = island::quick::QuickOverlay::default();
    let mut keys = shortcuts::DesktopKeys::default();
    let mut foreground = foreground::Watch::default();
    let mut msg = MSG::default();
    // SAFETY: only this thread consumes messages from its own queue.
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        window::register();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        bar.thread.store(GetCurrentThreadId(), Ordering::Release);
    }
    let mut dirty = true;
    let mut last: Option<Instant> = None;
    while !rt.stopped.load(Ordering::Acquire) {
        let mut notified = false;
        quick.check_release(&app, &keys);
        let mut topology = false;
        let mut metrics = false;
        let mut switched = false;
        let mut retry = false;
        let mut released = None;
        // SAFETY: messages are dispatched only on this GUI thread. No monitor
        // lock or UIA call is held while calling window procedures.
        let shortcut = loop {
            // SAFETY: this GUI thread owns the queue and the MSG buffer.
            if unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } == 0 {
                break None;
            }
            if hud.handle(&msg) || island.handle(&msg) {
                continue;
            }
            match msg.message {
                RETRY_SHORTCUTS => retry = true,
                FOREGROUND_CHANGED => switched = true,
                WM_HOTKEY => {
                    if let Some(key) = keys.event(&msg) {
                        // Process one action before accepting the next. The
                        // wait below also wakes for input already queued.
                        break Some(key);
                    }
                }
                DISPLAYS_CHANGED | WM_DISPLAYCHANGE => topology = true,
                METRICS_CHANGED | WM_DPICHANGED | WM_DPICHANGED_AFTERPARENT => metrics = true,
                WM_SETTINGCHANGE if msg.wParam == SPI_SETWORKAREA as usize => metrics = true,
                WAKE => notified = true,
                ISLAND_INPUT => {}
                WM_QUIT => return,
                WM_LBUTTONDOWN if desktop.drag.is_none() => {
                    desktop.press(&app, msg.hwnd, Some(msg.pt))
                }
                WM_LBUTTONUP if desktop.drag.is_some() => {
                    released = Some(msg.pt);
                    // Finish this gesture before another queued button-down.
                    break None;
                }
                WM_RBUTTONDOWN if desktop.drag.is_none() => desktop.press(&app, msg.hwnd, None),
                WM_RBUTTONUP => {
                    if let Some((key, origin)) = desktop.context_press.take()
                        && !switched
                        && !topology
                        && !metrics
                        && origin == msg.hwnd as isize
                        && let Some(entry) = desktop.entries.get(&key)
                        && entry.win.hwnd == msg.hwnd
                        && entry.win.rect.contains(msg.pt)
                        && entry.win.accepts_input()
                    {
                        reveal(&app, &format!("taskbar:{key}"));
                    }
                }
                WM_CANCELMODE | WM_CAPTURECHANGED => {
                    desktop.context_press = None;
                    dirty |= desktop.drag.take().is_some();
                    // SAFETY: dispatch to the owning window as usual.
                    unsafe {
                        DispatchMessageW(&msg);
                    }
                }
                _ => unsafe {
                    DispatchMessageW(&msg);
                },
            }
        };
        if switched {
            foreground::acknowledge_foreground_change();
            island.foreground_changed();
            hud.foreground_changed();
            game::quiet(&app);
            if desktop.drag.is_some() && game::fullscreen() {
                desktop.drag = None;
            }
            notified = true;
        }
        if topology {
            desktop.drag = None;
            desktop.scanned = None;
            bar.buttons
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .collect(true, &mut desktop.buttons);
            hud.display_changed();
            island.display_changed();
            notified = true;
        } else if metrics {
            // Keep the current gesture, alert and held shortcut. Desktop
            // geometry is compared on update before requesting a UIA scan.
            hud.metrics_changed();
            island.metrics_changed();
            dirty = true;
        }
        if (topology || metrics) && desktop.drag.is_none() {
            // Windows may relocate a popup while switching modes even when
            // the final list of monitors and logical anchors is identical.
            for entry in desktop.entries.values_mut() {
                entry.win.rect = Bounds::default();
            }
        }
        if switched || topology || metrics {
            desktop.context_press = None;
            bar.island_web.invalidate();
            quick.display_changed();
        }
        // A deferred refresh stays dirty while dragging. Check settings only
        // on a new notification, never on every movement tick.
        if notified
            && desktop.drag.as_ref().is_some_and(|d| {
                let m = rt.guard();
                m.settings.dock_locked != d.locked
                    || !m
                        .visible()
                        .any(|device| device.key == d.key && m.settings.on_taskbar(device))
                    || (rt.game_active.load(Ordering::Acquire)
                        && game::hide_overlays(&rt, &m.settings))
            })
        {
            desktop.drag = None;
        }
        dirty |= notified;
        let testing = hud.testing();
        let overlay_delay = hud.tick(&app, notified, &mut keys);
        let (key_delay, action) = keys.tick(&app, notified, retry, shortcut);
        if let Some(route) = action.filter(|a| !matches!(*a, "island" | "quick")) {
            shortcuts::dispatch(&app, route)
        }
        let island_delay = island.tick(&app, notified, action == Some("island"));
        dirty |= desktop.tick_drag(&app, released);
        let delay = if desktop.drag.is_some() {
            8
        } else {
            if dirty || last.is_some_and(|t| t.elapsed() >= Duration::from_secs(1)) {
                last = desktop.update(&app).then(Instant::now);
                bar.publish(&app, &desktop);
                dirty = false;
            }
            desktop.check_hover(&app);
            if last.is_none() {
                u32::MAX
            } else if desktop.hover.is_some() {
                90
            } else {
                1000
            }
        };
        // A held shortcut is the user's explicit request. Restore its layer
        // last, after the game HUD, island and badges have moved.
        let quick_delay = quick.tick(&app, &keys, notified, action == Some("quick"));
        if notified || testing != hud.testing() || !foreground.initialized() {
            let m = rt.guard();
            let s = &m.settings;
            let needed = s.game_mode == "auto"
                || s.game_overlay.watches_game_bar()
                || s.island.enabled
                || (s.shortcuts_enabled && s.shortcuts.configured())
                || !desktop.entries.is_empty()
                || (rt.game_active.load(Ordering::Acquire)
                    && (s.game_overlay.enabled || s.game_overlay.edge))
                || hud.testing();
            drop(m);
            foreground.set(needed);
        }
        // SAFETY: no event handles are supplied. Wake on queued input, IPC
        // updates, or the next display/Explorer check while badges exist.
        unsafe {
            MsgWaitForMultipleObjectsEx(
                0,
                null(),
                delay
                    .min(overlay_delay)
                    .min(island_delay)
                    .min(key_delay)
                    .min(quick_delay),
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_the_last_badge_keeps_obstacles_but_resets_interaction_and_scan_time() {
        let rect = Bounds {
            x: -100,
            y: 3,
            w: 96,
            h: 44,
        };
        let mut desktop = Desktop {
            buttons: vec![(7, rect)],
            scanned: Some(Instant::now()),
            hover: Some("k".into()),
            hover_rect: Some(rect),
            suppressed: Some("k".into()),
            context_press: Some(("k".into(), 7)),
            ..Default::default()
        };
        desktop.clear_badges();
        assert_eq!(desktop.buttons, [(7, rect)]);
        assert!(desktop.scanned.is_none());
        assert!(desktop.hover.is_none() && desktop.hover_rect.is_none());
        assert!(desktop.suppressed.is_none() && desktop.context_press.is_none());
    }

    #[test]
    fn saved_anchors_follow_global_arrangement_without_losing_explicit_modes() {
        let mut pref = batteryhub::monitor::Preference {
            dock_position: Some(DockPosition {
                monitor: "left".into(),
                x: 3647,
                y: 9967,
            }),
            order: 7,
            ..Default::default()
        };
        assert_eq!(arrangement(true, None, 4), Some((0, 4)));
        assert_eq!(arrangement(true, Some(&pref), 4), Some((7, 4)));
        assert_eq!(arrangement(false, Some(&pref), 4), None);
        pref.dock_auto = Some(false);
        assert_eq!(arrangement(true, Some(&pref), 4), None);
        pref.dock_auto = Some(true);
        assert_eq!(arrangement(false, Some(&pref), 0), Some((7, 0)));
        pref.dock_floating = true;
        assert_eq!(arrangement(true, Some(&pref), 4), None);
    }

    #[test]
    #[ignore = "Briefly show non-interactive sample badges in free taskbar space"]
    fn inspect_automatic_taskbar_badges_on_attached_displays() {
        inspect_badges(false, None)
    }

    #[test]
    #[ignore = "Shows two labelled keyboards and a mouse in free Windows taskbar space"]
    fn inspect_tagged_taskbar_badges_on_attached_displays() {
        inspect_badges(true, None)
    }

    #[test]
    #[ignore = "Toggle the offline sample in the middle of a row on attached displays"]
    fn inspect_offline_taskbar_spacing_on_attached_displays() {
        for show in [false, true] {
            inspect_badges(true, Some(show));
        }
    }

    fn inspect_badges(tagged: bool, offline: Option<bool>) {
        // SAFETY: on a dedicated test thread, keep ownership of every test HWND.
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        window::register();
        let displays = screens::list(true);
        let hosts = displays
            .iter()
            .filter_map(|s| s.host.as_ref().map(|h| h.hwnd))
            .collect::<Vec<_>>();
        let buttons = screens::buttons(&hosts);
        let mut windows = Vec::new();
        let s = batteryhub::monitor::Settings {
            dock_enabled: true,
            show_offline_icons: offline.unwrap_or(true),
            dock_halo: !tagged,
            dock_icon_size: if tagged { 0 } else { 20 },
            dock_symbol_weight: if tagged { 70 } else { 100 },
            dock_default_style: tagged.then(|| "inline".into()),
            dock_ring_weight: 85,
            ..Default::default()
        };
        for screen in &displays {
            let Some(host) = &screen.host else { continue };
            let Some((_, areas)) = buttons.iter().find(|(id, _)| *id == host.hwnd) else {
                continue;
            };
            let buttons = areas.iter().map(|&r| (host.hwnd, r)).collect::<Vec<_>>();
            eprintln!("host {} widgets {:?}", host.hwnd, host.widgets);
            let mut taken = vec![];
            let samples = if tagged {
                [
                    ("mouse", 33, false, None),
                    ("keyboard", 100, false, Some("S21")),
                    ("keyboard", 75, false, Some("Q10")),
                ]
            } else {
                [
                    ("keyboard", 81, false, None),
                    ("mouse", 32, false, None),
                    ("headset", 47, true, None),
                ]
            };
            let items: Vec<_> = samples
                .into_iter()
                .filter_map(|(kind, pct, charging, tag)| {
                    let d = batteryhub::Device {
                        key: kind.into(),
                        kind: kind.into(),
                        percent: pct,
                        charging,
                        connected: offline.is_none() || tag != Some("S21"),
                        ..Default::default()
                    };
                    s.on_taskbar(&d).then(|| Item {
                        key: kind.into(),
                        title: "BatteryHub preview".into(),
                        badge: Badge::new(&d, &s).tagged(tag),
                        anchor: None,
                        floating: false,
                        auto: Some((0, 4)),
                    })
                })
                .collect();
            let mut row = Target {
                screen,
                buttons: &buttons,
                taken: &[],
            }
            .row(items.iter(), 4);
            for item in items {
                let kind = &item.key;
                let place = row.pop().unwrap_or_else(|| {
                    Target {
                        screen,
                        buttons: &buttons,
                        taken: &taken,
                    }
                    .place(&item, None, None, false)
                });
                if place.parent == 0 {
                    continue;
                }
                assert!(!place.displaced(&displays, &buttons));
                let mut win = Window::create(place.parent, &item.title, true);
                assert!(win.show(
                    place.rect,
                    &item.badge,
                    crate::shell_tray::tray_light().unwrap_or(true),
                    false
                ));
                let mut rect = windows_sys::Win32::Foundation::RECT::default();
                // SAFETY: win remains alive on the owning thread.
                assert_ne!(unsafe { GetWindowRect(win.hwnd, &mut rect) }, 0);
                assert_eq!(Bounds::from(rect), place.rect);
                assert!(host.widgets.iter().all(|w| !w.overlaps(place.rect)));
                eprintln!(
                    "badge {} {} {} {} {} {}",
                    screen.dpi, kind, place.rect.x, place.rect.y, place.rect.w, place.rect.h
                );
                taken.push(place.rect);
                windows.push(win);
            }
        }
        assert!(!windows.is_empty());
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4) {
            let mut msg = MSG::default();
            // SAFETY: only pump this test thread's messages.
            unsafe {
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }

    // Only called on isolated Win32 desktops. A queued DPI message would
    // exercise the pump, not the synchronous notification used by Windows.
    pub(super) fn expect_dpi_refresh(hwnd: windows_sys::Win32::Foundation::HWND) {
        let mut msg = MSG::default();
        let mut rect = windows_sys::Win32::Foundation::RECT::default();
        // SAFETY: this thread owns the test HWND. The suggested rectangle
        // remains valid for the entire synchronous call.
        unsafe {
            let mut take = || {
                PeekMessageW(
                    &mut msg,
                    null_mut(),
                    METRICS_CHANGED,
                    METRICS_CHANGED,
                    PM_REMOVE,
                ) != 0
            };
            while take() {}
            assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
            let focus = GetForegroundWindow();
            SendMessageW(
                hwnd,
                WM_DPICHANGED,
                144 | (144 << 16),
                (&raw mut rect) as isize,
            );
            assert!(take());
            assert!(!take());
            assert_eq!(GetForegroundWindow(), focus);
        }
    }

    #[test]
    fn per_monitor_dpi_notifications_use_the_owning_thread_without_input() {
        std::thread::spawn(|| {
            let mut msg = MSG::default();
            // SAFETY: create a queue on this dedicated thread. Nothing is
            // registered with the system or posted to any other thread.
            unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE) };
            assert!(!defer_metrics(WM_SETTINGCHANGE));
            assert!(!defer_metrics(WM_DISPLAYCHANGE));
            for event in [WM_DPICHANGED, WM_DPICHANGED_AFTERPARENT] {
                assert!(defer_metrics(event));
                // SAFETY: read the pointer-free message from the same queue.
                assert_ne!(
                    unsafe {
                        PeekMessageW(
                            &mut msg,
                            null_mut(),
                            METRICS_CHANGED,
                            METRICS_CHANGED,
                            PM_REMOVE,
                        )
                    },
                    0
                );
                assert_eq!(
                    (msg.message, msg.wParam, msg.lParam),
                    (METRICS_CHANGED, 0, 0)
                );
            }
        })
        .join()
        .unwrap();
    }

    #[test]
    fn display_changes_drop_late_and_already_queued_button_geometry() {
        let mut scan = ButtonScan::default();
        let old = vec![(
            7,
            Bounds {
                x: -900,
                y: 640,
                w: 80,
                h: 45,
            },
        )];
        let current = vec![(
            7,
            Bounds {
                x: 100,
                y: 780,
                w: 96,
                h: 54,
            },
        )];
        let mut areas = old.clone();
        assert!(scan.start());
        for _ in 0..20 {
            scan.collect(true, &mut areas);
            assert!(areas.is_empty());
            assert!(!scan.start());
        }
        scan.finish(vec![(7, vec![old[0].1])]);
        scan.collect(false, &mut areas);
        assert!(areas.is_empty());
        assert!(scan.start());
        scan.finish(vec![(7, vec![old[0].1])]);
        scan.collect(true, &mut areas);
        assert!(areas.is_empty());
        assert!(scan.start());
        scan.finish(vec![(7, vec![current[0].1])]);
        assert!(!scan.start());
        scan.collect(false, &mut areas);
        assert_eq!(areas, current);
        assert!(scan.start());
        scan.collect(false, &mut areas);
        assert_eq!(areas, current);
        scan.finish(vec![(7, vec![])]);
        scan.collect(false, &mut areas);
        assert!(areas.is_empty());
    }

    #[test]
    fn only_the_affected_monitor_retains_buttons_when_a_lookup_fails() {
        let old = Bounds {
            x: 100,
            y: 720,
            w: 100,
            h: 32,
        };
        let changed = Bounds { w: 150, ..old };
        let other = Bounds {
            x: -120,
            y: 1040,
            w: 80,
            h: 40,
        };
        let mut areas = vec![(8, other), (7, old)];
        let mut scan = ButtonScan::default();
        assert!(scan.start());
        scan.finish(vec![(7, vec![changed])]);
        scan.collect(false, &mut areas);
        assert!(areas.contains(&(7, changed)));
        assert!(!areas.contains(&(7, old)));
        assert!(areas.contains(&(8, other)));
        let both = areas.clone();
        assert!(scan.start());
        scan.finish(vec![]);
        scan.collect(false, &mut areas);
        assert_eq!(areas, both);
        assert!(scan.start());
        scan.finish(vec![(8, vec![])]);
        scan.collect(false, &mut areas);
        assert_eq!(areas, vec![(7, changed)]);
        scan.collect(true, &mut areas);
        assert!(areas.is_empty());
    }

    #[test]
    fn dropping_uses_a_current_monitor_and_matching_dpi_and_work_area() {
        let area = Bounds {
            x: -1920,
            y: -200,
            w: 1920,
            h: 1080,
        };
        let saved = Screen {
            id: "panel".into(),
            name: "DISPLAY2".into(),
            primary: false,
            dpi: 144,
            area,
            work: area,
            host: None,
        };
        let mut changed = saved.clone();
        changed.name = "DISPLAY3".into();
        assert!(same_drop_target(&saved, &changed));
        changed.dpi = 96;
        assert!(!same_drop_target(&saved, &changed));
        changed = saved.clone();
        changed.work.h -= 48;
        assert!(!same_drop_target(&saved, &changed));
        changed = saved.clone();
        changed.id = "replacement".into();
        assert!(!same_drop_target(&saved, &changed));
    }

    #[test]
    fn residents_keep_their_positions_when_a_canvas_grows_or_a_display_disappears() {
        use crate::shell_tray::dock::example_layout;
        use batteryhub::monitor::Settings;
        let display = Screen {
            id: "main".into(),
            name: "DISPLAY2".into(),
            primary: true,
            dpi: 96,
            area: Bounds {
                x: 0,
                y: 0,
                w: 1920,
                h: 1080,
            },
            work: Bounds {
                x: 0,
                y: 0,
                w: 1920,
                h: 1032,
            },
            host: Some(screens::Host {
                hwnd: 5,
                area: Bounds {
                    x: 0,
                    y: 1032,
                    w: 1920,
                    h: 48,
                },
                controls: vec![],
                widgets: Vec::new(),
            }),
        };
        let monitors = std::slice::from_ref(&display);
        let demo = batteryhub::demo();
        let make = |n: usize, width, x, monitor: &str| {
            let mut settings = Settings::default();
            let d = &demo[n];
            settings.edit(&d.key).dock_layout = Some(example_layout(width, 32, "shape"));
            Item {
                key: d.key.clone(),
                title: d.name.clone(),
                badge: Badge::new(d, &settings),
                anchor: Some(DockPosition {
                    monitor: monitor.into(),
                    x,
                    y: 10_000,
                }),
                floating: false,
                auto: None,
            }
        };
        let small = make(0, 64, 2000, "main");
        let enlarged = make(0, 300, 2000, "main");
        let resident = make(1, 64, 2700, "main");
        let absent = make(0, 64, 2700, "unplugged");
        let ideal = |item: &Item| {
            Target {
                screen: &display,
                buttons: &[],
                taken: &[],
            }
            .place(item, item.anchor.as_ref(), None, false)
        };
        let reserved = ideal(&resident).rect;
        assert!(!ideal(&small).rect.overlaps(reserved));
        assert!(ideal(&enlarged).rect.overlaps(reserved));
        assert!(ideal(&absent).rect.overlaps(reserved));
        for (changed, previous) in [(&enlarged, &small), (&absent, &absent)] {
            assert!(
                resident.priority(Some((&resident, 1, &ideal(&resident))), monitors, &[])
                    < changed.priority(Some((previous, 0, &ideal(previous))), monitors, &[])
            );
            let other = Target {
                screen: &display,
                buttons: &[],
                taken: &[reserved],
            }
            .place(changed, changed.anchor.as_ref(), None, false);
            assert_eq!(other.parent, 5);
            assert!(!other.rect.overlaps(reserved));
            // The next poll must keep this allocation even if the other
            // badge was originally first in the overview.
            assert!(
                resident.priority(Some((&resident, 0, &ideal(&resident))), monitors, &[])
                    < changed.priority(Some((changed, 1, &ideal(changed))), monitors, &[])
            );
        }
    }

    fn example_drag() -> Drag {
        Drag {
            locked: false,
            key: "mouse".into(),
            source: Bounds {
                x: 400,
                y: 100,
                w: 120,
                h: 32,
            },
            origin: POINT { x: 430, y: 108 },
            dpi: 96,
            ghost: None,
        }
    }

    #[test]
    fn locked_widgets_keep_clicks_but_cannot_move_between_displays() {
        let mut drag = example_drag();
        for dpi in [96, 120, 144, 192, 240] {
            drag.dpi = dpi;
            drag.locked = true;
            assert!(!drag.blocked_motion(drag.origin));
            let other = POINT { x: -1024, y: -800 };
            assert!(drag.blocked_motion(other));
            drag.locked = false;
            assert!(!drag.blocked_motion(other));
        }
        let mut settings: batteryhub::monitor::Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.hover_locked && !settings.dock_locked);
        settings.hover_locked = true;
        let loaded: batteryhub::monitor::Settings =
            serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        assert!(loaded.hover_locked && !loaded.dock_locked);
    }

    #[test]
    fn hovering_only_queries_a_window_inside_a_visible_badge() {
        assert_eq!(
            pointed_badge(
                std::iter::empty::<(Bounds, u8)>(),
                || panic!("no cursor"),
                |_, _| panic!()
            ),
            None
        );
        let game = Bounds {
            x: -1,
            y: 0,
            w: 3841,
            h: 2160,
        };
        for dpi in [96, 120, 144, 192, 288, 384] {
            let left = Bounds {
                x: -2560,
                y: -120,
                w: 2560,
                h: 1440,
            };
            let badge = Bounds {
                x: -1300,
                y: 880,
                w: dpi / 2,
                h: dpi / 4,
            };
            assert!(left.overlaps(game));
            assert!(!badge.overlaps(game));
            assert!(Bounds { x: -1, ..badge }.overlaps(game));
            let entries = [(badge, 3)];
            assert_eq!(
                pointed_badge(
                    entries.into_iter(),
                    || Some(POINT { x: 10, y: 880 }),
                    |_, _| panic!("outside")
                ),
                None
            );
            let cursor = || Some(POINT { x: -1290, y: 895 });
            assert_eq!(
                pointed_badge(entries.into_iter(), cursor, |_, _| false),
                None
            );
            assert_eq!(
                pointed_badge(entries.into_iter(), cursor, |_, _| true),
                Some(3)
            );
            assert_eq!(
                pointed_badge(entries.into_iter(), || None, |_, _| panic!()),
                None
            );
        }
    }

    #[test]
    fn preview_tracks_each_pixel_even_between_distant_taskbar_gaps() {
        let drag = example_drag();
        assert_eq!(drag.preview(drag.origin, 96), drag.source);
        for x in [739, 740] {
            let rect = drag.preview(POINT { x: x + 30, y: 1050 }, 96);
            assert_eq!((rect.x, rect.y), (x, 1042));
        }
        let pt = POINT { x: -800, y: -190 };
        let rect = drag.preview(pt, 144);
        assert_eq!(
            rect,
            Bounds {
                x: -845,
                y: -202,
                w: 180,
                h: 48
            }
        );
        let (_, fx, fy) = drag.drop_point(pt);
        assert_eq!((fx, fy), (0.25, 0.25));
    }

    #[test]
    fn click_slop_scales_with_the_source_display() {
        let mut drag = example_drag();
        for dpi in [96, 120, 144, 192, 384] {
            drag.dpi = dpi;
            let threshold = dpi as i32 / 24;
            let POINT { x, y } = drag.origin;
            assert!(!drag.moved(POINT {
                x: x - threshold + 1,
                y: y + threshold - 1
            }));
            assert!(drag.moved(POINT {
                x: x - threshold,
                y
            }));
            assert!(drag.moved(POINT {
                x,
                y: y + threshold
            }));
        }
    }
}
