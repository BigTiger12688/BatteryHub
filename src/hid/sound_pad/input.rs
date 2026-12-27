//! Some Airoha receivers expose fresh data only on USB GET_REPORT, never
//! on the interrupt endpoint. Keep a single handle for the entire transaction.
use super::*;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

pub(in crate::hid) struct Control {
    file: OwnedHandle,
}

impl Control {
    pub(in crate::hid) fn write(&self, bytes: &[u8]) -> Option<()> {
        use windows_sys::Win32::Storage::FileSystem::WriteFile;
        let n = u32::try_from(bytes.len()).ok()?;
        crate::hid::traffic::io(true).then_some(())?;
        let mut sent = 0;
        // SAFETY: the handle is synchronous and borrows bytes for this call.
        let ok = unsafe {
            WriteFile(
                self.file.as_raw_handle(),
                bytes.as_ptr(),
                n,
                &mut sent,
                std::ptr::null_mut(),
            )
        };
        (ok != 0 && sent == n).then_some(())
    }
    pub(in crate::hid) fn open(_api: &HidApi, info: &DeviceInfo) -> Option<Self> {
        {
            use windows_sys::Win32::{
                Foundation::{GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
                Storage::FileSystem::{
                    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
                },
            };
            let path: Vec<u16> = info
                .path()
                .to_str()
                .ok()?
                .encode_utf16()
                .chain([0])
                .collect();
            // SAFETY: HID enumeration supplied the path, held and terminated
            // above. No creation, exclusive access, or asynchronous operations.
            let raw = crate::hid::access::opening(
                (info.vendor_id(), info.product_id()),
                || unsafe {
                    CreateFileW(
                        path.as_ptr(),
                        GENERIC_READ | GENERIC_WRITE,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        std::ptr::null(),
                        OPEN_EXISTING,
                        0,
                        std::ptr::null_mut(),
                    )
                },
                |h| *h == INVALID_HANDLE_VALUE,
            )?;
            if raw == INVALID_HANDLE_VALUE {
                return None;
            }
            // SAFETY: this successful CreateFileW handle has exactly one owner.
            Some(Self {
                file: unsafe { OwnedHandle::from_raw_handle(raw) },
            })
        }
    }

    pub(in crate::hid) fn input(&self, id: u8, size: usize) -> Option<Vec<u8>> {
        if !(1..=1024).contains(&size) {
            return None;
        }
        let mut data = vec![0; size];
        crate::hid::traffic::io(false).then_some(())?;
        data[0] = id;
        {
            use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetInputReport;
            // SAFETY: data is writable for size bytes, and file outlives the call.
            if !unsafe {
                HidD_GetInputReport(
                    self.file.as_raw_handle(),
                    data.as_mut_ptr().cast(),
                    size as u32,
                )
            } {
                return None;
            }
        }
        (data.first() == Some(&id)).then_some(data)
    }

    // hidapi 2.6.7 windows-native pads SET_OUTPUT_REPORT against the feature
    // length. These control channels frequently have zero feature bytes.
    pub(in crate::hid) fn output(&self, bytes: &[u8]) -> Option<()> {
        {
            use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_SetOutputReport;
            crate::hid::traffic::io(true).then_some(())?;
            let mut data = bytes.to_vec();
            let n = u32::try_from(data.len()).ok()?;
            // SAFETY: this synchronous call has a complete HID output report.
            unsafe { HidD_SetOutputReport(self.file.as_raw_handle(), data.as_mut_ptr().cast(), n) }
                .then_some(())
        }
    }
}
