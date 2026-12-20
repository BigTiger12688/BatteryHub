//! Native Windows shell. All HWNDs, drawing and notification icons belong to
//! the message thread. Device queries run in a separate worker.
mod controls;
mod draw;
mod menu;
mod placement;
mod tray;
mod ui;
use batteryhub::{
    Device,
    alerts::Alert,
    monitor::{Monitor, Settings, data_dir},
};
use chrono::{Local, Utc};
use std::{
    cell::RefCell,
    io,
    path::Path,
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use winreg::{RegKey, enums::*};

const TRAY: u32 = WM_APP + 1;
const ACTIVATE: u32 = WM_APP + 2;
const EXIT: u32 = WM_APP + 3;
const POLLED: u32 = WM_APP + 4;
const REFRESH: u32 = WM_APP + 5;
const WIDTH: i32 = 840;
const HEIGHT: i32 = 560;
const STRIP_CLASS: &str = "BatteryHub.Rust.Strip";
fn class(demo: bool) -> &'static str {
    if demo {
        "BatteryHub.Rust.Demo"
    } else {
        "BatteryHub.Rust.Monitor"
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn point(lp: LPARAM) -> (i32, i32) {
    (lp as i16 as i32, (lp >> 16) as i16 as i32)
}
fn dpi(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 }
}
fn px(v: i32, scale: f32) -> i32 {
    (v as f32 * scale).round() as i32
}
fn rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r) };
    r
}
fn setting(name: &str) -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>(name))
        .unwrap_or(1)
        == 0
}
fn message(hwnd: HWND, text: &str, flags: u32) -> i32 {
    unsafe {
        MessageBoxW(
            hwnd,
            wide(text).as_ptr(),
            wide("BatteryHub").as_ptr(),
            flags,
        )
    }
}
fn show(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
}
pub fn request_support(path: &Path) -> io::Result<()> {
    let settings = Settings::load_current();
    let language = settings
        .language
        .unwrap_or_else(batteryhub::localize::system);
    let text = batteryhub::localize::translate(
        &language,
        "设备支持申请\n\n是   打开本地诊断报告和 GitHub 申请草稿\n否   仅在记事本中检查报告\n取消   关闭\n\n报告不会自动上传。请先检查内容，再自行决定是否提交。",
        "Request device support\n\nYes   Review diagnostics and open a GitHub draft\nNo   Review the local report only\nCancel   Close\n\nNothing is uploaded automatically. Review the report before sharing.",
    );
    let choice = message(
        null_mut(),
        text,
        MB_YESNOCANCEL | MB_DEFBUTTON2 | MB_ICONINFORMATION,
    );
    if choice == IDYES || choice == IDNO {
        open_report(path)?;
    }
    if choice == IDYES {
        let url = wide(
            "https://github.com/BigTiger12688/BatteryHub/issues/new?title=Device%20support&body=Model%3A%20%0AConnection%3A%20%0AVID%2FPID%3A%20%0ABatteryHub%20version%3A%20",
        );
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                null_mut(),
                wide("open").as_ptr(),
                url.as_ptr(),
                null(),
                null(),
                SW_SHOW,
            );
        }
    }
    Ok(())
}
pub fn open_report(path: &Path) -> io::Result<()> {
    let notepad = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| io::Error::other("SystemRoot not set"))?
        .join("System32/notepad.exe");
    std::process::Command::new(notepad)
        .arg(path)
        .spawn()
        .map(|_| ())
}
pub fn quit(demo: bool) -> io::Result<()> {
    unsafe {
        let hwnd = FindWindowW(wide(class(demo)).as_ptr(), null());
        if !hwnd.is_null() && PostMessageW(hwnd, EXIT, 0, 0) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Refresh,
    Settings,
    Select(usize),
    Days(i64),
    Hide,
    Options,
    Details,
    Sessions,
    Health,
    Mic,
    Compare,
    Mixer,
    Rename,
    Save,
    Cancel,
    Media(&'static str),
    Volume(usize, i32),
    Mute(usize),
    Scroll(i32),
    AudioScroll(i32),
    Catalog,
    CatalogScroll(i32),
    Report,
}
struct Hit {
    area: RECT,
    action: Action,
}
struct App {
    window: HWND,
    strip: HWND,
    media_window: HWND,
    tip: HWND,
    tip_index: Option<usize>,
    mirror_hits: std::collections::BTreeMap<usize, Vec<Hit>>,
    media_hits: Vec<Hit>,
    key_capture: Option<usize>,
    search: String,
    search_offset: usize,
    mirrors: Vec<(HWND, HWND)>,
    placement: placement::Placement,
    edit: HWND,
    caption_edit: bool,
    update_check: Option<Instant>,
    updating: std::sync::Arc<std::sync::atomic::AtomicBool>,
    monitor: Monitor,
    poll: Option<mpsc::Receiver<Vec<Device>>>,
    next: Instant,
    selected: String,
    page: Action,
    days: i64,
    offset: usize,
    hits: Vec<Hit>,
    strip_hits: Vec<Hit>,
    focus: Option<usize>,
    hover: Option<usize>,
    dragging: Option<(POINT, RECT)>,
    moved: bool,
    icons: Vec<String>,
    taskbar_created: u32,
    dark: bool,
    locale: String,
    audio: AudioState,
    idle: batteryhub::idle::Watcher,
}
#[derive(Default)]
struct AudioState {
    offset: usize,
    slider: Option<(usize, RECT)>,
    title: Option<crate::audio::Track>,
    mic: Option<bool>,
    sessions: Vec<crate::audio::Session>,
    updated: Option<Instant>,
    pending: Option<mpsc::Receiver<AudioSnapshot>>,
}
struct AudioSnapshot {
    title: Option<crate::audio::Track>,
    sessions: Vec<crate::audio::Session>,
    mic: Option<bool>,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}

impl App {
    fn settings(&self) -> &Settings {
        &self.monitor.settings
    }
    fn t<'a>(&self, cn: &'a str, en: &'a str) -> &'a str {
        batteryhub::localize::translate(&self.locale, cn, en)
    }
    fn current(&self) -> Option<&Device> {
        self.monitor
            .devices
            .iter()
            .find(|d| d.key == self.selected)
            .or_else(|| self.monitor.devices.first())
    }
    fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.window, null(), 0);
            InvalidateRect(self.strip, null(), 0);
            InvalidateRect(self.media_window, null(), 0);
            for &(_, hwnd) in &self.mirrors {
                InvalidateRect(hwnd, null(), 0);
            }
        }
    }
    fn theme(&mut self) {
        self.dark = self
            .settings()
            .dark
            .unwrap_or_else(|| setting("AppsUseLightTheme"));
        self.locale = self
            .settings()
            .language
            .clone()
            .unwrap_or_else(batteryhub::localize::system);
        let dark = self.dark as i32;
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                self.window,
                20,
                (&dark as *const i32).cast(),
                4,
            );
        }
    }
    fn sync(&mut self) {
        self.theme();
        if !self.monitor.demo {
            self.settings().configure_drivers();
        }
        if !self.monitor.demo {
            let targets = self
                .monitor
                .devices
                .iter()
                .filter(|d| {
                    d.connected
                        && d.kind == "gamepad"
                        && d.key.starts_with("bt:{")
                        && !self.settings().pref(&d.key).keep_connected
                })
                .map(|d| d.key.clone())
                .collect();
            self.idle.configure(self.settings().idle_minutes, targets);
        }
        self.tray();
        self.position();
        self.invalidate();
    }
    fn changed(&mut self) {
        self.monitor.persist(true);
        self.sync()
    }
    fn refresh(&mut self) {
        if self.poll.is_some() {
            return;
        }
        self.next = Instant::now() + Duration::from_secs(self.settings().interval);
        if self.monitor.demo {
            self.invalidate();
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.poll = Some(rx);
        let window = self.window as usize;
        thread::spawn(move || {
            let result = batteryhub::scan();
            let _ = tx.send(result);
            unsafe {
                PostMessageW(window as HWND, POLLED, 0, 0);
            }
        });
        self.invalidate();
    }
    fn received(&mut self) {
        let Some(rx) = &self.poll else { return };
        let devices = match rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.poll = None;
                self.monitor.error = Some("Device scan failed".into());
                self.invalidate();
                return;
            }
        };
        self.poll = None;
        self.hide_tip();
        self.next = Instant::now() + Duration::from_secs(self.settings().interval);
        let alerts = self.monitor.accept(devices, Utc::now().timestamp());
        if self.edit.is_null() && !self.monitor.devices.iter().any(|d| d.key == self.selected) {
            self.selected = self
                .monitor
                .devices
                .iter()
                .find(|d| d.live())
                .or_else(|| self.current())
                .map(|d| d.key.clone())
                .unwrap_or_default();
            self.offset = 0;
        }
        self.sync();
        for (d, alert) in alerts {
            let title = match alert {
                Alert::Today => self.t("预计续航不足 8 小时", "Charge today"),
                Alert::Low => self.t("电量偏低", "Low battery"),
                Alert::Critical | Alert::Emergency => self.t("电量即将耗尽", "Battery critical"),
                Alert::Full => self.t("电池已充满", "Fully charged"),
                Alert::ChargeLimit => self.t("已达到充电提醒值", "Charge target reached"),
            };
            self.notify(
                title,
                &format!("{}  ·  {}", self.settings().name(&d), d.display_level()),
            );
        }
    }
    fn check_audio(&mut self) {
        let mixer = self.page == Action::Mixer && unsafe { IsWindowVisible(self.window) != 0 };
        let media = self.settings().media;
        let mic = self.settings().mic_widget || self.settings().mic_icon;
        let mixer =
            mixer || self.settings().mixer_icon || self.settings().remember_volumes || media;
        if self.audio.slider.is_some() {
            return;
        }
        if let Some(rx) = &self.audio.pending {
            match rx.try_recv() {
                Ok(AudioSnapshot {
                    title,
                    mut sessions,
                    mic,
                }) => {
                    self.audio.pending = None;
                    let reposition = title != self.audio.title;
                    self.audio.title = title;
                    self.audio.mic = mic;
                    if self.settings().remember_volumes {
                        let mut changed = false;
                        for row in &mut sessions {
                            if !row.key.starts_with("app:") {
                                continue;
                            }
                            if !self.audio.sessions.iter().any(|a| a.key == row.key)
                                && let Some(v) =
                                    self.settings().volume_levels.get(&row.key).copied()
                                && (0..=100).contains(&v)
                                && v != row.volume
                            {
                                let key = row.key.clone();
                                thread::spawn(move || crate::audio::set_volume(&key, v));
                                row.volume = v;
                            }
                            if self
                                .monitor
                                .settings
                                .volume_levels
                                .insert(row.key.clone(), row.volume)
                                != Some(row.volume)
                            {
                                changed = true
                            }
                        }
                        if changed {
                            self.monitor.persist(true);
                        }
                    }
                    self.audio.sessions = sessions;
                    if self.settings().mic_icon || self.settings().mixer_icon {
                        self.tray()
                    }
                    if reposition {
                        self.position()
                    }
                    self.invalidate();
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => self.audio.pending = None,
            }
        }
        if (!media && !mixer && !mic) || self.monitor.demo {
            return;
        }
        if self
            .audio
            .updated
            .is_some_and(|t| t.elapsed() < Duration::from_secs(if mixer { 1 } else { 3 }))
        {
            return;
        }
        self.audio.updated = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        self.audio.pending = Some(rx);
        let previous = self.audio.title.clone();
        thread::spawn(move || {
            let title = if media {
                crate::audio::playing(previous.as_ref())
            } else {
                None
            };
            let sessions = if mixer {
                crate::audio::sessions()
            } else {
                vec![]
            };
            let _ = tx.send(AudioSnapshot {
                title,
                sessions,
                mic: if mic { crate::audio::mic_muted() } else { None },
            });
        });
    }
    fn track_volume(&mut self, change: i32) {
        let Some(track) = self.audio.title.as_ref() else {
            return;
        };
        let source = track.source.to_lowercase();
        let matches = self
            .audio
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let Some(key) = s.key.strip_prefix("app:") else {
                    return false;
                };
                let name = Path::new(key)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy();
                name.len() >= 3 && source.contains(name.as_ref())
            })
            .collect::<Vec<_>>();
        if let [(i, s)] = matches.as_slice() {
            self.action(if change == 0 {
                Action::Mute(*i)
            } else {
                Action::Volume(*i, (s.volume + change).clamp(0, 100))
            });
        } else {
            self.hotkey(3)
        }
    }
    fn action(&mut self, a: Action) {
        if !self.edit.is_null() && !matches!(a, Action::Save | Action::Cancel) {
            self.rename_end(false)
        }
        match a {
            Action::Refresh => self.refresh(),
            Action::Settings => self.menu(None),

            Action::Options => {
                if let Some(i) = self
                    .monitor
                    .devices
                    .iter()
                    .position(|d| d.key == self.selected)
                    .or_else(|| (!self.monitor.devices.is_empty()).then_some(0))
                {
                    self.menu(Some(i))
                }
            }
            Action::Select(i) => {
                if let Some(d) = self.monitor.devices.get(i) {
                    self.selected = d.key.clone();
                    self.page = Action::Details
                }
                if i < self.offset {
                    self.offset = i
                }
                if i >= self.offset + 5 {
                    self.offset = i - 4
                }
                show(self.window);
            }
            Action::Days(days) => self.days = days,
            Action::Hide => unsafe {
                ShowWindow(self.window, SW_HIDE);
            },

            Action::Details
            | Action::Health
            | Action::Sessions
            | Action::Compare
            | Action::Mixer => {
                self.page = a;
                self.audio.updated = None;
                self.check_audio()
            }
            Action::Rename => self.rename_start(false),
            Action::Mic => self.hotkey(1),
            Action::Save => self.rename_end(true),
            Action::Cancel => self.rename_end(false),
            Action::Media("mute") => self.track_volume(0),
            Action::Media(cmd) => {
                if !self.monitor.demo {
                    thread::spawn(move || crate::audio::control(cmd));
                    self.audio.updated = None
                }
            }
            Action::Volume(i, _) | Action::Mute(i) => {
                if let Some(s) = self.audio.sessions.get_mut(i)
                    && !self.monitor.demo
                {
                    let key = s.key.clone();
                    if let Action::Volume(_, value) = a {
                        s.volume = value;
                        thread::spawn(move || crate::audio::set_volume(&key, value));
                    } else {
                        s.muted = !s.muted;
                        thread::spawn(move || crate::audio::toggle_mute(&key));
                    }
                    self.audio.updated = None;
                }
            }
            Action::Catalog => {
                self.page = Action::Catalog;
                self.search.clear();
                self.search_offset = 0;
                show(self.window);
            }
            Action::CatalogScroll(delta) => {
                self.search_offset = self
                    .search_offset
                    .saturating_add_signed(delta as isize)
                    .min(self.shortcuts().len().saturating_sub(8));
            }
            Action::AudioScroll(delta) => {
                self.audio.offset = self
                    .audio
                    .offset
                    .saturating_add_signed(delta as isize)
                    .min(self.audio.sessions.len().saturating_sub(7));
            }
            Action::Scroll(delta) => {
                self.offset = self
                    .offset
                    .saturating_add_signed(delta as isize)
                    .min(self.monitor.devices.len().saturating_sub(5));
            }
            Action::Report => {
                if !self.monitor.demo {
                    thread::spawn(|| {
                        let file = std::env::temp_dir().join("BatteryHub-Rust-dump.txt");
                        if std::fs::write(&file, batteryhub::diagnostics()).is_ok() {
                            let _ = open_report(&file);
                        }
                    });
                }
            }
        }
        self.invalidate()
    }
    fn clear(&mut self, all: bool) {
        let prompt = if all {
            self.t("清空所有设备的电量历史？", "Clear history for all devices?")
        } else {
            self.t("清空这台设备的电量历史？", "Clear history for this device?")
        };
        if message(
            self.window,
            prompt,
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
        {
            let key = self.current().map(|d| d.key.clone());
            if all || key.is_some() {
                self.monitor.clear(if all { None } else { key.as_deref() })
            }
        }
    }
    pub(super) fn rename_start(&mut self, caption: bool) {
        self.caption_edit = caption;
        unsafe {
            let Some(d) = self.current() else { return };
            let name = if caption {
                wide(&self.settings().pref(&d.key).caption)
            } else {
                wide(self.settings().name(d))
            };
            self.selected = d.key.clone();
            let sc = dpi(self.window);
            self.edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                wide("EDIT").as_ptr(),
                name.as_ptr(),
                WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                px(314, sc),
                px(97, sc),
                px(316, sc),
                px(34, sc),
                self.window,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(
                self.edit,
                WM_SETFONT,
                GetStockObject(DEFAULT_GUI_FONT) as usize,
                1,
            );
            SendMessageW(self.edit, 0x00C5, if caption { 5 } else { 64 }, 0);
            SendMessageW(self.edit, 0x00B1, 0, -1);
            SetFocus(self.edit);
        }
    }
    fn rename_end(&mut self, save: bool) {
        unsafe {
            if self.edit.is_null() {
                return;
            }
            let mut s = [0u16; 65];
            let len = GetWindowTextW(self.edit, s.as_mut_ptr(), 65);
            DestroyWindow(self.edit);
            self.edit = null_mut();
            SetFocus(self.window);
            if save {
                let pref = self.monitor.settings.edit(&self.selected);
                *if self.caption_edit {
                    &mut pref.caption
                } else {
                    &mut pref.alias
                } = String::from_utf16_lossy(&s[..len as usize])
                    .trim()
                    .to_string();
                self.changed()
            }
        }
    }
}

fn hit(hits: &[Hit], x: i32, y: i32) -> Option<usize> {
    hits.iter().position(|h| {
        let r = h.area;
        x >= r.left && x < r.right && y >= r.top && y < r.bottom
    })
}
impl App {
    fn key(&mut self, k: u16) {
        if self.key_capture.is_some() {
            self.capture_key(k);
            return;
        }
        match k {
            VK_ESCAPE if self.page == Action::Catalog => self.action(Action::Details),
            VK_UP | VK_DOWN if self.page == Action::Catalog => {
                self.action(Action::CatalogScroll(if k == VK_UP { -1 } else { 1 }))
            }
            VK_ESCAPE => self.action(Action::Hide),
            VK_F5 => self.action(Action::Refresh),
            VK_APPS => self.menu(None),
            VK_TAB if !self.hits.is_empty() => {
                let n = self.hits.len();
                self.focus = Some(if unsafe { GetKeyState(VK_SHIFT.into()) } < 0 {
                    self.focus.map_or(n - 1, |i| (i + n - 1) % n)
                } else {
                    self.focus.map_or(0, |i| (i + 1) % n)
                });
                self.invalidate();
            }
            VK_RETURN | VK_SPACE => {
                if let Some(item) = self.focus.and_then(|i| self.hits.get(i)) {
                    self.action(item.action)
                }
            }
            VK_UP | VK_DOWN if !self.monitor.devices.is_empty() => {
                let n = self.monitor.devices.len();
                let i = self
                    .monitor
                    .devices
                    .iter()
                    .position(|d| d.key == self.selected)
                    .unwrap_or(0);
                self.action(Action::Select(if k == VK_UP {
                    (i + n - 1) % n
                } else {
                    (i + 1) % n
                }))
            }
            VK_LEFT | VK_RIGHT if self.page == Action::Mixer => {
                if let Some(Action::Volume(i, v)) =
                    self.focus.and_then(|i| self.hits.get(i)).map(|h| h.action)
                {
                    self.action(Action::Volume(
                        i,
                        (v + if k == VK_RIGHT { 1 } else { -1 }).clamp(0, 100),
                    ));
                }
            }
            VK_LEFT | VK_RIGHT => {
                let days = match (self.days, k) {
                    (1, VK_RIGHT) | (30, VK_LEFT) => 7,
                    (_, VK_RIGHT) => 30,
                    _ => 1,
                };
                self.action(Action::Days(days));
            }
            _ => {}
        }
    }

    fn pointer(&mut self, hwnd: HWND, msg: u32, lp: LPARAM) {
        let strip = hwnd != self.window;
        let (x, y) = point(lp);
        let hits = if hwnd == self.media_window {
            &self.media_hits
        } else if hwnd == self.window {
            &self.hits
        } else if hwnd == self.strip {
            &self.strip_hits
        } else if let Some(hits) = self.mirror_hits.get(&(hwnd as usize)) {
            hits
        } else {
            return;
        };
        let index = hit(hits, x, y);
        let action = index.map(|i| hits[i].action);
        unsafe {
            match msg {
                WM_RBUTTONUP => {
                    let i = match action {
                        Some(Action::Select(i)) => Some(i),
                        _ => None,
                    };
                    self.hide_tip();
                    self.menu(i);
                }
                WM_LBUTTONDOWN if matches!(action, Some(Action::Volume(..))) => {
                    if let (Some(j), Some(Action::Volume(i, _))) = (index, action) {
                        self.audio.slider = Some((i, hits[j].area));
                        self.focus = index;
                        SetCapture(hwnd);
                    }
                }
                WM_LBUTTONDOWN
                    if strip
                        && !(if hwnd == self.media_window {
                            self.settings().media_lock
                        } else {
                            self.settings().lock_position
                        }) =>
                {
                    let mut p = POINT::default();
                    GetCursorPos(&mut p);
                    self.dragging = Some((p, rect(hwnd)));
                    self.moved = false;
                    SetCapture(hwnd);
                }
                WM_MOUSEMOVE if strip => {
                    if self.dragging.is_none() && matches!(action, Some(Action::Select(_))) {
                        let mut ev = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE | TME_HOVER,
                            hwndTrack: hwnd,
                            dwHoverTime: 280,
                        };
                        TrackMouseEvent(&mut ev);
                        if self
                            .tip_index
                            .is_some_and(|i| action != Some(Action::Select(i)))
                        {
                            self.hide_tip();
                        }
                    } else {
                        self.hide_tip();
                    }

                    if let Some((start, base)) = &self.dragging {
                        let mut p = POINT::default();
                        GetCursorPos(&mut p);
                        let (dx, dy) = (p.x - start.x, p.y - start.y);
                        if dx.abs() + dy.abs() > 5 || self.moved {
                            self.moved = true;
                            SetWindowPos(
                                hwnd,
                                HWND_TOPMOST,
                                base.left + dx,
                                base.top + dy,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOACTIVATE,
                            );
                        }
                    }
                }
                WM_MOUSEMOVE => {
                    if let Some((i, area)) = self.audio.slider
                        && let Some(session) = self.audio.sessions.get_mut(i)
                    {
                        session.volume =
                            ((x - area.left) * 100 / (area.right - area.left).max(1)).clamp(0, 100);
                        InvalidateRect(hwnd, null(), 0);
                    }
                    if index != self.hover {
                        self.hover = index;
                        InvalidateRect(hwnd, null(), 0);
                    }
                    if action.is_some() {
                        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                    }
                }
                WM_LBUTTONUP => {
                    if let Some((i, area)) = self.audio.slider.take() {
                        ReleaseCapture();
                        let volume =
                            ((x - area.left) * 100 / (area.right - area.left).max(1)).clamp(0, 100);
                        self.action(Action::Volume(i, volume));
                        return;
                    }
                    if strip {
                        let drag = self.dragging.take();
                        ReleaseCapture();
                        if drag.is_some() && self.moved {
                            let r = rect(hwnd);
                            if hwnd == self.media_window {
                                self.monitor.settings.media_pos = Some((r.left, r.top));
                                self.changed();
                                return;
                            }
                            self.monitor.settings.position = Some((r.left, r.top));
                            self.monitor.settings.floating = true;
                            self.changed();
                            return;
                        }
                    }
                    self.focus = None;
                    if let Some(Action::Volume(i, _)) = action {
                        let area = hits[index.unwrap()].area;
                        let volume =
                            ((x - area.left) * 100 / (area.right - area.left).max(1)).clamp(0, 100);
                        self.action(Action::Volume(i, volume))
                    } else if let Some(a) = action {
                        self.action(a)
                    } else if strip {
                        show(self.window)
                    }
                }
                _ => {}
            }
        }
    }
    fn dispatch(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        unsafe {
            match msg {
                WM_ERASEBKGND => return Some(1),
                WM_PAINT => self.paint(hwnd),
                WM_SYSKEYDOWN if self.key_capture.is_some() => self.key(wp as u16),
                WM_CHAR if self.page == Action::Catalog && self.key_capture.is_none() => {
                    if wp == 8 {
                        self.search.pop();
                    } else if let Some(c) = char::from_u32(wp as u32)
                        && !c.is_control()
                        && self.search.len() < 96
                    {
                        self.search.push(c);
                    }
                    self.search_offset = 0;
                    self.invalidate();
                }
                WM_KEYDOWN => self.key(wp as u16),
                WM_MOUSEWHEEL => {
                    let delta = if (wp >> 16) as i16 > 0 { -1 } else { 1 };
                    if hwnd != self.window {
                        let mut p = POINT {
                            x: point(lp).0,
                            y: point(lp).1,
                        };
                        ScreenToClient(hwnd, &mut p);
                        let hits = if hwnd == self.media_window {
                            &self.media_hits
                        } else {
                            &self.strip_hits
                        };
                        if hit(hits, p.x, p.y)
                            .is_some_and(|i| matches!(hits[i].action, Action::Media(_)))
                        {
                            self.track_volume(-delta * 2);
                        }
                    } else if self.page == Action::Catalog {
                        self.action(Action::CatalogScroll(delta))
                    } else if self.page == Action::Mixer {
                        let (x, y) = point(lp);
                        let mut cursor = POINT { x, y };
                        ScreenToClient(hwnd, &mut cursor);
                        let slot = hit(&self.hits, cursor.x, cursor.y).map(|i| self.hits[i].action);
                        if let Some(Action::Volume(i, v)) = slot {
                            self.action(Action::Volume(i, (v - delta * 2).clamp(0, 100)));
                        } else {
                            self.action(Action::AudioScroll(delta))
                        }
                    } else {
                        self.action(Action::Scroll(delta))
                    }
                }
                0x02a1 if hwnd != self.window => {
                    let (x, y) = point(lp);
                    let hits = if hwnd == self.strip {
                        Some(&self.strip_hits)
                    } else {
                        self.mirror_hits.get(&(hwnd as usize))
                    };
                    if let Some(hits) = hits
                        && let Some(index) = hit(hits, x, y)
                        && let Action::Select(i) = hits[index].action
                        && self.dragging.is_none()
                    {
                        self.show_tip(hwnd, i);
                    }
                }
                0x02a3 => self.hide_tip(),
                WM_MOUSEMOVE | WM_LBUTTONUP | WM_LBUTTONDOWN | WM_RBUTTONUP => {
                    if msg != WM_MOUSEMOVE {
                        self.hide_tip();
                    }
                    self.pointer(hwnd, msg, lp)
                }
                WM_CAPTURECHANGED => {
                    self.dragging = None;
                    self.audio.slider = None;
                }
                WM_TIMER => {
                    self.check_updates(false);
                    self.received();
                    if Instant::now() >= self.next || batteryhub::hid::take_change() {
                        self.refresh()
                    }
                    self.check_audio();
                    if self.dragging.is_none()
                        && (self.settings().strip
                            || self.settings().media
                            || self.settings().mic_widget)
                    {
                        if !self.settings().floating
                            && self.placement.tick(
                                false,
                                self.settings().display_fusion,
                                self.settings().finder,
                            )
                        {
                            self.position()
                        }
                        self.keep_visible()
                    }
                }
                POLLED => self.received(),
                ACTIVATE => show(self.window),
                REFRESH => self.refresh(),
                WM_POWERBROADCAST | WM_DEVICECHANGE => {
                    if msg == WM_DEVICECHANGE || matches!(wp, 7 | 18) {
                        self.next = Instant::now() + Duration::from_millis(750)
                    }
                    return Some(1);
                }
                WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_THEMECHANGED => self.sync(),
                WM_DPICHANGED => {
                    if hwnd == self.window && lp != 0 {
                        let r = *(lp as *const RECT);
                        resize(hwnd, r.left, r.top, wp as u16 as u32);
                    }
                    self.invalidate()
                }
                TRAY => {
                    let key = self.icons.get(wp.saturating_sub(1)).cloned();
                    let i = key
                        .as_ref()
                        .and_then(|id| self.monitor.devices.iter().position(|d| &d.key == id));
                    match lp as u32 {
                        WM_LBUTTONUP if key.as_deref() == Some("@mic") => self.hotkey(1),
                        WM_LBUTTONUP if key.as_deref() == Some("@volume") => self.hotkey(3),
                        WM_LBUTTONUP => {
                            if let Some(i) = i {
                                self.action(Action::Select(i))
                            } else {
                                show(self.window)
                            }
                        }
                        WM_RBUTTONUP => self.menu(i),
                        WM_MBUTTONUP => self.refresh(),
                        _ => {}
                    }
                }
                WM_HOTKEY => self.hotkey(wp),
                WM_CLOSE => self.action(Action::Hide),
                WM_QUERYENDSESSION => return Some(1),
                WM_ENDSESSION if wp != 0 => self.monitor.close(),
                EXIT => {
                    self.remove_icons();
                    self.monitor.close();
                    PostQuitMessage(0);
                }
                _ if msg == self.taskbar_created && msg != 0 => {
                    self.icons.clear();
                    self.sync()
                }
                _ => return None,
            }
            Some(0)
        }
    }
}

// A synchronous Win32 call may reenter the procedure. For nested calls use
// default processing instead of borrowing or mutating the model recursively.
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = APP.with(|cell| {
        let mut app = cell.try_borrow_mut().ok()?;
        app.as_mut()?.dispatch(hwnd, msg, wp, lp)
    });
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
fn resize(hwnd: HWND, x: i32, y: i32, dpi: u32) {
    unsafe {
        let sc = dpi.max(96) as f32 / 96.0;
        let mut r = RECT {
            right: px(WIDTH, sc),
            bottom: px(HEIGHT, sc),
            ..Default::default()
        };
        AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dpi);
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let (x, y) = if x == CW_USEDEFAULT {
            (
                (GetSystemMetrics(SM_CXSCREEN) - w).max(0) / 2,
                (GetSystemMetrics(SM_CYSCREEN) - h).max(0) / 2,
            )
        } else {
            (x, y)
        };
        SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
fn create(class_name: &str, strip: bool, icon: HICON) -> io::Result<HWND> {
    unsafe {
        let name = wide(class_name);
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            lpfnWndProc: Some(proc),
            lpszClassName: name.as_ptr(),
            hIcon: icon,
            hCursor: LoadCursorW(null_mut(), if strip { IDC_HAND } else { IDC_ARROW }),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let ex = if strip {
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST
        } else {
            0
        };
        let style = if strip { WS_POPUP } else { STYLE };
        let hwnd = CreateWindowExW(
            ex,
            name.as_ptr(),
            wide("BatteryHub").as_ptr(),
            style,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(hwnd)
    }
}
pub fn run(demo: bool, tray: bool) -> io::Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let prev = FindWindowW(wide(class(demo)).as_ptr(), null());
        if !prev.is_null() {
            PostMessageW(prev, if tray { REFRESH } else { ACTIVATE }, 0, 0);
            return Ok(());
        }
        let icon = draw::icon("ϟ", 0x0874eb);
        let window = create(class(demo), false, icon)?;
        let strip = create(STRIP_CLASS, true, icon)?;
        let tip = create("BatteryHub.Rust.Tip", true, icon)?;
        let media_window = create("BatteryHub.Rust.Media", true, icon)?;
        resize(window, CW_USEDEFAULT, 0, GetDpiForWindow(window));
        let monitor = Monitor::open(demo);
        let mut app = App {
            window,
            strip,
            mirrors: vec![],
            media_window,
            tip,
            tip_index: None,
            mirror_hits: Default::default(),
            media_hits: vec![],
            key_capture: None,
            search: String::new(),
            search_offset: 0,
            placement: Default::default(),
            edit: null_mut(),
            caption_edit: false,
            monitor,
            update_check: None,
            updating: Default::default(),
            poll: None,
            next: Instant::now(),
            selected: String::new(),
            page: Action::Details,
            days: 1,
            offset: 0,
            hits: vec![],
            strip_hits: vec![],
            focus: None,
            hover: None,
            dragging: None,
            moved: false,
            icons: vec![],
            dark: false,
            locale: String::new(),
            audio: Default::default(),
            idle: Default::default(),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        if let Some(d) = app.current() {
            app.selected = d.key.clone()
        }
        if !app.settings().floating {
            app.placement
                .tick(true, app.settings().display_fusion, app.settings().finder);
        }
        app.sync();
        app.bind_keys();
        app.refresh();
        APP.with(|state| *state.borrow_mut() = Some(app));
        if SetTimer(window, 1, 1000, None) == 0 {
            return Err(io::Error::last_os_error());
        }
        if !tray {
            show(window)
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN
                && msg.hwnd != window
                && matches!(msg.wParam as u16, VK_RETURN | VK_ESCAPE)
            {
                APP.with(|cell| {
                    if let Some(a) = cell.borrow_mut().as_mut()
                        && msg.hwnd == a.edit
                    {
                        a.action(if msg.wParam == VK_RETURN as usize {
                            Action::Save
                        } else {
                            Action::Cancel
                        })
                    }
                });
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(app) = APP.with(|cell| cell.borrow_mut().take()) {
            for (_, hwnd) in app.mirrors {
                DestroyWindow(hwnd);
            }
        }
        DestroyWindow(tip);
        DestroyWindow(media_window);
        DestroyWindow(strip);
        DestroyWindow(window);
        DestroyIcon(icon);
        Ok(())
    }
}
