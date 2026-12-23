//! Watch only unambiguous, known status collections. Read all valid battery
//! messages, including replies to another client. If that stream goes quiet,
//! refresh just this endpoint, never the entire HID inventory.
use super::{
    Device, DeviceInfo, HidApi, Reading, blocked, custom, ignored, lengths, mice, models,
    notify_change, vgn,
};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
type Pair = (u16, u16);
const PERIOD: Duration = Duration::from_secs(5);
const FRESH: Duration = Duration::from_secs(2);
static ENABLED: AtomicBool = AtomicBool::new(false);
static CHANNELS: Mutex<BTreeMap<Pair, Arc<Channel>>> = Mutex::new(BTreeMap::new());

pub fn enable_power_events() {
    ENABLED.store(true, Ordering::Release);
}

struct Channel {
    path: String,
    stop: AtomicBool,
    sample: Mutex<Option<(Instant, Reading)>>,
}
impl Channel {
    fn running(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
    }
}
#[derive(Default)]
struct Stream {
    id: Pair,
    compx: bool,
    link: Option<(Instant, bool)>,
    battery: Option<Instant>,
    requested: Option<Instant>,
    waiting: Option<Instant>,
}
impl Stream {
    fn decode(&mut self, frame: &[u8], now: Instant, receiver: bool) -> Option<Reading> {
        if let Some(up) = vgn::online(frame) {
            self.link = Some((now, up));
            if !up {
                self.waiting = None;
            }
            return None;
        }
        let reading = super::engine::report(self.id, if self.compx { "Compx" } else { "Da" })
            .decode(frame)?;
        if frame.get(5) != Some(&2)
            || frame.get(7).is_none_or(|b| *b > 1)
            || receiver
                && !self
                    .link
                    .is_some_and(|(time, up)| up && now.duration_since(time) < FRESH)
        {
            return None;
        }
        self.battery = Some(now);
        self.waiting = None;
        Some(reading)
    }
    fn due(&mut self, now: Instant, receiver: bool) -> Option<u8> {
        if let Some(sent) = self.waiting {
            if now.duration_since(sent) > Duration::from_millis(900) {
                self.waiting = None;
            } else if self.link.is_some_and(|(time, up)| up && time >= sent) {
                self.waiting = None;
                return Some(4);
            }
            return None;
        }
        // Never start polling a dormant receiver or chase an unanswered
        // request. A full scan or fresh external traffic rearms the timer.
        let last = self.battery?;
        if now.duration_since(last) < PERIOD
            || self.requested.is_some_and(|t| t >= last)
            || receiver && !self.link.is_some_and(|(_, up)| up)
        {
            return None;
        }
        self.requested = Some(now);
        if receiver {
            self.waiting = Some(now);
            Some(3)
        } else {
            Some(4)
        }
    }
}

fn watch(
    api: &HidApi,
    info: &DeviceInfo,
    id: Pair,
    receiver: bool,
    path: String,
) -> Option<Arc<Channel>> {
    let device = info.open_device(api).ok()?;
    let channel = Arc::new(Channel {
        path,
        stop: AtomicBool::new(false),
        sample: Mutex::new(None),
    });
    let worker = channel.clone();
    thread::Builder::new()
        .name("battery-power".into())
        .spawn(move || {
            let compx = models::lookup(id.0, id.1).is_some_and(|b| {
                matches!(
                    b.driver,
                    models::Driver::Mouse {
                        protocol: mice::Protocol::Compx,
                        ..
                    }
                )
            });
            let mut state = Stream {
                id,
                compx,
                ..Default::default()
            };
            let mut frame = [0u8; 17];
            let mut rejected = false;
            while worker.running() && !ignored(id.0, id.1) {
                let Ok(n) = device.read_timeout(&mut frame, 200) else {
                    break;
                };
                if !worker.running() {
                    break;
                }
                let now = Instant::now();
                if n == 17 {
                    let previous = state.link;
                    let sample = state.decode(&frame, now, receiver);
                    if receiver && state.link.is_some_and(|(_, up)| !up) {
                        if let Ok(mut pending) = worker.sample.lock() {
                            pending.take();
                        }
                        // One negative reply may race a wake-up. Let the standard
                        // driver confirm a sustained loss, not a single frame.
                        if previous.is_some_and(|(_, up)| up) && !rejected {
                            notify_change();
                            rejected = true;
                        }
                    }
                    if let Some(value) = sample
                        && let Ok(mut pending) = worker.sample.lock()
                    {
                        rejected = false;
                        *pending = Some((now, value));
                    }
                }
                if let Some(command) = state.due(now, receiver)
                    && !custom::configured(id.0, id.1)
                    && !ignored(id.0, id.1)
                    && worker.running()
                    && if command == 4 {
                        device
                            .write(
                                &super::engine::report(id, if compx { "Compx" } else { "Da" })
                                    .request,
                            )
                            .is_err()
                    } else {
                        device.write(&vgn::da_request(command)).is_err()
                    }
                {
                    break;
                }
            }
            worker.stop.store(true, Ordering::Release);
        })
        .ok()?;
    Some(channel)
}

pub(super) fn sync(api: &HidApi) {
    if !ENABLED.load(Ordering::Acquire) {
        return;
    }
    let mut targets = BTreeMap::new();
    for c in api.device_list() {
        if (c.usage_page(), c.usage()) != (0xff02, 2)
            || blocked(c)
            || matches!(c.bus_type(), hidapi::BusType::Bluetooth)
        {
            continue;
        }
        let id = (c.vendor_id(), c.product_id());
        let Some(binding) = models::lookup(id.0, id.1) else {
            continue;
        };
        let receiver = match binding.driver {
            models::Driver::Vgn {
                family: vgn::Family::Da,
                receiver,
            } => receiver,
            models::Driver::Mouse {
                protocol: mice::Protocol::Compx,
                wired,
                ..
            } => !wired,
            _ => continue,
        };
        if custom::configured(id.0, id.1) || !matches!(lengths(c), Some((17, 17, _))) {
            continue;
        }
        targets.entry(id).and_modify(|t| *t = None).or_insert(Some((
            c,
            receiver,
            super::opaque(c.path().to_bytes()),
        )));
    }
    let Ok(mut channels) = CHANNELS.lock() else {
        return;
    };
    channels.retain(|id, w| {
        let keep = w.running()
            && targets
                .get(id)
                .and_then(Option::as_ref)
                .is_some_and(|(_, _, p)| p == &w.path);
        if !keep {
            w.stop.store(true, Ordering::Release);
        }
        keep
    });
    for (id, target) in targets {
        if let Some((c, receiver, path)) = target
            && !channels.contains_key(&id)
            && let Some(w) = watch(api, c, id, receiver, path)
        {
            channels.insert(id, w);
        }
    }
}

/// Only update a unique, already identified standard device. Never turn a
/// cached radio frame or a different slot on the same receiver into a sample.
pub fn power_events(devices: &[Device]) -> Vec<Device> {
    let Ok(channels) = CHANNELS.lock() else {
        return vec![];
    };
    let mut rows = vec![];
    for (id, w) in channels.iter() {
        if !w.running() || ignored(id.0, id.1) {
            continue;
        }
        let Some((time, reading)) = w.sample.lock().ok().and_then(|mut x| x.take()) else {
            continue;
        };
        if time.elapsed() > FRESH || custom::configured(id.0, id.1) {
            continue;
        }
        let mut matches = devices.iter().filter(|d| {
            d.input_id == Some(*id)
                && crate::monitor::Feed::of(&d.key) == crate::monitor::Feed::Standard
        });
        let Some(d) = matches.next() else { continue };
        if matches.next().is_some() || !d.batteries.is_empty() || !d.level.is_empty() {
            continue;
        }
        rows.push(Device {
            connected: true,
            asleep: false,
            radio_silent: false,
            cached_at: None,
            detail: String::new(),
            charging: reading.charging,
            percent: reading.percent.into(),
            millivolts: reading.mv.into(),
            ..d.clone()
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires an awake, supported receiver on this PC"]
    fn attached_power_stream() {
        let api = HidApi::new().unwrap();
        enable_power_events();
        sync(&api);
        let ids: Vec<_> = CHANNELS.lock().unwrap().keys().copied().collect();
        println!("channels {ids:X?}");
        let mut monitor = crate::monitor::Monitor::default();
        let rows: Vec<_> = api
            .device_list()
            .filter(|info| ids.contains(&(info.vendor_id(), info.product_id())))
            .filter_map(|i| {
                super::super::single(&api, i)
                    .map(|d| d.with_product((i.vendor_id(), i.product_id())))
            })
            .collect();
        for d in &rows {
            println!(
                "initial {} raw={} mV={} live={}",
                d.name,
                d.percent,
                d.millivolts,
                d.live()
            );
        }
        assert!(rows.iter().any(Device::live));
        monitor.accept(rows, chrono::Utc::now().timestamp());
        let start = Instant::now();
        let mut count = 0;
        while start.elapsed() < Duration::from_secs(13) {
            thread::sleep(Duration::from_millis(100));
            let events = power_events(&monitor.devices);
            if let Some(d) = events.first() {
                let key = d.key.clone();
                print!(
                    "{:?} raw={} mv={} charging={}",
                    start.elapsed(),
                    d.percent,
                    d.millivolts,
                    d.charging
                );
                monitor.receive_power(events, chrono::Utc::now().timestamp());
                let d = monitor.devices.iter().find(|d| d.key == key).unwrap();
                println!(" display={} live={}", d.percent, d.live());
                count += 1;
            }
        }
        assert!(count >= 2);
    }
    #[test]
    #[ignore = "Requires a physical mouse: move, leave still for 75 seconds, then move again"]
    fn attached_sleep_hold_cycle() {
        const SLEEP_SECONDS: i64 = 60;
        let api = HidApi::new().unwrap();
        let info = api
            .device_list()
            .find(|i| {
                (i.usage_page(), i.usage()) == (0xff02, 2)
                    && !blocked(i)
                    && models::lookup(i.vendor_id(), i.product_id()).is_some_and(|m| {
                        matches!(
                            m.driver,
                            models::Driver::Vgn {
                                family: vgn::Family::Da,
                                receiver: true
                            }
                        )
                    })
            })
            .expect("connect a supported wireless mouse receiver");
        let mut m = crate::monitor::Monitor::default();
        let start = Instant::now();
        let mut last_live = None;
        let mut first_sleep = None;
        let mut expired = false;
        let mut previous = None;
        let mut poll = Instant::now();
        while start.elapsed() < Duration::from_secs(300) {
            if Instant::now() >= poll {
                if let Some(d) = super::super::single(&api, info) {
                    let now = chrono::Utc::now().timestamp();
                    if d.live() {
                        println!(
                            "device {}% {} mV charging={}",
                            d.percent, d.millivolts, d.charging
                        );
                    }
                    let alerts = m.accept(
                        vec![d.with_product((info.vendor_id(), info.product_id()))],
                        now,
                    );
                    let current = &m.devices[0];
                    if current.live() {
                        if expired {
                            assert_eq!(m.tray_meter().0, Some(current.percent));
                            assert!(!current.holding());
                            if models::power(info.vendor_id(), info.product_id())
                                .is_some_and(|p| p.discharge.is_some())
                                && !current.charging
                                && let Some((_, level)) = last_live
                            {
                                assert!(current.percent <= level);
                            }
                            println!("awake {:?} fresh {}%", start.elapsed(), current.percent);
                            return;
                        }
                        last_live = Some((now, current.percent));
                        first_sleep = None;
                    } else if let Some((stamp, level)) = last_live
                        && current.connected
                        && (current.asleep || current.holding())
                    {
                        let since = *first_sleep.get_or_insert(now);
                        assert!(alerts.is_empty());
                        assert_eq!(current.cached_at, Some(stamp));
                        if now - since < SLEEP_SECONDS {
                            assert!(current.holding());
                            assert_eq!(m.tray_meter().0, Some(level));
                        }
                    }
                }
                poll = Instant::now() + Duration::from_secs(3);
            }
            let now = chrono::Utc::now().timestamp();
            m.expire_sleep_holds(now);
            if let Some(d) = m.devices.first() {
                let state = (d.live(), d.asleep, d.holding(), m.tray_meter().0);
                if previous != Some(state) {
                    println!(
                        "{:?} live={} asleep={} holding={} tray={:?} cached={:?}",
                        start.elapsed(),
                        d.live(),
                        d.asleep,
                        d.holding(),
                        m.tray_meter().0,
                        d.cached_at
                    );
                    previous = Some(state);
                }
                if let Some(t) = first_sleep
                    && now - t >= SLEEP_SECONDS
                    && d.asleep
                {
                    assert!(!d.holding() && m.tray_meter().0.is_none());
                    if !expired {
                        println!("expired after {} seconds; move now", now - t);
                    }
                    expired = true;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("did not observe a full sleep and wake cycle");
    }

    fn frame(op: u8, data: &[u8]) -> [u8; 17] {
        let mut f = vgn::da_request(op);
        f[5] = 2;
        f[6..6 + data.len()].copy_from_slice(data);
        f[16] = f[..16].iter().fold(0x55u8, |s, x| s.wrapping_sub(*x));
        f
    }
    #[test]
    fn captured_charge_cycle_updates_status_before_adjusting_percentage() {
        let mut stream = Stream::default();
        let mut m = crate::monitor::Monitor::default();
        let mut row = Device {
            key: "rx".into(),
            kind: "mouse".into(),
            input_id: Some((0x3554, 0xfb56)),
            percent: 55,
            millivolts: 3963,
            ..Device::default()
        };
        m.accept(vec![row.clone()], 100);
        let start = Instant::now();
        for (t, packet, charging, expected) in [
            (
                5,
                [8, 4, 0, 0, 0, 2, 80, 1, 0x10, 0x94, 0, 0, 0, 0, 0, 0, 0x52],
                true,
                66,
            ),
            (
                95,
                [8, 4, 0, 0, 0, 2, 80, 1, 0x10, 0x94, 0, 0, 0, 0, 0, 0, 0x52],
                true,
                80,
            ),
            (
                96,
                [8, 4, 0, 0, 0, 2, 85, 0, 0x0f, 0xbf, 0, 0, 0, 0, 0, 0, 0x24],
                false,
                80,
            ),
            (
                115,
                [8, 4, 0, 0, 0, 2, 75, 0, 0x0f, 0x9b, 0, 0, 0, 0, 0, 0, 0x52],
                false,
                74,
            ),
            (
                120,
                [8, 4, 0, 0, 0, 2, 75, 0, 0x0f, 0x9b, 0, 0, 0, 0, 0, 0, 0x52],
                false,
                74,
            ),
            (
                180,
                [8, 4, 0, 0, 0, 2, 65, 0, 0x0f, 0x9b, 0, 0, 0, 0, 0, 0, 0x5c],
                false,
                74,
            ),
        ] {
            let now = start + Duration::from_secs(t);
            stream.decode(&frame(3, &[1]), now, true);
            let reading = stream.decode(&packet, now, true).unwrap();
            row.charging = reading.charging;
            row.percent = reading.percent.into();
            row.millivolts = reading.mv.into();
            assert!(
                m.receive_power(vec![row.clone()], 100 + t as i64)
                    .is_empty()
            );
            let d = &m.devices[0];
            assert_eq!((d.charging, d.percent), (charging, expected));
            assert_eq!(m.minimum(), Some(expected));
        }
    }
    #[test]
    fn only_valid_online_packets_rearm_the_fallback() {
        let mut s = Stream::default();
        let now = Instant::now();
        let up = frame(3, &[1]);
        let down = frame(3, &[0]);
        let level = frame(4, &[75, 0, 15, 155]);
        assert!(s.decode(&level, now, true).is_none());
        s.decode(&up, now, true);
        assert_eq!(s.decode(&level, now, true).unwrap().mv, 3995);
        assert_eq!(s.due(now + PERIOD, true), Some(3));
        let next = now + PERIOD;
        s.decode(&up, next, true);
        assert_eq!(s.due(next, true), Some(4));
        assert!(s.due(next + PERIOD, true).is_none());
        s.decode(&down, next, true);
        assert!(s.decode(&level, next, true).is_none());
        assert!(s.due(next + PERIOD, true).is_none());
    }
    #[test]
    fn external_reports_suppress_duplicate_queries_and_reject_bad_frames() {
        let mut s = Stream::default();
        let mut t = Instant::now();
        for p in [75, 65] {
            s.decode(&frame(3, &[1]), t, true);
            let mut report = frame(4, &[p, 0, 15, 155]);
            assert_eq!(s.decode(&report, t, true).unwrap().percent, p);
            report[6] += 1;
            assert!(s.decode(&report, t, true).is_none());
            t += Duration::from_secs(4);
            assert_eq!(s.due(t, true), None);
            assert!(s.decode(&frame(4, &[75, 0, 15, 155]), t, true).is_none());
        }
    }
}
