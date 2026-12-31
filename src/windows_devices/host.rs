//! The computer's power gauge, separate from USB and Bluetooth inventory.
//! Windows aggregates multiple internal packs. Picking the weakest pack or
//! averaging their percentages would make us disagree with the taskbar.
use crate::{Device, DeviceIcon};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::Power::{
    GetPwrCapabilities, GetSystemPowerStatus, SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS,
};

pub const KEY: &str = "windows:system-battery";
pub fn deferred() -> Device {
    Device::unavailable(KEY.into())
}
const NO_BATTERY: u8 = 128;
const UNKNOWN: u8 = 255;
const CHARGING: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Supply {
    Battery,
    External,
    Unknown,
}

fn decode(
    status: SYSTEM_POWER_STATUS,
    caps: impl FnOnce() -> Option<SYSTEM_POWER_CAPABILITIES>,
) -> Option<Vec<Device>> {
    let flags = status.BatteryFlag;
    // 255 means unknown, even though every bit (including "charging" and
    // "no battery") is set. A real 0% on battery power is meaningful.
    if flags != UNKNOWN && flags & NO_BATTERY != 0 {
        return Some(Vec::new());
    }
    let caps = caps()?;
    // UPS devices use short-term batteries. Do not infer a battery from AC,
    // a touch screen, a laptop chassis or a user-configured power plan.
    if caps.BatteriesAreShortTerm || !caps.SystemBatteriesPresent {
        return Some(Vec::new());
    }
    let supply = match status.ACLineStatus {
        0 => Supply::Battery,
        1 => Supply::External,
        _ => Supply::Unknown,
    };
    let mut d = Device {
        key: KEY.into(),
        name: "System battery".into(),
        kind: "laptop".into(),
        icon: Some(DeviceIcon::Laptop),
        via: "Windows".into(),
        system_power: Some(supply),
        ..Default::default()
    };
    if status.BatteryLifePercent <= 100 {
        d.percent = i32::from(status.BatteryLifePercent);
        d.charging = flags != UNKNOWN && flags & CHARGING != 0 && supply != Supply::Battery;
    }
    // The high/low flags describe Windows policy ranges, not a full signal
    // or a hardware alarm. Let the user's actual thresholds apply.
    Some(vec![d])
}

/// No application-side hardware I/O. None means an API failed; a successful
/// empty inventory means the last system battery really went away.
pub fn read() -> Option<Vec<Device>> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: both output structures are initialized, writable and live until return.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return None;
    }
    decode(status, || {
        let mut caps = SYSTEM_POWER_CAPABILITIES::default();
        // SAFETY: the OS writes synchronously into this caller-owned buffer.
        unsafe { GetPwrCapabilities(&mut caps) }.then_some(caps)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::{Feed, Monitor};
    const NOW: i64 = 1_795_000_000;

    fn sample(percent: u8, ac: u8, flags: u8) -> Vec<Device> {
        decode(power(percent, ac, flags), portable).unwrap()
    }

    #[test]
    fn host_battery_follows_the_os_without_recalibration_or_cross_feed_renewal() {
        let mut monitor = Monitor::default();
        monitor.settings.language = Some("zh-CN".into());
        let other = Device {
            key: "ordinary:device".into(),
            via: "Bluetooth".into(),
            name: "Sensor".into(),
            percent: 47,
            ..Default::default()
        };
        monitor.receive(Feed::Standard, vec![other.clone()], NOW);
        for (offset, percent) in [86, 75, 91, 90, 80, 63].into_iter().enumerate() {
            let now = NOW + 5 + offset as i64;
            monitor.receive(Feed::SystemPower, sample(percent, 0, 1), now);
            let data = monitor.status();
            let rows = data["devices"].as_array().unwrap();
            assert_eq!(rows.len(), 2);
            let sys = rows.iter().find(|d| d["key"] == KEY).unwrap();
            assert_eq!(sys["percent"], percent);
            assert_eq!(sys["lastReadingAt"], now);
            assert_eq!(sys["systemPower"], "battery");
            assert_eq!(sys["name"], "本机电池");
            let peer = rows.iter().find(|d| d["key"] == other.key).unwrap();
            assert_eq!(peer["lastReadingAt"], NOW);
            assert_eq!(peer["percent"], 47);
        }
        monitor.receive(Feed::Standard, vec![other], NOW + 15);
        let report = monitor.analysis(KEY);
        let stats = &report["batteries"][0];
        assert_eq!(stats["samples"], 6);
        for (entry, expected) in stats["recent"]
            .as_array()
            .unwrap()
            .iter()
            .zip([86, 75, 91, 90, 80, 63])
        {
            assert_eq!(entry["raw"], expected);
            assert_eq!(entry["display"], expected);
            assert_eq!(entry["candidate"], expected);
            assert_eq!(entry["calibrated"], false);
        }
        monitor.settings.edit(KEY).alias = "Office".into();
        let d = monitor.devices.iter().find(|d| d.key == KEY).unwrap();
        assert_eq!(d.percent, 63);
        assert_eq!(monitor.settings.name(d), "Office");
        monitor.receive(Feed::SystemPower, Vec::new(), NOW + 20);
        assert_eq!(monitor.devices.len(), 1);
        assert_eq!(monitor.devices[0].percent, 47);
    }

    #[test]
    fn absent_unknown_and_zero_in_the_real_monitor_do_not_alias_each_other() {
        let mut monitor = Monitor::default();
        monitor.receive(Feed::SystemPower, Vec::new(), NOW);
        assert!(monitor.devices.is_empty());
        assert!(
            monitor
                .receive(Feed::SystemPower, sample(255, 255, 255), NOW + 1)
                .is_empty()
        );
        assert!(!monitor.devices[0].live());
        assert!(monitor.history.last_sample(KEY).is_none());
        let alerts = monitor.receive(Feed::SystemPower, sample(0, 0, 4), NOW + 2);
        assert!(monitor.devices[0].live());
        assert_eq!(monitor.devices[0].percent, 0);
        assert_eq!(alerts.len(), 1);
        assert_eq!(monitor.history.last_sample(KEY).unwrap().percent, 0);
        assert!(
            monitor
                .receive(Feed::SystemPower, sample(0, 0, 4), NOW + 3)
                .is_empty()
        );
        assert!(
            monitor
                .receive(Feed::SystemPower, vec![deferred()], NOW + 4)
                .is_empty()
        );
        let stale = &monitor.devices[0];
        assert!(!stale.live());
        assert_eq!(stale.cached_at, Some(NOW + 3));
        assert!(!stale.charging);
        assert!(stale.system_power.is_none());
        monitor.receive(Feed::SystemPower, sample(79, 1, 8), NOW + 5);
        let restored = &monitor.devices[0];
        assert!(restored.live() && restored.charging);
        assert_eq!(restored.percent, 79);
    }

    #[test]
    fn system_power_at_a_charge_ceiling_is_not_a_discharge_run() {
        let mut monitor = Monitor::default();
        monitor.receive(Feed::SystemPower, sample(79, 1, 8), NOW);
        for i in 1..=48 {
            let now = NOW + i * 1800;
            let events = monitor.receive(Feed::SystemPower, sample(80, 1, 1), now);
            let d = &monitor.devices[0];
            assert_eq!(d.percent, 80);
            assert!(!d.charging && !d.full && !d.inferred_full);
            assert!(events.is_empty());
            let forecast = monitor.forecast(d, now);
            assert_eq!(forecast.reason, "externalPower");
            assert!(forecast.hours.is_none() && forecast.to_full.is_none());
        }
        let end = NOW + 86400;
        monitor.receive(Feed::SystemPower, sample(79, 0, 0), end + 10);
        let forecast = monitor.forecast(&monitor.devices[0], end + 10);
        assert!(forecast.hours.is_none() && forecast.to_full.is_none());
        assert!(monitor.history.last_sample(KEY).unwrap().gap);
        let report = monitor.analysis(KEY);
        let stats = &report["batteries"][0];
        assert!(stats["drainSeconds"].is_null());
        assert!(stats["chargeSeconds"].is_null());
        assert!(stats["recent"].as_array().unwrap().len() <= 32);
        monitor.receive(Feed::SystemPower, sample(77, 255, 255), end + 15);
        assert_eq!(
            monitor.forecast(&monitor.devices[0], end + 15).reason,
            "unknownPower"
        );
    }

    #[test]
    #[ignore = "optional read-only host power API check on Windows"]
    fn probe_local_windows_power() {
        let rows = read().expect("Windows power status unavailable");
        println!("Windows battery rows = {}", rows.len());
        assert!(rows.len() <= 1);
        if let Some(d) = rows.first() {
            assert_eq!(d.key, KEY);
            assert!((-1..=100).contains(&d.percent));
            assert!(d.system_power.is_some());
        }
    }

    fn power(percent: u8, ac: u8, flags: u8) -> SYSTEM_POWER_STATUS {
        SYSTEM_POWER_STATUS {
            BatteryLifePercent: percent,
            ACLineStatus: ac,
            BatteryFlag: flags,
            ..Default::default()
        }
    }
    fn portable() -> Option<SYSTEM_POWER_CAPABILITIES> {
        Some(SYSTEM_POWER_CAPABILITIES {
            SystemBatteriesPresent: true,
            ..Default::default()
        })
    }
    #[test]
    fn a_desktop_an_ups_and_an_unavailable_driver_are_distinct() {
        for flags in [128, 129, 136] {
            assert_eq!(
                decode(power(UNKNOWN, 1, flags), || panic!(
                    "desktop needs no other power query"
                )),
                Some(vec![])
            );
        }
        assert_eq!(
            decode(power(75, 1, 1), || Some(SYSTEM_POWER_CAPABILITIES {
                BatteriesAreShortTerm: true,
                ..portable().unwrap()
            })),
            Some(vec![])
        );
        assert_eq!(
            decode(power(100, 1, 1), || Some(Default::default())),
            Some(vec![])
        );
        assert_eq!(decode(power(30, 0, 2), || None), None);
    }
    #[test]
    fn exact_windows_percentage_and_independent_ac_and_charge_state() {
        for level in 0..=255 {
            for (ac, flags, charging, supplied) in [
                (0, 0, false, Supply::Battery),
                (0, 4, false, Supply::Battery),
                (0, 8, false, Supply::Battery),
                (1, 9, true, Supply::External),
                (1, 0, false, Supply::External),
                (1, UNKNOWN, false, Supply::External),
                (UNKNOWN, UNKNOWN, false, Supply::Unknown),
                (UNKNOWN, 8, true, Supply::Unknown),
            ] {
                let mut rows = decode(power(level, ac, flags), portable).unwrap();
                let d = rows.pop().unwrap();
                assert!(rows.is_empty());
                assert_eq!(d.live(), level <= 100);
                assert_eq!(d.percent, if level <= 100 { i32::from(level) } else { -1 });
                assert_eq!(d.charging, charging && level <= 100);
                assert_eq!(d.system_power, Some(supplied));
                assert!(!d.full && !d.low_signal && !d.inferred_full);
                assert!(d.usb_id.is_none() && d.input_id.is_none());
            }
        }
    }
}
