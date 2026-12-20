//! Read notifications through an already-installed AAP bridge. We never install
//! drivers or change any listening mode. Close only the L2CAP channel we opened.
//! IOCTLs and packet layouts follow upstream airpods_aap.cpp and airpods_protocol.h.
use super::{
    earbuds::{Level, Parts},
    pnp::Devices,
};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, INVALID_HANDLE_VALUE,
            WAIT_OBJECT_0,
        },
        Storage::FileSystem::{
            CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
            ReadFile, WriteFile,
        },
        System::{
            IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED},
            Threading::{CreateEventW, WaitForSingleObject},
        },
    },
    core::GUID,
};

#[derive(Clone, Copy)]
enum Kind {
    NtPods,
    PodPilot,
    Magic,
}
const BRIDGES: [(Kind, GUID); 3] = [
    (
        Kind::NtPods,
        GUID::from_u128(0xc0ffee00_1337_4a5b_9e6f_a1b2c3d4e5f6),
    ),
    (
        Kind::PodPilot,
        GUID::from_u128(0x1e9fa4ac_dd4c_4d83_a2a0_a5767809ccba),
    ),
    (
        Kind::Magic,
        GUID::from_u128(0x9eec98bb_3c54_45d4_a843_7900c4635e08),
    ),
];
const NT_CONNECT: u32 = 0x80002000;
const NT_DISCONNECT: u32 = 0x80002004;
const NT_SEND: u32 = 0x80002008;
const NT_RECEIVE: u32 = 0x8000200c;
const POD_INFO: u32 = 0x00226000;
const POD_CONNECT: u32 = 0x0022e004;
const POD_DISCONNECT: u32 = 0x0022e008;
const POD_SEND: u32 = 0x0022a00c;
const POD_RECEIVE: u32 = 0x00226010;
const HANDSHAKE: [&[u8]; 3] = [
    &[0, 0, 4, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    &[4, 0, 4, 0, 0x4d, 0, 0xff, 0, 0, 0, 0, 0, 0, 0],
    &[4, 0, 4, 0, 0x0f, 0, 0xff, 0xff, 0xff, 0xff],
];
fn mac(path: &str) -> Option<u64> {
    // Ignore UUIDs, which also end in a 12-digit hexadecimal field.
    let mut braces = false;
    let mut n = 0;
    let mut value = 0u64;
    for c in path.chars().chain(['\0']) {
        if !braces && let Some(x) = c.to_digit(16) {
            value = (value << 4) | u64::from(x);
            n += 1;
            continue;
        }
        if n == 12 && value != 0 {
            return Some(value);
        }
        (n, value) = (0, 0);
        if c == '{' {
            braces = true
        } else if c == '}' {
            braces = false
        }
    }
    None
}
fn battery(mut data: &[u8], model: u16) -> Option<Parts> {
    const PREFIX: [u8; 6] = [4, 0, 4, 0, 4, 0];
    let mut levels = [None; 3];
    let mut single = None;
    while let Some(pos) = data.windows(6).position(|v| v == PREFIX) {
        data = &data[pos + 6..];
        let Some((&count, body)) = data.split_first() else {
            break;
        };
        if !(1..=4).contains(&count) {
            continue;
        }
        let Some((items, rest)) = body.split_at_checked(5 * count as usize) else {
            break;
        };
        data = rest;
        for &[ty, one, pct, status, last] in items.as_chunks::<5>().0 {
            if one != 1 || last != 1 || status == 4 || (status == 0 && pct == 0) {
                continue;
            }
            let Some(value) = Level::new(pct, matches!(status, 1 | 5)) else {
                continue;
            };
            match ty {
                1 => single = Some(value),
                2 => levels[1] = Some(value),
                4 => levels[0] = Some(value),
                8 => levels[2] = Some(value),
                _ => {}
            }
        }
    }
    if let Some(level) = single {
        Some(Parts::single(level, model == 0x201a))
    } else {
        Parts::buds(levels)
    }
}

enum Op {
    Control(u32),
    Read,
    Write,
}
struct Channel {
    handle: OwnedHandle,
    disconnect: Option<u32>,
}
impl Drop for Channel {
    fn drop(&mut self) {
        if let Some(code) = self.disconnect {
            let _ = self.io(
                Op::Control(code),
                &[],
                &mut [],
                Instant::now() + Duration::from_millis(800),
            );
        }
    }
}
impl Channel {
    fn open(path: &str) -> Option<Self> {
        let name: Vec<_> = path.encode_utf16().chain([0]).collect();
        let h = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            )
        };
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            return None;
        }
        Some(Self {
            handle: unsafe { OwnedHandle::from_raw_handle(h) },
            disconnect: None,
        })
    }
    fn io(&self, op: Op, src: &[u8], dst: &mut [u8], end: Instant) -> Option<usize> {
        let left = end.checked_duration_since(Instant::now())?;
        let h = self.handle.as_raw_handle();
        // SAFETY: the file, event, OVERLAPPED and both buffers live until the
        // operation completes, including when cancellation wins the timeout race.
        unsafe {
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return None;
            }
            let _event = OwnedHandle::from_raw_handle(event);
            let mut overlapped = OVERLAPPED {
                hEvent: event,
                ..Default::default()
            };
            let mut n = 0;
            let result = match op {
                Op::Control(code) => DeviceIoControl(
                    h,
                    code,
                    if src.is_empty() {
                        null()
                    } else {
                        src.as_ptr().cast()
                    },
                    src.len() as u32,
                    if dst.is_empty() {
                        null_mut()
                    } else {
                        dst.as_mut_ptr().cast()
                    },
                    dst.len() as u32,
                    &mut n,
                    &mut overlapped,
                ),
                Op::Read => ReadFile(
                    h,
                    dst.as_mut_ptr(),
                    dst.len() as u32,
                    &mut n,
                    &mut overlapped,
                ),
                Op::Write => WriteFile(h, src.as_ptr(), src.len() as u32, &mut n, &mut overlapped),
            };
            if result == 0 {
                if GetLastError() != ERROR_IO_PENDING {
                    return None;
                }
                if WaitForSingleObject(event, left.as_millis() as u32) != WAIT_OBJECT_0 {
                    CancelIoEx(h, &overlapped);
                    GetOverlappedResult(h, &overlapped, &mut n, 1);
                    return None;
                }
            }
            if GetOverlappedResult(h, &overlapped, &mut n, 0) == 0 {
                return None;
            }
            Some(n as usize)
        }
    }
    fn run(mut self, kind: Kind, addr: u64, model: u16, end: Instant) -> Option<Parts> {
        let timeout = |ms| end.min(Instant::now() + Duration::from_millis(ms));
        match kind {
            Kind::NtPods => {
                let mut payload = [0; 10];
                payload[..8].copy_from_slice(&addr.to_le_bytes());
                payload[8..].copy_from_slice(&0x1001u16.to_le_bytes());
                let mut status = [0; 8];
                if self.io(
                    Op::Control(NT_CONNECT),
                    &payload,
                    &mut status,
                    timeout(4000),
                )? != 8
                    || status[..4] == [0; 4]
                {
                    return None;
                }
                self.disconnect = Some(NT_DISCONNECT);
            }
            Kind::PodPilot => {
                let mut info = [0; 24];
                if self.io(Op::Control(POD_INFO), &[], &mut info, timeout(1500))? < 16 {
                    return None;
                }
                let target = u64::from_le_bytes(info[8..16].try_into().ok()?);
                if target != 0 && target != addr {
                    return None;
                }
                self.io(Op::Control(POD_CONNECT), &[], &mut [], timeout(5000))?;
                self.disconnect = Some(POD_DISCONNECT);
            }
            Kind::Magic => {}
        }
        for (idx, bytes) in HANDSHAKE.into_iter().enumerate() {
            if idx != 0 {
                thread::sleep(Duration::from_millis(150))
            }
            let op = match kind {
                Kind::NtPods => Op::Control(NT_SEND),
                Kind::PodPilot => Op::Control(POD_SEND),
                Kind::Magic => Op::Write,
            };
            let n = self.io(op, bytes, &mut [], timeout(2000))?;
            if matches!(kind, Kind::Magic) && n != bytes.len() {
                return None;
            }
        }
        let mut stream = Vec::new();
        let mut result = None;
        let mut until = timeout(2700);
        while stream.len() < 4096 && Instant::now() < until {
            let mut buffer = [0u8; 2048];
            let incoming = match kind {
                Kind::NtPods => self.io(
                    Op::Control(NT_RECEIVE),
                    &1000u32.to_le_bytes(),
                    &mut buffer[..1024],
                    until,
                ),
                Kind::PodPilot => {
                    self.io(Op::Control(POD_RECEIVE), &[], &mut buffer[..1024], until)
                }
                Kind::Magic => self.io(Op::Read, &[], &mut buffer, until),
            };
            let Some(n) = incoming.filter(|n| *n != 0) else {
                break;
            };
            stream.extend(buffer.get(..n)?);
            if let Some(parts) = battery(&stream, model) {
                result = Some(parts);
                if parts.single || parts.levels.iter().all(Option::is_some) {
                    break;
                }
                until = until.min(timeout(260));
            }
        }
        result
    }
}
pub fn read(addr: u64, model: u16) -> Option<Parts> {
    let end = Instant::now() + Duration::from_secs(10);
    for (kind, guid) in BRIDGES {
        let Some(devices) = Devices::present(Some(&guid)) else {
            continue;
        };
        let paths: Vec<_> = devices
            .interfaces(guid)
            .filter(|(_, node)| !node.has_problem())
            .map(|(path, _)| path)
            .collect();
        for path in &paths {
            if !mac(path).map_or(paths.len() == 1, |n| n == addr) {
                continue;
            }
            if let Some(parts) = Channel::open(path).and_then(|c| c.run(kind, addr, model, end)) {
                return Some(parts);
            }
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_outside_interface_uuid() {
        assert_eq!(mac(r"dev\{C0FFEE00-1337-4A5B-9E6F-A1B2C3D4E5F6}"), None);
        assert_eq!(mac(r"dev\AABBCCDDEEFF_C00000000"), Some(0xaabbccddeeff));
    }
    #[test]
    fn merge_notifications_and_skip_unknown() {
        let first = [4, 0, 4, 0, 4, 0, 2, 2, 1, 76, 5, 1, 4, 1, 65, 2, 1];
        for i in 0..first.len() {
            assert_eq!(battery(&first[..i], 0), None)
        }
        let rest = [4, 0, 4, 0, 4, 0, 2, 8, 1, 50, 0, 1, 4, 1, 0, 4, 1];
        let reply = battery(&[first.as_slice(), &rest].concat(), 0).unwrap();
        assert_eq!(
            reply.levels,
            [
                Level::new(65, false),
                Level::new(76, true),
                Level::new(50, false)
            ]
        );
    }
}
