//! Optional multi-interface collection and out-of-order event assembly.
use super::*;

// Reserve an empty buffer for "no fragment". Initializing it from configuration
// before a report arrives would make a timeout look like a real sample.
pub(super) fn apply(buf: &mut Vec<u8>, seed: &[u8], fields: &[[u16; 2]], r: &[u8]) -> bool {
    if fields.is_empty()
        || fields
            .iter()
            .any(|&[src, dst]| usize::from(src) >= r.len() || usize::from(dst) >= seed.len())
    {
        return false;
    }
    if buf.is_empty() {
        buf.extend_from_slice(seed);
    } else if buf.len() != seed.len() {
        return false;
    }
    for &[src, dst] in fields {
        buf[usize::from(dst)] = r[usize::from(src)];
    }
    true
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Merge {
    pub(super) channels: Option<[u16; 3]>,
    seed: Vec<u8>,
    events: Vec<(Vec<Condition>, Vec<[u16; 2]>)>,
    ready: Vec<Vec<Condition>>,
    #[serde(default)]
    direct: Vec<Condition>,
}
impl Merge {
    pub(super) fn valid(&self) -> bool {
        !self.seed.is_empty()
            && self.seed.len() <= 1024
            && valid(&self.direct, 1)
            && self.events.iter().all(|(tests, fields)| {
                valid(tests, 1)
                    && fields
                        .iter()
                        .all(|&[i, o]| i < 1024 && (o as usize) < self.seed.len())
            })
            && self.ready.iter().all(|v| valid(v, 1))
    }
    fn feed(&self, buf: &mut Vec<u8>, r: &[u8], accept: &dyn Fn(&[u8]) -> bool) -> Option<()> {
        let packet = [r.to_vec()];
        if !self.direct.is_empty() && matches(&packet, &self.direct) {
            // An unrelated or invalid direct report cannot replace fragments
            // which belong to a response still being assembled.
            if !accept(r) {
                return None;
            }
            *buf = packet.into_iter().next()?;
            return Some(());
        }
        let mut changed = false;
        for (tests, fields) in &self.events {
            if matches(&packet, tests) {
                changed |= apply(buf, &self.seed, fields, r);
            }
        }
        (changed
            && self
                .ready
                .iter()
                .any(|t| matches(std::slice::from_ref(buf), t))
            && accept(buf))
        .then_some(())
    }
    pub(super) fn receive(
        &self,
        readers: &mut Vec<&HidDevice>,
        ms: u16,
        accept: &dyn Fn(&[u8]) -> bool,
    ) -> Option<Vec<u8>> {
        let mut buf = Vec::new();
        let outcome = inputs::receive(readers, ms, 30, |r| self.feed(&mut buf, r, accept));
        // An optional fragment may be missing even when a valid gauge or
        // a definitive status arrived. Do not count those as timeouts.
        if !buf.is_empty() && accept(&buf) {
            return Some(buf);
        }
        if outcome == inputs::Outcome::Elapsed {
            crate::hid::traffic::timeout();
        }
        None
    }
    pub(super) fn multi(&self, api: &HidApi, c: &DeviceInfo, f: &Flow) -> Option<Device> {
        let [preferred, min_page, min_read] = self.channels?;
        let receiver = crate::hid::discovery::Receiver::new(api, c);
        let mut siblings = api
            .device_list()
            .filter(|i| {
                i.interface_number() == c.interface_number()
                    && receiver.contains(i)
                    && !super::super::blocked(i)
            })
            .peekable();
        if siblings.peek()?.path() != c.path() {
            return None;
        }
        let mut channels: Vec<_> = siblings
            .filter_map(|i| {
                let (input, output, _) = lengths(i)?;
                if input == 0 && output == 0 {
                    return None;
                }
                Some((
                    i.usage_page(),
                    input,
                    output,
                    crate::hid::access::open(i, api).ok()?,
                ))
            })
            .collect();
        channels.sort_by_key(|v| v.0 != preferred);
        let mut readers: Vec<_> = channels
            .iter()
            .filter(|v| v.1 >= min_read.max(1))
            .map(|v| &v.3)
            .collect();
        if readers.is_empty() {
            return None;
        }
        f.execute(|s, q, _, accept| {
            if readers.is_empty() {
                return None;
            }
            channels.iter().find(|(page, _, out, d)| {
                *page >= min_page && usize::from(*out) >= q.len() && {
                    crate::hid::meter::active();
                    d.monitor_write(q).is_ok()
                }
            })?;
            self.receive(&mut readers, s.timeout, accept)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn asynchronous_events_in_both_orders() {
        let cfg = engine::config("1038:2244");
        let f = &cfg.flows[0];
        let m = f.steps[0].merge.as_ref().unwrap();
        let a = [7, 183, 39, 0, 2];
        let b = [7, 181, 0, 0, 0];
        for (first, last) in [(a, b), (b, a)] {
            let mut buf = Vec::new();
            assert!(m.feed(&mut buf, &first, &|_| true).is_none());
            m.feed(&mut buf, &last, &|_| true).unwrap();
            let (_, dev) = f.simulate(&buf).unwrap();
            assert_eq!((dev.percent, dev.charging), (39, true))
        }
        let mut buf = Vec::new();
        m.feed(&mut buf, &[7, 181, 0, 0, 1], &|_| true).unwrap();
        assert!(!f.simulate(&buf).unwrap().1.connected);
    }
    #[test]
    fn a_rejected_direct_reply_does_not_discard_a_pending_event() {
        let cfg = engine::config("1038:2244");
        let f = &cfg.flows[0];
        let m = f.steps[0].merge.as_ref().unwrap();
        let mut buf = vec![];
        let accept = |r: &[u8]| f.simulate(r).is_some();
        let level = [7, 183, 39, 0, 2];
        let state = [7, 181, 0, 0, 0];
        m.feed(&mut buf, &level, &accept);
        let before = buf.clone();
        let invalid = [1, 176, 0, 0, 0, 0, 252, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert!(!accept(&invalid));
        assert!(m.feed(&mut buf, &invalid, &accept).is_none());
        assert_eq!(buf, before);
        m.feed(&mut buf, &state, &accept).unwrap();
        let d = f.simulate(&buf).unwrap().1;
        assert_eq!((d.percent, d.charging), (39, true));
    }

    #[test]
    fn delayed_status_preserves_measured_levels_in_either_order() {
        for (id, report) in [("361D:0100", 5), ("361D:0300", 2), ("361D:0301", 2)] {
            let cfg = engine::config(id);
            let f = &cfg.flows[0];
            let m = f.steps[1].merge.as_ref().unwrap();
            for level in [0, 52, 100] {
                for flag in [0, 1] {
                    let battery = [report, 5, 38, 3, level];
                    let power = [report, 3, 37, 1, flag];
                    for (first, last) in [(battery, power), (power, battery)] {
                        let mut buf = Vec::new();
                        assert!(m.feed(&mut buf, &[report, 5, 38, 3], &|_| true).is_none());
                        assert!(
                            m.feed(&mut buf, &[report ^ 7, 5, 38, 3, level], &|_| true)
                                .is_none()
                        );
                        assert!(buf.is_empty());
                        assert!(m.feed(&mut buf, &first, &|_| true).is_none());
                        m.feed(&mut buf, &last, &|_| true).unwrap();
                        let d = f.decode_samples(&[Vec::new(), buf]).unwrap();
                        assert_eq!((d.percent, d.charging), (i32::from(level), flag == 1));
                    }
                }
            }
        }
    }
    #[test]
    fn seed_is_not_a_reading_and_truncated_events_do_not_modify_prior_fields() {
        let mut buf = Vec::new();
        let seed = [0, 0];
        assert!(!apply(&mut buf, &seed, &[], &[10]));
        assert!(!apply(&mut buf, &seed, &[[0, 0], [1, 1]], &[10]));
        assert!(buf.is_empty());
        assert!(apply(&mut buf, &seed, &[[0, 0]], &[0]));
        assert_eq!(buf, seed);
        assert!(!apply(&mut buf, &seed, &[[0, 0], [1, 1]], &[10]));
        assert_eq!(buf, seed);
    }
}
