//! Query-only checks for per-user Windows resources. Never switch tokens,
//! open another user's registry hive or derive profile paths from a SID.
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows::core::PWSTR;
use windows_sys::Win32::{
    Foundation::{HANDLE, LocalFree},
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, SECURITY_MAX_SID_SIZE,
        TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TOKEN_USER, TokenElevationType,
        TokenElevationTypeLimited, TokenUser,
    },
    System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
};

fn query_token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: caller retains the process handle throughout this query.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(token))
    }
}

pub(crate) fn user_sid() -> io::Result<String> {
    // SAFETY: current process pseudo-handle, never closed by query_token.
    token_sid(&query_token(unsafe { GetCurrentProcess() })?)
}

fn token_sid(token: &OwnedHandle) -> io::Result<String> {
    const BYTES: usize = size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize;
    let mut storage = [0usize; BYTES.div_ceil(size_of::<usize>())];
    let mut written = 0;
    let mut sid = null_mut();
    // SAFETY: the real process token is owned for the duration of the query.
    // TOKEN_USER is pointer-aligned, followed by its SID in the same buffer.
    unsafe {
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            storage.as_mut_ptr().cast(),
            BYTES as u32,
            &mut written,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let user = &*storage.as_ptr().cast::<TOKEN_USER>();
        if ConvertSidToStringSidW(user.User.Sid, &mut sid) == 0 {
            return Err(io::Error::last_os_error());
        }
        let value = PWSTR(sid).to_string().map_err(io::Error::other);
        LocalFree(sid.cast());
        value
    }
}

fn shell_sid() -> io::Result<String> {
    // Use this desktop's shell, including inside an RDP session. At login
    // Explorer may still be starting up when the Run entry is invoked.
    for attempt in 0..=30 {
        if attempt != 0 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        // SAFETY: window and PID are used only to query the shell owner.
        unsafe {
            let hwnd = GetShellWindow();
            let mut pid = 0;
            if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut pid) == 0 {
                continue;
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let process = OwnedHandle::from_raw_handle(handle);
            return token_sid(&query_token(process.as_raw_handle())?);
        }
    }
    Err(io::Error::other("Windows desktop unavailable"))
}

fn elevation_type(token: &OwnedHandle) -> io::Result<TOKEN_ELEVATION_TYPE> {
    let mut kind: TOKEN_ELEVATION_TYPE = 0;
    let mut written = 0;
    // SAFETY: the output buffer is exactly one TOKEN_ELEVATION_TYPE.
    unsafe {
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenElevationType,
            std::ptr::from_mut(&mut kind).cast(),
            size_of_val(&kind) as u32,
            &mut written,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(kind)
}

fn check_owner(current: &str, desktop: &str, kind: TOKEN_ELEVATION_TYPE) -> io::Result<bool> {
    if current != desktop {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Different desktop account",
        ));
    }
    // A standard user has no linked administrator token. Automatic runas
    // would require credentials for another account, including at logon.
    Ok(kind == TokenElevationTypeLimited)
}

/// Check both sides of UAC before opening the monitor or any profile data.
/// True requests same-account elevation, false keeps the current privileges.
pub fn desktop_needs_elevation() -> io::Result<bool> {
    // SAFETY: borrowed process pseudo-handle.
    let token = query_token(unsafe { GetCurrentProcess() })?;
    check_owner(&token_sid(&token)?, &shell_sid()?, elevation_type(&token)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::{TokenElevationTypeDefault, TokenElevationTypeFull};

    #[test]
    fn only_split_tokens_elevate_and_foreign_accounts_never_start() {
        for kind in [
            TokenElevationTypeDefault,
            TokenElevationTypeFull,
            TokenElevationTypeLimited,
        ] {
            assert_eq!(
                check_owner("A", "A", kind).unwrap(),
                kind == TokenElevationTypeLimited
            );
            assert_eq!(
                check_owner("B", "A", kind).unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
        }
    }

    #[test]
    fn real_process_token_and_desktop() {
        assert!(user_sid().unwrap().starts_with("S-1-"));
        // Hosted CI can run without an interactive desktop.
        if !unsafe { GetShellWindow() }.is_null() {
            assert_eq!(user_sid().unwrap(), shell_sid().unwrap());
            desktop_needs_elevation().unwrap();
        }
    }
}
