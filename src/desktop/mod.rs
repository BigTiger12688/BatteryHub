//! BatteryHub Windows shell. Main window, tray, and optional desk bar share
//! cached monitor readings. Opening a display never triggers a hardware query.
mod alert_placement;
mod battery_alerts;
mod card_media;
mod design_files;
mod desk_bar;
mod display;
mod fonts;
mod game;
mod host_power;
#[cfg(not(feature = "ms-store"))]
pub(crate) mod login;
mod platform;
mod profile_export;
mod session_power;
#[cfg(not(feature = "ms-store"))]
pub(crate) mod setup;
mod sounds;
mod sponsor;
mod updates;
#[cfg(not(feature = "ms-store"))]
mod usb_installer;
pub(crate) mod window_lifecycle;
use batteryhub::{
    Device,
    monitor::{Feed, LinkSchedule, Monitor, Preference, Settings, data_dir},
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
    island_at_launch: bool,
    initial_feeds: AtomicU64,
    stopped: AtomicBool,
    game_active: AtomicBool,
    game_session: Mutex<game::Session>,
    game_epoch: AtomicU64,
    budget_revision: AtomicU64,
    pollers: Mutex<Vec<thread::Thread>>,
    host_power: host_power::Wake,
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
        self.wake_pollers();
    }
    fn wake_pollers(&self) {
        for worker in self
            .pollers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            worker.unpark();
        }
    }
    fn reschedule(&self) {
        self.budget_revision.fetch_add(1, Ordering::Release);
        self.wake_pollers();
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
pub(crate) fn game_quiet(app: &AppHandle) -> bool {
    app.try_state::<Runtime>()
        .is_some_and(|rt| rt.game_active.load(Ordering::Acquire))
}
fn present(app: &AppHandle) {
    let rt = app.state::<Runtime>();
    let render_tray = {
        let m = rt.guard();
        battery_alerts::revalidate(app, &m);
        let hidden = game::hide_overlays(&rt, &m.settings);
        if rt.game_active.load(Ordering::Acquire) {
            game::record(&rt, &m, true);
        }
        crate::shell_tray::stage(
            app,
            crate::shell_tray::TrayState::from_monitor(&m),
            m.settings.pinned && !hidden,
            m.settings.hover && !rt.game_active.load(Ordering::Acquire),
            language(&m.settings),
        )
    };
    if render_tray {
        crate::shell_tray::update(app);
    }
    desk_bar::sync(app);
    let _ = app.emit("changed", ());
}
pub(crate) fn tray_action(app: &AppHandle, action: &str) {
    let state = app.state::<Runtime>();
    match action {
        "exit" => {
            state.stopped.store(true, Ordering::Release);
            state.host_power.signal();
            state.guard().close();
            app.exit(0);
        }
        "refresh" => {
            batteryhub::hid::invalidate_inventory();
            batteryhub::hid::traffic::manual_refresh();
            state.manual.fetch_add(1, Ordering::Relaxed);
            state.host_power.signal();
            state.wake_pollers();
            let _ = app.emit("changed", ());
        }
        "shortcuts" => {
            {
                let mut m = state.guard();
                m.settings.shortcuts_enabled = !m.settings.shortcuts_enabled;
                m.persist(true);
            }
            present(app);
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

fn idle_minutes(m: &Monitor, playing: bool) -> u32 {
    if m.demo || playing {
        0
    } else {
        m.settings.idle_minutes
    }
}

fn update_idle(rt: &Runtime, m: &Monitor) {
    // A controller-only game need not produce keyboard, mouse or audio
    // activity. Do not count game time towards an automatic disconnection.
    let minutes = idle_minutes(m, rt.game_active.load(Ordering::Acquire));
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

#[test]
fn game_suspends_idle_disconnect_without_replacing_the_preference() {
    let mut m = Monitor::default();
    for minutes in [0, 10, 15, 30, 60] {
        m.settings.idle_minutes = minutes;
        assert_eq!(idle_minutes(&m, false), minutes);
        assert_eq!(idle_minutes(&m, true), 0);
        assert_eq!(idle_minutes(&m, false), minutes);
    }
    m.demo = true;
    assert_eq!(idle_minutes(&m, false), 0);
}

// The inventory workers and the host gauge start independently. An empty
// inventory is a completed baseline too, unlike a targeted or passive update.
const fn feed_bit(feed: Feed) -> u64 {
    1 << feed as u32
}
const INITIAL_FEEDS: u64 = feed_bit(Feed::Standard)
    | feed_bit(Feed::Scheduled)
    | feed_bit(Feed::Custom)
    | feed_bit(Feed::SystemPower);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Batch {
    Passive,
    Targeted,
    Inventory,
}

impl Runtime {
    fn first_inventory(&self, feed: Feed, batch: Batch) -> bool {
        let bit = feed_bit(feed);
        batch == Batch::Inventory
            && self.initial_feeds.load(Ordering::Relaxed) & bit != 0
            && self.initial_feeds.fetch_and(!bit, Ordering::Release) & bit != 0
    }
}

fn handle_readings(app: &AppHandle, feed: Feed, rows: Vec<Device>, batch: Batch) {
    let partial = batch == Batch::Passive;
    let rt = app.state::<Runtime>();
    let (alerts, changed) = {
        let mut m = rt.guard();
        if rt.stopped.load(Ordering::Acquire) {
            return;
        }
        if feed != Feed::SystemPower && batteryhub::screen::paused() {
            return;
        }
        let before = m.reading_revision();
        let ready = rt.first_inventory(feed, batch);
        if m.settings.island.enabled {
            app.state::<desk_bar::Bar>()
                .note_inventory(feed, batch, ready, &rows);
        }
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
        if !batteryhub::screen::paused()
            && !alerts.is_empty()
            && m.settings.island.enabled
            && !game::hide_overlays(&rt, &m.settings)
        {
            desk_bar::notify_island(app, &m.settings, &alerts);
        }
        let changed = before != m.reading_revision();
        if changed && m.settings.island.enabled {
            desk_bar::record_island_links(app, &rt, &m);
        }
        (alerts, changed)
    };
    if (feed == Feed::Standard && !partial) || changed {
        present(app)
    }
    if batteryhub::screen::paused() {
        return;
    }
    battery_alerts::play_new(app, &alerts);
    for notice in alerts {
        battery_alerts::submit(app, notice);
    }
}

// Only retime the full inventory. LinkSchedule owns independent deadlines,
// including those that happened to coincide with the old scan.
fn revise_inventory(
    now: Instant,
    inventory: Instant,
    candidate: Instant,
    reschedule: bool,
) -> Instant {
    if reschedule && inventory > now {
        candidate
    } else {
        inventory.min(candidate)
    }
}

#[test]
fn retiming_from_last_scan_keeps_pending_work_and_does_not_restart_the_clock() {
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let adjust =
        |now, candidate, reschedule| revise_inventory(at(now), at(60), at(candidate), reschedule);
    assert_eq!(adjust(20, 120, true), at(120));
    assert_eq!(adjust(60, 120, true), at(60));
    assert_eq!(adjust(12, 30, true), at(30));
    assert_eq!(adjust(20, 120, false), at(60));
    assert_eq!(adjust(20, 15, false), at(15));
}

fn poller(app: AppHandle, feed: Feed) {
    thread::spawn(move || {
        let rt = app.state::<Runtime>();
        rt.pollers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(thread::current());
        let mut budget_revision = 0;
        let mut next = Instant::now();
        let mut normal_deadline = next;
        let mut standard_anchor: Option<Instant> = None;
        let mut first_inventory = true;
        let mut inventory_due = next;
        let mut link_schedule = LinkSchedule::default();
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
        let mut session = batteryhub::screen::epoch();
        let mut paused_due = None;
        while !rt.stopped.load(Ordering::Acquire) {
            let now = Instant::now();
            let generation = batteryhub::screen::epoch();
            if batteryhub::screen::paused() {
                // Leave incoming data and hotplug revisions queued. Do not
                // reconcile an empty inventory or advance missing-device timers.
                if now >= *paused_due.get_or_insert(next) {
                    let m = rt.guard();
                    for d in m
                        .devices
                        .iter()
                        .filter(|d| d.connected && Feed::of(&d.key) == feed)
                    {
                        batteryhub::screen::paused_cycle(&d.key);
                    }
                    paused_due = Some(now + Duration::from_secs(m.settings.interval.max(1)));
                }
                batteryhub::screen::wait_for_resume(Duration::from_secs(5));
                continue;
            }
            let returned = session != generation;
            if returned {
                session = generation;
                paused_due = None;
                next = now;
                inventory_due = now;
                normal_deadline = now;
                standard_anchor = None;
                budget = Default::default();
                check_budget = now;
                wake = Default::default();
                watch_input = false;
            }
            if feed == Feed::Standard {
                batteryhub::screen::service(rt.game_active.load(Ordering::Acquire));
            }
            let current_revision = rt.budget_revision.load(Ordering::Acquire);
            let reschedule = budget_revision != current_revision;
            let mut retired = false;
            if reschedule || now >= check_budget {
                budget_revision = current_revision;
                check_budget = now + Duration::from_secs(1);
                let was = budget.conserving;
                let active = rt.game_active.load(Ordering::Acquire);
                let mut m = rt.guard();
                retired = budget.update_monitor(now, &mut m, feed, active);
                if let Some(last) = standard_anchor {
                    let base = Duration::from_secs(m.settings.interval);
                    inventory_due = revise_inventory(
                        now,
                        inventory_due,
                        last + budget.delay(feed, base),
                        reschedule,
                    );
                } else if (was && !budget.conserving) || reschedule {
                    // Re-evaluate device-specific deadlines. Admission still
                    // checks each receiver and never forces an early query.
                    next = next.min(normal_deadline)
                }
            }
            let resumed = feed == Feed::Standard && watch_input && wake.resumed();
            let changed = if feed == Feed::Standard {
                let mut m = rt.guard();
                let recovered = batteryhub::activity::changed() && m.reconcile_activity();
                let expired = m.expire_sleep_holds(Utc::now().timestamp());
                next = link_schedule.next(&mut m, Instant::now(), resumed, inventory_due);
                if (recovered || expired) && m.settings.island.enabled {
                    desk_bar::record_island_links(&app, &rt, &m);
                }
                recovered || expired
            } else {
                false
            };
            if changed || retired {
                present(&app);
            }
            let tick = rt.refresh.load(Ordering::Relaxed);
            let requested = rt.manual.load(Ordering::Relaxed);
            let attached = batteryhub::hid::hotplug_revision();
            // Reconsider offline rules immediately on hotplug, but do not
            // grant manual-refresh priority to an automatic background scan.
            let manual_refresh = requested != manual;
            let mut retry = batteryhub::screen::retries(feed);
            if feed == Feed::Custom {
                retry.extend(rt.guard().take_custom_input_wakes());
            }
            let force = returned || manual_refresh || hardware != attached || !retry.is_empty();
            // Consume coalesced device events even when a refresh or a timer
            // already requires a scan. A short circuit here runs it twice.
            let device_changed = feed == Feed::Standard && batteryhub::hid::take_change();
            let windows_changed = feed == Feed::Standard && batteryhub::hid::take_windows_change();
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
                && !windows_changed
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
                        handle_readings(&app, feed, rows, Batch::Passive);
                    }
                }
                // Keep passive input, wake and link notifications responsive.
                // Less frequent scheduled checks can be interrupted immediately
                // when the user refreshes or the game policy changes.
                let wait = if feed != Feed::Standard
                    && budget.conserving
                    && rt.game_active.load(Ordering::Acquire)
                {
                    600
                } else {
                    200
                };
                thread::park_timeout(
                    Duration::from_millis(wait).min(next.saturating_duration_since(Instant::now())),
                );
                continue;
            }
            // Settings and rule edits invalidate selection, not every
            // receiver's physical query deadline. Only the refresh button
            // gives all devices immediate priority.
            let triggers =
                batteryhub::hid::Refresh::since(manual_refresh || returned, hardware, attached)
                    .with_retries(retry);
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
            let between_scans = feed == Feed::Standard
                && !manual_refresh
                && !reconfigured
                && !device_changed
                && start < inventory_due;
            let targets = if between_scans && force {
                // Resolve receiver and cable relationships without holding the
                // monitor lock. Unknown or missed changes require a full pass.
                triggers.inventory_targets().map(|mut products| {
                    products.extend(links.iter().copied());
                    link_schedule
                        .plan(&rt.guard(), start, &products, true)
                        .on_hotplug()
                })
            } else if between_scans && (!windows_changed || batteryhub::hid::same_hid_inventory()) {
                Some(link_schedule.plan(&rt.guard(), start, &links, windows_changed))
            } else {
                None
            };
            let early = targets.is_some();
            if feed == Feed::Standard && !early {
                link_schedule.inventory(start);
            }
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match feed {
                Feed::Standard => targets.map_or_else(
                    || {
                        // Only a normal timer scan can share a just-received
                        // status packet. An explicit or event-driven probe must
                        // still confirm the current hardware state.
                        let regular = standard_anchor.is_some()
                            && !force
                            && !reconfigured
                            && !device_changed
                            && !windows_changed
                            && links.is_empty()
                            && !resumed;
                        // A wake from a different input or an unrelated
                        // Windows broadcast must not wake guarded receivers.
                        let initial = std::mem::take(&mut first_inventory);
                        let checks = if standard_anchor.is_some() && !manual_refresh && !returned {
                            triggers.inventory_checks(&rt.guard(), &links, regular)
                        } else if initial && !manual_refresh {
                            // Registration invalidates the HID inventory before
                            // releasing the startup barrier. Stamp hints here.
                            batteryhub::hid::traffic::prepare_startup(&rt.guard());
                            batteryhub::hid::InventoryChecks::startup()
                        } else {
                            Default::default()
                        };
                        batteryhub::scan_inventory(checks, |source| {
                            rt.guard().deferred_inventory(source)
                        })
                    },
                    |plan| plan.scan(),
                ),
                Feed::Scheduled => receivers.poll_changes(&plan, triggers),
                Feed::SystemPower => unreachable!("system power has a separate listener"),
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
            if generation != batteryhub::screen::epoch() {
                continue;
            }
            if let Ok(rows) = result {
                handle_readings(
                    &app,
                    feed,
                    rows,
                    if early {
                        Batch::Targeted
                    } else {
                        Batch::Inventory
                    },
                )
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
            let mut m = rt.guard();
            let retired = budget.update_monitor(
                Instant::now(),
                &mut m,
                feed,
                rt.game_active.load(Ordering::Acquire),
            );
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
                    standard_anchor = Some(anchor);
                    inventory_due = anchor + period;
                }
                for d in m
                    .devices
                    .iter()
                    .filter(|d| d.connected && Feed::of(&d.key) == feed)
                {
                    batteryhub::energy::cadence(&d.key, regular, period);
                }
                // Reconcile per-route timers at the top of the loop, including
                // new hints received while the previous scan was in flight.
                drop(m);
                if retired {
                    present(&app);
                }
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
                Feed::Standard | Feed::SystemPower => unreachable!(),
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
// Settings on disk contain every device's original artwork. The main
// renderer already receives a preference per visible row, and a hover
// preview only needs its card layers. Never change the stored settings.
fn view_settings<'a>(
    settings: &Settings,
    hover: bool,
    focused: bool,
    keys: impl Iterator<Item = &'a str>,
) -> Settings {
    let mut view = Settings {
        devices: Default::default(),
        ..settings.clone()
    };
    if hover {
        view.card_layouts = crate::shell_tray::popup_layouts(&settings.card_layouts, focused, keys);
        view.single_tray_layout = None;
        view.single_tray_image = None;
        view.device_tray_layout = None;
        view.device_tray_image = None;
    }
    view
}

fn view_preference(settings: &Settings, key: &str, hover: bool) -> Value {
    if !hover && let Some(pref) = settings.devices.get(key) {
        return json!(pref);
    }
    let mut pref = settings.pref(key);
    pref.tray_image = None;
    pref.tray_layout = None;
    pref.dock_image = None;
    pref.dock_layout = None;
    json!(pref)
}

#[tauri::command]
async fn snapshot(
    app: AppHandle,
    detail_key: Option<String>,
    page: Option<String>,
) -> Result<Value, String> {
    // Shell and Task Scheduler queries may block or pump COM messages.
    // Keep those calls and snapshot serialization off the window thread.
    background(move || Ok(snapshot_data(app.state(), app.state(), detail_key, page))).await
}

fn snapshot_data(
    state: State<'_, Runtime>,
    bar: State<'_, desk_bar::Bar>,
    detail_key: Option<String>,
    page: Option<String>,
) -> Value {
    let need_startup = page.as_deref().is_none_or(|p| p == "settings");
    let (startup, startup_path) = if !need_startup || state.guard().demo {
        ("off", None)
    } else {
        platform::startup_status()
    };
    let m = state.guard();
    let locale = language(&m.settings);
    let now = if m.demo {
        m.updated
    } else {
        chrono::Utc::now().timestamp()
    };
    // Resolve the target once. A taskbar-only device has no tray slot and
    // must be matched by identity before the aggregate tray filter is used.
    let quick = page.as_deref() == Some("quick");
    let hover = quick || page.as_deref() == Some("hover");
    let hover_key = if hover && !quick && !m.settings.pinned {
        crate::shell_tray::hover_target()
    } else {
        None
    };
    let visible = m.devices.iter().filter(|d| {
        batteryhub::hid::custom::native::visible(d)
            && (!hover
                || if quick {
                    !m.settings.pref(&d.key).hidden
                        && (m.settings.quick_view.show_offline || d.connected)
                } else {
                    hover_key.as_ref().map_or_else(
                        || m.settings.in_tray(d),
                        |key| key == &d.key && m.settings.icons_visible(d),
                    )
                })
    });
    let view = view_settings(
        &m.settings,
        hover,
        hover_key.is_some(),
        visible.clone().map(|d| d.key.as_str()),
    );
    let need_forecasts = m.settings.record
        // The editor can preview a runtime layer before a design is saved.
        && (page.as_deref() == Some("settings")
            || (!hover && m.settings.card_runtime)
            || (matches!(page.as_deref(), None | Some("hover" | "quick")) && m.settings.hover_runtime)
            || layout_runtime(
                &view.card_layouts,
                page.as_deref(),
                hover_key.as_deref(),
            ));
    let locations = if hover {
        Default::default()
    } else {
        bar.status()
    };
    let tags = if !hover && page.as_deref() == Some("settings") {
        crate::shell_tray::dock::device_tags(m.visible(), &m.settings)
    } else {
        Default::default()
    };
    let devices: Vec<_> = visible
        .map(|d| {
            let mut row = json!(d);
            row["libraryRule"] = json!(batteryhub::hid::custom::native::rule_id(d));
            row.as_object_mut().unwrap().remove("libraryBase");
            if detail_key.as_ref().is_some_and(|key| key != &d.key) {
                row.as_object_mut().unwrap().remove("reception");
            }
            row["pendingReading"] = d.pending_until.is_some_and(|t| t > now).into();
            row["title"] = m.settings.name(d).into();
            if d.key == batteryhub::windows_devices::host::KEY {
                row["name"] =
                    batteryhub::localize::translate(&locale, "本机电池", "System battery").into();
                if d.system_power.is_none() {
                    row["systemPower"] = "unknown".into();
                }
            } else if !m.demo && detail_key.as_ref().is_none_or(|key| key == &d.key) {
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
                && let Some(at) = m.history.latest_sample_at(&d.key)
            {
                row["historyAt"] = at.into();
            }
            let in_details = !hover && detail_key.as_deref() == Some(d.key.as_str());
            let show_forecast = need_forecasts || (in_details && m.settings.record);
            if show_forecast && d.live() {
                row["forecast"] = json!(m.forecast(d, now));
            }
            row["live"] = d.live().into();
            if !d.batteries.is_empty() {
                row["reportedFull"] = (d.reported_full() == Some(true)).into();
            }
            row["hardwareLow"] = batteryhub::monitor::hardware_warning(d).into();
            if !hover && page.as_deref().is_none_or(|p| p == "game") && m.settings.visible(d) {
                row["gameCheck"] = game::preflight(d, m.settings.display_levels(&d.key));
            }
            row["holding"] = d.holding().into();
            m.describe_reading(d, now, &mut row);
            // Only the desktop renderer gets the previous frame. The raw
            // reading and its original timestamp stay available to diagnostics.
            let view = d.presentation();
            if !std::ptr::eq(view, d) && d.cached_at.is_some_and(|at| at <= now) {
                let mut frame = json!({
                    "percent": view.percent, "level": view.level, "detail": view.detail,
                    "millivolts": view.millivolts, "charging": view.charging,
                    "full": view.full, "inferredFull": view.inferred_full,
                    "hardwareLow": batteryhub::monitor::hardware_warning(view),
                    "batteries": view.batteries, "health": view.health(),
                    "systemPower": view.system_power,
                });
                if !view.batteries.is_empty() {
                    frame["reportedFull"] = (view.reported_full() == Some(true)).into();
                }
                if show_forecast {
                    // Keep the gauge without freezing the forecast clock.
                    // Freshness checks must expire even during a long idle.
                    frame["forecast"] = json!(m.forecast(view, now));
                }
                row["retainedDisplay"] = frame;
            }
            if let Some((v, p)) = d.usb_id.or(d.input_id) {
                row["captureProduct"] = json!(format!("{v:04X}:{p:04X}"));
            }
            row["canCapture"] =
                (!m.demo && d.connected && (d.usb_id.is_some() || d.input_id.is_some())).into();
            row["idleSupported"] = batteryhub::idle::supported(d).into();
            row["pref"] = view_preference(&m.settings, &d.key, hover);
            if !hover && d.connected && d.key.starts_with("bt:") {
                let previous = m.previous_pairings(d);
                if !previous.is_empty() {
                    row["previousPairings"] = json!(previous);
                }
            }
            if let Some(tag) = tags.get(&d.key) {
                row["dockTag"] = json!(tag);
            }
            if let Some(status) = locations.get(&d.key) {
                row["taskbar"] = json!(status);
            }
            row
        })
        .collect();
    let icon_overrides = (!hover && need_startup).then(|| {
        use batteryhub::monitor::IconChannel;
        json!({
            "tray": IconChannel::Tray.count(&m.settings),
            "taskbar": IconChannel::Taskbar.count(&m.settings)
        })
    });
    let can_undo = !hover && page.as_deref() == Some("settings") && m.has_preferences_backup();
    let (minimum, updated, demo, error) = (m.minimum(), m.updated, m.demo, m.error.clone());
    drop(m);
    let mut result = json!({
        "undoPreferences": can_undo,
        "iconOverrides": icon_overrides,
        "hoverKey": hover_key,
        "minimum": minimum,
        "updates": (!hover).then(|| state.checks.lock().unwrap_or_else(|e|e.into_inner()).view()),
        "settings": view,
        "gameActive": state.game_active.load(Ordering::Acquire),
        "updated": updated,
        "demo": demo,
        "error": error,
        "polling": state.polling.load(Ordering::Relaxed),
        "version": env!("CARGO_PKG_VERSION"),
        "startup": matches!(startup,"on"|"external"|"other"|"duplicate"),
        "startupPath": startup_path,
        "startupStatus": startup,
        "locale": locale,
        "languages": batteryhub::localize::languages(),
        "history": state.launch_history,
    });
    // These rows are already JSON values. Move them instead of serializing
    // the full tree (including every imported image) a second time.
    result["devices"] = Value::Array(devices);
    // The taskbar and app can use opposite themes. Read the shell palette
    // outside the monitor lock and only for pages that show native previews.
    if !hover && (need_startup || detail_key.as_deref().is_some_and(|key| !key.is_empty())) {
        result["taskbarLight"] = json!(crate::shell_tray::tray_light());
    }
    if page.as_deref().is_none_or(|p| p == "game") {
        result["gameSession"] = game::session(&state);
    }
    if page
        .as_deref()
        .is_none_or(|p| p == "settings" || p == "game")
    {
        result["gameOverlay"] = bar.game_status();
        result["shortcuts"] = bar.shortcut_status();
    }
    result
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
#[derive(serde::Serialize)]
struct HistoryWindow {
    end: i64,
    points: Vec<batteryhub::history::ChartPoint>,
}

#[tauri::command]
fn history_series(
    state: State<'_, Runtime>,
    key: String,
    hours: u16,
) -> Result<HistoryWindow, String> {
    let m = state.guard();
    if !m.devices.iter().any(|d| d.key == key) {
        return Err("设备已移除".into());
    }
    if !batteryhub::history::CHART_WINDOWS.contains(&hours) {
        return Err("无效的时间范围".into());
    }
    // Keep the axis tied to this exact query, even when the frontend
    // reuses a request across layers or the device goes to sleep.
    let (end, points) = m.chart_window(&key, hours);
    Ok(HistoryWindow { end, points })
}

#[tauri::command]
fn phrases(locale: String, labels: Vec<(String, String)>) -> Vec<String> {
    labels
        .into_iter()
        .map(|(cn, en)| batteryhub::localize::translate(&locale, &cn, &en).to_owned())
        .collect()
}
#[tauri::command]
async fn preview_alert_icons(
    state: State<'_, Runtime>,
    key: Option<String>,
    levels: [i32; 3],
    draft: Option<batteryhub::monitor::Preference>,
    side: Option<usize>,
) -> Result<tauri::ipc::Response, String> {
    batteryhub::alerts::validate_levels(levels)?;
    if draft.as_ref().is_some_and(|p| !p.valid_appearance()) {
        return Err("无效的设备设置".into());
    }
    let render = crate::shell_tray::TrayState::alert_icons(
        &state.guard(),
        key.as_deref(),
        levels,
        draft,
        side,
    );
    let bytes = tauri::async_runtime::spawn_blocking(render)
        .await
        .map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn preview_meters(
    dock: Option<bool>,
    state: State<'_, Runtime>,
    levels: [i32; 3],
    style: Option<String>,
    color: Option<String>,
    symbol_color: Option<String>,
    digit_color: Option<String>,
    percent: Option<i32>,
    kind: Option<String>,
    light: Option<bool>,
    side: usize,
) -> Result<tauri::ipc::Response, String> {
    batteryhub::alerts::validate_levels(levels)?;
    let (style, color, metrics) = {
        let m = state.guard();
        let s = &m.settings;
        let defaults = if s.tray_mode == "device" {
            (&s.device_tray_style, &s.device_tray_color)
        } else {
            (&s.tray_style, &s.tray_color)
        };
        (
            style.unwrap_or_else(|| defaults.0.clone()),
            color.unwrap_or_else(|| defaults.1.clone()),
            crate::shell_tray::canvas::RingMetrics::from_settings(s, dock.unwrap_or(false))
                .with_colors(symbol_color.as_deref(), digit_color.as_deref()),
        )
    };
    // Several palettes are visible at once. Pass contiguous RGBA bytes
    // directly to WebView2 rather than serializing every pixel to JSON.
    let pixels = tauri::async_runtime::spawn_blocking(move || {
        crate::shell_tray::preview_meters_at(
            dock.unwrap_or(false),
            metrics,
            levels,
            &style,
            &color,
            percent,
            kind.as_deref(),
            light.unwrap_or(true),
            side,
        )
        .concat()
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(pixels))
}

#[derive(serde::Serialize)]
struct TraySamples {
    light: bool,
    source: Option<String>,
    visibility: &'static str,
    icons: Vec<(Option<String>, Vec<u8>)>,
}

#[tauri::command]
async fn preview_tray_slots(
    state: State<'_, Runtime>,
    light: bool,
    offset: Option<usize>,
    enlarged: Option<bool>,
) -> Result<TraySamples, String> {
    let light = crate::shell_tray::tray_light().unwrap_or(light);
    let (source, tray) = {
        let monitor = state.guard();
        let source = monitor.tray_source().map(|(d, _)| d.key.clone());
        (source, crate::shell_tray::TrayState::from_monitor(&monitor))
    };
    let icons = tauri::async_runtime::spawn_blocking(move || {
        tray.samples(light, offset.unwrap_or_default(), enlarged.unwrap_or(false))
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(TraySamples {
        light,
        source,
        icons,
        visibility: crate::shell_tray::visibility::status(),
    })
}

// Show every device's actual taskbar appearance, even when it currently
// lives only in the notification area. Rendering never changes placement.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn preview_taskbar_icon(
    state: State<'_, Runtime>,
    key: String,
    light: bool,
    dpi: u32,
    floating: bool,
    draft: Option<batteryhub::monitor::Preference>,
    tray: Option<bool>,
    surface: Option<desk_bar::Surface>,
    sample: Option<(String, u8)>,
) -> Result<tauri::ipc::Response, String> {
    use crate::shell_tray::{TrayState, dock::Badge};
    let render = move |badge: Badge| -> Box<dyn FnOnce() -> Vec<u8> + Send> {
        Box::new(move || match surface {
            Some(area) => badge.preview_at(area.fit(&badge), light, floating),
            None => badge.preview(dpi, light, floating),
        })
    };
    // The device editor can preview a preset before its changes are saved.
    // Layered drafts use preview_icon_layout, which also loads chart history.
    if draft.as_ref().is_some_and(|pref| {
        !pref.valid_appearance() || pref.dock_layout.is_some() || pref.tray_layout.is_some()
    }) {
        return Err("无效的设备设置".into());
    }
    let preview: Box<dyn FnOnce() -> Vec<u8> + Send> = {
        let monitor = state.guard();
        let mut example;
        let device = if let Some((kind, percent)) = sample {
            example = IconReading::Sample.example("", percent.min(100));
            example.kind = kind;
            &example
        } else {
            monitor
                .devices
                .iter()
                .find(|d| d.key == key)
                .ok_or_else(|| "未找到设备".to_string())?
        };
        if let Some(mut pref) = draft {
            pref.alias = pref.alias.trim().chars().take(64).collect();
            let mut settings = monitor.settings.clone();
            // A style draft intentionally omits placement. Retain it when
            // resolving duplicate icons and when previewing a cleared tag.
            if let Some(saved) = settings.devices.get(&device.key) {
                pref.display_location = saved.display_location;
                pref.show_offline_icons = saved.show_offline_icons;
                pref.show_sleeping_icons = saved.show_sleeping_icons;
                pref.hidden = saved.hidden;
            }
            if device.key.is_empty() {
                settings.dock_icon_size = 0;
                settings.dock_size = "normal".into();
                settings.dock_default_color = None;
            }
            *settings.edit(&device.key) = pref;
            if tray == Some(true) {
                Box::new(TrayState::draft_preview(device, &settings, light))
            } else {
                let tags = if device.key.is_empty() {
                    Default::default()
                } else {
                    crate::shell_tray::dock::device_tags(monitor.visible(), &settings)
                };
                let tag = settings
                    .devices
                    .get(&device.key)
                    .and_then(|p| p.dock_tag.as_deref())
                    .or_else(|| tags.get(&device.key).map(String::as_str));
                render(Badge::new(&monitor.taskbar_source(device), &settings).tagged(tag))
            }
        } else {
            let tags = crate::shell_tray::dock::device_tags(monitor.visible(), &monitor.settings);
            render(
                Badge::from_monitor(device, &monitor)
                    .tagged(tags.get(&device.key).map(String::as_str)),
            )
        }
    };
    let pixels = tauri::async_runtime::spawn_blocking(preview)
        .await
        .map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(pixels))
}

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum IconReading {
    #[default]
    Sample,
    Charging,
    Full,
    Sleep,
    Device,
    Offline,
    Unknown,
    Low,
    Medium,
    High,
}

impl IconReading {
    // Reuse the live display policy for rule previews, including charge
    // and sleep marks. Never feed a synthetic sample into the monitor.
    fn example(&self, key: &str, percent: u8) -> batteryhub::Device {
        let mut d = batteryhub::Device {
            connected: true,
            key: key.to_owned(),
            percent: i32::from(percent),
            ..Default::default()
        };
        match self {
            Self::Charging => d.charging = true,
            Self::Full => {
                d.full = true;
                d.percent = 100;
            }
            Self::Sleep => {
                d.asleep = true;
                d.percent = -1;
            }
            Self::Unknown => d.percent = -1,
            Self::Offline => d.connected = false,
            Self::Low => d.level = "Low".into(),
            Self::Medium => d.level = "Medium".into(),
            Self::High => d.level = "High".into(),
            Self::Sample => {}
            Self::Device => unreachable!("live preview uses the actual device"),
        }
        d
    }
}

#[derive(serde::Deserialize)]
struct IconSample {
    key: String,
    kind: String,
    name: String,
    dock: bool,
    #[serde(default)]
    light: bool,
    #[serde(default)]
    reading: IconReading,
    percent: u8,
    layout: std::sync::Arc<batteryhub::monitor::IconLayout>,
    image: Option<std::sync::Arc<str>>,
    width: u32,
    height: u32,
    #[serde(rename = "nativeDpi")]
    native_dpi: Option<u32>,
    surface: Option<desk_bar::Surface>,
    levels: Option<[i32; 3]>,
}

// Return the same physical pixels as Explorer, including the taskbar's
// premultiplication rounding. A zoomed editing canvas is rendered separately.
fn native_icon_preview(
    composition: &crate::shell_tray::canvas::Composition,
    dock: bool,
    dpi: u32,
    surface: Option<desk_bar::Surface>,
    light: bool,
) -> Vec<u8> {
    use crate::shell_tray::dock::Badge;
    if dock {
        let design = &composition.layout;
        let (w, h) = match surface {
            Some(area) => area.fit_layout(design),
            None => Badge::layout_size(design, dpi.clamp(96, 768), 384),
        };
        return Badge::render_layout(composition, w, h, light, false)
            .map_or_else(Vec::new, |pixels| Badge::preview_pixels(w, h, &pixels));
    }
    let side = crate::shell_tray::tray_side() as u16;
    let mut data = Vec::with_capacity(4 + 4 * usize::from(side).pow(2));
    data.extend_from_slice(&side.to_le_bytes());
    data.extend_from_slice(&side.to_le_bytes());
    data.extend(composition.render_on(side.into(), side.into(), light));
    data
}

// Return raw bytes to WebView2. Never write a draft to the monitor, read the
// hardware, or hold the monitor lock while rasterizing the editing surface.
#[tauri::command]
async fn preview_icon_layout(
    state: State<'_, Runtime>,
    sample: IconSample,
) -> Result<tauri::ipc::Response, String> {
    if sample.percent > 100
        || !(1..=2048).contains(&sample.width)
        || !(1..=1024).contains(&sample.height)
        || !sample.layout.valid_draft(sample.dock)
        || sample
            .image
            .as_deref()
            .is_some_and(|s| !batteryhub::monitor::valid_icon_image(s))
    {
        return Err("无效的设备设置".into());
    }
    let mut composition = crate::shell_tray::canvas::Composition::draft(
        sample.layout,
        sample.image,
        crate::shell_tray::device_symbol(&sample.kind),
        &sample.name,
    );
    {
        let m = state.guard();
        let device = m.devices.iter().find(|d| d.key == sample.key);
        let levels = sample
            .levels
            .filter(|levels| batteryhub::alerts::validate_levels(*levels).is_ok())
            .unwrap_or_else(|| m.settings.display_levels(&sample.key));
        match sample.reading {
            IconReading::Device => {
                if let Some(d) = device {
                    composition.use_device_at_levels(d, &m.settings, levels);
                    if sample.dock {
                        composition.use_taskbar_cache(&m.taskbar_source(d), &m.settings);
                    }
                }
            }
            example => composition.use_device_at_levels(
                &example.example(&sample.key, sample.percent),
                &m.settings,
                levels,
            ),
        }
        if device.is_some() {
            composition.load_charts(&m, &sample.key);
        }
    }
    let pixels = tauri::async_runtime::spawn_blocking(move || {
        if let Some(dpi) = sample.native_dpi {
            native_icon_preview(&composition, sample.dock, dpi, sample.surface, sample.light)
        } else {
            composition.render_on(sample.width, sample.height, sample.light)
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(pixels))
}

fn layout_runtime(layouts: &str, page: Option<&str>, hover_key: Option<&str>) -> bool {
    if !layouts.contains("\"runtime\"") {
        return false;
    }
    let Ok(root) = serde_json::from_str::<Value>(layouts) else {
        return false;
    };
    if root["version"] != 1 {
        return false;
    }
    let has_layer = |design: &Value| {
        design["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["kind"] == "runtime"))
    };
    let has_runtime = |design: &Value| {
        has_layer(design)
            || design["rules"]
                .as_array()
                .is_some_and(|rules| rules.iter().any(|rule| has_layer(&rule["design"])))
    };
    if let (Some("hover"), Some(key)) = (page, hover_key) {
        // A blank, explicitly saved hover canvas also overrides the legacy
        // tray layout. Only the resolved canvas can request an estimate.
        let local = &root["byDevice"][key];
        return [
            &local["hover"],
            &root["hover"],
            &local["tray"],
            &root["tray"],
        ]
        .into_iter()
        .find(|design| design["items"].is_array())
        .is_some_and(has_runtime);
    }
    let contains = |scope: &Value| match page {
        Some("hover" | "quick") => has_runtime(&scope["tray"]),
        Some("settings") | None => {
            has_runtime(&scope["overview"])
                || has_runtime(&scope["tray"])
                || has_runtime(&scope["hover"])
        }
        _ => has_runtime(&scope["overview"]),
    };
    contains(&root)
        || root["byDevice"]
            .as_object()
            .is_some_and(|devices| devices.values().any(contains))
}

fn patch_settings(m: &mut Monitor, patch: &Value) -> Result<(), String> {
    let mut obj = json!(m.settings);
    for (k, v) in patch.as_object().ok_or("无效的设置")? {
        if matches!(k.as_str(), "devices" | "standard_portable") || obj.get(k).is_none() {
            return Err(format!("无效的配置项 {k}"));
        }
        if matches!(
            k.as_str(),
            "game_overlay" | "game_sound" | "normal_sound" | "island" | "shortcuts" | "quick_view"
        ) {
            // Merge individual controls so a delayed slider update cannot
            // reset another choice or a position just saved by native drag.
            for (field, value) in v.as_object().ok_or("无效的设置")? {
                if obj[k].get(field).is_none() {
                    return Err("无效的设置".into());
                }
                obj[k][field] = value.clone();
            }
        } else {
            obj[k] = v.clone();
        }
    }
    if patch.get("island").is_some()
        && !serde_json::from_value::<batteryhub::monitor::BatteryIsland>(obj["island"].clone())
            .is_ok_and(|c| c.valid())
    {
        return Err("无效的设置".into());
    }
    if patch.get("quick_view").is_some()
        && !serde_json::from_value::<batteryhub::monitor::QuickView>(obj["quick_view"].clone())
            .is_ok_and(|c| c.valid())
    {
        return Err("无效的设置".into());
    }
    if (patch.get("shortcuts").is_some() || patch.get("game_overlay").is_some())
        && !serde_json::from_value::<batteryhub::monitor::Shortcuts>(obj["shortcuts"].clone())
            .is_ok_and(|keys| keys.valid(obj["game_overlay"]["shortcut"].as_str()))
    {
        return Err("快捷键不可用，请换一组或重试。".into());
    }
    let mut s: Settings = serde_json::from_value(obj).map_err(|e| e.to_string())?;
    if !s.valid_tray_defaults()
        || (!patch["single_tray_layout"].is_null() && s.single_tray_layout.is_none())
        || (!patch["device_tray_layout"].is_null() && s.device_tray_layout.is_none())
        || !matches!(s.game_mode.as_str(), "off" | "auto" | "on")
        || !s.game_overlay.valid()
        || !s.normal_sound.valid()
        || !s.game_sound.valid_game()
        || !s.valid_dock_metrics()
        || !matches!(s.dock_size.as_str(), "compact" | "normal" | "large")
        || s.theme_dark.len() > 64
        || s.theme_light.len() > 64
        || !matches!(s.motion.as_str(), "auto" | "full" | "reduced" | "off")
        || s.card_layouts.len() > 2 * 1024 * 1024
        || (patch.get("card_layouts").is_some()
            && !s.card_layouts.is_empty()
            && !serde_json::from_str::<Value>(&s.card_layouts).is_ok_and(|v| v["version"] == 1))
        || s.dock_position
            .as_ref()
            .is_some_and(|p| p.x > 10000 || p.y > 10000 || p.monitor.len() > 256)
    {
        return Err("无效的设置".into());
    }
    s.interval = s.interval.clamp(5, 3600);
    s.check_hours = s.check_hours.clamp(1, 168);
    if !m.demo {
        s.configure_drivers();
    }
    m.settings = s;
    Ok(())
}
// Reset only the selected groups. Never restore drivers, device exclusions,
// imported designs, device-specific overrides or retention via a preset.
fn preference_groups() -> [(&'static str, &'static str); 8] {
    [
        ("theme", "dark theme_dark theme_light motion"),
        (
            "tray",
            "tray_mode tray_auto_show tray_style tray_color tray_symbol_color tray_digit_color tray_focus device_tray_style device_tray_color device_tray_symbol_color device_tray_digit_color show_offline_icons show_sleeping_icons dock_enabled dock_size dock_auto dock_gap dock_icon_size dock_halo dock_distinguish dock_default_style dock_default_color dock_default_symbol_color dock_default_digit_color dock_default_label tray_ring_width tray_symbol_weight dock_symbol_weight tray_rounded_icons dock_rounded_icons dock_ring_weight dock_ring_width dock_ring_symbol dock_ring_track dock_position hover pinned hover_locked dock_locked hover_percent card_runtime hover_runtime",
        ),
        ("game", "game_mode game_performance game_hide game_overlay"),
        ("island", "island"),
        (
            "keys",
            "shortcuts shortcuts_enabled game_keys_only quick_view",
        ),
        (
            "alerts",
            "levels low_alerts system_notifications full warn_today normal_sound game_sound",
        ),
        ("monitor", "interval adaptive_poll idle_minutes"),
        (
            "updates",
            "auto_update auto_library auto_apply_library download_update check_hours preview_updates",
        ),
    ]
}

fn preference_patch(
    m: &Monitor,
    groups: &[String],
    restore: bool,
) -> Result<(Value, Value), String> {
    let old = json!(m.settings);
    let source = if restore {
        m.previous_preferences().map_err(|e| e.to_string())?
    } else {
        json!(Settings::first_run())
    };
    let mut next = json!({});
    let mut backup = json!({});
    for (name, keys) in preference_groups() {
        if !restore && !groups.iter().any(|g| g == name) {
            continue;
        }
        for key in keys.split_whitespace() {
            if let Some(value) = source.get(key) {
                next[key] = value.clone();
                backup[key] = old[key].clone();
            }
        }
    }
    if next.as_object().is_none_or(|map| map.is_empty()) {
        return Err("暂无备份".into());
    }
    Ok((next, backup))
}

// A preference can open a pinned WebView2 window. Dispatch outside the IPC
// handler so WebView2 never has to initialize inside another webview callback.
#[tauri::command]
async fn settings(
    window: tauri::WebviewWindow,
    app: AppHandle,
    state: State<'_, Runtime>,
    patch: Value,
) -> Result<(), String> {
    let mut patch = patch;
    let error = {
        let mut m = state.guard();
        if let Some(request) = patch.get("resetGroups") {
            if window.label() != "main" {
                return Err("无效的设置".into());
            }
            let restore = request == "undo";
            let groups: Vec<String> = if restore {
                vec![]
            } else {
                serde_json::from_value(request.clone()).map_err(|e| e.to_string())?
            };
            let (next, backup) = preference_patch(&m, &groups, restore)?;
            let old = m.settings.clone();
            patch_settings(&mut m, &next)?;
            if let Err(e) = m.backup_preferences(&backup) {
                m.settings = old;
                m.settings.configure_drivers();
                return Err(e.to_string());
            }
            patch = next;
        } else {
            patch_settings(&mut m, &patch)?;
        }
        if patch.get("idle_minutes").is_some() {
            update_idle(&state, &m);
        }
        m.persist(true);
        if ["dark", "theme_dark", "theme_light"]
            .iter()
            .any(|key| patch.get(key).is_some())
            && let Err(e) = m.remember_manual_theme(chrono::Local::now().date_naive())
        {
            eprintln!("BatteryHub: could not record the manual theme choice ({e})");
        }
        m.error.clone()
    };
    if patch.get("language").is_some() {
        sponsor::language_changed(&app, &state.locale());
    }
    if ["experimental", "playstation_full_reports", "ignored"]
        .iter()
        .any(|k| patch.get(k).is_some())
    {
        state.request()
    }
    if patch.get("game_mode").is_some() {
        game::refresh(&app);
        game::watch(app.clone());
    }
    if ["game_performance", "interval", "adaptive_poll"]
        .iter()
        .any(|k| patch.get(k).is_some())
    {
        state.reschedule();
    }
    let active_sound = if state.game_active.load(Ordering::Acquire) {
        "game_sound"
    } else {
        "normal_sound"
    };
    if [active_sound, "low_alerts", "full", "warn_today", "record"]
        .iter()
        .any(|k| patch.get(k).is_some())
    {
        app.state::<sounds::Sounds>().alert_changed(None);
    }
    present(&app);
    error.map_or(Ok(()), Err)
}
// Replace only the maps actually supplied. An empty map clears that
// mode's overrides. A device-details or artwork edit keeps both maps.
fn patch_preference(before: &Preference, patch: &Value) -> Result<Preference, String> {
    let mut obj = json!(before);
    for (k, v) in patch.as_object().ok_or("无效的设备设置")? {
        if k == "query_routes" {
            continue;
        }
        if obj.get(k).is_none() {
            return Err(format!("无效的设备配置项 {k}"));
        }
        obj[k] = v.clone();
    }
    let mut p: Preference = serde_json::from_value(obj).map_err(|e| e.to_string())?;
    if !p.valid_appearance()
        || (!patch["tray_layout"].is_null() && p.tray_layout.is_none())
        || (!patch["dock_layout"].is_null() && p.dock_layout.is_none())
    {
        return Err("无效的设备设置".into());
    }
    p.remember_levels(before);
    p.alias = p.alias.trim().chars().take(64).collect();
    p.charge_limit = p.charge_limit.clamp(0, 100);
    Ok(p)
}

fn device_sound_changed(before: &Preference, after: &Preference, game: bool) -> bool {
    before.hidden != after.hidden
        || before.levels != after.levels
        || if game {
            before.game_sound != after.game_sound
                || before.game_event_tones != after.game_event_tones
        } else {
            before.normal_sound != after.normal_sound
                || before.normal_event_tones != after.normal_event_tones
                || before.charge_limit != after.charge_limit
        }
}

#[tauri::command]
async fn reset_device_icons(
    window: tauri::WebviewWindow,
    app: AppHandle,
    state: State<'_, Runtime>,
    channel: batteryhub::monitor::IconChannel,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("无效的设置".into());
    }
    state
        .guard()
        .reset_device_icons(channel)
        .map_err(|e| e.to_string())?;
    present(&app);
    Ok(())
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
    let before = m.settings.pref(&key);
    let mut p = patch_preference(&before, &patch)?;
    let changed = p.query_mode != before.query_mode;
    if device_sound_changed(&before, &p, state.game_active.load(Ordering::Acquire)) {
        app.state::<sounds::Sounds>().alert_changed(Some(&key));
    }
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
    if changed {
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
                "ruleIndex"
                | "ruleFile"
                | "libraryCompatibility"
                | "libraryInfo"
                | "validate"
                | "portable"
                | "preview"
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
        if matches!(
            action.as_str(),
            "ruleRestore" | "ruleReset" | "ruleEdit" | "ruleInstall" | "ruleUseLibrary"
        ) {
            for d in &mut state.guard().devices {
                batteryhub::hid::custom::native::apply(d);
            }
        }
        if matches!(
            action.as_str(),
            "ruleDelete"
                | "ruleInstall"
                | "ruleUseLibrary"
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
    if matches!(name.as_str(), "startupSwitch" | "reconnectPairing") && window.label() != "main" {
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
        "reconnectPairing" => {
            let previous = data["previous"].as_str().ok_or("请选择设备")?;
            let mut m = rt.guard();
            if !m.reconnect_pairing(previous, key.ok_or("请选择设备")?) {
                return Err(m
                    .error
                    .clone()
                    .unwrap_or_else(|| "配对状态已变化，请重新打开设备详情。".into()));
            }
            update_idle(&rt, &m);
            drop(m);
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

fn desktop_runtime(m: Monitor, launch_history: bool) -> Runtime {
    let demo = m.demo;
    let island_at_launch = m.settings.island.enabled;
    Runtime {
        monitor: Mutex::new(m),
        checks: Mutex::new(updates::Checks::load(demo)),
        refresh: AtomicU64::new(1),
        manual: AtomicU64::new(0),
        polling: AtomicBool::new(false),
        island_at_launch,
        initial_feeds: AtomicU64::new(if demo || !island_at_launch {
            0
        } else {
            INITIAL_FEEDS
        }),
        stopped: AtomicBool::new(false),
        game_active: AtomicBool::new(false),
        game_session: Mutex::default(),
        game_epoch: AtomicU64::new(0),
        budget_revision: AtomicU64::new(0),
        pollers: Mutex::default(),
        host_power: Default::default(),
        idle: Mutex::default(),
        launch_history,
    }
}

pub fn run(demo: bool, tray: bool, launch_history: bool) -> io::Result<()> {
    #[cfg(not(feature = "ms-store"))]
    let elevate = !demo && platform::elevation::should_relaunch(tray)?;
    if platform::active(demo, tray, launch_history) {
        return Ok(());
    }
    #[cfg(not(feature = "ms-store"))]
    // Verify the account *before* inspecting preferences. A fresh portable
    // session monitors with its existing token. Installed tasks and upgrades
    // keep their original launch contract. USB capture remains opt-in.
    if elevate
        && !tray
        && (login::installed().unwrap_or(false) || !Settings::load_current().standard_portable)
    {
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
    let mut m = Monitor::open(demo);
    if !demo
        && !launch_history
        && let Err(e) = m.apply_new_year_theme(chrono::Local::now().date_naive())
    {
        eprintln!("BatteryHub: could not save the New Year theme ({e})");
    }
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
    let rt = desktop_runtime(m, launch_history);
    let commands: fn(tauri::ipc::Invoke) -> bool = tauri::generate_handler![
        snapshot,
        history,
        history_series,
        phrases,
        settings,
        reset_device_icons,
        device,
        action,
        profiles,
        assistant,
        preview_alert_icons,
        preview_meters,
        preview_tray_slots,
        preview_taskbar_icon,
        preview_icon_layout,
        fonts::installed_fonts,
        desk_bar::taskbars,
        desk_bar::preview_island,
        desk_bar::island_model,
        desk_bar::island_input,
        desk_bar::quick_viewport,
        desk_bar::quick_ready,
        desk_bar::suggest_shortcut,
        desk_bar::retry_shortcuts,
        desk_bar::game_overlay_action,
        desk_bar::game_bar_widget,
        desk_bar::preview_game_overlay,
        design_files::export_design_file,
        design_files::pick_design_file,
        design_files::import_design_assets,
        card_media::pick_card_media,
        card_media::card_media_bytes,
        sounds::sound_library,
        sounds::pick_sound,
        sounds::import_sound,
        sounds::remove_sound,
        sounds::audition_sound,
        window_lifecycle::window_ready,
        window_lifecycle::main_surface_painted,
        window_lifecycle::window_in_foreground,
        window_lifecycle::window_release,
        window_lifecycle::finish_window_exit,
        window_lifecycle::minimize_main_window,
        battery_alerts::alert_event
    ];
    desktop_builder()
        .manage(rt)
        .manage(card_media::Store::new(demo))
        .manage(sounds::Sounds::new(demo))
        .manage(desk_bar::Bar::default())
        .manage(window_lifecycle::Main::default())
        .invoke_handler(move |invoke| {
            // The standalone sponsor page has no access to BatteryHub commands.
            let label = invoke.message.webview_ref().label().to_owned();
            label != sponsor::WINDOW && commands(invoke)
        })
        .setup(move |app| {
            let handle = app.handle();
            crate::shell_tray::setup(handle, &locale, demo)?;
            battery_alerts::start(handle);
            game::refresh(handle);
            game::watch(handle.clone());
            platform::listen(handle.clone(), demo);
            present(handle);
            if !demo {
                host_power::start(handle.clone());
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
            if matches!(event, tauri::WindowEvent::Destroyed) {
                window_lifecycle::cancel_exit(win.label());
            }
            if win.label() == "main" && matches!(event, tauri::WindowEvent::Focused(true)) {
                platform::refresh_startup();
                let _ = win.emit("changed", ());
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && intercept_close(win.label())
            {
                api.prevent_close();
                if win.label() == "battery-alert" {
                    battery_alerts::close_window(win.app_handle());
                    return;
                }
                if win.label() == "hover" {
                    if win.state::<Runtime>().guard().settings.pinned {
                        tray_action(win.app_handle(), "pin");
                    }
                    if let Ok(hwnd) = win.hwnd() {
                        crate::shell_tray::dismiss_hover(hwnd.0);
                    }
                    return;
                }
                if win.label() == "main" {
                    window_lifecycle::hide(win);
                    let app = win.app_handle();
                    let rt = app.state::<Runtime>();
                    if !game::quiet(app) && alert_placement::allowed() {
                        let tip = {
                            let mut m = rt.guard();
                            if !m.demo && m.settings.tray_tip {
                                m.settings.tray_tip = false;
                                m.persist(true);
                                Some(language(&m.settings))
                            } else { None }
                        };
                        if let Some(locale) = tip {
                            let body = batteryhub::localize::translate(&locale, "仍在后台监测。右键点击托盘图标可退出。", "Monitoring continues in the background. Right-click the tray icon to quit.");
                            crate::shell_tray::notify(app, "BatteryHub", body);
                        }
                    }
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
                crate::shell_tray::visibility::shutdown();
                let rt = app.state::<Runtime>();
                rt.stopped.store(true, Ordering::Release);
                rt.host_power.signal();
                desk_bar::sync(app);
                batteryhub::windows_devices::shutdown();
                rt.guard().close();
            }
        });
    Ok(())
}

#[cfg(test)]
mod personalization_tests {
    use super::*;

    #[test]
    fn rule_previews_keep_charge_sleep_and_unavailable_states_distinct() {
        use crate::shell_tray::{canvas::Composition, dock::example_layout};
        use batteryhub::DeviceIcon;
        let settings = Settings::default();
        let mut layout = example_layout(64, 64, "ring");
        let layers = &mut std::sync::Arc::make_mut(&mut layout).items;
        let ring = &mut layers[0];
        (ring.x, ring.y, ring.w, ring.h) = (0, 0, 64, 64);
        ring.track_auto = Some(true);
        ring.tone = Some("adaptive".into());
        ring.warning = true;
        ring.opacity = 100;
        ring.size = 4;
        let mut mark = ring.clone();
        mark.kind = "icon".into();
        mark.tone = Some("foreground".into());
        mark.rounded_icon = Some(true);
        mark.track_auto = None;
        (mark.x, mark.y, mark.w, mark.h) = (10, 10, 44, 44);
        layers.push(mark);
        for side in [16, 20, 24, 28, 32] {
            for light in [true, false] {
                let mut unique = std::collections::HashSet::new();
                for (reading, pct, expected) in [
                    (IconReading::Sample, 76, Some(76)),
                    (IconReading::Charging, 76, Some(76)),
                    (IconReading::Full, 76, Some(100)),
                    (IconReading::Sample, 100, Some(100)),
                    (IconReading::Sleep, 76, None),
                    (IconReading::Unknown, 76, None),
                    (IconReading::Offline, 76, None),
                ] {
                    let mut preview =
                        Composition::draft(layout.clone(), None, DeviceIcon::Mouse, "");
                    preview.use_device(&reading.example("preview", pct), &settings);
                    assert_eq!(preview.pct, expected);
                    assert!(
                        unique.insert(preview.render_on(side, side, light)),
                        "duplicate {side} {light}"
                    );
                }
            }
        }
    }

    #[test]
    fn layered_preview_matches_native_pixels_for_both_channels_and_draft_levels() {
        use crate::shell_tray::{
            TrayState,
            canvas::Composition,
            dock::{Badge, example_layout},
        };
        use batteryhub::DeviceIcon;
        use std::sync::Arc;

        let mut d = batteryhub::demo()[0].clone();
        d.percent = 49;
        let mut s = Settings::default();
        for dock in [true, false] {
            let mut layout = if dock {
                example_layout(230, 48, "bar")
            } else {
                example_layout(64, 64, "ring")
            };
            Arc::make_mut(&mut layout).items[0].warning = true;
            let p = s.edit(&d.key);
            p.levels = Some([60, 50, 40]);
            if dock {
                p.dock_layout = Some(layout.clone());
            } else {
                p.tray_layout = Some(layout.clone());
            }
            let mut draft = Composition::draft(layout, None, DeviceIcon::Mouse, &d.name);
            draft.use_device_at_levels(&d, &Settings::default(), [60, 50, 40]);
            assert_eq!(draft.severity, batteryhub::alerts::Severity::Critical);
            for light in [true, false] {
                for (dpi, width, height) in [
                    (96, 1920, 30),
                    (120, 1920, 40),
                    (144, 160, 1080),
                    (168, 2560, 60),
                    (192, 1920, 1080),
                ] {
                    let surface = serde_json::from_value::<desk_bar::Surface>(json!({
                        "dpi": dpi, "width": width, "height": height
                    }))
                    .unwrap();
                    // The editor stays on a different screen from the actual icon.
                    let preview = native_icon_preview(&draft, dock, 120, Some(surface), light);
                    let native = if dock {
                        let badge = Badge::new(&d, &s);
                        badge.preview_at(surface.fit(&badge), light, false)
                    } else {
                        TrayState::draft_preview(&d, &s, light)()
                    };
                    assert!(preview.len() > 4 && preview == native);
                }
            }
        }
    }

    #[test]
    fn popup_projection_preserves_card_inheritance_and_omits_unrelated_layouts() {
        let raw = json!({
            "version":1,
            "overview":{"items":[{"kind":"name"}]},
            "hover":{"height":120,"items":[{"kind":"runtime"}]},
            "tray":{"height":64,"items":[{"kind":"name"}]},
            "byDevice":{
                "mouse":{"overview":{"items":[]}, "tray":{"height":96,"items":[]}},
                "__proto__":{"hover":{"width":256,"height":48,"items":[]}},
                "keyboard":{"tray":{"height":80,"items":[]}, "hover":{"items":[]}},
                "broken":"malformed",
                "other":{"tray":{"height":92,"items":[{"kind":"runtime"}]}}
            }
        });
        let serialized = raw.to_string();
        let project = |focused, keys: &[&str]| {
            let text = crate::shell_tray::popup_layouts(&serialized, focused, keys.iter().copied());
            serde_json::from_str::<Value>(&text).unwrap()
        };
        let list = project(false, &["mouse", "keyboard", "broken", "__proto__"]);
        assert_eq!(
            list,
            json!({
                "version":1, "tray":raw["tray"],
                "byDevice":{
                    "mouse":{"tray":raw["byDevice"]["mouse"]["tray"]},
                    "keyboard":{"tray":raw["byDevice"]["keyboard"]["tray"]}
                }
            })
        );
        assert!(!layout_runtime(&list.to_string(), Some("hover"), None));
        let mouse = project(true, &["mouse"]);
        assert_eq!(mouse["hover"], raw["hover"]);
        assert_eq!(
            mouse["byDevice"],
            json!({"mouse":{"tray":raw["byDevice"]["mouse"]["tray"]}})
        );
        assert!(layout_runtime(
            &mouse.to_string(),
            Some("hover"),
            Some("mouse")
        ));
        let custom = project(true, &["__proto__"]);
        assert_eq!(
            custom["byDevice"]["__proto__"],
            raw["byDevice"]["__proto__"]
        );
        assert!(!layout_runtime(
            &custom.to_string(),
            Some("hover"),
            Some("__proto__")
        ));
        assert_eq!(project(true, &["broken"])["tray"], raw["tray"]);
        assert!(
            crate::shell_tray::popup_layouts("bad json", true, ["mouse"].into_iter()).is_empty()
        );
        assert!(
            crate::shell_tray::popup_layouts(
                r#"{"version":1,"overview":{"items":[]}}"#,
                false,
                [].into_iter()
            )
            .is_empty()
        );
    }

    #[test]
    fn preview_payload_excludes_icon_pixels_without_changing_saved_settings() {
        let mut settings = Settings::default();
        let pixels = std::sync::Arc::<str>::from("10a0b4ff".repeat(64 * 64));
        for index in 0..32 {
            let pref = settings.edit(&format!("mouse:{index}"));
            pref.tray_image = Some(pixels.clone());
            pref.dock_image = Some(pixels.clone());
            pref.levels = Some([25, 10, 5]);
            pref.show_offline_icons = Some(false);
        }
        let key = "mouse:7";
        let before = json!([settings, settings.pref(key)]);
        let preview = view_settings(&settings, true, true, [key].into_iter());
        let pref = view_preference(&settings, key, true);
        assert!(pref["tray_image"].is_null() && pref["dock_image"].is_null());
        assert_eq!(pref["levels"], json!([25, 10, 5]));
        assert_eq!(pref["show_offline_icons"], false);
        let old_size = before.to_string().len();
        let new_size = json!([preview, pref]).to_string().len();
        eprintln!("Hover settings and one row's preferences: {old_size} -> {new_size} bytes");
        assert!(new_size < 4_096 && old_size > 2 * 1024 * 1024);
        let main = view_settings(&settings, false, false, [].into_iter());
        assert!(main.devices.is_empty());
        assert_eq!(view_preference(&settings, key, false), before[1]);
        assert_eq!(before, json!([settings, settings.pref(key)]));
    }

    #[test]
    fn first_run_uses_snow_and_preserves_explicit_theme_preferences() {
        for settings in [
            Settings::default(),
            serde_json::from_value(json!({})).unwrap(),
        ] {
            assert_eq!(settings.dark, Some(false));
            assert_eq!(settings.theme_light, "snow");
        }
        let system: Settings =
            serde_json::from_value(json!({"dark":null,"theme_dark":"ship"})).unwrap();
        assert_eq!(system.dark, None);
        assert_eq!(system.theme_dark, "ship");
    }

    #[test]
    fn selective_reset_uses_first_run_values_and_preserves_private_data() {
        let mut m = Monitor::open(true);
        m.settings.edit("personal").alias = "Mine".into();
        m.settings.interval = 123;
        m.settings.language = Some("es".into());
        m.settings.record = false;
        let (next, undo) = preference_patch(&m, &["game".into(), "alerts".into()], false).unwrap();
        patch_settings(&mut m, &next).unwrap();
        assert_eq!(m.settings.game_mode, "auto");
        assert!(!m.settings.game_overlay.edge);
        assert_eq!(m.settings.interval, 123);
        assert!(!m.settings.record);
        assert_eq!(m.settings.language.as_deref(), Some("es"));
        assert_eq!(m.settings.pref("personal").alias, "Mine");
        patch_settings(&mut m, &undo).unwrap();
        assert_eq!(m.settings.game_mode, "off");
        assert!(!undo.as_object().unwrap().contains_key("devices"));
        for (_, keys) in preference_groups() {
            for key in keys.split_whitespace() {
                assert!(json!(m.settings).get(key).is_some(), "{key}");
            }
        }
    }

    #[test]
    fn existing_installations_keep_builtin_cards_and_one_icon() {
        let old: Settings = serde_json::from_value(json!({"interval": 42, "dark": true})).unwrap();
        assert_eq!(old.interval, 42);
        assert_eq!(old.dark, Some(true));
        assert_eq!(old.tray_mode, "single");
        assert!(old.tray_auto_show);
        assert_eq!(old.tray_style, "classic");
        assert_eq!(old.game_mode, "off");
        assert_eq!(old.game_overlay, Default::default());
        assert!(!old.dock_enabled);
        assert!(old.show_offline_icons && old.show_sleeping_icons);
        assert!(old.card_layouts.is_empty());
    }

    #[test]
    fn shortcut_policy_defaults_and_toggles_preserve_existing_keys() {
        let mut m = Monitor::open(true);
        let mut old = json!(m.settings);
        old.as_object_mut().unwrap().remove("shortcuts_enabled");
        old.as_object_mut().unwrap().remove("game_keys_only");
        old["shortcuts"]["quick"] = json!("Ctrl+Alt+Q");
        old["game_overlay"]["shortcut"] = json!("Alt+F9");
        m.settings = serde_json::from_value(old).unwrap();
        assert!(m.settings.shortcuts_enabled && !m.settings.game_keys_only);
        patch_settings(&mut m, &json!({"game_keys_only":true})).unwrap();
        for enabled in [false, true] {
            patch_settings(&mut m, &json!({"shortcuts_enabled":enabled})).unwrap();
            assert_eq!(m.settings.shortcuts_enabled, enabled);
            assert!(m.settings.game_keys_only);
            assert_eq!(json!(m.settings.shortcuts)["quick"], "Ctrl+Alt+Q");
            assert_eq!(m.settings.game_overlay.shortcut.as_deref(), Some("Alt+F9"));
        }
    }

    #[test]
    fn obsolete_fullscreen_settings_are_ignored_without_changing_game_options() {
        let mut m = Monitor::open(true);
        // Start with the complete persisted settings. A raw, partial
        // Settings value still contains sentinel fields for tray migration.
        let mut old = json!(m.settings);
        old["overlay"] = json!({"enabled":true, "corner":"bottomLeft", "excluded":["a"]});
        old["game_overlay"] = json!({"enabled":false,"x":47,"devices":["a"],"edge_devices":["b"]});
        old["playstation_full_reports"] = json!(true);
        m.settings = serde_json::from_value(old).unwrap();
        assert!(patch_settings(&mut m, &json!({"overlay":{"enabled":true}})).is_err());
        patch_settings(&mut m, &json!({"game_overlay":{"opacity":83}})).unwrap();
        assert!(json!(m.settings).get("overlay").is_none());
        let saved: Settings = serde_json::from_value(json!(m.settings)).unwrap();
        assert!(saved.playstation_full_reports);
        assert!(!saved.game_overlay.enabled && !saved.game_overlay.includes("b"));
        assert_eq!(saved.game_overlay.edge_devices.unwrap(), ["b"]);
        assert_eq!((saved.game_overlay.opacity, saved.game_overlay.x), (83, 47));
    }

    #[test]
    fn device_sound_patches_and_webview_preferences_keep_devices_and_modes_separate() {
        let mut s = Settings::default();
        let base = s.pref("a");
        let normal = json!({"low":"click","critical":"glass","emergency":"pulse","today":"mute","full":"air","likely_full":"wood","charge_limit":"drop"});
        let game = json!({"low":"glass","critical":"pulse","emergency":"mute"});
        let p = patch_preference(&base, &json!({"normal_event_tones":normal})).unwrap();
        assert!(device_sound_changed(&base, &p, false));
        assert!(!device_sound_changed(&base, &p, true));
        let both = patch_preference(&p, &json!({"game_event_tones":game})).unwrap();
        assert!(!device_sound_changed(&p, &both, false));
        assert!(device_sound_changed(&p, &both, true));
        let edited =
            patch_preference(&both, &json!({"alias":"A","order":3,"tray_style":"ring"})).unwrap();
        assert!(!device_sound_changed(&both, &edited, false));
        assert!(!device_sound_changed(&both, &edited, true));
        *s.edit("a") = edited;
        for hover in [true, false] {
            let view = view_preference(&s, "a", hover);
            assert_eq!(view["normal_event_tones"], normal);
            assert_eq!(view["game_event_tones"], game);
            assert_eq!(
                view_preference(&s, "b", hover)["normal_event_tones"],
                json!({})
            );
            assert_eq!(
                view_preference(&s, "b", hover)["game_event_tones"],
                json!({})
            );
        }
        for bad in [
            json!({"normal_event_tones":{"unknown":"glass"}}),
            json!({"normal_event_tones":{"low":""}}),
            json!({"game_event_tones":{"critical":"../bad"}}),
            json!({"game_event_tones":{"full":"click"}}),
            json!({"game_event_tones":{"low":null}}),
            json!({"normal_event_tones":42}),
        ] {
            assert!(patch_preference(&both, &bad).is_err());
        }
        let cleared = patch_preference(&s.pref("a"), &json!({"normal_event_tones":{}})).unwrap();
        assert!(cleared.normal_event_tones.is_empty());
        assert_eq!(json!(cleared.game_event_tones), game);
        assert_eq!(cleared.alias, "A");
        assert_eq!(cleared.tray_style.as_deref(), Some("ring"));
    }

    #[test]
    fn sound_profile_patches_can_set_and_clear_event_choices_without_resetting_other_controls() {
        let mut m = Monitor::open(true);
        assert_eq!(json!(m.settings.normal_sound)["event_tones"], json!({}));
        patch_settings(&mut m, &json!({
            "normal_sound":{"event_tones":{"critical":"glass","likely_full":"mute"},"loop_enabled":true},
            "game_sound":{"event_tones":{"low":"click"}}
        })).unwrap();
        patch_settings(&mut m, &json!({"normal_sound":{"volume":52}})).unwrap();
        let prior = m.settings.normal_sound.clone();
        assert_eq!(prior.event_tones["critical"], "glass");
        assert_eq!(prior.event_tones["likely_full"], "mute");
        assert!(prior.playback.loop_enabled);
        for invalid in [
            json!({"life":"pulse"}),
            json!({"full":"../a.wav"}),
            json!({"low":"local-1"}),
            json!({"emergency":null}),
            json!({"today":12}),
            json!(null),
            json!(["air"]),
        ] {
            assert!(
                patch_settings(
                    &mut m,
                    &json!({"normal_sound":{"event_tones":invalid,"volume":10}})
                )
                .is_err()
            );
            assert_eq!(m.settings.normal_sound, prior);
        }
        assert!(
            patch_settings(
                &mut m,
                &json!({"game_sound":{"event_tones":{"full":"air"}}})
            )
            .is_err()
        );
        patch_settings(&mut m, &json!({"normal_sound":{"event_tones":{}}})).unwrap();
        assert!(m.settings.normal_sound.event_tones.is_empty());
        assert_eq!(m.settings.normal_sound.volume, 52);
        assert!(m.settings.normal_sound.playback.loop_enabled);
        assert_eq!(m.settings.game_sound.event_tones["low"], "click");
    }

    #[test]
    fn island_patches_are_independent_atomic_and_reject_invalid_geometry() {
        let mut m = Monitor::open(true);
        let before = json!(m.settings);
        patch_settings(
            &mut m,
            &json!({"island":{"enabled":true,"focus":"a","devices":["a"],"monitor":"display-A"}}),
        )
        .unwrap();
        patch_settings(
            &mut m,
            &json!({"island":{"edge":"right","opacity":85,"edge_inset":23}}),
        )
        .unwrap();
        let saved = json!(m.settings);
        assert_eq!(saved["island"]["focus"], "a");
        assert_eq!(saved["island"]["monitor"], "display-A");
        assert_eq!(saved["island"]["edge"], "right");
        assert_eq!(saved["island"]["edge_inset"], 23);
        assert_eq!(saved["island"]["inset"], before["island"]["inset"]);
        for (key, value) in before.as_object().unwrap() {
            if key != "island" {
                assert_eq!(&saved[key], value);
            }
        }
        for patch in [
            json!({"interaction":"unknown"}),
            json!({"edge_inset":65}),
            json!({"edge_inset":-1}),
            json!({"opacity":-1}),
            json!({"devices":[]}),
            json!({"enabled":"true"}),
            json!({"scale":9999}),
            json!({"badKey":true}),
            json!(null),
        ] {
            assert!(patch_settings(&mut m, &json!({"island":patch})).is_err());
            assert_eq!(json!(m.settings), saved);
        }
        patch_settings(&mut m, &json!({"island":{"focus":null,"devices":null}})).unwrap();
        assert!(m.settings.island.includes("b"));
        assert!(m.settings.island.focus.is_none());
    }

    #[test]
    fn game_overlay_patches_keep_positions_and_reject_invalid_combinations() {
        let mut m = Monitor::open(true);
        patch_settings(
            &mut m,
            &json!({ "game_overlay": {"enabled":true, "x":47, "devices":["a"]}}),
        )
        .unwrap();
        patch_settings(&mut m, &json!({ "game_overlay": {"opacity":80}})).unwrap();
        let overlay = m.settings.game_overlay.clone();
        assert!(overlay.enabled && overlay.includes("a") && !overlay.includes("b"));
        assert_eq!((overlay.x, overlay.opacity), (47, 80));
        for patch in [
            json!({"scale":0}),
            json!({"mode":"shortcut"}),
            json!({"monitor":3}),
            json!({"y":10001}),
            json!({"shortcut":"F5"}),
            json!({"extra":1}),
            json!(null),
        ] {
            assert!(patch_settings(&mut m, &json!({"game_overlay":patch})).is_err());
            assert_eq!(m.settings.game_overlay, overlay);
        }
        patch_settings(&mut m, &json!({"game_overlay":{"devices":null}})).unwrap();
        assert!(m.settings.game_overlay.includes("b"));
    }

    #[test]
    fn device_location_is_independent_of_monitoring_and_global_default() {
        use batteryhub::monitor::DisplayLocation::*;
        let mut m = Monitor::open(true);
        m.devices = batteryhub::demo();
        let d = &m.devices[0];
        let key = &d.key;
        for global in [false, true] {
            m.settings.dock_enabled = global;
            for (location, tray, bar) in [
                (Default, true, global),
                (Tray, true, false),
                (Taskbar, false, true),
                (Both, true, true),
            ] {
                m.settings.edit(key).display_location = location;
                let s: Settings = serde_json::from_value(json!(m.settings)).unwrap();
                assert!(s.visible(d));
                assert_eq!(s.in_tray(d), tray);
                assert_eq!(s.on_taskbar(d), bar);
            }
        }
        let min = m.minimum();
        assert!(min.is_some());
        for d in &m.devices {
            m.settings.edit(&d.key).display_location = Taskbar;
        }
        assert_eq!(m.minimum(), min);
        assert_eq!(m.tray_meter().0, None);
        assert_eq!(m.tray_reading().0, None);
    }

    #[test]
    fn device_card_layouts_can_request_estimates_independently() {
        let mut m = Monitor::open(true);
        let layouts = json!({
            "version":1,
            "byDevice": {
                "keyboard:1":{"overview":{"items":[{"kind":"runtime"}]}},
                "mouse:2":{"tray":{"items":[{"kind":"bar"}]}}
            }
        })
        .to_string();
        patch_settings(&mut m, &json!({"card_layouts":layouts})).unwrap();
        let restored: Settings = serde_json::from_value(json!(m.settings)).unwrap();
        assert_eq!(restored.card_layouts, layouts);
        assert!(layout_runtime(&layouts, Some("overview"), None));
        assert!(layout_runtime(&layouts, Some("settings"), None));
        assert!(!layout_runtime(&layouts, Some("hover"), None));
    }

    #[test]
    fn hover_runtime_follows_the_saved_canvas_and_preserves_other_designs() {
        let mut m = Monitor::open(true);
        let mut layouts = json!({
            "version":1,
            "overview":{"height":160, "items":[]},
            "tray":{"height":88, "items":[{"kind":"name"}]},
            "hover":{"height":270, "items":[{"kind":"runtime","font":"Segoe UI"}]},
            "byDevice": {
                "keyboard":{"hover":{"height":103, "items":[]}},
                "mouse":{"hover":{"height":199,"items":[{"kind":"runtime"}]}},
                "mic":{"tray":{"height":80, "items":[{"kind":"name"}]}}
            }
        });
        let saved = layouts.to_string();
        patch_settings(&mut m, &json!({"card_layouts":saved})).unwrap();
        patch_settings(
            &mut m,
            &json!({"hover_runtime":false, "card_runtime":false}),
        )
        .unwrap();
        let restored: Settings = serde_json::from_value(json!(m.settings)).unwrap();
        assert_eq!(restored.card_layouts, saved);
        let requests = |s: &str, key| layout_runtime(s, Some("hover"), Some(key));
        assert!(requests(&saved, "mouse"));
        assert!(requests(&saved, "mic"));
        assert!(requests(&saved, "other"));
        assert!(!requests(&saved, "keyboard"));
        // Group and pinned windows render tray rows only.
        assert!(!layout_runtime(&saved, Some("hover"), None));
        assert!(!layout_runtime(&saved, Some("overview"), None));
        assert!(layout_runtime(&saved, Some("settings"), None));
        assert!(layout_runtime(&saved, None, None));

        layouts["hover"] = json!(null);
        let device_only = layouts.to_string();
        assert!(requests(&device_only, "mouse"));
        assert!(!requests(&device_only, "mic"));
        assert!(layout_runtime(&device_only, Some("settings"), None));
        layouts["tray"]["items"] = json!([{"kind":"runtime"}]);
        let legacy = layouts.to_string();
        assert!(requests(&legacy, "other"));
        assert!(!requests(&legacy, "keyboard"));
        assert!(!requests(&legacy, "mic"));
        assert!(layout_runtime(&legacy, Some("hover"), None));
        patch_settings(&mut m, &json!({"card_layouts":""})).unwrap();
        assert!(m.settings.card_layouts.is_empty());
    }

    #[test]
    fn layout_and_position_roundtrip_and_invalid_patches_are_atomic() {
        let mut m = Monitor::open(true);
        let layouts =
            json!({"version":1, "tray":{"height":80,"items":[{"kind":"runtime"}]}}).to_string();
        let patch = json!({
            "card_layouts": layouts, "game_mode":"auto", "theme_light":"lagoon",
            "dock_position":{"monitor":"Display 2","x":7500,"y":10000},
            "tray_mode":"device", "tray_auto_show":false, "tray_style":"ring", "tray_color":"#ff8cb1",
            "device_tray_style":"device", "device_tray_color":"#22acc8", "tray_focus":"demo:mouse"
        });
        patch_settings(&mut m, &patch).unwrap();
        let stored: Settings = serde_json::from_value(json!(m.settings)).unwrap();
        assert!(layout_runtime(&stored.card_layouts, Some("hover"), None));
        assert!(!layout_runtime(
            &stored.card_layouts,
            Some("overview"),
            None
        ));
        for (key, value) in patch.as_object().unwrap() {
            assert_eq!(json!(stored)[key], *value);
        }
        for invalid in [
            json!({"tray_mode":"device2"}),
            json!({"tray_auto_show":"yes"}),
            json!({"device_tray_style":"invalid"}),
            json!({"device_tray_color":"#123"}),
            json!({"tray_focus":""}),
            json!({"single_tray_layout":{"items":[]}}),
            json!({"device_tray_layout":{"items":[]}}),
            json!({"single_tray_image":"ff"}),
            json!({"device_tray_image":"ff"}),
            json!({"card_layouts":"{}"}),
            json!({"game_mode":"on","tray_color":"yellow"}),
            json!({"dock_default_style":"unknown"}),
            json!({"dock_default_color":"nope"}),
            json!({"dock_default_label":"both"}),
            json!({"dock_size":"tiny"}),
            json!({"dock_gap":33}),
            json!({"dock_icon_size":15}),
            json!({"dock_ring_weight":151}),
            json!({"dock_ring_width":11}),
            json!({"tray_ring_width":11}),
            json!({"dock_symbol_weight":69}),
            json!({"tray_symbol_weight":151}),
            json!({"dock_ring_symbol":120}),
            json!({"dock_ring_track":0}),
        ] {
            assert!(patch_settings(&mut m, &invalid).is_err());
            assert_eq!(json!(m.settings), json!(stored));
        }
    }
}
