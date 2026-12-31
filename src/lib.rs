use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    pub percent: i32,
    /// Nonempty for a coarse or estimated reading. In that case percent is a
    /// normalized value for comparisons and meters, not a measured percentage.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub level: String,
    /// Independent device status, when a profile defines a status field.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    pub charging: bool,
    pub full: bool,
    #[serde(skip)]
    pub full_signal: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inferred_full: bool,
    pub online: bool,
    pub muted: bool,
    #[serde(default, skip_serializing_if = "is_zero_mv")]
    pub millivolts: i32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub low_signal: bool,
}

impl Component {
    /// A live cell reading, safe for both alert and display decisions.
    pub fn reporting(&self) -> bool {
        self.online
            && (0..=100).contains(&self.percent)
            && !matches!(
                self.status.as_str(),
                "unknown" | "sleeping" | "error" | "offline"
            )
    }
}

impl Default for Component {
    fn default() -> Self {
        Self {
            name: String::new(),
            percent: 0,
            level: String::new(),
            status: String::new(),
            charging: false,
            full: false,
            full_signal: false,
            inferred_full: false,
            online: true,
            muted: false,
            millivolts: 0,
            low_signal: false,
        }
    }
}
fn is_zero_mv(n: &i32) -> bool {
    *n == 0
}
fn zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum DeviceIcon {
    Mouse,
    Keyboard,
    Headset,
    Gamepad,
    Microphone,
    Speaker,
    Phone,
    Laptop,
    Tablet,
    Battery,
}

impl DeviceIcon {
    fn key(self) -> &'static str {
        match self {
            Self::Mouse => "mouse",
            Self::Keyboard => "keyboard",
            Self::Headset => "headset",
            Self::Gamepad => "gamepad",
            Self::Microphone => "microphone",
            Self::Speaker => "speaker",
            Self::Phone => "phone",
            Self::Laptop => "laptop",
            Self::Tablet => "tablet",
            Self::Battery => "battery",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reception: Option<windows_devices::Reception>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth_sources: Option<windows_devices::BluetoothSources>,
    pub key: String,
    pub name: String,
    pub via: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<DeviceIcon>,
    pub percent: i32,
    pub level: String,
    pub detail: String,
    pub charging: bool,
    /// AC presence is independent of charging. Some systems hold at a
    /// configured charge ceiling for hours while drawing external power.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_power: Option<windows_devices::host::Supply>,
    /// Independent charge-complete indication for a single battery. Never
    /// derive this from a percentage, voltage or the top bar of a gauge.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full: bool,
    #[serde(skip)]
    pub full_signal: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inferred_full: bool,
    pub asleep: bool,
    /// Unix seconds of a reused reading. A radio link can be active even if
    /// the device has not sent a new battery sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_at: Option<i64>,
    /// A system property explicitly supplies a last-known gauge without
    /// an observation time. Never infer freshness from the enumeration time.
    #[serde(skip)]
    pub cached_property: bool,
    /// The latest report confirmed charging independently of a level
    /// reattached from history. Never infer this from a cached row or
    /// persist it across a restart.
    #[serde(skip)]
    pub charge_with_retained_level: bool,
    /// The scheduler returned an earlier poll, not another device response.
    /// Consumed by the monitor. Never part of a stored or exported reading.
    #[serde(skip)]
    pub replayed: bool,
    /// Earliest useful follow-up on this attachment, supplied by a
    /// scheduler replay. Never persist a monotonic clock or export it.
    #[serde(skip)]
    pub recheck_at: Option<std::time::Instant>,
    /// The poll was due but no transfer could run. Keep the previous link
    /// decision and mark its last measurement stale, even without I/O stats.
    #[serde(skip)]
    pub poll_deferred: bool,
    /// This attachment is waiting for its own input, not a failed poll.
    #[serde(skip)]
    pub idle_guarded: bool,
    /// Session-only view of the last real report before an intentional skip.
    /// Never serialized as telemetry or restored from a previous run.
    #[serde(skip)]
    pub retained_display: Option<std::sync::Arc<Device>>,
    /// No successful inventory to support an inference from an absent product.
    #[serde(skip)]
    pub inventory_incomplete: bool,
    /// Physical HID product, independent of the logical model or slot ID.
    #[serde(skip)]
    pub input_id: Option<(u16, u16)>,
    /// Local-only evidence for separating battery learning across physical instances.
    #[serde(skip)]
    pub battery_identity: Option<String>,
    #[serde(skip)]
    pub usb_id: Option<(u16, u16)>,
    /// Session-only discriminator for unavailable collections on a
    /// composite receiver. Never used to select or authorize a command.
    #[serde(skip)]
    pub hid_route: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_base: Option<(String, Option<DeviceIcon>)>,
    #[serde(skip)]
    pub library_grace_base: Option<u32>,
    /// A live receiver listener with no usable frame. This is weaker than
    /// any real status from a sibling collection during the same scan.
    #[serde(skip)]
    pub receiver_only: bool,
    /// The receiver cannot distinguish sleeping from powered off.
    #[serde(skip)]
    pub radio_silent: bool,
    /// The inventory supplied no response. Do not present grace as reported sleep.
    #[serde(skip)]
    pub no_response: bool,
    /// Display-only deadline. Does not extend sample freshness or survive restart.
    #[serde(skip)]
    pub sleep_hold_until: Option<i64>,
    /// First incomplete online response only. Never treated as current charge.
    #[serde(skip)]
    pub pending_until: Option<i64>,
    pub connected: bool,
    pub millivolts: i32,
    #[serde(skip)]
    pub voltage_only: bool,
    #[serde(skip)]
    pub calibration: Option<std::sync::Arc<battery::options::Options>>,
    #[serde(skip)]
    pub low_signal: bool,
    pub grace_sec: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub batteries: Vec<Component>,
    #[serde(default, skip_serializing_if = "BatterySummary::is_default")]
    pub battery_summary: BatterySummary,
    #[serde(default, skip_serializing_if = "zero")]
    pub design_mwh: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub full_mwh: u32,
}

impl Default for Device {
    fn default() -> Self {
        Self {
            key: String::new(),
            name: String::new(),
            via: String::new(),
            kind: "other".into(),
            icon: None,
            percent: -1,
            level: String::new(),
            detail: String::new(),
            charging: false,
            system_power: None,
            full: false,
            full_signal: false,
            inferred_full: false,
            asleep: false,
            reception: None,
            bluetooth_sources: None,
            cached_at: None,
            cached_property: false,
            charge_with_retained_level: false,
            replayed: false,
            recheck_at: None,
            poll_deferred: false,
            idle_guarded: false,
            retained_display: None,
            inventory_incomplete: false,
            input_id: None,
            battery_identity: None,
            usb_id: None,
            hid_route: None,
            library_id: None,
            library_base: None,
            library_grace_base: None,
            receiver_only: false,
            radio_silent: false,
            no_response: false,
            sleep_hold_until: None,
            pending_until: None,
            connected: true,
            millivolts: 0,
            voltage_only: false,
            calibration: None,
            low_signal: false,
            grace_sec: 0,
            batteries: Vec::new(),
            battery_summary: BatterySummary::default(),
            design_mwh: 0,
            full_mwh: 0,
        }
    }
}
pub mod account;
mod battery;
pub use battery::BatterySummary;
pub mod activity;
pub mod alerts;
pub mod assist;
pub mod energy;
pub mod hid;
pub mod history;
pub mod library_files;
pub mod update;
pub mod windows_devices;

pub mod monitor;

impl Device {
    pub(crate) fn discharge_unconfirmed(&self) -> bool {
        use windows_devices::host::Supply;
        !self.charging && matches!(self.system_power, Some(Supply::External | Supply::Unknown))
    }

    pub(crate) fn cooldown(key: String, until: std::time::Instant) -> Self {
        Self {
            key,
            connected: false,
            replayed: true,
            recheck_at: Some(until),
            ..Default::default()
        }
    }

    pub(crate) fn deferred(key: String) -> Self {
        Self {
            key,
            connected: false,
            replayed: true,
            poll_deferred: true,
            ..Default::default()
        }
    }

    pub(crate) fn unavailable(key: String) -> Self {
        Self {
            inventory_incomplete: true,
            ..Self::deferred(key)
        }
    }

    pub(crate) fn with_product(mut self, id: (u16, u16)) -> Self {
        if let std::borrow::Cow::Owned(scoped) = hid::custom::native::device_key(id, &self.key) {
            self.key = scoped;
        }
        self.usb_id = Some(id);
        self.library_id
            .get_or_insert_with(|| hid::custom::native::binding(id));
        if matches!(self.kind.as_str(), "mouse" | "keyboard") {
            self.input_id = Some(id);
        }
        self
    }
    /// The public JSON feed must never advertise an ordinal rank as a real percentage.
    /// Internal snapshots and persisted device records keep it for sorting and the tray.
    pub fn external_reading(&self) -> serde_json::Value {
        let mut value = serde_json::json!(self);
        self.describe_reading(chrono::Utc::now().timestamp(), None, false, &mut value);
        if let Some(row) = value.as_object_mut() {
            row.remove("libraryBase");
            row.remove("libraryId");
            row.insert("live".into(), self.live().into());
            if self.radio_silent {
                row.insert("radioSilent".into(), true.into());
            }
        }
        if !self.level.is_empty() || !(-1..=100).contains(&self.percent) {
            value["percent"] = serde_json::Value::Null;
        }
        if let Some(parts) = value
            .get_mut("batteries")
            .and_then(serde_json::Value::as_array_mut)
        {
            for (part, cell) in parts.iter_mut().zip(&self.batteries) {
                // Keep the offline -1 sentinel used by profile replay. Hide
                // stale numeric bytes from invalid reports, including zero.
                if !cell.level.is_empty() || (!cell.reporting() && cell.percent != -1) {
                    part["percent"] = serde_json::Value::Null;
                }
            }
        }
        value
    }

    fn describe_reading(
        &self,
        now: i64,
        last: Option<i64>,
        confirming: bool,
        row: &mut serde_json::Value,
    ) {
        let d = self;
        let has_level = (0..=100).contains(&d.percent);
        let at = d.cached_at.or(last);
        let state = if !d.connected && !d.radio_silent {
            "disconnected"
        } else if d.live() {
            "current"
        } else if has_level {
            "lastKnown"
        } else {
            "unknown"
        };
        let reason = if !d.connected && !d.radio_silent {
            "disconnected"
        } else if d.live() {
            "reported"
        } else if d.poll_deferred {
            "deferred"
        } else if d.no_response {
            "noResponse"
        } else if d.radio_silent {
            "radioSilent"
        } else if d.asleep {
            "sleeping"
        } else if d.charging {
            "charging"
        } else if d.pending_until.is_some_and(|t| t > now) || confirming {
            "pending"
        } else if d.cached_property {
            "systemCache"
        } else if d
            .reception
            .as_ref()
            .is_some_and(|r| matches!(r.state.as_str(), "unavailable" | "missing"))
        {
            "noResponse"
        } else {
            "waiting"
        };
        row["readingState"] = state.into();
        row["readingReason"] = reason.into();
        row["lastReadingAt"] = at.into();
        row["readingAgeSeconds"] = at
            .filter(|t| *t <= now)
            .map(|t| now.saturating_sub(t))
            .into();
        row["asleep"] = d.sleeping_for_display().into();
    }

    /// A quiet receiver alone is not proof of sleep. The monitor promotes it
    /// to connected + asleep only for a dated gauge within the route's grace
    /// period and after confirmation. Preserve radioSilent as the raw reason.
    /// The short display hold controls sorting and gauge visibility separately.
    pub fn sleeping_for_display(&self) -> bool {
        self.connected
            && self.asleep
            && !self.poll_deferred
            && !self.no_response
            && (!self.radio_silent
                || (!self.receiver_only
                    && !self.inventory_incomplete
                    && self.input_id.or(self.usb_id).is_some()
                    && self.cached_at.is_some_and(|at| at > 0)
                    && (0..=100).contains(&self.percent)))
    }

    /// A presentation inference must never authorize a change in polling.
    pub(crate) fn reported_sleep(&self) -> bool {
        !self.radio_silent && !self.holding() && self.sleeping_for_display()
    }

    pub(crate) fn awaiting_level(&self) -> bool {
        self.connected
            && !self.asleep
            && !self.radio_silent
            && !self.replayed
            && self.cached_at.is_none()
            && self.percent < 0
            && self.level.is_empty()
            && self.batteries.is_empty()
            && !self.charging
            && !self.full
            && !self.low_signal
    }
    pub fn holding(&self) -> bool {
        self.sleep_hold_until.is_some()
            && self.connected
            && self.cached_at.is_some()
            && (0..=100).contains(&self.percent)
    }

    /// A fresh status flag may accompany an unchanged, older gauge.
    pub(crate) fn status_only(&self) -> bool {
        self.reception.as_ref().is_some_and(|r| r.replayed_levels())
    }

    /// A current charging signal with no numeric gauge. This is sufficient
    /// for status UI, never for a percentage, threshold or full-charge claim.
    pub fn fresh_charge_only(&self) -> bool {
        self.charging
            && !self.full
            && !self.inferred_full
            && self.connected
            && !self.asleep
            && !self.radio_silent
            && !self.no_response
            && !self.replayed
            && !self.poll_deferred
            && !self.cached_property
            && !self.inventory_incomplete
            && self.batteries.is_empty()
            && match self.cached_at {
                None => self.percent == -1,
                Some(_) => self.charge_with_retained_level && (0..=100).contains(&self.percent),
            }
    }

    fn live_source(&self) -> bool {
        self.connected
            // An idle wait delivered no sample. A legacy record without
            // a timestamp must not become current just because it has a %.
            && !(self.idle_guarded && self.poll_deferred)
            && !self.radio_silent
            && !self.no_response
            && !self.cached_property
            && !self.asleep
            && self.cached_at.is_none()
    }

    pub fn live(&self) -> bool {
        self.live_source() && (0..=100).contains(&self.percent)
    }

    /// Evidence for an alert or a conditional surface can come from a
    /// component even when the summary policy has no parent percentage.
    /// A scheduling placeholder cannot supply that evidence.
    pub fn current_battery_report(&self) -> bool {
        self.live_source()
            && !self.poll_deferred
            && !self.inventory_incomplete
            && !self.replayed
            && if self.batteries.is_empty() {
                (0..=100).contains(&self.percent)
            } else {
                self.batteries.iter().any(Component::reporting)
            }
    }

    // Windows.Gaming.Input defines a ratio, not a physical pack size.
    // Older snapshots may contain both capacity fields for these readings.
    fn relative_capacity(&self) -> bool {
        let id = self
            .library_id
            .as_deref()
            .or_else(|| self.key.split_once(':').map(|(id, _)| id));
        id.is_some() && id == hid::system::provider_id("gamingInput")
    }

    /// Reported full charge capacity relative to design, not an estimate from discharge speed.
    pub fn health(&self) -> Option<u32> {
        (self.design_mwh > 0 && self.full_mwh > 0 && !self.relative_capacity()).then(|| {
            let design = u64::from(self.design_mwh);
            ((u64::from(self.full_mwh) * 100) / design).min(150) as u32
        })
    }

    pub(crate) fn contributes(&self, c: &Component) -> bool {
        c.reporting()
            && !(matches!(
                self.battery_summary,
                BatterySummary::Buds | BatterySummary::DischargingBuds
            ) && c.name == "Case")
    }

    // The selected percentage is a presentation policy, not evidence
    // that the other cells have finished charging.
    pub fn reported_full(&self) -> Option<bool> {
        if self.batteries.is_empty() {
            return self.full.then_some(true);
        }
        let mut cells = self
            .batteries
            .iter()
            .filter(|c| self.contributes(c))
            .peekable();
        cells.peek()?;
        Some(cells.all(|c| (0..=100).contains(&c.percent) && c.full))
    }

    pub fn display_level(&self) -> String {
        self.level_with_label(&self.level)
    }

    /// Translate only known gauge codes. Keep bar counts, vendor text,
    /// percentages and the cache/charge markers intact.
    pub fn localized_level(&self, locale: &str) -> String {
        use localize::translate;
        let label = match self.level.as_str() {
            "Empty" => translate(locale, "电量耗尽", "Empty"),
            "Critical" => translate(locale, "电量极低", "Critical"),
            "Low" => translate(locale, "电量低", "Low"),
            "Medium" => translate(locale, "电量适中", "Medium"),
            "Normal" => translate(locale, "正常", "Normal"),
            "High" => translate(locale, "电量较高", "High"),
            "Good" => translate(locale, "电量充足", "Good"),
            "Full" if self.reported_full() == Some(true) => {
                translate(locale, "已充满", "Fully charged")
            }
            "Full" => translate(locale, "满格", "Full bars"),
            "Charging" => translate(locale, "充电中", "Charging"),
            other => other,
        };
        self.level_with_label(label)
    }

    fn level_with_label(&self, label: &str) -> String {
        if !self.connected {
            return if self.radio_silent { "—" } else { "×" }.into();
        }
        let value = if !label.is_empty() {
            label.to_owned()
        } else if (0..=100).contains(&self.percent) {
            format!("{}%", self.percent)
        } else {
            "—".into()
        };
        if self.asleep || self.cached_at.is_some() {
            format!("~{value}")
        } else if self.reported_full() == Some(true) {
            format!("✓ {value}")
        } else if self.charging {
            format!("⚡ {value}")
        } else {
            value
        }
    }

    pub fn glyph(&self) -> &'static str {
        match self.icon.map(DeviceIcon::key).unwrap_or(&self.kind) {
            "mouse" => "🖱",
            "keyboard" => "⌨",
            "headset" => "🎧",
            "gamepad" => "🎮",
            "phone" => "📱",
            "speaker" => "🔊",
            "microphone" => "🎙",
            _ => "🔋",
        }
    }
}

pub fn demo() -> Vec<Device> {
    [
        ("mouse", "VGN F2 Master", hid::WIRELESS, 86, false),
        ("headset", "Studio Wireless", "Bluetooth", 58, true),
        ("keyboard", "Keychron K8 Max", "Bluetooth LE", 18, false),
        ("gamepad", "DualSense", "USB", 100, true),
    ]
    .into_iter()
    .map(|(kind, name, via, percent, charging)| Device {
        key: format!("demo:{kind}"),
        name: name.into(),
        kind: kind.into(),
        via: via.into(),
        percent,
        charging,
        batteries: if kind == "headset" {
            [("L", 58, true), ("R", 69, true), ("Case", 94, false)]
                .into_iter()
                .map(|(name, percent, charging)| Component {
                    name: name.into(),
                    percent,
                    charging,
                    full: false,
                    ..Default::default()
                })
                .collect()
        } else {
            vec![]
        },
        design_mwh: if kind == "mouse" { 1800 } else { 0 },
        full_mwh: if kind == "mouse" { 1692 } else { 0 },
        ..Default::default()
    })
    .collect()
}

static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
static TRY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
pub fn set_options(trace: bool, experimental: bool) {
    let _ = TRACE.set(trace);
    let _ = TRY.set(experimental);
}
pub fn trace(line: &str) {
    if TRACE.get() != Some(&true) {
        return;
    }
    use std::io::Write;
    let dir = monitor::data_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join("trace.log");
    let rotate = std::fs::metadata(&path).is_ok_and(|m| m.len() > 1024 * 1024);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!rotate)
        .truncate(rotate)
        .open(path)
    {
        let _ = writeln!(f, "{} {line}", chrono::Utc::now().to_rfc3339());
    }
}
#[derive(Default)]
struct CliSession {
    tracker: battery::Tracker,
    gauges: monitor::ScanGauges,
}
static CLI_SESSION: std::sync::OnceLock<std::sync::Mutex<CliSession>> = std::sync::OnceLock::new();

/// One-shot CLI scan, including devices with independent desktop timers.
pub fn scan() -> Vec<Device> {
    scan_impl(ScanPass::All, |source| {
        CLI_SESSION
            .get()
            .map(|lock| {
                lock.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .gauges
                    .deferred_inventory(source)
            })
            .unwrap_or_default()
    })
}

/// Desktop slow worker. Dedicated HID workers provide the fast readings.
pub fn scan_slow() -> Vec<Device> {
    scan_impl(ScanPass::Standard(Default::default()), |_| Vec::new())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventorySource {
    Windows,
    Hid,
    Headset,
}
impl InventorySource {
    fn owns(self, d: &Device) -> bool {
        if monitor::Feed::of(&d.key) != monitor::Feed::Standard {
            return false;
        }
        self == if d.key.starts_with("hsc:") {
            Self::Headset
        } else if d.usb_id.or(d.input_id).is_some() {
            Self::Hid
        } else {
            Self::Windows
        }
    }
}

/// Only routine timers may share a fresh stream sample. Pass their pending
/// checks by value so enumeration and I/O never hold the monitor lock.
pub fn scan_inventory(
    checks: impl Into<hid::InventoryChecks>,
    on_failure: impl Fn(InventorySource) -> Vec<Device>,
) -> Vec<Device> {
    scan_impl(ScanPass::Standard(checks.into()), on_failure)
}

/// Additional pass between two normal inventory deadlines. Carry untouched
/// keys as empty placeholders so they cannot refresh a sample or lose state.
#[derive(Default)]
pub struct FollowUp {
    hid: hid::traffic::Focus,
    hid_keys: Vec<String>,
    windows: windows_devices::Targets,
    discover_windows: bool,
}
impl FollowUp {
    /// A physical change must update all listener registrations and discovery
    /// metadata even when only part of the inventory needs an active query.
    pub fn on_hotplug(mut self) -> Self {
        self.hid.inventory = true;
        self
    }

    pub fn scan(mut self) -> Vec<Device> {
        let mut devices = Vec::new();
        let discover = self.discover_windows;
        let windows = (discover || !self.windows.is_empty()).then(|| {
            let mut targets = self.windows.clone();
            targets.retain(|key, _| !key.starts_with("hsc:"));
            let headset: Vec<_> = self
                .windows
                .keys()
                .filter(|key| key.starts_with("hsc:"))
                .cloned()
                .collect();
            std::thread::spawn(move || {
                let mut rows = if !discover && targets.is_empty() {
                    vec![]
                } else {
                    let keys = targets.keys().cloned().collect::<Vec<_>>();
                    let result = if discover {
                        windows_devices::try_scan()
                    } else {
                        windows_devices::scan_for(targets)
                    };
                    result.unwrap_or_else(|| keys.into_iter().map(Device::unavailable).collect())
                };
                if !headset.is_empty() {
                    headset::append_with_fallback(&mut rows, || {
                        headset.into_iter().map(Device::unavailable).collect()
                    });
                }
                rows
            })
        });
        let hid = (!self.hid.pairs.is_empty()).then(|| {
            let focus = hid::traffic::Focus {
                pairs: std::mem::take(&mut self.hid.pairs),
                untouched: self.hid.untouched.clone(),
                inventory: self.hid.inventory,
            };
            hid::scan_focused(Some(focus))
        });
        let rows = windows.map(|worker| worker.join());
        if let Some(hid) = hid {
            devices.extend(hid.with_fallback(|| {
                std::mem::take(&mut self.hid_keys)
                    .into_iter()
                    .map(Device::unavailable)
                    .collect()
            }));
        }
        if let Some(rows) = rows {
            match rows {
                Ok(rows) => devices.extend(rows),
                Err(_) => devices.extend(self.windows.keys().cloned().map(Device::unavailable)),
            }
        }
        self.complete(devices)
    }
    fn complete(self, mut devices: Vec<Device>) -> Vec<Device> {
        // The external headset tool enumerates all headsets even when only
        // one was requested. It must not renew, discover or notify siblings.
        devices.retain(|d| !d.key.starts_with("hsc:") || self.windows.contains_key(&d.key));
        let mut rows = monitor::normalize(devices);
        for key in self.hid.untouched {
            if !rows.iter().any(|d| d.key == key) {
                rows.push(Device {
                    key,
                    replayed: true,
                    ..Default::default()
                });
            }
        }
        rows
    }
}

enum ScanPass {
    All,
    Standard(hid::InventoryChecks),
}
fn scan_impl(pass: ScanPass, on_failure: impl Fn(InventorySource) -> Vec<Device>) -> Vec<Device> {
    let start = std::time::Instant::now();
    let devices = collect(pass, on_failure);
    trace(&format!(
        "poll elapsed_ms={} devices={} fresh={} offline={}",
        start.elapsed().as_millis(),
        devices.len(),
        devices.iter().filter(|d| d.live()).count(),
        devices.iter().filter(|d| !d.connected).count()
    ));
    devices
}
fn collect(pass: ScanPass, on_failure: impl Fn(InventorySource) -> Vec<Device>) -> Vec<Device> {
    let (all, checks) = match pass {
        ScanPass::All => (true, Default::default()),
        ScanPass::Standard(keys) => (false, keys),
    };
    let hid = std::thread::spawn(move || hid::scan_pass(None, checks));
    let mut devices =
        windows_devices::try_scan().unwrap_or_else(|| on_failure(InventorySource::Windows));
    if all {
        devices.extend(crate::hid::poll_scheduled());
        devices.extend(crate::hid::custom::poll());
        devices.extend(windows_devices::host::read().unwrap_or_default());
    }
    let hid = hid.join().unwrap_or_default();
    // Finish potentially blocking I/O before validating the HID snapshot.
    // Keep native readings ahead of the optional helper for deduplication.
    let headsets = headset::inventory();
    devices.extend(hid.with_fallback(|| on_failure(InventorySource::Hid)));
    if let Some(headsets) = headsets {
        headsets.append(&mut devices, || on_failure(InventorySource::Headset));
    }
    let mut devices = monitor::normalize(devices);
    if all {
        // Keep the same transition handling across consecutive --watch scans.
        let now = chrono::Utc::now().timestamp();
        let mut session = CLI_SESSION
            .get_or_init(|| {
                std::sync::Mutex::new(CliSession {
                    tracker: monitor::scan_tracker(&devices, now),
                    gauges: Default::default(),
                })
            })
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let CliSession { tracker, gauges } = &mut *session;
        tracker.prune(now);
        gauges.apply(&mut devices, now, tracker);
    }
    devices
}

pub fn diagnostics() -> String {
    format!(
        "BatteryHub {}\n{}\n{}\n",
        env!("CARGO_PKG_VERSION"),
        hid::dump(),
        windows_devices::dump()
    )
}

pub mod headset;
pub mod idle;
pub mod localize;
pub mod screen;
