//! Allow the user's ordinary CLI/MCP process to reach the elevated desktop.
//! Only this task pipe gets a medium integrity label. Its DACL grants access
//! to the process user SID, not the Administrators group or other users.
use super::{NamedPipeServer, ServerOptions};
use crate::account::user_sid;
use std::{io, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        SECURITY_ATTRIBUTES,
    },
};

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
