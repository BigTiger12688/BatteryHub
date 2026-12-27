//! Independent schedules for signed application installers and data-only rules.
use super::*;
#[cfg(not(feature = "ms-store"))]
use batteryhub::update::{self, SoftwareCheck};
use batteryhub::update::{TransferGuard, library};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Checks {
    software: Value,
    library: Value,
    notified: std::collections::BTreeMap<String, String>,
    #[serde(skip)]
    busy: bool,
    // Claim each startup check only once it actually acquires the shared slot.
    // A game or manual check can intervene between the two products.
    #[serde(skip)]
    software_started: bool,
    #[serde(skip)]
    library_started: bool,
    #[serde(skip)]
    cache_error: Option<String>,
}
impl Checks {
    fn started(&mut self, software: bool) -> &mut bool {
        if software {
            &mut self.software_started
        } else {
            &mut self.library_started
        }
    }

    // A postponed startup check remains due. A timer retry still follows
    // the user's current opt-in and interval, even if either changed in game.
    fn postpone(&mut self, software: bool, started: bool) {
        self.busy = false;
        *self.started(software) = started;
    }

    fn begin(
        &mut self,
        software: bool,
        automatic: bool,
        settings: &Settings,
        now: i64,
    ) -> Result<bool, String> {
        if automatic {
            let (app, rules) = scheduled(self, settings, now);
            let due = if software { app } else { rules };
            if !due {
                return Ok(false);
            }
        }
        if self.busy {
            return Err("更新检查正在进行中".into());
        }
        self.busy = true;
        *self.started(software) = true;
        Ok(true)
    }

    pub fn load(demo: bool) -> Self {
        if demo {
            return Self::default();
        }
        let mut state: Self = std::fs::read(data_dir().join("checks.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        state.cache_error = library::load().err();
        // The old startup accelerator duplicated all shipped rules on disk.
        // Retire it only after a successful load, never from read-only CLI tools.
        if state.cache_error.is_none() {
            let _ = std::fs::remove_file(data_dir().join("device-library.bin"));
        }
        state
    }
    pub fn view(&self) -> Value {
        json!({"software":self.software,"library":self.library,"active":library::status(),"busy":self.busy,"cacheError":self.cache_error})
    }
    fn mark_notice(&mut self, software: bool, row: &Value, automatic: bool, quiet: bool) -> bool {
        // A game can start while the update request is in flight. Muted
        // checks must not consume that version's once-per-channel notice.
        if !automatic || quiet || row["state"] != "available" {
            return false;
        }
        let (key, version) = if software {
            let Some(v) = row["version"].as_str().filter(|s| !s.trim().is_empty()) else {
                return false;
            };
            (
                if row["preview"] == true {
                    "preview"
                } else {
                    "stable"
                },
                v.to_owned(),
            )
        } else {
            let Some(v) = row["version"].as_u64().filter(|v| *v > 0) else {
                return false;
            };
            ("library", v.to_string())
        };
        if self.notified.get(key) == Some(&version) {
            return false;
        }
        self.notified.insert(key.to_owned(), version);
        true
    }
    fn save(&self) -> Result<(), String> {
        let dir = data_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let temp = dir.join("checks.tmp");
        std::fs::write(&temp, serde_json::to_vec(self).map_err(|e| e.to_string())?)
            .and_then(|_| std::fs::rename(temp, dir.join("checks.json")))
            .map_err(|e| e.to_string())
    }
}
fn due(last: &Value, hours: u64, now: i64) -> bool {
    let Some(t) = last["checked"].as_i64() else {
        return true;
    };
    let interval = if last["error"].is_string() {
        3600
    } else {
        hours.clamp(1, 168) as i64 * 3600
    };
    !(0..interval).contains(&now.saturating_sub(t))
}
fn query(
    software: bool,
    apply: bool,
    settings: &Settings,
    guard: &TransferGuard<'_>,
) -> Result<Value, String> {
    #[cfg(feature = "ms-store")]
    {
        let _ = settings;
        if software {
            return Err("Microsoft Store".into());
        }
    }
    #[cfg(not(feature = "ms-store"))]
    if software {
        return match update::check_channel_with(settings.preview_updates, guard)? {
            SoftwareCheck::NoRelease => Ok(json!({"state":"unpublished"})),
            SoftwareCheck::Current => Ok(json!({"state":"current"})),
            SoftwareCheck::Available(release) => {
                guard.checkpoint()?;
                let mut row = json!({"state":"available","version":release.version,"trusted":release.trusted()});
                // predownload_with verifies any existing file before returning.
                // Avoid re-reading the entire installer for a second hash.
                let downloaded = if settings.download_update && row["trusted"] == true {
                    match release.predownload_with(guard) {
                        Ok(()) => true,
                        Err(e) => {
                            row["downloadError"] = json!(e);
                            false
                        }
                    }
                } else {
                    release.downloaded()
                };
                row["downloaded"] = json!(downloaded);
                Ok(row)
            }
        };
    }
    let status = library::check_with(apply, guard)?;
    let state = if status.version == 0 {
        "unpublished"
    } else if !status.updated {
        "current"
    } else if apply {
        "installed"
    } else {
        "available"
    };
    Ok(json!({"state":state,"version":status.version,"count":status.count}))
}
pub fn run(app: &AppHandle, software: bool, apply: bool, automatic: bool) -> Result<Value, String> {
    let rt = app.state::<Runtime>();
    if automatic && (rt.stopped.load(Ordering::Acquire) || game::quiet(app)) {
        return Ok(Value::Null);
    }
    let settings = rt.guard().settings.clone();
    let started = {
        let mut c = rt.checks.lock().unwrap_or_else(|e| e.into_inner());
        if automatic
            && (rt.stopped.load(Ordering::Acquire) || rt.game_active.load(Ordering::Acquire))
        {
            return Ok(Value::Null);
        }
        let started = *c.started(software);
        if !c.begin(software, automatic, &settings, Utc::now().timestamp())? {
            return Ok(Value::Null);
        }
        started
    };
    let _ = app.emit("changed", ());
    let apply = apply || (!software && automatic && settings.auto_apply_library);
    let pause = || {
        automatic && (rt.stopped.load(Ordering::Acquire) || rt.game_active.load(Ordering::Acquire))
    };
    let guard = TransferGuard::new(&pause);
    let result = query(software, apply, &settings, &guard);
    // An interrupted transfer is neither a failed check nor a known version.
    // Keep the last verified state and resume from the regular scheduler.
    let installed = result
        .as_ref()
        .is_ok_and(|v| !software && v["state"] == "installed");
    if !installed && (guard.deferred() || pause() || (automatic && game::quiet(app))) {
        rt.checks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .postpone(software, started);
        let _ = app.emit("changed", ());
        return Ok(Value::Null);
    }
    let mut row = match &result {
        Ok(v) => v.clone(),
        Err(e) => json!({"state":"error","error":e}),
    };
    row["checked"] = json!(Utc::now().timestamp());
    let (save, notify) = {
        let mut c = rt.checks.lock().unwrap_or_else(|e| e.into_inner());
        c.busy = false;
        if software {
            row["preview"] = json!(settings.preview_updates);
            c.software = row.clone();
        } else {
            if row["state"] == "installed" {
                c.cache_error = None;
            }
            c.library = row.clone();
        }
        let notify = c.mark_notice(
            software,
            &row,
            automatic,
            rt.stopped.load(Ordering::Acquire) || rt.game_active.load(Ordering::Acquire),
        );
        (c.save(), notify)
    };
    if installed {
        rt.request();
        let _ = app.emit("device-arrival", ());
    }
    let _ = app.emit("changed", ());
    if notify && !rt.stopped.load(Ordering::Acquire) && !rt.game_active.load(Ordering::Acquire) {
        // A language switch may have completed while the request was in flight.
        let locale = rt.locale();
        let title = if software {
            batteryhub::localize::translate(
                &locale,
                "BatteryHub 有新版本",
                "A new version of BatteryHub is available",
            )
        } else {
            batteryhub::localize::translate(
                &locale,
                "设备库可更新",
                "Device library update available",
            )
        };
        let body = batteryhub::localize::translate(
            &locale,
            "请在设置的「更新」页面查看。",
            "Open Settings → Updates for details.",
        );
        crate::shell_tray::notify(app, title, body);
    }
    save?;
    result
}
#[cfg(not(feature = "ms-store"))]
pub fn installer(app: &AppHandle, version: &str, install: bool) -> Result<Value, String> {
    let rt = app.state::<Runtime>();
    let preview = rt.guard().settings.preview_updates;
    {
        let mut c = rt.checks.lock().unwrap_or_else(|e| e.into_inner());
        if c.busy
            || c.software["version"] != version
            || c.software["preview"] != preview
            || c.software["trusted"] != true
        {
            return Err("请重新检查更新并核对版本".into());
        }
        c.busy = true;
    }
    let _ = app.emit("changed", ());
    let result = (|| -> Result<(), String> {
        let SoftwareCheck::Available(update) = update::check_channel(preview)? else {
            return Err("版本已变化，请重新检查".into());
        };
        if version != update.version
            || !update.trusted()
            || rt.guard().settings.preview_updates != preview
        {
            return Err("请重新检查并确认版本".into());
        }
        if install {
            update.install()?;
        } else {
            update.predownload()?;
        }
        Ok(())
    })();
    let saved = {
        let mut c = rt.checks.lock().unwrap_or_else(|e| e.into_inner());
        c.busy = false;
        if result.is_ok() && !install {
            c.software["downloaded"] = json!(true);
            c.software["downloadError"] = Value::Null;
        }
        c.save()
    };
    let _ = app.emit("changed", ());
    result?;
    saved?;
    Ok(Value::Null)
}

// Each real desktop process checks both products once. The two persistent
// preferences only control subsequent checks while it remains open.
fn scheduled(c: &Checks, s: &Settings, now: i64) -> (bool, bool) {
    if c.busy {
        return (false, false);
    }
    (
        !cfg!(feature = "ms-store")
            && (!c.software_started
                || (s.auto_update
                    && (c.software["preview"] != s.preview_updates
                        || due(&c.software, s.check_hours, now)))),
        !c.library_started || (s.auto_library && due(&c.library, s.check_hours, now)),
    )
}

pub fn schedule(app: AppHandle) {
    thread::spawn(move || {
        let rt = app.state::<Runtime>();
        while !rt.stopped.load(Ordering::Acquire) {
            if rt.game_active.load(Ordering::Acquire) {
                thread::sleep(Duration::from_secs(8));
                continue;
            }
            let (software, rules) = {
                let m = rt.guard();
                let c = rt.checks.lock().unwrap_or_else(|e| e.into_inner());
                scheduled(&c, &m.settings, Utc::now().timestamp())
            };
            if software {
                let _ = run(&app, true, false, true);
            }
            if rules {
                let _ = run(&app, false, false, true);
            }
            thread::sleep(Duration::from_secs(8));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deferral_preserves_the_previous_check_and_does_not_opt_back_in() {
        let mut s = Settings {
            auto_library: false,
            ..Settings::default()
        };
        let last = json!({"version": 9, "checked": 100, "state": "current"});
        let mut c = Checks {
            library: last.clone(),
            ..Checks::default()
        };
        assert!(c.begin(false, true, &s, 120).unwrap());
        c.postpone(false, false);
        assert!(scheduled(&c, &s, 120).1);
        assert!(c.begin(false, true, &s, 120).unwrap());
        c.busy = false;
        assert!(!scheduled(&c, &s, 120).1);
        s.auto_library = true;
        assert!(c.begin(false, true, &s, 1_000_000).unwrap());
        s.auto_library = false;
        c.postpone(false, true);
        assert!(!scheduled(&c, &s, 1_000_000).1);
        assert_eq!(c.library, last);
        assert!(c.notified.is_empty());
    }
    #[test]
    fn update_toasts_deduplicate_per_channel_across_restarts() {
        let mut c: Checks = serde_json::from_str("{}").unwrap();
        let mut row = json!({"state":"available","version":"1.2.3","preview":false});
        assert!(!c.mark_notice(true, &row, false, false));
        assert!(!c.mark_notice(true, &row, true, true));
        assert!(c.mark_notice(true, &row, true, false));
        row["preview"] = true.into();
        assert!(c.mark_notice(true, &row, true, false));
        let lib = json!({"state":"available","version":9});
        assert!(!c.mark_notice(false, &lib, true, true));
        assert!(c.mark_notice(false, &lib, true, false));
        let mut c: Checks = serde_json::from_value(json!(c)).unwrap();
        assert!(!c.mark_notice(false, &lib, true, false));
        assert!(!c.mark_notice(true, &row, true, false));
        row["preview"] = false.into();
        assert!(!c.mark_notice(true, &row, true, false));
        row["version"] = "1.2.4".into();
        assert!(c.mark_notice(true, &row, true, false));
        assert!(!c.mark_notice(
            false,
            &json!({"state":"installed","version":10}),
            true,
            false
        ));
        assert!(c.mark_notice(
            false,
            &json!({"state":"available","version":10}),
            true,
            false
        ));
    }
    #[test]
    fn both_timers_default_on_but_preserve_an_explicit_opt_out() {
        for s in [
            Settings::default(),
            serde_json::from_value(json!({})).unwrap(),
        ] {
            assert!(s.auto_update && s.auto_library);
            assert_eq!(s.check_hours, 24);
            assert_eq!(
                scheduled(
                    &Checks {
                        software_started: true,
                        library_started: true,
                        ..Default::default()
                    },
                    &s,
                    100
                ),
                (!cfg!(feature = "ms-store"), true)
            );
        }
        let saved: Settings = serde_json::from_value(json!({"auto_update":false})).unwrap();
        assert!(!saved.auto_update && saved.auto_library);
    }

    #[test]
    fn startup_is_once_even_when_the_last_check_is_recent_or_timers_are_off() {
        for (app, lib) in [(true, true), (false, true), (true, false), (false, false)] {
            let s = Settings {
                auto_update: app,
                auto_library: lib,
                ..Settings::default()
            };
            let mut c = Checks {
                software: json!({"checked": 100, "preview": false}),
                library: json!({"checked": 100}),
                busy: true,
                ..Default::default()
            };
            assert_eq!(scheduled(&c, &s, 100), (false, false));
            assert!(!c.begin(false, true, &s, 100).unwrap());
            c.busy = false;
            assert_eq!(scheduled(&c, &s, 101), (!cfg!(feature = "ms-store"), true));
            assert_eq!(
                c.begin(true, true, &s, 101).unwrap(),
                !cfg!(feature = "ms-store")
            );
            c.busy = false;
            // A full-screen session interrupts the sequence after software.
            for tick in 1..=5 {
                assert_eq!(scheduled(&c, &s, 101 + 8 * tick), (false, true));
            }
            assert!(c.begin(false, true, &s, 150).unwrap());
            c.busy = false;
            for tick in 1..=450 {
                assert_eq!(scheduled(&c, &s, 150 + 8 * tick), (false, false));
            }
            assert_eq!(
                scheduled(&c, &s, 86500),
                (app && !cfg!(feature = "ms-store"), lib)
            );
        }
    }

    #[test]
    fn manual_check_claims_its_product_without_swallowing_the_other() {
        let mut c = Checks::default();
        let s = Settings {
            auto_update: false,
            auto_library: false,
            ..Default::default()
        };
        assert!(c.begin(false, false, &s, 100).unwrap());
        assert!(c.begin(false, false, &s, 100).is_err());
        assert!(!c.begin(true, true, &s, 100).unwrap());
        c.busy = false;
        assert!(!c.begin(false, true, &s, 101).unwrap());
        assert_eq!(scheduled(&c, &s, 101), (!cfg!(feature = "ms-store"), false));
        let restarted: Checks = serde_json::from_value(json!(&c)).unwrap();
        assert_eq!(
            scheduled(&restarted, &s, 102),
            (!cfg!(feature = "ms-store"), true)
        );
    }
    #[test]
    fn check_clock_survives_restart_and_handles_backward_clock() {
        assert!(due(&Value::Null, 24, 100));
        let last = json!({"checked":100});
        assert!(!due(&last, 24, 86499));
        assert!(due(&last, 24, 86500));
        assert!(due(&last, 24, 90));
        assert!(due(&json!({"checked":100,"error":"offline"}), 24, 3700));
    }
}
