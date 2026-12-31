//! Optional idle disconnect for Bluetooth peripherals. Verify the physical
//! container and one unambiguous peer before closing a link. Never disable
//! a USB receiver or infer inactivity from missing battery reports.
mod audio;

use crate::windows_devices::pnp::Devices;
use std::{
    collections::{BTreeMap, BTreeSet},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Devices::{Bluetooth::*, HumanInterfaceDevice::*},
    Foundation::*,
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        ReadFile,
    },
    System::{
        IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
        RemoteDesktop::{ProcessIdToSessionId, WTSGetActiveConsoleSessionId},
        Threading::{CreateEventW, GetCurrentProcessId},
    },
    UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Gamepad,
    Input,
    Audio,
}

fn target(d: &crate::Device) -> Option<(String, Kind)> {
    if d.via != "Bluetooth" {
        return None;
    }
    let kind = match d.kind.as_str() {
        "gamepad" => Kind::Gamepad,
        "mouse" | "keyboard" => Kind::Input,
        "speaker" | "headset" | "microphone" => Kind::Audio,
        _ => return None,
    };
    Some((container(&d.key)?, kind))
}

pub fn supported(d: &crate::Device) -> bool {
    target(d).is_some()
}

#[derive(Default)]
pub struct Watcher {
    minutes: u32,
    jobs: BTreeMap<(String, Kind), Job>,
}

struct Job {
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<()>,
    retry_after: Instant,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Watcher {
    pub fn configure<'a>(
        &mut self,
        minutes: u32,
        devices: impl IntoIterator<Item = &'a crate::Device>,
    ) {
        if self.minutes != minutes || !matches!(minutes, 10 | 15 | 30 | 60) {
            self.jobs.clear();
            self.minutes = minutes;
        }
        if !matches!(minutes, 10 | 15 | 30 | 60) {
            return;
        }
        let keys: BTreeSet<_> = devices
            .into_iter()
            .filter(|d| d.connected && !d.asleep)
            .filter_map(target)
            .take(16)
            .collect();
        // An unsupported report or a sharing violation can end the watch at
        // once. Don't reopen that interface on every battery or link update.
        let now = Instant::now();
        self.jobs.retain(|key, job| {
            keys.contains(key) && (now < job.retry_after || !job.thread.is_finished())
        });
        for key in keys {
            if self.jobs.contains_key(&key) {
                continue;
            }
            let cancel = Arc::new(AtomicBool::new(false));
            let signal = Arc::clone(&cancel);
            let (id, kind) = key.clone();
            if let Ok(thread) =
                thread::Builder::new()
                    .name("bluetooth-idle".into())
                    .spawn(move || {
                        if signal.load(Ordering::Acquire) {
                            return;
                        }
                        let interval = Duration::from_secs(u64::from(minutes) * 60);
                        if kind == Kind::Gamepad {
                            let _ = watch(&id, interval, &signal);
                        } else {
                            let _ = watch_peripheral(&id, kind, interval, &signal);
                        }
                    })
            {
                self.jobs.insert(
                    key,
                    Job {
                        cancel,
                        thread,
                        retry_after: now + Duration::from_secs(60),
                    },
                );
            }
        }
    }
}

pub(crate) fn container(key: &str) -> Option<String> {
    let group = key.strip_prefix("bt:")?;
    crate::windows_devices::pnp::peripheral_container(group).then(|| group.to_ascii_uppercase())
}

fn bluetooth_address(instance: &str) -> Option<u64> {
    let tail = instance
        .strip_prefix(r"BTHENUM\DEV_")
        .or_else(|| instance.strip_prefix(r"BTHLE\DEV_"))?;
    let id = tail.split('\\').next()?;
    if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u64::from_str_radix(id, 16).ok()?;
    (value != 0 && value != 0xffff_ffff_ffff).then_some(value)
}

fn bluetooth_hid(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    path.contains("{00001124-0000-1000-8000-00805f9b34fb}")
        || path.contains("{00001812-0000-1000-8000-00805f9b34fb}")
}

fn peer(container: &str) -> Option<u64> {
    let list = Devices::present(None)?;
    let mut address = None;
    for node in list.nodes() {
        let Some(id) = node.instance().as_deref().and_then(bluetooth_address) else {
            continue;
        };
        if !node.has_problem() && node.container("") == container {
            if address.is_some_and(|previous| previous != id) {
                return None;
            }
            address = Some(id);
        }
    }
    address
}

fn open(path: &str, access: u32) -> Option<OwnedHandle> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: the path is NUL terminated. Each successful CreateFileW result
    // is transferred to a single owning handle.
    let file = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            null_mut(),
        )
    };
    if file.is_null() || file == INVALID_HANDLE_VALUE {
        return None;
    }
    Some(unsafe { OwnedHandle::from_raw_handle(file) })
}

struct Descriptor(PHIDP_PREPARSED_DATA);

impl Descriptor {
    fn load(file: &OwnedHandle) -> Option<(Self, HIDP_CAPS)> {
        let mut data = 0;
        if !unsafe { HidD_GetPreparsedData(file.as_raw_handle(), &mut data) } {
            return None;
        }
        let descriptor = Descriptor(data);
        let mut caps = HIDP_CAPS::default();
        let status = unsafe { HidP_GetCaps(data, &mut caps) };
        (status == HIDP_STATUS_SUCCESS).then_some((descriptor, caps))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe { HidD_FreePreparsedData(self.0) };
    }
}

fn gamepad_path(container: &str) -> Option<String> {
    let list = Devices::present(Some(&GUID_DEVINTERFACE_HID))?;
    let mut target = None;
    for (path, node) in list.interfaces(GUID_DEVINTERFACE_HID) {
        if !bluetooth_hid(&path) || node.container("") != container {
            continue;
        }
        let (_, caps) = Descriptor::load(&open(&path, 0)?)?;
        match (caps.UsagePage, caps.Usage) {
            (1, 4 | 5) if target.is_none() => target = Some(path),
            // Never pick one of multiple gamepad collections or disconnect
            // a composite device which also acts as a mouse or keyboard.
            (1, 2 | 4 | 5 | 6 | 7) => return None,
            _ => {}
        }
    }
    target
}

#[derive(Clone, Copy)]
struct Axis {
    page: u16,
    usage: u16,
    link: u16,
    min: i32,
    max: i32,
    bits: u16,
    absolute: bool,
    rest: Option<i32>,
}

impl Axis {
    fn decode(&self, raw: u32) -> i32 {
        if self.min < 0 && (1..32).contains(&self.bits) {
            let shift = 32 - self.bits;
            ((raw << shift) as i32) >> shift
        } else {
            raw as i32
        }
    }

    fn moved(&self, old: i32, new: i32) -> bool {
        let range = i64::from(self.max) - i64::from(self.min);
        if range <= 0 || (self.page == 1 && self.usage == 0x39) {
            old != new
        } else {
            i64::from(old.abs_diff(new)) * 100 >= range * 8
        }
    }

    // A constant deflection is still input even if the controller sends no
    // further changes. Never learn an arbitrary held position as a resting one.
    fn engaged(&mut self, value: i32) -> bool {
        if !self.absolute {
            return value != 0;
        }
        if (self.page, self.usage) == (1, 0x39) {
            return (self.min..=self.max).contains(&value);
        }
        if !(self.min..=self.max).contains(&value) || self.min >= self.max {
            return true;
        }
        let middle = self.min.midpoint(self.max);
        let neutral = match (self.page, self.usage) {
            (1, 0x30 | 0x31) => middle,
            // Simulation controls: throttle, accelerator and brake.
            (2, 0xbb | 0xc4 | 0xc5) => self.min,
            _ if self.min < 0 => middle,
            // Unsigned secondary axes may represent either a centered
            // stick or a trigger. Once observed, keep the same neutral
            // until this watch ends, including across long button holds.
            _ => match self.rest {
                Some(rest) => rest,
                None if !self.moved(middle, value) => *self.rest.insert(middle),
                None if !self.moved(self.min, value) => *self.rest.insert(self.min),
                None => return true,
            },
        };
        self.moved(neutral, value)
    }
}

#[derive(Default)]
struct Controls {
    axes: Vec<Axis>,
    buttons: bool,
    previous: Option<Vec<i32>>,
    held: bool,
}

impl Controls {
    fn observe(&mut self, values: &[i32], held: bool) -> bool {
        let mut held = held;
        for (axis, &value) in self.axes.iter_mut().zip(values) {
            held |= axis.engaged(value);
        }
        let movement = self.previous.as_ref().is_none_or(|old| {
            self.axes
                .iter()
                .zip(old.iter().zip(values))
                .any(|(axis, (&a, &b))| axis.moved(a, b))
        });
        let active = movement || held || self.held;
        if active {
            let previous = self.previous.get_or_insert_with(Vec::new);
            previous.clear();
            previous.extend_from_slice(values);
        }
        self.held = held;
        active
    }
}

fn input_page(page: u16) -> bool {
    matches!(page, 1 | 2 | 5 | 9 | 12)
}

struct Reader {
    file: OwnedHandle,
    event: OwnedHandle,
    descriptor: Descriptor,
    buffer: Vec<u8>,
    values: Vec<i32>,
    reports: BTreeMap<u8, Controls>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PadInput {
    NoReport,
    Neutral,
    Active,
}

// The identity check can take long enough to queue several reports. A
// single neutral frame followed by a button press is not proof of inactivity.
// A continuously busy queue is inconclusive, so defer disconnection.
fn drained_idle(mut read: impl FnMut() -> Option<PadInput>) -> Option<bool> {
    for _ in 0..32 {
        match read()? {
            PadInput::NoReport => return Some(true),
            PadInput::Neutral => {}
            PadInput::Active => return Some(false),
        }
    }
    Some(false)
}

impl Reader {
    fn new(path: &str) -> Option<Self> {
        let file = open(path, GENERIC_READ)?;
        let (descriptor, caps) = Descriptor::load(&file)?;
        if caps.UsagePage != 1
            || !matches!(caps.Usage, 4 | 5)
            || !(1..=4096).contains(&caps.InputReportByteLength)
            || caps.NumberInputValueCaps > 128
            || caps.NumberInputButtonCaps > 128
        {
            return None;
        }
        let mut reports = BTreeMap::<u8, Controls>::new();
        // SAFETY: all arrays are sized from this handle's own descriptor.
        // Read the Range union variant only when IsRange is set.
        unsafe {
            let mut n = caps.NumberInputButtonCaps;
            let mut buttons = vec![HIDP_BUTTON_CAPS::default(); n as usize];
            if n == 0
                || HidP_GetButtonCaps(HidP_Input, buttons.as_mut_ptr(), &mut n, descriptor.0)
                    != HIDP_STATUS_SUCCESS
            {
                return None;
            }
            for cap in buttons
                .iter()
                .take(n as usize)
                .filter(|b| input_page(b.UsagePage))
            {
                reports.entry(cap.ReportID).or_default().buttons = true;
            }
            let mut n = caps.NumberInputValueCaps;
            let mut values = vec![HIDP_VALUE_CAPS::default(); n as usize];
            if n == 0
                || HidP_GetValueCaps(HidP_Input, values.as_mut_ptr(), &mut n, descriptor.0)
                    != HIDP_STATUS_SUCCESS
            {
                return None;
            }
            for cap in values.iter().take(n as usize) {
                let (lo, hi) = if cap.IsRange {
                    (cap.Anonymous.Range.UsageMin, cap.Anonymous.Range.UsageMax)
                } else {
                    (cap.Anonymous.NotRange.Usage, cap.Anonymous.NotRange.Usage)
                };
                let (lo, hi) = match cap.UsagePage {
                    1 if hi >= 0x30 && lo <= 0x39 => (lo.max(0x30), hi.min(0x39)),
                    2 | 5 => (lo, hi),
                    _ => continue,
                };
                // A range contains separately addressable axes. In contrast
                // a repeated single usage needs HidP_GetUsageValueArray.
                // A partial picture must never authorize disconnection.
                if lo > hi
                    || hi - lo >= 128
                    || !(1..=32).contains(&cap.BitSize)
                    || cap.ReportCount == 0
                    || (!cap.IsRange && cap.ReportCount > 1)
                {
                    return None;
                }
                let axes = &mut reports.entry(cap.ReportID).or_default().axes;
                if axes.len() + usize::from(hi - lo) + 1 > 128 {
                    return None;
                }
                for usage in lo..=hi {
                    axes.push(Axis {
                        page: cap.UsagePage,
                        usage,
                        link: cap.LinkCollection,
                        min: cap.LogicalMin,
                        max: cap.LogicalMax,
                        bits: cap.BitSize,
                        absolute: cap.IsAbsolute,
                        rest: None,
                    });
                }
            }
        }
        if !reports.values().any(|r| r.buttons) || !reports.values().any(|r| !r.axes.is_empty()) {
            return None;
        }
        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if event.is_null() {
            return None;
        }
        Some(Self {
            file,
            event: unsafe { OwnedHandle::from_raw_handle(event) },
            descriptor,
            buffer: vec![0; caps.InputReportByteLength as usize],
            values: Vec::new(),
            reports,
        })
    }

    /// None means the watch is unreliable and must end without a disconnect.
    /// A timeout is a successful wait with no new input.
    fn read(&mut self, timeout_ms: u32) -> Option<PadInput> {
        let file = self.file.as_raw_handle();
        let mut ov = OVERLAPPED {
            hEvent: self.event.as_raw_handle(),
            ..Default::default()
        };
        let mut bytes = 0;
        let len = self.buffer.len() as u32;
        // SAFETY: buffer, event and stack OVERLAPPED remain alive at the same
        // addresses until completion. Even a cancelled read is drained.
        unsafe {
            if ReadFile(file, self.buffer.as_mut_ptr(), len, &mut bytes, &mut ov) == 0 {
                if GetLastError() != ERROR_IO_PENDING {
                    return None;
                }
                if GetOverlappedResultEx(file, &ov, &mut bytes, timeout_ms, 0) == 0 {
                    let timeout = GetLastError() == WAIT_TIMEOUT;
                    CancelIoEx(file, &ov);
                    if GetOverlappedResult(file, &ov, &mut bytes, 1) == 0 {
                        return (timeout && GetLastError() == ERROR_OPERATION_ABORTED)
                            .then_some(PadInput::NoReport);
                    }
                }
            }
        }
        if bytes != len {
            return None;
        }
        let report = self.reports.get_mut(&self.buffer[0])?;
        let data = self.buffer.as_ptr();
        let mut held = false;
        // SAFETY: HidP functions receive the complete input report and its
        // matching descriptor. Reject every parse failure rather than treating
        // an unknown report as an absence of movement.
        unsafe {
            if report.buttons {
                let mut pressed = [USAGE_AND_PAGE::default(); 128];
                let mut count = pressed.len() as u32;
                if HidP_GetUsagesEx(
                    HidP_Input,
                    0,
                    pressed.as_mut_ptr(),
                    &mut count,
                    self.descriptor.0,
                    data,
                    len,
                ) != HIDP_STATUS_SUCCESS
                {
                    return None;
                }
                held = pressed
                    .iter()
                    .take(count as usize)
                    .any(|p| input_page(p.UsagePage));
            }
            self.values.clear();
            for axis in &report.axes {
                let mut raw = 0;
                if HidP_GetUsageValue(
                    HidP_Input,
                    axis.page,
                    axis.link,
                    axis.usage,
                    &mut raw,
                    self.descriptor.0,
                    data,
                    len,
                ) != HIDP_STATUS_SUCCESS
                {
                    return None;
                }
                self.values.push(axis.decode(raw));
            }
            Some(if report.observe(&self.values, held) {
                PadInput::Active
            } else {
                PadInput::Neutral
            })
        }
    }

    fn observed(&self) -> bool {
        self.reports
            .values()
            .all(|r| r.previous.is_some() && !r.held)
    }
}

/// One immutable snapshot for a worker round. The HID worker never needs
/// the monitor lock. Only active requests are spaced out, not passive input.
#[derive(Default, Clone)]
pub struct QueryPlan {
    idle: bool,
    exempt: BTreeSet<String>,
    minimum: BTreeMap<String, u64>,
    // Charging keeps its exemption from idle/event-only and game delays.
    // This separate, bounded spacing only replaces fast repeated queries.
    stable_charge: BTreeMap<String, Duration>,
}
impl QueryPlan {
    pub(crate) fn charge_gap(&self, key: &str, base: Duration) -> Option<Duration> {
        self.stable_charge.get(key).map(|gap| base.max(*gap))
    }

    #[cfg(test)]
    pub(crate) fn with_charge_gap(key: &str, seconds: u64) -> Self {
        let mut plan = Self::resting(&[key]);
        plan.stable_charge
            .insert(key.to_owned(), Duration::from_secs(seconds));
        plan
    }
    pub(crate) fn exempt(&self, key: &str) -> bool {
        self.exempt.contains(key)
    }
    #[cfg(test)]
    pub(crate) fn resting(exceptions: &[&str]) -> Self {
        Self {
            idle: true,
            exempt: exceptions.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        }
    }
    pub(crate) fn interval(&self, key: &str, normal: Duration) -> Duration {
        self.for_policy(key, normal, Default::default())
    }
    pub(crate) fn for_policy(
        &self,
        key: &str,
        normal: Duration,
        policy: crate::energy::PowerPolicy,
    ) -> Duration {
        if (!self.idle && !self.minimum.contains_key(key))
            || self.exempt.contains(key)
            || policy.mode == crate::energy::Mode::Normal
            || (!self.idle && policy.mode != crate::energy::Mode::Adaptive)
        {
            return normal;
        }
        let floor = self
            .minimum
            .get(key)
            .copied()
            .unwrap_or(u64::from(policy.idle_interval_sec));
        normal.max(Duration::from_secs(floor))
    }
}

/// A temporary policy used only by BatteryHub's own polling workers.
/// No system-wide settings, device configuration or game process is changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GamePerformance {
    Normal,
    #[default]
    Balanced,
    Quiet,
}
impl GamePerformance {
    pub(crate) fn query_seconds(self) -> u64 {
        match self {
            Self::Normal => 0,
            Self::Balanced => 15,
            Self::Quiet => 30,
        }
    }
    fn minimum(self, feed: crate::monitor::Feed) -> u64 {
        match (self, feed) {
            (Self::Balanced, crate::monitor::Feed::Standard) => 90,
            (Self::Quiet, crate::monitor::Feed::Standard) => 120,
            _ => self.query_seconds(),
        }
    }
    pub(crate) fn defer_ms(self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::Balanced => 240,
            Self::Quiet => 600,
        }
    }
}

/// Session inactivity is a scheduling hint, never evidence that a peripheral
/// is asleep or disconnected. We do not inspect key codes or coordinates.
pub struct PollBudget {
    last: Option<(u32, Instant)>,
    used: BTreeMap<String, Instant>,
    idle: bool,
    pub conserving: bool,
    standard_floor: Option<u64>,
    game: GamePerformance,
    game_floor: u64,
}

impl Default for PollBudget {
    fn default() -> Self {
        Self {
            last: None,
            used: BTreeMap::new(),
            idle: false,
            conserving: false,
            standard_floor: None,
            // Balanced is a preference for an active game, not the initial
            // polling state before a game has been detected.
            game: GamePerformance::Normal,
            game_floor: 0,
        }
    }
}

impl PollBudget {
    /// The standard scheduler already samples the session once per second.
    /// Use that same sample to release cold waits for both polling routes.
    pub fn update_monitor(
        &mut self,
        now: Instant,
        m: &mut crate::monitor::Monitor,
        feed: crate::monitor::Feed,
        active: bool,
    ) -> bool {
        self.update_game(now, m, feed, active);
        feed == crate::monitor::Feed::Standard
            && !m.demo
            && m.settings.adaptive_poll
            && m.resume_idle_session(self.last.map(|v| v.0))
    }
    pub fn update(
        &mut self,
        now: Instant,
        m: &crate::monitor::Monitor,
        feed: crate::monitor::Feed,
    ) {
        self.update_game(now, m, feed, false);
    }
    pub fn update_game(
        &mut self,
        now: Instant,
        m: &crate::monitor::Monitor,
        feed: crate::monitor::Feed,
        active: bool,
    ) {
        self.game = if m.settings.adaptive_poll && active {
            m.settings.game_performance
        } else {
            GamePerformance::Normal
        };
        self.game_floor = 0;
        self.observe(now, input_stamp(), m, feed);
        self.apply_game(m, feed);
        if feed == crate::monitor::Feed::Standard {
            let recent = crate::activity::recent_keys(&m.devices, &mut self.used);
            for d in &m.devices {
                let policy = crate::hid::custom::power_policy(d);
                let game = self.can_slow(m, d, policy).then_some(self.game);
                crate::hid::traffic::priority_with_charge(
                    &d.key,
                    Self::urgent(m, d) || Self::targeted(m, d),
                    recent.contains(&d.key),
                    policy,
                    game,
                    Self::steady_charge(m, d, policy),
                );
            }
            let quiet = self.quiet_channels(now, m, &recent);
            // A listener alone is not evidence of battery or link state.
            // Never pass this hint to the general timers,
            // device visibility, or the session idle calculation.
            let listening = self.startup_listeners(now, m, &recent);
            let guarded = crate::hid::traffic::configure_rest(
                m,
                &quiet,
                &listening,
                self.delay(feed, Duration::from_secs(m.settings.interval)),
                self.last.filter(|_| self.idle).map(|v| v.0),
            );
            crate::hid::conserve_power(&quiet);
            // An inactive mouse alone does not mean the user has left.
            // Suppress routine status writes only with both system-wide
            // inactivity and the existing receiver-level exclusions.
            if self.idle {
                // A timer can postpone before traffic admission. Let the
                // verified input guard own its device so that a global wake
                // cannot generate a second, unscoped poll for that receiver.
                crate::hid::idle_timers(&quiet.difference(&guarded).copied().collect());
            } else {
                crate::hid::idle_timers(&BTreeSet::new());
            }
        }
    }
    fn targeted(m: &crate::monitor::Monitor, d: &crate::Device) -> bool {
        let feed = crate::monitor::Feed::of(&d.key);
        m.confirming(feed, &d.key)
            || (feed == crate::monitor::Feed::Standard
                && m.retrying_link(&d.key)
                && m.settings.visible(d))
    }

    fn steady_charge(
        m: &crate::monitor::Monitor,
        d: &crate::Device,
        policy: crate::energy::PowerPolicy,
    ) -> Option<Duration> {
        if !m.settings.adaptive_poll
            || policy.mode != crate::energy::Mode::Adaptive
            || policy.interaction == crate::energy::Interaction::Passive
            || m.settings
                .devices
                .get(&d.key)
                .is_some_and(|p| p.query_mode == crate::energy::Interaction::Passive)
            || !(d.charging || d.batteries.iter().any(|p| p.reporting() && p.charging))
            || Self::targeted(m, d)
            || m.pending_gauge(&d.key)
        {
            return None;
        }
        let low = m.settings.display_levels(&d.key)[0];
        let target = m.settings.devices.get(&d.key).map_or(0, |p| p.charge_limit);
        let gap = crate::energy::charge_gap(d, low, target)?;
        Some(gap.min(Duration::from_secs(m.settings.interval)))
    }

    fn can_slow(
        &self,
        m: &crate::monitor::Monitor,
        d: &crate::Device,
        policy: crate::energy::PowerPolicy,
    ) -> bool {
        self.game != GamePerformance::Normal
            && d.live()
            && policy.mode == crate::energy::Mode::Adaptive
            && !Self::urgent(m, d)
            && !Self::targeted(m, d)
            && !matches!(d.level.as_str(), "Empty" | "Critical" | "Low" | "Charging")
    }

    fn apply_game(&mut self, m: &crate::monitor::Monitor, feed: crate::monitor::Feed) {
        // Only standard inventory has a separate, targeted follow-up clock.
        // A disconnect or a wake must not advance a full scan of its peers.
        let standard = feed == crate::monitor::Feed::Standard;
        if self.game == GamePerformance::Normal || (!standard && m.needs_confirmation(feed)) {
            return;
        }
        let mut connected = m
            .devices
            .iter()
            .filter(|d| crate::monitor::Feed::of(&d.key) == feed && d.connected)
            .peekable();
        if connected.peek().is_some()
            && connected.all(|d| {
                let policy = crate::hid::custom::power_policy(d);
                if standard && !d.live() && Self::targeted(m, d) {
                    return policy.mode == crate::energy::Mode::Adaptive && !Self::urgent(m, d);
                }
                self.can_slow(m, d, policy)
            })
        {
            self.game_floor = self.game.minimum(feed);
            self.conserving = true;
        }
    }

    pub fn plan(&self, m: &crate::monitor::Monitor, feed: crate::monitor::Feed) -> QueryPlan {
        if !m.settings.adaptive_poll {
            return QueryPlan::default();
        }
        let mut plan = QueryPlan {
            idle: self.idle,
            ..Default::default()
        };
        for d in m
            .devices
            .iter()
            .filter(|d| crate::monitor::Feed::of(&d.key) == feed)
        {
            let policy = crate::hid::custom::power_policy(d);
            if policy.mode == crate::energy::Mode::Normal
                || Self::urgent(m, d)
                || Self::targeted(m, d)
            {
                plan.exempt.insert(d.key.clone());
                // Always keep scheduled and personal readers within their
                // existing stable-query limit, including shared receivers.
                if let Some(gap) = Self::steady_charge(m, d, policy) {
                    let cap = 15.min(u64::from(policy.idle_interval_sec));
                    plan.stable_charge
                        .insert(d.key.clone(), gap.min(Duration::from_secs(cap)));
                }
            } else {
                let mut floor = if self.idle {
                    crate::energy::learned(&d.key, policy)
                } else {
                    0
                };
                if self.can_slow(m, d, policy) {
                    floor = floor.max(self.game.minimum(feed));
                }
                if floor > 0 {
                    plan.minimum.insert(d.key.clone(), floor);
                }
            }
        }
        plan
    }
    fn urgent(m: &crate::monitor::Monitor, d: &crate::Device) -> bool {
        let low = (m.settings.display_levels(&d.key)[0] + 2).min(100);
        // Some wired peers report a fresh charge state with a cached level.
        (d.connected
            && !d.asleep
            && (d.charging || d.pending_until.is_some() || m.pending_gauge(&d.key)))
            || (d.live() || d.idle_retained())
                && ((crate::energy::changing(&d.key)
                    && !(m.settings.adaptive_poll
                        && crate::energy::minor_change(&d.key)
                        && Self::event_idle(m, d)))
                    || d.low_signal
                    || d.percent <= low
                    || d.batteries
                        .iter()
                        .any(|b| b.reporting() && (b.charging || b.low_signal || b.percent <= low)))
    }

    // A timer is not evidence of activity. Once the short input burst
    // has ended, a healthy source can wait for its next real event even
    // if the global 60-second quiet threshold has not yet elapsed.
    fn event_idle(m: &crate::monitor::Monitor, d: &crate::Device) -> bool {
        let Some(pair) = d.input_id else { return false };
        if d.via != crate::hid::WIRELESS
            || !matches!(d.kind.as_str(), "keyboard" | "mouse")
            || !matches!(
                crate::monitor::Feed::of(&d.key),
                crate::monitor::Feed::Standard | crate::monitor::Feed::Custom
            )
            || !(d.live() || d.idle_retained())
            || d.receiver_only
            || d.inventory_incomplete
            || d.no_response
            || d.asleep
            || d.charging
            || d.low_signal
            || d.pending_until.is_some()
            || !d.batteries.is_empty()
            || d.percent <= m.settings.display_levels(&d.key)[0] + 2
            || !crate::activity::listener_healthy(pair, &d.kind)
            || !crate::activity::can_identify(d, &m.devices)
            || !crate::activity::quiet_source(pair, &d.kind)
            || m.devices.iter().any(|other| {
                other.key != d.key && (other.usb_id == Some(pair) || other.input_id == Some(pair))
            })
        {
            return false;
        }
        let policy = crate::hid::custom::power_policy(d);
        policy.prefer_activity
            && policy.mode == crate::energy::Mode::Adaptive
            && policy.idle_watch != crate::energy::IdleWatch::Timed
    }

    fn startup_listeners(
        &self,
        now: Instant,
        m: &crate::monitor::Monitor,
        recent: &std::collections::HashSet<String>,
    ) -> BTreeMap<(u16, u16), Instant> {
        if !m.settings.adaptive_poll || self.last.is_none() {
            return BTreeMap::new();
        }
        m.devices
            .iter()
            .filter_map(|d| {
                let pair = d.input_id?;
                if !matches!(d.kind.as_str(), "keyboard" | "mouse")
                    || !d.connected
                    || d.asleep
                    || d.via != crate::hid::WIRELESS
                    || !(d.live() || d.idle_retained())
                    || recent.contains(&d.key)
                    || Self::urgent(m, d)
                    || Self::targeted(m, d)
                {
                    return None;
                }
                let since = crate::activity::listening_since(d, &m.devices)?;
                // The admission check below runs at the physical deadline.
                // Arm this hint one budget tick early to cover staggered scans.
                (now.saturating_duration_since(since) >= Duration::from_secs(59)
                    || crate::hid::custom::power_policy(d).idle_watch
                        != crate::energy::IdleWatch::Timed)
                    .then_some((pair, since))
            })
            .collect()
    }

    // Suppress only supplemental requests. Keep the normal inventory scan
    // and event listener even if a different endpoint needs frequent checks.
    fn quiet_channels(
        &mut self,
        now: Instant,
        m: &crate::monitor::Monitor,
        recent: &std::collections::HashSet<String>,
    ) -> BTreeSet<(u16, u16)> {
        if !m.settings.adaptive_poll || self.last.is_none() {
            self.used.clear();
            return BTreeSet::new();
        }
        if !self.used.is_empty() {
            let present: std::collections::HashSet<_> = m
                .devices
                .iter()
                .filter(|d| d.input_id.is_some())
                .map(|d| d.key.as_str())
                .collect();
            self.used.retain(|key, _| present.contains(key.as_str()));
        }
        let mut quiet = BTreeSet::new();
        let mut exempt = BTreeSet::new();
        for d in &m.devices {
            let Some(pair) = d.input_id else { continue };
            if recent.contains(&d.key) {
                self.used.insert(d.key.clone(), now);
            }
            // A per-device input may arrive between sampling LASTINPUTINFO
            // and collecting Raw Input. Keep its own 60 s window even if the
            // global idle stamp still refers to the previous sample.
            let idle = self
                .used
                .get(&d.key)
                .map_or(self.idle || d.idle_retained(), |t| {
                    now.saturating_duration_since(*t) >= Duration::from_secs(60)
                });
            if (idle || (!recent.contains(&d.key) && Self::event_idle(m, d)))
                && !Self::urgent(m, d)
                && !Self::targeted(m, d)
                && crate::hid::custom::power_policy(d).mode != crate::energy::Mode::Normal
            {
                quiet.insert(pair);
            } else {
                exempt.insert(pair);
            }
        }
        quiet.retain(|pair| !exempt.contains(pair));
        quiet
    }
    fn observe(
        &mut self,
        now: Instant,
        stamp: Option<u32>,
        m: &crate::monitor::Monitor,
        feed: crate::monitor::Feed,
    ) {
        self.idle = false;
        self.standard_floor = None;
        self.conserving = false;
        let Some(value) = stamp else {
            self.last = None;
            return;
        };
        if !m.settings.adaptive_poll {
            self.last = None;
            return;
        }
        let Some((_, since)) = self.last.filter(|(v, _)| *v == value) else {
            self.last = Some((value, now));
            return;
        };
        if now.saturating_duration_since(since) < Duration::from_secs(300) {
            return;
        }
        self.idle = true;
        self.conserving = !m
            .devices
            .iter()
            .any(|d| crate::monitor::Feed::of(&d.key) == feed && Self::urgent(m, d));
        // A shared inventory scan uses the shortest applicable deadline.
        // An offline record must not pin every other device to its interval.
        if self.conserving && feed == crate::monitor::Feed::Standard {
            // A targeted confirmation may bypass the idle floor for that
            // device, but it must not advance the next full inventory.
            self.standard_floor = m
                .devices
                .iter()
                .filter(|d| d.connected && crate::monitor::Feed::of(&d.key) == feed)
                .map(|d| {
                    let policy = crate::hid::custom::power_policy(d);
                    if policy.mode == crate::energy::Mode::Normal {
                        0
                    } else {
                        crate::energy::learned(&d.key, policy)
                    }
                })
                .min();
            if self.standard_floor == Some(0) {
                self.conserving = false;
            }
        }
    }
    pub fn delay(&self, feed: crate::monitor::Feed, normal: Duration) -> Duration {
        if !self.conserving {
            return normal;
        }
        if self.game_floor > 0 && !self.idle {
            return normal.max(Duration::from_secs(self.game_floor));
        }
        normal.max(Duration::from_secs(self.game_floor.max(
            if feed == crate::monitor::Feed::Standard {
                self.standard_floor.unwrap_or(120)
            } else {
                30
            },
        )))
    }
}

pub(crate) fn input_stamp() -> Option<u32> {
    let mut session = 0;
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: the outputs are valid stack-allocated Windows structures.
    unsafe {
        let active = WTSGetActiveConsoleSessionId();
        if active == u32::MAX
            || ProcessIdToSessionId(GetCurrentProcessId(), &mut session) == 0
            || active != session
            || GetLastInputInfo(&mut info) == 0
        {
            return None;
        }
    }
    Some(info.dwTime)
}

/// Session activity can request a scan, never prove which peripheral woke up.
/// Don't keep rescheduling during continuous typing or pointer movement.
#[derive(Default)]
pub struct WakeScan {
    last: Option<u32>,
    last_scan: Option<Instant>,
}

impl WakeScan {
    pub fn resumed(&mut self) -> bool {
        self.observe(input_stamp(), Instant::now())
    }

    fn observe(&mut self, stamp: Option<u32>, now: Instant) -> bool {
        let previous = std::mem::replace(&mut self.last, stamp);
        let (Some(last), Some(current)) = (previous, stamp) else {
            return false;
        };
        let gap = current.wrapping_sub(last);
        if !(3_000..=i32::MAX as u32).contains(&gap)
            || self
                .last_scan
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(15))
        {
            return false;
        }
        self.last_scan = Some(now);
        true
    }
}

fn input_device(id: &str) -> Option<bool> {
    let mut matched = false;
    let list = Devices::present(Some(&GUID_DEVINTERFACE_HID))?;
    for (path, node) in list.interfaces(GUID_DEVINTERFACE_HID) {
        if node.container("") != id || !bluetooth_hid(&path) {
            continue;
        }
        let (_, caps) = Descriptor::load(&open(&path, 0)?)?;
        match (caps.UsagePage, caps.Usage) {
            (1, 2 | 6 | 7) => matched = true,
            (1, 4 | 5) => return None,
            _ => {}
        }
    }
    Some(matched)
}

struct IdlePeriod {
    since: Instant,
    tick: Instant,
    stamp: u32,
}

impl IdlePeriod {
    fn check(&mut self, now: Instant, stamp: u32, quiet: bool, interval: Duration) -> bool {
        // Compare the stamp only for equality. Its 32-bit value may wrap or
        // move backwards, and its epoch is unrelated to Rust's Instant.
        if stamp != self.stamp || !quiet || now.duration_since(self.tick) > Duration::from_secs(5) {
            self.since = now;
        }
        self.stamp = stamp;
        self.tick = now;
        now.duration_since(self.since) >= interval
    }
}

fn watch_peripheral(id: &str, kind: Kind, interval: Duration, cancel: &AtomicBool) -> Option<()> {
    let address = peer(id)?;
    if input_device(id)? != (kind == Kind::Input) {
        return None;
    }
    let stamp = || {
        if kind == Kind::Input {
            input_stamp()
        } else {
            Some(0)
        }
    };
    let quiet = || kind != Kind::Audio || audio::inactive(id);
    let now = Instant::now();
    let mut period = IdlePeriod {
        since: now,
        tick: now,
        stamp: stamp()?,
    };
    loop {
        thread::sleep(Duration::from_secs(2));
        if crate::screen::paused() && !cancel.load(Ordering::Acquire) {
            period.since = Instant::now();
            continue;
        }
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let inactive = quiet();
        if !period.check(Instant::now(), stamp()?, inactive, interval) {
            continue;
        }
        if peer(id)? != address || input_device(id)? != (kind == Kind::Input) {
            return None;
        }
        let inactive = quiet();
        if period.check(Instant::now(), stamp()?, inactive, interval) {
            disconnect(address, cancel);
            return Some(());
        }
    }
}

fn watch(id: &str, interval: Duration, cancel: &AtomicBool) -> Option<()> {
    let address = peer(id)?;
    let path = gamepad_path(id)?;
    let mut reader = Reader::new(&path)?;
    let mut last = Instant::now();
    let mut tick = last;
    while !cancel.load(Ordering::Acquire) {
        let active = reader.read(500)? == PadInput::Active;
        let now = Instant::now();
        // Do not count sleep, resume or a long scheduling pause as idle time.
        if active || crate::screen::paused() || now.duration_since(tick) > Duration::from_secs(2) {
            last = now;
        }
        tick = now;
        if !reader.observed() || now.duration_since(last) < interval {
            continue;
        }
        // Confirm identity and check for input received during the rescan.
        if peer(id)? != address || gamepad_path(id)? != path {
            return None;
        }
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        if !drained_idle(|| reader.read(0))?
            || !reader.observed()
            || tick.elapsed() > Duration::from_secs(2)
        {
            last = Instant::now();
            continue;
        }
        disconnect(address, cancel);
        return Some(());
    }
    None
}

fn disconnect(address: u64, cancel: &AtomicBool) {
    if cfg!(test) || crate::screen::paused() || cancel.load(Ordering::Acquire) {
        return;
    }
    // WDK IOCTL_BTH_DISCONNECT_DEVICE: close this link, preserve pairing.
    const IOCTL_BTH_DISCONNECT_DEVICE: u32 = (0x41 << 16) | (3 << 2);
    let params = BLUETOOTH_FIND_RADIO_PARAMS {
        dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
    };
    let mut radio = null_mut();
    // SAFETY: Windows supplies each radio handle, a BTH_ADDR is exactly a u64,
    // and every handle and enumeration context is closed once.
    unsafe {
        let search = BluetoothFindFirstRadio(&params, &mut radio);
        if search.is_null() {
            return;
        }
        loop {
            let mut returned = 0;
            let done = cancel.load(Ordering::Acquire)
                || crate::screen::paused()
                || DeviceIoControl(
                    radio,
                    IOCTL_BTH_DISCONNECT_DEVICE,
                    (&raw const address).cast(),
                    size_of::<u64>() as u32,
                    null_mut(),
                    0,
                    &mut returned,
                    null_mut(),
                ) != 0;
            CloseHandle(radio);
            if done || BluetoothFindNextRadio(search, &mut radio) == 0 {
                break;
            }
        }
        BluetoothFindRadioClose(search);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_idle_check_drains_queued_input_and_fails_closed_on_uncertainty() {
        use PadInput::*;
        let mut reports = [Neutral, Neutral, Active].into_iter();
        assert_eq!(drained_idle(|| reports.next()), Some(false));
        let mut reports = [Neutral, NoReport].into_iter();
        assert_eq!(drained_idle(|| reports.next()), Some(true));
        assert_eq!(drained_idle(|| Some(NoReport)), Some(true));
        assert_eq!(drained_idle(|| None), None);
        let mut reads = 0;
        assert_eq!(
            drained_idle(|| {
                reads += 1;
                Some(Neutral)
            }),
            Some(false)
        );
        assert_eq!(reads, 32);
    }

    #[test]
    fn guarded_level_stays_quiet_for_other_input_but_not_low_charge_or_own_input() {
        let mut m = crate::monitor::Monitor::default();
        let now = Instant::now();
        let mut budget = PollBudget::default();
        budget.observe(now, Some(9), &m, crate::monitor::Feed::Standard);
        m.devices.push(crate::Device {
            key: "resting-keyboard".into(),
            input_id: Some((42, 4)),
            percent: 80,
            connected: true,
            cached_at: Some(100),
            idle_guarded: true,
            poll_deferred: true,
            ..Default::default()
        });
        let mouse = ["other-mouse".to_owned()].into();
        assert_eq!(budget.quiet_channels(now, &m, &mouse), [(42, 4)].into());
        m.devices[0].percent = 4;
        assert!(budget.quiet_channels(now, &m, &mouse).is_empty());
        m.devices[0].percent = 80;
        m.devices[0].charging = true;
        assert!(budget.quiet_channels(now, &m, &mouse).is_empty());
        m.devices[0].charging = false;
        assert!(
            budget
                .quiet_channels(now, &m, &["resting-keyboard".to_owned()].into())
                .is_empty()
        );
    }

    #[test]
    fn extra_reads_follow_the_specific_endpoint_without_changing_connectivity() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let mut budget = PollBudget::default();
        let now = Instant::now();
        for n in [1, 2] {
            m.devices.push(crate::Device {
                key: format!("port{n}"),
                input_id: Some((1, n)),
                charging: n == 2,
                percent: 70,
                ..Default::default()
            });
        }
        budget.observe(now, Some(1), &m, Feed::Standard);
        assert!(
            budget
                .quiet_channels(now, &m, &["port1".to_owned()].into())
                .is_empty()
        );
        let t = now + Duration::from_secs(61);
        budget.observe(t, Some(2), &m, Feed::Standard);
        assert!(!budget.conserving);
        assert_eq!(
            budget.quiet_channels(t, &m, &Default::default()),
            [(1, 1)].into()
        );
        m.devices[0].charging = true;
        assert!(budget.quiet_channels(t, &m, &Default::default()).is_empty());
        m.devices[0].charging = false;
        assert!(
            budget
                .quiet_channels(t, &m, &["port1".to_owned()].into())
                .is_empty()
        );
        assert!(m.devices.iter().all(crate::Device::live));
    }
    #[test]
    fn disconnect_confirmation_does_not_bring_forward_unrelated_inventory() {
        use crate::monitor::{Feed::Standard, Monitor};
        let mut m = Monitor::default();
        let device = |key: &str| crate::Device {
            key: key.into(),
            percent: 73,
            ..Default::default()
        };
        m.receive(Standard, vec![device("sim:one"), device("sim:two")], 100);
        let mut budget = PollBudget::default();
        let now = Instant::now();
        let base = Duration::from_secs(5);
        budget.observe(now, Some(1), &m, Standard);
        budget.observe(now + Duration::from_secs(300), Some(1), &m, Standard);
        let original = budget.delay(Standard, base);
        assert!(original > base);
        m.receive(Standard, vec![device("sim:two")], 401);
        assert!(m.confirming(Standard, "sim:one"));
        budget.observe(now + Duration::from_secs(301), Some(1), &m, Standard);
        assert_eq!(budget.delay(Standard, base), original);
        assert_eq!(budget.plan(&m, Standard).interval("sim:one", base), base);
        assert_eq!(
            budget.plan(&m, Standard).interval("sim:two", base),
            original
        );
        let mut active = device("sim:two");
        active.charging = true;
        m.receive(Standard, vec![active], 402);
        budget.observe(now + Duration::from_secs(302), Some(1), &m, Standard);
        assert_eq!(budget.delay(Standard, base), base);
    }
    #[test]
    fn game_confirmation_keeps_the_shared_clock_and_honors_urgent_peers() {
        use crate::monitor::{Feed::Standard, Monitor};
        let mut m = Monitor::default();
        let row = |key: &str| crate::Device {
            key: key.into(),
            percent: 73,
            ..Default::default()
        };
        m.receive(Standard, vec![row("sim:first"), row("sim:peer")], 100);
        let mut budget = PollBudget::default();
        let now = Instant::now();
        let base = Duration::from_secs(60);
        assert_eq!(budget.plan(&m, Standard).interval("sim:peer", base), base);
        m.receive(Standard, vec![row("sim:peer")], 165);
        assert!(m.confirming(Standard, "sim:first"));
        for (mode, sec) in [
            (GamePerformance::Quiet, 120),
            (GamePerformance::Balanced, 90),
            (GamePerformance::Normal, 60),
        ] {
            m.settings.game_performance = mode;
            budget.update_game(now, &m, Standard, true);
            let plan = budget.plan(&m, Standard);
            assert_eq!(budget.delay(Standard, base).as_secs(), sec);
            assert!(plan.exempt("sim:first"));
            assert_eq!(plan.interval("sim:first", base), base);
            assert_eq!(plan.interval("sim:peer", base).as_secs(), sec);
        }
        m.settings.game_performance = GamePerformance::Quiet;
        for (charging, percent) in [(true, 73), (false, 8)] {
            let peer = m.devices.iter_mut().find(|d| d.key == "sim:peer").unwrap();
            peer.charging = charging;
            peer.percent = percent;
            budget.update_game(now, &m, Standard, true);
            assert_eq!(budget.delay(Standard, base), base);
        }
    }

    #[test]
    fn a_nonstandard_confirmation_still_requires_the_regular_worker_clock() {
        use crate::monitor::{Feed::Custom, Monitor};
        let mut m = Monitor::default();
        let device = |key: &str| crate::Device {
            key: format!("custom:{key}"),
            percent: 75,
            ..Default::default()
        };
        m.receive(Custom, vec![device("first"), device("peer")], 100);
        let mut offline = device("first");
        offline.connected = false;
        m.receive(Custom, vec![offline, device("peer")], 105);
        assert!(m.needs_confirmation(Custom));
        let mut budget = PollBudget::default();
        let base = Duration::from_secs(3);
        budget.update_game(Instant::now(), &m, Custom, true);
        assert_eq!(budget.delay(Custom, base), base);
        let plan = budget.plan(&m, Custom);
        assert!(plan.exempt("custom:first"));
        assert_eq!(plan.interval("custom:peer", base).as_secs(), 15);
    }

    #[test]
    fn recent_input_overrides_stale_global_idle_only_for_its_receiver() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        for (name, id) in [("mouse", 1), ("sibling", 1), ("other", 2)] {
            m.devices.push(crate::Device {
                key: name.into(),
                input_id: Some((7, id)),
                percent: 70,
                ..Default::default()
            });
        }
        let mut budget = PollBudget::default();
        let boot = Instant::now();
        let idle = boot + Duration::from_secs(300);
        budget.observe(boot, Some(7), &m, Feed::Standard);
        budget.observe(idle, Some(7), &m, Feed::Standard);
        assert!(budget.conserving);
        let recent = ["mouse".to_owned()].into();
        for (sec, activity) in [(0, &recent), (59, &Default::default())] {
            assert_eq!(
                budget.quiet_channels(idle + Duration::from_secs(sec), &m, activity),
                [(7, 2)].into()
            );
        }
        assert_eq!(
            budget.quiet_channels(idle + Duration::from_secs(60), &m, &Default::default()),
            [(7, 1), (7, 2)].into()
        );
        m.devices[0].input_id = None;
        budget.quiet_channels(idle + Duration::from_secs(61), &m, &Default::default());
        assert!(budget.used.is_empty());
    }

    #[test]
    fn unconfirmed_zero_and_pending_link_keep_normal_cadence_only_on_their_route() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let mut budget = PollBudget::default();
        let now = Instant::now();
        let feed = Feed::Custom;
        let row = |name: &str, percent| crate::Device {
            key: format!("custom:{name}"),
            percent,
            input_id: Some((20, 30)),
            ..Default::default()
        };
        let base = Duration::from_secs(5);
        m.receive(feed, vec![row("pending", 0), row("quiet", 82)], 100);
        assert_eq!(m.minimum(), Some(82));
        for t in [now, now + Duration::from_secs(310)] {
            budget.observe(t, Some(7), &m, feed);
            let plan = budget.plan(&m, feed);
            assert!(plan.exempt("custom:pending"));
            assert_eq!(plan.interval("custom:pending", base), base);
            assert!(!plan.exempt("custom:quiet"));
            if t != now {
                assert!(plan.interval("custom:quiet", base) > base);
            }
        }
        m.receive(feed, vec![row("pending", 74), row("quiet", 82)], 105);
        assert!(!m.pending_gauge("custom:pending"));
        assert!(!budget.plan(&m, feed).exempt("custom:pending"));
        let mut pending = row("link", -1);
        pending.pending_until = Some(160);
        m.devices.push(pending);
        assert!(budget.plan(&m, feed).exempt("custom:link"));
        m.expire_sleep_holds(160);
        assert!(!budget.plan(&m, feed).exempt("custom:link"));
    }

    #[test]
    fn game_changes_only_eligible_receiver_deadlines_and_reverts_exactly() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let mut budget = PollBudget::default();
        let at = Instant::now();
        let feed = Feed::Custom;
        let row = |key: &str, percent: i32| crate::Device {
            key: format!("custom:{key}"),
            percent,
            connected: true,
            ..Default::default()
        };
        m.devices = vec![row("mouse", 82), row("keyboard", 14)];
        let base = Duration::from_secs(5);
        let prior = m.settings.clone();
        for (mode, expected) in [
            (GamePerformance::Balanced, 15),
            (GamePerformance::Quiet, 30),
            (GamePerformance::Normal, 5),
        ] {
            m.settings.game_performance = mode;
            budget.update_game(at, &m, feed, true);
            let plan = budget.plan(&m, feed);
            assert_eq!(plan.interval("custom:mouse", base).as_secs(), expected);
            assert_eq!(plan.interval("custom:keyboard", base), base);
            assert_eq!(
                plan.interval("custom:mouse", Duration::from_secs(60))
                    .as_secs(),
                60
            );
            assert_eq!(plan.interval("custom:new", base), base);
            assert_eq!(
                plan.for_policy(
                    "custom:mouse",
                    base,
                    crate::energy::PowerPolicy {
                        mode: crate::energy::Mode::Fixed,
                        ..Default::default()
                    }
                ),
                base
            );
            assert_eq!(budget.delay(feed, base), base);
        }
        m.settings = prior;
        m.devices[1].percent = 77;
        budget.update_game(at, &m, feed, true);
        assert_eq!(budget.delay(feed, base).as_secs(), 15);
        m.devices[0].charging = true;
        budget.update_game(at, &m, feed, true);
        assert_eq!(budget.plan(&m, feed).interval("custom:mouse", base), base);
        m.devices[0].charging = false;
        budget.update_game(at, &m, feed, false);
        assert_eq!(budget.delay(feed, base), base);
        assert_eq!(budget.plan(&m, feed).interval("custom:mouse", base), base);
        m.settings.adaptive_poll = false;
        budget.update_game(at, &m, feed, true);
        assert_eq!(budget.plan(&m, feed).interval("custom:mouse", base), base);
    }
    #[test]
    fn game_inventory_never_delays_a_charge_or_low_warning() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let mut b = PollBudget::default();
        let row = |key: &str| crate::Device {
            key: key.into(),
            connected: true,
            percent: 73,
            ..Default::default()
        };
        m.devices = vec![row("game-healthy"), row("game-headset")];
        let normal = Duration::from_secs(60);
        let mut delay = |m: &Monitor, mode: GamePerformance| {
            b.observe(Instant::now(), Some(1), m, Feed::Standard);
            b.game = mode;
            b.game_floor = 0;
            b.apply_game(m, Feed::Standard);
            b.delay(Feed::Standard, normal).as_secs()
        };
        assert_eq!(delay(&m, GamePerformance::Balanced), 90);
        assert_eq!(delay(&m, GamePerformance::Quiet), 120);
        m.devices[1].percent = 8;
        assert_eq!(delay(&m, GamePerformance::Quiet), 60);
        m.devices[1].percent = 75;
        m.devices[1].level = "Low".into();
        assert_eq!(delay(&m, GamePerformance::Quiet), 60);
        m.devices[1].level.clear();
        m.devices[1].charging = true;
        assert_eq!(delay(&m, GamePerformance::Balanced), 60);
        m.devices[1].charging = false;
        assert_eq!(delay(&m, GamePerformance::Normal), 60);
    }

    #[test]
    fn stable_charging_plan_respects_user_interval_and_per_device_mode() {
        use crate::monitor::{Feed, Monitor};
        let key = "custom:stable-charge-user-mode";
        let mut m = Monitor::default();
        m.settings.adaptive_poll = true;
        m.settings.interval = 60;
        let d = crate::Device {
            key: key.into(),
            charging: true,
            percent: 100,
            ..Default::default()
        };
        let now = chrono::Utc::now().timestamp();
        for offset in [60, 30, 0] {
            crate::energy::sample(&d, now - offset);
        }
        m.devices.push(d);
        let budget = PollBudget::default();
        let planned = |m: &Monitor| {
            budget
                .plan(m, Feed::Custom)
                .charge_gap(key, Duration::from_secs(5))
        };
        assert_eq!(
            PollBudget::steady_charge(&m, &m.devices[0], Default::default()),
            Some(Duration::from_secs(60))
        );
        assert!(budget.plan(&m, Feed::Custom).exempt(key));
        assert_eq!(planned(&m), Some(Duration::from_secs(15)));
        m.settings.interval = 10;
        assert_eq!(planned(&m), Some(Duration::from_secs(10)));
        m.settings.adaptive_poll = false;
        assert_eq!(planned(&m), None);
        m.settings.adaptive_poll = true;
        m.settings.devices.entry(key.into()).or_default().query_mode =
            crate::energy::Interaction::Passive;
        assert_eq!(planned(&m), None);
        m.settings.devices.remove(key);
        m.devices[0].charging = false;
        crate::energy::sample(&m.devices[0], now);
        assert_eq!(planned(&m), None);
    }

    #[test]
    fn mixed_devices_keep_independent_deadlines_and_exempt_fresh_charge_bits() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        for (name, percent, charging) in [
            ("normal", 80, false),
            ("charging", 70, true),
            ("low", 5, false),
            ("status", 80, true),
        ] {
            m.devices.push(crate::Device {
                key: format!("custom:{name}"),
                percent,
                charging,
                cached_at: (name == "status").then_some(90),
                ..Default::default()
            });
        }
        let mut budget = PollBudget::default();
        let t = Instant::now();
        budget.observe(t, Some(1), &m, Feed::Custom);
        budget.observe(t + Duration::from_secs(301), Some(1), &m, Feed::Custom);
        let plan = budget.plan(&m, Feed::Custom);
        let gap = |key| plan.interval(key, Duration::from_secs(5)).as_secs();
        assert_eq!(gap("custom:normal"), 30);
        for key in ["custom:charging", "custom:low", "custom:status"] {
            assert_eq!(gap(key), 5);
        }
        m.settings.adaptive_poll = false;
        assert_eq!(
            budget
                .plan(&m, Feed::Custom)
                .interval("custom:normal", Duration::from_secs(5))
                .as_secs(),
            5
        );
    }
    #[test]
    fn idle_budget_coalesces_queries_without_guessing_at_device_state() {
        use crate::monitor::{Feed::*, Monitor};
        let mut m = Monitor::default();
        assert!(m.settings.adaptive_poll);
        let t = Instant::now();
        let mut budget = PollBudget::default();
        budget.observe(t, Some(1), &m, Standard);
        budget.observe(t + Duration::from_secs(299), Some(1), &m, Standard);
        assert!(!budget.conserving);
        let later = t + Duration::from_secs(300);
        budget.observe(later, Some(1), &m, Standard);
        assert!(budget.conserving);
        for (feed, base, expected) in [
            (Standard, 60, 30),
            (Scheduled, 3, 120),
            (Custom, 5, 120),
            (Standard, 300, 12),
        ] {
            assert_eq!(
                3600 / budget.delay(feed, Duration::from_secs(base)).as_secs(),
                expected
            );
        }
        m.devices.push(crate::Device {
            key: "example".into(),
            percent: 85,
            charging: true,
            ..Default::default()
        });
        budget.observe(later, Some(1), &m, Standard);
        assert!(!budget.conserving);
        m.devices[0].charging = false;
        m.devices[0].percent = 5;
        budget.observe(later, Some(1), &m, Standard);
        assert!(!budget.conserving);
        m.devices[0].percent = 66;
        budget.observe(later, Some(1), &m, Standard);
        assert!(budget.conserving);
        budget.observe(later, Some(2), &m, Standard);
        assert!(!budget.conserving);
        m.settings.adaptive_poll = false;
        budget.observe(later + Duration::from_secs(301), Some(2), &m, Standard);
        assert!(!budget.conserving);
    }

    #[test]
    fn wake_scan_only_triggers_on_resume_and_coalesces_activity() {
        let mut watch = WakeScan::default();
        let t = Instant::now();
        assert!(!watch.observe(Some(1), t));
        assert!(!watch.observe(Some(1), t));
        assert!(!watch.observe(Some(999), t));
        assert!(watch.observe(Some(4_800), t));
        assert!(!watch.observe(Some(4_801), t));
        assert!(!watch.observe(Some(9_000), t + Duration::from_secs(5)));
        assert!(watch.observe(Some(22_000), t + Duration::from_secs(17)));
        assert!(!watch.observe(None, t + Duration::from_secs(40)));
        assert!(!watch.observe(Some(u32::MAX - 500), t + Duration::from_secs(41)));
        assert!(watch.observe(Some(4_000), t + Duration::from_secs(46)));
    }

    #[test]
    fn accepts_only_bluetooth_controller_containers_and_bluetooth_hid() {
        let key = "bt:{aabbccdd-1122-3344-5566-778899aabbcc}";
        assert_eq!(
            container(key).unwrap(),
            "{AABBCCDD-1122-3344-5566-778899AABBCC}"
        );
        assert!(container("bt:abcdef1234").is_none());
        assert!(container("bt:{00000000-0000-0000-0000-000000000000}").is_none());
        assert!(container("bt:{00000000-0000-0000-ffff-ffffffffffff}").is_none());
        assert!(container("bt:{FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF}").is_none());
        assert!(container("xinput:0:0").is_none());
        assert!(bluetooth_hid(r"HID#{00001812-0000-1000-8000-00805F9B34FB}"));
        assert!(!bluetooth_hid("HID#VID_0000&PID_0000"));
        assert_eq!(
            bluetooth_address(r"BTHENUM\DEV_AABBCCDDEEFF\0"),
            Some(0xaabbccddeeff)
        );
        assert_eq!(bluetooth_address(r"BTHLE\DEV_000000000000"), None);
        assert_eq!(bluetooth_address(r"USB\DEV_AABBCCDDEEFF"), None);
    }

    #[test]
    fn rejects_invalid_intervals_and_non_bluetooth_targets_without_starting_a_worker() {
        let mut watcher = Watcher::default();
        for m in [0, 1, 9, 11, 61] {
            watcher.configure(
                m,
                [&crate::Device {
                    key: "bt:{AABBCCDD-1122-3344-5566-778899AABBCC}".into(),
                    kind: "mouse".into(),
                    via: "Bluetooth".into(),
                    ..Default::default()
                }],
            );
            assert!(watcher.jobs.is_empty());
        }
        watcher.configure(
            10,
            [&crate::Device {
                key: "xinput:1".into(),
                ..Default::default()
            }],
        );
        assert!(watcher.jobs.is_empty());
    }

    #[test]
    fn bluetooth_kinds_exclude_receivers_unknowns_and_advertisements() {
        let mut d = crate::Device {
            key: "bt:{AABBCCDD-1122-3344-5566-778899AABBCC}".into(),
            via: "Bluetooth".into(),
            ..Default::default()
        };
        for kind in [
            "keyboard",
            "mouse",
            "gamepad",
            "headset",
            "speaker",
            "microphone",
        ] {
            d.kind = kind.into();
            assert!(supported(&d))
        }
        d.kind = "phone".into();
        assert!(!supported(&d));
        d.kind = "keyboard".into();
        for via in [crate::hid::WIRELESS, "USB", "BLE advertisement"] {
            d.via = via.into();
            assert!(!supported(&d))
        }
    }

    #[test]
    fn inactivity_resets_on_user_input_audio_activity_and_resume() {
        let now = Instant::now();
        let mut timer = IdlePeriod {
            since: now,
            tick: now,
            stamp: u32::MAX,
        };
        let mut sample = |s, stamp, quiet| {
            timer.check(
                now + Duration::from_secs(s),
                stamp,
                quiet,
                Duration::from_secs(6),
            )
        };
        assert!(!sample(4, u32::MAX, true));
        assert!(!sample(6, 1, true));
        assert!(!sample(10, 1, true));
        assert!(!sample(12, 1, false));
        assert!(!sample(20, 1, true));
        assert!(!sample(24, 1, true));
        assert!(sample(26, 1, true));
        assert!(!sample(26, 2, true));
    }

    #[test]
    fn noise_does_not_move_the_baseline_but_buttons_and_real_input_do() {
        let axis = Axis {
            page: 1,
            usage: 0x30,
            min: -128,
            max: 127,
            bits: 8,
            link: 0,
            absolute: true,
            rest: None,
        };
        assert_eq!(axis.decode(255), -1);
        assert_eq!(axis.decode(128), -128);
        let mut controls = Controls {
            axes: vec![axis],
            ..Default::default()
        };
        assert!(controls.observe(&[0], false));
        assert!(!controls.observe(&[12], false));
        assert!(!controls.observe(&[20], false));
        assert!(controls.observe(&[21], false));
        assert!(controls.observe(&[21], true));
        assert!(controls.observe(&[21], false));
        assert!(controls.observe(&[21], false));
        assert!(controls.held);
        assert!(controls.observe(&[0], false));
        assert!(!controls.held);
        assert!(!controls.observe(&[0], false));
        assert!(controls.observe(&[0], true));
        assert!(controls.observe(&[0], false));
        assert!(!controls.observe(&[0], false));
    }

    #[test]
    fn held_sticks_triggers_and_hats_block_idle_even_at_a_constant_value() {
        let stick = Axis {
            page: 1,
            usage: 0x30,
            min: 0,
            max: 255,
            bits: 8,
            link: 0,
            absolute: true,
            rest: None,
        };
        let secondary = Axis {
            usage: 0x32,
            ..stick
        };
        let mut controls = Controls {
            axes: vec![
                stick,
                secondary,
                Axis {
                    usage: 0x35,
                    ..stick
                },
                Axis {
                    page: 2,
                    usage: 0xc5,
                    ..stick
                },
                Axis {
                    usage: 0x39,
                    max: 7,
                    ..stick
                },
                Axis {
                    usage: 0x38,
                    absolute: false,
                    ..stick
                },
            ],
            ..Controls::default()
        };
        let rest = [128, 0, 127, 0, 8, 0];
        assert!(controls.observe(&rest, false));
        assert!(!controls.observe(&rest, false));
        for (i, v) in [(0, 0), (0, 255), (1, 127), (2, 0), (3, 145), (4, 0), (5, 1)] {
            let mut held = rest;
            held[i] = v;
            for _ in 0..128 {
                assert!(controls.observe(&held, false));
                assert!(controls.held);
            }
            assert!(controls.observe(&rest, false));
            assert!(!controls.observe(&rest, false));
        }
        let mut held_at_startup = secondary;
        assert!(held_at_startup.engaged(255));
        assert!(held_at_startup.engaged(202));
        assert!(!held_at_startup.engaged(0));
        assert!(held_at_startup.engaged(128));
    }
}
