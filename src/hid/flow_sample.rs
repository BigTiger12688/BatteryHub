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
    pub(super) fn listen_wait_ms(&self, async_delivery: bool) -> u64 {
        // One-shot scans have no event loop to deliver a later notification.
        if self.wait_for_signal && async_delivery {
            0
        } else {
            self.listen_ms.unwrap_or(self.steps[0].timeout).into()
        }
    }

    /// A matching receiver alone cannot confirm a radio link, sleep or a level.
    pub(super) fn silent_receiver(&self) -> Option<Device> {
        self.wait_for_signal.then(|| Device {
            key: self.key.clone(),
            name: self.name.clone(),
            kind: self.kind.clone(),
            via: self.via.as_deref().unwrap_or(super::super::WIRELESS).into(),
            connected: false,
            radio_silent: true,
            grace_sec: self.grace.unwrap_or_default(),
            ..Device::default()
        })
    }

    pub(super) fn listen_ttl(&self) -> u64 {
        if self.initial_input.is_some() || self.wait_for_signal {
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
