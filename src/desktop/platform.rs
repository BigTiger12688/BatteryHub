//! Windows process activation, user-scoped startup and external links.
use super::*;
use std::{
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
};
use winreg::{RegKey, enums::*};
const EXIT: u32 = WM_APP + 3;
const ACTIVATE: u32 = WM_APP + 2;
const REFRESH: u32 = WM_APP + 5;
/// Keep the whole window, including the drag and resize areas, in one
/// native clipping region. Older Windows versions ignore these DWM hints.
pub(super) fn style_frame(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        DwmSetWindowAttribute,
    };
    if let Ok(hwnd) = window.hwnd() {
        for (attribute, value) in [
            (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE),
            (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND as u32),
        ] {
            // SAFETY: hwnd belongs to this live webview. DWM copies a DWORD
            // for both attributes before returning.
            unsafe {
                DwmSetWindowAttribute(
                    hwnd.0,
                    attribute as u32,
                    std::ptr::from_ref(&value).cast(),
                    size_of::<u32>() as u32,
                );
            }
        }
    }
}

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
        open_page(SUPPORT)?;
    }
    Ok(())
}

const SUPPORT: &str = "https://github.com/BigTiger12688/BatteryHub/issues/new?title=Device%20support&body=Model%3A%20%0AConnection%3A%20%0AVID%2FPID%3A%20%0ABatteryHub%20version%3A%20";
const TUTORIAL: &str =
    "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/custom-devices.md";

pub(super) fn author() -> io::Result<()> {
    open_page("https://github.com/BigTiger12688")
}
pub(super) fn author_site() -> io::Result<()> {
    open_page("https://ibigtiger.com")
}
pub(super) fn author_email() -> io::Result<()> {
    open_page("mailto:12688@88.com")
}
pub(super) fn project() -> io::Result<()> {
    open_page("https://github.com/BigTiger12688/BatteryHub")
}
pub(super) fn help_online() -> io::Result<()> {
    open_page("https://github.com/BigTiger12688/BatteryHub/blob/main/docs/help.md")
}

pub(super) fn help_reference(topic: &str) -> io::Result<()> {
    let url = match topic {
        "ai.md" => "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/ai.md",
        "custom-devices.md" => {
            "https://github.com/BigTiger12688/BatteryHub/blob/main/docs/custom-devices.md"
        }
        "https://docs.qmk.fm/features/rawhid" => "https://docs.qmk.fm/features/rawhid",
        "https://docs.qmk.fm/newbs_building_firmware" => {
            "https://docs.qmk.fm/newbs_building_firmware"
        }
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

// Only allowlisted pages and the author's fixed mailto URI reach ShellExecuteW.
fn open_page(url: &'static str) -> io::Result<()> {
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
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "BatteryHubRust";
pub(super) fn startup() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|k| k.get_value::<String, _>(NAME))
        .is_ok()
}
pub(super) fn toggle_startup() -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if startup() {
        key.delete_value(NAME)
    } else {
        key.set_value(
            NAME,
            &format!("\"{}\" --tray", std::env::current_exe()?.display()),
        )
    }
}

pub(super) fn active(demo: bool, background: bool, history: bool) -> bool {
    unsafe {
        let wnd = FindWindowW(wide(class(demo)).as_ptr(), null());
        if wnd.is_null() {
            return false;
        }
        PostMessageW(
            wnd,
            if background { REFRESH } else { ACTIVATE },
            usize::from(history),
            0,
        );
        true
    }
}

/// Window activation, --quit and device arrival work even with the UI hidden.
unsafe extern "system" fn controller(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SendMessage bypasses GetMessage. Queue the installer's synchronous exit
    // request and hardware changes for the same controller as --quit.
    if msg == EXIT || msg == WM_DEVICECHANGE {
        unsafe {
            PostMessageW(hwnd, if msg == EXIT { EXIT } else { REFRESH }, 0, 0);
        }
        return 1;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

pub(super) fn listen(app: AppHandle, demo: bool) {
    thread::spawn(move || unsafe {
        let name = wide(class(demo));
        let wc = WNDCLASSW {
            lpfnWndProc: Some(controller),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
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
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                EXIT => {
                    tray_action(&app, "exit");
                    break;
                }
                ACTIVATE => tray_action(&app, if msg.wParam == 1 { "history" } else { "open" }),
                REFRESH => {
                    let _ = app.emit("device-arrival", ());
                    tray_action(&app, "refresh");
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        DestroyWindow(window);
    });
}
