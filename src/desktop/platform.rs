//! Windows process activation, user-scoped startup and external links.
use super::*;
use std::{
    os::windows::io::{FromRawHandle, OwnedHandle},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
};
#[cfg_attr(feature = "ms-store", path = "platform/store_startup.rs")]
pub(super) mod autostart;
#[cfg(not(feature = "ms-store"))]
pub(super) mod elevation;
pub(super) use autostart::set_startup;

// Keep the classification and its target together. A focus change or a
// successful edit may invalidate an observation while Windows is resolving
// a scheduled task, a shortcut, or a packaged startup registration.
type StartupStatus = (&'static str, Option<String>);
#[derive(Default)]
struct StartupCache {
    revision: u64,
    status: Option<StartupStatus>,
}

impl StartupCache {
    fn clear(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.status = None;
    }

    fn read(cache: &Mutex<Self>, inspect: impl Fn() -> StartupStatus) -> StartupStatus {
        // Retry once if the window regained focus during the system call.
        // A subsequent focus event already requests another view snapshot.
        for _ in 0..2 {
            let revision = {
                let state = cache.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(current) = &state.status {
                    return current.clone();
                }
                state.revision
            };
            let status = inspect();
            let mut state = cache.lock().unwrap_or_else(|e| e.into_inner());
            if revision == state.revision {
                return state.status.get_or_insert(status).clone();
            }
        }
        ("unknown", None)
    }
}

static STARTUP: Mutex<StartupCache> = Mutex::new(StartupCache {
    revision: 0,
    status: None,
});

pub(super) fn refresh_startup() {
    STARTUP.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub(super) fn startup_status() -> StartupStatus {
    StartupCache::read(&STARTUP, autostart::read_status)
}

#[test]
fn startup_invalidation_never_waits_for_a_probe_or_pairs_it_with_a_different_path() {
    let cache = Mutex::new(StartupCache::default());
    let probes = std::cell::Cell::new(0);
    let current = StartupCache::read(&cache, || {
        probes.set(probes.get() + 1);
        if probes.get() == 1 {
            cache.try_lock().unwrap().clear();
            ("other", Some(String::from("old")))
        } else {
            ("on", Some(String::from("current")))
        }
    });
    assert_eq!(current, ("on", Some(String::from("current"))));
    assert_eq!(StartupCache::read(&cache, || panic!("cached")), current);
    cache.lock().unwrap().clear();
    let busy = StartupCache::read(&cache, || {
        probes.set(probes.get() + 1);
        cache.try_lock().unwrap().clear();
        ("other", Some(String::from("stale")))
    });
    assert_eq!(busy, ("unknown", None));
    assert_eq!(probes.get(), 4);
    assert_eq!(StartupCache::read(&cache, || ("off", None)), ("off", None));
}

const EXIT: u32 = WM_APP + 3;
const ACTIVATE: u32 = WM_APP + 2;
const DEVICES_CHANGED: u32 = WM_APP + 6;
const POWER_CHANGED: u32 = WM_APP + 7;
const DISPLAY_TIMER: usize = 0x42484450;
const TRAY_SETTLED_TIMER: usize = 0x42485452;
const TRAY_VERIFY_TIMER: usize = 0x42485456;
thread_local! {
    // One controller per GUI thread. Preserve an unplug/resume across the
    // work-area and DPI messages in the same Explorer notification burst.
    static RESET_DISPLAYS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn frame_attribute(window: &tauri::WebviewWindow, attribute: u32, value: u32) {
    if let Ok(hwnd) = window.hwnd() {
        // SAFETY: DWM copies a DWORD synchronously from this thread. Older
        // Windows versions can ignore an unsupported non-client attribute.
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                hwnd.0,
                attribute,
                std::ptr::from_ref(&value).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

/// A DWM round frame also casts a *rectangular* shadow even over fully
/// transparent WebView2 pixels. Keep sizing and snap styles intact and only
/// request the native corners once the whole surface has actually appeared.
pub(super) fn surface_frame(window: &tauri::WebviewWindow, painted: bool) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
    };
    let corner = if painted {
        DWMWCP_ROUND
    } else {
        DWMWCP_DONOTROUND
    };
    frame_attribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, corner as u32);
}

pub(super) fn style_frame(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_TRANSITIONS_FORCEDISABLED,
    };
    let main = window.label() == "main";
    frame_attribute(window, DWMWA_BORDER_COLOR as u32, DWMWA_COLOR_NONE);
    surface_frame(window, !main);
    if main {
        frame_attribute(window, DWMWA_TRANSITIONS_FORCEDISABLED as u32, 1);
    }
}

fn class(demo: bool) -> &'static str {
    // Native UI smoke tests must never route input to a user's open demo.
    if demo && std::env::var_os("BATTERYHUB_TEST_DEMO").is_some() {
        "BatteryHub.Rust.Demo.LocalTest"
    } else if demo {
        "BatteryHub.Rust.Demo"
    } else {
        "BatteryHub.Rust.Monitor"
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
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
pub fn repair_library() -> bool {
    let locale = batteryhub::localize::system();
    let t = |cn, en| batteryhub::localize::translate(&locale, cn, en);
    let prompt = t(
        "设备库缺失或已损坏。要下载与此版本匹配的设备库吗？将验证签名和文件完整性。",
        "The device library is missing or damaged. Download a matching copy? Its signature and contents will be verified.",
    );
    if message(null_mut(), prompt, MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return false;
    }
    if batteryhub::library_files::repair().is_ok() {
        return true;
    }
    message(
        null_mut(),
        t(
            "无法恢复匹配的设备库。请重新安装 BatteryHub 或重新解压完整便携包。",
            "No matching library could be restored. Reinstall BatteryHub or extract the complete portable package.",
        ),
        MB_OK | MB_ICONERROR,
    );
    false
}

pub fn request_support(path: &Path) -> io::Result<()> {
    use batteryhub::localize::translate;
    let locale = language(&Settings::load_current());
    let text = format!(
        "{}\n\n{}   {}\n{}   {}\n\n{}",
        translate(&locale, "设备支持申请", "Request device support"),
        translate(&locale, "是", "Yes"),
        translate(
            &locale,
            "打开本地诊断报告和 GitHub 申请草稿",
            "Review diagnostics and open a GitHub draft"
        ),
        translate(&locale, "否", "No"),
        translate(
            &locale,
            "仅在记事本中检查报告",
            "Review the local report only"
        ),
        translate(
            &locale,
            "报告不会自动上传。请先检查内容，再自行决定是否提交。",
            "Nothing is uploaded automatically. Review the report before sharing."
        ),
    );
    let choice = message(
        null_mut(),
        &text,
        MB_YESNOCANCEL | MB_DEFBUTTON2 | MB_ICONINFORMATION,
    );
    if choice == IDYES || choice == IDNO {
        open_report(path)?;
    }
    if choice == IDYES {
        open_page(SUPPORT)?;
    }
    Ok(())
}

const SUPPORT: &str =
    "https://github.com/BigTiger12688/BatteryHub/issues/new?template=device-request.yml";
pub(super) const REQUESTS: &str =
    "https://github.com/BigTiger12688/BatteryHub/issues?q=is%3Aissue%20label%3Adevice-request";

pub(super) fn share_url(file: &serde_json::Value) -> Result<reqwest::Url, String> {
    let profile: serde_json::Value =
        serde_json::from_str(file["json"].as_str().unwrap()).map_err(|e| e.to_string())?;
    let source = &profile["source"];
    let transport = match source["connection"].as_str() {
        Some("2.4g") => "2.4 GHz",
        Some("usb") => "USB",
        _ => "USB HID",
    };
    let title = if profile["batteryhubRule"] == 1 {
        format!(
            "[Profile] {} · {} · {}",
            profile["name"].as_str().unwrap(),
            profile["engine"].as_str().unwrap(),
            profile["id"].as_str().unwrap()
        )
    } else {
        format!(
            "[Profile] {} · {} · {}:{}",
            profile["name"].as_str().unwrap().trim(),
            transport,
            source["vid"].as_str().unwrap(),
            source["pid"].as_str().unwrap()
        )
    };
    let mut url = reqwest::Url::parse(
        "https://github.com/BigTiger12688/BatteryHub/discussions/new?category=show-and-tell",
    )
    .unwrap();
    url.query_pairs_mut().append_pair("title", &title);
    Ok(url)
}

fn request_url(model: &str, connection: &str, info: &str) -> io::Result<reqwest::Url> {
    let model = model.trim();
    if model.is_empty()
        || model.encode_utf16().count() > 64
        || model.chars().any(char::is_control)
        || !matches!(connection, "Bluetooth" | "USB HID" | "2.4 GHz" | "Other")
        || info.len() > 1024
        || info.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err(io::Error::other("无效的设备信息"));
    }
    let mut url = reqwest::Url::parse(SUPPORT).expect("constant issue template URL");
    url.query_pairs_mut()
        .append_pair("title", &format!("[Device] {model} · {connection}"))
        .append_pair("model", model)
        .append_pair("connection", connection)
        .append_pair("info", info);
    Ok(url)
}

pub(super) fn open_request(model: &str, connection: &str, info: &str) -> io::Result<()> {
    open_page(request_url(model, connection, info)?.as_str())
}

const TUTORIAL: &str =
    "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/custom-devices.md";

pub(super) fn author() -> io::Result<()> {
    open_page("https://github.com/BigTiger12688")
}
pub(super) fn author_site() -> io::Result<()> {
    open_page("https://ibigtiger.com")
}
pub(super) fn author_email() -> io::Result<()> {
    open_page("mailto:qq331607639@gmail.com")
}
pub(super) fn project() -> io::Result<()> {
    open_page("https://github.com/BigTiger12688/BatteryHub")
}
pub(super) fn help_online(locale: &str) -> io::Result<()> {
    open_page(if batteryhub::localize::is_traditional(locale) {
        "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/help.zh-TW.md"
    } else if batteryhub::localize::is_chinese(locale) {
        "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/help.md"
    } else {
        "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/help.en.md"
    })
}

pub(super) fn help_reference(topic: &str) -> io::Result<()> {
    let url = match topic {
        "ai.en.md" => "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/ai.en.md",
        "custom-devices.en.md" => {
            "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/custom-devices.en.md"
        }
        "update.en.md" => "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/update.en.md",
        "faq.md" => "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/faq.md",
        "faq.zh-TW.md" => "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/faq.zh-TW.md",
        "faq.en.md" => "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/faq.en.md",
        "https://github.com/BigTiger12688/BatteryHub/blob/main/src/battery/smoothing_tests.rs" => {
            topic
        }
        "ai.md" => "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/ai.md",
        "custom-devices.md" => {
            "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/custom-devices.md"
        }
        "https://docs.qmk.fm/features/rawhid" => "https://docs.qmk.fm/features/rawhid",
        "https://docs.qmk.fm/newbs_building_firmware" => {
            "https://docs.qmk.fm/newbs_building_firmware"
        }
        SUPPORT => SUPPORT,
        REQUESTS => REQUESTS,
        "https://github.com/BigTiger12688/BatteryHub/issues" => {
            "https://github.com/BigTiger12688/BatteryHub/issues"
        }
        "https://github.com/BigTiger12688/BatteryHub/releases" => {
            "https://github.com/BigTiger12688/BatteryHub/releases"
        }
        "https://zmk.dev/docs/config/battery" => "https://zmk.dev/docs/config/battery",
        "https://zmk.dev/docs/features/battery" => "https://zmk.dev/docs/features/battery",
        "update.md" => "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/update.md",
        _ => return Err(io::Error::other("未收录的帮助链接")),
    };
    open_page(url)
}

pub(super) fn tutorial() -> io::Result<()> {
    open_page(TUTORIAL)
}

pub(super) fn open_startup_settings() -> io::Result<()> {
    open_page("ms-settings:startupapps")
}

// Only fixed destinations and encoded issue fields reach ShellExecuteW.
pub(super) fn open_page(url: &str) -> io::Result<()> {
    // SAFETY: both NUL-terminated strings live through ShellExecuteW.
    let status = unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if status as isize <= 32 {
        return Err(io::Error::other("无法打开默认浏览器"));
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

// FindWindow alone races simultaneous launches: WebView2 initialization can
// take seconds, during which no controller exists. Hold a session-local
// object for the full desktop lifetime, independently of the window.
fn claim(name: &str) -> io::Result<Option<OwnedHandle>> {
    let name = wide(name);
    use windows_sys::Win32::System::Threading::CreateMutexW;
    // SAFETY: the name is a NUL-terminated string. Each successful call
    // returns one handle for us to close. We never take mutex ownership.
    let (handle, error) = unsafe {
        let h = CreateMutexW(null(), 0, name.as_ptr());
        (h, GetLastError())
    };
    if handle.is_null() {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let guard = unsafe { OwnedHandle::from_raw_handle(handle) };
    Ok((error != ERROR_ALREADY_EXISTS).then_some(guard))
}

pub(super) fn claim_desktop(
    demo: bool,
    tray: bool,
    history: bool,
) -> io::Result<Option<OwnedHandle>> {
    let name = format!("Local\\{}.Desktop", class(demo));
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(guard) = claim(&name)? {
            return Ok(Some(guard));
        }
        if tray || active(demo, false, history) {
            return Ok(None);
        }
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "BatteryHub is still starting",
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn cold_starts_are_exclusive_before_webview_creation() {
    let name = format!("Local\\BatteryHub.QA.{}", std::process::id());
    let first = claim(&name).unwrap().unwrap();
    assert!(claim(&name).unwrap().is_none());
    assert!(claim(&name).unwrap().is_none());
    drop(first);
    assert!(claim(&name).unwrap().is_some());
}

pub(super) fn active(demo: bool, background: bool, history: bool) -> bool {
    // SAFETY: FindWindowW only borrows the class name for this call.
    let wnd = unsafe { FindWindowW(wide(class(demo)).as_ptr(), null()) };
    activate_window(wnd, background, history)
}

fn activate_window(wnd: HWND, background: bool, history: bool) -> bool {
    if wnd.is_null() {
        return false;
    }
    // A second --tray (e.g. two logon entries) is already satisfied. It
    // must not grant manual-refresh priority or invalidate live HID sessions.
    if background {
        return true;
    }
    // SAFETY: user32 checks the window handle and writes a process ID to
    // the local integer. Only a page selector is sent to the other instance.
    unsafe {
        // A shortcut can grant its foreground rights to the existing instance.
        let mut pid = 0;
        if GetWindowThreadProcessId(wnd, &mut pid) != 0 && pid != 0 {
            AllowSetForegroundWindow(pid);
        }
        PostMessageW(wnd, ACTIVATE, usize::from(history), 0) != 0
    }
}

#[test]
fn repeated_tray_launch_sends_nothing_but_shortcuts_select_the_requested_page() {
    assert!(!activate_window(null_mut(), true, false));
    // SAFETY: this thread creates and destroys a private message-only window.
    // No running desktop instance, Shell tray, or device is contacted.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!hwnd.is_null());
        let mut msg = MSG::default();
        for history in [false, true] {
            assert!(activate_window(hwnd, true, history));
            assert_eq!(PeekMessageW(&mut msg, hwnd, WM_APP, 0xBFFF, PM_REMOVE), 0);
            assert!(activate_window(hwnd, false, history));
            assert_ne!(PeekMessageW(&mut msg, hwnd, WM_APP, 0xBFFF, PM_REMOVE), 0);
            assert_eq!((msg.message, msg.wParam), (ACTIVATE, usize::from(history)));
        }
        DestroyWindow(hwnd);
    }
}

#[test]
#[ignore = "requires a live Windows user session"]
fn probe_local_windows_power_registration() {
    // SAFETY: A private, message-only window with the stock STATIC procedure.
    // Exercise the real registration handles and our routing without changing
    // the power plan or emitting messages to other applications.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!hwnd.is_null());
        let guards = super::host_power::Notifications::register(hwnd);
        assert!(guards.complete());
        let session = super::session_power::Notifications::register(hwnd);
        assert!(session.complete());
        let mut msg = MSG::default();
        for kind in [PBT_APMPOWERSTATUSCHANGE, PBT_POWERSETTINGCHANGE] {
            assert_eq!(controller(hwnd, WM_POWERBROADCAST, kind as usize, 0), 1);
            assert_ne!(PeekMessageW(&mut msg, hwnd, WM_APP, 0xBFFF, PM_REMOVE), 0);
            assert_eq!(msg.message, POWER_CHANGED);
            assert_eq!(PeekMessageW(&mut msg, hwnd, WM_APP, 0xBFFF, PM_REMOVE), 0);
        }
        use windows_sys::Win32::System::SystemServices::GUID_SESSION_DISPLAY_STATUS;
        #[repr(C)]
        struct Status {
            guid: windows_sys::core::GUID,
            len: u32,
            value: u32,
        }
        let dispatch = |value| {
            let status = Status {
                guid: GUID_SESSION_DISPLAY_STATUS,
                len: 4,
                value,
            };
            assert_eq!(
                controller(
                    hwnd,
                    WM_POWERBROADCAST,
                    PBT_POWERSETTINGCHANGE as usize,
                    (&raw const status) as isize
                ),
                1
            );
        };
        dispatch(0);
        assert!(batteryhub::screen::paused());
        controller(hwnd, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize, 0);
        dispatch(1);
        assert!(batteryhub::screen::paused());
        controller(hwnd, WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK as usize, 0);
        assert!(!batteryhub::screen::paused());
        dispatch(2);
        assert!(!batteryhub::screen::paused());
        assert_eq!(PeekMessageW(&mut msg, hwnd, WM_APP, 0xBFFF, PM_REMOVE), 0);
        drop(session);
        drop(guards);
        assert_ne!(DestroyWindow(hwnd), 0);
    }
}

/// Window activation, --quit and device arrival work even with the UI hidden.
unsafe extern "system" fn controller(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: use the borrowed payload only for this synchronous dispatch.
    if unsafe { super::session_power::handle(msg, w as u32, l) } {
        return 1;
    }
    // Display broadcasts arrive synchronously, often in a burst while Explorer
    // is rebuilding taskbars. Coalesce them on our existing control window.
    let reset = msg == WM_DISPLAYCHANGE
        || (msg == WM_POWERBROADCAST && w == PBT_APMRESUMEAUTOMATIC as usize);
    if reset
        || msg == WM_DPICHANGED
        || (msg == WM_SETTINGCHANGE
            && matches!(
                w as u32,
                SPI_SETWORKAREA | SPI_SETLOGICALDPIOVERRIDE | SPI_SETNONCLIENTMETRICS
            ))
    {
        if reset {
            RESET_DISPLAYS.set(true);
        }
        // SAFETY: an HWND-scoped timer carries no borrowed pointer or callback.
        unsafe { SetTimer(hwnd, DISPLAY_TIMER, 180, None) };
    }
    // Windows may send a generic setting change for a display other than
    // the controller's monitor. Explorer can finish changing DPI later.
    if reset || matches!(msg, WM_DPICHANGED | WM_SETTINGCHANGE | WM_THEMECHANGED) {
        // On mixed-scale displays Explorer may still be resizing at one
        // second. Check once more after the transition, never poll at idle.
        unsafe {
            SetTimer(hwnd, TRAY_SETTLED_TIMER, 1000, None);
            SetTimer(hwnd, TRAY_VERIFY_TIMER, 3000, None);
        }
    }
    if msg == WM_POWERBROADCAST
        && matches!(
            w as u32,
            PBT_APMRESUMEAUTOMATIC | PBT_APMPOWERSTATUSCHANGE | PBT_POWERSETTINGCHANGE
        )
    {
        if w == PBT_APMRESUMEAUTOMATIC as usize {
            batteryhub::hid::resume_inventory();
        }
        // SAFETY: only a private signal, never forward a borrowed power pointer.
        unsafe {
            PostMessageW(hwnd, POWER_CHANGED, 0, 0);
        }
        return 1;
    }
    // SendMessage bypasses GetMessage. Queue the installer's synchronous exit
    // request and hardware changes for the same controller as --quit.
    if msg == EXIT || msg == WM_DEVICECHANGE {
        unsafe {
            PostMessageW(hwnd, if msg == EXIT { EXIT } else { DEVICES_CHANGED }, 0, 0);
        }
        return 1;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

// Raw Input registrations are process-wide. Leave any existing owner alone.
fn register_activity(window: HWND) -> [bool; 2] {
    use windows_sys::Win32::UI::Input::*;
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    let mut slots = [RAWINPUTDEVICE::default(); 32];
    let mut count = slots.len() as u32;
    // SAFETY: slots and registration live for the calls. window is the
    // control window on this thread and remains valid until the pump ends.
    unsafe {
        let n = GetRegisteredRawInputDevices(slots.as_mut_ptr(), &mut count, size);
        let Some(existing) = slots.get(..n as usize) else {
            return [false; 2];
        };
        [2, 6].map(|usage| {
            if existing
                .iter()
                .any(|r| r.usUsagePage == 1 && (r.usUsage == 0 || r.usUsage == usage))
            {
                return false;
            }
            let registration = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: usage,
                dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
                hwndTarget: window,
            };
            RegisterRawInputDevices(&registration, 1, size) != 0
        })
    }
}

#[test]
#[ignore = "requires a physical mouse and recent mouse movement"]
fn physical_mouse_activity_restores_only_a_cached_link() {
    let _app = super::desktop_builder()
        .any_thread()
        .build(tauri::generate_context!())
        .unwrap();
    let mut m = Monitor::default();
    let devices = batteryhub::scan_slow();
    let mut mouse = devices
        .into_iter()
        .find(|d| d.kind == "mouse" && d.input_id.is_some())
        .expect("connect a supported HID mouse");
    eprintln!(
        "Mouse {} connected={} live={} percent={}",
        mouse.name,
        mouse.connected,
        mouse.live(),
        mouse.percent
    );
    let last = mouse.live().then_some(mouse.percent);
    m.accept(vec![mouse.clone()], 100);
    mouse.connected = false;
    m.accept(vec![mouse.clone()], 160);
    m.accept(vec![mouse.clone()], 162);
    assert!(!m.devices[0].connected);
    let mut sources = batteryhub::activity::Sources::default();
    // SAFETY: use a local, invisible static window for this test's input pump.
    unsafe {
        let w = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!w.is_null());
        register_activity(w);
        let mut msg = MSG::default();
        let end = Instant::now() + Duration::from_secs(40);
        while Instant::now() < end && !m.devices[0].connected {
            while PeekMessageW(&mut msg, w, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_INPUT {
                    sources.observe(msg.lParam);
                }
                DispatchMessageW(&msg);
            }
            if batteryhub::activity::changed() {
                m.reconcile_activity();
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            m.devices[0].connected,
            "no physical mouse input during the test"
        );
        // Repeat explicit negative reports during real input. Do not send
        // any simulated input or interfere with the physical receiver.
        let mut rounds = 0;
        let mut elapsed = 163;
        let end = Instant::now() + Duration::from_secs(40);
        while Instant::now() < end && rounds < 20 {
            while PeekMessageW(&mut msg, w, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_INPUT {
                    sources.observe(msg.lParam);
                }
                DispatchMessageW(&msg);
            }
            if batteryhub::activity::changed() {
                let mut probe = Monitor::default();
                probe.accept(vec![mouse.clone()], 100);
                if probe.devices[0].connected {
                    for _ in 0..2 {
                        elapsed += 3;
                        assert!(m.accept(vec![mouse.clone()], elapsed).is_empty());
                        assert!(
                            m.devices[0].connected && !m.devices[0].asleep && !m.devices[0].live()
                        );
                        assert_eq!(m.minimum(), None);
                    }
                    rounds += 1;
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
        eprintln!(
            "Matched activity rounds={rounds}, simulated negative reports={}",
            rounds * 2
        );
        DestroyWindow(w);
        assert_eq!(rounds, 20);
    }
    let d = &m.devices[0];
    assert!(d.connected && !d.live() && !d.charging);
    if let Some(level) = last {
        assert_eq!((d.percent, d.cached_at), (level, Some(100)));
    }
    assert_eq!(m.minimum(), None);
}

pub(super) fn listen(app: AppHandle, demo: bool) {
    if !demo {
        batteryhub::screen::set(batteryhub::screen::START, batteryhub::screen::START);
    }
    thread::spawn(move || unsafe {
        let name = wide(class(demo));
        let wc = WNDCLASSW {
            lpfnWndProc: Some(controller),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            batteryhub::screen::set(batteryhub::screen::START, 0);
            return;
        }
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            name.as_ptr(),
            wide("BatteryHub Control").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            wc.hInstance,
            null(),
        );
        if window.is_null() {
            batteryhub::screen::set(batteryhub::screen::START, 0);
            return;
        }
        // A normal shortcut and the per-user uninstaller must still be
        // able to show or close the elevated instance. Neither message
        // accepts a path, a command, or a pointer from the sender.
        #[cfg(not(feature = "ms-store"))]
        if !demo && elevation::is_admin() {
            for id in [ACTIVATE, EXIT] {
                ChangeWindowMessageFilterEx(window, id, MSGFLT_ALLOW, null_mut());
            }
        }
        let mut sources = batteryhub::activity::Sources::default();
        if !demo {
            sources.bind_window(window as usize, register_activity(window));
            // DEVNOTIFY can queue arrivals for existing devices. Drain just
            // these notifications before the initial inventory can run.
            let mut arrival = MSG::default();
            while PeekMessageW(
                &mut arrival,
                window,
                WM_INPUT_DEVICE_CHANGE,
                WM_INPUT_DEVICE_CHANGE,
                PM_REMOVE,
            ) != 0
            {
                if arrival.message == WM_QUIT {
                    PostQuitMessage(arrival.wParam as i32);
                    break;
                }
                sources.remove(arrival.lParam as usize);
            }
        }
        let _inventory = (!demo).then(batteryhub::hid::watch_inventory);
        // Session registration releases the startup inventory barrier.
        let _session = (!demo).then(|| super::session_power::Notifications::register(window));
        let notifications = (!demo).then(|| host_power::Notifications::register(window));
        let mut msg = MSG::default();
        let bar = app.state::<desk_bar::Bar>();
        let mut game_key = desk_bar::GameKeyEdge::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if !demo && msg.hwnd == window {
                match msg.message {
                    WM_INPUT => sources.observe_with_keyboard(msg.lParam, || {
                        game_key.keyboard_activity(&bar, msg.time);
                    }),
                    WM_INPUT_DEVICE_CHANGE => sources.remove(msg.lParam as usize),
                    batteryhub::activity::CHECK_LISTENER => sources.check_listener(),
                    _ => {}
                }
            }
            match msg.message {
                EXIT => {
                    tray_action(&app, "exit");
                    break;
                }
                ACTIVATE => tray_action(&app, if msg.wParam == 1 { "history" } else { "open" }),
                WM_TIMER
                    if msg.hwnd == window
                        && matches!(msg.wParam, TRAY_SETTLED_TIMER | TRAY_VERIFY_TIMER) =>
                {
                    KillTimer(window, msg.wParam);
                    let handle = app.clone();
                    let _ =
                        app.run_on_main_thread(move || crate::shell_tray::refresh_icons(&handle));
                }
                WM_TIMER if msg.hwnd == window && msg.wParam == DISPLAY_TIMER => {
                    KillTimer(window, DISPLAY_TIMER);
                    // Recalculate only presentation. No HID scan or window creation.
                    desk_bar::display_changed(&app, RESET_DISPLAYS.replace(false));
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        if let Some(main) = handle.get_webview_window("main") {
                            let _ = display::display_changed(&main);
                            let _ = main.emit("display-layout", ());
                        }
                        crate::shell_tray::display_changed(&handle);
                        battery_alerts::display_changed(&handle);
                    });
                }
                POWER_CHANGED if !demo && msg.hwnd == window => {
                    app.state::<Runtime>().host_power.signal();
                }
                DEVICES_CHANGED => {
                    // Device broadcasts also cover unrelated Windows hardware.
                    // They must not override backoff or force a fresh HID sweep.
                    let _ = app.emit("device-arrival", ());
                    batteryhub::hid::windows_broadcast();
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        drop(notifications);
        DestroyWindow(window);
    });
}

#[cfg(test)]
mod request_tests {
    use super::*;
    #[test]
    fn sharing_keeps_the_attachment_out_of_the_url() {
        use batteryhub::hid::custom::command;
        use serde_json::json;
        let mut p = command(
            "validate",
            json!({"json":include_str!("../../docs/custom-device.lark-a2.json")}),
        )
        .unwrap();
        p["name"] = json!("Desk & Mic #1 +?");
        let file = batteryhub::hid::custom::portable_profile(&json!({"profile":p})).unwrap();
        let url = share_url(&file).unwrap();
        assert_eq!(url.host_str(), Some("github.com"));
        assert_eq!(url.path(), "/BigTiger12688/BatteryHub/discussions/new");
        let fields = url
            .query_pairs()
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields["category"], "show-and-tell");
        assert_eq!(
            fields["title"],
            "[Profile] Desk & Mic #1 +? · 2.4 GHz · 3547:0411"
        );
        assert_eq!(command("validate", file).unwrap(), p);
    }

    #[test]
    fn only_predefined_fields_and_destination_can_reach_the_browser() {
        let name = "耳机 Pro+ #A &labels=bug? @Office";
        let report = "VID:PID 1234:ABCD\nif1 FF00:0001 64/64/0";
        let url = request_url(name, "2.4 GHz", report).unwrap();
        assert_eq!(url.host_str(), Some("github.com"));
        assert_eq!(url.path(), "/BigTiger12688/BatteryHub/issues/new");
        let fields = url
            .query_pairs()
            .collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(fields.len(), 5);
        assert_eq!(fields["template"], "device-request.yml");
        assert_eq!(fields["model"], name);
        assert_eq!(fields["info"], report);
        assert_eq!(fields["connection"], "2.4 GHz");
        assert!(url.fragment().is_none());
        assert!(request_url(" ", "Bluetooth", "").is_err());
        assert!(request_url("X", "https://example.com/", "").is_err());
        assert!(request_url("X\nY", "Bluetooth", "").is_err());
    }
}
