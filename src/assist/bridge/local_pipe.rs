//! Allow the user's ordinary CLI/MCP process to reach the elevated desktop.
//! Only this task pipe gets a medium integrity label. Its DACL grants access
//! to the process user SID, not the Administrators group or other users.
use super::{NamedPipeServer, ServerOptions};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
};
use windows::core::PWSTR;
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

fn user_sid() -> io::Result<String> {
    let mut token = null_mut();
    const BYTES: usize = size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize;
    let mut storage = [0usize; BYTES.div_ceil(size_of::<usize>())];
    let mut written = 0;
    let mut sid = null_mut();
    // SAFETY: the real process token is owned for the duration of the query.
    // TOKEN_USER is pointer-aligned, followed by its SID in the same buffer.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = OwnedHandle::from_raw_handle(token);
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

pub(super) fn create(path: &str) -> io::Result<NamedPipeServer> {
    let sddl: Vec<_> = format!("D:P(A;;GRGW;;;{})S:(ML;;NW;;;ME)", user_sid()?)
        .encode_utf16()
        .chain([0])
        .collect();
    let mut descriptor = null_mut();
    // SAFETY: the OS copies the descriptor during creation. The pointers
    // are live for that call and the handle is never inheritable.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut attrs = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let result = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .max_instances(1)
            .create_with_security_attributes_raw(path, std::ptr::from_mut(&mut attrs).cast());
        LocalFree(descriptor);
        result
    }
}
