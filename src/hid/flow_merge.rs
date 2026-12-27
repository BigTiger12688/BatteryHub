//! Optional multi-interface collection and out-of-order event assembly.
use super::*;
use std::time::Instant;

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
    fn feed(&self, buf: &mut Vec<u8>, r: &[u8]) -> Option<()> {
        let packet = [r.to_vec()];
        if !self.direct.is_empty() && matches(&packet, &self.direct) {
            *buf = packet.into_iter().next()?;
            return Some(());
        }
        let mut changed = false;
        for (tests, fields) in &self.events {
            if matches(&packet, tests) && fields.iter().all(|&[i, _]| (i as usize) < r.len()) {
                for &[i, o] in fields {
                    buf[o as usize] = r[i as usize]
                }
                changed = true;
            }
        }
        (changed
            && self
                .ready
                .iter()
                .any(|t| matches(std::slice::from_ref(buf), t)))
        .then_some(())
    }
    pub(super) fn single(&self, d: &HidDevice, ms: u16) -> Vec<u8> {
        let mut buf = self.seed.clone();
        read_until(d, ms.into(), |r| self.feed(&mut buf, r));
        buf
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
        f.execute(|s, q, _, accept| {
            channels.iter().find(|(page, _, out, d)| {
                *page >= min_page && usize::from(*out) >= q.len() && {
                    crate::hid::meter::active();
                    d.monitor_write(q).is_ok()
                }
            })?;
            let mut buf = self.seed.clone();
            let mut r = [0u8; 1024];
            let end = Instant::now() + Duration::from_millis(s.timeout.into());
            let inputs: Vec<_> = channels.iter().filter(|v| v.1 >= min_read).collect();
            if inputs.is_empty() {
                return None;
            }
            'read: while Instant::now() < end {
                for (_, _, _, d) in &inputs {
                    if let Ok(n) = d.read_timeout(&mut r, 30)
                        && self.feed(&mut buf, &r[..n]).is_some()
                    {
                        break 'read;
                    }
                }
            }
            accept(&buf).then_some(buf)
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
            let mut buf = m.seed.clone();
            assert!(m.feed(&mut buf, &first).is_none());
            m.feed(&mut buf, &last).unwrap();
            let (_, dev) = f.simulate(&buf).unwrap();
            assert_eq!((dev.percent, dev.charging), (39, true))
        }
        let mut buf = m.seed.clone();
        m.feed(&mut buf, &[7, 181, 0, 0, 1]).unwrap();
        assert!(!f.simulate(&buf).unwrap().1.connected);
    }
}
