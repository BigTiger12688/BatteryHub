//! Passively observe only the battery byte in ordinary reports. Requesting
//! calibration or enabling full mode can interfere with games over Bluetooth.

use super::{Device, DeviceInfo, HidApi, Reading, lengths, read_until};
use hidapi::BusType;

pub(super) fn model(pid: u16) -> Option<&'static str> {
    match pid {
        0x05C4 | 0x09CC | 0x0BA0 => Some("DualShock 4"),
        0x0CE6 => Some("DualSense"),
        0x0DF2 => Some("DualSense Edge"),
        _ => None,
    }
}

fn decode(pid: u16, bt: bool, report: &[u8]) -> Option<Reading> {
    let ds4 = model(pid)? == "DualShock 4";
    let offset = match (ds4, bt, *report.first()?) {
        (true, false, 1) => 30,
        (true, true, 0x11) => 32,
        (false, false, 1) => 53,
        (false, true, 0x31) => 54,
        _ => return None,
    };
    let byte = *report.get(offset)?;
    let level = byte & 15;
    if ds4 {
        let cable = byte & 0x10 != 0;
        // Reject empty USB radio adapters and third-party controllers that
        // impersonate DS4 without implementing battery reporting.
        if level > 11 || (pid == 0x0BA0 && byte == 0) || (!bt && !cable && pid != 0x0BA0) {
            return None;
        }
        let pct = level * 10 + if cable { 0 } else { 5 };
        let value = Reading::new(pct.min(100), cable)?;
        Some(if cable && level == 11 {
            value.completed()
        } else {
            value
        })
    } else {
        match byte >> 4 {
            0 | 1 if level <= 10 => Reading::new((level * 10 + 5).min(100), byte >> 4 == 1),
            2 => Some(Reading::new(100, false)?.completed()),
            _ => None, // charging fault, no battery, or unknown state
        }
    }
}

pub(super) fn poll(api: &HidApi, info: &DeviceInfo) -> Option<Device> {
    let pid = info.product_id();
    let name = model(pid)?;
    if (info.usage_page(), info.usage()) != (1, 5) {
        return None;
    }
    let bt = matches!(info.bus_type(), BusType::Bluetooth) || lengths(info)?.0 > 64;
    let d = info.open_device(api).ok()?;
    let value = read_until(&d, 500, |r| decode(pid, bt, r))?;
    let key = format!("ps:{pid:04X}:{}", super::opaque(info.path().to_bytes()));
    let mut status = value.device(key, name, "gamepad", !bt);
    status.full_signal = true;
    if bt {
        status.via = "Bluetooth".into();
    } else if pid == 0x0BA0 {
        status.via = "Wireless adapter".into();
    }
    status.grace_sec = 10;
    status.detail = "10% steps".into();
    Some(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_level_in_reduced_bluetooth_reports() {
        let mut r = [0; 78];
        r[0] = 1;
        r[53] = 0x15;
        assert_eq!(decode(0x0CE6, false, &r), Reading::new(55, true));
        assert!(decode(0x0CE6, true, &r).is_none());
        r[0] = 0x31;
        r[54] = 0x1a;
        assert_eq!(decode(0x0DF2, true, &r), Reading::new(100, true));
        r[54] = 0x20;
        assert_eq!(
            decode(0x0DF2, true, &r),
            Reading::new(100, false).map(Reading::completed)
        );
        r[54] = 0xA0;
        assert!(decode(0x0DF2, true, &r).is_none());
        assert!(decode(0x0DF2, true, &r[..40]).is_none());
    }

    #[test]
    fn ds4_wireless_and_usb() {
        let mut r = [0; 78];
        r[0] = 0x11;
        r[32] = 7;
        assert_eq!(decode(0x09CC, true, &r), Reading::new(75, false));
        r[0] = 1;
        assert!(decode(0x0BA0, false, &r).is_none());
        assert!(decode(0x05C4, false, &r).is_none());
        r[30] = 0x17;
        assert_eq!(decode(0x05C4, false, &r), Reading::new(70, true));
    }
}
