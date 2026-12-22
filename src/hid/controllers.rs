//! Passive battery fields on Switch, Steam and 8BitDo gamepads. The separate
//! 8BitDo receiver interface answers read-only link and battery queries.
use super::{
    Device, DeviceInfo, HidApi, HidDevice, Reading, lengths, opaque, product, query, read_until,
};
use hidapi::BusType;

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    matches!(
        (vid, pid),
        (0x057E, 0x2009) | (0x28DE, 0x1142 | 0x1302..=0x1305)
    ) || (vid == 0x2DC8 && (pid == 0x2028 || eightbitdo(pid).is_some()))
}

fn eightbitdo(pid: u16) -> Option<&'static str> {
    Some(match pid {
        0x310B | 0x6012 | 0x6013 => "8BitDo Ultimate 2 Wireless",
        0x202E | 0x202F => "8BitDo Ultimate 3-mode",
        0x301A | 0x301B | 0x310A => "8BitDo Ultimate 2C Wireless",
        0x3012 | 0x3013 | 0x3109 => "8BitDo Ultimate 2.4G",
        0x6007 => "8BitDo Ultimate Bluetooth",
        0x6009 => "8BitDo Pro 3",
        0x6003 | 0x6006 => "8BitDo Pro 2",
        0x6001 | 0x6101 => "8BitDo SN30 Pro",
        0x6000 | 0x6100 => "8BitDo SF30 Pro",
        0x3106 => "8BitDo controller",
        _ => return None,
    })
}

fn switch(r: &[u8]) -> Option<(Reading, &'static str)> {
    if r.len() < 13 || r[0] != 0x30 {
        return None;
    }
    let level = r[2] >> 5;
    let label = *["Empty", "Critical", "Low", "Medium", "Full"].get(level as usize)?;
    Some((
        Reading::new(level * 25, r[2] & 0x10 != 0 && level < 4)?,
        label,
    ))
}

fn steam(pid: u16, r: &[u8]) -> Option<Reading> {
    if r.len() < 15 {
        return None;
    }
    if pid == 0x1142 && r.starts_with(&[1, 0, 4, 11]) {
        Reading::new(r[14], false)
    } else if pid != 0x1142 && r[0] == 0x43 {
        Reading::new(r[2], r[1] == 2)
    } else {
        None
    }
}

fn packed(value: u8) -> Option<Reading> {
    let percent = value & 0x7F;
    Reading::new(percent, value & 0x80 != 0 && percent < 100)
}

fn dinput(pid: u16, r: &[u8]) -> Option<Reading> {
    let min = if pid == 0x6012 { 34 } else { 15 };
    if r.len() < min || !matches!(r[0], 1 | 4) {
        return None;
    }
    packed(r[14])
}

fn retro87(d: &HidDevice, wired: bool) -> Option<Device> {
    let get = |cmd| {
        query(d, &[0x81, 4, cmd], 300, |r| {
            (r.len() >= 11 && r.starts_with(&[2, 4, 3, cmd])).then(|| r[10])
        })
    };
    if !wired && get(0x0B)? != 1 {
        return None;
    }
    let level = get(0x0A)?;
    Some(Reading::new(level, wired && level < 100)?.device(
        "8bitdo:retro87".into(),
        "8BitDo Retro 87 Keyboard",
        "keyboard",
        wired,
    ))
}

fn vendor(d: &HidDevice) -> Option<(Reading, bool)> {
    let get = |command| {
        let req = [
            0x81,
            4,
            command,
            1,
            0,
            0,
            if command == 0x21 { 6 } else { 0 },
        ];
        query(d, &req, 300, |r| {
            (r.len() >= 19 && r[0..2] == [2, 4] && r[4..6] == [command, 1]).then(|| r.to_vec())
        })
    };
    let info = get(0);
    let wired = info.is_some_and(|r| {
        r.len() >= 24 && !matches!(u16::from_le_bytes([r[22], r[23]]), 0x6013 | 0x3109)
    });
    if !wired && get(0x20).is_some_and(|r| r[18] == 0) {
        return None;
    }
    let mut reading = packed(get(0x21)?[18])?;
    if reading.percent == 0 {
        return None;
    }
    reading.charging |= wired;
    Some((reading, wired))
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo, usage: (u16, u16)) -> Option<Device> {
    let vid = info.vendor_id();
    let pid = info.product_id();
    let (input, output, feature) = lengths(info)?;
    let open = || info.open_device(api).ok();
    let path_key = || opaque(info.path().to_bytes());
    match (vid, usage) {
        (0x057E, (1, 4 | 5)) if input >= 13 => {
            let (value, label) = read_until(&open()?, 350, switch)?;
            let name = product(info, "Nintendo Switch Pro Controller");
            let mut d = value.device(format!("switchpro:{}", path_key()), &name, "gamepad", false);
            d.level = label.into();
            d.via = "Switch mode".into();
            d.grace_sec = 300;
            Some(d)
        }
        (0x28DE, (0xFF00, u)) if input >= 15 && (pid != 0x1304 || u == 1) => {
            let value = read_until(&open()?, 800, |r| steam(pid, r))?;
            let mut d = value.device(
                format!("steam:{pid:04X}:{}", path_key()),
                "Steam Controller",
                "gamepad",
                pid == 0x1302,
            );
            d.via = match pid {
                0x1302 => "USB cable",
                0x1303 => "Bluetooth",
                _ => "Wireless adapter",
            }
            .into();
            d.grace_sec = 180;
            Some(d)
        }
        (0x2DC8, _) => {
            let key = if matches!(pid, 0x310B | 0x6012 | 0x6013) {
                "8bitdo:ultimate2".into()
            } else {
                format!("8bitdo:{pid:04X}")
            };
            if matches!(usage, (0xFF7A | 0xFFA0, 1)) && input >= 64 && output >= 64 {
                let has_usage = |u| {
                    api.device_list().any(|other| {
                        other.vendor_id() == vid
                            && other.product_id() == pid
                            && other.usage_page() == 1
                            && other.usage() == u
                    })
                };
                // 202E is used by both a gamepad and a keyboard. Never
                // send controller requests to an ambiguous pair.
                if has_usage(6) && matches!(pid, 0x2028 | 0x202E) {
                    if has_usage(4) || has_usage(5) || usage.0 != 0xFFA0 {
                        return None;
                    }
                    return retro87(&open()?, pid == 0x2028);
                }
                let name = eightbitdo(pid)?;
                let (reading, wired) = vendor(&open()?)?;
                return Some(reading.device(key, name, "gamepad", wired));
            }
            if !matches!(usage, (1, 4 | 5)) || input < 15 {
                return None;
            }
            let name = eightbitdo(pid)?;
            let device = open()?;
            if (1..=1024).contains(&feature)
                && matches!(
                    pid,
                    0x6009 | 0x6003 | 0x6006 | 0x6001 | 0x6101 | 0x6000 | 0x6100
                )
            {
                let mut prime = vec![0; usize::from(feature)];
                prime[0] = 6;
                let _ = device.get_feature_report(&mut prime);
            }
            let value = read_until(&device, 600, |r| dinput(pid, r))?;
            let mut d = value.device(key, name, "gamepad", false);
            d.via = if matches!(info.bus_type(), BusType::Bluetooth) {
                "Bluetooth"
            } else {
                super::WIRELESS_OR_USB
            }
            .into();
            d.grace_sec = 180;
            Some(d)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switch_requires_full_report_and_valid_scale() {
        let mut r = [0; 13];
        r[2] = 0x70;
        assert!(switch(&r).is_none());
        r[0] = 0x30;
        assert_eq!(
            switch(&r),
            Some((Reading::new(75, true).unwrap(), "Medium"))
        );
        r[2] = 0xFF;
        assert!(switch(&r).is_none());
    }
    #[test]
    fn legacy_and_current_steam_reports() {
        let mut r = [0; 15];
        r[..4].copy_from_slice(&[1, 0, 4, 11]);
        r[14] = 42;
        assert_eq!(steam(0x1142, &r), Reading::new(42, false));
        assert!(steam(0x1304, &r).is_none());
        r[..3].copy_from_slice(&[0x43, 2, 81]);
        assert_eq!(steam(0x1304, &r), Reading::new(81, true));
    }
    #[test]
    fn ultimate2_older_reports_omit_battery() {
        let mut r = [0; 34];
        r[0] = 4;
        r[14] = 0x80 | 73;
        assert!(dinput(0x6012, &r[..15]).is_none());
        assert_eq!(dinput(0x6012, &r), Reading::new(73, true));
        r[14] = 0xFF;
        assert!(dinput(0x6012, &r).is_none());
        assert!(!matched(0x2DC8, 0x5204)); // same FFA0 interface, numpad
    }
}
