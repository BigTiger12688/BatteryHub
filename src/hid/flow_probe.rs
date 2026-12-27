//! Descriptor probes, passive layout selection and single-flight feature requests.
use super::*;
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Probe {
    page: u16,
    min_input: u16,
    slow: Vec<Condition>,
    wait: [u16; 2],
    poll: Vec<Condition>,
    stale: Vec<Condition>,
}
impl Probe {
    pub(super) fn run(
        &self,
        api: &HidApi,
        c: &DeviceInfo,
        flows: &[Flow],
        f: u16,
    ) -> Option<Device> {
        let d = crate::hid::access::open(c, api).ok()?;
        let first = &flows[0];
        let read = |s: &Step| {
            crate::hid::meter::active();
            d.monitor_set(&s.request).ok()?;
            for _ in 0..s.reads? {
                crate::hid::traffic::wait_for_retry(s.delay.into())?;
                let mut r = vec![0; f.into()];
                r[0] = s.request[0];
                let n = d.monitor_get(&mut r).ok()?;
                r.truncate(n);
                if s.accepts(&r) {
                    return Some(r);
                }
            }
            None
        };
        let info = [read(&first.steps[0])?];
        let route = flows.iter().skip(1).find(|v| matches(&info, &v.branch))?;
        let trigger = route.steps[0].op == Op::Feature;
        let receiver = crate::hid::discovery::Receiver::new(api, c);
        let inputs = api.device_list().filter(|i| {
            i.usage_page() == self.page
                && receiver.contains(i)
                && !super::super::blocked(i)
                && lengths(i).is_some_and(|v| v.0 >= self.min_input)
        });
        let mut readers = vec![];
        for input in inputs {
            crate::hid::traffic::check_deadline()?;
            if trigger {
                if let Ok(reader) = crate::hid::access::open(input, api) {
                    readers.push(reader)
                }
            } else {
                let mut selected = 0;
                let key = engine::key((c.vendor_id(), c.product_id()));
                let ms = self.wait[usize::from(matches(&info, &self.slow))];
                if let Some(live) = super::super::events::sample(api, input, ms.into(), move |r| {
                    let cfg = engine::config(&key);
                    let route = cfg.flows.last()?;
                    route.layout(&mut selected, r)
                }) {
                    return Some(live);
                }
            }
        }
        if trigger && !readers.is_empty() {
            let (tail, commands) = route.steps.split_last()?;
            crate::hid::traffic::wait_for_retry(tail.delay.into())?;
            for a in 0..tail.attempts {
                crate::hid::traffic::check_deadline()?;
                for s in commands
                    .iter()
                    .take(if a == 0 { commands.len() } else { 1 })
                {
                    super::super::special::feature(&d, f.into(), &s.request, s.delay.into());
                }
                let until = Instant::now()
                    + Duration::from_millis(
                        if a == 0 {
                            tail.timeout
                        } else {
                            tail.retry_delay
                        }
                        .into(),
                    );
                while Instant::now() < until {
                    for reader in &readers {
                        crate::hid::traffic::check_deadline()?;
                        if let Some(dev) = read_until(reader, 50, |r| {
                            route.execute(|s, _, _, test| {
                                if s.op == Op::Feature {
                                    Some(vec![])
                                } else {
                                    test(r).then(|| r.to_vec())
                                }
                            })
                        }) {
                            return Some(dev);
                        }
                    }
                }
            }
        }
        if trigger || (!self.stale.is_empty() && matches(&info, &self.stale)) {
            return Some(Device {
                key: route.key.clone(),
                kind: route.kind.clone(),
                name: route.name.clone(),
                via: if route.wired {
                    super::super::CABLE
                } else {
                    super::super::WIRELESS
                }
                .into(),
                asleep: true,
                grace_sec: route.grace.unwrap_or(1800),
                ..Device::default()
            });
        }
        if !matches(&info, &self.poll) {
            return None;
        }
        let mut i = 0;
        first.execute(|s, _, _, test| {
            i += 1;
            let r = if i == 1 { info[0].clone() } else { read(s)? };
            test(&r).then_some(r)
        })
    }
}
impl Flow {
    fn layout(&self, selected: &mut usize, r: &[u8]) -> Option<Device> {
        let mut chosen = self.clone();
        if !self.layouts.is_empty() {
            let mut valid = self
                .layouts
                .iter()
                .enumerate()
                .filter(|(_, test)| matches(&[r.to_vec()], test))
                .map(|(i, _)| i);
            let first = valid.next()?;
            if valid.next().is_none() {
                *selected = first
            }
            let test = self.layouts.get(*selected)?;
            if !matches(&[r.to_vec()], test) {
                *selected = first
            }
            chosen
                .fields
                .retain(|v| v.layout.is_none_or(|v| usize::from(v) == *selected))
        }
        chosen.execute(|_, _, _, test| test(r).then(|| r.to_vec()))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Queue {
    status: usize,
    busy: u8,
    success: u8,
    done: Vec<u8>,
    echo: [usize; 2],
    stale: u8,
    margin: u16,
}
impl Queue {
    pub(super) fn run(&self, f: &Flow, d: &HidDevice) -> Option<Device> {
        let end = Instant::now() + Duration::from_millis(f.deadline_ms?.into());
        let mut previous = None;
        f.execute(|s, q, a, accept| {
            if a != 0 {
                return None;
            }
            let receive = || {
                crate::hid::traffic::check_deadline()?;
                let mut r = vec![0; s.size.into()];
                *r.first_mut()? = q[0];
                (d.monitor_get(&mut r).ok()? == r.len()).then_some(r)
            };
            let [start, stop] = self.echo;
            let signature = q.get(start..stop)?;
            let prev = previous.replace(signature.to_vec());
            let delay = Duration::from_millis(s.delay.into());
            if prev.is_none() {
                while receive()?.get(self.status) == Some(&self.busy) {
                    if Instant::now() >= end {
                        return None;
                    }
                    thread::sleep(delay)
                }
            }
            if Instant::now() >= end || !crate::hid::traffic::inventory_live() {
                return None;
            }
            d.monitor_set(q).ok()?;
            let (mut stale, mut sent, mut seen) = (0u16, 1, false);
            while Instant::now() < end {
                let r = receive()?;
                let op = r.get(start..stop)?;
                let status = *r.get(self.status)?;
                if op == signature {
                    if self.done.contains(&status) && accept(&r) {
                        return Some(r);
                    }
                    seen = true;
                    stale = 0
                } else if status == self.success && (seen || prev.as_deref() == Some(op)) {
                    stale = stale.saturating_add(1);
                    if stale >= u16::from(self.stale)
                        && sent < s.attempts
                        && crate::hid::traffic::inventory_live()
                        && Instant::now() + Duration::from_millis(self.margin.into()) < end
                    {
                        d.monitor_set(q).ok()?;
                        stale = 0;
                        sent += 1
                    }
                } else {
                    stale = 0
                }
                thread::sleep(delay)
            }
            None
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_and_split_events_remember_unambiguous_samples() {
        let cfg = engine::config("093A:522C");
        let f = cfg.flows.last().unwrap();
        let mut layout = 0;
        let a = f.layout(&mut layout, &[9, 168, 3, 1, 0, 0, 0, 0]).unwrap();
        assert_eq!((a.percent, a.charging), (40, true));
        assert_eq!(
            f.layout(&mut layout, &[9, 1, 3, 1, 0, 0, 0, 0])
                .unwrap()
                .percent,
            1
        );
        assert_eq!(
            f.layout(&mut layout, &[9, 1, 62, 3, 5, 0, 0, 0])
                .unwrap()
                .percent,
            62
        );
        assert!(f.layout(&mut layout, &[9, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }
    #[test]
    fn status_and_forwarded_model() {
        let cfg = engine::config("3710:5402");
        let f = &cfg.flows[0];
        let mut frames = vec![];
        for s in &f.steps {
            let mut q = s.request.clone();
            q[1] = 1;
            frames.push(q)
        }
        assert_eq!(&frames[0][63..], &[138, 0]);
        frames[0][7] = 84;
        frames[1][7] = 1;
        frames[2][7..11].copy_from_slice(&[16, 55, 9, 52]);
        let d = f.decode_samples(&frames).unwrap();
        assert_eq!(
            (d.name.as_str(), d.percent, d.charging),
            ("Pulsar X3", 84, true)
        )
    }
}
