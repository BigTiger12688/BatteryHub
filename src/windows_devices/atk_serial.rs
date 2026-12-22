//! ATK N9 Pro / Ultra (first generation) use a 64-byte virtual COM protocol.
//! Sony INZONE H9/H7 receivers use the Sony HCI envelope without the HID prefix.
//! Kraken V3 Pro needs both HID and serial interfaces, with Synapse absent.
//! Match the USB hardware ID before opening any COM interface. Acquire exclusive
//! access, restore the host's serial parameters, never send settings commands.
use super::{earbuds::Level, pnp::Devices};
use crate::Device;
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
    if let Some(suffix) = instance.strip_prefix(r"USB\VID_1532&PID_052C")
        && suffix.starts_with(['&', '\\'])
    {
        return Some(0x052c);
    }
    if let Some(suffix) = instance.strip_prefix(r"USB\VID_054C&PID_0E53")
        && suffix.starts_with(['&', '\\'])
    {
        return Some(0x0e53);
    }
    let id = instance
        .strip_prefix(r"USB\VID_373B&PID_")?
        .split(['&', '\\'])
        .next()?;
    if id.len() != 4 {
        return None;
    }
    let pid = u16::from_str_radix(id, 16).ok()?;
    matches!(pid, 0x11cb | 0x11ca | 0x1204 | 0x1203).then_some(pid)
}
fn ignored(pid: u16) -> bool {
    crate::hid::ignored(
        match pid {
            0x0e53 => 0x054c,
            0x052c => 0x1532,
            _ => 0x373b,
        },
        pid,
    )
}

fn kraken_ready() -> bool {
    let Some(hids) = Devices::present(Some(&GUID_DEVINTERFACE_HID)) else {
        return false;
    };
    if !hids.nodes().any(|node| {
        node.instance()
            .is_some_and(|id| id.starts_with(r"HID\VID_1532&PID_052C"))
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
                .starts_with("razer synapse")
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
    fn open(path: &str, pid: u16) -> Option<Self> {
        let sony = pid == 0x0e53;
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
                BaudRate: if sony { 460800 } else { 9600 },
                ByteSize: 8,
                Parity: NOPARITY,
                StopBits: ONESTOPBIT,
                // Preserve Razer's DTR and RTS. Sony and ATK use both enabled.
                _bitfield: if pid == 0x052c {
                    1 | (saved._bitfield & 0x3030)
                } else {
                    1 | (1 << 4) | (1 << 12)
                },
                ..saved
            };
            let limits = COMMTIMEOUTS {
                ReadIntervalTimeout: if sony { u32::MAX } else { 50 },
                ReadTotalTimeoutMultiplier: if sony { u32::MAX } else { 0 },
                ReadTotalTimeoutConstant: if pid == 0x052c { 200 } else { 300 },
                WriteTotalTimeoutConstant: if sony { 1000 } else { 300 },
                ..Default::default()
            };
            if SetCommState(h, &mode) == 0 || SetCommTimeouts(h, &limits) == 0 {
                return None;
            }
            Some(port)
        }
    }
    fn request(&self, sub: u8) -> Option<u8> {
        let mut frame = [0u8; 64];
        frame[..3].copy_from_slice(&[2, 0, sub]);
        self.exchange(&frame, 800, |buf| reply(buf, sub))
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
fn sony_reply(mut buf: &[u8], id: u16) -> Option<(bool, u8)> {
    while !buf.is_empty() {
        let n = match buf[0] {
            4 => 3 + usize::from(*buf.get(2)?),
            1 => 4 + usize::from(*buf.get(3)?),
            _ => {
                buf = &buf[1..];
                continue;
            }
        };
        let (packet, remaining) = buf.split_at_checked(n)?;
        if n >= 14
            && packet[0] == 4
            && let Some([status, level, ..]) = crate::hid::sony_body(packet, id)
            && (*level <= 100 || *level == 255)
        {
            return Some((*status != 0, *level));
        }
        buf = remaining;
    }
    None
}
fn inzone(port: Port) -> Option<Device> {
    use std::sync::atomic::{AtomicU16, Ordering};
    static ID: AtomicU16 = AtomicU16::new(2);
    let tid = ID.fetch_add(1, Ordering::Relaxed).max(2);
    let (charging, level) = port.exchange(&crate::hid::sony_request(tid)[2..], 1500, |v| {
        sony_reply(v, tid)
    })?;
    Some(Device {
        key: "inzone:0E53".into(),
        name: "Sony INZONE H9 / H7".into(),
        kind: "headset".into(),
        via: crate::hid::WIRELESS.into(),
        connected: level != 255,
        percent: if level == 255 { -1 } else { level.into() },
        charging,
        grace_sec: 3600,
        ..Device::default()
    })
}
fn reply(buf: &[u8], sub: u8) -> Option<u8> {
    buf.as_chunks::<64>()
        .0
        .iter()
        .find(|f| f[1] == 0 && f[2] == sub)
        .map(|f| f[4])
}
fn kraken_status(mut buf: &[u8]) -> Option<Level> {
    while let Some(start) = buf.iter().position(|b| *b == 4) {
        let f = &buf[start..];
        let (packet, rest) = f.split_at_checked(3 + *f.get(2)? as usize)?;
        if let [
            4,
            0x0e,
            0x1c,
            1,
            0xf3,
            0xff,
            _,
            2,
            0x20,
            0x24,
            flags,
            _,
            _,
            pct,
            ..,
        ] = packet
            && let Some(value) = Level::new(*pct, *flags & 4 != 0)
        {
            return Some(value);
        }
        buf = rest;
    }
    None
}
fn kraken(port: Port) -> Device {
    let mut request = [0; 28];
    request[..7].copy_from_slice(&[1, 0xf3, 0xff, 0x18, 2, 0x20, 0x24]);
    let status = port.exchange(&request, 700, kraken_status);
    Device {
        key: "razer:kraken-v3-pro".into(),
        name: "Razer Kraken V3 Pro".into(),
        kind: "headset".into(),
        via: crate::hid::WIRELESS.into(),
        connected: status.is_some(),
        percent: status.map_or(-1, |v| v.percent.into()),
        charging: status.is_some_and(|l| l.charging),
        grace_sec: 300,
        ..Device::default()
    }
}
pub fn read(pid: u16, path: &str) -> Option<Device> {
    if ignored(pid) || (pid == 0x052c && !kraken_ready()) {
        return None;
    }
    let port = Port::open(path, pid)?;
    if pid == 0x052c {
        return Some(kraken(port));
    }
    if pid == 0x0e53 {
        return inzone(port);
    }
    let connected = port.request(4)? == 1;
    let battery = if connected {
        port.request(3).and_then(Level::packed)
    } else {
        None
    };
    Some(Device {
        key: format!("atk-serial:{pid:04X}"),
        kind: "headset".into(),
        name: if matches!(pid, 0x11ca | 0x11cb) {
            "ATK N9 Pro"
        } else {
            "ATK N9 Ultra"
        }
        .into(),
        via: if matches!(pid, 0x11ca | 0x1203) {
            "USB cable"
        } else {
            crate::hid::WIRELESS
        }
        .into(),
        connected,
        percent: battery.map_or(-1, |v| v.percent.into()),
        charging: battery.is_some_and(|v| v.charging),
        ..Device::default()
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kraken_validates_hci_status() {
        let mut data = [0; 31];
        data[..14].copy_from_slice(&[4, 0x0e, 0x1c, 1, 0xf3, 255, 0, 2, 0x20, 0x24, 4, 0, 0, 55]);
        assert_eq!(kraken_status(&data), Level::new(55, true));
        assert_eq!(kraken_status(&data[..30]), None);
        data[13] = 255;
        assert_eq!(kraken_status(&data), None);
    }
    #[test]
    fn serial_scope() {
        assert_eq!(model(r"USB\VID_054C&PID_0E53&MI_00\AB"), Some(0x0e53));
        assert_eq!(model(r"USB\VID_373B&PID_11CB&MI_02\AB"), Some(0x11cb));
        assert_eq!(model(r"USB\VID_373B&PID_12030\AB"), None);
        assert_eq!(model(r"USB\VID_373B&PID_1205\AB"), None);
        assert_eq!(model(r"USB\VID_373C&PID_1203\AB"), None);
    }
    #[test]
    fn serial_hci_filters_noise_echo_and_transaction() {
        let mut buf = vec![0, 0];
        buf.extend_from_slice(&crate::hid::sony_request(2)[2..]);
        buf.extend([4, 0xff, 11, 0, 0x96, 0xc3, 0x14, 4, 0x10, 2, 0, 0, 50, 0xb5]);
        assert_eq!(sony_reply(&buf, 2), Some((false, 50)));
        assert_eq!(sony_reply(&buf, 3), None);
        buf.pop();
        assert_eq!(sony_reply(&buf, 2), None);
    }
    #[test]
    fn skip_unsolicited() {
        let mut stream = [0; 128];
        stream[2] = 4;
        stream[66] = 3;
        stream[68] = 0x95;
        assert_eq!(reply(&stream[..127], 3), None);
        assert_eq!(
            reply(&stream, 3).and_then(Level::packed),
            Level::new(21, true)
        );
    }
}
