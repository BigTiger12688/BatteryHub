//! Separate installation webview. No monitor, elevation, device or AI commands.
use super::*;
use batteryhub::localize;
use std::{
    os::windows::{
        io::{FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{self, Command},
    sync::Arc,
};
use windows::Win32::{System::Com::*, UI::Shell::*};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{Diagnostics::ToolHelp::*, Threading::*},
};

struct Setup {
    package: Option<PathBuf>,
    directory: String,
    flags: [u8; 4],
    busy: AtomicBool,
    installed: Mutex<Option<PathBuf>>,
    code: Arc<std::sync::atomic::AtomicU8>,
}
fn parent_image() -> Option<PathBuf> {
    // SAFETY: process snapshot and parent query handles are closed by OwnedHandle.
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let _snapshot = OwnedHandle::from_raw_handle(handle);
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(handle, &mut e);
        while ok != 0 {
            if e.th32ProcessID == process::id() {
                let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ParentProcessID);
                if p.is_null() {
                    return None;
                }
                let _parent = OwnedHandle::from_raw_handle(p);
                let mut buf = vec![0u16; 32768];
                let mut n = buf.len() as u32;
                if QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n) == 0 {
                    return None;
                }
                return Some(PathBuf::from(String::from_utf16(&buf[..n as usize]).ok()?));
            }
            ok = Process32NextW(handle, &mut e);
        }
    }
    None
}

fn valid_path(dir: &str) -> bool {
    let b = dir.as_bytes();
    b.len() > 3
        && b[0].is_ascii_alphabetic()
        && b.get(1..3) == Some(b":\\")
        && dir.encode_utf16().count() <= 220
        && dir[3..].split('\\').all(|part| {
            !part.is_empty()
                && !part.ends_with([' ', '.'])
                && !part.contains(['<', '>', ':', '"', '/', '|', '?', '*'])
                && !part.chars().any(char::is_control)
        })
}

#[tauri::command]
fn setup_state(state: State<'_, Setup>) -> Value {
    let [desktop, menu, startup, existing] = state.flags;
    let exe = Path::new(&state.directory).join("BatteryHub.exe");
    let managed = startup == b'2' || platform::autostart::setup_locked(&exe.to_string_lossy());
    let languages = localize::builtin_languages();
    let preference = Settings::load_current()
        .language
        .as_deref()
        .and_then(|tag| localize::supported(tag, languages));
    let system = localize::system();
    let system_labels: std::collections::BTreeMap<_, _> = languages
        .iter()
        .map(|(code, _)| (*code, localize::translate(code, "跟随系统", "System")))
        .collect();
    let fresh = state.package.is_some() && existing == b'0';
    json!({
        "remove": state.package.is_none(),
        "retry": existing == b'2',
        "directory": state.directory,
        "desktop": fresh || desktop == b'1',
        "menu": fresh || menu == b'1',
        "startup": (fresh || startup == b'1') && !managed,
        "managed": managed,
        "existing": existing == b'1',
        "version": env!("CARGO_PKG_VERSION"),
        "preference": preference,
        "systemLocale": system,
        "systemLabels": system_labels,
        "languages": languages,
    })
}

#[tauri::command]
fn setup_folder(window: tauri::WebviewWindow) -> Option<String> {
    let owner = window.hwnd().ok()?;
    // SAFETY: Tauri's main UI thread already owns a COM apartment. The shell
    // allocates the file system path, copied and released before returning.
    unsafe {
        let picker: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        picker
            .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)
            .ok()?;
        picker
            .Show(Some(windows::Win32::Foundation::HWND(owner.0)))
            .ok()?;
        let path = picker
            .GetResult()
            .ok()?
            .GetDisplayName(SIGDN_FILESYSPATH)
            .ok()?;
        let result = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        let mut dir = PathBuf::from(result?);
        if !dir
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("BatteryHub"))
        {
            dir.push("BatteryHub");
        }
        dir.into_os_string().into_string().ok()
    }
}

#[tauri::command]
async fn setup_apply(
    state: State<'_, Setup>,
    directory: String,
    desktop: bool,
    menu: bool,
    startup: bool,
    language: Option<String>,
) -> Result<bool, &'static str> {
    if let Some(tag) = language.as_deref()
        && tag != "system"
        && !localize::builtin_languages()
            .iter()
            .any(|(code, _)| *code == tag)
    {
        return Err("invalid");
    }
    let package = state.package.clone().ok_or("failed")?;
    if !valid_path(&directory)
        || (directory != state.directory
            && !Path::new(&directory)
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("BatteryHub")))
    {
        return Err("invalid");
    }
    if state.busy.swap(true, Ordering::SeqCst) {
        return Err("failed");
    }
    let flags = state.flags;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(&directory);
        let app = path.join("BatteryHub.exe");
        // The installer checks for collisions with its own payload before
        // writing. A shared parent or an unrelated subfolder is fine.
        let login = if flags[2] == b'2' || platform::autostart::setup_locked(&app.to_string_lossy())
        {
            flags[2] - b'0'
        } else {
            startup as u8
        };
        // NSIS requires /D to be the final unquoted argument. Command invokes
        // the verified bootstrap directly and never uses a shell.
        let status = Command::new(package)
            .arg("/S")
            .arg(format!("/BH={}{}{}", desktop as u8, menu as u8, login))
            .raw_arg(format!("/D={directory}"))
            .status()
            .map_err(|_| "failed")?;
        if status.code() == Some(13) {
            return Err("invalid");
        }
        if status.success() && app.is_file() && path.join("Uninstall-BatteryHub.exe").is_file() {
            // An untouched wizard must not pin automatic mode or replace a
            // language changed in the running app while this window was open.
            let saved = language.as_deref().is_none_or(|tag| {
                Settings::save_language(&data_dir(), (tag != "system").then_some(tag)).is_ok()
            });
            Ok((app, saved))
        } else {
            Err("failed")
        }
    })
    .await
    .unwrap_or(Err("failed"));
    state.busy.store(false, Ordering::SeqCst);
    let (app, saved) = result?;
    *state.installed.lock().map_err(|_| "failed")? = Some(app);
    state.code.store(0, Ordering::SeqCst);
    Ok(saved)
}

#[tauri::command]
fn setup_finish(
    state: State<'_, Setup>,
    app: AppHandle,
    launch: bool,
    purge: bool,
) -> Result<(), &'static str> {
    if state.package.is_none() {
        state
            .code
            .store(if purge { 43 } else { 42 }, Ordering::SeqCst);
    } else if launch {
        let installed = state
            .installed
            .lock()
            .map_err(|_| "failed")?
            .clone()
            .ok_or("failed")?;
        Command::new(installed).spawn().map_err(|_| "failed")?;
    }
    app.exit(0);
    Ok(())
}

pub(crate) fn run(args: &[String]) -> Option<u8> {
    let (package, directory, flags) = match args {
        [mode, path, dir, options] if mode == "--setup-ui" => {
            let package = parent_image()?;
            if !package.as_os_str().eq_ignore_ascii_case(path)
                || !options.bytes().all(|v| b"012".contains(&v))
            {
                return None;
            }
            (
                Some(package),
                dir.clone(),
                options.as_bytes().try_into().ok()?,
            )
        }
        [mode, dir, retry] if mode == "--remove-ui" && retry == "retry" => {
            (None, dir.clone(), *b"0002")
        }
        [mode, dir] if mode == "--remove-ui" => (None, dir.clone(), *b"0000"),
        _ => return None,
    };
    let code = Arc::new(std::sync::atomic::AtomicU8::new(2));
    let remove = package.is_none();
    let state = Setup {
        package,
        directory,
        flags,
        code: code.clone(),
        busy: AtomicBool::new(false),
        installed: Mutex::new(None),
    };
    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            setup_state,
            setup_folder,
            setup_apply,
            setup_finish
        ])
        .setup(move |app| {
            let win = WebviewWindowBuilder::new(app, "setup", WebviewUrl::App("setup.html".into()))
                .title("BatteryHub")
                .decorations(false)
                .shadow(true)
                .resizable(false)
                .inner_size(580., if remove { 432. } else { 552. })
                .prevent_overflow()
                .center()
                .theme(Some(tauri::Theme::Light))
                .build()?;
            platform::style_frame(&win);
            let _ = display::fit(&win);
            Ok(())
        })
        .on_window_event(|win, event| {
            if matches!(
                event,
                tauri::WindowEvent::ScaleFactorChanged { .. } | tauri::WindowEvent::Moved(_)
            ) {
                display::refit(win);
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && win.state::<Setup>().busy.load(Ordering::SeqCst)
            {
                api.prevent_close()
            }
        })
        .build(tauri::generate_context!())
        .ok()?
        .run_return(|_, _| {});
    Some(code.load(Ordering::SeqCst))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_and_wizard_agree_after_each_installer_selection() {
        let dir = std::env::temp_dir().join(format!(
            "batteryhub-setup-language-{}-{}",
            process::id(),
            Utc::now().timestamp_micros()
        ));
        for &(code, _) in localize::builtin_languages() {
            Settings::save_language(&dir, Some(code)).unwrap();
            let file = std::fs::read(dir.join("settings.json")).unwrap();
            let settings: Settings = serde_json::from_slice(&file).unwrap();
            assert_eq!(language(&settings), code);
            assert_eq!(
                localize::supported(
                    settings.language.as_ref().unwrap(),
                    localize::builtin_languages()
                ),
                Some(code)
            );
        }
        Settings::save_language(&dir, None).unwrap();
        let file = std::fs::read(dir.join("settings.json")).unwrap();
        let settings: Settings = serde_json::from_slice(&file).unwrap();
        assert_eq!(language(&settings), localize::system());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn wizard_covers_all_builtin_languages() {
        let dictionary = include_str!("../../frontend/src/setup-languages.tsv");
        let mut locales = std::collections::BTreeSet::new();
        for line in dictionary.lines() {
            let parts: Vec<_> = line.split('\t').collect();
            assert_eq!(parts.len(), 24);
            assert!(parts.iter().all(|x| !x.trim().is_empty()));
            assert!(locales.insert(parts[0]));
        }
        assert_eq!(locales.len(), 26);
        for (code, _) in localize::builtin_languages() {
            assert!(locales.contains(code), "missing {code}");
        }
    }

    #[test]
    fn local_install_folders_only() {
        assert!(valid_path(r"D:\我的程序\BatteryHub"));
        assert!(valid_path(r"C:\Program Files\BatteryHub"));
        for path in [
            r"C:\",
            r"\\share\test",
            r"c:\a\..\windows",
            r"c:\a\bad.",
            r"C:\a /S",
            r#"C:\a""#,
            r"relative",
        ] {
            assert!(!valid_path(path));
        }
    }
}
