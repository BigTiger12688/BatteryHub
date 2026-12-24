//! USBPcap's Windows control ABI, no subprocess or temporary capture file.
//! See https://github.com/desowin/usbpcap/blob/master/USBPcapDriver/include/USBPcap.h
mod io;
mod topology;

use io::Device;
use std::{
    ptr::null,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::QueryDosDeviceW,
    UI::Shell::IsUserAnAdmin,
};
use zeroize::Zeroizing;

const MISSING: &str = "未检测到 USBPcap 驱动。";
const ACCESS: &str = "USBPcap 需要管理员权限。";
const BUSY: &str = "USBPcap 正在使用或无法打开。";
const TARGET: &str = "无法唯一定位 USB 设备或设备连接已变化。";
const DRIVER: &str = "USBPcap 读取失败，请检查驱动。";
const CANCEL: &str = "USB 采集已取消。";
const LIMIT: &str = "USB 数据量过大，请缩短采集时间。";
const BAD: &str = "USB 采集参数无效。";

// CTL_CODE(FILE_DEVICE_UNKNOWN, function, METHOD_BUFFERED, access).
// Do not fall back to legacy IOCTLs that lack a per-device filter.
const SETUP: u32 = 0x226000;
const START: u32 = 0x22e004;
const STOP: u32 = 0x22e008;
const SYMLINK: u32 = 0x22200c;
const SNAPLEN: u32 = 0x226010;
const MAX: usize = 16 * 1024 * 1024;

pub(super) struct Trace {
    pub(super) address: u16,
    pub(super) config: Vec<u8>,
    pub(super) pcap: Vec<u8>,
}

fn control_name(s: &str) -> bool {
    s.get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("USBPcap"))
        && s[7..]
            .parse::<u16>()
            .is_ok_and(|n| n != 0 && n.to_string() == s[7..])
}

fn filters() -> Vec<String> {
    let mut names = vec![0; 65536];
    // SAFETY: Query the DOS namespace into a bounded multi-SZ. Do not probe
    // arbitrary paths or rely on root hub IDs remaining consecutive.
    let size = unsafe { QueryDosDeviceW(null(), names.as_mut_ptr(), names.len() as u32) } as usize;
    names[..size]
        .split(|ch| *ch == 0)
        .filter(|s| (8..=12).contains(&s.len()))
        .filter_map(|s| String::from_utf16(s).ok())
        .filter(|s| {
            control_name(s) && {
                let name: Vec<_> = s.encode_utf16().chain([0]).collect();
                let mut buf = [0; 256];
                // SAFETY: Terminated name, writable storage in UTF-16 units.
                let len =
                    unsafe { QueryDosDeviceW(name.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) }
                        as usize;
                let first = buf[..len].split(|&w| w == 0).next().unwrap_or_default();
                String::from_utf16_lossy(first).eq_ignore_ascii_case(&format!(r"\Device\{s}"))
            }
        })
        .collect()
}

fn installed() -> bool {
    use winreg::{
        RegKey,
        enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
    };
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    machine
        .open_subkey(r"SYSTEM\CurrentControlSet\Services\USBPcap")
        .is_ok()
        || [KEY_WOW64_64KEY, KEY_WOW64_32KEY].into_iter().any(|view| {
            machine
                .open_subkey_with_flags(
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\USBPcap",
                    KEY_READ | view,
                )
                .is_ok()
        })
}

fn state(present: bool, installed: bool, elevated: bool) -> &'static str {
    match (present, installed, elevated) {
        (true, _, true) => "ready",
        (true, _, false) => "access",
        (false, true, _) => "inactive",
        (false, false, _) => "missing",
    }
}

pub(super) fn status() -> &'static str {
    let present = !filters().is_empty();
    // SAFETY: This only checks the process token and never requests elevation.
    state(
        present,
        !present && installed(),
        present && unsafe { IsUserAnAdmin() } != 0,
    )
}

fn same_hub(path: &str, root: &str) -> bool {
    fn symbol(s: &str) -> &str {
        s.strip_prefix(r"\??\")
            .or_else(|| s.strip_prefix(r"\\?\"))
            .or_else(|| s.strip_prefix(r"\\.\"))
            .unwrap_or(s)
    }
    !root.is_empty() && symbol(path).eq_ignore_ascii_case(symbol(root))
}

fn attached(device: &mut Device, root: &str) -> Option<bool> {
    let mut bytes = [0; 8192];
    let n = device.control(SYMLINK, &[], &mut bytes)?;
    if n < 4 || n % 2 != 0 || bytes[n - 2..n] != [0, 0] {
        return None;
    }
    let wide: Vec<_> = bytes[..n - 2]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    Some(same_hub(&String::from_utf16(&wide).ok()?, root))
}

fn open_filter(root: &str) -> Result<Device, String> {
    let mut found = None;
    for name in filters() {
        let path = format!(r"\\.\{name}");
        // A zero-access handle can only return its hub symlink. Acquire
        // exclusive capture access to the matching controller alone.
        let Some(mut meta) = Device::open(&path, 0, false) else {
            continue;
        };
        if attached(&mut meta, root) == Some(true) && found.replace(path).is_some() {
            return Err(TARGET.into());
        }
    }
    let mut dev =
        Device::open(&found.ok_or(BUSY)?, GENERIC_READ | GENERIC_WRITE, true).ok_or(BUSY)?;
    if attached(&mut dev, root) != Some(true) {
        return Err(TARGET.into());
    }
    Ok(dev)
}

// Packed USBPCAP_ADDRESS_FILTER: four little-endian u32s + BOOLEAN.
// Never enable bit zero (capture future arrivals) or the filterAll byte.
fn address_filter(address: u16) -> Result<[u8; 17], String> {
    if !(1..=127).contains(&address) {
        return Err(TARGET.into());
    }
    let mut filter = [0; 17];
    filter[usize::from(address / 8)] = 1 << (address % 8);
    Ok(filter)
}

fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCEL.into())
    } else {
        Ok(())
    }
}

fn read_window(
    out: &mut Vec<u8>,
    end: Instant,
    cancel: &AtomicBool,
    mut read: impl FnMut(&mut [u8], Instant, &AtomicBool) -> Result<Option<usize>, String>,
) -> Result<(), String> {
    let mut buf = Zeroizing::new(vec![0; 65536]);
    while Instant::now() < end {
        check(cancel)?;
        let Some(n) = read(&mut buf, end, cancel)? else {
            break;
        };
        if n == 0 {
            // A completed queued read may find an empty ring. This isn't EOF.
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        if n > buf.len() {
            return Err(DRIVER.into());
        }
        if out.len() + n > MAX {
            return Err(LIMIT.into());
        }
        out.extend_from_slice(&buf[..n]);
    }
    check(cancel)
}

pub(super) fn listen(
    vid: u16,
    pid: u16,
    duration_ms: u32,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(&[u8], u16, &[u8]) -> Result<bool, String>,
) -> Result<Trace, String> {
    check(cancelled)?;
    if vid == 0 || !(1..=super::USB_MAX_MS).contains(&duration_ms) {
        return Err(BAD.into());
    }
    run(
        vid,
        pid,
        Some(duration_ms),
        cancelled,
        false,
        |data, a, c| progress(data, a, c),
    )
}
pub(super) fn stream(
    vid: u16,
    pid: u16,
    ms: Option<u32>,
    progress: impl FnMut(&mut Vec<u8>, u16, &[u8]) -> Result<bool, String>,
) -> Result<(), String> {
    run(vid, pid, ms, &AtomicBool::new(false), true, progress).map(|_| ())
}
fn run(
    vid: u16,
    pid: u16,
    duration_ms: Option<u32>,
    cancelled: &AtomicBool,
    streaming: bool,
    mut progress: impl FnMut(&mut Vec<u8>, u16, &[u8]) -> Result<bool, String>,
) -> Result<Trace, String> {
    match status() {
        "missing" | "inactive" => return Err(MISSING.into()),
        "access" => return Err(ACCESS.into()),
        _ => {}
    }
    let setup_by = Instant::now() + Duration::from_secs(2);
    let selected = topology::target(vid, pid)?;
    let filter = address_filter(selected.address)?;
    let mut dev = open_filter(&selected.root)?;
    check(cancelled)?;
    let snaplen = if streaming {
        super::wire::TRACE_SNAPLEN
    } else {
        4096
    };
    dev.control(SNAPLEN, &snaplen.to_le_bytes(), &mut [])
        .ok_or(DRIVER)?;
    dev.control(SETUP, &1_048_576u32.to_le_bytes(), &mut [])
        .ok_or(DRIVER)?;
    if topology::target(vid, pid)? != selected {
        return Err(TARGET.into());
    }
    check(cancelled)?;
    if Instant::now() >= setup_by {
        return Err(DRIVER.into());
    }
    // Keep one allocation even when more bytes arrive during shutdown.
    let mut pcap = Zeroizing::new(Vec::with_capacity(MAX));
    dev.control(START, &filter, &mut []).ok_or(DRIVER)?;
    let end = duration_ms.map(|ms| Instant::now() + Duration::from_millis(ms.into()));
    // Keep the same address filter and pending transfers across progress ticks.
    let result = (|| {
        if streaming && progress(&mut pcap, selected.address, &selected.config)? {
            return Ok(());
        }
        while end.is_none_or(|e| Instant::now() < e) {
            let next = Instant::now() + Duration::from_millis(if streaming { 200 } else { 500 });
            let tick = end.map_or(next, |e| next.min(e));
            read_window(&mut pcap, tick, cancelled, |buf, until, flag| {
                dev.read(buf, until, flag)
            })?;
            check(cancelled)?;
            if progress(&mut pcap, selected.address, &selected.config)? {
                break;
            }
        }
        Ok::<(), String>(())
    })();
    // Stop even on read errors, deadline, overflow or cancellation. Closing
    // the exclusive owner also clears the driver filter and frees its queue.
    let stopped = dev.control(STOP, &[], &mut []);
    result?;
    stopped.ok_or(DRIVER)?;
    check(cancelled)?;
    // STOP clears the filter, but the last successful completion may still
    // be buffered. Drain that queue with capture already disabled.
    let end = Instant::now() + Duration::from_millis(30);
    read_window(&mut pcap, end, cancelled, |buf, until, flag| {
        dev.read(buf, until, flag)
    })?;
    drop(dev);
    check(cancelled)?;
    if topology::target(vid, pid)? != selected {
        return Err(TARGET.into());
    }
    check(cancelled)?;
    if streaming {
        progress(&mut pcap, selected.address, &selected.config)?;
    }
    Ok(Trace {
        address: selected.address,
        config: selected.config,
        pcap: std::mem::take(&mut *pcap),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queued_empty_reads_do_not_erase_data_and_cancellation_wins() {
        let stop = AtomicBool::new(false);
        let end = Instant::now() + Duration::from_secs(2);
        let mut result = vec![];
        let mut reads = [Some(1), Some(0), None].into_iter();
        read_window(&mut result, end, &stop, |buf, _, _| {
            buf[0] = 1;
            Ok(reads.next().unwrap())
        })
        .unwrap();
        let mut tail = [Some(1), None].into_iter();
        read_window(&mut result, end, &stop, |buf, _, _| {
            buf[0] = 2;
            Ok(tail.next().unwrap())
        })
        .unwrap();
        assert_eq!(result, [1, 2]);
        assert_eq!(
            read_window(&mut result, end, &stop, |_, _, cancel| {
                cancel.store(true, Ordering::Release);
                Ok(None)
            })
            .unwrap_err(),
            CANCEL
        );
        assert_eq!(
            read_window(&mut result, end, &stop, |_, _, _| panic!()).unwrap_err(),
            CANCEL
        );
    }

    #[test]
    fn pending_installation_never_grants_access_or_prompts_to_reinstall() {
        for elevated in [true, false] {
            assert_eq!(state(false, true, elevated), "inactive");
            assert_eq!(state(false, false, elevated), "missing");
        }
        for installed in [true, false] {
            assert_eq!(state(true, installed, false), "access");
            assert_eq!(state(true, installed, true), "ready");
        }
    }
    #[test]
    fn filter_enables_exactly_one_nonzero_current_address() {
        for address in 1..=127u16 {
            let bits = address_filter(address).unwrap();
            assert_eq!(bits[16], 0);
            for i in 0..128u16 {
                assert_eq!(bits[usize::from(i / 8)] & (1 << (i % 8)) != 0, i == address);
            }
        }
        for address in [0, 128, u16::MAX] {
            assert!(address_filter(address).is_err());
        }
    }

    #[test]
    fn invalid_args_and_cancellation_stop_before_device_access() {
        let flag = AtomicBool::new(true);
        assert_eq!(
            listen(0x3547, 0x411, 3000, &flag, |_, _, _| unreachable!())
                .err()
                .as_deref(),
            Some(CANCEL)
        );
        flag.store(false, Ordering::Release);
        for ms in [0, super::super::USB_MAX_MS + 1, u32::MAX] {
            assert_eq!(
                listen(0x3547, 0x411, ms, &flag, |_, _, _| unreachable!())
                    .err()
                    .as_deref(),
                Some(BAD)
            );
        }
    }

    #[test]
    fn filter_paths_are_local_and_hub_matching_is_exact() {
        assert!(control_name("USBPcap1"));
        assert!(control_name("USBPCAP65535"));
        for name in [
            "",
            "USBPcap",
            "USBPcap1:",
            "USBPcap002",
            "USBPcap0",
            "USBPcap65536",
            "USBPcap+1",
            r"\\.\USBPcap9",
        ] {
            assert!(!control_name(name));
        }
        assert!(same_hub(r"\??\USB#ROOT_HUB30#1", r"\\?\usb#root_hub30#1"));
        assert!(!same_hub(r"\??\USB#ROOT_HUB30#1", r"\\?\usb#root_hub30#10"));
    }
    fn pipe_pair() -> (Device, std::fs::File) {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_OUTBOUND},
            System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
        };
        let name = format!(
            r"\\.\pipe\bh-local-qa-io-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        );
        let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: A fresh process-local QA name, NUL-terminated. No remote clients.
        let server = unsafe {
            CreateNamedPipeW(
                w.as_ptr(),
                PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(server, INVALID_HANDLE_VALUE);
        let client = Device::open(&name, GENERIC_READ, true).unwrap();
        // SAFETY: The check above confirmed that the pipe handle is owned and valid.
        (client, unsafe { std::fs::File::from_raw_handle(server) })
    }
    #[test]
    fn pending_reads_complete_timeout_and_cancel() {
        use std::io::Write;
        let (mut dev, mut sender) = pipe_pair();
        let cancel = AtomicBool::new(false);
        let mut buf = [0; 64];
        sender.write_all(&[1; 64]).unwrap();
        assert_eq!(
            dev.read(
                &mut buf,
                Instant::now() + Duration::from_millis(200),
                &cancel
            ),
            Ok(Some(64))
        );
        assert_eq!(buf, [1; 64]);
        let read = dev.read(
            &mut buf,
            Instant::now() + Duration::from_millis(130),
            &cancel,
        );
        assert_eq!(read, Ok(None));
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(50));
                cancel.store(true, Ordering::Release);
            });
            let begin = Instant::now();
            let read = dev.read(&mut buf, begin + Duration::from_secs(2), &cancel);
            assert_eq!(read, Err(CANCEL.into()));
            assert!(begin.elapsed() < Duration::from_secs(1));
        });
        cancel.store(false, Ordering::Release);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(80));
                sender.write_all(&[2; 64]).unwrap();
            });
            let read = dev.read(&mut buf, Instant::now() + Duration::from_secs(2), &cancel);
            assert_eq!(read, Ok(Some(64)));
            assert_eq!(buf, [2; 64]);
        });
    }
    #[test]
    fn collect_returns_all_nonpacket_aligned_chunks() {
        use std::io::Write;
        let (mut dev, mut sender) = pipe_pair();
        let cancel = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                for n in 1..=128 {
                    sender.write_all(&[n; 1025]).unwrap();
                }
            });
            let mut bytes = vec![];
            read_window(
                &mut bytes,
                Instant::now() + Duration::from_millis(800),
                &cancel,
                |buf, until, flag| dev.read(buf, until, flag),
            )
            .unwrap();
            assert_eq!(bytes.len(), 128 * 1025);
            for (i, chunk) in bytes.as_chunks::<1025>().0.iter().enumerate() {
                assert_eq!(chunk, &[(i + 1) as u8; 1025]);
            }
        });
    }
}
