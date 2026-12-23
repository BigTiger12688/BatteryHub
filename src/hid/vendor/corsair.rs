//! Corsair VOID and Bragi / Slipstream battery GET commands. Slipstream
//! receivers may have several paired devices behind one HID collection.
use super::super::{WIRELESS, lengths, product, query};
use crate::Device;
use hidapi::{DeviceInfo, HidApi, HidDevice};
use std::{collections::BTreeSet, sync::mpsc::Sender};

const VOID: &[u16] = &[
    0x1b1c, 0x1b27, 0x0a14, 0x0a16, 0x0a17, 0x0a1d, 0x0a1a, 0x1b2a, 0x1b23, 0x1b29, 0x0a55, 0x0a51,
    0x0a52, 0x0a38, 0x0a4f, 0x0a2b, 0x0a75, 0x0a56,
];
const BRAGI: &[u16] = &[
    0x2a08, 0x2a02, 0x0a97, 0x0a64, 0x0a62, 0x0a3e, 0x0a3d, 0x2b00, 0x2b22, 0x1bdc, 0x1ba6,
];

pub(super) fn matched(pid: u16) -> bool {
    VOID.contains(&pid) || BRAGI.contains(&pid)
}

fn void(d: &HidDevice, info: &DeviceInfo) -> Option<Device> {
    let (level, status) = query(d, &[0xc9, 0x64], 800, |r| {
        if r.len() < 5 || r[4] > 5 {
            return None;
        }
        Some((r[2] & 0x7f, r[4]))
    })?;
    let charging = matches!(status, 4 | 5);
    Some(Device {
        key: format!("corsair:{:04x}", info.product_id()),
        name: product(info, "Corsair wireless headset"),
        kind: "headset".into(),
        via: WIRELESS.into(),
        connected: status != 0,
        charging,
        percent: if (matches!(status, 1 | 2) || charging) && level <= 100 {
            level.into()
        } else {
            -1
        },
        ..Device::default()
    })
}

fn property_reply(r: &[u8], target: u8, prefixed: bool) -> Option<u32> {
    let row = r.get(usize::from(prefixed)..)?;
    if !row.starts_with(&[target & 7, 2, 0]) {
        return None;
    }
    Some(u32::from_le_bytes(row.get(3..7)?.try_into().ok()?))
}

struct Bragi<'a> {
    d: &'a HidDevice,
    numbered: bool,
    prefixed: Option<bool>,
}

impl Bragi<'_> {
    fn get(&mut self, target: u8, property: u8) -> Option<u32> {
        for prefixed in [true, false] {
            if self.prefixed.is_some_and(|mode| mode != prefixed) {
                continue;
            }
            // 0x02 is the protocol's GET. Older unnumbered devices
            // need an extra leading report-ID byte.
            let req = [0, 2, target, 2, property];
            let plain = [0, target, 2, property];
            let cmd = if prefixed {
                &req[usize::from(self.numbered)..]
            } else {
                &plain
            };
            if let Some(value) = query(self.d, cmd, 300, |r| property_reply(r, target, prefixed)) {
                self.prefixed = Some(prefixed);
                return Some(value);
            }
        }
        None
    }

    fn read(&mut self, target: u8, info: &DeviceInfo) -> Option<Device> {
        let mut level = self.get(target, 0x0f)?;
        for _ in 0..2 {
            if (1..=1000).contains(&level) {
                break;
            }
            level = self.get(target, 0x0f)?;
        }
        if level > 1000 {
            return None;
        }
        let pid = info.product_id();
        let child = if target == 8 {
            pid.into()
        } else {
            self.get(target, 0x12).unwrap_or(0)
        };
        let name = product(info, "Corsair wireless device");
        let lower = name.to_ascii_lowercase();
        let (name, kind) = if child == 0x1b7e {
            ("Corsair Dark Core RGB Pro SE".into(), "mouse")
        } else if child >> 8 == 0x0a
            || (child == 0 && pid >> 8 == 0x0a)
            || lower.contains("headset")
        {
            (
                if lower.contains("receiver") {
                    "Corsair wireless headset".into()
                } else {
                    name
                },
                "headset",
            )
        } else if lower.contains("keyboard") {
            (name, "keyboard")
        } else if lower.contains("mouse") {
            (name, "mouse")
        } else {
            (name, "other")
        };
        let charge = self.get(target, 0x10);
        Some(Device {
            key: format!("corsair:{pid:04x}:{target}"),
            name,
            kind: kind.into(),
            via: if target == 8 {
                "USB / Bluetooth"
            } else {
                WIRELESS
            }
            .into(),
            percent: ((level + 5) / 10) as i32,
            charging: charge == Some(1),
            full_signal: true,
            full: charge == Some(3),
            ..Device::default()
        })
    }
}

fn targets(mask: Option<u32>) -> impl Iterator<Item = u8> {
    let bits = mask.filter(|m| m & 0xfe != 0).unwrap_or(0x0e);
    (1..=7).filter(move |i| bits & (1 << i) != 0).map(|i| i | 8)
}

pub(in crate::hid) fn poll_receivers(api: &HidApi, tx: &Sender<Device>) {
    let mut seen = BTreeSet::new();
    for info in api
        .device_list()
        .filter(|i| i.vendor_id() == 0x1b1c && matched(i.product_id()) && !super::super::blocked(i))
    {
        let pid = info.product_id();
        if seen.contains(&pid) {
            continue;
        }
        let Some((input, output, _)) = lengths(info) else {
            continue;
        };
        let page = info.usage_page();
        if VOID.contains(&pid) {
            if matches!(page, 0xffc5 | 0xff00)
                && input >= 5
                && output >= 2
                && let Ok(d) = info.open_device(api)
                && let Some(device) = void(&d, info)
            {
                seen.insert(pid);
                if tx
                    .send(device.with_product((info.vendor_id(), pid)))
                    .is_err()
                {
                    return;
                }
            }
            continue;
        }
        if !matches!(input, 64 | 65) || !matches!(output, 64 | 65) || page < 0xff00 {
            continue;
        }
        let Ok(d) = info.open_device(api) else {
            continue;
        };
        let mut bragi = Bragi {
            d: &d,
            numbered: output == 64,
            prefixed: None,
        };
        for target in targets(bragi.get(8, 0x36)).chain([8]) {
            if target == 8 && seen.contains(&pid) {
                break;
            }
            if let Some(device) = bragi.read(target, info) {
                seen.insert(pid);
                if tx
                    .send(device.with_product((info.vendor_id(), pid)))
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
    fn bragi_demultiplexes_battery_replies() {
        let data = [2, 3, 2, 0, 0x84, 3, 0, 0];
        assert_eq!(property_reply(&data, 11, true), Some(900));
        assert_eq!(property_reply(&data[1..], 11, false), Some(900));
        assert!(property_reply(&data, 10, true).is_none());
        assert!(property_reply(&data[..7], 11, true).is_none());
        assert!(property_reply(&[3, 2, 0xff, 0, 0, 0, 0], 11, false).is_none());
    }

    #[test]
    fn only_connected_child_slots_are_queried() {
        assert_eq!(targets(Some(0x8a)).collect::<Vec<_>>(), [9, 11, 15]);
        assert_eq!(targets(None).collect::<Vec<_>>(), [9, 10, 11]);
        assert!(!matched(0x2b2a)); // Sabre V2 has a distinct protocol
    }
}
