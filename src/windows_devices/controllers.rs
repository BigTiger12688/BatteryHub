//! Prefer a measured Windows.Gaming.Input battery report. Xbox 360 devices and
//! other XInput emulators can return a constant 100%, so use coarse text there.
use super::opaque_id;
use crate::Device;
use windows::{Gaming::Input::RawGameController, System::Power::BatteryStatus};
use windows_sys::Win32::UI::Input::XboxController::*;

fn reports_capacity(vid: u16, pid: u16) -> bool {
    crate::hid::system::source("xbox").is_some_and(|s| {
        !s.exclude.contains(&[vid, pid])
            && s.products
                .iter()
                .any(|&(v, p, _)| vid == v && (p == 0 || p == pid))
    })
}
fn measured(controller: &RawGameController, index: u32) -> Option<(u16, Device)> {
    let vid = controller.HardwareVendorId().ok()?;
    let pid = controller.HardwareProductId().ok()?;
    if !reports_capacity(vid, pid) || crate::hid::ignored(vid, pid) || crate::hid::matched(vid, pid)
    {
        return None;
    }
    let report = controller.TryGetBatteryReport().ok()?;
    let status = report.Status().ok()?;
    let left = report
        .RemainingCapacityInMilliwattHours()
        .ok()?
        .Value()
        .ok()?;
    let full = report
        .FullChargeCapacityInMilliwattHours()
        .ok()?
        .Value()
        .ok()?;
    if status == BatteryStatus::NotPresent || left < 0 || full <= 0 {
        return None;
    }
    let percent = (i64::from(left) * 100 / i64::from(full)).min(100) as i32;
    let id = controller
        .NonRoamableId()
        .ok()
        .filter(|s| !s.is_empty())
        .map_or_else(|| index.to_string(), |id| opaque_id(&id.to_string_lossy()));
    let cfg = crate::hid::system::source("xbox")?;
    let name = cfg
        .products
        .into_iter()
        .find(|(v, p, n)| *v == vid && (*p == 0 || *p == pid) && !n.is_empty())
        .map(|(_, _, n)| n)
        .or_else(|| {
            controller
                .DisplayName()
                .ok()
                .filter(|v| !v.is_empty())
                .map(|v| v.to_string_lossy())
        })
        .unwrap_or_else(|| "Xbox controller".into());
    let sample = crate::hid::system::decode(
        "xbox",
        &[percent as u8, u8::from(status == BatteryStatus::Charging)],
    )?;
    Some((
        vid,
        Device {
            key: format!("xbox:{vid:04x}:{pid:04x}:{id}"),
            kind: "gamepad".into(),
            name,
            via: "Xbox Wireless / Bluetooth".into(),
            percent: sample.percent,
            batteries: sample.batteries,
            full_mwh: full as u32,
            design_mwh: report
                .DesignCapacityInMilliwattHours()
                .and_then(|v| v.Value())
                .unwrap_or_default()
                .max(0) as u32,
            charging: sample.charging,
            ..Device::default()
        },
    ))
}

fn precise(wait: bool) -> Vec<(u16, Device)> {
    let Ok(mut controllers) = RawGameController::RawGameControllers() else {
        return Vec::new();
    };
    if wait && controllers.Size() == Ok(0) {
        // The system populates this list asynchronously at first activation.
        std::thread::sleep(std::time::Duration::from_millis(300));
        if let Ok(updated) = RawGameController::RawGameControllers() {
            controllers = updated;
        }
    }
    (0..controllers.Size().unwrap_or(0))
        .filter_map(|i| measured(&controllers.GetAt(i).ok()?, i))
        .collect()
}

type Battery = (BATTERY_TYPE, BATTERY_LEVEL);

fn query(user: u32, part: BATTERY_DEVTYPE) -> Option<Battery> {
    let mut info = XINPUT_BATTERY_INFORMATION::default();
    if unsafe { XInputGetBatteryInformation(user, part, &mut info) } != 0
        || matches!(
            info.BatteryType,
            BATTERY_TYPE_DISCONNECTED | BATTERY_TYPE_WIRED
        )
        || info.BatteryLevel > BATTERY_LEVEL_FULL
    {
        return None;
    }
    Some((info.BatteryType, info.BatteryLevel))
}

fn coarse(user: u32, part: BATTERY_DEVTYPE, level: BATTERY_LEVEL) -> Device {
    // These percentages match upstream's bar fills. The label, not the
    // synthetic number, is the human-readable reading.
    let sample = crate::hid::system::decode("xinput", &[level]).unwrap_or_default();
    let gamepad = part == BATTERY_DEVTYPE_GAMEPAD;
    let name = crate::hid::system::source("xinput")
        .and_then(|v| v.names.get(usize::from(!gamepad)).cloned())
        .unwrap_or_else(|| sample.name.clone());
    let kind = if gamepad { "gamepad" } else { "headset" };
    Device {
        key: format!("xinput:{user}:{part}"),
        name: format!("{name} {}", user + 1),
        via: "Xbox Wireless".into(),
        kind: kind.into(),
        level: sample.level,
        percent: sample.percent,
        batteries: sample.batteries,
        charging: sample.charging,
        ..Device::default()
    }
}

pub(super) fn append(devices: &mut Vec<Device>, winrt: bool) {
    let users: Vec<_> = (0..XUSER_MAX_COUNT)
        .filter(|user| unsafe { XInputGetState(*user, &mut XINPUT_STATE::default()) == 0 })
        .collect();
    let bt_count = devices
        .iter()
        .filter(|d| {
            d.connected
                && d.percent >= 0
                && d.via == "Bluetooth"
                && d.name.to_ascii_lowercase().contains("xbox")
        })
        .count();
    let measured = if winrt {
        precise(!users.is_empty())
    } else {
        Vec::new()
    };
    let skip_headsets = !measured.is_empty() && measured.iter().all(|(vid, _)| *vid != 0x045e);
    let mut to_skip = bt_count;
    let armor = devices.iter().any(|d| d.key == "armorx");
    let cyclone = devices
        .iter()
        .any(|d| d.name == "GameSir Cyclone Pro" && d.via.starts_with("2.4 GHz"));
    let mut accounted_for = bt_count + usize::from(armor) + usize::from(cyclone);
    for (vid, device) in measured {
        if (armor && device.key.starts_with("xbox:045e:0b12:"))
            || (cyclone && device.key.starts_with("xbox:3537:1015:"))
        {
            continue;
        }
        if vid == 0x045e && to_skip > 0 {
            to_skip -= 1;
            continue;
        }
        devices.push(device);
        accounted_for += 1;
    }
    for user in users {
        let pad = query(user, BATTERY_DEVTYPE_GAMEPAD);
        if let Some((_, level)) = pad {
            if accounted_for > 0 {
                accounted_for -= 1;
            } else {
                devices.push(coarse(user, BATTERY_DEVTYPE_GAMEPAD, level));
            }
        }
        // Some receivers answer even for an empty slot. Others echo the pad's
        // exact reading for a nonexistent headset.
        if !skip_headsets
            && let Some(headset) = query(user, BATTERY_DEVTYPE_HEADSET)
            && headset.0 != BATTERY_TYPE_UNKNOWN
            && Some(headset) != pad
        {
            devices.push(coarse(user, BATTERY_DEVTYPE_HEADSET, headset.1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xusb_reports_are_not_percentages() {
        assert!(!reports_capacity(0x045e, 0x028e));
        assert!(!reports_capacity(0x045e, 0x0719));
        assert!(!reports_capacity(0x2dc8, 0x310a));
        assert!(reports_capacity(0x045e, 0x0b13));
        assert!(reports_capacity(0x2dc8, 0x2072));
    }

    #[test]
    fn coarse_labels_have_separate_slots_and_kinds() {
        let gamepad = coarse(0, BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_MEDIUM);
        let headset = coarse(0, BATTERY_DEVTYPE_HEADSET, BATTERY_LEVEL_FULL);
        assert_eq!(gamepad.level, "Medium");
        assert_eq!(headset.level, "Full");
        assert_ne!(gamepad.key, headset.key);
        assert_ne!(gamepad.kind, headset.kind);
    }
}
