//! DualShock 4 and DualSense Bluetooth reports. Keep the default passive.
//! A calibration GET can change the input format until the next connection.
use super::{Device, DeviceInfo, HidApi};
use crate::windows_devices::pnp::{self, Devices};
use std::{
    os::windows::io::AsRawHandle,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Devices::{
    HumanInterfaceDevice::{GUID_DEVINTERFACE_HID, HidD_GetFeature},
    Properties::{DEVPKEY_DeviceContainer_IsConnected, DEVPROP_TYPE_BOOLEAN},
};

static ENABLED: AtomicBool = AtomicBool::new(false);
pub(crate) fn enable(on: bool) {
    ENABLED.store(on, Ordering::Relaxed)
}
pub(super) fn bluetooth_pad(info: &DeviceInfo) -> bool {
    info.vendor_id() == 0x054c
        && matches!(
            info.product_id(),
            0x05c4 | 0x09cc | 0x0ba0 | 0x0ce6 | 0x0df2
        )
        && (info.usage_page(), info.usage()) == (1, 5)
        && matches!(info.bus_type(), hidapi::BusType::Bluetooth)
}
fn connected(path: &str) -> Option<bool> {
    let list = Devices::present(Some(&GUID_DEVINTERFACE_HID))?;
    let (_, node) = list
        .interfaces(GUID_DEVINTERFACE_HID)
        .find(|(p, _)| p.eq_ignore_ascii_case(path))?;
    Some(node.value::<1>(DEVPKEY_DeviceContainer_IsConnected, DEVPROP_TYPE_BOOLEAN)?[0] != 0)
}

fn switch(path: &str, len: u16) -> bool {
    if !(2..=1024).contains(&len) || !super::traffic::reserve() {
        return false;
    }
    let Some(handle) = pnp::open_raw(path, 0) else {
        return false;
    };
    let mut data = vec![0u8; usize::from(len)];
    data[0] = 5;
    super::meter::active();
    // SAFETY: zero-access handle is owned here, and the buffer exactly
    // covers the feature length of the previously selected gamepad.
    super::traffic::io(false)
        && unsafe {
            HidD_GetFeature(
                handle.as_raw_handle(),
                data.as_mut_ptr().cast(),
                u32::from(len),
            )
        }
}

fn reduced(enabled: bool, attempted: bool, r: &[u8]) -> bool {
    enabled && !attempted && r.len() >= 10 && r[0] == 1
}
pub(super) fn poll(
    api: &HidApi,
    info: &DeviceInfo,
    len: u16,
    decode: impl Fn(&[u8]) -> Option<Device>,
) -> Result<Device, bool> {
    let path = info.path().to_str().map_err(|_| true)?;
    let online = connected(path);
    if online == Some(false) {
        return Err(false);
    }
    let dev = super::access::open(info, api).map_err(|_| true)?;
    super::meter::listening();
    for attempted in [false, true] {
        let mut changed = false;
        let result = super::listen_until(
            &dev,
            500,
            |r| {
                if let Some(d) = decode(r) {
                    return Some(Some(d));
                }
                if reduced(ENABLED.load(Ordering::Relaxed), attempted, r) {
                    changed = switch(path, len);
                    return Some(None);
                }
                None
            },
            false,
        );
        if let Some(Some(d)) = result {
            return Ok(d);
        }
        if !changed {
            break;
        }
    }
    // Silence alone does not establish that the Bluetooth link dropped.
    Err(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switch_only_from_an_opted_in_reduced_input_once() {
        assert!(!reduced(false, false, &[1; 15]));
        assert!(reduced(true, false, &[1; 15]));
        assert!(!reduced(true, true, &[1; 15]));
        for r in [&[1u8; 9][..], &[0x31; 78], &[0x11; 78], &[]] {
            assert!(!reduced(true, false, r))
        }
    }
}
