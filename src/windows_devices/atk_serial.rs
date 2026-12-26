//! Exclusive Windows virtual COM port transport. Restore host parameters on drop.
use super::pnp::Devices;
use crate::Device;
use crate::hid::system;
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Devices::{Communication::*, HumanInterfaceDevice::GUID_DEVINTERFACE_HID},
        Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, OPEN_EXISTING, ReadFile, WriteFile},
        System::Diagnostics::ToolHelp::*,
    },
    core::GUID,
};
const COMPORT: GUID = GUID::from_u128(0x86e0d1e0_8089_11d0_9ce4_08003e301f73);

fn model(instance: &str) -> Option<u16> {
    let (vendor, pid) = super::usb_product(instance)?;
    let [vid, _] = system::serial(pid)?.1.serial_product()?;
    (vendor == vid).then_some(pid)
}
fn ignored(pid: u16) -> bool {
    system::serial(pid)
        .and_then(|(_, v)| v.serial_product())
        .is_none_or(|[v, p]| crate::hid::ignored(v, p))
}
fn ready(vid: u16, pid: u16, exclusive: &str) -> bool {
    let Some(hids) = Devices::present(Some(&GUID_DEVINTERFACE_HID)) else {
        return false;
    };
    if !hids.nodes().any(|node| {
        node.instance()
            .is_some_and(|id| id.starts_with(&format!(r"HID\VID_{vid:04X}&PID_{pid:04X}")))
            && !node.has_problem()
    }) {
        return false;
    }
    // Never contend with Synapse. A failed process snapshot is treated as busy.
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            return false;
        }
        let _snapshot = OwnedHandle::from_raw_handle(h);
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(h, &mut e) == 0 {
            return false;
        }
        loop {
            if super::pnp::wide_str(&e.szExeFile)
                .to_ascii_lowercase()
                .starts_with(exclusive)
            {
                return false;
            }
            if Process32NextW(h, &mut e) == 0 {
                return windows_sys::Win32::Foundation::GetLastError()
                    == windows_sys::Win32::Foundation::ERROR_NO_MORE_FILES;
            }
        }
    }
}
pub fn enumerate() -> Vec<(u16, String)> {
    let Some(list) = Devices::present(Some(&COMPORT)) else {
        return Vec::new();
    };
    list.interfaces(COMPORT)
        .filter_map(|(path, node)| {
            let pid = model(&node.instance()?)?;
            (!node.has_problem() && !ignored(pid)).then_some((pid, path))
        })
        .collect()
}
struct Port {
    handle: OwnedHandle,
    saved: DCB,
    timeouts: COMMTIMEOUTS,
}
impl Drop for Port {
    fn drop(&mut self) {
        unsafe {
            SetCommState(self.handle.as_raw_handle(), &self.saved);
            SetCommTimeouts(self.handle.as_raw_handle(), &self.timeouts);
        }
    }
}
impl Port {
    fn open(
        path: &str,
        [baud, interval, multiplier, read, write]: [u32; 5],
        preserve: bool,
    ) -> Option<Self> {
        let name: Vec<_> = path.encode_utf16().chain([0]).collect();
        // SAFETY: all API calls are synchronous, the handle is exclusively
        // owned by Port and dropped even when serial configuration fails.
        unsafe {
            let h = CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            );
            if h == INVALID_HANDLE_VALUE || h.is_null() {
                return None;
            }
            let handle = OwnedHandle::from_raw_handle(h);
            let mut saved = DCB {
                DCBlength: size_of::<DCB>() as u32,
                ..Default::default()
            };
            let mut timeouts = COMMTIMEOUTS::default();
            if GetCommState(h, &mut saved) == 0 || GetCommTimeouts(h, &mut timeouts) == 0 {
                return None;
            }
            let port = Self {
                handle,
                saved,
                timeouts,
            };
            let mode = DCB {
                BaudRate: baud,
                ByteSize: 8,
                Parity: NOPARITY,
                StopBits: ONESTOPBIT,
                // Preserve Razer's DTR and RTS. Sony and ATK use both enabled.
                _bitfield: if preserve {
                    1 | (saved._bitfield & 0x3030)
                } else {
                    1 | (1 << 4) | (1 << 12)
                },
                ..saved
            };
            let limits = COMMTIMEOUTS {
                ReadIntervalTimeout: interval,
                ReadTotalTimeoutMultiplier: multiplier,
                ReadTotalTimeoutConstant: read,
                WriteTotalTimeoutConstant: write,
                ..Default::default()
            };
            if SetCommState(h, &mode) == 0 || SetCommTimeouts(h, &limits) == 0 {
                return None;
            }
            Some(port)
        }
    }
    fn exchange<T>(
        &self,
        frame: &[u8],
        timeout: u64,
        parse: impl Fn(&[u8]) -> Option<T>,
    ) -> Option<T> {
        let h = self.handle.as_raw_handle();
        let mut n = 0;
        if unsafe { WriteFile(h, frame.as_ptr(), frame.len() as u32, &mut n, null_mut()) } == 0
            || n as usize != frame.len()
        {
            return None;
        }
        let end = Instant::now() + Duration::from_millis(timeout);
        let mut buf = Vec::new();
        while Instant::now() < end && buf.len() < 4096 {
            let mut bytes = [0; 128];
            if unsafe { ReadFile(h, bytes.as_mut_ptr(), 128, &mut n, null_mut()) } == 0 {
                return None;
            }
            buf.extend_from_slice(&bytes[..n as usize]);
            if let Some(value) = parse(&buf) {
                return Some(value);
            }
        }
        None
    }
}
pub fn read(pid: u16, path: &str) -> Option<Device> {
    let (id, rule) = system::serial(pid)?;
    let src = rule.source()?;
    let [v, p] = src.product?;
    if ignored(pid) || (!src.exclusive.is_empty() && !ready(v, p, &src.exclusive)) {
        return None;
    }
    let port = Port::open(path, src.serial?, !src.exclusive.is_empty())?;
    let mut d = rule.stream(|q, ms, parse| port.exchange(q, ms, parse))?;
    d.library_id = Some(id);
    Some(d)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serial_scope() {
        for pid in [0x0861, 0x0871, 0x0881] {
            assert_eq!(
                model(&format!(r"USB\VID_3206&PID_{pid:04X}&MI_00\AB")),
                Some(pid)
            );
            assert_eq!(
                model(&format!(r"USB\VID_373B&PID_{pid:04X}&MI_00\AB")),
                None
            );
            let (_, f) = system::serial(pid).unwrap();
            let run = |state, level, n| {
                f.stream(|q, _, parse| {
                    let mut reply = [0u8; 64];
                    reply[2] = q[2];
                    reply[4] = if q[2] == 4 { state } else { level };
                    parse(&reply[..n])
                })
            };
            let d = run(1, 0x80 | 69, 64).unwrap();
            assert_eq!((d.percent, d.charging), (69, true));
            assert!(run(1, 105, 64).is_none_or(|d| !d.live()));
            assert!(run(0, 91, 64).is_none_or(|d| !d.live()));
            assert!(run(2, 91, 64).is_none());
            assert!(run(1, 91, 63).is_none());
        }
        assert_eq!(model(r"USB\VID_054C&PID_0E53&MI_00\AB"), Some(0x0e53));
        assert_eq!(model(r"USB\VID_+54C&PID_0E53&MI_00\AB"), None);
        assert_eq!(model(r"USB\VID_054C&PID_+E53&MI_00\AB"), None);
        assert_eq!(model(r"USB\VID_373B&PID_11CB&MI_02\AB"), Some(0x11cb));
        assert_eq!(model(r"USB\VID_373B&PID_12030\AB"), None);
        assert_eq!(model(r"USB\VID_373B&PID_1205\AB"), None);
        assert_eq!(model(r"USB\VID_373C&PID_1203\AB"), None);
    }
}
