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
        let first = flows.first()?;
        let first_step = first.steps.first()?;
        if f == 0 || f > 1024 {
            return None;
        }
        let d = crate::hid::access::open(c, api).ok()?;
        let read = |s: &Step| {
            let reads = s.reads?;
            if reads == 0 || s.op != Op::Feature || s.request.len() > usize::from(f) {
                return None;
            }
            let report_id = *s.request.first()?;
            crate::hid::traffic::check_deadline()?;
            crate::hid::meter::active();
            d.monitor_set(&s.request).ok()?;
            for _ in 0..reads {
                crate::hid::traffic::wait_for_retry(s.delay.into())?;
                let mut r = vec![0; f.into()];
                r[0] = report_id;
                let n = d.monitor_get(&mut r).ok()?;
                r.truncate(n);
                if s.accepts(&r) {
                    return Some(r);
                }
            }
            None
        };
        let info = [read(first_step)?];
        let route = flows.iter().skip(1).find(|v| matches(&info, &v.branch))?;
        let trigger = route.steps.first()?.op == Op::Feature;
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
                let selected_route = route.clone();
                let ms = self.wait[usize::from(matches(&info, &self.slow))];
                if let Some(live) = super::super::events::sample(api, input, ms.into(), move |r| {
                    selected_route.layout(&mut selected, r)
                }) {
                    return Some(live);
                }
            }
        }
        if trigger {
            if readers.is_empty() {
                return None;
            }
            let mut inputs: Vec<_> = readers.iter().collect();
            return route.solicit(
                |s| {
                    super::super::special::feature_exchange(
                        &d,
                        f.into(),
                        &s.request,
                        s.delay.into(),
                    )
                    .is_ok()
                },
                |wait, decoder| {
                    inputs::receive(&mut inputs, wait, 50, |r| decoder.pushed_report(r))
                },
            );
        }
        if !self.stale.is_empty() && matches(&info, &self.stale) {
            return Some(route.probe_state(false));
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
    fn probe_state(&self, no_response: bool) -> Device {
        Device {
            key: self.key.clone(),
            kind: self.kind.clone(),
            name: self.name.clone(),
            via: if self.wired {
                super::super::CABLE
            } else {
                super::super::WIRELESS
            }
            .into(),
            asleep: true,
            no_response,
            grace_sec: self.grace.unwrap_or(1800),
            ..Device::default()
        }
    }

    fn solicit(
        &self,
        mut send: impl FnMut(&Step) -> bool,
        mut listen: impl FnMut(u16, &Flow) -> inputs::Outcome<Device>,
    ) -> Option<Device> {
        let (tail, commands) = self.steps.split_last()?;
        if tail.op != Op::Input
            || commands.is_empty()
            || commands.iter().any(|s| s.op != Op::Feature)
        {
            return None;
        }
        // Retries here refer to real requests. The decoder must not run
        // the retry loop again for every unrelated input on each channel.
        let mut decoder = self.clone();
        decoder.steps.last_mut()?.attempts = 1;
        crate::hid::traffic::wait_for_retry(tail.delay.into())?;
        for attempt in 0..tail.attempts {
            let mut sent = false;
            let count = if attempt == 0 { commands.len() } else { 1 };
            for command in &commands[..count] {
                crate::hid::traffic::check_deadline()?;
                if crate::hid::traffic::denied() {
                    return None;
                }
                sent |= send(command);
            }
            if !sent {
                return None;
            }
            let wait = if attempt == 0 {
                tail.timeout
            } else {
                crate::hid::traffic::retry();
                tail.retry_delay
            };
            match listen(wait, &decoder) {
                inputs::Outcome::Reply(dev) => return Some(dev),
                inputs::Outcome::Elapsed => crate::hid::traffic::timeout(),
                inputs::Outcome::Cancelled | inputs::Outcome::Unavailable => return None,
            }
        }
        // No status push is different from an explicit sleeping bit.
        Some(self.probe_state(true))
    }

    fn pushed_report(&self, frame: &[u8]) -> Option<Device> {
        self.execute(|s, _, _, test| {
            if s.op == Op::Feature {
                Some(vec![])
            } else {
                test(frame).then(|| frame.to_vec())
            }
        })
    }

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
    fn triggered_reports_account_for_real_commands_not_unrelated_events() {
        use crate::hid::traffic;
        let cfg = engine::config("093A:522C");
        let mut f = cfg.flows[1].clone();
        f.steps.last_mut().unwrap().delay = 0;
        let name = "test:probe:account";
        let _batch = traffic::known((0x10, 0x752), name, Default::default());
        let mut waits = vec![];
        let mut sent = vec![];
        let d = f
            .solicit(
                |s| {
                    sent.push(s.request.clone());
                    traffic::io(true)
                },
                |wait, decoder| {
                    waits.push(wait);
                    for frame in [&[][..], &[9], &[7, 70], &[8, 91]] {
                        assert!(decoder.pushed_report(frame).is_none());
                    }
                    if waits.len() == 1 {
                        inputs::Outcome::Elapsed
                    } else {
                        inputs::Outcome::Reply(decoder.pushed_report(&[9, 173]).unwrap())
                    }
                },
            )
            .unwrap();
        assert_eq!((d.percent, d.charging), (45, true));
        assert_eq!(waits, [400, 550]);
        assert_eq!(sent.len(), 6);
        assert_eq!(sent[0], sent[5]);
        traffic::finish_device(Some(name), Some(&d));
        let diag = serde_json::to_value(traffic::snapshot(name).unwrap()).unwrap();
        traffic::forget(Some(name));
        assert_eq!(diag["timeouts"], 1);
        assert_eq!(diag["retries"], 1);
        assert_eq!(diag["sends"], 6);
    }

    #[test]
    fn unavailable_inputs_and_rejected_sends_never_report_sleep() {
        let cfg = engine::config("093A:622C");
        let mut f = cfg.flows[2].clone();
        f.steps.last_mut().unwrap().delay = 0;
        assert!(
            f.solicit(|_| false, |_, _| panic!("no submission"))
                .is_none()
        );
        for cancelled in [false, true] {
            let mut attempts = 0;
            let d = f.solicit(
                |_| true,
                |_, _| {
                    attempts += 1;
                    if cancelled {
                        inputs::Outcome::Cancelled
                    } else {
                        inputs::Outcome::Unavailable
                    }
                },
            );
            assert!(d.is_none());
            assert_eq!(attempts, 1);
        }
        crate::hid::traffic::test_expiry(|expire| {
            let mut sent = 0;
            assert!(
                f.solicit(
                    |_| {
                        sent += 1;
                        expire();
                        true
                    },
                    |_, _| panic!("scan cancelled")
                )
                .is_none()
            );
            assert_eq!(sent, 1);
        });
    }

    #[test]
    fn unanswered_requests_are_distinct_from_a_reported_sleep_state() {
        use crate::hid::traffic::Report;
        let cfg = engine::config("093A:522C");
        let mut f = cfg.flows[1].clone();
        f.steps.last_mut().unwrap().delay = 0;
        let mut attempts = 0;
        let d = f
            .solicit(
                |_| true,
                |_, _| {
                    attempts += 1;
                    inputs::Outcome::Elapsed
                },
            )
            .unwrap();
        assert_eq!(attempts, 5);
        assert_eq!(Report::device(&d), Report::Missing);
        assert_eq!(d.percent, -1);
        let stale = cfg.flows.last().unwrap().probe_state(false);
        assert!(stale.asleep && !stale.no_response);
        assert_eq!(Report::device(&stale), Report::Status);
    }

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
