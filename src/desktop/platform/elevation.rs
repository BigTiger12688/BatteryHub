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

pub(super) fn is_admin() -> bool {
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

pub(in crate::desktop) fn relaunch(tray: bool, history: bool) -> io::Result<bool> {
    // Never elevate a development webview that loads a local HTTP server.
    if cfg!(debug_assertions) || !cfg!(feature = "custom-protocol") || is_admin() {
        return Ok(false);
    }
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
    Ok(true)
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
