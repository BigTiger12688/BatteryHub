//! Local alert sound library. Playback works without an open WebView.
//! Preview clicks are explicit. The monitor only plays newly raised alerts.
mod bank;
mod voice;
use super::Runtime;
use bank::{Item, Library, RATE};
use batteryhub::{
    alerts::Alert,
    monitor::{Settings, data_dir, sounds::valid},
};
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Manager, WebviewWindow,
    ipc::{InvokeBody, Request},
};

#[derive(Default)]
struct Output {
    player: voice::Player,
    recent: Option<(Instant, u8, String)>,
}
impl Output {
    fn accept(&self, priority: u8, now: Instant) -> bool {
        self.recent
            .as_ref()
            .is_none_or(|(until, previous, _)| now >= *until || priority < *previous)
    }
}
pub(super) struct Sounds {
    library: Mutex<Library>,
    output: Mutex<Output>,
    epoch: AtomicU64,
    audition: AtomicU64,
}
impl Sounds {
    pub fn new(demo: bool) -> Self {
        Self {
            library: Mutex::new(Library::new((!demo).then(|| data_dir().join("sounds")))),
            output: Default::default(),
            epoch: AtomicU64::new(0),
            audition: AtomicU64::new(0),
        }
    }

    fn samples(&self, id: &str) -> Result<Vec<u8>, String> {
        if let Some(data) = voice::builtin(id) {
            return Ok(data);
        }
        self.library
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .samples(id)
    }

    pub fn stop(&self) {
        let mut output = self.output.lock().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::AcqRel);
        self.audition.fetch_add(1, Ordering::AcqRel);
        output.recent = None;
        output.player.stop();
    }
    // A delayed cleanup from the settings view must never silence a real
    // battery event or cancel a newer audition.
    fn stop_audition(&self, token: u64) {
        let mut output = self.output.lock().unwrap_or_else(|e| e.into_inner());
        if self.audition.load(Ordering::Acquire) == token && output.recent.is_none() {
            output.player.stop();
        }
    }
    pub fn alert_changed(&self, key: Option<&str>) {
        let mut output = self.output.lock().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::AcqRel);
        if output
            .recent
            .as_ref()
            .is_some_and(|(_, _, playing)| key.is_none_or(|k| playing == k))
        {
            output.recent = None;
            output.player.stop();
        }
    }
    fn play(
        &self,
        id: &str,
        volume: u8,
        alert: Option<(u8, &str)>,
        token: u64,
    ) -> Result<u32, String> {
        if !valid(id) || volume > 100 {
            return Err("sound_invalid".into());
        }
        let data = self.samples(id)?;
        let duration = (data.len() * 500 / RATE) as u32;
        let clip = voice::wave(&data, volume);
        let mut out = self.output.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let counter = if alert.is_some() {
            &self.epoch
        } else {
            &self.audition
        };
        if counter.load(Ordering::Acquire) != token
            || alert.is_some_and(|(p, _)| !out.accept(p, now))
        {
            return Ok(0);
        }
        if !out.player.play(clip) {
            return Err("sound_output".into());
        }
        out.recent = alert.map(|(p, key)| {
            (
                now + Duration::from_millis(u64::from(duration.max(1250))),
                p,
                key.to_owned(),
            )
        });
        Ok(duration)
    }
}

fn referenced(s: &Settings, id: &str) -> bool {
    s.normal_sound.tone == id
        || s.game_sound.tone == id
        || s.devices
            .values()
            .any(|d| d.normal_sound.as_deref() == Some(id) || d.game_sound.as_deref() == Some(id))
}

pub(super) fn on_alerts<'a>(
    app: &AppHandle,
    alerts: impl Iterator<Item = (&'a str, Alert)>,
    game: bool,
) {
    let rt = app.state::<Runtime>();
    let sounds = app.state::<Sounds>();
    let epoch = sounds.epoch.load(Ordering::Acquire);
    let choice = {
        let m = rt.guard();
        alerts
            .filter_map(|(key, event)| {
                m.settings
                    .alert_sound(key, event, game)
                    .map(|(id, volume)| (event.priority(), id.to_owned(), volume, key.to_owned()))
            })
            .min_by_key(|c| c.0)
    };
    if let Some((priority, id, volume, key)) = choice {
        let handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let rt = handle.state::<Runtime>();
            if rt.game_active.load(Ordering::Acquire) != game || rt.stopped.load(Ordering::Acquire)
            {
                return;
            }
            let sounds = handle.state::<Sounds>();
            let _ = sounds.play(&id, volume, Some((priority, &key)), epoch);
        });
    }
}

fn main_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("sound_invalid".into())
    }
}

#[tauri::command]
pub(super) async fn sound_library(window: WebviewWindow) -> Result<serde_json::Value, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        window
            .state::<Sounds>()
            .library
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .view()
    })
    .await
    .map_err(|_| "sound_missing".into())
}

#[tauri::command]
pub(super) async fn import_sound(
    window: WebviewWindow,
    request: Request<'_>,
) -> Result<Item, String> {
    main_only(&window)?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("sound_invalid".into());
    };
    if bytes.len() > 13 * 1024 * 1024 {
        return Err("sound_invalid".into());
    }
    let data = bytes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        window
            .state::<Sounds>()
            .library
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .import(&data)
    })
    .await
    .map_err(|_| "sound_write")?
}

#[tauri::command]
pub(super) async fn remove_sound(window: WebviewWindow, id: String) -> Result<(), String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        if referenced(&window.state::<Runtime>().guard().settings, &id) {
            return Err("sound_used".into());
        }
        window
            .state::<Sounds>()
            .library
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id)
    })
    .await
    .map_err(|_| "sound_write")?
}

#[tauri::command]
pub(super) async fn audition_sound(
    window: WebviewWindow,
    id: Option<String>,
    volume: u8,
) -> Result<u32, String> {
    main_only(&window)?;
    let token = window
        .state::<Sounds>()
        .audition
        .fetch_add(1, Ordering::AcqRel)
        + 1;
    tauri::async_runtime::spawn_blocking(move || {
        let sounds = window.state::<Sounds>();
        if let Some(id) = id {
            sounds.play(&id, volume, None, token)
        } else {
            sounds.stop_audition(token);
            Ok(0)
        }
    })
    .await
    .map_err(|_| "sound_output")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sound_bursts_are_coalesced_without_blocking_an_emergency() {
        let now = Instant::now();
        let out = Output {
            recent: Some((
                now + Duration::from_secs(1),
                Alert::Low.priority(),
                "keyboard".into(),
            )),
            ..Default::default()
        };
        assert!(out.accept(Alert::Emergency.priority(), now));
        assert!(!out.accept(Alert::Low.priority(), now));
        assert!(!out.accept(Alert::Full.priority(), now));
        assert!(out.accept(Alert::Low.priority(), now + Duration::from_secs(2)));
    }
    #[test]
    fn leaving_sounds_cancels_queued_previews_without_cutting_off_a_battery_alert() {
        let sounds = Sounds::new(true);
        sounds.audition.store(2, Ordering::Release);
        assert_eq!(sounds.play("glass", 35, None, 1).unwrap(), 0);
        sounds.output.lock().unwrap().recent = Some((Instant::now(), 0, "mouse".into()));
        sounds.stop_audition(2);
        assert!(sounds.output.lock().unwrap().recent.is_some());
        assert_eq!(sounds.epoch.load(Ordering::Acquire), 0);
        sounds.alert_changed(Some("keyboard"));
        assert!(sounds.output.lock().unwrap().recent.is_some());
        sounds.alert_changed(Some("mouse"));
        assert!(sounds.output.lock().unwrap().recent.is_none());
        sounds.stop();
        assert_eq!(sounds.play("wood", 35, None, 2).unwrap(), 0);
        assert_eq!(sounds.play("wood", 35, Some((0, "mouse")), 0).unwrap(), 0);
    }
    #[test]
    fn library_protects_references_even_on_an_offline_device() {
        let mut s = Settings::default();
        let id = format!("local-{}", "a".repeat(64));
        assert!(!referenced(&s, &id));
        s.edit("wireless").game_sound = Some(id.clone());
        assert!(referenced(&s, &id));
        s.edit("wireless").game_sound = None;
        s.normal_sound.tone = id.clone();
        assert!(referenced(&s, &id));
    }
}
