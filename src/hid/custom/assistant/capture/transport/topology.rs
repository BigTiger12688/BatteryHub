//! Bind a unique present physical USB device to its own hub port and root.
//! A PnP port number is NOT the address assigned by the USB host controller.
use super::{TARGET, io::Device};
use std::mem::offset_of;
use windows_sys::{
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT,
                CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_IDW,
                CM_Get_Device_Interface_ListW, CM_Get_Parent, CM_Locate_DevNodeW, CR_SUCCESS,
                MAX_DEVICE_ID_LEN,
            },
            Properties::{
                DEVPKEY_Device_Address, DEVPKEY_Device_LastArrivalDate, DEVPROP_TYPE_FILETIME,
                DEVPROP_TYPE_UINT32,
            },
            Usb::{
                DeviceConnected, GUID_DEVINTERFACE_USB_HUB,
                IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION,
                IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX, USB_DESCRIPTOR_REQUEST,
                USB_DEVICE_DESCRIPTOR as Descriptor,
                USB_NODE_CONNECTION_INFORMATION_EX as Connection,
            },
        },
        Foundation::{DEVPROPKEY, GENERIC_WRITE},
    },
    core::w,
};

#[derive(PartialEq, Eq)]
pub(super) struct Target {
    instance: u32,
    arrival: [u8; 8],
    parent: String,
    port: u32,
    pub(super) root: String,
    pub(super) address: u16,
    pub(super) config: Vec<u8>,
}

fn find_unique(entries: &[u16], vid: u16, pid: u16) -> Option<u32> {
    // Match the physical device ID, excluding &MI_XX interface devnodes.
    let expected = format!("USB\\VID_{vid:04X}&PID_{pid:04X}\\");
    let mut matches = entries.split(|&w| w == 0).filter(|s| {
        s.get(..expected.len())
            .is_some_and(|prefix| String::from_utf16_lossy(prefix).eq_ignore_ascii_case(&expected))
    });
    let id = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let mut node = 0;
    // SAFETY: Each input entry is NUL-terminated in the original multi-SZ.
    let name: Vec<_> = id.iter().copied().chain([0]).collect();
    (unsafe { CM_Locate_DevNodeW(&mut node, name.as_ptr(), 0) } == CR_SUCCESS).then_some(node)
}

fn property<const N: usize>(node: u32, key: &DEVPROPKEY, expected: u32) -> Option<[u8; N]> {
    let mut buf = [0; N];
    let mut ty = 0;
    let mut size = N as u32;
    // SAFETY: The caller supplies the key, buffer size and typed output storage.
    let status =
        unsafe { CM_Get_DevNode_PropertyW(node, key, &mut ty, buf.as_mut_ptr(), &mut size, 0) };
    (status == CR_SUCCESS && ty == expected && size == N as u32).then_some(buf)
}

fn hub_paths(mut node: u32) -> Option<(String, String)> {
    let mut first = None;
    let mut last = None;
    // Maximum USB tier depth includes the root and the selected device.
    for _ in 0..8 {
        let mut id = [0; MAX_DEVICE_ID_LEN as usize];
        let mut paths = [0; 4096];
        // SAFETY: These Configuration Manager calls accept writable buffers
        // with lengths expressed in UTF-16 code units.
        unsafe {
            if CM_Get_Parent(&mut node, node, 0) != CR_SUCCESS
                || CM_Get_Device_IDW(node, id.as_mut_ptr(), MAX_DEVICE_ID_LEN, 0) != CR_SUCCESS
                || CM_Get_Device_Interface_ListW(
                    &GUID_DEVINTERFACE_USB_HUB,
                    id.as_ptr(),
                    paths.as_mut_ptr(),
                    paths.len() as u32,
                    0,
                ) != CR_SUCCESS
            {
                return None;
            }
        }
        if paths[0] == 0 {
            return Some((first?, last?));
        }
        let mut iter = paths.split(|&x| x == 0);
        let path = String::from_utf16(iter.next()?).ok()?;
        if !iter.next()?.is_empty() {
            return None;
        }
        first.get_or_insert_with(|| path.clone());
        last = Some(path);
    }
    None
}

fn word(raw: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([raw[offset], raw[offset + 1]])
}

fn connection(raw: &[u8], vid: u16, pid: u16) -> Option<(u16, u8, u8)> {
    // Read byte slices instead of casting untrusted data to a packed struct
    // containing a Rust bool and a trailing flexible array.
    if raw.len() < offset_of!(Connection, PipeList) {
        return None;
    }
    let descriptor = &raw[offset_of!(Connection, DeviceDescriptor)..];
    let status = offset_of!(Connection, ConnectionStatus);
    let address = word(raw, offset_of!(Connection, DeviceAddress));
    let current = raw[offset_of!(Connection, CurrentConfigurationValue)];
    let count = descriptor[offset_of!(Descriptor, bNumConfigurations)];
    if raw[status..status + 4] != DeviceConnected.to_le_bytes()
        || raw[offset_of!(Connection, DeviceIsHub)] != 0
        || descriptor[..2] != [18, 1]
        || word(descriptor, offset_of!(Descriptor, idVendor)) != vid
        || word(descriptor, offset_of!(Descriptor, idProduct)) != pid
        || !(1..=127).contains(&address)
        || current == 0
        || !(1..=16).contains(&count)
    {
        return None;
    }
    Some((address, current, count))
}

const BODY: usize = offset_of!(USB_DESCRIPTOR_REQUEST, Data);

fn descriptor(hub: &mut Device, port: u32, index: u8, size: u16) -> Option<Vec<u8>> {
    // USB_DESCRIPTOR_REQUEST followed by exactly the space requested. Its
    // windows-sys binding represents the flexible Data member as [u8; 1].
    let mut request = vec![0; BODY + usize::from(size)];
    request[..4].copy_from_slice(&port.to_le_bytes());
    request[4..8].copy_from_slice(&[0x80, 6, index, 2]);
    request[10..12].copy_from_slice(&size.to_le_bytes());
    let mut reply = vec![0; request.len()];
    let n = hub.control(
        IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION,
        &request,
        &mut reply,
    )?;
    if n != request.len() || reply[BODY..BODY + 2] != [9, 2] {
        return None;
    }
    Some(reply.split_off(BODY))
}

fn active_config(hub: &mut Device, port: u32, current: u8, count: u8) -> Option<Vec<u8>> {
    // bConfigurationValue is a selector, not an index.
    for index in 0..count {
        let header = descriptor(hub, port, index, 9)?;
        if header[5] == current {
            let len = word(&header, 2);
            if len < 9 {
                return None;
            }
            let full = descriptor(hub, port, index, len)?;
            return full.starts_with(&header).then_some(full);
        }
    }
    None
}

fn resolve(vid: u16, pid: u16) -> Option<Target> {
    let mut ids = vec![0; 65536];
    // SAFETY: Statically terminated enumerator name, bounded multi-SZ output.
    if unsafe {
        CM_Get_Device_ID_ListW(
            w!("USB"),
            ids.as_mut_ptr(),
            ids.len() as u32,
            CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT,
        )
    } != CR_SUCCESS
    {
        return None;
    }
    let instance = find_unique(&ids, vid, pid)?;
    let arrival = property(
        instance,
        &DEVPKEY_Device_LastArrivalDate,
        DEVPROP_TYPE_FILETIME,
    )?;
    let port = u32::from_le_bytes(property(
        instance,
        &DEVPKEY_Device_Address,
        DEVPROP_TYPE_UINT32,
    )?);
    if !(1..=255).contains(&port) {
        return None;
    }
    let (parent, root) = hub_paths(instance)?;
    // USBHUB requires GENERIC_WRITE even for these two read-only IOCTLs.
    let mut hub = Device::open(&parent, GENERIC_WRITE, false)?;
    let mut req = [0; 1024];
    req[..4].copy_from_slice(&port.to_le_bytes());
    let mut raw = [0; 1024];
    let n = hub.control(IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX, &req, &mut raw)?;
    if raw[..4] != req[..4] {
        return None;
    }
    let (address, current, count) = connection(&raw[..n], vid, pid)?;
    let config = active_config(&mut hub, port, current, count)?;
    Some(Target {
        instance,
        arrival,
        parent,
        port,
        root,
        address,
        config,
    })
}

pub(super) fn target(vid: u16, pid: u16) -> Result<Target, String> {
    resolve(vid, pid).ok_or_else(|| TARGET.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_is_for_a_single_configured_non_hub_on_the_expected_port() {
        let mut bytes = [0; 35];
        bytes[4..6].copy_from_slice(&[18, 1]);
        bytes[12..16].copy_from_slice(&[0x47, 0x35, 0x11, 0x04]);
        bytes[21] = 2;
        bytes[22] = 4;
        bytes[25] = 127;
        bytes[31] = 1;
        assert_eq!(connection(&bytes, 0x3547, 0x411), Some((127, 4, 2)));
        assert!(connection(&bytes, 0x3547, 0x412).is_none());
        assert!(connection(&bytes[..34], 0x3547, 0x411).is_none());
        for (offset, value) in [
            (4, 0),
            (21, 0),
            (22, 0),
            (24, 1),
            (25, 0),
            (25, 128),
            (31, 2),
        ] {
            let mut other = bytes;
            other[offset] = value;
            assert!(connection(&other, 0x3547, 0x411).is_none());
        }
    }
}
