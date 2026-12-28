//! Only catalogue identifiers are saved. In particular the monitor never
//! follows a path, filename or URL supplied by a settings file.
use super::{Preference, Settings};
use crate::alerts::Alert;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const BUILTIN_SOUNDS: [&str; 6] = ["drop", "glass", "wood", "pulse", "air", "click"];

pub fn imported(id: &str) -> bool {
    id.strip_prefix("local-").is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
pub fn valid(id: &str) -> bool {
    BUILTIN_SOUNDS.contains(&id) || imported(id)
}
pub fn override_ok(id: &str) -> bool {
    id == "mute" || valid(id)
}

// Keep real alert events distinct even when two events share a notification
// layout (for example, reported and inferred charge completion).
const EVENTS: [Alert; 7] = [
    Alert::Low,
    Alert::Critical,
    Alert::Emergency,
    Alert::Today,
    Alert::Full,
    Alert::LikelyFull,
    Alert::ChargeLimit,
];

fn event_key(event: Alert) -> &'static str {
    match event {
        Alert::Low => "low",
        Alert::Critical => "critical",
        Alert::Emergency => "emergency",
        Alert::Today => "today",
        Alert::Full => "full",
        Alert::LikelyFull => "likely_full",
        Alert::ChargeLimit => "charge_limit",
    }
}

fn supports_event(key: &str, game: bool) -> bool {
    EVENTS.into_iter().any(|event| {
        key == event_key(event)
            && (!game || matches!(event, Alert::Low | Alert::Critical | Alert::Emergency))
    })
}

impl Preference {
    pub(super) fn valid_sounds(&self) -> bool {
        self.normal_sound.as_deref().is_none_or(override_ok)
            && self.game_sound.as_deref().is_none_or(override_ok)
            && self
                .normal_event_tones
                .iter()
                .all(|(key, id)| supports_event(key, false) && override_ok(id))
            && self
                .game_event_tones
                .iter()
                .all(|(key, id)| supports_event(key, true) && override_ok(id))
    }

    // Sanitize only damaged assignments on disk. Invalid UI patches are
    // rejected atomically by valid_sounds instead of silently repaired.
    pub(super) fn restore_sounds(&mut self) {
        if !self.normal_sound.as_deref().is_none_or(override_ok) {
            self.normal_sound = None;
        }
        if !self.game_sound.as_deref().is_none_or(override_ok) {
            self.game_sound = None;
        }
        self.normal_event_tones
            .retain(|key, id| supports_event(key, false) && override_ok(id));
        self.game_event_tones
            .retain(|key, id| supports_event(key, true) && override_ok(id));
    }

    pub fn references_sound(&self, id: &str) -> bool {
        self.normal_sound.as_deref() == Some(id)
            || self.game_sound.as_deref() == Some(id)
            || self
                .normal_event_tones
                .values()
                .chain(self.game_event_tones.values())
                .any(|tone| tone == id)
    }

    fn device_tone(&self, event: Alert, game: bool) -> Option<&str> {
        let (default, events) = if game {
            (self.game_sound.as_deref(), &self.game_event_tones)
        } else {
            (self.normal_sound.as_deref(), &self.normal_event_tones)
        };
        // A pre-existing whole-device mute must survive adding event choices.
        if default == Some("mute") {
            return default;
        }
        events.get(event_key(event)).map(String::as_str).or(default)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playback {
    pub loop_enabled: bool,
    pub play_count: u8,
    pub interval_ms: u16,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            loop_enabled: false,
            play_count: 3,
            interval_ms: 500,
        }
    }
}

impl Playback {
    pub fn valid(self) -> bool {
        (2..=99).contains(&self.play_count) && self.interval_ms <= 7900
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundProfile {
    pub enabled: bool,
    pub volume: u8,
    pub soften: bool,
    pub tone: String,
    // An empty object is part of the settings schema: the desktop patch
    // handler accepts only fields present in the serialized profile.
    pub event_tones: BTreeMap<String, String>,
    pub charge: bool,
    #[serde(flatten)]
    pub playback: Playback,
}

impl Default for SoundProfile {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 35,
            soften: false,
            tone: "drop".into(),
            event_tones: BTreeMap::new(),
            charge: true,
            playback: Playback::default(),
        }
    }
}

impl SoundProfile {
    pub fn game() -> Self {
        Self {
            enabled: false,
            volume: 18,
            soften: false,
            tone: "wood".into(),
            event_tones: BTreeMap::new(),
            charge: false,
            playback: Playback::default(),
        }
    }
    pub fn valid(&self) -> bool {
        self.valid_in_mode(false)
    }
    pub fn valid_game(&self) -> bool {
        self.valid_in_mode(true)
    }
    fn valid_in_mode(&self, game: bool) -> bool {
        self.volume <= 100
            && valid(&self.tone)
            && self.playback.valid()
            && self.event_tones.iter().all(|(key, tone)| {
                supports_event(key, game) && (tone.is_empty() || override_ok(tone))
            })
    }
    pub fn references(&self, id: &str) -> bool {
        self.tone == id || self.event_tones.values().any(|tone| tone == id)
    }
    pub fn choose<'a>(
        &'a self,
        specific: Option<&'a str>,
        event: Alert,
        game: bool,
    ) -> Option<(&'a str, u8)> {
        if !self.enabled || self.volume == 0 {
            return None;
        }
        match event {
            Alert::Low | Alert::Critical | Alert::Emergency => {}
            Alert::Today if !game => {}
            Alert::Full | Alert::LikelyFull | Alert::ChargeLimit if !game && self.charge => {}
            _ => return None,
        }
        // Only an unset event inherits. "mute" is an explicit selection
        // at either level and must never fall through to another sound.
        let tone = specific.unwrap_or_else(|| {
            self.event_tones
                .get(event_key(event))
                .filter(|tone| !tone.is_empty())
                .unwrap_or(&self.tone)
        });
        let volume =
            if self.soften && !game && matches!(event, Alert::Critical | Alert::ChargeLimit) {
                ((u16::from(self.volume) * 5 + 3) / 7).max(1) as u8
            } else {
                self.volume
            };
        valid(tone).then_some((tone, volume))
    }
}
impl Settings {
    pub fn alert_sound(&self, key: &str, event: Alert, game: bool) -> Option<(&str, u8)> {
        let device = self.devices.get(key);
        let profile = if game {
            &self.game_sound
        } else {
            &self.normal_sound
        };
        // A queued event can outlive a settings change. Recheck the
        // notification policy before resolving any explicit tone.
        let low = self.low_alerts && device.is_none_or(|d| d.levels != Some([0; 3]));
        let allowed = match event {
            Alert::Low | Alert::Critical | Alert::Emergency => low,
            Alert::Today => low && self.warn_today && self.record,
            Alert::Full | Alert::LikelyFull => self.full,
            Alert::ChargeLimit => device.is_some_and(|d| (1..100).contains(&d.charge_limit)),
        };
        if !allowed || device.is_some_and(|d| d.hidden) {
            return None;
        }
        let tone = device.and_then(|p| p.device_tone(event, game));
        profile.choose(tone, event, game)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mode_and_device_choices_are_independent_and_mutes_and_volume_take_priority() {
        let mut s = Settings::default();
        let key = "headset";
        s.edit(key).normal_sound = Some("glass".into());
        assert_eq!(s.alert_sound(key, Alert::Low, false), Some(("glass", 35)));
        assert_eq!(s.alert_sound("kbd", Alert::Low, false), Some(("drop", 35)));
        assert!(s.alert_sound(key, Alert::Emergency, true).is_none());
        s.game_sound.enabled = true;
        s.game_sound.volume = 17;
        s.edit(key).game_sound = Some("pulse".into());
        assert_eq!(
            s.alert_sound(key, Alert::Emergency, true),
            Some(("pulse", 17))
        );
        s.edit(key).normal_sound = Some("mute".into());
        assert!(s.alert_sound(key, Alert::Critical, false).is_none());
        assert!(s.alert_sound(key, Alert::Full, true).is_none());
        assert!(s.alert_sound(key, Alert::Today, true).is_none());
        s.edit(key).levels = Some([0; 3]);
        assert!(s.alert_sound(key, Alert::Low, true).is_none());
        s.normal_sound.volume = 0;
        assert!(s.alert_sound("kbd", Alert::Full, false).is_none());
        assert_eq!(
            s.alert_sound("kbd", Alert::Critical, true),
            Some(("wood", 17))
        );
        s.low_alerts = false;
        assert!(s.alert_sound("kbd", Alert::Low, true).is_none());
    }
    #[test]
    fn new_install_uses_quiet_first_and_full_alerts() {
        let mut s = Settings::first_run();
        s.edit("dev").charge_limit = 80;
        for (event, expected) in [
            (Alert::Low, None),
            (Alert::Full, None),
            (Alert::LikelyFull, None),
            (Alert::Critical, Some(25)),
            (Alert::Emergency, Some(35)),
            (Alert::ChargeLimit, Some(25)),
        ] {
            assert_eq!(s.alert_sound("dev", event, false).map(|(_, v)| v), expected);
            assert_eq!(s.alert_sound("dev", event, true), None);
        }
    }
    #[test]
    fn every_notification_resolves_its_own_sound_and_game_only_plays_low_battery_alerts() {
        let mut s = Settings {
            warn_today: true,
            ..Default::default()
        };
        let local = format!("local-{}", "a".repeat(64));
        s.edit("mic").charge_limit = 80;
        s.normal_sound.event_tones = serde_json::from_value(serde_json::json!({
            "low":"glass", "critical":"click", "emergency":local, "today":"air",
            "full":"pulse", "likely_full":"wood", "charge_limit":"drop"
        }))
        .unwrap();
        assert!(s.normal_sound.valid());
        s.game_sound.enabled = true;
        s.game_sound.event_tones = s.normal_sound.event_tones.clone();
        assert!(!s.game_sound.valid_game());
        s.game_sound
            .event_tones
            .retain(|key, _| matches!(key.as_str(), "low" | "critical" | "emergency"));
        assert!(s.game_sound.valid_game());
        for (event, tone, in_game) in [
            (Alert::Low, "glass", true),
            (Alert::Critical, "click", true),
            (Alert::Emergency, local.as_str(), true),
            (Alert::Today, "air", false),
            (Alert::Full, "pulse", false),
            (Alert::LikelyFull, "wood", false),
            (Alert::ChargeLimit, "drop", false),
        ] {
            assert_eq!(s.alert_sound("mic", event, false), Some((tone, 35)));
            assert_eq!(
                s.alert_sound("mic", event, true),
                in_game.then_some((tone, 18))
            );
        }
    }

    #[test]
    fn device_overrides_event_tone_but_never_bypasses_disabled_notifications() {
        let mut s = Settings::default();
        s.normal_sound.event_tones = serde_json::from_value(serde_json::json!({
            "low":"mute", "critical":"", "emergency":"pulse", "full":"air"
        }))
        .unwrap();
        assert!(s.normal_sound.valid());
        assert!(s.alert_sound("kbd", Alert::Low, false).is_none());
        assert_eq!(
            s.alert_sound("kbd", Alert::Critical, false),
            Some(("drop", 35))
        );
        s.edit("kbd").normal_sound = Some("glass".into());
        assert_eq!(s.alert_sound("kbd", Alert::Low, false), Some(("glass", 35)));
        assert_eq!(
            s.alert_sound("kbd", Alert::Emergency, false),
            Some(("glass", 35))
        );
        assert!(s.alert_sound("kbd", Alert::Today, false).is_none());
        s.warn_today = true;
        s.record = false;
        assert!(s.alert_sound("kbd", Alert::Today, false).is_none());
        assert!(s.alert_sound("kbd", Alert::ChargeLimit, false).is_none());
        s.edit("kbd").charge_limit = 75;
        s.normal_sound.charge = false;
        assert!(s.alert_sound("kbd", Alert::ChargeLimit, false).is_none());
        s.normal_sound.charge = true;
        s.full = false;
        assert!(s.alert_sound("kbd", Alert::Full, false).is_none());
        assert!(s.alert_sound("kbd", Alert::LikelyFull, false).is_none());
        assert_eq!(
            s.alert_sound("kbd", Alert::ChargeLimit, false),
            Some(("glass", 35))
        );
        s.normal_sound.enabled = false;
        assert!(s.alert_sound("kbd", Alert::Emergency, false).is_none());
        s.normal_sound.enabled = true;
        s.edit("kbd").normal_sound = Some("mute".into());
        assert!(s.alert_sound("kbd", Alert::Emergency, false).is_none());
        s.edit("kbd").normal_sound = None;
        s.edit("kbd").hidden = true;
        assert!(s.alert_sound("kbd", Alert::Emergency, false).is_none());
    }

    #[test]
    fn per_device_events_can_override_inherited_sounds_but_cannot_bypass_mutes() {
        let mut s = Settings::default();
        s.normal_sound
            .event_tones
            .insert("low".into(), "click".into());
        s.normal_sound
            .event_tones
            .insert("full".into(), "mute".into());
        s.game_sound.enabled = true;
        let p = s.edit("a");
        p.normal_sound = Some("glass".into());
        p.normal_event_tones.insert("low".into(), "pulse".into());
        p.normal_event_tones
            .insert("critical".into(), "mute".into());
        p.game_event_tones.insert("low".into(), "air".into());
        assert_eq!(s.alert_sound("a", Alert::Low, false), Some(("pulse", 35)));
        assert_eq!(s.alert_sound("a", Alert::Low, true), Some(("air", 18)));
        assert_eq!(s.alert_sound("a", Alert::Critical, false), None);
        assert_eq!(
            s.alert_sound("a", Alert::Emergency, false),
            Some(("glass", 35))
        );
        assert_eq!(s.alert_sound("a", Alert::Full, false), Some(("glass", 35)));
        assert_eq!(s.alert_sound("b", Alert::Low, false), Some(("click", 35)));
        assert_eq!(s.alert_sound("b", Alert::Low, true), Some(("wood", 18)));
        assert_eq!(
            s.alert_sound("b", Alert::Critical, false),
            Some(("drop", 35))
        );
        s.edit("a").game_sound = Some("mute".into());
        assert_eq!(s.alert_sound("a", Alert::Low, true), None);
        s.edit("a").normal_sound = Some("mute".into());
        assert_eq!(s.alert_sound("a", Alert::Low, false), None);
        s.edit("a").normal_sound = None;
        s.edit("a").hidden = true;
        assert_eq!(s.alert_sound("a", Alert::Low, false), None);
        s.edit("a").hidden = false;
        s.edit("a").levels = Some([0; 3]);
        assert_eq!(s.alert_sound("a", Alert::Low, false), None);
        s.edit("a").levels = None;
        s.normal_sound.enabled = false;
        assert_eq!(s.alert_sound("a", Alert::Low, false), None);
        s.normal_sound.enabled = true;
        s.edit("a").normal_event_tones.clear();
        assert_eq!(s.alert_sound("a", Alert::Low, false), Some(("click", 35)));
    }

    #[test]
    fn device_sound_maps_survive_restart_and_only_bad_assignments_are_discarded() {
        use crate::monitor::save;
        use serde_json::json;
        let dir = std::env::temp_dir().join(format!(
            "bh-sounds-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let file = dir.join("settings.json");
        let local = format!("local-{}", "e".repeat(64));
        save(&file,&json!({"devices":{
            "legacy":{"normal_sound":"glass","game_sound":"mute"},
            "a":{"alias":"Widget","normal_event_tones":{"low":local,"critical":"mute","unknown":"glass","full":"../tone.wav"},
                "game_event_tones":{"today":"click","critical":"click","emergency":"local-1"}},
            "b":{"normal_event_tones":{"low":"pulse"}}
        }})).unwrap();
        let settings = Settings::read_from(&dir).unwrap();
        save(&file, &settings).unwrap();
        let loaded = Settings::read_from(&dir).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(json!(loaded), json!(settings));
        let p = loaded.pref("a");
        assert!(p.valid_appearance());
        assert_eq!(p.alias, "Widget");
        assert_eq!(
            json!(p.normal_event_tones),
            json!({"low":local,"critical":"mute"})
        );
        assert_eq!(json!(p.game_event_tones), json!({"critical":"click"}));
        assert_eq!(
            loaded.alert_sound("a", Alert::Low, false),
            Some((local.as_str(), 35))
        );
        assert_eq!(
            loaded.alert_sound("b", Alert::Low, false),
            Some(("pulse", 35))
        );
        assert_eq!(
            loaded.alert_sound("legacy", Alert::Low, false),
            Some(("glass", 35))
        );
        assert_eq!(loaded.pref("legacy").game_sound.as_deref(), Some("mute"));
        assert_eq!(
            json!(loaded.pref("legacy"))["normal_event_tones"],
            json!({})
        );
        assert_eq!(json!(loaded.pref("legacy"))["game_event_tones"], json!({}));
    }

    #[test]
    fn older_sound_preferences_play_once_and_timing_survives_partial_edits() {
        let mut s: SoundProfile =
            serde_json::from_value(serde_json::json!({"tone":"air","volume":64})).unwrap();
        assert_eq!(s.playback, Playback::default());
        assert!(s.event_tones.is_empty());
        assert_eq!(
            serde_json::to_value(&s).unwrap()["event_tones"],
            serde_json::json!({})
        );
        s.playback.loop_enabled = true;
        s.playback.play_count = 8;
        let mut next = serde_json::to_value(&s).unwrap();
        assert_eq!(next["play_count"], 8);
        next["interval_ms"] = serde_json::json!(700);
        let updated: SoundProfile = serde_json::from_value(next).unwrap();
        assert_eq!(updated.tone, "air");
        assert_eq!(
            updated.playback,
            Playback {
                interval_ms: 700,
                ..s.playback
            }
        );
        assert!(updated.valid());
        for (play_count, interval_ms) in [(1, 0), (100, 0), (2, 7901)] {
            assert!(
                !Playback {
                    loop_enabled: true,
                    play_count,
                    interval_ms
                }
                .valid()
            );
        }
    }
    #[test]
    fn sound_references_are_ids_only() {
        assert!(valid(&format!("local-{}", "a".repeat(64))));
        for bad in [
            "local-../file",
            "file.wav",
            "file:///x",
            "https://example.com",
            "mute",
            "../glass",
            "",
        ] {
            assert!(!valid(bad));
        }
    }
}
