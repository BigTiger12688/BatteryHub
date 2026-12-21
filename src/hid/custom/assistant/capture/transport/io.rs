//! One overlapped operation at a time on a private handle. Never leave an I/O
//! request pending when returning, including on task cancellation.
use super::{CANCEL, DRIVER};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, GetLastError, INVALID_HANDLE_VALUE, WAIT_TIMEOUT},
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        ReadFile,
    },
    System::{
        IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED},
        Threading::CreateEventW,
    },
};

pub(super) struct Device {
    file: OwnedHandle,
    event: OwnedHandle,
}

enum Operation<'a> {
    Control(u32, &'a [u8]),
    Read,
}

impl Device {
    pub(super) fn open(name: &str, access: u32, exclusive: bool) -> Option<Self> {
        let path: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let share = if exclusive {
            0
        } else {
            FILE_SHARE_READ | FILE_SHARE_WRITE
        };
        // SAFETY: NUL-terminated path, non-inheritable handles owned on success.
        unsafe {
            let file = CreateFileW(
                path.as_ptr(),
                access,
                share,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            );
            if file == INVALID_HANDLE_VALUE {
                return None;
            }
            let file = OwnedHandle::from_raw_handle(file);
            let ev = CreateEventW(null(), 1, 0, null());
            if ev.is_null() {
                return None;
            }
            Some(Self {
                file,
                event: OwnedHandle::from_raw_handle(ev),
            })
        }
    }

    pub(super) fn control(&mut self, code: u32, input: &[u8], output: &mut [u8]) -> Option<usize> {
        self.io(
            Operation::Control(code, input),
            output,
            Instant::now() + Duration::from_secs(1),
            &AtomicBool::new(false),
        )
        .ok()
        .flatten()
    }

    pub(super) fn read(
        &mut self,
        output: &mut [u8],
        deadline: Instant,
        cancel: &AtomicBool,
    ) -> Result<Option<usize>, String> {
        self.io(Operation::Read, output, deadline, cancel)
    }

    fn io(
        &mut self,
        op: Operation<'_>,
        output: &mut [u8],
        deadline: Instant,
        cancel: &AtomicBool,
    ) -> Result<Option<usize>, String> {
        let file = self.file.as_raw_handle();
        let mut ov = OVERLAPPED {
            hEvent: self.event.as_raw_handle(),
            ..Default::default()
        };
        let mut done = 0;
        let len = output.len() as u32;
        let dst = if len == 0 {
            null_mut()
        } else {
            output.as_mut_ptr()
        };
        // SAFETY: Buffers are internally bounded to at most 1 MiB. All pointers
        // (including the OVERLAPPED) remain valid until synchronous completion
        // or a completed wait. No second operation can reuse this event.
        unsafe {
            let ok = match op {
                Operation::Control(code, input) => DeviceIoControl(
                    file,
                    code,
                    if input.is_empty() {
                        null()
                    } else {
                        input.as_ptr().cast()
                    },
                    input.len() as u32,
                    dst.cast(),
                    len,
                    &mut done,
                    &mut ov,
                ),
                Operation::Read => ReadFile(file, dst, len, &mut done, &mut ov),
            };
            if ok == 0 && GetLastError() != ERROR_IO_PENDING {
                return Err(DRIVER.into());
            }
            loop {
                let timeout = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .min(40) as u32;
                if timeout == 0 || cancel.load(Ordering::Acquire) {
                    CancelIoEx(file, &ov);
                    // CancelIoEx only requests cancellation. The kernel may
                    // still be completing the transfer, so drain the request.
                    let completed = GetOverlappedResult(file, &ov, &mut done, 1) != 0;
                    if cancel.load(Ordering::Acquire) {
                        return Err(CANCEL.into());
                    }
                    if completed && done > len {
                        return Err(DRIVER.into());
                    }
                    // A queued read may have won the race with the deadline.
                    return Ok(completed.then_some(done as usize));
                }
                if GetOverlappedResultEx(file, &ov, &mut done, timeout, 0) != 0 {
                    if done > len {
                        return Err(DRIVER.into());
                    }
                    return Ok(Some(done as usize));
                }
                if GetLastError() != WAIT_TIMEOUT {
                    CancelIoEx(file, &ov);
                    GetOverlappedResult(file, &ov, &mut done, 1);
                    return Err(DRIVER.into());
                }
            }
        }
    }
}
