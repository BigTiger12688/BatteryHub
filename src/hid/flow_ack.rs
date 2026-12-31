//! Send numbered fragments and acknowledge interleaved unsolicited input.
use super::*;
use crate::hid::traffic;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Stream {
    prefix: Vec<u8>,
    copy: usize,
    mask: u8,
    checksum: [usize; 2],
    data: Vec<Condition>,
    end: Vec<Condition>,
    first: Vec<Condition>,
    primary: Vec<Condition>,
    push: Vec<Condition>,
}
#[derive(Default)]
struct State {
    data: Option<Vec<u8>>,
    reply: bool,
    done: bool,
}
fn sum(r: &[u8]) -> u8 {
    r.iter().copied().fold(0u8, u8::wrapping_add)
}
impl Stream {
    fn ack(&self, r: &[u8]) -> Option<Vec<u8>> {
        let mut a = vec![0; r.len()];
        a.get_mut(..self.copy)?.copy_from_slice(r.get(..self.copy)?);
        *a.get_mut(self.copy.checked_sub(1)?)? &= self.mask;
        let value = sum(a.get(self.checksum[0]..self.copy)?);
        *a.get_mut(self.copy)? = value;
        Some(a)
    }
    fn feed(&self, state: &mut State, r: &[u8]) -> Option<Vec<u8>> {
        if !r.starts_with(&self.prefix) {
            return None;
        }
        let frames = [r.to_vec()];
        let test = |v: &[Condition]| matches(&frames, v);
        if test(&self.data) {
            let [a, b] = self.checksum;
            if sum(r.get(a..b)?) != *r.get(b)? {
                return None;
            }
            if test(&self.first) {
                state.reply = test(&self.primary);
                if state.reply || (state.data.is_none() && test(&self.push)) {
                    state.data = Some(r.to_vec())
                }
            }
        } else if test(&self.end) {
            state.done |= state.reply;
            state.reply = false
        } else {
            return None;
        }
        self.ack(r)
    }
    pub(super) fn run(&self, f: &Flow, d: &impl retry::Wire) -> Option<Device> {
        let mut state = State::default();
        let stamp = crate::hid::discovery::ReadStamp::capture();
        let mut next = d.now();
        let deadline = next + Duration::from_millis(f.deadline_ms?.into());
        let mut index = 0;
        let mut sent = false;
        let mut buf = [0; 1024];
        let size = f.steps[0].request.len();
        while d.now() < deadline {
            traffic::check_deadline()?;
            if traffic::denied() || !stamp.current() {
                return None;
            }
            if let Some(s) = f.steps.get(index) {
                if d.now() >= next {
                    // A repeated fragment is a retry. Advancing the sequence
                    // and acknowledging unsolicited input are normal traffic.
                    traffic::attempt(sent, || d.submit(&s.request))?;
                    sent = true;
                    next = d.now() + Duration::from_millis(s.retry_delay.max(1).into())
                }
            } else if state.done {
                break;
            } else {
                next = deadline
            }
            let wait =
                traffic::inventory_wait(next.min(deadline).saturating_duration_since(d.now()));
            if wait.is_zero() {
                continue;
            }
            let n = d.receive(&mut buf, wait.as_millis().max(1) as i32)?;
            traffic::check_deadline()?;
            if traffic::denied() || !stamp.current() {
                return None;
            }
            if d.now() >= deadline {
                break;
            }
            if n < size || !buf.starts_with(&self.prefix) {
                continue;
            }
            let r = &buf[..size];
            if let Some(s) = f.steps.get(index)
                && r.get(..=self.copy) == self.ack(&s.request)?.get(..=self.copy)
            {
                index += 1;
                sent = false;
                next = d.now()
            } else if let Some(ack) = self.feed(&mut state, r) {
                d.submit(&ack)?;
            }
        }
        if index != f.steps.len() || state.data.is_none() {
            traffic::timeout();
            return None;
        }
        let r = state.data?;
        f.execute(|s, _, _, test| {
            if s.op == Op::Send {
                Some(vec![])
            } else {
                test(&r).then(|| r.clone())
            }
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_replies_accept_one_inner_report_id_and_reject_bad_frames() {
        for id in ["373B:1242", "373B:124B", "373B:1255"] {
            let config = engine::BASE.configs.load(id).unwrap();
            let f = &config.flows[0];
            let stream = f.stream.as_ref().unwrap();
            let mut packet = Vec::new();
            for (index, s) in f.steps.iter().enumerate() {
                let q = &s.request;
                let len = usize::from(q[4] & 127);
                assert_eq!(q[3] & 127, (index + 1) as u8);
                assert_eq!(q[2] & 127, 5);
                assert_eq!(q[5 + len], sum(&q[1..5 + len]));
                let ack = stream.ack(q).unwrap();
                assert_eq!(ack[4] & 127, 0);
                assert_eq!(ack[5], sum(&ack[1..5]));
                packet.extend_from_slice(&q[5..5 + len]);
            }
            assert_eq!(packet, config.flows[1].steps[0].request);
            for extra in [0, 1] {
                let mut state = State::default();
                let mut r = [0; 20];
                r[..6].copy_from_slice(&[9, 102, 5, 1, 14, 9]);
                r[5 + extra..13 + extra].copy_from_slice(&[135, 0, 0, 1, 0, 2, 81, 16]);
                r[19] = sum(&r[1..19]);
                r[19] ^= 1;
                assert!(stream.feed(&mut state, &r).is_none());
                assert!(state.data.is_none());
                r[19] ^= 1;
                assert!(stream.feed(&mut state, &r).is_some());
                let mut replies = vec![vec![]; 4];
                replies.push(state.data.unwrap());
                let d = f.decode_samples(&replies).unwrap();
                assert_eq!((d.percent, d.charging), (81, true));
            }
        }
    }

    #[test]
    fn checksum_and_ack_prefer_solicited_reply() {
        let cfg = engine::config("372E:106C");
        let f = &cfg.flows[0];
        let stream = f.stream.as_ref().unwrap();
        let q = &f.steps[0].request;
        assert_eq!(&q[..10], &[9, 102, 5, 1, 142, 9, 135, 0, 0, 1]);
        assert_eq!(&stream.ack(q).unwrap()[..6], &[9, 102, 5, 1, 128, 236]);
        assert_eq!(f.steps[4].request[12], 110);
        let mut state = State::default();
        let mut r = [0; 20];
        r[..9].copy_from_slice(&[9, 102, 5, 1, 14, 254, 5, 23, 0]);
        r[19] = sum(&r[1..19]);
        stream.feed(&mut state, &r).unwrap();
        assert_eq!(state.data.as_ref().unwrap()[7], 23);
        r[5..13].copy_from_slice(&[135, 0, 0, 1, 0, 2, 71, 16]);
        assert!(stream.feed(&mut state, &r).is_none());
        r[19] = sum(&r[1..19]);
        stream.feed(&mut state, &r).unwrap();
        r[4] = 7;
        stream.feed(&mut state, &r).unwrap();
        assert!(state.done);
        let mut frames = vec![vec![]; 4];
        frames.push(state.data.unwrap());
        let d = f.decode_samples(&frames).unwrap();
        assert_eq!((d.percent, d.charging), (71, true));
    }
}
