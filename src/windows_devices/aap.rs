//! Read notifications through an already-installed AAP bridge. We never install
//! drivers or change any listening mode. Close only the L2CAP channel we opened.
//! IOCTLs and packet layouts follow upstream airpods_aap.cpp and airpods_protocol.h.
use super::{earbuds::Parts, pnp::Devices};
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
use super::{
    sessions::Feed,
    spec::{Accessory, Broadcast},
};

fn parse(data: &mut &[u8], model: u16, plan: &Accessory, speaker: &[u16]) -> Option<Parts> {
    let mut levels = [None; 4];
    while let Some(pos) = data
        .windows(plan.prefix.len().max(1))
        .position(|v| v == plan.prefix)
    {
        let Some(rest) = plan
            .records
            .merge(&data[pos + plan.prefix.len()..], &mut levels)
        else {
            break;
        };
        *data = rest;
    }
    super::protocols::parts(levels, speaker.contains(&model))
}

#[cfg(test)]
fn battery(data: &[u8], model: u16) -> Option<Parts> {
    let src = crate::hid::system::provider("accessory")?.src;
    let Broadcast::Manufacturer { speakers, .. } = src.broadcast? else {
        return None;
    };
    parse(&mut &data[..], model, &src.audio?.accessory?, &speakers)
}

// Retain only the incomplete tail. Re-parsing a previous battery packet
// here would refresh missing parts on every unrelated notification.
fn consume(buffer: &mut Vec<u8>, model: u16, plan: &Accessory, speakers: &[u16]) -> Option<Parts> {
    let mut tail = buffer.as_slice();
    let parts = parse(&mut tail, model, plan, speakers);
    let keep = tail
        .windows(plan.prefix.len().max(1))
        .position(|w| w == plan.prefix)
        .map_or_else(
            || tail.len().min(plan.prefix.len().saturating_sub(1)),
            |offset| tail.len() - offset,
        );
    buffer.drain(..buffer.len() - keep);
    parts
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::NtPods => "NTPodsAAP",
            Self::PodPilot => "PodPilotAap",
            Self::Magic => "MagicAAP",
        }
    }
}
pub(super) fn diagnostics() -> serde_json::Value {
    serde_json::Value::Array(BRIDGES.iter().map(|&(kind,guid)|{
        let mut available=0;
        let mut problems=0;
        let list=Devices::present(Some(&guid));
        if let Some(nodes)=&list {
            for (_,node) in nodes.interfaces(guid) {
                if node.has_problem(){problems+=1}else{available+=1}
            }
        }
        serde_json::json!({"bridge":kind.name(),"enumerated":list.is_some(),"available":available,"problems":problems})
    }).collect())
}
fn pod_info(info: &[u8], addr: u64) -> Result<(), &'static str> {
    if info.len() < 16 || info[..4] != 1u32.to_le_bytes() || info[8..16] != addr.to_le_bytes() {
        return Err("unavailable");
    }
    if info[4..8] != [0; 4] {
        return Err("busy");
    }
    Ok(())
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
    fn open(path: &str, kind: Kind, feed: &Feed) -> Option<Self> {
        let name: Vec<_> = path.encode_utf16().chain([0]).collect();
        let h = unsafe {
            CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                if matches!(kind, Kind::PodPilot) {
                    0
                } else {
                    FILE_SHARE_READ | FILE_SHARE_WRITE
                },
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            )
        };
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            if unsafe { GetLastError() } == windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION
            {
                feed.status("busy", Some(kind.name()));
            }
            return None;
        }
        Some(Self {
            handle: unsafe { OwnedHandle::from_raw_handle(h) },
            disconnect: None,
        })
    }
    fn io(&self, op: Op, src: &[u8], dst: &mut [u8], end: Instant) -> Option<usize> {
        let left = end.checked_duration_since(Instant::now())?;
        let waiting = matches!(op, Op::Control(NT_RECEIVE | POD_RECEIVE) | Op::Read);
        let idle = |code| (waiting && matches!(code, 121 | 1460)).then_some(0);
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
                let code = GetLastError();
                if code != ERROR_IO_PENDING {
                    return idle(code);
                }
                if WaitForSingleObject(event, left.as_millis() as u32) != WAIT_OBJECT_0 {
                    CancelIoEx(h, &overlapped);
                    if GetOverlappedResult(h, &overlapped, &mut n, 1) != 0 {
                        return Some(n as usize);
                    }
                    return (waiting
                        && GetLastError()
                            == windows_sys::Win32::Foundation::ERROR_OPERATION_ABORTED)
                        .then_some(0);
                }
            }
            if GetOverlappedResult(h, &overlapped, &mut n, 0) == 0 {
                return idle(GetLastError());
            }
            Some(n as usize)
        }
    }
    fn run(
        mut self,
        kind: Kind,
        addr: u64,
        model: u16,
        context: (Instant, &Feed),
        steps: &[(Vec<u8>, u64, u64)],
        src: &crate::hid::system::Source,
    ) -> Option<Parts> {
        let (end, feed) = context;
        let plan = src.audio.as_ref()?.accessory.as_ref()?;
        let Broadcast::Manufacturer { speakers, .. } = src.broadcast.as_ref()? else {
            return None;
        };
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
                if let Err(state) = pod_info(&info, addr) {
                    feed.status(state, Some(kind.name()));
                    return None;
                }
                self.io(Op::Control(POD_CONNECT), &[], &mut [], timeout(5000))?;
                self.disconnect = Some(POD_DISCONNECT);
            }
            Kind::Magic => {}
        }
        for (bytes, ms, delay) in steps {
            thread::sleep(Duration::from_millis(*delay));
            if feed.stopped() {
                return None;
            }
            let op = match kind {
                Kind::NtPods => Op::Control(NT_SEND),
                Kind::PodPilot => Op::Control(POD_SEND),
                Kind::Magic => Op::Write,
            };
            feed.query(true)?;
            let n = self.io(op, bytes, &mut [], timeout(*ms))?;
            if matches!(kind, Kind::Magic) && n != bytes.len() {
                return None;
            }
        }
        let mut stream = Vec::new();
        let mut result = None;
        let mut until = timeout(plan.receive_ms.into());
        while stream.len() < 4096 && !feed.stopped() && Instant::now() < until {
            let slice = until.min(Instant::now() + Duration::from_millis(1100));
            let mut buffer = [0u8; 2048];
            let incoming = match kind {
                Kind::NtPods => self.io(
                    Op::Control(NT_RECEIVE),
                    &1000u32.to_le_bytes(),
                    &mut buffer[..1024],
                    slice,
                ),
                Kind::PodPilot => {
                    self.io(Op::Control(POD_RECEIVE), &[], &mut buffer[..1024], slice)
                }
                Kind::Magic => self.io(Op::Read, &[], &mut buffer, slice),
            };
            let Some(n) = incoming else {
                break;
            };
            if n == 0 {
                thread::sleep(Duration::from_millis(25));
                continue;
            }
            stream.extend(buffer.get(..n)?);
            if feed.listen {
                if let Some(parts) = consume(&mut stream, model, plan, speakers) {
                    feed.split(parts);
                    until = Instant::now() + feed.idle;
                    result = Some(parts);
                }
                continue;
            }
            if let Some(parts) = parse(&mut stream.as_slice(), model, plan, speakers) {
                result = Some(parts);
                if parts.single || parts.levels.iter().all(Option::is_some) {
                    break;
                }
                until = until.min(timeout(plan.merge_ms.into()));
            }
        }
        result
    }
}
pub fn read(
    addr: u64,
    model: u16,
    feed: &Feed,
    steps: &[(Vec<u8>, u64, u64)],
    src: &crate::hid::system::Source,
) -> Option<Parts> {
    let end = Instant::now() + Duration::from_secs(10);
    feed.status("missing", None);
    for (kind, guid) in BRIDGES {
        let Some(devices) = Devices::present(Some(&guid)) else {
            continue;
        };
        let paths: Vec<_> = devices
            .interfaces(guid)
            .filter(|(_, node)| {
                if node.has_problem() {
                    feed.status("unavailable", Some(kind.name()));
                    false
                } else {
                    true
                }
            })
            .map(|(path, _)| path)
            .collect();
        for path in &paths {
            if !mac(path).map_or(paths.len() == 1, |n| n == addr) {
                continue;
            }
            if !feed.can_attempt() || Instant::now() >= end {
                return None;
            }
            feed.status("waiting", Some(kind.name()));
            if let Some(parts) = Channel::open(path, kind, feed)
                .and_then(|c| c.run(kind, addr, model, (end, feed), steps, src))
            {
                if feed.listen {
                    return None;
                }
                return Some(parts);
            }
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::super::parts::Level;
    use super::*;
    #[test]
    fn incomplete_tail_is_not_replayed_after_a_complete_frame() {
        let plan = crate::hid::system::provider("accessory")
            .unwrap()
            .src
            .audio
            .unwrap()
            .accessory
            .unwrap();
        let data = [4, 0, 4, 0, 4, 0, 1, 2, 1, 76, 5, 1];
        for split in 1..data.len() {
            let mut buf = data[..split].to_vec();
            assert!(consume(&mut buf, 0, &plan, &[]).is_none());
            buf.extend(&data[split..]);
            buf.extend(&data[..split]);
            assert_eq!(
                consume(&mut buf, 0, &plan, &[]).unwrap().levels[1],
                Level::new(76, true)
            );
            buf.extend(&data[split..]);
            assert!(consume(&mut buf, 0, &plan, &[]).is_some());
            buf.extend([0xAA; 20]);
            assert!(consume(&mut buf, 0, &plan, &[]).is_none());
        }
    }
    #[test]
    fn only_idle_matching_bridge_can_be_opened() {
        let mut info = [0; 16];
        info[0] = 1;
        info[8] = 3;
        assert_eq!(pod_info(&info, 3), Ok(()));
        assert!(pod_info(&info, 4).is_err());
        info[4] = 1;
        assert_eq!(pod_info(&info, 3), Err("busy"));
        info[0] = 2;
        assert_eq!(pod_info(&info, 3), Err("unavailable"));
        assert!(pod_info(&info[..15], 3).is_err());
    }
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
