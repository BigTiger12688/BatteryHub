//! A single message queue owns and releases every optional RegisterHotKey.
//! No keyboard hook, input injection or global key polling.
use super::super::window_lifecycle;
use super::{Bar, Runtime, game};
use batteryhub::monitor::{GameOverlay, Shortcuts, parse_shortcut};
use std::{
    collections::BTreeMap,
    ptr::null_mut,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{
        GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
        UnregisterHotKey, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    },
    WindowsAndMessaging::{MSG, WM_HOTKEY},
};

pub(super) const GAME_ID: i32 = 0x4247;
const DESKTOP_ID: i32 = 0x4250;
const SUGGESTION_ID: i32 = 0x4270;

// Only on explicit first enable. Drop the temporary registration on this
// thread before returning. The owner still checks for races when binding.
pub(super) fn available_default(candidates: Vec<String>) -> Option<String> {
    let mut probe = Hotkey::default();
    candidates.into_iter().take(47).find(|candidate| {
        if !candidate.starts_with("Ctrl+Alt+") || candidate.len() > "Ctrl+Alt+F11".len() {
            return false;
        }
        probe.bind(SUGGESTION_ID, Some(candidate), false);
        probe.bound()
    })
}

fn held((mods, key): (u32, u32), down: impl Fn(u32) -> bool) -> bool {
    down(key)
        && [
            (MOD_CONTROL, VK_CONTROL),
            (MOD_ALT, VK_MENU),
            (MOD_SHIFT, VK_SHIFT),
        ]
        .into_iter()
        .all(|(flag, vk)| mods & flag == 0 || down(u32::from(vk)))
}

// WM_HOTKEY may not reach our queue during play. Only on an
// existing keyboard activity event, check the registered HUD combination.
// Never sample the keyboard on mouse movement, on a timer or on conflict.
#[derive(Default)]
pub(in crate::desktop) struct GameKeyEdge {
    held_key: Option<u32>,
}

impl GameKeyEdge {
    fn pressed(&mut self, chord: u32, down: impl Fn(u32) -> bool) -> bool {
        let primary = chord >> 16;
        if primary == 0 || !down(primary) {
            self.held_key = None;
            return false;
        }
        // A settings change may replace the shortcut between key events.
        // Repeating the same physical key is not a new press, even if the
        // modifiers changed. A different primary must work on its first press.
        if self.held_key.replace(primary) == Some(primary) {
            return false;
        }
        [
            (MOD_CONTROL, VK_CONTROL),
            (MOD_ALT, VK_MENU),
            (MOD_SHIFT, VK_SHIFT),
            (0, VK_LWIN),
            (0, VK_RWIN),
        ]
        .into_iter()
        .all(|(flag, vk)| down(u32::from(vk)) == (chord & flag != 0))
    }

    pub(in crate::desktop) fn keyboard_activity(&mut self, bar: &Bar, time: u32) {
        let chord = bar.game_chord.load(Ordering::Acquire);
        if self.pressed(chord, |vk| {
            // SAFETY: only the explicitly registered key and modifier states.
            unsafe { GetAsyncKeyState(vk as i32) < 0 }
        }) {
            Self::post(bar, time, chord);
        }
    }

    pub(super) fn post(bar: &Bar, time: u32, chord: u32) {
        let thread = bar.thread.load(Ordering::Acquire);
        if thread != 0 && thread != u32::MAX {
            // SAFETY: no borrowed data crosses threads. The receiver checks
            // that the same binding is still owned before acting.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    thread,
                    super::GAME_CHORD,
                    time as usize,
                    chord as isize,
                );
            }
        }
    }
}

fn lowest(m: &batteryhub::monitor::Monitor) -> String {
    m.visible()
        .filter(|d| d.live())
        .min_by_key(|d| d.percent)
        .map_or_else(|| "overview".to_owned(), |d| format!("device:{}", d.key))
}

pub(super) fn dispatch(app: &AppHandle, action: &str) {
    match action {
        "toggle" => window_lifecycle::toggle_shortcut(app),
        "refresh" | "pin" => super::super::tray_action(app, action),
        "lowest" => {
            let route = lowest(&app.state::<Runtime>().guard());
            window_lifecycle::reveal_shortcut(app, &route);
        }
        "game_page" => window_lifecycle::reveal_shortcut(app, "game"),
        "island_page" => window_lifecycle::reveal_shortcut(app, "island"),
        "overview" | "settings" | "history" | "profiles" | "capture" | "library" | "help"
        | "support" => window_lifecycle::reveal_shortcut(app, action),
        _ => {}
    }
}

#[derive(Default)]
pub(super) struct Hotkey {
    id: i32,
    requested: Option<(u32, u32)>,
    bound: bool,
}

impl Hotkey {
    pub fn update(&mut self, config: Option<&GameOverlay>, retry: bool) {
        self.bind(GAME_ID, config.and_then(|c| c.shortcut.as_deref()), retry);
    }
    fn bind(&mut self, id: i32, chord: Option<&str>, retry: bool) {
        let key = chord.and_then(parse_shortcut);
        if self.requested == key && (!retry || self.bound) {
            return;
        }
        self.unbind();
        self.requested = key;
        self.id = id;
        if let Some((mods, key)) = key {
            // SAFETY: bind to this thread's message queue, not a foreign window.
            self.bound =
                unsafe { RegisterHotKey(null_mut(), self.id, mods | MOD_NOREPEAT, key) != 0 };
        }
    }

    pub fn matches(&self, msg: &MSG) -> bool {
        msg.message == WM_HOTKEY
            && msg.hwnd.is_null()
            && msg.wParam == self.id as usize
            && self.bound
            && self.requested.is_some_and(|(mods, k)| {
                let p = msg.lParam as u32;
                p >> 16 == k && (p & 0xffff & !MOD_NOREPEAT) == mods
            })
    }

    pub fn chord(&self) -> u32 {
        self.requested
            .filter(|_| self.bound)
            .map_or(0, |(mods, key)| (key << 16) | mods)
    }

    pub fn key_down(&self) -> bool {
        self.bound
            && self.requested.is_some_and(|combo| {
                held(combo, |code| {
                    // SAFETY: no pointers, only the configured virtual keys.
                    unsafe { GetAsyncKeyState(code as i32) < 0 }
                })
            })
    }
    pub fn bound(&self) -> bool {
        self.bound
    }
    pub fn conflict(&self) -> bool {
        self.requested.is_some() && !self.bound
    }
    fn unbind(&mut self) {
        if self.bound {
            // SAFETY: only called for our own successful registration.
            unsafe {
                UnregisterHotKey(null_mut(), self.id);
            }
            self.bound = false;
        }
    }
}
impl Drop for Hotkey {
    fn drop(&mut self) {
        self.unbind();
    }
}

#[derive(Default)]
pub(super) struct DesktopKeys {
    keys: [Hotkey; Shortcuts::COUNT],
    config: Option<Shortcuts>,
    check: Option<Instant>,
    paused: bool,
}

fn effective_keys(s: &batteryhub::monitor::Settings, game: bool) -> Shortcuts {
    if !s.shortcuts_enabled || (game && s.game_keys_only) {
        return Shortcuts::default();
    }
    let mut keys = s.shortcuts.clone();
    if !s.island.enabled {
        keys.island = None;
    }
    keys
}

impl DesktopKeys {
    // Settings changes can coalesce before the owner thread wakes up. The HUD
    // binds first, so hand it a chord that a desktop action has just vacated.
    // Invalidating the snapshot also forces a fresh read if the change races
    // another wake-up or a queued WM_HOTKEY.
    pub fn release_hud_binding(&mut self, chord: Option<&str>) {
        let Some(next) = chord.and_then(parse_shortcut) else {
            return;
        };
        for key in &mut self.keys {
            if key.requested == Some(next) {
                key.bind(key.id, None, false);
                self.config = None;
            }
        }
    }

    fn reconcile(
        keys: &mut [Hotkey; Shortcuts::COUNT],
        config: &Shortcuts,
        paused: bool,
        retry: bool,
    ) -> BTreeMap<&'static str, &'static str> {
        // Release every outgoing binding before any registration, including
        // swaps. Keep unrelated bindings, in particular a held quick list.
        for (key, (action, chord)) in keys.iter_mut().zip(config.entries()) {
            if (paused && action != "quick") || key.requested != chord.and_then(parse_shortcut) {
                key.bind(key.id, None, false);
            }
        }
        let mut status = BTreeMap::new();
        for (idx, (action, chord)) in config.entries().into_iter().enumerate() {
            if let Some(key) = chord {
                let outcome = if paused && action != "quick" {
                    "paused"
                } else {
                    let reg = &mut keys[idx];
                    reg.bind(DESKTOP_ID + idx as i32, Some(key), retry);
                    if reg.bound() { "active" } else { "conflict" }
                };
                status.insert(action, outcome);
            }
        }
        status
    }

    // Check only this already-activated chord, never idle key state. The
    // first released modifier ends the momentary window just like the key.
    pub fn quick_bound(&self) -> bool {
        self.config.as_ref().is_some_and(|c| {
            self.keys
                .iter()
                .zip(c.entries())
                .any(|(key, (action, _))| action == "quick" && key.bound())
        })
    }
    pub fn quick_down(&self) -> bool {
        self.config.as_ref().is_some_and(|c| {
            self.keys
                .iter()
                .zip(c.entries())
                .find(|(_, (action, _))| *action == "quick")
                .is_some_and(|(key, _)| key.key_down())
        })
    }

    pub fn event(&self, msg: &MSG) -> Option<&'static str> {
        if msg.message != WM_HOTKEY {
            return None;
        }
        self.keys
            .iter()
            .zip(self.config.as_ref()?.entries())
            .find_map(|(key, (action, _))| {
                ((!self.paused || action == "quick") && key.matches(msg)).then_some(action)
            })
    }

    pub fn tick(
        &mut self,
        app: &AppHandle,
        notified: bool,
        retry: bool,
        request: Option<&'static str>,
    ) -> (u32, Option<&'static str>) {
        let now = Instant::now();
        let mut reset = false;
        let rt = app.state::<Runtime>();
        if notified || self.config.is_none() || retry || request.is_some() {
            let mut c = {
                let m = rt.guard();
                effective_keys(&m.settings, rt.game_active.load(Ordering::Acquire))
            };
            if !c.valid(None) {
                c = Default::default()
            }
            reset = self.config.as_ref() != Some(&c);
            if reset {
                self.config = Some(c)
            }
        }
        let c = self.config.as_ref().expect("initialized above");
        let has_keys = c
            .entries()
            .iter()
            .any(|(k, v)| *k != "quick" && v.is_some());
        let watch = has_keys && !rt.game_active.load(Ordering::Acquire);
        if !(retry
            || reset
            || request.is_some()
            || notified
            || self.check.is_some_and(|at| now >= at))
        {
            return (self.delay(now), None);
        }
        let paused = has_keys && (!watch || game::fullscreen());
        let changed = reset || self.paused != paused;
        if changed || retry {
            let status = Self::reconcile(&mut self.keys, c, paused, retry || reset);
            let bar = app.state::<Bar>();
            let mut saved = bar.shortcuts.lock().unwrap_or_else(|e| e.into_inner());
            if *saved != status {
                *saved = status;
                drop(saved);
                let _ = app.emit_to("main", "changed", ());
            }
            self.paused = paused;
        }
        self.check = watch.then(|| now + Duration::from_secs(1));
        let action = request.filter(|action| {
            !reset
                && (*action == "quick" || (!changed && !paused))
                && !rt.stopped.load(Ordering::Acquire)
        });
        (self.delay(now), action)
    }
    fn delay(&self, now: Instant) -> u32 {
        self.check.map_or(u32::MAX, |at| {
            at.saturating_duration_since(now).as_millis().max(1) as u32
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Preferred keys in the picker. Keep all desktop actions and the game
    // overlay enabled together so a duplicate default cannot go unnoticed.
    fn all_shortcuts(prefix: &str) -> (Shortcuts, GameOverlay) {
        let chord = |key: &str| Some(format!("{prefix}+{key}"));
        let desktop = Shortcuts {
            quick: chord("Q"),
            overview: chord("O"),
            history: chord("H"),
            settings: chord("S"),
            island: chord("I"),
            toggle: chord("W"),
            lowest: chord("L"),
            refresh: chord("R"),
            pin: chord("P"),
            game_page: chord("G"),
            island_page: chord("D"),
            profiles: chord("C"),
            library: chord("V"),
            capture: chord("U"),
            help: chord("F1"),
            support: chord("A"),
        };
        let overlay = GameOverlay {
            shortcut: chord("B"),
            ..Default::default()
        };
        assert!(desktop.valid(overlay.shortcut.as_deref()));
        (desktop, overlay)
    }

    #[test]
    fn master_and_game_filters_do_not_erase_saved_bindings() {
        let mut s = batteryhub::monitor::Settings::default();
        let (desktop, hud) = all_shortcuts("Ctrl+Alt");
        s.shortcuts = desktop.clone();
        s.game_overlay = hud.clone();
        s.island.enabled = true;
        assert_eq!(effective_keys(&s, false), desktop);
        s.game_keys_only = true;
        assert!(!effective_keys(&s, true).configured());
        assert_eq!(effective_keys(&s, false), desktop);
        s.shortcuts_enabled = false;
        let restored: batteryhub::monitor::Settings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(!effective_keys(&restored, false).configured());
        assert!(!effective_keys(&restored, true).configured());
        assert_eq!(restored.shortcuts, desktop);
        assert_eq!(restored.game_overlay.shortcut, hud.shortcut);
        assert!(restored.game_keys_only);
    }

    fn message(id: i32, binding: &str) -> MSG {
        let (mods, key) = parse_shortcut(binding).unwrap();
        MSG {
            message: WM_HOTKEY,
            wParam: id as usize,
            lParam: ((key << 16) | mods) as isize,
            ..Default::default()
        }
    }

    #[test]
    fn desktop_routes_respect_game_pause_except_for_quick_view() {
        for prefix in ["Ctrl+Alt", "Ctrl", "Alt", "Shift"] {
            let (config, overlay) = all_shortcuts(prefix);
            // Synthetic bindings must never unregister a real shortcut.
            let mut desk = std::mem::ManuallyDrop::new(DesktopKeys {
                config: Some(config.clone()),
                ..Default::default()
            });
            for (index, (_, binding)) in config.entries().into_iter().enumerate() {
                let key = &mut desk.keys[index];
                key.id = DESKTOP_ID + index as i32;
                key.requested = binding.and_then(parse_shortcut);
                key.bound = true;
            }
            for paused in [false, true, false] {
                desk.paused = paused;
                for (index, (action, binding)) in config.entries().into_iter().enumerate() {
                    let msg = message(DESKTOP_ID + index as i32, binding.unwrap());
                    let expected = (!paused || action == "quick").then_some(action);
                    assert_eq!(desk.event(&msg), expected);
                }
                let game = message(GAME_ID, overlay.shortcut.as_deref().unwrap());
                assert_eq!(desk.event(&game), None);
            }
            drop(desk.config.take());
        }
    }

    #[test]
    fn handoff_compares_normalized_keys_and_invalidates_only_the_old_owner() {
        let mut desk = DesktopKeys {
            config: Some(Shortcuts {
                quick: Some("Ctrl+Alt+Q".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        desk.keys[0].requested = parse_shortcut("Ctrl+Alt+Q");
        desk.release_hud_binding(None);
        desk.release_hud_binding(Some("Ctrl+Q"));
        assert!(desk.config.is_some());
        assert_eq!(desk.keys[0].requested, parse_shortcut("Ctrl+Alt+Q"));
        desk.release_hud_binding(Some("Alt+Ctrl+Q"));
        assert!(desk.config.is_none());
        assert_eq!(desk.keys[0].requested, None);
    }

    // Only run on the non-interactive desktop, with three keys Windows has
    // just confirmed are free. No key presses or window messages are sent.
    fn verify_hotkey_handoff(bindings: &[String]) {
        let mut desk = DesktopKeys::default();
        let mut hud = Hotkey::default();
        let mut c = Shortcuts {
            quick: Some(bindings[0].clone()),
            overview: Some(bindings[1].clone()),
            ..Default::default()
        };
        let mut overlay = GameOverlay {
            shortcut: Some(bindings[2].clone()),
            ..Default::default()
        };
        desk.config = Some(c.clone());
        let status = DesktopKeys::reconcile(&mut desk.keys, &c, false, false);
        assert_eq!(status["quick"], "active");
        assert_eq!(status["overview"], "active");
        hud.update(Some(&overlay), false);
        assert!(hud.bound());

        // A notification for two rapid edits may arrive as a single snapshot.
        // Reproduce the conflict that registering the HUD first would cause.
        std::mem::swap(&mut c.quick, &mut overlay.shortcut);
        let mut probe = Hotkey::default();
        probe.bind(0x4401, overlay.shortcut.as_deref(), false);
        assert!(probe.conflict());
        desk.release_hud_binding(overlay.shortcut.as_deref());
        hud.update(Some(&overlay), false);
        assert!(hud.bound());
        let status = DesktopKeys::reconcile(&mut desk.keys, &c, true, false);
        assert_eq!(status["quick"], "active");
        assert_eq!(status["overview"], "paused");
        probe.bind(0x4401, c.overview.as_deref(), false);
        assert!(
            probe.bound(),
            "the full-screen app must be free to take this key"
        );
        assert_eq!(
            DesktopKeys::reconcile(&mut desk.keys, &c, false, false)["overview"],
            "conflict"
        );
        drop(probe);
        let status = DesktopKeys::reconcile(&mut desk.keys, &c, false, true);
        assert_eq!(status["overview"], "active");
        assert_eq!(status["quick"], "active");
        std::mem::swap(&mut c.quick, &mut c.overview);
        let status = DesktopKeys::reconcile(&mut desk.keys, &c, false, false);
        assert_eq!(status["overview"], "active");
        assert_eq!(status["quick"], "active");
        assert!(hud.bound());
    }

    #[test]
    #[ignore = "requires Windows permission to create a private desktop"]
    fn native_shortcut_registration_conflict_retry_and_release() {
        use std::{ptr::null, thread};
        use windows_sys::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED;
        use windows_sys::Win32::System::StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, DESKTOP_CREATEWINDOW, DESKTOP_READOBJECTS,
            DESKTOP_WRITEOBJECTS, SetThreadDesktop,
        };

        // Session-wide reservations still apply on a private desktop. Verify
        // the conflict, then simulate the user picking another unused key.
        fn resolve(key: &mut Hotkey, requested: &str) -> String {
            if key.bound() {
                return requested.into();
            }
            let error = std::io::Error::last_os_error();
            assert!(key.conflict());
            assert_eq!(
                error.raw_os_error(),
                Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32),
                "{requested}"
            );
            let (mods, _) = requested.rsplit_once('+').unwrap();
            for letter in "EFJKMNTXYZ0123456789".chars() {
                let alternative = format!("{mods}+{letter}");
                key.bind(key.id, Some(&alternative), true);
                if key.bound() {
                    eprintln!("{requested} reserved: {error}. Tested {alternative}");
                    return alternative;
                }
            }
            panic!("no available alternative for {requested}");
        }

        let name: Vec<_> = format!("BatteryHubHotkeys-{}\0", std::process::id())
            .encode_utf16()
            .collect();
        let rights = DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS;
        // SAFETY: private, non-interactive desktop without switch rights. No
        // keystrokes or window messages are sent to the user's desktop.
        let desktop = unsafe { CreateDesktopW(name.as_ptr(), null(), null(), 0, rights, null()) };
        assert!(!desktop.is_null(), "{:?}", std::io::Error::last_os_error());
        let handle = desktop as usize;
        let result = thread::spawn(move || {
            // SAFETY: this worker has no other GUI state, and exits before close.
            assert_ne!(unsafe { SetThreadDesktop(handle as _) }, 0);
            for prefix in [
                "Ctrl+Alt",
                "Ctrl",
                "Alt",
                "Shift",
                "Ctrl+Shift",
                "Alt+Shift",
                "Ctrl+Alt+Shift",
            ] {
                let (config, overlay) = all_shortcuts(prefix);
                let mut desk = DesktopKeys {
                    config: Some(config.clone()),
                    ..Default::default()
                };
                let mut hud = Hotkey::default();
                let mut bindings = Vec::new();
                for (index, (action, binding)) in config.entries().into_iter().enumerate() {
                    let id = DESKTOP_ID + index as i32;
                    desk.keys[index].bind(id, binding, false);
                    let actual = resolve(&mut desk.keys[index], binding.unwrap());
                    let msg = message(id, &actual);
                    assert_eq!(desk.event(&msg), Some(action));
                    bindings.push(actual);
                }
                hud.update(Some(&overlay), false);
                let actual = resolve(&mut hud, overlay.shortcut.as_deref().unwrap());
                let game = message(GAME_ID, &actual);
                assert!(hud.matches(&game));
                assert_eq!(desk.event(&game), None);
                bindings.push(actual);

                if prefix == "Ctrl+Alt" {
                    assert_eq!(available_default(bindings.clone()), None);
                    // Match the full picker, including digits and F-keys when
                    // the active actions and other apps occupy the letters.
                    let candidates = ('A'..='Z')
                        .chain('0'..='9')
                        .map(|key| format!("Ctrl+Alt+{key}"))
                        .chain((1..=11).map(|n| format!("Ctrl+Alt+F{n}")))
                        .collect();
                    let picked = available_default(candidates).expect("a free default shortcut");
                    assert!(!bindings.contains(&picked));
                    eprintln!("Free suggestion with 17 actions in use: {picked}");
                    let mut owner = Hotkey::default();
                    owner.bind(0x4400, Some(&picked), false);
                    assert!(owner.bound(), "the suggestion must not retain the key");
                }

                // A second set of registrations must fail until Drop releases
                // the first set, then succeed on explicit retry.
                let mut probes = Vec::new();
                for (i, binding) in bindings.iter().enumerate() {
                    let mut probe = Hotkey::default();
                    probe.bind(0x4300 + i as i32, Some(binding), false);
                    assert!(probe.conflict(), "{binding:?}");
                    probes.push((probe, binding));
                }
                // Master-off must release every chord with the owners still
                // alive. In game-only mode only the HUD keeps its key.
                let mut settings = batteryhub::monitor::Settings {
                    shortcuts: config.clone(),
                    game_keys_only: true,
                    ..Default::default()
                };
                let filtered = effective_keys(&settings, true);
                DesktopKeys::reconcile(&mut desk.keys, &filtered, true, false);
                assert!(desk.keys.iter().all(|k| !k.bound()) && hud.bound());
                settings.shortcuts_enabled = false;
                let filtered = effective_keys(&settings, false);
                DesktopKeys::reconcile(&mut desk.keys, &filtered, false, false);
                hud.update(None, false);
                assert!(!hud.matches(&game));
                for (mut probe, binding) in probes {
                    probe.bind(probe.id, Some(binding), true);
                    assert!(probe.bound(), "{binding:?}");
                }
                verify_hotkey_handoff(&bindings);
                eprintln!(
                    "{prefix}: {} shortcuts registered, routed and released",
                    bindings.len()
                );
            }
        })
        .join();
        // SAFETY: any Hotkey, including on panic, was dropped on the worker.
        assert_ne!(unsafe { CloseDesktop(desktop) }, 0);
        result.unwrap();
    }

    #[test]
    fn releasing_any_required_key_ends_a_hold() {
        for (prefix, keys) in [
            ("Ctrl", vec![VK_CONTROL]),
            ("Alt", vec![VK_MENU]),
            ("Shift", vec![VK_SHIFT]),
            ("Ctrl+Alt", vec![VK_MENU, VK_CONTROL]),
            ("Alt+Shift", vec![VK_MENU, VK_SHIFT]),
            ("Ctrl+Shift", vec![VK_CONTROL, VK_SHIFT]),
            ("Ctrl+Alt+Shift", vec![VK_MENU, VK_CONTROL, VK_SHIFT]),
        ] {
            let combo = parse_shortcut(&format!("{prefix}+F11")).unwrap();
            let mut down = keys.into_iter().map(u32::from).collect::<Vec<_>>();
            down.push(combo.1);
            assert!(held(combo, |k| down.contains(&k)));
            for released in down.iter().copied() {
                assert!(!held(combo, |k| k != released));
            }
        }
    }

    #[test]
    fn lowest_skips_invalid_cached_sleeping_and_hidden_devices() {
        let mut m = batteryhub::monitor::Monitor::default();
        let sample = |k: &str, percent| batteryhub::Device {
            key: k.to_owned(),
            percent,
            ..Default::default()
        };
        m.devices = vec![
            sample("visible", 55),
            sample("second", 29),
            sample("hidden", 0),
            batteryhub::Device {
                cached_at: Some(100),
                ..sample("stale", 7)
            },
            batteryhub::Device {
                asleep: true,
                ..sample("sleep", 12)
            },
            sample("invalid", -1),
        ];
        m.settings.edit("hidden").hidden = true;
        assert_eq!(lowest(&m), "device:second");
        m.devices.drain(..2);
        assert_eq!(lowest(&m), "overview");
    }

    #[test]
    fn game_activity_requires_a_fresh_exact_chord_and_ignores_auto_repeat() {
        let combo = (0x42 << 16) | MOD_CONTROL | MOD_SHIFT;
        let mut edge = GameKeyEdge::default();
        assert!(!edge.pressed(0, |_| panic!("no registered hotkey")));
        let exact = |k| [0x42, VK_CONTROL as u32, VK_SHIFT as u32].contains(&k);
        for extra in [VK_LWIN, VK_RWIN, VK_MENU] {
            assert!(!edge.pressed(combo, |k| exact(k) || k == u32::from(extra)));
            assert!(!edge.pressed(combo, exact));
            assert!(!edge.pressed(combo, |_| false));
        }
        assert!(!edge.pressed(combo, |k| k == 0x42));
        assert!(!edge.pressed(combo, |k| k != 0x42 && exact(k)));
        assert!(edge.pressed(combo, exact));
        assert!(!edge.pressed(combo, exact));
        assert!(!edge.pressed(combo, |_| false));
        assert!(edge.pressed(combo, exact));
    }

    #[test]
    fn game_chord_rebinding_while_held_tracks_the_primary_key() {
        let mut edge = GameKeyEdge::default();
        let b = (0x42 << 16) | MOD_CONTROL;
        let f = (0x46 << 16) | MOD_CONTROL;
        let held = |k| [0x42, 0x46, u32::from(VK_CONTROL)].contains(&k);
        assert!(edge.pressed(b, held));
        assert!(!edge.pressed(b | MOD_SHIFT, |k| held(k) || k == u32::from(VK_SHIFT)));
        assert!(edge.pressed(f, held));
        assert!(!edge.pressed(f, held));
        assert!(!edge.pressed(0, |_| panic!("disabled shortcut")));
        assert!(edge.pressed(f, held));
    }

    #[test]
    fn hotkey_routes_require_matching_id_modifiers_and_key() {
        let key = Hotkey {
            id: DESKTOP_ID,
            requested: Some((3, 0x42)),
            bound: true,
        };
        // A synthetic binding owns no registration to be released on drop.
        let mut key = std::mem::ManuallyDrop::new(key);
        let mut msg = MSG {
            message: WM_HOTKEY,
            wParam: DESKTOP_ID as usize,
            lParam: (0x42 << 16) | 3,
            ..Default::default()
        };
        assert!(key.matches(&msg));
        msg.wParam = GAME_ID as usize;
        assert!(!key.matches(&msg));
        msg.wParam = DESKTOP_ID as usize;
        msg.lParam = (0x43 << 16) | 3;
        assert!(!key.matches(&msg));
        msg.lParam = (0x42 << 16) | 6;
        assert!(!key.matches(&msg));
        msg.lParam = (0x42 << 16) | 3 | MOD_NOREPEAT as isize;
        assert!(key.matches(&msg));
        key.requested = parse_shortcut("Ctrl+B");
        assert!(!key.matches(&msg));
        msg.lParam = (0x42 << 16) | MOD_CONTROL as isize;
        assert!(key.matches(&msg));
    }
}
