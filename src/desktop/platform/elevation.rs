//! Only an installed or portable desktop launch requests elevation.
//! Stdio clients, diagnostics and offline profile tools share this EXE;
//! elevating the entire PE would break their inherited stdin/stdout pipes.
use std::{env, io, os::windows::ffi::OsStrExt, ptr::null};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows_sys::{
    Win32::{
        Foundation::ERROR_CANCELLED,
        UI::{
            Shell::{IsUserAnAdmin, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::w,
};

pub(in crate::desktop) fn is_admin() -> bool {
    // SAFETY: reads only the effective token of this process.
    unsafe { IsUserAnAdmin() != 0 }
}

fn parameters(tray: bool, history: bool, trace: bool, experimental: bool) -> String {
    let mut flags = vec![];
    if tray {
        flags.push("--tray");
    } else if history {
        flags.push("--history");
    }
    if trace {
        flags.push("--trace");
    }
    if experimental {
        flags.push("--experimental");
    }
    flags.join(" ")
}

pub(in crate::desktop) fn should_relaunch(tray: bool) -> io::Result<bool> {
    // Never elevate a development webview that loads a local HTTP server.
    if cfg!(debug_assertions) || !cfg!(feature = "custom-protocol") {
        return Ok(false);
    }
    batteryhub::account::desktop_needs_elevation().inspect_err(|_| {
        // Do not load the other account's settings to choose the language.
        if !tray {
            use windows_sys::Win32::{Globalization::GetUserDefaultUILanguage, UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK}};
            // SAFETY: reads the Windows UI language, no input pointers.
            let chinese = unsafe { GetUserDefaultUILanguage() } & 0x3ff == 4;
            let message = if chinese {
                "无法确认 BatteryHub 和当前桌面属于同一账户。请在自己的 Windows 桌面上直接打开 BatteryHub，不要选择“以其他用户身份运行”。"
            } else {
                "BatteryHub could not verify the desktop account. Open BatteryHub directly from your own Windows desktop without Run as different user."
            };
            super::message(std::ptr::null_mut(), message, MB_OK | MB_ICONWARNING);
        }
    })
}

pub(in crate::desktop) fn relaunch(tray: bool, history: bool) -> io::Result<()> {
    let exe = env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| io::Error::other("Missing app directory"))?;
    let path: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    let cwd: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
    let args = super::wide(&parameters(
        tray,
        history,
        env::args_os().skip(1).any(|a| a == "--trace"),
        env::args_os().skip(1).any(|a| a == "--experimental"),
    ));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: path.as_ptr(),
        lpDirectory: cwd.as_ptr(),
        lpParameters: if args.len() == 1 {
            null()
        } else {
            args.as_ptr()
        },
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: the executable and its working directory come from the
    // current process. Parameters are fixed switches, never user text.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
            .ok()
            .map_err(io::Error::other)?;
        let result = ShellExecuteExW(&mut info);
        let error = io::Error::last_os_error();
        CoUninitialize();
        if result == 0 && error.raw_os_error() != Some(ERROR_CANCELLED as i32) {
            return Err(error);
        }
    }
    // UAC cancellation also ends this launch; never prompt in a loop.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_forward_known_desktop_switches() {
        assert_eq!(parameters(false, false, false, false), "");
        assert_eq!(parameters(true, false, false, false), "--tray");
        assert_eq!(parameters(false, true, true, false), "--history --trace");
        assert_eq!(
            parameters(true, false, true, true),
            "--tray --trace --experimental"
        );
    }
}
