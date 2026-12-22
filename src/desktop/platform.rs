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
pub(super) mod autostart;
pub(super) mod elevation;
pub(super) use autostart::{refresh_startup, set_startup, startup_status};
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
    let title = format!(
        "[Profile] {} · {} · {}:{}",
        profile["name"].as_str().unwrap().trim(),
        transport,
        source["vid"].as_str().unwrap(),
        source["pid"].as_str().unwrap()
    );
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
    open_page("mailto:12688@88.com")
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

pub(super) fn active(demo: bool, background: bool, history: bool) -> bool {
    unsafe {
        let wnd = FindWindowW(wide(class(demo)).as_ptr(), null());
        if wnd.is_null() {
            return false;
        }
        let sent = PostMessageW(
            wnd,
            if background { REFRESH } else { ACTIVATE },
            usize::from(history),
            0,
        );
        background || sent != 0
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
        // A normal shortcut and the per-user uninstaller must still be
        // able to show or close the elevated instance. Neither message
        // accepts a path, a command, or a pointer from the sender.
        if !demo && elevation::is_admin() {
            for id in [ACTIVATE, EXIT] {
                ChangeWindowMessageFilterEx(window, id, MSGFLT_ALLOW, null_mut());
            }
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
