//! A single message queue owns and releases every optional RegisterHotKey.
//! No keyboard hook, input injection or global key polling.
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
        UnregisterHotKey, VK_CONTROL, VK_MENU, VK_SHIFT,
    },
    WindowsAndMessaging::{MSG, WM_HOTKEY},
};

const GAME_ID: i32 = 0x4247;
const DESKTOP_ID: i32 = 0x4250;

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

fn lowest(m: &batteryhub::monitor::Monitor) -> String {
    m.visible()
        .filter(|d| d.live())
        .min_by_key(|d| d.percent)
        .map_or_else(|| "overview".to_owned(), |d| format!("device:{}", d.key))
}

pub(super) fn dispatch(app: &AppHandle, action: &str) {
    match action {
        "toggle" => super::super::window_lifecycle::toggle(app),
        "refresh" | "pin" => super::super::tray_action(app, action),
        "lowest" => {
            let route = lowest(&app.state::<Runtime>().guard());
            super::reveal(app, &route);
        }
        "game_page" => super::reveal(app, "game"),
        "island_page" => super::reveal(app, "island"),
        "overview" | "settings" | "history" | "profiles" | "capture" | "library" | "help"
        | "support" => super::reveal(app, action),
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

    pub fn key_down(&self) -> bool {
        self.bound
            && self.requested.is_some_and(|(_, code)| {
                // SAFETY: virtual key of the user-configured shortcut.
                unsafe {
                    windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(code as i32)
                        < 0
                }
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

impl DesktopKeys {
    // Check only this already-activated chord, never idle key state. The
    // first released modifier ends the momentary window just like the key.
    pub fn quick_down(&self) -> bool {
        self.config.as_ref().is_some_and(|c| {
            self.keys
                .iter()
                .zip(c.entries())
                .find(|(_, (action, _))| *action == "quick")
                .is_some_and(|(key, _)| {
                    key.bound
                        && key.requested.is_some_and(|combo| {
                            held(combo, |code| {
                                // SAFETY: no pointers, only the configured virtual keys.
                                unsafe { GetAsyncKeyState(code as i32) < 0 }
                            })
                        })
                })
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
                let mut shortcuts = m.settings.shortcuts.clone();
                if !m.settings.island.enabled {
                    shortcuts.island = None
                }
                shortcuts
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
            if reset || paused {
                // Unbind before reassignment so two simultaneous changes can swap keys.
                for (k, (action, _)) in self.keys.iter_mut().zip(c.entries()) {
                    if reset || action != "quick" {
                        k.bind(k.id, None, false)
                    }
                }
            }
            let mut status = BTreeMap::new();
            for (idx, (action, chord)) in c.entries().into_iter().enumerate() {
                if let Some(key) = chord {
                    let reg = &mut self.keys[idx];
                    // A deliberately held list never steals focus. This is
                    // the only desktop shortcut allowed over a game.
                    let suspended = paused && action != "quick";
                    if !suspended {
                        reg.bind(DESKTOP_ID + idx as i32, Some(key), retry)
                    }
                    let outcome = if suspended {
                        "paused"
                    } else if reg.bound() {
                        "active"
                    } else {
                        "conflict"
                    };
                    status.insert(action, outcome);
                }
            }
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

    #[test]
    fn releasing_any_required_key_closes_a_quick_view() {
        for (prefix, keys) in [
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
    fn hotkey_routes_require_matching_id_modifiers_and_key() {
        let key = Hotkey {
            id: DESKTOP_ID,
            requested: Some((3, 0x42)),
            bound: true,
        };
        // A synthetic binding owns no registration to be released on drop.
        let key = std::mem::ManuallyDrop::new(key);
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
    }
}
