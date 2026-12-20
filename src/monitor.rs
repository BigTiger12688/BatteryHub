//! Poll reconciliation and disk formats are independent of the Windows UI.
use super::{
    Device,
    alerts::{Alert, Alerts},
    history::History,
};
use chrono::Utc;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

/// A2 reports the transmitters' radio link, even when the receiver uses USB.
pub(crate) const LARK_VIA: &str = "2.4 GHz";

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preference {
    pub alias: String,
    pub hidden: bool,
    pub keep_connected: bool,
    pub threshold: Option<i32>,
    pub charge_limit: i32,
    pub order: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub interval: u64,
    pub threshold: i32,
    pub tiers: bool,
    pub full: bool,
    pub record: bool,
    pub dark: Option<bool>,
    pub hover: bool,
    pub pinned: bool,
    pub tray_low: i32,
    pub hover_percent: bool,
    pub experimental: bool,
    pub ignored: Vec<(u16, u16)>,
    pub warn_today: bool,
    pub auto_update: bool,
    pub idle_minutes: u32,
    pub language: Option<String>,
    pub devices: BTreeMap<String, Preference>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            interval: 60,
            threshold: 20,
            tiers: true,
            full: true,
            record: true,
            dark: None,
            hover: true,
            pinned: false,
            tray_low: 20,
            hover_percent: true,
            experimental: false,
            ignored: vec![],
            warn_today: false,
            auto_update: false,
            idle_minutes: 0,
            language: None,
            devices: Default::default(),
        }
    }
}
impl Settings {
    pub fn load_current() -> Self {
        load(&data_dir().join("settings.json")).unwrap_or_default()
    }
    pub fn configure_drivers(&self) {
        {
            crate::hid::ignore(&self.ignored);
            crate::hid::set_experimental(self.experimental || crate::TRY.get() == Some(&true));
        }
    }

    pub fn pref(&self, key: &str) -> Preference {
        self.devices.get(key).cloned().unwrap_or_default()
    }
    pub fn edit(&mut self, key: &str) -> &mut Preference {
        self.devices.entry(key.to_owned()).or_default()
    }
    pub fn name<'a>(&'a self, device: &'a Device) -> &'a str {
        self.devices
            .get(&device.key)
            .map(|p| p.alias.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(&device.name)
    }
    pub fn visible(&self, d: &Device) -> bool {
        !self.devices.get(&d.key).is_some_and(|p| p.hidden)
    }
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("BatteryHub-Rust")
}

fn load<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e),
    }
}

fn save(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(value)?;
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, data)?;
    fs::rename(tmp, path)
}

/// A failed response is never a fresh reading. Keep stale levels only until the
/// relevant driver's grace interval expires, even across multiple missed polls.
#[derive(Default)]
pub struct Cache(BTreeMap<String, (i64, Device)>);

pub fn normalize(devices: Vec<Device>) -> Vec<Device> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for mut d in devices {
        if d.key.is_empty() || !seen.insert(d.key.clone()) {
            continue;
        }
        // Version 0.3 stored the receiver's USB interface in known.json.
        // Normalize before disconnecting saved rows so offline displays agree.
        if Feed::of(&d.key) == Feed::Lark && d.via != LARK_VIA {
            LARK_VIA.clone_into(&mut d.via);
        }
        if !(0..=100).contains(&d.percent) {
            d.percent = -1
        }
        if d.name.trim().is_empty() {
            d.name = d.kind.clone()
        }
        out.push(d);
    }
    out
}

impl Cache {
    pub fn update(&mut self, devices: Vec<Device>, now: i64) -> Vec<Device> {
        self.0
            .retain(|_, (t, d)| now >= *t && now - *t <= i64::from(d.grace_sec.min(86400)));
        let mut out = normalize(devices);
        for d in &mut out {
            if d.live() && d.grace_sec > 0 {
                self.0.insert(d.key.clone(), (now, d.clone()));
            } else if !d.connected || d.live() {
                self.0.remove(&d.key);
            } else if let Some((_, old)) = self.0.get(&d.key) {
                d.percent = old.percent;
                d.asleep = true;
                d.charging = false;
            }
        }
        for (key, (_, old)) in &self.0 {
            if !out.iter().any(|d| &d.key == key) {
                out.push(Device {
                    asleep: true,
                    charging: false,
                    ..old.clone()
                })
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    Standard,
    Lark,
    Custom,
}
impl Feed {
    pub fn of(key: &str) -> Self {
        if key.starts_with("lark:a2:") {
            Self::Lark
        } else if key.starts_with("custom:") {
            Self::Custom
        } else {
            Self::Standard
        }
    }
}
fn disconnect(mut d: Device) -> Device {
    d.connected = false;
    d.asleep = false;
    d.charging = false;
    for cell in &mut d.batteries {
        cell.online = false;
        cell.charging = false;
        cell.muted = false;
    }
    d
}

#[derive(Default)]
pub struct Monitor {
    pub settings: Settings,
    pub devices: Vec<Device>,
    pub history: History,
    pub updated: i64,
    pub demo: bool,
    pub error: Option<String>,
    dir: Option<PathBuf>,
    cache: [Cache; 3],
    catalog_dirty: bool,
    alerts: Alerts,
    dirty: bool,
    warned: BTreeMap<String, i64>,
}
impl Monitor {
    pub fn open(demo: bool) -> Self {
        if demo {
            let mut m = Self {
                demo: true,
                ..Default::default()
            };
            m.devices = crate::demo();
            for d in &mut m.devices {
                if d.kind == "gamepad" {
                    d.connected = false;
                    d.charging = false;
                }
            }
            m.devices.push(Device {
                key: "lark:a2:demo".into(),
                kind: "microphone".into(),
                name: "Hollyland LARK A2".into(),
                via: LARK_VIA.into(),
                percent: 63,
                batteries: vec![
                    crate::Component {
                        name: "TX1".into(),
                        percent: 96,
                        ..Default::default()
                    },
                    crate::Component {
                        name: "TX2".into(),
                        percent: 63,
                        muted: true,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            });
            m.devices.push(Device {
                key: "demo:keyboard2".into(),
                kind: "keyboard".into(),
                name: "Keychron Q10 Max".into(),
                via: "2.4 GHz".into(),
                percent: 75,
                asleep: true,
                ..Default::default()
            });
            m.persist(false);
            m.updated = Utc::now().timestamp();
            m.history = History::demo(&m.devices, m.updated);
            return m;
        }
        let dir = data_dir();
        match Self::from_dir(dir) {
            Ok(m) => m,
            Err(e) => Self {
                error: Some(format!("Read-only · {e}")),
                ..Default::default()
            },
        }
    }

    fn from_dir(dir: PathBuf) -> io::Result<Self> {
        let mut settings: Settings = load(&dir.join("settings.json"))?;
        settings.interval = settings.interval.clamp(5, 3600);
        let mut history: History = load(&dir.join("history.json"))?;
        let dirty = history.prune(Utc::now().timestamp());
        let saved: Vec<Device> = load(&dir.join("known.json")).unwrap_or_default();
        let devices = normalize(saved)
            .into_iter()
            .filter(|d| Feed::of(&d.key) != Feed::Custom)
            .take(512)
            .map(disconnect)
            .collect();
        Ok(Self {
            settings,
            devices,
            history,
            dir: Some(dir),
            dirty,
            ..Default::default()
        })
    }

    pub fn accept(&mut self, input: Vec<Device>, now: i64) -> Vec<(Device, Alert)> {
        self.receive(Feed::Standard, input, now)
    }

    /// Each poller owns its own cache and history clock. A microphone heartbeat
    /// must never renew the grace period of a sleeping keyboard or gamepad.
    pub fn receive(&mut self, feed: Feed, input: Vec<Device>, now: i64) -> Vec<(Device, Alert)> {
        if self.demo {
            return vec![];
        }
        let mut incoming = self.cache[feed as usize].update(input, now);
        let before = self.devices.clone();
        let mut retain = vec![];
        for old in self.devices.drain(..) {
            if Feed::of(&old.key) != feed {
                retain.push(old);
                continue;
            }
            if !incoming.iter().any(|d| d.key == old.key) && feed != Feed::Custom {
                incoming.push(disconnect(old));
            }
        }
        self.devices = retain;
        self.devices.extend(incoming);
        self.sort();
        let changed = before != self.devices;
        if !changed
            && feed != Feed::Standard
            && !self
                .devices
                .iter()
                .any(|d| Feed::of(&d.key) == feed && d.live())
        {
            return vec![];
        }
        if feed == Feed::Standard || changed {
            self.updated = now;
        }
        self.catalog_dirty |= changed;
        let mut alerts = vec![];
        for d in self.devices.iter().filter(|d| Feed::of(&d.key) == feed) {
            let p = self.settings.pref(&d.key);
            if let Some(event) = self.alerts.evaluate(
                d,
                p.threshold.unwrap_or(self.settings.threshold),
                self.settings.tiers,
                self.settings.full,
                p.charge_limit,
                p.hidden,
            ) {
                alerts.push((d.clone(), event));
            }
            if self.settings.record && d.live() && d.level.is_empty() {
                self.dirty |= self.history.record(d, now);
                if self.settings.warn_today
                    && !p.hidden
                    && !d.charging
                    && d.percent > 20
                    && p.threshold.unwrap_or(self.settings.threshold) > 0
                    && self
                        .warned
                        .get(&d.key)
                        .is_none_or(|last| now - last >= 86400)
                    && self
                        .history
                        .summary(d, now, 1)
                        .remaining_hours
                        .is_some_and(|h| h <= 8.0)
                    && !alerts.iter().any(|(x, _)| x.key == d.key)
                {
                    self.warned.insert(d.key.clone(), now);
                    alerts.push((d.clone(), Alert::Today));
                }
            }
        }
        if feed == Feed::Standard {
            self.dirty |= self.history.prune(now);
        }
        if changed || self.dirty || feed == Feed::Standard {
            self.persist(false);
        }
        alerts
    }

    pub fn minimum(&self) -> Option<i32> {
        self.visible().filter(|d| d.live()).map(|d| d.percent).min()
    }
    pub fn forget(&mut self, key: &str) -> bool {
        if !self.devices.iter().any(|d| d.key == key && !d.connected) {
            return false;
        }
        self.devices.retain(|d| d.key != key);
        self.catalog_dirty = true;
        self.persist(false);
        true
    }
    fn sort(&mut self) {
        self.devices.sort_by(|a, b| {
            let rank = |d: &Device| {
                (
                    !d.connected,
                    d.asleep,
                    self.settings.devices.get(&d.key).map_or(0, |p| p.order),
                )
            };
            rank(a).cmp(&rank(b)).then_with(|| a.key.cmp(&b.key))
        });
    }
    pub fn visible(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|d| self.settings.visible(d))
    }

    pub fn status(&self) -> serde_json::Value {
        let devices: Vec<_> = self
            .visible()
            .map(|d| {
                let mut item = serde_json::to_value(d).unwrap();
                item["name"] = self.settings.name(d).into();
                item["live"] = d.live().into();
                item["healthPercent"] = d.health().into();
                let stats = self.history.summary(d, self.updated, 7);
                item["remainingHours"] = stats.remaining_hours.into();
                item["minutesToFull"] = stats.minutes_to_full.into();
                item["low"] = (d.live() && !d.charging && d.percent <= 20).into();
                item["levelText"] = d.level.clone().into();
                item
            })
            .collect();
        serde_json::json!({"version":1, "source":if self.demo{"demo"}else{"BatteryHub"},
            "updated":chrono::DateTime::from_timestamp(self.updated,0).map(|t|t.to_rfc3339()),
            "devices":devices})
    }

    pub fn import(&mut self, old_key: &str, new_key: &str) -> Result<usize, String> {
        if self.demo || self.dir.is_none() {
            return Err("History is read-only".into());
        }
        let count =
            crate::legacy::import(&mut self.history, old_key, new_key, Utc::now().timestamp())?;
        self.dirty |= count > 0;
        self.persist(false);
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        Ok(count)
    }

    pub fn clear(&mut self, key: Option<&str>) {
        self.dirty |= self.history.clear(key);
        self.persist(false)
    }

    pub fn persist(&mut self, settings_changed: bool) {
        self.sort();
        let Some(dir) = &self.dir else { return };
        let write = || -> io::Result<()> {
            if settings_changed {
                save(&dir.join("settings.json"), &self.settings)?
            }
            if self.catalog_dirty {
                save(&dir.join("known.json"), &self.devices)?
            }
            if self.dirty {
                save(&dir.join("history.json"), &self.history)?
            }
            save(&dir.join("status.json"), &self.status())
        };
        if let Err(e) = write() {
            self.error = Some(e.to_string())
        } else {
            self.catalog_dirty = false;
            self.dirty = false;
            self.error = None
        }
    }

    pub fn close(&self) {
        if let Some(dir) = &self.dir {
            let _ = fs::remove_file(dir.join("status.json"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_preferences_keep_alias_and_dark_mode() {
        let legacy = serde_json::json!({
            "dark": true, "media": true, "hotkeys": true, "remember_volumes": true,
            "volume_levels": {"example": 99},
            "devices": {"usb": {"alias": "会议耳机", "caption": "A", "color": 7}}
        });
        let settings: Settings = serde_json::from_value(legacy).unwrap();
        assert_eq!(settings.dark, Some(true));
        assert_eq!(settings.pref("usb").alias, "会议耳机");
        let saved = serde_json::to_value(settings).unwrap();
        for field in [
            "media",
            "hotkeys",
            "remember_volumes",
            "volume_levels",
            "shortcuts",
            "cycle",
        ] {
            assert!(saved.get(field).is_none());
        }
        for field in ["color", "caption"] {
            assert!(saved["devices"]["usb"].get(field).is_none());
        }
    }

    #[test]
    fn known_lark_rows_show_the_transmitter_link_before_reconnection() {
        let rows = ["lark:a2:old", "usb:other"].map(|key| Device {
            key: key.into(),
            via: "USB HID".into(),
            ..Default::default()
        });
        let cached: Vec<_> = normalize(rows.into()).into_iter().map(disconnect).collect();
        assert!(!cached[0].connected);
        assert_eq!(cached[0].via, "2.4 GHz");
        assert_eq!(cached[1].via, "USB HID");
    }

    #[test]
    fn independent_feeds_keep_offline_rows_out_of_the_minimum() {
        let mut m = Monitor::default();
        let now = 1_760_000_000;
        let row = |k: &str, n| Device {
            key: k.to_owned(),
            percent: n,
            grace_sec: 10,
            ..Device::default()
        };
        let slow = vec![
            row("kbd", 4),
            Device {
                asleep: true,
                ..row("sleep", 1)
            },
            Device {
                connected: false,
                ..row("off", 0)
            },
        ];
        m.receive(Feed::Standard, slow, now);
        assert_eq!(m.minimum(), Some(4));
        m.receive(Feed::Lark, vec![row("lark:a2:a", 29)], now + 3);
        assert_eq!(m.minimum(), Some(4));
        m.receive(Feed::Standard, vec![], now + 7);
        assert_eq!(m.minimum(), Some(29));
        assert_eq!(m.devices[0].key, "lark:a2:a");
        m.receive(Feed::Standard, vec![], now + 12);
        assert!(!m.devices.iter().find(|d| d.key == "kbd").unwrap().connected);
        m.settings.edit("lark:a2:a").hidden = true;
        assert_eq!(m.minimum(), None);
        m.receive(Feed::Custom, vec![row("custom:z", 0)], now + 14);
        assert_eq!(m.minimum(), Some(0));
    }

    #[test]
    fn missed_poll_never_renews_grace() {
        let mut c = Cache::default();
        let d = Device {
            key: "a".into(),
            percent: 4,
            grace_sec: 15,
            ..Default::default()
        };
        c.update(vec![d.clone()], 100);
        assert!(c.update(vec![], 109)[0].asleep);
        let stale = c.update(
            vec![Device {
                percent: -1,
                ..d.clone()
            }],
            110,
        );
        assert_eq!(stale[0].percent, 4);
        assert!(!stale[0].live());
        assert!(c.update(vec![], 116).is_empty());
        c.update(vec![d.clone()], 120);
        c.update(
            vec![Device {
                connected: false,
                ..d
            }],
            121,
        );
        assert!(c.update(vec![], 122).is_empty());
    }
    #[test]
    fn settings_and_history_survive_restart() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-test-{}-{}",
            std::process::id(),
            Utc::now().timestamp_micros()
        ));
        let mut m = Monitor::from_dir(dir.clone()).unwrap();
        let devices = crate::demo();
        let key = &devices[0].key;
        m.settings.edit(key).alias = "蓝牙鼠标".into();
        m.settings.edit(&devices[1].key).hidden = true;
        let now = Utc::now().timestamp();
        m.accept(devices.clone(), now);
        m.persist(true);
        assert!(m.error.is_none(), "{:?}", m.error);
        assert_eq!(m.status()["devices"].as_array().unwrap().len(), 3);
        m.close();
        assert!(!dir.join("status.json").exists());
        let m = Monitor::from_dir(dir.clone()).unwrap();
        assert_eq!(m.settings.name(&devices[0]), "蓝牙鼠标");
        assert_eq!(m.history.summary(&devices[0], now, 1).count, 1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn preserves_zero_and_deduplicates() {
        let d = Device {
            key: "a".into(),
            percent: 0,
            ..Default::default()
        };
        let out = normalize(vec![d.clone(), d, Device::default()]);
        assert_eq!(out.len(), 1);
        assert!(out[0].live());
        assert_eq!(out[0].display_level(), "0%");
    }
    #[test]
    fn demo_never_persists() {
        let mut m = Monitor::open(true);
        assert!(m.dir.is_none());
        assert!(m.accept(Vec::new(), 5).is_empty());
        assert_eq!(m.devices.len(), 6);
        let lark = m.devices.iter().find(|d| d.key == "lark:a2:demo").unwrap();
        assert_eq!(lark.via, "2.4 GHz");
        assert_eq!(m.devices.iter().filter(|d| d.kind == "keyboard").count(), 2);
    }
}
