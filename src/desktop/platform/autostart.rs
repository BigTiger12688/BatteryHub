//! Only our own registered task or Run value is writable. Windows owns StartupApproved.
use crate::desktop::login::{self, Action};
use std::{io, path::Path, sync::Mutex};
use windows::{
    Win32::{
        Foundation::{PROPERTYKEY, RPC_E_CHANGED_MODE},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{IShellItem2, SHCreateItemFromParsingName},
    },
    core::{GUID, HSTRING},
};
use windows_sys::Win32::UI::Shell::{CSIDL_COMMON_STARTUP, CSIDL_STARTUP, SHGetFolderPathW};
use winreg::{RegKey, RegValue, enums::*, types::FromRegValue};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const NAME: &str = "BatteryHub";
fn name_for_run() -> &'static str {
    let legacy = "BatteryHubRust";
    if let Ok(run) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN)
        && run.get_raw_value(NAME).is_err()
        && run.get_raw_value(legacy).is_ok()
    {
        legacy
    } else {
        NAME
    }
}
pub(in crate::desktop) fn migration_locked(old: &str, new: &str) -> bool {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    // Also check the current name on a legacy install. A disabled entry
    // must never be brought back through a different mechanism.
    !approved(&root, "Run", NAME).unwrap_or(false) || setup_locked(old) || setup_locked(new)
}
pub(in crate::desktop) fn setup_locked(exe: &str) -> bool {
    let name = name_for_run();
    !approved(&RegKey::predef(HKEY_CURRENT_USER), "Run", name).unwrap_or(false)
        || other_run(exe).unwrap_or(true)
        || shortcut(exe)
}
type Status = (&'static str, String);
static STATUS: Mutex<Option<Status>> = Mutex::new(None);

fn optional<T>(value: io::Result<T>) -> io::Result<Option<T>> {
    match value {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        other => other.map(Some),
    }
}

// Windows stores a DWORD state and a FILETIME. Do not assume an unfamiliar
// value or a damaged record grants permission to start.
fn approval(value: Option<&RegValue>) -> Option<bool> {
    let Some(value) = value else {
        return Some(true);
    };
    if value.vtype != REG_BINARY || value.bytes.len() != 12 {
        return None;
    }
    match u32::from_le_bytes(value.bytes[..4].try_into().ok()?) {
        2 | 6 => Some(true),
        3 | 7 => Some(false),
        _ => None,
    }
}

fn approved(root: &RegKey, group: &str, name: &str) -> io::Result<bool> {
    let value = optional(
        root.open_subkey(format!(r"{APPROVED}\{group}"))
            .and_then(|key| key.get_raw_value(name)),
    )?;
    approval(value.as_ref()).ok_or_else(|| io::Error::other("无法识别 Windows 启动应用状态"))
}

fn split_command(command: &str) -> Option<(&str, &str)> {
    let command = command.trim();
    if command.contains('\0') {
        return None;
    }
    if let Some(quoted) = command.strip_prefix('"') {
        let (target, args) = quoted.split_once('"')?;
        if !args.is_empty() && !args.starts_with(char::is_whitespace) {
            return None;
        }
        Some((target, args.trim()))
    } else {
        let (target, args) = command
            .split_once(char::is_whitespace)
            .unwrap_or((command, ""));
        Some((target, args.trim()))
    }
}

pub(in crate::desktop) fn same_path(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.trim_start_matches(r"\\?\")
            .replace('/', r"\")
            .to_lowercase()
    };
    norm(a) == norm(b)
}

fn own_status(
    command: Option<&str>,
    exe: &str,
    enabled: bool,
    missing: impl FnOnce(&Path) -> bool,
) -> &'static str {
    let Some(command) = command else {
        return if enabled { "off" } else { "disabled" };
    };
    let Some((target, args)) = split_command(command) else {
        return "unknown";
    };
    if args != "--tray" {
        return "unknown";
    }
    if same_path(target, exe) {
        return if enabled { "on" } else { "disabled" };
    }
    let path = Path::new(target);
    if path.is_absolute()
        && !target.starts_with(r"\\")
        && path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("BatteryHub.exe"))
        && missing(path)
    {
        return if enabled { "stale" } else { "disabled" };
    }
    "unknown"
}

fn command(value: &RegValue) -> Option<String> {
    if !matches!(value.vtype, REG_SZ | REG_EXPAND_SZ) || !value.bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut s = String::from_reg_value(value).ok()?;
    if value.vtype == REG_EXPAND_SZ {
        // Only expand named variables, never pass the command to a shell.
        let mut parts = s.split('%');
        let mut expanded = parts.next()?.to_owned();
        while let Some(name) = parts.next() {
            expanded.push_str(&std::env::var(name).ok()?);
            expanded.push_str(parts.next()?);
        }
        s = expanded;
    }
    Some(s)
}

fn other_run(exe: &str) -> io::Result<bool> {
    let owned = name_for_run();
    for (hive, view, group) in [
        (HKEY_CURRENT_USER, 0, "Run"),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "Run"),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "Run32"),
    ] {
        let root = RegKey::predef(hive);
        let Some(key) = optional(root.open_subkey_with_flags(RUN, KEY_QUERY_VALUE | view))? else {
            continue;
        };
        for entry in key.enum_values() {
            let (name, value) = entry?;
            if hive == HKEY_CURRENT_USER && name.eq_ignore_ascii_case(owned) {
                continue;
            }
            if let Some(cmd) = command(&value)
                && let Some((target, _)) = split_command(&cmd)
                && same_path(target, exe)
                && approved(&root, group, &name)?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub(in crate::desktop) fn shortcut_target(path: &Path) -> Option<String> {
    // PKEY_Link_TargetParsingPath. Read the shell property without launching
    // the shortcut or asking the shell to search for a moved target.
    const TARGET: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25),
        pid: 2,
    };
    // SAFETY: called in an initialized apartment. GetString allocates one
    // task string which is copied and then released on this thread.
    unsafe {
        let item: IShellItem2 =
            SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let raw = item.GetString(&TARGET).ok()?;
        let result = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        result
    }
}

fn shortcut(exe: &str) -> bool {
    // SAFETY: reuse an existing apartment or balance our own initialization.
    let status = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    if status.is_err() && status != RPC_E_CHANGED_MODE {
        return false;
    }
    let found = [
        (CSIDL_STARTUP, HKEY_CURRENT_USER),
        (CSIDL_COMMON_STARTUP, HKEY_LOCAL_MACHINE),
    ]
    .into_iter()
    .any(|(folder, hive)| {
        let mut buf = [0u16; 260];
        // SAFETY: the API requires a writable MAX_PATH buffer.
        if unsafe {
            SHGetFolderPathW(
                std::ptr::null_mut(),
                folder as i32,
                std::ptr::null_mut(),
                0,
                buf.as_mut_ptr(),
            )
        } != 0
        {
            return false;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let Ok(entries) = std::fs::read_dir(String::from_utf16_lossy(&buf[..end])) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let path = entry.path();
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
                && shortcut_target(&path).is_some_and(|p| same_path(&p, exe))
                && approved(
                    &RegKey::predef(hive),
                    "StartupFolder",
                    &entry.file_name().to_string_lossy(),
                )
                .unwrap_or(false)
        })
    });
    if status.is_ok() {
        // SAFETY: this thread successfully called CoInitializeEx above.
        unsafe { CoUninitialize() }
    }
    found
}

fn own_value() -> io::Result<Option<RegValue<'static>>> {
    optional(
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(RUN)
            .and_then(|key| key.get_raw_value(name_for_run())),
    )
}

// A different copy may own the logon task. Inspect its fixed per-user
// target even in portable builds, without granting them registration rights.
fn classify(
    task: &'static str,
    installed: bool,
    own: &'static str,
    external: bool,
) -> &'static str {
    let run = matches!(own, "on" | "other");
    if external {
        return "external";
    }
    if task == "on" && run {
        return "duplicate";
    }
    if task == "on" && matches!(own, "unknown" | "disabled") {
        // The task is enabled but a separate Run entry is not ours to edit.
        return "external";
    }
    match task {
        "on" if installed => "on",
        "on" => "other",
        "disabled" if !run => "disabled",
        "broken" if !run => "broken",
        "off" | "disabled" | "broken" => own,
        _ => "unknown",
    }
}

fn inspect(exe: &str, value: Option<&RegValue>) -> io::Result<Status> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let cmd = value
        .map(|v| command(v).ok_or_else(|| io::Error::other("无法识别启动项")))
        .transpose()?;
    let approved_run = approved(&user, "Run", name_for_run())?;
    let mut own = own_status(cmd.as_deref(), exe, approved_run, |p| {
        matches!(p.try_exists(), Ok(false))
    });
    let mut path = String::new();
    if let Some((target, "--tray")) = cmd.as_deref().and_then(split_command) {
        let p = Path::new(target);
        if p.is_absolute()
            && !target.starts_with(r"\\")
            && p.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("BatteryHub.exe"))
        {
            path = target.to_owned();
            if own == "unknown" && p.is_file() {
                own = if approved_run { "other" } else { "disabled" };
            }
        }
    }
    let target = login::installed_target()?;
    let registered = target
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid login path"))?;
    let installed = same_path(registered, exe);
    let mut task = login::task(Action::Status)?;
    if task == "on" && !target.is_file() {
        task = "broken";
    }
    let external = other_run(exe)?
        || shortcut(exe)
        || (!installed && (other_run(registered)? || shortcut(registered)));
    let status = classify(task, installed, own, external);
    if status == "duplicate" {
        path = format!("{registered} · {path}");
    } else if task == "on" || status == "broken" {
        path = registered.to_owned();
    }
    Ok((status, path))
}

fn executable() -> io::Result<String> {
    std::env::current_exe()?
        .into_os_string()
        .into_string()
        .map_err(|_| io::Error::other("无法识别程序路径"))
}

pub(in crate::desktop) fn startup_status() -> &'static str {
    let mut cache = STATUS.lock().unwrap_or_else(|p| p.into_inner());
    cache
        .get_or_insert_with(|| {
            executable()
                .and_then(|exe| inspect(&exe, own_value()?.as_ref()))
                .unwrap_or(("unknown", String::new()))
        })
        .0
}
pub(in crate::desktop) fn startup_path() -> Option<String> {
    STATUS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|(_, p)| p.clone())
        .filter(|s| !s.is_empty())
}

// Explicit, confirmed switch. Retain the old entry until the new one
// exists. Never overwrite an unknown Run value or an OS-disabled entry.
pub(in crate::desktop) fn switch_to_current(expected: &str, previous: &str) -> io::Result<()> {
    refresh_startup();
    let exe = executable()?;
    let old = own_value()?;
    let (status, path) = inspect(&exe, old.as_ref())?;
    let changed = || io::Error::other("启动项已更改，请刷新后重试");
    if !matches!(status, "other" | "duplicate") || expected != status || path != previous {
        return Err(changed());
    }
    let name = name_for_run();
    let root = RegKey::predef(HKEY_CURRENT_USER);
    if !approved(&root, "Run", name)? {
        return Err(changed());
    }
    let (key, _) = root.create_subkey(RUN)?;
    let task = login::task(Action::Status)?;
    let owned = old.as_ref().and_then(command).is_some_and(|s| {
        split_command(&s).is_some_and(|(p, args)| {
            args == "--tray"
                && Path::new(p).is_absolute()
                && Path::new(p)
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("BatteryHub.exe"))
                && !p.starts_with(r"\\")
        })
    });
    if old.is_some() && !owned
        || optional(key.get_raw_value(name))? != old
        || !matches!(task, "on" | "off")
    {
        return Err(changed());
    }
    if login::installed()? {
        if !owned || (task == "off" && login::task(Action::Create)? != "on") {
            return Err(changed());
        }
        let remove = || {
            if optional(key.get_raw_value(name))? != old {
                return Err(changed());
            }
            key.delete_value(name)
        };
        if let Err(e) = remove() {
            if task == "off" {
                login::task(Action::Remove)?;
            }
            return Err(e);
        }
    } else {
        let cmd = format!("\"{exe}\" --tray");
        if cmd.encode_utf16().count() > 260 {
            return Err(io::Error::other("程序路径过长，无法设置开机启动"));
        }
        key.set_value(name, &cmd)?;
        if task == "on"
            && let Err(e) = login::task(Action::Remove)
        {
            if key.get_value::<String, _>(name).ok().as_ref() == Some(&cmd) {
                if let Some(v) = old {
                    key.set_raw_value(name, &v)?;
                } else {
                    key.delete_value(name)?;
                }
            }
            return Err(e);
        }
    }
    Ok(())
}
pub(in crate::desktop) fn refresh_startup() {
    *STATUS.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

pub(in crate::desktop) fn set_startup(enabled: bool) -> io::Result<()> {
    refresh_startup();
    let exe = executable()?;
    let old = own_value()?;
    let name = name_for_run();
    match (inspect(&exe, old.as_ref())?.0, enabled) {
        ("on", true) | ("off", false) => return Ok(()),
        ("off" | "stale", true) | ("on" | "stale", false) => {}
        _ => return Err(io::Error::other("请在 Windows 启动应用中管理此项")),
    }
    let cmd = format!("\"{exe}\" --tray");
    if enabled && cmd.encode_utf16().count() > 260 {
        return Err(io::Error::other("程序路径过长，无法设置开机启动"));
    }
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if optional(key.get_raw_value(name))? != old {
        return Err(io::Error::other("启动项已更改，请刷新后重试"));
    }
    if login::installed()? {
        let owned = old
            .as_ref()
            .and_then(command)
            .is_some_and(|s| own_status(Some(&s), &exe, true, |_| false) == "on");
        if enabled {
            if login::task(Action::Enable)? != "on" {
                return Err(io::Error::other("BatteryHub login task is disabled"));
            }
            if owned && let Err(e) = key.delete_value(name) {
                let _ = login::task(Action::Remove);
                return Err(e);
            }
        } else {
            login::task(Action::Remove)?;
            if owned {
                key.delete_value(name)?
            }
        }
    } else if enabled {
        key.set_value(name, &cmd)?
    } else {
        key.delete_value(name)?
    }
    refresh_startup();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXE: &str = r"C:\Program Files\BatteryHub\BatteryHub.exe";

    #[test]
    fn portable_copies_see_registered_tasks_and_run_collisions() {
        for (task, installed, run, expected) in [
            ("on", false, "off", "other"),
            ("on", true, "off", "on"),
            ("disabled", false, "off", "disabled"),
            ("broken", true, "off", "broken"),
            ("on", true, "other", "duplicate"),
            ("on", false, "on", "duplicate"),
            ("off", false, "other", "other"),
            ("off", false, "off", "off"),
        ] {
            assert_eq!(classify(task, installed, run, false), expected);
        }
        assert_eq!(classify("off", false, "off", true), "external");
    }

    #[test]
    #[ignore = "Reads the current Windows user's startup entries"]
    fn live_startup_inspection() {
        refresh_startup();
        let state = startup_status();
        println!(
            "startup={state}, target matches installation={}",
            startup_path().is_some_and(|p| Path::new(&p) == login::installed_target().unwrap())
        );
        assert_ne!(state, "unknown");
    }

    #[test]
    fn own_command_requires_exact_target_and_tray_argument() {
        let cmd = r#""c:\Program Files\BatteryHub\BATTERYHUB.exe" --tray"#;
        assert_eq!(own_status(Some(cmd), EXE, true, |_| false), "on");
        assert_eq!(own_status(Some(cmd), EXE, false, |_| false), "disabled");
        assert_eq!(own_status(None, EXE, true, |_| false), "off");
        for other in [
            r#""C:\Program Files\BatteryHub\BatteryHub.exe" --tray --quit"#,
            r#""C:\Program Files\BatteryHub\BatteryHub.exe"--tray"#,
            r#"C:\Program Files\BatteryHub\BatteryHub.exe --tray"#,
            r#""C:\other.exe" --tray"#,
            r#""C:\old\BatteryHub.exe" --tray"#,
        ] {
            assert_eq!(own_status(Some(other), EXE, true, |_| false), "unknown");
        }
    }

    #[test]
    fn stale_requires_missing_batteryhub_executable() {
        let missing = |_: &Path| true;
        assert_eq!(
            own_status(
                Some(r#""D:\old\BatteryHub.exe" --tray"#),
                EXE,
                true,
                missing
            ),
            "stale"
        );
        assert_eq!(
            own_status(Some(r#""D:\old\other.exe" --tray"#), EXE, true, missing),
            "unknown"
        );
        assert_eq!(
            own_status(
                Some(r#""D:\old\BatteryHub.exe" --quit"#),
                EXE,
                true,
                missing
            ),
            "unknown"
        );
    }

    #[test]
    fn approval_is_read_only_and_rejects_malformed_states() {
        let state = |n, len| {
            let mut bytes = vec![0; len];
            bytes[0] = n;
            approval(Some(&RegValue {
                vtype: REG_BINARY,
                bytes: bytes.into(),
            }))
        };
        assert_eq!(approval(None), Some(true));
        for n in [2, 6] {
            assert_eq!(state(n, 12), Some(true));
        }
        for n in [3, 7] {
            assert_eq!(state(n, 12), Some(false));
        }
        assert_eq!(state(2, 4), None);
        assert_eq!(state(99, 12), None);
    }
}
