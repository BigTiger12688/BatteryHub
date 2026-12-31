//! This is a desktop startup action, never a settings default or migration.
use super::{Monitor, load, save};
use chrono::{Datelike, NaiveDate};
use serde_json::{Map, Value, json};
use std::{fs, io, io::Write, path::Path};

const THEME: &str = "new-year-2027";
const MARKER: &str = "new-year-2027.json";

fn celebration(today: NaiveDate) -> bool {
    matches!(
        (today.year(), today.month(), today.day()),
        (2026, 12, 31) | (2027, 1, 1..=7)
    )
}

impl Monitor {
    /// Called once by the primary desktop or tray process, before any windows open.
    pub fn apply_new_year_theme(&mut self, today: NaiveDate) -> io::Result<()> {
        let Some(dir) = &self.dir else {
            // Includes read-only startup after an error loading the user's files.
            return Ok(());
        };
        if self.demo || !celebration(today) {
            return Ok(());
        }
        let marker = dir.join(MARKER);
        if marker.try_exists()? {
            return Ok(());
        }

        // Keep unknown fields and personal designs intact. A missing file or
        // installer-only language choice needs all the resolved first-run values.
        let path = dir.join("settings.json");
        let fields: Map<String, Value> = load(&path)?;
        let initialize = fields.keys().all(|key| key == "language");
        let mut next = if initialize {
            serde_json::to_value(&self.settings)?
        } else {
            Value::Object(fields)
        };
        next["dark"] = true.into();
        next["theme_dark"] = THEME.into();

        if !self.claim_new_year(dir)? {
            return Ok(());
        }
        // Commit before changing live state. On failure a later launch may retry.
        if let Err(e) = save(&path, &next) {
            let _ = fs::remove_file(marker);
            return Err(e);
        }
        self.settings.dark = Some(true);
        self.settings.theme_dark = THEME.into();
        if initialize {
            self.settings_dirty = false;
        }
        Ok(())
    }

    /// A manual selection during the event wins even if startup failed to
    /// save the theme or this process has been running since before the event.
    pub fn remember_manual_theme(&self, today: NaiveDate) -> io::Result<()> {
        if !self.demo
            && celebration(today)
            && let Some(dir) = &self.dir
        {
            self.claim_new_year(dir)?;
        }
        Ok(())
    }

    // Keep the first choice separate from settings imports and reset/undo.
    fn claim_new_year(&self, dir: &Path) -> io::Result<bool> {
        let marker = dir.join(MARKER);
        let previous = serde_json::to_vec(&json!({
            "dark": self.settings.dark,
            "theme_dark": self.settings.theme_dark,
            "theme_light": self.settings.theme_light,
        }))?;
        fs::create_dir_all(dir)?;
        let mut file = match fs::File::create_new(&marker) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
            Err(e) => return Err(e),
        };
        if let Err(e) = file.write_all(&previous).and_then(|()| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(marker);
            return Err(e);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Settings;
    use std::path::PathBuf;

    fn directory(case: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-new-year-{case}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn date(day: &str) -> NaiveDate {
        day.parse().unwrap()
    }

    #[test]
    fn only_real_launches_inside_the_local_date_window_initialize_the_theme() {
        for (day, language) in [("2026-12-31", None), ("2027-01-07", Some("de"))] {
            let dir = directory(day);
            if language.is_some() {
                Settings::save_language(&dir, language).unwrap();
            }
            let path = dir.join("settings.json");
            let original = fs::read(&path).ok();
            let mut m = Monitor::from_dir(dir.clone()).unwrap();
            for outside in ["2026-12-30", "2027-01-08", "2027-12-31"] {
                m.apply_new_year_theme(date(outside)).unwrap();
            }
            m.demo = true;
            m.apply_new_year_theme(date(day)).unwrap();
            assert_eq!(fs::read(&path).ok(), original);
            assert!(!dir.join(MARKER).exists());
            assert_eq!(m.settings.dark, Some(false));
            m.demo = false;
            m.apply_new_year_theme(date(day)).unwrap();
            let saved = Monitor::from_dir(dir.clone()).unwrap().settings;
            assert_eq!(saved.dark, Some(true));
            assert_eq!(saved.theme_dark, THEME);
            assert_eq!(saved.theme_light, "snow");
            assert_eq!(saved.language.as_deref(), language);
            assert!(saved.standard_portable && saved.welcome);
            assert_eq!(saved.game_mode, "auto");
            assert!(!dir.join("history.json").exists());
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn switching_resetting_and_importing_cannot_rearm_or_replace_the_backup() {
        let dir = directory("legacy");
        let path = dir.join("settings.json");
        let previous = json!({"dark":null,"theme_dark":"ship","theme_light":"lagoon"});
        let mut original = previous.clone();
        original["devices"] = json!({"mouse":{"alias":"Desk mouse"}});
        original["motion"] = json!("off");
        original["unknown"] = json!({"preserve":true});
        save(&path, &original).unwrap();
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let today = date("2027-01-01");
        m.apply_new_year_theme(today).unwrap();
        assert_eq!(m.settings.dark, Some(true));
        assert_eq!(m.settings.theme_dark, THEME);
        let mut expected = original.clone();
        expected["theme_dark"] = json!(THEME);
        expected["dark"] = json!(true);
        assert_eq!(load::<Value>(&path).unwrap(), expected);
        for choice in [
            json!({"dark":true,"theme_dark":"onyx"}),
            json!(Settings::first_run()),
            original,
        ] {
            save(&path, &choice).unwrap();
            let mut reopened = Monitor::from_dir(dir.clone()).unwrap();
            let before = json!(reopened.settings);
            reopened.apply_new_year_theme(today).unwrap();
            assert_eq!(json!(reopened.settings), before);
            assert_eq!(load::<Value>(&path).unwrap(), choice);
            assert_eq!(load::<Value>(&dir.join(MARKER)).unwrap(), previous);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn manual_selection_before_first_eligible_restart_is_preserved() {
        let dir = directory("manual");
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        m.remember_manual_theme(date("2026-12-30")).unwrap();
        assert!(!dir.join(MARKER).exists());
        m.settings.theme_light = "lagoon".into();
        save(&dir.join("settings.json"), &m.settings).unwrap();
        m.remember_manual_theme(date("2026-12-31")).unwrap();
        let mut reopened = Monitor::from_dir(dir.clone()).unwrap();
        reopened.apply_new_year_theme(date("2027-01-01")).unwrap();
        assert_eq!(reopened.settings.dark, Some(false));
        assert_eq!(reopened.settings.theme_light, "lagoon");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unreadable_preferences_and_stale_claims_never_force_a_switch() {
        let dir = directory("corrupt");
        let path = dir.join("settings.json");
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let today = date("2027-01-05");
        fs::write(&path, b"{").unwrap();
        assert!(m.apply_new_year_theme(today).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
        assert!(!dir.join(MARKER).exists());
        fs::write(&path, b"{}").unwrap();
        fs::write(dir.join(MARKER), b"{").unwrap();
        m.apply_new_year_theme(today).unwrap();
        assert_eq!(m.settings.dark, Some(false));
        assert_eq!(fs::read(&path).unwrap(), b"{}");
        assert_eq!(fs::read(dir.join(MARKER)).unwrap(), b"{");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn locked_preferences_leave_no_claim_or_partial_theme() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

        let dir = directory("locked");
        let path = dir.join("settings.json");
        let original = json!({"dark":null,"theme_dark":"ship"});
        save(&path, &original).unwrap();
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        let today = date("2027-01-03");
        assert!(m.apply_new_year_theme(today).is_err());
        assert_eq!(m.settings.dark, None);
        assert_eq!(m.settings.theme_dark, "ship");
        assert_eq!(load::<Value>(&path).unwrap(), original);
        assert!(!dir.join(MARKER).exists());
        drop(lock);
        m.apply_new_year_theme(today).unwrap();
        assert_eq!(m.settings.theme_dark, THEME);
        fs::remove_dir_all(dir).unwrap();
    }
}
