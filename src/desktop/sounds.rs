//! Local alert sound library. Playback works without an open WebView.
//! Preview clicks are explicit. The monitor only plays newly raised alerts.
mod bank;
#[cfg(test)]
mod picker_test;
mod voice;
use super::{Runtime, battery_alerts::Notice};
use bank::{Item, Library, RATE};
use batteryhub::monitor::{
    Settings, data_dir,
    sounds::{Playback, valid},
};
use std::{
    collections::BTreeMap,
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
    // Building an imported clip can overlap a device edit. Track the last
    // invalidation per edited device so other queued alerts still play.
    global_change: u64,
    device_changes: BTreeMap<String, u64>,
}
impl Output {
    fn invalidate(&mut self, key: Option<&str>, epoch: u64) {
        if let Some(key) = key {
            self.device_changes.insert(key.to_owned(), epoch);
        } else {
            self.global_change = epoch;
            self.device_changes.clear();
        }
    }
    fn current(&self, key: &str, token: u64) -> bool {
        token
            >= self
                .device_changes
                .get(key)
                .copied()
                .unwrap_or(self.global_change)
    }
    fn accept(&self, priority: u8, now: Instant) -> bool {
        self.recent
            .as_ref()
            .is_none_or(|(until, previous, _)| now >= *until || priority < *previous)
    }
    fn allow_preview(&self, now: Instant, audition: &AtomicU64, token: u64) -> bool {
        self.recent
            .as_ref()
            .is_none_or(|(until, _, _)| now >= *until)
            && audition.load(Ordering::Acquire) == token
    }
    fn started_alert(&mut self, audition: &AtomicU64, until: Instant, priority: u8, key: &str) {
        // A preview decoding on another worker must not replace the alert,
        // even if decoding takes longer than the alert itself.
        audition.fetch_add(1, Ordering::AcqRel);
        self.recent = Some((until, priority, key.to_owned()));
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
        self.audition.fetch_add(1, Ordering::AcqRel);
        output.invalidate(None, self.epoch.fetch_add(1, Ordering::AcqRel) + 1);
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
        output.invalidate(key, self.epoch.fetch_add(1, Ordering::AcqRel) + 1);
        if output
            .recent
            .as_ref()
            .is_some_and(|(_, _, playing)| key.is_none_or(|k| k == playing))
        {
            output.recent = None;
            output.player.stop();
        }
    }
    fn play(
        &self,
        id: &str,
        volume: u8,
        playback: Playback,
        alert: Option<(u8, &str)>,
        token: u64,
        still_current: impl FnOnce() -> bool,
    ) -> Result<u32, String> {
        if !valid(id) || volume > 100 || !playback.valid() {
            return Err("sound_invalid".into());
        }
        let data = voice::sequence(self.samples(id)?, playback);
        let duration = (data.len() * 500 / RATE) as u32;
        let clip = voice::wave(&data, volume);
        // Loading an imported clip may outlive its battery event. Check
        // again before taking the output lock, never while holding it.
        if !still_current() {
            return Ok(0);
        }
        let mut out = self.output.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let accepted = match alert {
            Some((priority, key)) => out.current(key, token) && out.accept(priority, now),
            None => out.allow_preview(now, &self.audition, token),
        };
        if !accepted {
            return Ok(0);
        }
        if !out.player.play(clip) {
            return Err("sound_output".into());
        }
        if let Some((priority, key)) = alert {
            let until = now + Duration::from_millis(u64::from(duration.max(1250)));
            out.started_alert(&self.audition, until, priority, key);
        } else {
            out.recent = None;
        }
        Ok(duration)
    }
}

fn referenced(s: &Settings, id: &str) -> bool {
    s.normal_sound.references(id)
        || s.game_sound.references(id)
        || s.devices.values().any(|d| d.references_sound(id))
}

pub(super) fn on_alerts(app: &AppHandle, alerts: &[Notice], game: bool) {
    let rt = app.state::<Runtime>();
    let sounds = app.state::<Sounds>();
    let choice = {
        let m = rt.guard();
        let epoch = sounds.epoch.load(Ordering::Acquire);
        let playback = if game {
            m.settings.game_sound.playback
        } else {
            m.settings.normal_sound.playback
        };
        alerts
            .iter()
            .filter_map(|notice| {
                let (key, event) = notice.sound_event(&m)?;
                m.settings
                    .alert_sound(key, event, game)
                    .map(|(id, volume)| {
                        (
                            event.priority(),
                            id.to_owned(),
                            volume,
                            key.to_owned(),
                            playback,
                            epoch,
                            notice,
                        )
                    })
            })
            .min_by_key(|c| c.0)
    };
    if let Some((priority, id, volume, key, playback, epoch, notice)) = choice {
        let notice = notice.clone();
        let handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let rt = handle.state::<Runtime>();
            if rt.game_active.load(Ordering::Acquire) != game || rt.stopped.load(Ordering::Acquire)
            {
                return;
            }
            let sounds = handle.state::<Sounds>();
            let _ = sounds.play(&id, volume, playback, Some((priority, &key)), epoch, || {
                !rt.stopped.load(Ordering::Acquire)
                    && rt.game_active.load(Ordering::Acquire) == game
                    && (game || super::alert_placement::allowed())
                    && notice.sound_event(&rt.guard()).is_some()
            });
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

fn pick_audio(owner: *mut std::ffi::c_void) -> Result<Vec<u8>, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CommDlgExtendedError, GetOpenFileNameW, OFN_DONTADDTORECENT, OFN_EXPLORER,
        OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut file = vec![0u16; 32768];
    let filter:Vec<u16>="WAV, MP3, OGG, FLAC, M4A, AAC, OPUS, WEBM\0*.wav;*.mp3;*.ogg;*.flac;*.m4a;*.aac;*.opus;*.webm\0\0".encode_utf16().collect();
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    // Both buffers outlive the modal Win32 dialog. Cancellation is not an error.
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return match unsafe { CommDlgExtendedError() } {
            0 => Ok(Vec::new()),
            _ => Err("sound_picker".into()),
        };
    }
    let len = file.iter().position(|&c| c == 0).ok_or("sound_picker")?;
    bank::picked_file(&PathBuf::from(OsString::from_wide(&file[..len])))
}

#[tauri::command]
pub(super) async fn pick_sound(window: WebviewWindow) -> Result<tauri::ipc::Response, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let owner = window.hwnd().map_err(|_| "sound_picker")?;
        pick_audio(owner.0).map(tauri::ipc::Response::new)
    })
    .await
    .map_err(|_| "sound_picker")?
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
    playback: Option<Playback>,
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
            sounds.play(
                &id,
                volume,
                playback.unwrap_or_default(),
                None,
                token,
                || true,
            )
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
    use batteryhub::alerts::Alert;

    #[test]
    fn an_invalidated_alert_is_silent_after_preparing_its_clip() {
        let sounds = Sounds::new(true);
        let mut checked = false;
        let result = sounds.play(
            "glass",
            35,
            Playback::default(),
            Some((Alert::Low.priority(), "radio")),
            0,
            || {
                assert!(sounds.output.try_lock().is_ok());
                checked = true;
                false
            },
        );
        assert!(checked);
        assert_eq!(result.unwrap(), 0);
        assert!(sounds.output.lock().unwrap().recent.is_none());
    }
    #[test]
    fn an_alert_supersedes_pending_previews_but_new_previews_work_afterwards() {
        let mut out = Output::default();
        let sequence = AtomicU64::new(7);
        let now = Instant::now();
        let end = now + Duration::from_secs(8);
        assert!(out.allow_preview(now, &sequence, 7));
        out.started_alert(&sequence, end, Alert::Critical.priority(), "device");
        assert!(!out.allow_preview(now, &sequence, 7));
        assert!(!out.allow_preview(end, &sequence, 7));
        let next = sequence.fetch_add(1, Ordering::AcqRel) + 1;
        assert!(!out.allow_preview(end - Duration::from_millis(1), &sequence, next));
        assert!(out.allow_preview(end, &sequence, next));
        assert!(out.accept(Alert::Emergency.priority(), now));
    }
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
        assert_eq!(
            sounds
                .play("glass", 35, Playback::default(), None, 1, || true)
                .unwrap(),
            0
        );
        sounds.output.lock().unwrap().recent = Some((Instant::now(), 0, "mouse".into()));
        sounds.stop_audition(2);
        assert!(sounds.output.lock().unwrap().recent.is_some());
        assert_eq!(sounds.epoch.load(Ordering::Acquire), 0);
        sounds.alert_changed(Some("keyboard"));
        assert!(sounds.output.lock().unwrap().recent.is_some());
        sounds.alert_changed(Some("mouse"));
        assert!(sounds.output.lock().unwrap().recent.is_none());
        sounds.stop();
        assert_eq!(
            sounds
                .play("wood", 35, Playback::default(), None, 2, || true)
                .unwrap(),
            0
        );
        assert_eq!(
            sounds
                .play(
                    "wood",
                    35,
                    Playback::default(),
                    Some((0, "mouse")),
                    0,
                    || true
                )
                .unwrap(),
            0
        );
    }
    #[test]
    fn changing_one_device_invalidates_only_its_queued_alerts() {
        let sounds = Sounds::new(true);
        sounds.alert_changed(Some("a"));
        {
            let out = sounds.output.lock().unwrap();
            assert!(!out.current("a", 0));
            assert!(out.current("a", 1));
            assert!(out.current("b", 0));
        }
        sounds.alert_changed(Some("b"));
        assert!(sounds.output.lock().unwrap().current("a", 1));
        sounds.alert_changed(None);
        let out = sounds.output.lock().unwrap();
        assert!(!out.current("a", 1));
        assert!(!out.current("b", 2));
        assert!(out.current("a", 3));
        assert!(out.device_changes.is_empty());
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
        s.normal_sound.tone = "drop".into();
        s.normal_sound
            .event_tones
            .insert("likely_full".into(), id.clone());
        s.normal_sound.enabled = false;
        assert!(referenced(&s, &id));
        s.normal_sound.event_tones.clear();
        s.game_sound
            .event_tones
            .insert("critical".into(), id.clone());
        assert!(referenced(&s, &id));
        s.game_sound.event_tones.clear();
        assert!(!referenced(&s, &id));
        s.edit("wireless").hidden = true;
        s.edit("wireless").normal_sound = Some("mute".into());
        s.edit("wireless")
            .normal_event_tones
            .insert("charge_limit".into(), id.clone());
        assert!(referenced(&s, &id));
        s.edit("other")
            .game_event_tones
            .insert("emergency".into(), id.clone());
        s.edit("wireless").normal_event_tones.clear();
        assert!(referenced(&s, &id));
        s.edit("other").game_event_tones.clear();
        assert!(!referenced(&s, &id));
    }
}
