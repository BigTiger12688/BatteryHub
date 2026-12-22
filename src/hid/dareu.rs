//! DAREU A84 and Togran. Only open the matching collection for feature
//! access. A84 shares its usage with Windows' exclusive keyboard handle.
use super::*;
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::{HidD_GetFeature, HidD_SetFeature},
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
};

type Report = [u8; 65];
struct Features(HANDLE);
impl Drop for Features {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Features {
    fn open(info: &DeviceInfo) -> Option<Self> {
        let path: Vec<u16> = info
            .path()
            .to_str()
            .ok()?
            .encode_utf16()
            .chain([0])
            .collect();
        let h = unsafe {
            CreateFileW(
                path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        (h != INVALID_HANDLE_VALUE).then_some(h).map(Self)
    }
    fn send(&self, mut r: Report) -> Option<()> {
        unsafe { HidD_SetFeature(self.0, r.as_mut_ptr().cast(), 65) }.then_some(())
    }
    fn get(&self, id: u8) -> Option<Report> {
        let mut r = [0; 65];
        r[0] = id;
        unsafe { HidD_GetFeature(self.0, r.as_mut_ptr().cast(), 65) }.then_some(r)
    }
    fn togran(&self, slot: u8, command: [u8; 3]) -> Option<Report> {
        let mut r = [0; 65];
        r[0] = 10;
        r[1] = slot << 4;
        r[2..5].copy_from_slice(&command);
        self.send(r)?;
        for _ in 0..15 {
            thread::sleep(Duration::from_millis(30));
            let reply = self.get(10)?;
            if reply[1] & 15 == 2 && reply[3..5] == command[1..] {
                return Some(reply);
            }
        }
        None
    }
    fn a84(&self) -> Option<Device> {
        let mut request = [0; 65];
        request[1..3].copy_from_slice(&[4, 0xf6]);
        self.send(request)?;
        for n in 0..6 {
            thread::sleep(Duration::from_millis(10));
            let response = self.get(0);
            if n >= 3
                && let Some(r) = response
                && r[15] != 0
            {
                return (r[5] <= 100).then(|| Device {
                    key: "dareu:260D:0022".into(),
                    name: "DAREU A84".into(),
                    via: "HID".into(),
                    kind: "keyboard".into(),
                    percent: r[5].into(),
                    ..Default::default()
                });
            }
        }
        None
    }
}

fn device(receiver: u16, pid: u16, slot: u8, r: &Report) -> Option<Device> {
    let max = if r[9] == 0 { 100 } else { r[9] };
    if r[8] > max {
        return None;
    }
    let stable = if receiver == 0x46 { 0x42 } else { receiver };
    let suffix = if stable == pid {
        String::new()
    } else {
        format!(":{pid:04X}")
    };
    Some(Device {
        key: format!("dareu:260D:{stable:04X}{suffix}"),
        name: match pid {
            0x1148 => "DAREU A980 Pro".into(),
            0x46 => "DAREU EK75 Pro".into(),
            _ => format!("DAREU {pid:04X}"),
        },
        kind: if pid == 0x46 { "keyboard" } else { "mouse" }.into(),
        via: if slot == 0 {
            "USB cable"
        } else {
            super::WIRELESS
        }
        .into(),
        charging: r[7] == 1,
        percent: i32::from(r[8]) * 100 / i32::from(max),
        grace_sec: if slot == 0 { 60 } else { 1800 },
        ..Default::default()
    })
}
pub(super) fn matched(vid: u16, pid: u16) -> bool {
    vid == 0x260d && matches!(pid, 0x22 | 0x46 | 0x42 | 0x1131 | 0x1148)
}
pub(super) fn poll(api: &HidApi, tx: &mpsc::Sender<Device>) {
    let mut wired = false;
    for pid in [0x22, 0x46, 0x42, 0x1131, 0x1148] {
        if wired && pid == 0x42 {
            continue;
        }
        let mut candidates = api.device_list().filter(|d| {
            d.vendor_id() == 0x260d
                && d.product_id() == pid
                && !blocked(d)
                && (if pid == 0x22 {
                    (d.usage_page(), d.usage()) == (1, 6)
                        && (d.interface_number() == 0
                            || d.path().to_string_lossy().to_lowercase().contains("mi_00"))
                } else {
                    (d.usage_page(), d.usage()) == (12, 1)
                })
                && lengths(d).is_some_and(|(_, _, f)| f == 65)
        });
        let Some(info) = candidates.next() else {
            continue;
        };
        if candidates.next().is_some() {
            continue;
        }
        let Some(f) = Features::open(info) else {
            continue;
        };
        if pid == 0x22 {
            if let Some(d) = f.a84() {
                let _ = tx.send(d.with_product((info.vendor_id(), info.product_id())));
            }
            continue;
        }
        let slots = if matches!(pid, 0x1148 | 0x46) {
            vec![(0, pid)]
        } else if let Some(r) = f.togran(0, [6, 0, 0xa0]) {
            (0..r[7].min(5))
                .filter_map(|i| {
                    let offset = 8 + 3 * usize::from(i);
                    (r[offset] != 0)
                        .then(|| (i + 1, u16::from_be_bytes([r[offset + 1], r[offset + 2]])))
                })
                .collect()
        } else {
            continue;
        };
        for (slot, product) in slots {
            if let Some(r) = f.togran(slot, [4, 7, 0x80])
                && let Some(d) = device(pid, product, slot, &r)
            {
                wired |= pid == 0x46;
                if tx
                    .send(d.with_product((info.vendor_id(), info.product_id())))
                    .is_err()
                {
                    return;
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wired_and_receiver_identity_and_levels() {
        let mut r = [0; 65];
        r[7..10].copy_from_slice(&[1, 3, 4]);
        let direct = device(0x46, 0x46, 0, &r).unwrap();
        let radio = device(0x42, 0x46, 2, &r).unwrap();
        assert_eq!(direct.key, radio.key);
        assert!(radio.charging);
        assert_eq!(radio.percent, 75);
        r[8] = 5;
        assert!(device(0x1131, 0x1148, 1, &r).is_none());
        r[9] = 0;
        assert_eq!(device(0x1131, 0x1148, 1, &r).unwrap().percent, 5)
    }
}
