//! Stateful GET_REPORT stream assembly. Framing and reply selection come from the route.
use super::*;
use std::{collections::BTreeMap, sync::Mutex, time::Instant};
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
            && self
                .sequence_pair
                .is_none_or(|[a, b]| a > 0 && a < b && u16::from(b) < self.size)
            && self
                .charging_key
                .as_ref()
                .is_none_or(|k| self.text.is_some() && !k.is_empty())
            && valid(&self.ack, 1)
            && self
                .text
                .as_ref()
                .is_none_or(|a| a.iter().all(|s| !s.is_empty()))
    }
}
#[derive(Default)]
struct Stream {
    data: Vec<u8>,
    ack: bool,
}
impl Stream {
    fn feed(&mut self, p: &Pipe, raw: &[u8], accept: &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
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
            if !s.contains(tag) {
                return None;
            }
            return s
                .split(key)
                .skip(1)
                .filter_map(|part| {
                    let value = part.split_once('"')?.0;
                    if value.len() > 4 || !value.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    let mut r = vec![value.parse::<u8>().ok()?];
                    if let Some(key) = &p.charging_key
                        && let Some((_, suffix)) = s.rsplit_once(key)
                        && let Some((state @ ("0" | "1"), _)) = suffix.split_once('"')
                    {
                        r.push(u8::from(state == "1"));
                    }
                    accept(&r).then_some(r)
                })
                .last();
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
static HEALTH: Mutex<BTreeMap<(u16, u16), (Instant, u8)>> = Mutex::new(BTreeMap::new());
pub(super) fn read(api: &HidApi, info: &DeviceInfo, f: &Flow) -> Option<Device> {
    let id = (info.vendor_id(), info.product_id());
    let p = f.steps.last()?.pipe.as_ref()?;
    if p.exclude_suffix.as_ref().is_some_and(|v| {
        super::super::product(info, "")
            .to_ascii_lowercase()
            .ends_with(v)
    }) {
        HEALTH.lock().ok()?.remove(&id);
        return None;
    }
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
        let mut result = None;
        for i in 0..pipe.reads {
            if pipe.settle > 0 && i >= pipe.settle && (result.is_some() || frames == 0) {
                break;
            }
            wait();
            let Some(raw) = get() else { continue };
            frames += 1;
            if raw.get(1) == Some(&0) {
                empty += 1
            }
            if pipe.fresh && before.as_ref() == Some(&raw) && i + 1 < pipe.reads {
                continue;
            }
            if let Some(v) = stream.feed(pipe, &raw, accept) {
                // Stealth 600 sends charging in a later fragment. Keep
                // the level if that optional field never arrives.
                if pipe.settle == 0 && (pipe.charging_key.is_none() || v.len() > 1) {
                    return Some(v);
                }
                result = Some(v);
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
    if p.zero_delay > 0 || p.silent.is_some() {
        let mut health = HEALTH.lock().ok()?;
        let (first, count) = health.entry(id).or_insert((Instant::now(), 0));
        *count = if frames > 0 && frames == empty {
            count.saturating_add(1)
        } else {
            0
        };
        if let Some((limit, msg)) = &p.silent
            && *count >= *limit
        {
            d.asleep = true;
            d.detail = msg.clone()
        }
        if d.percent == 0 && first.elapsed().as_secs() < u64::from(p.zero_delay) {
            d.asleep = true
        }
        if d.asleep {
            d.percent = -1;
            d.charging = false
        }
    }
    Some(d)
}
#[cfg(test)]
mod tests {
    use super::*;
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
