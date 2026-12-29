//! Stateful GET_REPORT stream assembly. Framing and reply selection come from the route.
use super::*;
use crate::hid::attached::Attached;
use std::time::Instant;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Pipe {
    id: u8,
    size: u16,
    reads: u8,
    #[serde(default)]
    flush: u8,
    #[serde(default)]
    fresh: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recipient: Option<[u8; 2]>,
    #[serde(default)]
    output: bool,
    #[serde(default)]
    chunk: Option<[u8; 2]>,
    #[serde(default)]
    frame: Option<[u8; 3]>,
    #[serde(default)]
    ack: Vec<Condition>,
    #[serde(default)]
    marker: Vec<u8>,
    #[serde(default)]
    ignore: Vec<u8>,
    #[serde(default)]
    text: Option<[String; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    charging_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sequence_pair: Option<[u8; 2]>,
    #[serde(default)]
    settle: u8,
    #[serde(default)]
    zero_delay: u16,
    #[serde(default)]
    silent: Option<(u8, String)>,
    #[serde(default)]
    exclude_suffix: Option<String>,
    #[serde(default)]
    title: Option<String>,
}
impl Pipe {
    pub(super) fn valid(&self) -> bool {
        self.size > 0
            && self.size <= 1024
            && self.reads <= 64
            && self.flush <= 32
            && self.recipient.is_none_or(|[i, _]| u16::from(i) < self.size)
            && self
                .sequence_pair
                .is_none_or(|[a, b]| a > 0 && a < b && u16::from(b) < self.size)
            && self
                .charging_key
                .as_ref()
                .is_none_or(|k| self.text.is_some() && !k.is_empty())
            && valid(&self.ack, 1)
            && self.silent.as_ref().is_none_or(|(count, _)| *count > 0)
            && self
                .text
                .as_ref()
                .is_none_or(|a| a.iter().all(|s| !s.is_empty()))
    }

    // Compare only the declared portion. Padding (sometimes unused memory)
    // may vary between GET_REPORT calls without a new message arriving.
    fn message<'a>(&self, raw: &'a [u8]) -> Option<&'a [u8]> {
        if raw.len() > usize::from(self.size) || raw.first() != Some(&self.id) {
            return None;
        }
        if let Some([start, n]) = self.chunk {
            let end = usize::from(start) + usize::from(*raw.get(usize::from(n))?);
            return raw.get(..end);
        }
        Some(raw)
    }

    fn fresh_snapshot(&self, before: Option<&[u8]>, raw: &[u8]) -> bool {
        if !self.fresh {
            return true;
        }
        matches!(
            (before.and_then(|v| self.message(v)), self.message(raw)),
            (Some(old), Some(new)) if old != new
        )
    }
}
#[derive(Default)]
struct Stream {
    data: Vec<u8>,
    ack: bool,
}
impl Stream {
    fn feed(&mut self, p: &Pipe, raw: &[u8], accept: &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        if p.recipient.is_some_and(|[i, v]| {
            p.message(raw).and_then(|frame| frame.get(usize::from(i))) != Some(&v)
        }) {
            return None;
        }
        if !p.marker.is_empty() {
            return raw.windows(p.marker.len()).enumerate().find_map(|(i, b)| {
                let row = &raw[i..];
                (b == p.marker
                    && (p.ignore.is_empty() || !raw[..i].ends_with(&p.ignore))
                    && accept(row))
                .then(|| row.to_vec())
            });
        }
        let Some([start, n]) = p.chunk else {
            return accept(raw).then(|| raw.to_vec());
        };
        if raw.first() != Some(&p.id) {
            return None;
        }
        let start = start as usize;
        self.data
            .extend_from_slice(raw.get(start..start + usize::from(*raw.get(n as usize)?))?);
        if let Some([tag, key]) = &p.text {
            let s = String::from_utf8_lossy(&self.data);
            // One read can include several status records. Never combine a
            // new percentage with another record's charging flag, or search
            // backwards past a newer partial or invalid reading.
            let row = s.rsplit_once(tag)?.1.split('}').next()?;
            let (before, after) = row.rsplit_once(key)?;
            let (value, tail) = after.split_once('"')?;
            if value.len() > 4 || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut r = vec![value.parse::<u8>().ok()?];
            let fields = if before.contains(key) { tail } else { row };
            if let Some(charging) = &p.charging_key
                && let Some((_, suffix)) = fields.rsplit_once(charging)
                && let Some((state @ ("0" | "1"), _)) = suffix.split_once('"')
            {
                r.push(u8::from(state == "1"));
            }
            return accept(&r).then_some(r);
        }
        let [head, pos, extra] = p.frame?;
        let pos = pos as usize;
        while self.data.len() >= pos + 2 {
            let n = usize::from(u16::from_le_bytes([self.data[pos], self.data[pos + 1]]));
            if self.data[0] != head || !(2..=256).contains(&n) {
                self.data.remove(0);
                continue;
            }
            let bytes = n + extra as usize;
            if self.data.len() < bytes {
                break;
            }
            let row: Vec<_> = self.data.drain(..bytes).collect();
            if !p.ack.is_empty() && matches(std::slice::from_ref(&row), &p.ack) {
                self.ack = true;
                continue;
            }
            if (self.ack || p.ack.is_empty()) && accept(&row) {
                return Some(row);
            }
        }
        None
    }
}
#[derive(Default)]
struct Health {
    first_level: Option<Instant>,
    empty_polls: u8,
}

static HEALTH: Attached<Health> = Attached::new();

pub(super) fn sync(present: &impl Fn(&String) -> bool) {
    HEALTH.sync(present);
}

impl Health {
    fn observe(&mut self, pipe: &Pipe, device: &mut Device, empty: bool, now: Instant) {
        self.empty_polls = if empty {
            self.empty_polls.saturating_add(1)
        } else {
            0
        };
        if let Some((limit, msg)) = &pipe.silent
            && self.empty_polls >= *limit
        {
            self.first_level = None;
            device.asleep = true;
            device.detail.clone_from(msg);
        }
        if device.asleep {
            device.percent = -1;
            device.charging = false;
            return;
        }
        // Idle time with an empty receiver is not time since the gauge
        // appeared. Preserve an explicit critical signal at any age.
        if pipe.zero_delay > 0 && device.live() {
            let first = *self.first_level.get_or_insert(now);
            if device.percent == 0
                && !device.low_signal
                && now.saturating_duration_since(first).as_secs() < u64::from(pipe.zero_delay)
            {
                device.percent = -1;
                device.recheck_at = Some(first + Duration::from_secs(pipe.zero_delay.into()));
            }
        }
    }
}

pub(super) fn read(api: &HidApi, info: &DeviceInfo, f: &Flow) -> Option<Device> {
    if f.steps
        .iter()
        .any(|s| s.pipe.as_ref().is_some_and(|p| p.fresh))
    {
        // An interrupt received after a write is a live observation even
        // when the battery hasn't changed. Keep it separate from snapshots.
        return crate::hid::session::transaction(info, api, true, |input| {
            read_with_input(api, info, f, Some(input))
        });
    }
    read_with_input(api, info, f, None)
}
fn read_with_input(
    api: &HidApi,
    info: &DeviceInfo,
    f: &Flow,
    interrupt: Option<&HidDevice>,
) -> Option<Device> {
    let p = f.steps.last()?.pipe.as_ref()?;
    if p.exclude_suffix.as_ref().is_some_and(|v| {
        super::super::product(info, "")
            .to_ascii_lowercase()
            .ends_with(v)
    }) {
        HEALTH.forget(&crate::hid::identity::cache_key(info));
        return None;
    }
    let health = (p.zero_delay > 0 || p.silent.is_some())
        .then(|| HEALTH.get(crate::hid::identity::cache_key(info)));
    let input = if p.output {
        Some(crate::hid::access::open(info, api).ok()?)
    } else {
        None
    };
    let dev = super::super::sound_pad::Control::open(api, info)?;
    let mut frames = 0;
    let mut empty = 0;
    let mut wrote = false;
    let result = f.execute(|step, q, _, accept| {
        let pipe = step.pipe.as_ref()?;
        crate::hid::meter::active();
        let get = || dev.input(pipe.id, pipe.size.into());
        let mut before = None;
        for _ in 0..pipe.flush {
            before = get();
            if pipe.frame.is_some() && before.as_ref().is_none_or(|r| r.get(1) == Some(&0)) {
                break;
            }
        }
        let mut packet = q.to_vec();
        packet.resize(pipe.size.into(), 0);
        if let Some([a, b]) = pipe.sequence_pair {
            use std::sync::atomic::{AtomicU8, Ordering};
            static MESSAGE: AtomicU8 = AtomicU8::new(1);
            let id = MESSAGE.fetch_add(1, Ordering::Relaxed);
            packet[usize::from(a)] = id;
            packet[usize::from(b)] = id;
        }
        if pipe.fresh && !crate::hid::session::ready(interrupt?) {
            return None;
        }
        if pipe.output {
            dev.output(&packet)?;
            if let Some(r) = read_until(input.as_ref()?, step.timeout.into(), |r| {
                accept(r).then(|| r.to_vec())
            }) {
                return Some(r);
            }
        } else {
            dev.write(&packet)?
        }
        wrote = true;
        let wait = || thread::sleep(Duration::from_millis(step.delay.into()));
        if pipe.reads == 0 {
            wait();
            return Some(vec![]);
        }
        let mut stream = Stream::default();
        let mut delivered = Stream::default();
        let began = Instant::now();
        let mut previous = None;
        let mut result = None;
        for i in 0..pipe.reads {
            if pipe.settle > 0 && i >= pipe.settle && (result.is_some() || frames == 0) {
                break;
            }
            if pipe.fresh {
                let left =
                    Duration::from_millis(step.timeout.into()).checked_sub(began.elapsed())?;
                let ms = left.as_millis().min(u128::from(step.delay.max(1))) as u64;
                if let Some(row) = crate::hid::listen_until(
                    interrupt?,
                    ms.max(1),
                    |r| delivered.feed(pipe, r, accept),
                    false,
                ) {
                    return Some(row);
                }
                // A query without a baseline can still get a live interrupt.
                // Do not keep asking for snapshots that cannot prove delivery.
                if before.as_deref().and_then(|r| pipe.message(r)).is_none() {
                    continue;
                }
            } else {
                wait();
            }
            let Some(raw) = get() else { continue };
            frames += 1;
            if raw.get(1) == Some(&0) {
                empty += 1
            }
            if pipe.fresh {
                if !pipe.fresh_snapshot(before.as_deref(), &raw)
                    || previous
                        .as_deref()
                        .is_some_and(|prev| pipe.message(prev) == pipe.message(&raw))
                {
                    continue;
                }
                previous = Some(raw.clone());
            }
            let previous_len = stream.data.len();
            if let Some(v) = stream.feed(pipe, &raw, accept) {
                // Stealth 600 sends charging in a later fragment. Keep
                // the level if that optional field never arrives.
                if pipe.settle == 0 && (pipe.charging_key.is_none() || v.len() > 1) {
                    return Some(v);
                }
                result = Some(v);
            } else if pipe.text.is_some() && stream.data.len() > previous_len {
                // The accumulated text no longer identifies a complete level.
                result = None;
            }
        }
        result
    });
    let mut d = result.or_else(|| {
        (f.sleep_on_timeout && (wrote || p.text.is_some())).then(|| Device {
            key: f.key.clone(),
            name: f.name.clone(),
            kind: f.kind.clone(),
            grace_sec: f.grace.unwrap_or(1800),
            via: if f.wired {
                super::super::CABLE
            } else {
                super::super::WIRELESS
            }
            .into(),
            asleep: true,
            ..Device::default()
        })
    })?;
    if let Some(prefix) = &p.title {
        d.name = super::super::product(info, &d.name);
        if !d
            .name
            .to_ascii_lowercase()
            .starts_with(&prefix.to_ascii_lowercase())
        {
            d.name = format!("{prefix} {}", d.name)
        }
    }
    if let Some(health) = health {
        health
            .lock()
            .ok()?
            .observe(p, &mut d, frames > 0 && frames == empty, Instant::now());
    }
    Some(d)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn startup_policy() -> Pipe {
        let file = engine::BASE.configs.load("3329:4B19").unwrap();
        file.flows[0].steps.last().unwrap().pipe.clone().unwrap()
    }

    #[test]
    fn a_replacement_does_not_inherit_elapsed_time_or_generate_a_false_alarm() {
        let p = startup_policy();
        let mut m = crate::monitor::Monitor::default();
        m.settings.low_alerts = true;
        let states = Attached::<Health>::new();
        let now = Instant::now();
        let sample = |key: &str, secs: u64, percent| {
            let mut d = Device {
                key: "control:startup".into(),
                percent,
                usb_id: Some((2, 3)),
                ..Default::default()
            };
            states.get(key.into()).lock().unwrap().observe(
                &p,
                &mut d,
                false,
                now + Duration::from_secs(secs),
            );
            d
        };
        assert!(sample("slot-a", 0, 61).live());
        for sec in [120, 150] {
            let d = sample("slot-b", sec, 0);
            assert!(d.awaiting_level());
            assert_eq!(d.recheck_at, Some(now + Duration::from_secs(210)));
            assert!(m.accept(vec![d], sec as i64 + 1000).is_empty());
            assert!(!m.devices[0].live());
        }
        assert!(sample("slot-a", 150, 0).live());
        assert!(m.accept(vec![sample("slot-b", 172, 67)], 1172).is_empty());
        assert_eq!(m.devices[0].percent, 67);
        assert!(sample("slot-b", 210, 0).live());
        states.sync(&|p| p != "slot-b");
        assert!(sample("slot-b", 220, 0).awaiting_level());
    }

    #[test]
    fn no_gauge_does_not_start_the_clock_and_a_critical_signal_bypasses_it() {
        let p = startup_policy();
        let mut state = Health::default();
        let now = Instant::now();
        let mut d = Device {
            asleep: true,
            ..Default::default()
        };
        state.observe(&p, &mut d, true, now);
        assert!(state.first_level.is_none() && d.detail.is_empty());
        state.observe(&p, &mut d, true, now + Duration::from_secs(60));
        assert!(!d.detail.is_empty() && state.first_level.is_none());
        let mut zero = Device {
            percent: 0,
            ..Default::default()
        };
        let mut critical = zero.clone();
        critical.low_signal = true;
        state.observe(&p, &mut zero, false, now + Duration::from_secs(120));
        assert!(zero.awaiting_level());
        state.observe(&p, &mut critical, false, now + Duration::from_secs(121));
        assert!(critical.live() && critical.low_signal);
        assert_eq!(state.empty_polls, 0);
    }

    #[test]
    fn level_and_power_must_come_from_the_same_status_record() {
        for id in [
            "10F5:2232",
            "10F5:229B",
            "10F5:229E",
            "10F5:2283",
            "10F5:2285",
            "10F5:2287",
        ] {
            let cfg = engine::config(id);
            let s = cfg.flows[0].steps.last().unwrap();
            let mut stream = Stream::default();
            let mut feed = |bytes: &[u8]| {
                let mut raw = vec![7, bytes.len() as u8, 0];
                raw.extend(bytes);
                stream.feed(s.pipe.as_ref().unwrap(), &raw, &|r| s.accepts(r))
            };
            assert_eq!(feed(br#""240":"91","250":"1"}"GSI":{"240":"4"#), None);
            assert_eq!(feed(br#"8","#), Some(vec![48]));
            assert_eq!(feed(br#""250":"1"}"#), Some(vec![48, 1]));
            assert_eq!(feed(br#""GSI":{"240":"6"#), None);
            assert_eq!(feed(br#"1"}"#), Some(vec![61]));
            assert_eq!(feed(br#""BT":{"240":"99","250":"1"}"#), Some(vec![61]));
            assert_eq!(feed(br#""GSI":{"250":"0","240":"54"}"#), Some(vec![54, 0]));
            assert_eq!(feed(br#""GSI":{"240":"102"}"#), None);
        }
    }
    #[test]
    fn stealth_600_retains_level_while_waiting_for_optional_power_fragment() {
        let cfg = engine::config("10F5:2232");
        let s = &cfg.flows[0].steps[0];
        let mut stream = Stream::default();
        let mut feed = |bytes: &[u8]| {
            let mut raw = vec![7, bytes.len() as u8, 0];
            raw.extend(bytes);
            stream.feed(s.pipe.as_ref().unwrap(), &raw, &|r| s.accepts(r))
        };
        assert_eq!(feed(br#""GSI":{"240":"121","240":"5"#), None);
        assert_eq!(feed(br#"7","250":""#), Some(vec![57]));
        assert_eq!(feed(br#"1"}"#), Some(vec![57, 1]));
        let charged = cfg.flows[0].simulate(&[57, 1]).unwrap().1;
        assert_eq!((charged.percent, charged.charging), (57, true));
    }
    #[test]
    fn unchanged_interrupt_can_be_live_but_identical_snapshots_never_advance_time() {
        for key in [
            "34F0:5310",
            "34F0:3210",
            "3738:0072",
            "3738:00EE",
            "3738:00F0",
            "auto:race",
        ] {
            let cfg = engine::config(key);
            let f = &cfg.flows[0];
            let s = &f.steps[0];
            let pipe = s.pipe.as_ref().unwrap();
            let mut r = [0u8; 62];
            r[..12].copy_from_slice(&[7, 9, 128, 5, 93, 5, 0, 214, 12, 0, 0, 53]);
            assert!(!pipe.fresh_snapshot(None, &r));
            assert!(!pipe.fresh_snapshot(Some(&r), &r));
            let mut padding = r;
            padding[61] = 77;
            assert!(!pipe.fresh_snapshot(Some(&r), &padding));
            let mut changed = r;
            changed[11] = 52;
            assert!(pipe.fresh_snapshot(Some(&r), &changed));
            let delivered = |v: &[u8]| {
                let row = Stream::default().feed(pipe, v, &|r| s.accepts(r))?;
                f.simulate(&row).map(|(_, d)| d.percent)
            };
            assert_eq!(delivered(&r), Some(53));
            assert_eq!(delivered(&r), Some(53));
            if key.starts_with("34F0:") {
                assert!(f.matches_layout(5, 0xff13, 1, [62, 62, 0]));
                assert!(!f.matches_layout(5, 0xff13, 1, [64, 64, 0]));
                for (i, v) in [
                    (0, 6),
                    (1, 8),
                    (1, 60),
                    (2, 0),
                    (7, 215),
                    (9, 1),
                    (10, 1),
                    (11, 101),
                ] {
                    let mut other = r;
                    other[i] = v;
                    assert_eq!(delivered(&other), None, "{key}, byte {i}");
                }
            }
        }
    }

    #[test]
    fn stream_reassembles_ack_filters_stale_data_and_extracts_text() {
        let feed = |id: &str, frames: &[&[u8]]| {
            let cfg = engine::config(id);
            let s = cfg.flows[0].steps.last().unwrap();
            let mut stream = Stream::default();
            frames
                .iter()
                .find_map(|v| stream.feed(s.pipe.as_ref().unwrap(), v, &|r| s.accepts(r)))
        };
        let a = [7, 5, 128, 5, 91, 3, 0, 214];
        let b = [7, 11, 128, 12, 0, 5, 93, 5, 0, 214, 12, 0, 0, 97];
        assert!(feed("0ECB:20D9", &[&b]).is_none());
        assert_eq!(feed("0ECB:20D9", &[&a, &b]).unwrap()[8], 97);
        assert_eq!(feed("3738:0072", &[&b]).unwrap()[8], 97);
        assert!(feed("3329:4B19", &[&[5, 91, 3, 0, 214, 12, 0, 0, 97]]).is_none());
        let mut r = [7, 192, 10, 9, 0, 0, 40, 1, 1, 0, 0, 70, 0, 0];
        assert!(feed("413C:A515", &[&r]).is_none());
        r[13] = r[3..13].iter().fold(0, |a, b| a ^ b);
        assert!(feed("413C:A515", &[&r]).is_some());
        let data = br#""GSI" "240":"63" "240":"87""#;
        let mut r = vec![7, data.len() as u8, 0];
        r.extend(data);
        assert_eq!(feed("10F5:2251", &[&r]), Some(vec![87]));
    }
}
