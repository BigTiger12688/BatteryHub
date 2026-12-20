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

#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preference {
    pub alias: String,
    pub hidden: bool,
    pub keep_connected: bool,
    pub threshold: Option<i32>,
    pub charge_limit: i32,
    pub order: i32,
    pub color: Option<u32>,
    pub caption: String,
    pub forecast: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub interval: u64,
    pub threshold: i32,
    pub tiers: bool,
    pub full: bool,
    pub record: bool,
    pub offline: bool,
    pub strip: bool,
    pub floating: bool,
    pub lock_position: bool,
    pub all_monitors: bool,
    pub position: Option<(i32, i32)>,
    pub style: u8,
    pub dark: Option<bool>,
    pub brand: bool,
    pub media: bool,
    pub hotkeys: bool,
    pub shortcuts: BTreeMap<String, String>,
    pub cycle: [Vec<String>; 2],
    pub experimental: bool,
    pub ignored: Vec<(u16, u16)>,
    pub mic_widget: bool,
    pub mic_icon: bool,
    pub mixer_icon: bool,
    pub remember_volumes: bool,
    pub volume_levels: BTreeMap<String, i32>,
    pub warn_today: bool,
    pub auto_update: bool,
    pub display_fusion: bool,
    pub finder: bool,
    pub display_number: u32,
    pub strip_align: u8,
    pub strip_offset: i32,
    pub media_float: bool,
    pub media_pos: Option<(i32, i32)>,
    pub media_lock: bool,
    pub media_align: u8,
    pub media_monitor: u32,
    pub dim_sleep: bool,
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
            offline: false,
            strip: true,
            floating: false,
            lock_position: false,
            all_monitors: true,
            position: None,
            style: 0,
            dark: None,
            brand: false,
            media: false,
            hotkeys: false,
            shortcuts: Default::default(),
            cycle: Default::default(),
            experimental: false,
            ignored: vec![],
            mic_widget: false,
            mic_icon: false,
            mixer_icon: false,
            remember_volumes: false,
            volume_levels: Default::default(),
            warn_today: false,
            auto_update: false,
            display_fusion: false,
            finder: false,
            display_number: 0,
            strip_align: 0,
            strip_offset: 0,
            media_float: false,
            media_pos: None,
            media_lock: false,
            media_align: 0,
            media_monitor: 0,
            dim_sleep: true,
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
        (d.connected || self.offline) && !self.devices.get(&d.key).is_some_and(|p| p.hidden)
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

#[derive(Default)]
pub struct Monitor {
    pub settings: Settings,
    pub devices: Vec<Device>,
    pub history: History,
    pub updated: i64,
    pub demo: bool,
    pub error: Option<String>,
    dir: Option<PathBuf>,
    cache: Cache,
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
        Ok(Self {
            settings,
            history,
            dir: Some(dir),
            dirty,
            ..Default::default()
        })
    }

    pub fn accept(&mut self, input: Vec<Device>, now: i64) -> Vec<(Device, Alert)> {
        if self.demo {
            return vec![];
        }
        self.updated = now;
        let mut alerts = vec![];
        self.devices = self.cache.update(input, now);
        for d in &self.devices {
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
        self.dirty |= self.history.prune(now);
        self.persist(false);
        alerts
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
        self.devices.sort_by_key(|d| {
            (
                self.settings.devices.get(&d.key).map_or(0, |p| p.order),
                !d.connected,
            )
        });
        let Some(dir) = &self.dir else { return };
        let write = || -> io::Result<()> {
            if settings_changed {
                save(&dir.join("settings.json"), &self.settings)?
            }
            if self.dirty {
                save(&dir.join("history.json"), &self.history)?
            }
            save(&dir.join("status.json"), &self.status())
        };
        if let Err(e) = write() {
            self.error = Some(e.to_string())
        } else {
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
        assert_eq!(m.devices.len(), 4);
    }
}
