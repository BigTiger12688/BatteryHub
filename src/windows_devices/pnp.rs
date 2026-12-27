//! Small, owning SetupAPI wrappers shared by the Bluetooth and HID scanners.
use super::opaque_id;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, Properties::*},
    Foundation::{DEVPROPKEY, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
};
use windows_sys::core::GUID;

/// A missing ID, a sentinel, or the computer's own shared container cannot
/// identify one peripheral. Treat all three as ambiguous for link decisions.
pub(crate) fn peripheral_container(group: &str) -> bool {
    let Some(id) = group.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return false;
    };
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
        && id != "00000000-0000-0000-0000-000000000000"
        && !id.eq_ignore_ascii_case("00000000-0000-0000-FFFF-FFFFFFFFFFFF")
        && !id.eq_ignore_ascii_case("FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF")
}

pub(super) fn wide_str(buf: &[u16]) -> String {
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub(crate) fn open(path: &str, access: u32) -> Option<OwnedHandle> {
    if let Some((pair, _)) = crate::hid::discovery::identity(path) {
        return crate::hid::access::opening(pair, || open_raw(path, access), Option::is_none)?;
    }
    open_raw(path, access)
}
pub(crate) fn open_raw(path: &str, access: u32) -> Option<OwnedHandle> {
    let name: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: name is NUL terminated and CreateFileW returns a new owned handle.
    let h = unsafe {
        CreateFileW(
            name.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return None;
    }
    Some(unsafe { OwnedHandle::from_raw_handle(h) })
}

pub(crate) struct Devices(HDEVINFO);

impl Drop for Devices {
    fn drop(&mut self) {
        // SAFETY: only Devices owns the SetupAPI list, all Node borrows have ended.
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn info() -> SP_DEVINFO_DATA {
    SP_DEVINFO_DATA {
        cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    }
}

impl Devices {
    pub fn present(interface: Option<&GUID>) -> Option<Self> {
        let (guid, flags) = match interface {
            Some(class) => (std::ptr::from_ref(class), DIGCF_DEVICEINTERFACE),
            None => (null(), DIGCF_ALLCLASSES),
        };
        let list = unsafe { SetupDiGetClassDevsW(guid, null(), null_mut(), flags | DIGCF_PRESENT) };
        (list != -1).then(|| Self(list))
    }

    pub fn nodes(&self) -> impl Iterator<Item = Node<'_>> {
        (0..).map_while(|index| {
            let mut data = info();
            let ok = unsafe { SetupDiEnumDeviceInfo(self.0, index, &mut data) };
            (ok != 0).then_some(Node(self, data))
        })
    }

    pub fn interfaces(&self, class: GUID) -> impl Iterator<Item = (String, Node<'_>)> {
        (0..)
            .map_while(move |index| {
                let mut iface = SP_DEVICE_INTERFACE_DATA {
                    cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                    ..Default::default()
                };
                let ok = unsafe {
                    SetupDiEnumDeviceInterfaces(self.0, null(), &class, index, &mut iface)
                };
                (ok != 0).then_some(iface)
            })
            .filter_map(|iface| self.detail(&iface))
    }

    fn detail(&self, iface: &SP_DEVICE_INTERFACE_DATA) -> Option<(String, Node<'_>)> {
        let mut bytes = 0;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(self.0, iface, null_mut(), 0, &mut bytes, null_mut());
        }
        let size = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        if !(size..=65536).contains(&bytes) {
            return None;
        }
        // DevicePath is a flexible UTF-16 array immediately after cbSize, even
        // on x64 where the structure has two trailing bytes of padding.
        let mut buf = vec![0_u32; bytes.div_ceil(4) as usize];
        buf[0] = size;
        let mut data = info();
        // SAFETY: the storage has DWORD alignment, holds the requested number
        // of bytes and is only accessed as UTF-16 after SetupAPI returns.
        let ok = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                self.0,
                iface,
                buf.as_mut_ptr().cast(),
                bytes,
                null_mut(),
                &mut data,
            )
        };
        if ok == 0 {
            return None;
        }
        let path = unsafe {
            std::slice::from_raw_parts(buf[1..].as_ptr().cast::<u16>(), (bytes as usize - 4) / 2)
        };
        Some((wide_str(path), Node(self, data)))
    }
}

pub(crate) struct Node<'a>(&'a Devices, SP_DEVINFO_DATA);

impl Node<'_> {
    pub fn instance(&self) -> Option<String> {
        let mut buf = [0_u16; 512];
        let ok = unsafe {
            SetupDiGetDeviceInstanceIdW(
                self.0.0,
                &self.1,
                buf.as_mut_ptr(),
                buf.len() as u32,
                null_mut(),
            )
        };
        (ok != 0).then(|| wide_str(&buf).to_ascii_uppercase())
    }

    pub fn has_problem(&self) -> bool {
        let (mut status, mut problem) = (0, 0);
        let result = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, self.1.DevInst, 0) };
        result == CR_SUCCESS && status & DN_HAS_PROBLEM != 0
    }

    fn property(&self, key: DEVPROPKEY, buf: &mut [u8]) -> Option<(DEVPROPTYPE, usize)> {
        let (mut ty, mut size) = (0, 0);
        // SAFETY: self borrows the device list whose node is being queried,
        // and the passed buffer size always matches the writable byte slice.
        let ok = unsafe {
            SetupDiGetDevicePropertyW(
                self.0.0,
                &self.1,
                &key,
                &mut ty,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut size,
                0,
            )
        };
        (ok != 0 && size as usize <= buf.len()).then_some((ty, size as usize))
    }

    pub fn value<const N: usize>(&self, key: DEVPROPKEY, ty: DEVPROPTYPE) -> Option<[u8; N]> {
        let mut buf = [0_u8; N];
        (self.property(key, &mut buf)? == (ty, N)).then_some(buf)
    }

    pub fn string(&self, key: DEVPROPKEY) -> Option<String> {
        let mut buf = [0_u8; 1024];
        let (ty, len) = self.property(key, &mut buf)?;
        if !matches!(ty, DEVPROP_TYPE_STRING | DEVPROP_TYPE_STRING_LIST) {
            return None;
        }
        let units: Vec<_> = buf[..len]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let s = wide_str(&units);
        (!s.is_empty()).then_some(s)
    }

    pub fn container(&self, fallback: &str) -> String {
        let Some(b) = self
            .value::<16>(DEVPKEY_Device_ContainerId, DEVPROP_TYPE_GUID)
            .filter(|b| *b != [0; 16])
        else {
            return opaque_id(fallback);
        };
        let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = b;
        format!(
            "{{{d:02X}{c:02X}{b:02X}{a:02X}-{f:02X}{e:02X}-{h:02X}{g:02X}-{i:02X}{j:02X}-{k:02X}{l:02X}{m:02X}{n:02X}{o:02X}{p:02X}}}"
        )
    }
}
