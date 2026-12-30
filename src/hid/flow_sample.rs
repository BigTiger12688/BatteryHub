//! Verification across sibling reports, interrupt-aware feature reads and passive confirmation.
use super::*;
use std::{collections::BTreeMap, sync::Mutex, time::Instant};

static ONLINE: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
pub(super) fn sync(present: impl Fn(&String) -> bool) {
    if let Ok(mut online) = ONLINE.lock() {
        online.retain(|path, _| present(path));
    }
}

/// Some receivers briefly answer "full" when a cable is removed or the
/// peripheral wakes. Never publish that first sample before a second query.
pub(super) fn recheck_full(
    path: String,
    flow: &Flow,
    ms: u16,
    mut read: impl FnMut() -> Option<Device>,
) -> Option<Device> {
    let mut result = read();
    let live = |d: &Device| d.connected && !d.asleep && d.percent >= 0;
    if !flow.wired
        && result.as_ref().is_some_and(|d| live(d) && d.percent == 100)
        && ONLINE.lock().ok()?.get(&path) != Some(&flow.key)
    {
        thread::sleep(Duration::from_millis(ms.into()));
        result = read();
    }
    let mut online = ONLINE.lock().ok()?;
    if !flow.wired && result.as_ref().is_some_and(live) {
        online.insert(path, flow.key.clone());
    } else if flow.wired {
        online.retain(|_, key| key != &flow.key);
    } else {
        online.remove(&path);
    }
    result
}
impl Flow {
    /// A dedicated input collection can identify a receiver, never a paired
    /// child that needs a model byte, name, slot or serial from a real frame.
    pub(super) fn receiver_layout(&self) -> bool {
        let [step] = self.steps.as_slice() else {
            return false;
        };
        self.listen
            && step.op == Op::Input
            && step.request.is_empty()
            && !self.wired
            && self.bluetooth != Some(true)
            && self.page.is_some_and(|page| page >= 0xff00)
            && !self.usages.is_empty()
            && !self.needs_product_identity()
            && !self.key.contains('*')
            && self.sizes.iter().any(|&[i, lo, hi]| {
                // A variable length alone is too weak. Require a dedicated
                // snapshot report with its own explicit link predicate.
                i == 0
                    && lo > 0
                    && (lo == hi
                        || (lo >= step.min
                            && hi <= 1024
                            && self.initial_input.is_some()
                            && !self.connected_if.is_empty()
                            && self.retain_level))
            })
    }

    pub(super) fn show_receiver(&self, cfg: &engine::Config) -> bool {
        // Preserve the opportunity to try another decoder on a miss. Never
        // materialize an alternate, a cable, or a generic system collection.
        self.wait_for_signal != Some(false)
            && cfg.flows.len() == 1
            && cfg.reports.is_empty()
            && cfg.wireless.is_none()
            && cfg.radio.is_none()
            && cfg.endpoints.is_empty()
            && cfg.notification.is_none()
            && !self.fallback
            && !self.path
            && !self.used_for_discovery()
            && self.serial.is_none()
            && self.cable_if.is_empty()
            && self
                .via
                .as_deref()
                .is_none_or(|v| v == super::super::WIRELESS)
            && self.receiver_layout()
    }

    pub(super) fn listen_wait_ms(&self, show_receiver: bool, async_delivery: bool) -> u64 {
        // One-shot scans have no event loop. A route that needs a separate
        // charging peer must also keep its first window: late frames on that
        // route would otherwise force a second full inventory at startup.
        if show_receiver && async_delivery && self.power_peer.is_none() {
            0
        } else {
            self.listen_ms.unwrap_or(self.steps[0].timeout).into()
        }
    }

    /// A matching receiver alone cannot confirm a radio link, sleep or a level.
    pub(super) fn silent_receiver(&self) -> Device {
        Device {
            key: self.key.clone(),
            name: self.name.clone(),
            kind: self.kind.clone(),
            via: self.via.as_deref().unwrap_or(super::super::WIRELESS).into(),
            connected: false,
            radio_silent: true,
            receiver_only: true,
            grace_sec: self.grace.unwrap_or_default(),
            ..Device::default()
        }
    }

    pub(super) fn listen_ttl(&self) -> u64 {
        // Automatic visibility must never extend an existing report's TTL.
        if self.initial_input.is_some()
            || (self.wait_for_signal == Some(true) && self.grace.is_some())
        {
            u64::from(self.grace.unwrap_or(3600))
        } else {
            u64::from(
                self.fields
                    .iter()
                    .filter_map(|v| v.confirm_for)
                    .max()
                    .unwrap_or(35),
            )
        }
    }
}
#[derive(Default)]
pub(super) struct Confirm {
    previous: Option<(Instant, Vec<u8>)>,
    candidate: Option<(Instant, usize, i32)>,
    confirmed: Option<(Instant, i32)>,
}
impl Confirm {
    pub(super) fn feed(&mut self, f: &Flow, r: &[u8]) -> Option<Device> {
        self.feed_at(f, r, Instant::now())
    }
    fn feed_at(&mut self, f: &Flow, r: &[u8], now: Instant) -> Option<Device> {
        let n = usize::from(f.steps[0].min);
        let raw = r.get(..n)?;
        if !f.steps[0].accepts(r) {
            return None;
        }
        let slots = [r.to_vec()];
        let index = f.fields.iter().position(|v| v.value(&slots).is_some())?;
        let field = &f.fields[index];
        let window =
            Duration::from_secs(field.confirm_for.map_or_else(|| f.listen_ttl(), u64::from));
        let agrees = self
            .previous
            .replace((now, raw.to_vec()))
            .is_some_and(|(at, b)| b == raw && now.saturating_duration_since(at) < window);
        if field.confirm_for.is_none() {
            self.candidate = None;
            self.confirmed = None;
        }
        if field.repeat && !agrees {
            return None;
        }
        let mut d = f.execute(|_, _, _, test| test(r).then(|| r.to_vec()))?;
        if field.confirm_for.is_some() {
            if self
                .candidate
                .replace((now, index, d.percent))
                .is_some_and(|(at, i, p)| {
                    i == index && p == d.percent && now.saturating_duration_since(at) < window
                })
            {
                self.confirmed = Some((now, d.percent))
            } else {
                // A single candidate cannot renew the last confirmed frame.
                d.replayed = true;
            }
            let (t, v) = self.confirmed?;
            if now.saturating_duration_since(t) >= window {
                return None;
            }
            d.percent = v
        }
        Some(d)
    }
}
pub(super) fn ranked(
    api: &HidApi,
    c: &DeviceInfo,
    f: &Flow,
    d: &HidDevice,
    size: u16,
    [page, usage, min, len, total]: [u16; 5],
) -> Option<Device> {
    let other = (c.usage_page() != page || c.usage() != usage)
        .then(|| super::super::special::sibling(api, c, page, Some(usage)))
        .flatten()
        .filter(|p| {
            p.interface_number() == c.interface_number()
                && lengths(p).is_some_and(|v| (min..=1024).contains(&v.0))
        })
        .and_then(|p| crate::hid::access::open(p, api).ok());
    let readers = [
        (min..=1024).contains(&lengths(c)?.0).then_some(d),
        other.as_ref(),
    ];
    f.execute(|s, q, _, test| {
        d.monitor_set(q).ok()?;
        let mut best = None;
        let until = Instant::now() + Duration::from_millis(s.timeout.into());
        let mut consider = |r: &[u8]| {
            if !test(r) {
                return false;
            }
            if r.get(..len as usize)
                .is_some_and(|v| u16::from(v.iter().copied().fold(0u8, u8::wrapping_add)) == total)
            {
                best = Some(r.to_vec());
                return true;
            }
            best.get_or_insert_with(|| r.to_vec());
            false
        };
        let mut buf = [0; 1024];
        if readers.iter().all(Option::is_none) {
            thread::sleep(Duration::from_millis(s.delay.into()))
        } else {
            'listen: loop {
                for rx in readers.iter().flatten() {
                    let Some(left) = until.checked_duration_since(Instant::now()) else {
                        break 'listen;
                    };
                    let Ok(n) = rx.read_timeout(&mut buf, left.as_millis().clamp(1, 40) as i32)
                    else {
                        break 'listen;
                    };
                    if consider(&buf[..n]) {
                        return Some(buf[..n].to_vec());
                    }
                }
            }
        }
        buf[0] = q[0];
        if let Ok(n) = d.monitor_get(buf.get_mut(..size as usize)?) {
            consider(&buf[..n]);
        }
        best
    })
}
pub(super) fn timed(d: &HidDevice, f: &Flow) -> Option<Device> {
    let start = Instant::now();
    f.budgets.iter().find_map(|ms| {
        let limit = start + Duration::from_millis((*ms).into());
        f.execute(|s, q, _, test| {
            let end = limit.min(Instant::now() + Duration::from_millis(s.timeout.into()));
            if Instant::now() >= end {
                return None;
            }
            d.monitor_set(q).ok()?;
            while Instant::now() < end {
                let mut event = [0; 1024];
                if d.read_timeout(&mut event, s.delay.into())
                    .is_ok_and(|n| event[..n].starts_with(&s.interrupt))
                {
                    return None;
                }
                let mut v = vec![0; usize::from(s.size)];
                v[0] = q[0];
                if let Ok(n) = d.monitor_get(&mut v)
                    && n >= s.min.into()
                    && v.starts_with(q)
                {
                    v.truncate(n);
                    return test(&v).then_some(v);
                }
            }
            None
        })
    })
}
pub(super) fn watch(d: &HidDevice, f: &Flow, [down, up]: &[Vec<Condition>; 2]) -> Option<Device> {
    let mut blocked = false;

    let close = f.steps.last()?;
    let result = f.execute(|s, q, _, test| {
        if std::ptr::eq(s, close) {
            return Some(vec![]);
        }
        d.monitor_write(q).ok()?;
        read_until(d, s.timeout.into(), |r| {
            let frame = [r.to_vec()];
            if matches(&frame, down) {
                blocked = true
            } else if matches(&frame, up) {
                blocked = false
            }
            test(r).then(|| r.to_vec())
        })
    });
    if d.monitor_write(&close.request).is_ok() {
        read_until(d, close.timeout.into(), |r| {
            if matches(&[r.to_vec()], down) {
                blocked = true
            } else if matches(&[r.to_vec()], up) {
                blocked = false
            }
            close.accepts(r).then_some(())
        });
    }
    if blocked {
        return None;
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unambiguous_listeners_can_surface_a_receiver_before_the_first_report() {
        let mut cfg = (*engine::BASE.configs.load("38A6:0021").unwrap()).clone();
        let f = cfg.flows[0].clone();
        assert_eq!(f.wait_for_signal, None);
        assert!(f.show_receiver(&cfg));
        let mut explicit = f.clone();
        explicit.wait_for_signal = Some(true);
        assert_eq!(explicit.listen_ttl(), f.listen_ttl());
        let mut alternate = f.clone();
        alternate.fallback = true;
        cfg.flows.push(alternate);
        assert!(!f.show_receiver(&cfg));
        cfg.flows.pop();
        cfg.reports.push("other".into());
        assert!(!f.show_receiver(&cfg));
        cfg.reports.clear();
        for change in [
            |x: &mut Flow| x.wait_for_signal = Some(false),
            |x: &mut Flow| x.wired = true,
            |x: &mut Flow| x.bluetooth = Some(true),
            |x: &mut Flow| x.listen = false,
            |x: &mut Flow| x.steps[0].op = Op::Feature,
            |x: &mut Flow| x.steps[0].request.push(1),
            |x: &mut Flow| x.serial = Some((0, 0, 1, "unit".into())),
            |x: &mut Flow| x.model_at = Some([0, 1]),
            |x: &mut Flow| x.page = Some(1),
            |x: &mut Flow| x.usages.clear(),
            |x: &mut Flow| x.sizes[0][2] += 1,
        ] {
            let mut other = f.clone();
            change(&mut other);
            assert!(!other.show_receiver(&cfg));
        }
    }

    #[test]
    fn catalog_receiver_silence_then_real_input_keeps_one_card_and_original_freshness() {
        #[derive(Deserialize)]
        struct Sample {
            ids: Vec<String>,
            prefix: Vec<u8>,
            ttl: u64,
        }
        // These are synthetic inputs, never sent to a device. New receiver
        // profiles get the silence checks even without a packet fixture.
        let cases: Vec<Sample> =
            serde_json::from_str(include_str!("../../tests/fixtures/passive-receivers.json"))
                .unwrap();
        let mut fixtures = BTreeMap::new();
        for sample in &cases {
            for id in &sample.ids {
                assert!(fixtures.insert(id, sample).is_none());
            }
        }
        for id in engine::BASE.configs.keys() {
            let cfg = engine::BASE.configs.load(id).unwrap();
            for f in &cfg.flows {
                if !f.show_receiver(&cfg) || engine::BASE.shared.contains_key(id) {
                    continue;
                }
                let pair = super::super::super::models::pair(id).unwrap();
                let size = f.sizes.iter().find(|s| s[0] == 0).unwrap()[1];
                if f.power_peer.is_some() {
                    assert_eq!(f.listen_wait_ms(true, true), f.listen_wait_ms(false, true));
                } else {
                    assert_eq!(f.listen_wait_ms(true, true), 0);
                }
                assert_eq!(
                    f.listen_wait_ms(true, false),
                    f.listen_ms.unwrap_or(f.steps[0].timeout) as u64
                );
                assert!(f.simulate(&[]).is_none());
                let mut m = crate::monitor::Monitor::default();
                let waiting = f.silent_receiver().with_product(pair);
                assert!(!waiting.live() && waiting.receiver_only && !waiting.connected);
                assert!(m.accept(vec![waiting.clone()], 1000).is_empty());
                let before = m.status();
                let row = &before["devices"][0];
                assert_eq!(row["readingState"], "unknown", "{id}");
                assert!(row["lastReadingAt"].is_null());
                assert_eq!(row["readingReason"], "radioSilent");
                let Some(sample) = fixtures.remove(id) else {
                    continue;
                };
                let ttl = sample.ttl;
                assert_eq!(f.listen_ttl(), ttl, "{id}");
                let mut frame = sample.prefix.clone();
                frame.resize(size.into(), 0);
                let (request, d) = f.simulate(&frame).unwrap_or_else(|| panic!("{id}"));
                assert!(request.is_empty() && d.live(), "{id}");
                assert_eq!(d.key, waiting.key);
                assert_eq!(d.percent, 65, "{id}");
                m.receive_power(vec![d.with_product(pair)], 1010);
                let live = m.status();
                assert_eq!(live["devices"].as_array().unwrap().len(), 1, "{id}");
                assert_eq!(live["devices"][0]["percent"], 65, "{id}");
                let expired = 1011 + ttl as i64;
                m.accept(vec![waiting], expired);
                let stale = m.status();
                assert_eq!(stale["devices"][0]["readingState"], "lastKnown", "{id}");
                assert_eq!(stale["devices"][0]["lastReadingAt"], 1010);
                m.accept(vec![], expired + 1);
                assert_ne!(
                    m.status()["devices"][0]["readingReason"],
                    "radioSilent",
                    "{id}"
                );
            }
        }
        assert!(
            fixtures.is_empty(),
            "Receiver did not surface: {:?}",
            fixtures.keys()
        );
    }
    #[test]
    fn old_candidates_and_other_layouts_cannot_confirm_a_new_sample() {
        let cfg = engine::config("1D57:FA60");
        let f = &cfg.flows[0];
        let mut s = Confirm::default();
        let mut t = Instant::now();
        let a = [3, 0, 64, 51, 7];
        let other = [3, 16, 64, 1, 9];
        assert!(s.feed_at(f, &a, t).is_none());
        t += Duration::from_secs(f.listen_ttl());
        assert!(s.feed_at(f, &a, t).is_none());
        assert_eq!(s.feed_at(f, &a, t).unwrap().percent, 50);
        assert!(s.feed_at(f, &other, t).is_none());
        t += Duration::from_secs(f.listen_ttl());
        assert!(s.feed_at(f, &other, t).is_none());
        assert_eq!(s.feed_at(f, &other, t).unwrap().percent, 90);
        assert!(s.feed_at(f, &a, t).is_none());
    }
    #[test]
    fn stable_repeat_and_scale() {
        let mut state = Confirm::default();
        let cfg = engine::config("1D57:FA60");
        let f = &cfg.flows[0];
        for (b, want) in [
            (51, None),
            (51, Some((50, false))),
            (115, Some((50, true))),
            (115, Some((75, false))),
        ] {
            assert_eq!(
                state
                    .feed(f, &[3, 0, 64, b, 7])
                    .map(|d| (d.percent, d.replayed)),
                want
            )
        }
        let mut pair = |b| {
            let r = [3, 16, 64, 1, b];
            state.feed(f, &r);
            state.feed(f, &r).map(|d| d.percent)
        };
        assert_eq!(pair(9), Some(90));
        assert_eq!(pair(12), None);
        for (id, pct) in [("1D57:FA65", 29), ("1D57:FA61", -1)] {
            let cfg = engine::config(id);
            let d = state.feed(&cfg.flows[0], &[3, 48, 65, 3, 29]).unwrap();
            assert_eq!((d.percent, d.charging), (pct, true))
        }
    }
    #[test]
    fn multi_layout_checks() {
        for (id, pct) in [("25A7:FA7B", 8), ("25A7:FA7C", 8), ("25A7:FA7E", 80)] {
            let cfg = engine::config(id);
            let f = &cfg.flows[0];
            for r in [
                &[4, 0, 0, 0, 0, 8, 1][..],
                &[4, 0, 0, 0, 8, 1, 8],
                &[8, 4, 0, 0, 0, 0, 8, 1],
            ] {
                let d = f.simulate(r).unwrap().1;
                assert_eq!((d.percent, d.charging), (pct, true))
            }
            assert!(f.simulate(&f.steps[0].request).is_none())
        }
    }
}
