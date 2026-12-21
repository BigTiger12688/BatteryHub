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

pub(super) fn status() -> &'static str {
    if filters().is_empty() {
        return "missing";
    }
    // SAFETY: This checks the process token and never requests elevation.
    if unsafe { IsUserAnAdmin() } == 0 {
        "access"
    } else {
        "ready"
    }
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

fn collect(dev: &mut Device, ms: u32, cancel: &AtomicBool) -> Result<Zeroizing<Vec<u8>>, String> {
    let end = Instant::now() + Duration::from_millis(ms.into());
    // Keep a single allocation. A reallocation would leave a copy of raw
    // packets behind, especially on a busy composite device.
    let mut out = Zeroizing::new(Vec::with_capacity(MAX));
    let mut buf = Zeroizing::new(vec![0; 65536]);
    while Instant::now() < end {
        check(cancel)?;
        let Some(n) = dev.read(&mut buf, end, cancel)? else {
            break;
        };
        if n == 0 {
            return Err(DRIVER.into());
        }
        if out.len() + n > MAX {
            return Err(LIMIT.into());
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

pub(super) fn listen(
    vid: u16,
    pid: u16,
    duration_ms: u32,
    cancelled: &AtomicBool,
) -> Result<Trace, String> {
    check(cancelled)?;
    if vid == 0 || !(1..=10_000).contains(&duration_ms) {
        return Err(BAD.into());
    }
    match status() {
        "missing" => return Err(MISSING.into()),
        "access" => return Err(ACCESS.into()),
        _ => {}
    }
    let setup_by = Instant::now() + Duration::from_secs(2);
    let selected = topology::target(vid, pid)?;
    let filter = address_filter(selected.address)?;
    let mut dev = open_filter(&selected.root)?;
    check(cancelled)?;
    dev.control(SNAPLEN, &4096u32.to_le_bytes(), &mut [])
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
    dev.control(START, &filter, &mut []).ok_or(DRIVER)?;
    let result = collect(&mut dev, duration_ms, cancelled);
    // Stop even on read errors, deadline, overflow or cancellation. Closing
    // the exclusive owner also clears the driver filter and frees its queue.
    let stopped = dev.control(STOP, &[], &mut []);
    drop(dev);
    let mut pcap = result?;
    stopped.ok_or(DRIVER)?;
    check(cancelled)?;
    if topology::target(vid, pid)? != selected {
        return Err(TARGET.into());
    }
    check(cancelled)?;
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
            listen(0x3547, 0x411, 3000, &flag).err().as_deref(),
            Some(CANCEL)
        );
        flag.store(false, Ordering::Release);
        for ms in [0, 10_001, u32::MAX] {
            assert_eq!(listen(0x3547, 0x411, ms, &flag).err().as_deref(), Some(BAD));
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
}
