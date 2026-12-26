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
    recent: Option<(Instant, u8)>,
}
impl Output {
    fn accept(&self, priority: u8, now: Instant) -> bool {
        self.recent
            .is_none_or(|(until, previous)| now >= until || priority < previous)
    }
}
pub(super) struct Sounds {
    library: Mutex<Library>,
    output: Mutex<Output>,
    epoch: AtomicU64,
}
impl Sounds {
    pub fn new(demo: bool) -> Self {
        Self {
            library: Mutex::new(Library::new((!demo).then(|| data_dir().join("sounds")))),
            output: Default::default(),
            epoch: AtomicU64::new(0),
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
        self.epoch.fetch_add(1, Ordering::AcqRel);
        let mut output = self.output.lock().unwrap_or_else(|e| e.into_inner());
        output.recent = None;
        output.player.stop();
    }
    fn play(&self, id: &str, volume: u8, priority: Option<u8>, epoch: u64) -> Result<u32, String> {
        if !valid(id) || volume > 100 {
            return Err("sound_invalid".into());
        }
        let data = self.samples(id)?;
        let duration = (data.len() * 500 / RATE) as u32;
        let clip = voice::wave(&data, volume);
        let mut out = self.output.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if self.epoch.load(Ordering::Acquire) != epoch
            || priority.is_some_and(|p| !out.accept(p, now))
        {
            return Ok(0);
        }
        if !out.player.play(clip) {
            return Err("sound_output".into());
        }
        out.recent = priority.map(|p| {
            (
                now + Duration::from_millis(u64::from(duration.max(1250))),
                p,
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
                    .map(|(id, volume)| (event.priority(), id.to_owned(), volume))
            })
            .min_by_key(|c| c.0)
    };
    if let Some((priority, id, volume)) = choice {
        let handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let rt = handle.state::<Runtime>();
            if rt.game_active.load(Ordering::Acquire) != game || rt.stopped.load(Ordering::Acquire)
            {
                return;
            }
            let sounds = handle.state::<Sounds>();
            let _ = sounds.play(&id, volume, Some(priority), epoch);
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
    let epoch = window
        .state::<Sounds>()
        .epoch
        .fetch_add(1, Ordering::AcqRel)
        + 1;
    tauri::async_runtime::spawn_blocking(move || {
        let sounds = window.state::<Sounds>();
        if let Some(id) = id {
            sounds.play(&id, volume, None, epoch)
        } else {
            if sounds.epoch.load(Ordering::Acquire) == epoch {
                sounds.stop();
            }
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
            recent: Some((now + Duration::from_secs(1), Alert::Low.priority())),
            ..Default::default()
        };
        assert!(out.accept(Alert::Emergency.priority(), now));
        assert!(!out.accept(Alert::Low.priority(), now));
        assert!(!out.accept(Alert::Full.priority(), now));
        assert!(out.accept(Alert::Low.priority(), now + Duration::from_secs(2)));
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
