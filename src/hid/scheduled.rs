//! Scheduled HID reads with configurable collection, validation and part layout.
use super::{
    Device, HidApi, ignored, lengths, opaque,
    profile_policy::{SHARED, SharedInput},
    query,
};
use crate::Component;
use std::time::Duration;

pub(super) fn reserved(vid: u16, pid: u16) -> bool {
    super::profile_policy::shared((vid, pid)).is_some()
        || super::profile_policy::excluded((vid, pid))
}
pub(crate) fn scheduled_key(key: &str) -> bool {
    SHARED.iter().any(|d| key.starts_with(&d.spec.identity))
}
impl SharedInput {
    fn attach(&self, reading: Device, personal: bool) -> Device {
        let mut device = reading.with_product(self.product);
        if personal {
            // Retain the receiver identity for history and input tracking,
            // without applying the deleted factory rule to the personal decoder.
            device.library_id = None;
            // Shared receivers use a stable scheduled key rather than
            // custom:<id>. Do not inherit the library curve through input_id.
            device.calibration.get_or_insert_with(Default::default);
        }
        device
    }

    fn accepts(&self, vid: u16, pid: u16, usage: (u16, u16), sizes: (u16, u16, u16)) -> bool {
        (vid, pid) == self.product
            && usage == self.collection
            && sizes.0 == self.report.1
            && usize::from(sizes.1) == self.output.len()
    }
    fn detail(&self, r: &[u8], d: &mut Device) {
        if let Some((label, i, max)) = &self.spec.detail
            && let Some(v) = r.get(*i)
            && v <= max
        {
            d.detail = format!("{label} {v}");
        }
    }
    fn decode(&self, r: &[u8], key: &str) -> Option<Device> {
        if !self.valid_frame(r) {
            return None;
        }
        let mut d = Device {
            key: key.into(),
            name: self.name.clone(),
            via: self.via.into(),
            kind: self.kind.clone(),
            connected: false,
            ..Device::default()
        };
        let report =
            super::engine::report_by_id(&super::engine::key(self.product), &self.template)?;
        for part in &report.frames {
            let value = part.decode(r)?;
            let online = part.online(r);
            let level = value.percent;
            let charging = online && value.charging;
            let muted = online && part.muted(r);
            let percent = if online { i32::from(level) } else { -1 };
            d.batteries.push(Component {
                name: part.label.clone()?,
                low_signal: online && value.low,
                millivolts: if online { value.mv.into() } else { 0 },
                percent,
                level: String::new(),
                status: String::new(),
                charging,
                muted,
                online,
                inferred_full: false,
                full_signal: value.full.is_some(),
                full: online && value.full == Some(true),
            });
        }
        d.battery_summary = crate::BatterySummary::FirstLowest;
        d.summarize_batteries();
        d.connected = d.percent >= 0;

        self.detail(r, &mut d);
        Some(d)
    }
}
pub fn receiver_interval() -> Duration {
    SHARED
        .iter()
        .map(super::custom::shared_interval)
        .min()
        .unwrap_or(Duration::from_secs(60))
}
pub fn poll_scheduled() -> Vec<Device> {
    let Ok(api) = HidApi::new() else {
        return vec![];
    };
    let mut out = vec![];
    for input in SHARED.iter() {
        let Ok(_guard) = input.transaction.try_lock() else {
            continue;
        };
        let (vid, pid) = input.product;
        if ignored(vid, pid) || super::custom::replaced(input.product) {
            continue;
        }
        let receivers = api
            .device_list()
            .filter(|c| {
                (c.vendor_id(), c.product_id()) == input.product
                    && (c.usage_page(), c.usage()) == input.collection
                    && !super::safety::blocked(c)
            })
            .collect::<Vec<_>>();
        let custom = if receivers.len() == 1 {
            super::custom::override_for(input)
        } else {
            None
        };
        // A shared personal decoder owns this scheduled read. Hiding the
        // factory rule must not disable its transport or start a second poller.
        if custom.is_none() && super::custom::native::disabled(input.product) {
            continue;
        }
        let timeout = custom.as_ref().map_or_else(
            || super::engine::timeout(input.product, 750),
            |rule| rule.timeout(),
        );
        let Some(template) =
            super::engine::report_by_id(&super::engine::key(input.product), &input.template)
        else {
            continue;
        };
        let request = custom
            .as_ref()
            .and_then(|rule| rule.request())
            .unwrap_or(&template.request);
        for info in receivers {
            let Some(size) = lengths(info) else { continue };
            if !input.accepts(vid, pid, (info.usage_page(), info.usage()), size) {
                continue;
            }
            let Ok(device) = info.open_device(&api) else {
                continue;
            };
            let key = format!("{}{}", input.spec.identity, opaque(info.path().to_bytes()));
            if !ignored(vid, pid)
                && let Some(reading) = query(&device, request, timeout, |r| match &custom {
                    Some(rule) => rule.decode(r, &key).map(|mut d| {
                        input.detail(r, &mut d);
                        d
                    }),
                    None => input.decode(r, &key),
                })
            {
                out.push(
                    input
                        .attach(reading, custom.is_some())
                        .with_hid_identity(info),
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const VID: u16 = 0x3547;
    const RX: u16 = 0x0411;
    const CAMERA: u16 = 0x0412;
    fn target() -> &'static SharedInput {
        super::super::profile_policy::shared((VID, RX)).unwrap()
    }
    fn decode(r: &[u8], key: &str) -> Option<Device> {
        target().decode(r, key)
    }

    fn sample() -> [u8; 64] {
        let mut r = [0; 64];
        // Report ID is included. The 04 in the example is offset 21.
        r[..23].copy_from_slice(&[
            0x55, 0xBB, 0xDD, 0x10, 0x80, 0, 0x10, 1, 0, 0x60, 0, 0, 0, 2, 1, 0, 1, 0, 0, 0, 0, 4,
            0,
        ]);
        r
    }

    #[test]
    fn personal_decoder_keeps_the_receiver_key_without_the_factory_binding() {
        for driver in SHARED.iter() {
            let key = format!("{}sample", driver.spec.identity);
            let reading = Device {
                key: key.clone(),
                ..Default::default()
            };
            let factory = driver.attach(reading.clone(), false);
            let personal = driver.attach(reading.clone(), true);
            assert!(factory.calibration.is_none());
            assert_eq!(personal.calibration.as_deref(), Some(&Default::default()));
            let explicit = std::sync::Arc::new(crate::battery::options::Options {
                learning: false,
                ..Default::default()
            });
            let configured = driver.attach(
                Device {
                    calibration: Some(explicit.clone()),
                    ..reading
                },
                true,
            );
            assert_eq!(configured.calibration, Some(explicit));
            assert!(super::super::custom::native::rule_id(&factory).is_some());
            assert!(super::super::custom::native::rule_id(&personal).is_none());
            assert_eq!(personal.key, key);
            assert_eq!(personal.usb_id, Some(driver.product));
        }
    }

    #[test]
    fn exact_request_and_dedicated_collection() {
        assert_eq!(u32::from(target().interval_sec) * 1000, 3000);
        assert_eq!(target().output.len(), 64);
        assert_eq!(&target().output[..7], &[0x55, 0xAA, 0xDD, 0x10, 0x40, 0, 0]);
        assert!(target().output[7..].iter().all(|b| *b == 0));
        assert!(target().accepts(VID, RX, (0xFF90, 1), (64, 64, 0)));
        assert!(!target().accepts(VID, CAMERA, (0xFF90, 1), (64, 64, 0)));
        assert!(!target().accepts(VID, RX, (0xFF90, 2), (64, 64, 0)));
        assert!(!target().accepts(VID, RX, (0xFF90, 1), (63, 64, 0)));
        assert!(!target().accepts(VID, RX, (0xFF90, 1), (64, 65, 0)));
        assert!(!target().accepts(0x38A6, 1, (0xFF90, 1), (64, 64, 0)));
        assert!(super::super::matched(VID, RX));
        assert!(super::super::matched(VID, CAMERA));
    }

    #[test]
    fn sample_distinguishes_an_offline_transmitter_from_empty() {
        let d = decode(&sample(), "test").unwrap();
        assert_eq!(d.via, "2.4 GHz");
        assert_eq!(d.percent, 96);
        assert!(d.live() && !d.charging);
        assert_eq!(d.batteries.len(), 2);
        assert_eq!(
            d.batteries[0],
            Component {
                name: "TX1".into(),
                percent: 96,
                ..Default::default()
            }
        );
        assert_eq!(
            d.batteries[1],
            Component {
                name: "TX2".into(),
                percent: -1,
                online: false,
                ..Default::default()
            }
        );
        assert_eq!(d.detail, "Noise reduction 2");
        let mut r = sample();
        r[8] = 1;
        let d = decode(&r, "test").unwrap();
        assert!(d.live());
        assert_eq!(d.percent, 0);
        assert!(d.batteries[1].online);
    }

    #[test]
    fn monitored_pair_rejects_rebound_without_suppressing_other_transmitter() {
        let mut tracker = crate::battery::Tracker::default();
        let mut r = sample();
        for (now, fields, flags, expected) in [
            (0, [1, 1, 40, 80], 0, 40),
            (5, [1, 1, 41, 85], 9, 40),
            (10, [0, 1, 0, 85], 0, 85),
        ] {
            r[7..11].copy_from_slice(&fields);
            r[22] = flags;
            let mut d = decode(&r, "test").unwrap();
            tracker.adjust(&mut d, now);
            assert_eq!(d.percent, expected);
            if now == 5 {
                assert!(d.batteries[0].muted && d.batteries[1].charging);
                assert_eq!(d.batteries[1].percent, 85);
            }
        }
    }

    #[test]
    fn dual_transmitters_keep_mute_and_charging_independent() {
        let mut r = sample();
        r[7..11].copy_from_slice(&[1, 1, 93, 63]);
        r[22] = 0b1001;
        let d = decode(&r, "test").unwrap();
        assert_eq!((d.percent, d.charging), (63, true));
        assert!(d.batteries[0].muted && !d.batteries[0].charging);
        assert!(!d.batteries[1].muted && d.batteries[1].charging);
        r[22] = 0b0110;
        let d = decode(&r, "test").unwrap();
        assert_eq!((d.percent, d.charging), (63, false));
        assert!(!d.batteries[0].muted && d.batteries[0].charging);
        assert!(d.batteries[1].muted && !d.batteries[1].charging);
        r[9] = 63;
        let tie = decode(&r, "test").unwrap();
        assert_eq!((tie.percent, tie.charging), (63, true));
    }

    #[test]
    fn ignore_stale_fields_on_offline_transmitters() {
        let mut r = sample();
        r[7..11].copy_from_slice(&[0, 1, 10, 100]);
        r[22] = 0xFF;
        let d = decode(&r, "test").unwrap();
        assert_eq!((d.percent, d.charging), (100, true));
        assert!(!d.batteries[1].full);
        assert!(!d.batteries[0].muted && !d.batteries[0].charging);
        r[8] = 0;
        let d = decode(&r, "test").unwrap();
        assert_eq!((d.percent, d.connected, d.charging), (-1, false, false));
        assert!(
            d.batteries
                .iter()
                .all(|b| !b.online && !b.full && b.percent == -1)
        );
    }

    #[test]
    fn power_off_keeps_the_last_live_minimum_without_reviving_either_mic() {
        use crate::monitor::{Feed, Monitor};
        let mut m = Monitor::default();
        let mut r = sample();
        let now = 1_760_000_000;
        for (i, fields) in [[1, 1, 94, 38], [1, 0, 94, 38], [0; 4], [0; 4]]
            .into_iter()
            .enumerate()
        {
            r[7..11].copy_from_slice(&fields);
            r[22] = 0x0f;
            let d = decode(&r, "lark:a2:test").unwrap();
            m.receive(Feed::Scheduled, vec![d], now + 3 * i as i64);
            assert_eq!(m.minimum(), [Some(38), Some(94), None, None][i]);
        }
        let off = &m.devices[0];
        assert_eq!((off.percent, off.cached_at), (94, Some(now + 3)));
        assert!(!off.connected && !off.charging);
        assert!(
            off.batteries
                .iter()
                .all(|b| !b.online && !b.muted && !b.charging && b.percent == -1)
        );
    }

    #[test]
    fn malformed_headers_lengths_online_bits_and_levels_are_rejected() {
        assert!(decode(&target().output, "test").is_none());
        assert!(decode(&sample()[..63], "test").is_none());
        assert!(decode(&[0; 65], "test").is_none());
        for (index, value) in [
            (0, 0),
            (1, 0xAA),
            (2, 1),
            (3, 2),
            (5, 1),
            (6, 15),
            (6, 58),
            (7, 2),
            (8, 2),
            (9, 101),
            (10, 255),
        ] {
            let mut r = sample();
            r[index] = value;
            assert!(
                decode(&r, "test").is_none(),
                "accepted malformed byte {index}"
            );
        }
        let mut max = sample();
        max[6] = 57;
        max[13] = 255;
        assert!(decode(&max, "test").unwrap().detail.is_empty());
    }

    #[test]
    fn transmitter_state_round_trips_in_device_json() {
        let device = decode(&sample(), "test").unwrap();
        let json = serde_json::to_value(&device).unwrap();
        assert_eq!(json["batteries"][1]["online"], false);
        assert_eq!(json["batteries"][0]["muted"], false);
        assert_eq!(serde_json::from_value::<Device>(json).unwrap(), device);
    }

    #[test]
    #[ignore = "Only polls the explicitly matched USB LARK A2 with a status request"]
    fn attached_lark() {
        let devices = poll_scheduled();
        assert!(
            !devices.is_empty(),
            "LARK A2 did not return a valid status reply"
        );
        println!("LARK A2 status reports decoded: {}", devices.len());
        for tx in devices.iter().flat_map(|d| &d.batteries) {
            println!(
                "{} online={} battery={} charging={} muted={}",
                tx.name, tx.online, tx.percent, tx.charging, tx.muted
            );
        }
        for d in devices {
            assert_eq!(d.batteries.len(), 2);
            assert!(
                d.batteries
                    .iter()
                    .all(|tx| tx.online == (0..=100).contains(&tx.percent))
            );
        }
    }
}
