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
// Windows.Gaming.Input only documents the ratio as meaningful. Do not
// expose the driver's scale as mWh, wear or inferred full-charge evidence.
// https://learn.microsoft.com/windows/uwp/gaming/input-practices-for-games
fn measured_percent(status: BatteryStatus, left: i32, full: i32) -> Option<u8> {
    if status == BatteryStatus::NotPresent || full <= 0 || !(0..=full).contains(&left) {
        return None;
    }
    Some((i64::from(left) * 100 / i64::from(full)) as u8)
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
    let percent = measured_percent(status, left, full)?;
    let sample = rule.decode(&[percent, u8::from(status == BatteryStatus::Charging)])?;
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

// The charge level is defined only for wireless devices of known battery type.
// https://learn.microsoft.com/windows/win32/api/xinput/ns-xinput-xinput_battery_information
fn valid_battery(kind: BATTERY_TYPE, level: BATTERY_LEVEL) -> Option<Battery> {
    (matches!(kind, BATTERY_TYPE_ALKALINE | BATTERY_TYPE_NIMH) && level <= BATTERY_LEVEL_FULL)
        .then_some((kind, level))
}

fn query(user: u32, part: BATTERY_DEVTYPE) -> Option<Battery> {
    let mut info = XINPUT_BATTERY_INFORMATION::default();
    // SAFETY: this is a connected XInput slot and a writable output structure.
    if unsafe { XInputGetBatteryInformation(user, part, &mut info) } != 0 {
        return None;
    }
    valid_battery(info.BatteryType, info.BatteryLevel)
}

fn wanted_parts(id: &str, user: u32, targets: Option<&super::Targets>) -> (bool, bool) {
    let wants = |part: BATTERY_DEVTYPE| {
        targets.is_none_or(|keys| keys.contains_key(&format!("{id}:{user}:{part}")))
    };
    (
        wants(BATTERY_DEVTYPE_GAMEPAD),
        wants(BATTERY_DEVTYPE_HEADSET),
    )
}

fn slot_levels(
    pad: bool,
    headset: bool,
    mut read: impl FnMut(BATTERY_DEVTYPE) -> Option<Battery>,
) -> (Option<BATTERY_LEVEL>, Option<BATTERY_LEVEL>) {
    if !pad && !headset {
        return (None, None);
    }
    // A nonexistent headset can echo the pad. A targeted headset refresh
    // needs this comparison but must not publish the pad or spend its slot.
    let reference = read(BATTERY_DEVTYPE_GAMEPAD);
    let headset_level = if headset {
        read(BATTERY_DEVTYPE_HEADSET)
            .filter(|value| Some(*value) != reference)
            .map(|(_, level)| level)
    } else {
        None
    };
    let pad = if pad {
        reference.map(|(_, level)| level)
    } else {
        None
    };
    (pad, headset_level)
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
    // A measured controller may also have a Bluetooth name and a configured
    // alias. Reserve one slot, preferring the specific product identity.
    fn covered_slots(&self, devices: &[Device]) -> (usize, Vec<[u16; 2]>) {
        let mut bluetooth = 0;
        let mut aliases = Vec::new();
        for d in devices.iter().filter(|d| d.current_battery_report()) {
            if let Some(pair) = self.aliases.iter().find_map(|(key, name, via, pair)| {
                ((key.is_empty() || *key == d.key)
                    && (name.is_empty() || *name == d.name)
                    && d.via.starts_with(via))
                .then_some(*pair)
            }) {
                aliases.push(pair);
            } else if d.kind == "gamepad"
                && d.via == "Bluetooth"
                && d.name.to_ascii_lowercase().contains(&self.bluetooth_name)
            {
                bluetooth += 1;
            }
        }
        (bluetooth, aliases)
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
    let slots = provider("xInput")
        .filter(Provider::enabled)
        .filter(|_| super::requested(targets, "xInput"));
    let service = super::requested(targets, "controllerService");
    let winrt = winrt && measurement.enabled() && super::requested(targets, "gamingInput");
    if slots.is_none() && !winrt && !service {
        return;
    }
    let users: Vec<_> = (0..XUSER_MAX_COUNT)
        .filter(|&user| {
            service
                || winrt
                || slots
                    .as_ref()
                    .is_some_and(|s| wanted_parts(s.id, user, targets) != (false, false))
        })
        .filter(|user| unsafe { XInputGetState(*user, &mut XINPUT_STATE::default()) == 0 })
        .collect();
    let (bt_count, mut aliases) = dedup.covered_slots(devices);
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
        let (pad, headset) = wanted_parts(slots.id, user, targets);
        let (pad, headset) = slot_levels(pad, !skip_headsets && headset, |part| query(user, part));
        if let Some(level) = pad {
            unreported -= 1;
            if accounted_for > 0 {
                accounted_for -= 1;
            } else {
                devices.extend(coarse(&slots, user, BATTERY_DEVTYPE_GAMEPAD, level));
            }
        }
        if let Some(level) = headset {
            devices.extend(coarse(&slots, user, BATTERY_DEVTYPE_HEADSET, level));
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
            cfg.covered_slots(&[sample("headset"), sample("gamepad")]).0,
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
            cfg.covered_slots(&[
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
            ])
            .0,
            1
        );
    }
    #[test]
    fn placeholders_never_consume_a_controller_reading_twice() {
        let mut cfg = provider("gamingInput").unwrap().src.dedup.unwrap();
        let pad = || Device {
            name: "Xbox Wireless Controller".into(),
            key: "receiver-a".into(),
            kind: "gamepad".into(),
            via: "Bluetooth".into(),
            percent: 60,
            ..Device::default()
        };
        let invalid = [
            Device {
                poll_deferred: true,
                ..pad()
            },
            Device {
                inventory_incomplete: true,
                ..pad()
            },
            Device {
                radio_silent: true,
                ..pad()
            },
            Device {
                no_response: true,
                ..pad()
            },
            Device {
                percent: -1,
                ..pad()
            },
        ];
        assert_eq!(cfg.covered_slots(&invalid).0, 0);
        cfg.aliases = vec![("receiver-a".into(), String::new(), String::new(), [1, 2])];
        assert!(cfg.covered_slots(&invalid).1.is_empty());
        // An explicit alias takes precedence over a generic Bluetooth name.
        assert_eq!(cfg.covered_slots(&[pad()]).1, [[1, 2]]);
        assert_eq!(cfg.covered_slots(&[pad()]).0, 0);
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
            cfg.covered_slots(&[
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
            .1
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
        assert_eq!(cfg.covered_slots(&[sample("a")]).1, [[2, 3]]);
        assert_eq!(
            cfg.covered_slots(&[sample("a"), sample("b")]).1,
            [[2, 3], [2, 3]]
        );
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
            let mut matches = cfg.covered_slots(std::slice::from_ref(&row)).1;
            assert_eq!(matches, [pair]);
            assert!(!consume_alias(&mut matches, [0x045e, 0x0b13]));
            assert!(consume_alias(&mut matches, pair));
            assert!(matches.is_empty());
            row.replayed = true;
            assert!(cfg.covered_slots(&[row]).1.is_empty());
        }
    }
    #[test]
    fn configured_alias_suppresses_only_the_matching_product() {
        let mut cfg = provider("gamingInput").unwrap().src.dedup.unwrap();
        let devices = [Device {
            key: "armorx".into(),
            percent: 53,
            ..Default::default()
        }];
        assert_eq!(cfg.covered_slots(&devices).1, [[0x045e, 0x0b12]]);
        cfg.aliases[0].3 = [123, 456];
        assert_eq!(cfg.covered_slots(&devices).1, [[123, 456]]);
        cfg.aliases[0].0 = "second".into();
        assert!(cfg.covered_slots(&devices).1.is_empty());
    }
    #[test]
    fn only_defined_wireless_xinput_levels_are_readings() {
        for level in BATTERY_LEVEL_EMPTY..=BATTERY_LEVEL_FULL {
            for kind in [
                BATTERY_TYPE_DISCONNECTED,
                BATTERY_TYPE_WIRED,
                BATTERY_TYPE_UNKNOWN,
                8,
            ] {
                assert_eq!(valid_battery(kind, level), None);
            }
            for kind in [BATTERY_TYPE_NIMH, BATTERY_TYPE_ALKALINE] {
                assert_eq!(valid_battery(kind, level), Some((kind, level)));
                assert_eq!(valid_battery(kind, BATTERY_LEVEL_FULL + 1), None);
            }
        }
    }

    #[test]
    fn only_targeted_controller_parts_are_published_and_headset_echoes_are_ignored() {
        let pad = BATTERY_DEVTYPE_GAMEPAD;
        let headset = BATTERY_DEVTYPE_HEADSET;
        let targets = super::super::Targets::from([("input:2:1".into(), None)]);
        for i in 0..XUSER_MAX_COUNT {
            let (wants_pad, wants_headset) = wanted_parts("input", i, Some(&targets));
            let mut seen = vec![];
            let levels = slot_levels(wants_pad, wants_headset, |part| {
                seen.push(part);
                Some((BATTERY_TYPE_NIMH, if part == pad { 1 } else { 2 }))
            });
            if i == 2 {
                assert_eq!(seen, [pad, headset]);
                assert_eq!(levels, (None, Some(2)));
            } else {
                assert!(seen.is_empty());
                assert_eq!(levels, (None, None));
            }
        }
        assert_eq!(
            slot_levels(true, false, |part| {
                assert_eq!(part, pad);
                Some((BATTERY_TYPE_NIMH, 2))
            }),
            (Some(2), None)
        );
        assert_eq!(
            slot_levels(true, true, |_| Some((BATTERY_TYPE_ALKALINE, 1))),
            (Some(1), None)
        );
    }

    #[test]
    fn out_of_range_capacity_cannot_become_a_full_controller() {
        let discharging = BatteryStatus::Discharging;
        for (left, full) in [(-1, 9), (0, 0), (1, -1), (101, 100), (i32::MAX, 1)] {
            assert_eq!(measured_percent(discharging, left, full), None);
        }
        assert_eq!(measured_percent(BatteryStatus::NotPresent, 1, 10), None);
        for (n, d, p) in [
            (0, 10, 0),
            (100, 1000, 10),
            (999, 1000, 99),
            (i32::MAX, i32::MAX, 100),
        ] {
            assert_eq!(measured_percent(discharging, n, d), Some(p));
        }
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
