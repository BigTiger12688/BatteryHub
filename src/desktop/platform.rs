//! Windows process activation, user-scoped startup and global shortcuts.
use super::*;
use std::{
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use winreg::{RegKey, enums::*};
const EXIT: u32 = WM_APP + 3;
const ACTIVATE: u32 = WM_APP + 2;
const REFRESH: u32 = WM_APP + 5;
const REBIND: u32 = WM_APP + 6;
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
pub(super) fn rebind(demo: bool) {
    unsafe {
        let hwnd = FindWindowW(wide(class(demo)).as_ptr(), null());
        if !hwnd.is_null() {
            PostMessageW(hwnd, REBIND, 0, 0);
        }
    }
}
fn bind(app: &AppHandle, window: HWND) {
    let s = app.state::<Runtime>().guard().settings.clone();
    for id in 1..=7 {
        unsafe {
            UnregisterHotKey(window, id);
        }
        if !s.hotkeys {
            continue;
        }
        let (modifiers, key) = match s.shortcuts.get(&id.to_string()) {
            Some(entry) => entry
                .split_once(',')
                .and_then(|(m, k)| Some((m.parse::<u32>().ok()?, k.parse::<u32>().ok()?)))
                .unwrap_or_default(),
            None => (
                MOD_CONTROL | MOD_ALT | MOD_SHIFT,
                u32::from(b" MDVOI".get(id as usize).copied().unwrap_or_default()),
            ),
        };
        if key == 0 || key > 254 || modifiers & (MOD_CONTROL | MOD_ALT | MOD_WIN) == 0 {
            continue;
        }
        if unsafe { RegisterHotKey(window, id, modifiers | MOD_NOREPEAT, key) } == 0 {
            let _ = app.emit("notice", format!("快捷键 {id} 已被占用，请重新设置"));
        }
    }
}
fn hotkey(app: &AppHandle, id: usize) {
    let s = app.state::<Runtime>().guard().settings.clone();
    if !s.hotkeys {
        return;
    }
    let ok = match id {
        1 => audio::toggle_mute("mic"),
        2 => audio::toggle_mute("master"),
        3 => {
            tray_action(app, "audio");
            true
        }
        4 | 5 => {
            let mut list = audio::endpoints(id == 5);
            let order = &s.cycle[id - 4];
            if !order.is_empty() {
                list.retain(|d| order.contains(&d.id));
                list.sort_by_key(|d| order.iter().position(|v| v == &d.id));
            }
            if list.len() < 2 {
                false
            } else {
                let i = list
                    .iter()
                    .position(|d| d.selected)
                    .map_or(0, |i| (i + 1) % list.len());
                audio::choose_endpoint(&list[i].id)
            }
        }
        6 | 7 => s.shortcuts.get(&format!("device{id}")).is_some_and(|d| {
            if id == 6 {
                audio::mute_endpoint(d)
            } else {
                audio::choose_endpoint(d)
            }
        }),
        _ => false,
    };
    if !ok {
        crate::shell_tray::notify(app, "BatteryHub", "音频设备不可用")
    } else if id == 1 || id == 2 {
        let muted = if id == 1 {
            audio::mic_muted()
        } else {
            audio::sessions().first().map(|s| s.muted)
        };
        crate::shell_tray::notify(
            app,
            if id == 1 { "麦克风" } else { "系统音量" },
            if muted == Some(true) {
                "已静音"
            } else {
                "已取消静音"
            },
        );
    }
}

/// Keep a message-only controller independent of the WebViews so --quit,
/// hotkeys and device-arrival events continue while the dashboard is hidden.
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
        if !demo {
            bind(&app, window)
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                EXIT => {
                    tray_action(&app, "exit");
                    break;
                }
                ACTIVATE => tray_action(&app, if msg.wParam == 1 { "history" } else { "open" }),
                REFRESH => tray_action(&app, "refresh"),
                REBIND if !demo => bind(&app, window),
                WM_HOTKEY if !demo => hotkey(&app, msg.wParam),
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        DestroyWindow(window);
    });
}
