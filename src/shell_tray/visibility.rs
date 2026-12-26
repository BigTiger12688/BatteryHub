//! Opt-in promotion of BatteryHub's own notification icons in Explorer.
//! The Windows 11 preference store is optional. Public tray APIs alone do
//! not guarantee a visible icon. Never edit a global Explorer preference,
//! infer ownership from a file name, or restart Explorer.
use super::{AppHandle, Bounds, slots, window_bounds};
use std::{
    cell::Cell,
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::{
        Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};
use tauri::Emitter;
use windows::{
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath},
    },
    core::GUID,
};
use windows_sys::{
    Win32::{
        Foundation::{HWND, RECT},
        UI::{
            Shell::{NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect},
            WindowsAndMessaging::{FindWindowExW, FindWindowW, GetWindowThreadProcessId},
        },
    },
    core::w,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
};

const STORE: &str = r"Control Panel\NotifyIconSettings";
const VALUE: &str = "IsPromoted";
const OFF: u8 = 0;
const PENDING: u8 = 1;
const READY: u8 = 2;
const UNAVAILABLE: u8 = 3;
static STATUS: AtomicU8 = AtomicU8::new(OFF);
static REQUEST: AtomicU64 = AtomicU64::new(0);
static CHANGED: Mutex<Vec<Change>> = Mutex::new(Vec::new());

struct Change {
    key: String,
    uid: u32,
    before: Option<u32>,
}

thread_local! {
    static LAST: Cell<(bool,usize)> = const { Cell::new((false,0)) };
}

pub(crate) fn status() -> &'static str {
    match STATUS.load(Ordering::Acquire) {
        READY => "ready",
        PENDING => "pending",
        UNAVAILABLE => "unavailable",
        _ => "off",
    }
}

pub(super) fn shell() -> HWND {
    // SAFETY: lookup only, no user input or window contents.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), null_mut()) }
}

// Installed applications often have a known-folder GUID in place of
// Program Files or LocalAppData. Only accept an exact, expanded path.
fn expand(path: &str) -> Option<PathBuf> {
    let Some(raw) = path.strip_prefix('{') else {
        return Some(PathBuf::from(path.strip_prefix(r"\\?\").unwrap_or(path)));
    };
    let (folder, rest) = raw.split_once("}\\")?;
    let id = GUID::try_from(folder).ok()?;
    if rest.starts_with(['\\', '/']) || rest.contains(':') || rest.split('\\').any(|s| s == "..") {
        return None;
    }
    // SAFETY: the shell allocates a UTF-16 string; copy before freeing it.
    unsafe {
        let p = SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let root = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        Some(PathBuf::from(root.ok()?).join(rest))
    }
}

fn matches_exe(raw: &str, exe: &Path) -> bool {
    let Some(file) = exe.file_name().and_then(|f| f.to_str()) else {
        return false;
    };
    if !raw
        .rsplit('\\')
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case(file))
    {
        return false;
    }
    let Some(candidate) = expand(raw) else {
        return false;
    };
    let Some(actual) = exe.to_str() else {
        return false;
    };
    let actual = actual.strip_prefix(r"\\?\").unwrap_or(actual);
    candidate
        .to_str()
        .is_some_and(|s| s.to_lowercase() == actual.to_lowercase())
}

fn ours(key: &RegKey, exe: &Path, uid: u32) -> bool {
    key.get_value::<u32, _>("UID").ok() == Some(uid)
        && key
            .get_value::<String, _>("ExecutablePath")
            .is_ok_and(|s| matches_exe(&s, exe))
}

// Verify the shell ID belongs to a registered tray-icon window of THIS
// process. A stale entry of another build must not qualify.
fn registered(uid: u32) -> bool {
    // SAFETY: each matching HWND is checked against the process id. The
    // documented identifier and output RECT are call-local storage.
    unsafe {
        let mut hwnd = null_mut();
        loop {
            hwnd = FindWindowExW(null_mut(), hwnd, w!("tray_icon_app"), null_mut());
            if hwnd.is_null() {
                return false;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != std::process::id() {
                continue;
            }
            let id = NOTIFYICONIDENTIFIER {
                cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: uid,
                ..Default::default()
            };
            if Shell_NotifyIconGetRect(&id, &mut RECT::default()) >= 0 {
                return true;
            }
        }
    }
}

fn preference(key: &RegKey) -> io::Result<Option<u32>> {
    match key.get_value::<u32, _>(VALUE) {
        Ok(v @ 0..=1) => Ok(Some(v)),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn promote(ticket: u64) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(STORE) else {
        return false;
    };
    let mut found = false;
    for name in root.enum_keys().flatten() {
        if REQUEST.load(Ordering::Acquire) != ticket {
            return false;
        }
        if name.parse::<u64>().is_err() {
            continue;
        }
        let Ok(entry) = root.open_subkey_with_flags(&name, KEY_QUERY_VALUE) else {
            continue;
        };
        let Ok(raw) = entry.get_value::<String, _>("ExecutablePath") else {
            continue;
        };
        if !matches_exe(&raw, &exe) {
            continue;
        }
        let Ok(uid) = entry.get_value::<u32, _>("UID") else {
            continue;
        };
        if !registered(uid) {
            continue;
        }
        if matches!(preference(&entry), Ok(Some(1))) {
            found = true;
            continue;
        }
        let Ok(key) = root.open_subkey_with_flags(&name, KEY_QUERY_VALUE | KEY_SET_VALUE) else {
            continue;
        };
        let mut changes = CHANGED.lock().unwrap_or_else(|e| e.into_inner());
        if REQUEST.load(Ordering::Acquire) != ticket {
            return false;
        }
        if !ours(&key, &exe, uid) {
            continue;
        }
        let Ok(before) = preference(&key) else {
            continue;
        };
        if before != Some(1) {
            if key.set_value(VALUE, &1u32).is_err() {
                continue;
            }
            if !changes.iter().any(|c| c.key == name && c.uid == uid) {
                changes.push(Change {
                    key: name,
                    uid,
                    before,
                });
            }
        }
        found = true;
    }
    found
}

fn restore(ticket: u64) {
    let mut changes = CHANGED.lock().unwrap_or_else(|e| e.into_inner());
    if changes.is_empty() || REQUEST.load(Ordering::Acquire) != ticket {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Ok(root) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(STORE) else {
        return;
    };
    changes.retain(|c| {
        let Ok(key) = root.open_subkey_with_flags(&c.key, KEY_QUERY_VALUE | KEY_SET_VALUE) else {
            return true;
        };
        // A subsequent choice in Windows settings always takes precedence.
        if !ours(&key, &exe, c.uid) || !matches!(preference(&key), Ok(Some(1))) {
            return false;
        }
        match c.before {
            Some(value) => key.set_value(VALUE, &value),
            None => key.delete_value(VALUE),
        }
        .is_err()
    });
}

fn distinct_positions(app: &AppHandle, ids: &[String]) -> bool {
    let Some(host) = window_bounds(shell()) else {
        return false;
    };
    let mut centers = BTreeSet::new();
    !ids.is_empty()
        && ids.iter().all(|id| {
            let Some(rect) = app.tray_by_id(id).and_then(|t| t.rect().ok().flatten()) else {
                return false;
            };
            let pt = Bounds::tray(rect).center();
            host.contains(pt) && centers.insert((pt.x, pt.y))
        })
}

// Called after registration, on mode changes and when Explorer is replaced.
// No registry scans or waits on the UI thread or on ordinary meter updates.
pub(super) fn sync(app: &AppHandle, enable: bool, changed: bool) {
    let plan = (enable, if enable { shell() as usize } else { 0 });
    if LAST.replace(plan) == plan && (!enable || !changed) {
        return;
    }
    let ticket = REQUEST.fetch_add(1, Ordering::AcqRel) + 1;
    if !enable {
        STATUS.store(OFF, Ordering::Release);
        tauri::async_runtime::spawn_blocking(move || restore(ticket));
        return;
    }
    STATUS.store(PENDING, Ordering::Release);
    let app = app.clone();
    let icons = slots::icon_ids();
    tauri::async_runtime::spawn(async move {
        let mut success = false;
        for delay in [100, 350, 900, 1800] {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            if REQUEST.load(Ordering::Acquire) != ticket {
                return;
            }
            if tauri::async_runtime::spawn_blocking(move || promote(ticket))
                .await
                .unwrap_or(false)
            {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if REQUEST.load(Ordering::Acquire) != ticket {
                    return;
                }
                if distinct_positions(&app, &icons) {
                    success = true;
                    break;
                }
            }
        }
        if REQUEST.load(Ordering::Acquire) == ticket {
            STATUS.store(if success { READY } else { UNAVAILABLE }, Ordering::Release);
            let _ = app.emit("changed", ());
        }
    });
}

pub(crate) fn shutdown() {
    let ticket = REQUEST.fetch_add(1, Ordering::AcqRel) + 1;
    restore(ticket);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_install_paths_are_eligible() {
        let path = Path::new(r"C:\Local Apps\BatteryHub.exe");
        assert!(matches_exe(r"c:\LOCAL Apps\batteryhub.exe", path));
        assert!(matches_exe(r"\\?\C:\Local Apps\BatteryHub.exe", path));
        for foreign in [
            r"C:\Other\BatteryHub.exe",
            r"D:\Local Apps\BatteryHub.exe",
            r"C:\Local Apps\BatteryHub.exe.bak",
            r"BatteryHub.exe",
            r"{bad}\BatteryHub.exe",
            r"{6D809377-6AF0-444B-8957-A3773F02200E}\..\BatteryHub.exe",
        ] {
            assert!(!matches_exe(foreign, path), "{foreign}");
        }
    }

    #[test]
    fn resolves_shell_program_files_without_touching_the_store() {
        let raw = r"{6D809377-6AF0-444B-8957-A3773F02200E}\Vendor\BatteryHub.exe";
        if let Some(folder) = std::env::var_os("ProgramW6432") {
            let exe = PathBuf::from(folder).join(r"Vendor\BatteryHub.exe");
            assert!(matches_exe(raw, &exe));
        }
    }
}
