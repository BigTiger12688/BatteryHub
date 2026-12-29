//! Keep negotiated transports and draining handles scoped to the physical collection.
use super::*;
use std::{collections::BTreeMap, sync::Mutex, time::Instant};
#[derive(Default)]
pub(super) struct Symbols {
    stage: u8,
    charge: bool,
    pct: u8,
    start: Option<Instant>,
}
impl Symbols {
    pub(super) fn consume(&mut self, format: [u16; 10], r: &[u8]) -> Option<[u8; 2]> {
        let [id, end, chg, sync, h, hmax, l, lmax, stop, period] = format;
        let [a, b, c] = r else { return None };
        if u16::from(*a) != id || u16::from(*c) != end {
            return None;
        }
        let symbol = u16::from(*b);
        if self
            .start
            .is_some_and(|t| t.elapsed() > Duration::from_millis(period.into()))
        {
            self.stage = 0
        }
        match self.stage {
            _ if symbol == chg => {
                self.stage = 1;
                self.start = Some(Instant::now())
            }
            _ if symbol == sync => {
                self.charge = self.stage == 1;
                self.stage = 2;
                self.start = Some(Instant::now())
            }
            2 if (h..=hmax).contains(&symbol) => {
                self.pct = ((symbol - h) as u8) << 4;
                self.stage = 3
            }
            3 if (l..=lmax).contains(&symbol) => {
                self.pct |= (symbol - l) as u8;
                self.stage = 4
            }
            4 if symbol == stop => {
                self.stage = 0;
                return Some([self.pct, self.charge.into()]);
            }
            _ => self.stage = 0,
        }
        None
    }
}
// A receiver that pushes status after setup needs one setup per physical
// connection, with increasingly sparse retries if no status ever arrives.
#[derive(Default)]
struct Startup {
    initialized: bool,
    misses: u32,
}
impl Startup {
    fn due(&mut self) -> bool {
        if self.initialized {
            return false;
        }
        let due = self.misses < 5 || self.misses.is_multiple_of(10);
        self.misses = self.misses.saturating_add(1);
        due
    }
}
static STARTUPS: Mutex<BTreeMap<String, Startup>> = Mutex::new(BTreeMap::new());

#[test]
fn nearlink_setup_stops_after_status_and_throttles_misses() {
    let mut state = Startup::default();
    let calls: Vec<_> = (0..=21).filter(|_| state.due()).collect();
    assert_eq!(calls, [0, 1, 2, 3, 4, 10, 20]);
    state.initialized = true;
    assert!((0..24).all(|_| !state.due()));
}

pub(super) fn pooled(
    api: &HidApi,
    c: &DeviceInfo,
    f: &Flow,
    [count, wait]: [u16; 2],
) -> Option<Device> {
    super::super::gaming::pooled(api, c, f.drain, |d, fresh| {
        if count == 0 {
            return f
                .execute(|s, q, a, accept| s.transfer(d, q, 0, a, accept))
                .map(Some);
        }
        let (s, setup) = f.steps.split_last()?;
        let path = super::super::identity::cache_key(c);
        let push = !setup.is_empty() && s.op == Op::Input;
        let mut asked = false;
        let mut value = None;
        let mut frame = [0; 1024];
        let decode = |r: &[u8]| {
            f.execute(|step, _, _, accept| {
                if std::ptr::eq(step, s) {
                    accept(r).then(|| r.to_vec())
                } else {
                    Some(Vec::new())
                }
            })
        };
        if push {
            let due = {
                let mut sessions = STARTUPS.lock().ok()?;
                let state = sessions.entry(path.clone()).or_default();
                if fresh {
                    *state = Startup::default();
                }
                state.due()
            };
            if due {
                crate::hid::meter::active();
                let control = super::super::sound_pad::Control::open(api, c)?;
                let size = usize::from(lengths(c)?.1);
                for command in setup {
                    if command.op != Op::SetOutput || command.request.len() != size {
                        return None;
                    }
                    control.output(&command.request)?;
                    let n = d.read_timeout(&mut frame, command.timeout.into()).ok()?;
                    if n > 0 {
                        value = decode(&frame[..n]).or(value);
                    }
                }
                asked = true;
            }
        }
        let query = || {
            crate::hid::meter::active();
            let mut q = s.request.clone();
            if s.pad_output {
                let size = usize::from(lengths(c)?.1);
                (q.len()..=1024).contains(&size).then_some(())?;
                q.resize(size, 0);
            }
            d.monitor_write(&q).ok()
        };
        if !push && fresh {
            query()?;
        } else if !asked {
            crate::hid::meter::listening();
        }
        for _ in 0..count {
            let n = d.read_timeout(&mut frame, wait.into()).ok()?;
            if n == 0 {
                break;
            }
            value = decode(&frame[..n]).or(value)
        }
        if value.is_none() && (asked || !push) {
            // A queued push takes priority. A second attempt on a reused
            // handle is an explicit refresh for query-capable receivers.
            if !push && !fresh && s.attempts > 1 {
                query()?;
            }
            let timeout = if fresh {
                f.listen_ms.unwrap_or(s.timeout).min(5000)
            } else {
                s.timeout
            };
            value = read_until(d, timeout.into(), decode);
        }
        if push && value.is_some() {
            STARTUPS.lock().ok()?.entry(path).or_default().initialized = true;
        }
        Some(value)
    })?
}
#[derive(Default)]
struct Route {
    selected: Option<usize>,
    misses: u8,
    next: Option<Instant>,
    paired: Option<u16>,
}
impl Route {
    fn product(&mut self, receiver: u16, reported: Option<u16>) -> u16 {
        // An omitted identity may reuse the previous handshake. A new,
        // unlisted child still supersedes the previous one. Lookup of its
        // display name must not decide which device owns the reading.
        if let Some(id) = reported {
            self.paired = (!matches!(id, 0 | 0xffff)).then_some(id);
        }
        self.paired.unwrap_or(receiver)
    }

    fn miss(&mut self) {
        self.misses = self.misses.saturating_add(1);
        if self.misses >= 6 {
            self.selected = None;
            self.paired = None;
        }
        let secs = if self.selected.is_some() {
            20
        } else {
            (30u64 << (self.misses - 1).min(4)).min(300)
        };
        self.next = Some(Instant::now() + Duration::from_secs(secs))
    }
}
static ROUTES: Mutex<BTreeMap<String, Route>> = Mutex::new(BTreeMap::new());
pub(in crate::hid) fn sync(present: impl Fn(&String) -> bool) {
    if let Ok(mut map) = STARTUPS.lock() {
        map.retain(|k, _| present(k))
    }
    if let Ok(mut map) = ROUTES.lock() {
        map.retain(|k, _| present(k))
    }
}
fn session(
    f: &Flow,
    size: u16,
    mut send: impl FnMut(&Step, &[u8], &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>>,
) -> Option<(Device, Option<u16>)> {
    let mut id = None;
    let transfer = |s: &Step, q: &[u8]| {
        let mut bytes = q.to_vec();
        if let Some([pos, sub]) = s.size_byte {
            *bytes.get_mut(pos as usize)? = u8::try_from(size.checked_sub(sub.into())?).ok()?
        }
        Some(bytes)
    };
    let last = f.steps.last()?;
    let value = f.execute(|s, q, _, accept| {
        if f.cleanup && std::ptr::eq(s, last) {
            return Some(Vec::new());
        }
        let v = send(s, &transfer(s, q)?, accept)?;
        if let Some([idx, start, marker, offset]) = f.identify
            && std::ptr::eq(s, f.steps.get(idx as usize)?)
        {
            let word = |i: u16| {
                Some(u16::from_le_bytes(
                    v.get(i as usize..i as usize + 2)?.try_into().ok()?,
                ))
            };
            if word(start) == Some(marker) {
                id = word(offset)
            }
        }
        Some(v)
    });
    // Close even if the device failed to acknowledge opening the session.
    if f.cleanup {
        send(last, &transfer(last, &last.request)?, &|r| last.accepts(r));
    }
    Some((value?, id))
}
pub(super) fn select(
    api: &HidApi,
    c: &DeviceInfo,
    flows: &[Flow],
    sizes: [u16; 3],
) -> Option<Device> {
    let path = super::super::identity::cache_key(c);
    let mut routes = ROUTES.lock().ok()?;
    let state = routes.entry(path).or_default();
    if state.next.is_some_and(|at| at > Instant::now()) {
        return None;
    }
    let d = crate::hid::access::open(c, api).ok()?;
    let product = super::super::product(c, "Wireless keyboard");
    let mut options: Vec<_> = flows
        .iter()
        .enumerate()
        .filter(|(i, f)| {
            f.adaptive && f.accepts(api, c, sizes) && state.selected.is_none_or(|ix| ix == *i)
        })
        .collect();
    options.sort_by_key(|(_, f)| {
        !f.prefer
            .as_ref()
            .is_some_and(|s| product.to_ascii_uppercase().contains(s))
    });
    for (i, f) in options {
        let Some((mut dev, id)) = session(f, sizes[0], |s, q, accept| {
            super::super::query(&d, q, s.timeout.into(), |r| accept(r).then(|| r.to_vec()))
        }) else {
            continue;
        };
        state.selected = Some(i);
        state.misses = 0;
        state.next = None;
        let model = state.product(c.product_id(), id);
        if let Some((_, name)) = f.models16.iter().find(|m| m.0 == model) {
            dev.name.clone_from(name)
        } else if f.product_name {
            dev.name = product
        }
        if let Some((prefix, _)) = dev.key.rsplit_once(':') {
            dev.key = format!("{prefix}:{model:04X}")
        }
        return Some(dev);
    }
    if !crate::hid::traffic::denied() {
        state.miss();
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn child_replacement_supersedes_a_cached_name_even_for_an_unlisted_model() {
        let mut route = Route::default();
        let receiver = 0x2000;
        assert_eq!(route.product(receiver, None), receiver);
        for model in [0x2001, 0xabcd, 0x2002] {
            assert_eq!(route.product(receiver, Some(model)), model);
            assert_eq!(route.product(receiver, None), model);
        }
        for empty in [0, 0xffff] {
            route.product(receiver, Some(0x2001));
            assert_eq!(route.product(receiver, Some(empty)), receiver);
            assert_eq!(route.product(receiver, None), receiver);
        }
    }

    #[test]
    fn exhausted_route_selection_releases_the_previous_child_identity() {
        let mut route = Route {
            selected: Some(2),
            paired: Some(17),
            ..Default::default()
        };
        for _ in 0..5 {
            route.miss();
            assert_eq!((route.selected, route.paired), (Some(2), Some(17)));
        }
        route.miss();
        assert_eq!((route.selected, route.paired), (None, None));
        assert!(route.next.is_some());
    }
    #[test]
    fn keyboard_status_session_ends_on_timeout_and_success() {
        for id in ["388D:0024", "388D:0029"] {
            for f in &engine::config(id).flows {
                for reading in [None, Some(73)] {
                    let mut seen = Vec::new();
                    let size = f.sizes[0][1];
                    let result = session(f, size, |_, q, accept| {
                        assert_eq!(q.len(), usize::from(size));
                        seen.push(q[3]);
                        if q[3] != 26 {
                            return None;
                        }
                        let r = vec![4, 0, 0, 26, 0, 0, 0, 0, reading?, 1];
                        accept(&r).then_some(r)
                    });
                    assert_eq!(seen, [1, 26, 2]);
                    assert_eq!(result.map(|(d, _)| d.percent), reading.map(i32::from));
                }
            }
        }
    }
    #[test]
    fn cleanup_after_timeout_and_dynamic_length() {
        let cfg = engine::config("36B0:3002");
        let f = &cfg.flows[0];
        let mut seen = Vec::new();
        assert!(
            session(f, 33, |_, q, _| {
                seen.push((q[2], q[5]));
                None
            })
            .is_none()
        );
        assert_eq!(seen, [(16, 24), (16, 24), (17, 24)]);
        let (d, id) = session(f, 65, |_, q, accept| {
            if q[2] != 48 {
                assert_eq!(q[5], 56)
            }
            let r = vec![170, q[2], 0, 0, 0, 0, 0, 85, 79, 176, 54, 9, 48];
            accept(&r).then_some(r)
        })
        .unwrap();
        assert_eq!((d.percent, id), (79, Some(0x3009)));
        let mut b = Route {
            selected: Some(1),
            ..Route::default()
        };
        for _ in 0..5 {
            b.miss()
        }
        assert!(b.selected.is_some());
        b.miss();
        assert!(b.selected.is_none() && b.next.unwrap() > Instant::now() + Duration::from_secs(290))
    }
    #[test]
    fn symbols_and_queued_reports() {
        let mut h = Symbols::default();
        let fmt = engine::config("19F5:3247").flows[0].symbols.unwrap();
        for x in [15, 7, 13, 18] {
            assert!(h.consume(fmt, &[3, x, 0]).is_none())
        }
        assert_eq!(h.consume(fmt, &[3, 0, 0]), Some([82, 1]));
        assert!(h.consume(fmt, &[3, 0, 0]).is_none());
        let f = &engine::config("36B0:3071").flows[0];
        assert!(f.simulate(&[190, 187, 6, 45, 1, 0]).unwrap().1.charging);
        assert!(f.simulate(&[190, 187, 6, 101, 1, 0]).is_none())
    }
}
