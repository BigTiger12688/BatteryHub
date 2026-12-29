//! Prefer a measured Windows.Gaming.Input battery report. Xbox 360 devices and
//! other XInput emulators can return a constant 100%, so use coarse text there.
use super::opaque_id;
use crate::Device;
use crate::hid::system::{Provider, Source, provider};
use windows::{Gaming::Input::RawGameController, System::Power::BatteryStatus};
use windows_sys::Win32::UI::Input::XboxController::*;

fn reports_capacity(s: &Source, vid: u16, pid: u16) -> bool {
    !s.exclude.contains(&[vid, pid])
        && s.products
            .iter()
            .any(|&(v, p, _)| vid == v && (p == 0 || p == pid))
}
fn measured(
    rule: &Provider,
    controller: &RawGameController,
    index: u32,
    targets: Option<&super::Targets>,
) -> Option<([u16; 2], Device)> {
    let vid = controller.HardwareVendorId().ok()?;
    let pid = controller.HardwareProductId().ok()?;
    if !reports_capacity(&rule.src, vid, pid)
        || crate::hid::ignored(vid, pid)
        || crate::hid::matched(vid, pid)
    {
        return None;
    }
    let id = controller
        .NonRoamableId()
        .ok()
        .filter(|s| !s.is_empty())
        .map_or_else(|| index.to_string(), |id| opaque_id(&id.to_string_lossy()));
    let key = format!("{}:{vid:04x}:{pid:04x}:{id}", rule.id);
    if targets.is_some_and(|keys| !keys.contains_key(&key)) {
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
    let sample = rule.decode(&[percent as u8, u8::from(status == BatteryStatus::Charging)])?;
    let name = rule
        .src
        .products
        .iter()
        .find(|(v, p, n)| *v == vid && (*p == 0 || *p == pid) && !n.is_empty())
        .map(|(_, _, n)| n.clone())
        .or_else(|| {
            controller
                .DisplayName()
                .ok()
                .filter(|v| !v.is_empty())
                .map(|v| v.to_string_lossy())
        })
        .unwrap_or_else(|| sample.name.clone());
    Some((
        [vid, pid],
        Device {
            key,
            name,
            full_mwh: full as u32,
            design_mwh: report
                .DesignCapacityInMilliwattHours()
                .and_then(|v| v.Value())
                .unwrap_or_default()
                .max(0) as u32,
            ..sample
        },
    ))
}

fn precise(
    rule: &Provider,
    wait: bool,
    targets: Option<&super::Targets>,
) -> Vec<([u16; 2], Device)> {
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
        .filter_map(|i| measured(rule, &controllers.GetAt(i).ok()?, i, targets))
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

fn coarse(
    rule: &Provider,
    user: u32,
    part: BATTERY_DEVTYPE,
    level: BATTERY_LEVEL,
) -> Option<Device> {
    let mut sample = rule.decode(&[level])?;
    let gamepad = part == BATTERY_DEVTYPE_GAMEPAD;
    let name = rule
        .src
        .names
        .get(usize::from(!gamepad))
        .unwrap_or(&sample.name);
    sample.key = format!("{}:{user}:{part}", rule.id);
    sample.name = format!("{name} {}", user + 1);
    if !gamepad {
        sample.kind = "headset".into();
    }
    Some(sample)
}

impl super::spec::Dedup {
    fn bluetooth_count(&self, devices: &[Device]) -> usize {
        devices
            .iter()
            .filter(|d| {
                d.live()
                    && !d.replayed
                    && d.kind == "gamepad"
                    && d.via == "Bluetooth"
                    && d.name.to_ascii_lowercase().contains(&self.bluetooth_name)
            })
            .count()
    }
    fn existing(&self, devices: &[Device]) -> Vec<[u16; 2]> {
        // One current device occupies one slot even when several selectors
        // match it. Multiple devices can share a single product selector.
        devices
            .iter()
            .filter(|d| {
                d.connected
                    && !d.asleep
                    && !d.replayed
                    && d.cached_at.is_none()
                    && !d.cached_property
            })
            .filter_map(|d| {
                self.aliases.iter().find_map(|(key, name, via, pair)| {
                    ((key.is_empty() || *key == d.key)
                        && (name.is_empty() || *name == d.name)
                        && d.via.starts_with(via))
                    .then_some(*pair)
                })
            })
            .collect()
    }
}
fn consume_alias(aliases: &mut Vec<[u16; 2]>, pair: [u16; 2]) -> bool {
    if let Some(i) = aliases.iter().position(|p| *p == pair) {
        aliases.swap_remove(i);
        true
    } else {
        false
    }
}
pub(super) fn append(devices: &mut Vec<Device>, winrt: bool, targets: Option<&super::Targets>) {
    let Some(measurement) = provider("gamingInput") else {
        return;
    };
    let Some(dedup) = measurement.src.dedup.as_ref() else {
        return;
    };
    let slots = provider("xInput").filter(Provider::enabled);
    let service = super::requested(targets, "controllerService");
    let winrt = winrt && measurement.enabled() && super::requested(targets, "gamingInput");
    if slots.is_none() && !winrt && !service {
        return;
    }
    let users: Vec<_> = (0..XUSER_MAX_COUNT)
        .filter(|user| unsafe { XInputGetState(*user, &mut XINPUT_STATE::default()) == 0 })
        .collect();
    let bt_count = dedup.bluetooth_count(devices);
    let measured = if winrt {
        precise(&measurement, !users.is_empty(), targets)
    } else {
        Vec::new()
    };
    let skip_headsets = !measured.is_empty()
        && measured
            .iter()
            .all(|([vid, _], _)| *vid != dedup.manufacturer);
    let mut to_skip = bt_count;
    let mut aliases = dedup.existing(devices);
    let mut accounted_for = bt_count + aliases.len();
    for (pair, device) in measured {
        if consume_alias(&mut aliases, pair) {
            continue;
        }
        if pair[0] == dedup.manufacturer && to_skip > 0 {
            to_skip -= 1;
            continue;
        }
        devices.push(device);
        accounted_for += 1;
    }
    // A service-only refresh uses the existing XInput presence check, without
    // touching batteries on unrelated slots or querying any headset.
    let mut unreported = users.len();
    let Some(slots) = slots else {
        super::controller_service::append(
            devices,
            targets,
            unreported.saturating_sub(accounted_for),
        );
        return;
    };
    for user in users {
        // A headset query also needs the pad as an echo check, but never a
        // different user's controller or the reverse direction.
        let wanted = |part| {
            targets.is_none_or(|keys| keys.contains_key(&format!("{}:{user}:{part}", slots.id)))
        };
        if !wanted(BATTERY_DEVTYPE_GAMEPAD) && !wanted(BATTERY_DEVTYPE_HEADSET) {
            continue;
        }
        let pad = query(user, BATTERY_DEVTYPE_GAMEPAD);
        if let Some((_, level)) = pad {
            unreported -= 1;
            if accounted_for > 0 {
                accounted_for -= 1;
            } else {
                devices.extend(coarse(&slots, user, BATTERY_DEVTYPE_GAMEPAD, level));
            }
        }
        // Some receivers answer even for an empty slot. Others echo the pad's
        // exact reading for a nonexistent headset.
        if !skip_headsets
            && wanted(BATTERY_DEVTYPE_HEADSET)
            && let Some(headset) = query(user, BATTERY_DEVTYPE_HEADSET)
            && headset.0 != BATTERY_TYPE_UNKNOWN
            && Some(headset) != pad
        {
            devices.extend(coarse(&slots, user, BATTERY_DEVTYPE_HEADSET, headset.1));
        }
    }
    super::controller_service::append(devices, targets, unreported.saturating_sub(accounted_for));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bluetooth_headset_cannot_consume_a_gamepad_slot() {
        let cfg = provider("gamingInput").unwrap().src.dedup.unwrap();
        let sample = |kind: &str| Device {
            name: format!("Xbox Wireless {kind}"),
            kind: kind.into(),
            via: "Bluetooth".into(),
            percent: 52,
            ..Default::default()
        };
        assert_eq!(
            cfg.bluetooth_count(&[sample("headset"), sample("gamepad")]),
            1
        );
    }
    #[test]
    fn retained_bluetooth_gauges_do_not_hide_fresh_capacity() {
        let cfg = provider("gamingInput").unwrap().src.dedup.unwrap();
        let sample = || Device {
            name: "Xbox Wireless Controller".into(),
            kind: "gamepad".into(),
            via: "Bluetooth".into(),
            percent: 52,
            ..Default::default()
        };
        assert_eq!(
            cfg.bluetooth_count(&[
                Device {
                    asleep: true,
                    ..sample()
                },
                Device {
                    replayed: true,
                    ..sample()
                },
                Device {
                    cached_property: true,
                    ..sample()
                },
                Device {
                    cached_at: Some(1),
                    ..sample()
                },
                sample(),
            ]),
            1
        );
    }
    #[test]
    fn stale_alias_cannot_hide_measured_controller() {
        let cfg = provider("gamingInput").unwrap().src.dedup.unwrap();
        let sample = || Device {
            key: "armorx".into(),
            percent: 1,
            ..Default::default()
        };
        assert!(
            cfg.existing(&[
                Device {
                    connected: false,
                    ..sample()
                },
                Device {
                    asleep: true,
                    ..sample()
                },
                Device {
                    replayed: true,
                    ..sample()
                },
                Device {
                    cached_at: Some(0),
                    ..sample()
                },
            ])
            .is_empty()
        );
    }
    #[test]
    fn alias_is_spent_once_across_identical_products() {
        let pair = [2, 3];
        let mut aliases = vec![pair, [4, 5]];
        assert!(!consume_alias(&mut aliases, [1, 3]));
        assert!(consume_alias(&mut aliases, pair));
        assert!(!consume_alias(&mut aliases, pair));
        assert!(consume_alias(&mut aliases, [4, 5]));
    }
    #[test]
    fn overlapping_rules_count_actual_alias_rows_once_each() {
        let mut cfg = provider("gamingInput").unwrap().src.dedup.unwrap();
        let alias = (String::new(), "Controller".into(), String::new(), [2, 3]);
        cfg.aliases = vec![alias.clone(), alias];
        let sample = |k: &str| Device {
            key: k.into(),
            name: "Controller".into(),
            percent: 1,
            ..Default::default()
        };
        assert_eq!(cfg.existing(&[sample("a")]), [[2, 3]]);
        assert_eq!(cfg.existing(&[sample("a"), sample("b")]), [[2, 3], [2, 3]]);
    }
    #[test]
    fn exact_hid_readings_account_for_a_single_matching_controller_slot() {
        let cfg = provider("gamingInput").unwrap().src.dedup.unwrap();
        for (key, via, pair) in [
            ("hid:2DC8:2069", "2.4 GHz", [0x2dc8, 0x2069]),
            ("hid:4131:3519", "2.4 GHz", [0x4131, 0x3519]),
            ("beitong:5174", "2.4 GHz", [0x20bc, 0x5174]),
            ("gamesir:100b", "USB cable", [0x3537, 0x1053]),
        ] {
            let mut row = Device {
                key: key.into(),
                kind: "gamepad".into(),
                via: via.into(),
                percent: 61,
                ..Default::default()
            };
            let mut matches = cfg.existing(std::slice::from_ref(&row));
            assert_eq!(matches, [pair]);
            assert!(!consume_alias(&mut matches, [0x045e, 0x0b13]));
            assert!(consume_alias(&mut matches, pair));
            assert!(matches.is_empty());
            row.replayed = true;
            assert!(cfg.existing(&[row]).is_empty());
        }
    }
    #[test]
    fn configured_alias_suppresses_only_the_matching_product() {
        let mut cfg = provider("gamingInput").unwrap().src.dedup.unwrap();
        let devices = [Device {
            key: "armorx".into(),
            ..Default::default()
        }];
        assert_eq!(cfg.existing(&devices), [[0x045e, 0x0b12]]);
        cfg.aliases[0].3 = [123, 456];
        assert_eq!(cfg.existing(&devices), [[123, 456]]);
        cfg.aliases[0].0 = "second".into();
        assert!(cfg.existing(&devices).is_empty());
    }
    #[test]
    fn xusb_reports_are_not_percentages() {
        let cfg = provider("gamingInput").unwrap().src;
        assert!(!reports_capacity(&cfg, 0x045e, 0x028e));
        assert!(!reports_capacity(&cfg, 0x045e, 0x0719));
        assert!(!reports_capacity(&cfg, 0x2dc8, 0x310a));
        assert!(reports_capacity(&cfg, 0x045e, 0x0b13));
        assert!(reports_capacity(&cfg, 0x2dc8, 0x2072));
    }

    #[test]
    fn coarse_labels_have_separate_slots_and_kinds() {
        let slots = provider("xInput").unwrap();
        let gamepad = coarse(&slots, 0, BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_MEDIUM).unwrap();
        assert_eq!(gamepad.via, "Xbox Wireless");
        assert_eq!(gamepad.library_id.as_deref(), Some("xinput"));
        assert_eq!(gamepad.key, "xinput:0:0");
        let headset = coarse(&slots, 0, BATTERY_DEVTYPE_HEADSET, BATTERY_LEVEL_FULL).unwrap();
        assert_eq!(gamepad.level, "Medium");
        assert_eq!(headset.level, "Full");
        assert_ne!(gamepad.key, headset.key);
        assert_ne!(gamepad.kind, headset.kind);
    }
}
