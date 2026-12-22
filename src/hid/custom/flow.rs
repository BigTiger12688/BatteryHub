//! Bounded data flow shared by hardware and captured-transaction replay.
use super::sequence::{Checksum, Parameter, Sequence, render};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Branch {
    pub report: usize,
    pub offset: usize,
    #[serde(deserialize_with = "super::portable::mask")]
    pub mask: u8,
    #[serde(deserialize_with = "super::portable::mask")]
    pub equals: u8,
    #[serde(deserialize_with = "super::portable::bytes")]
    pub otherwise: Vec<u8>,
}

impl Branch {
    pub fn primary(&self, frames: &[impl AsRef<[u8]>]) -> Option<bool> {
        Some(frames.get(self.report)?.as_ref().get(self.offset)? & self.mask == self.equals)
    }
}

pub(crate) fn request(
    template: &[u8],
    branch: Option<&Branch>,
    params: &[Parameter],
    seq: Option<Sequence>,
    serial: Option<u8>,
    checksum: Option<Checksum>,
    frames: &[impl AsRef<[u8]>],
) -> Option<Vec<u8>> {
    let mut bytes = template.to_owned();
    if let Some(b) = branch
        && !b.primary(frames)?
    {
        bytes.clone_from(&b.otherwise)
    }
    if let Some(s) = seq {
        *bytes.get_mut(s.offset)? = serial?;
    }
    render(
        &mut bytes,
        params,
        checksum.or(seq.and_then(|s| s.checksum)),
        frames,
    )?;
    Some(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Stream {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    pub length: usize,
    pub payload: usize,
    pub min_length: usize,
    #[serde(default)]
    pub base: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "super::portable::optional_mask")]
    pub last_mask: Option<u8>,
}

impl Stream {
    pub fn valid(self, prefix: usize, physical: usize) -> bool {
        if !(self.length > prefix
            && self.length < self.payload
            && self.payload < physical
            && self.min_length > self.payload
            && self.min_length <= 256)
        {
            return false;
        }
        let Some(index) = self.index else {
            return self.base == 0
                && self.count.is_none()
                && self.last.is_none()
                && self.last_mask.is_none();
        };
        let Some(end) = self.count.or(self.last) else {
            return false;
        };
        self.base <= 1
            && self.count.is_some() != self.last.is_some()
            && match self.last_mask {
                Some(mask) => self.last.is_some() && mask.is_power_of_two(),
                None => self.count.is_some(),
            }
            && index != self.length
            && index != end
            && self.length != end
            && [index, end].iter().all(|&x| x > prefix && x < self.payload)
    }
}

#[derive(Default)]
pub(crate) struct Fragments {
    pieces: BTreeMap<u8, Vec<u8>>,
    total: Option<u8>,
    initial: Vec<u8>,
}
impl Fragments {
    // The actual transfer may include HID padding or stop at the payload.
    // A last-marked packet can precede the first. Never fill in holes.
    pub fn push(&mut self, s: Stream, p: &[u8]) -> Option<()> {
        let index = match s.index {
            Some(at) => p.get(at)?.checked_sub(s.base)?,
            None => 0,
        };
        let length = usize::from(*p.get(s.length)?);
        if index >= 32 || length == 0 {
            return None;
        }
        let payload = p.get(s.payload..s.payload.checked_add(length)?)?;
        let total = if s.index.is_none() {
            Some(1)
        } else if let Some(at) = s.count {
            Some(*p.get(at)?)
        } else {
            (p.get(s.last?)? & s.last_mask? != 0).then_some(index + 1)
        };
        if let Some(n) = total {
            if !(1..=32).contains(&n)
                || self.total.is_some_and(|t| t != n)
                || self.pieces.keys().any(|&k| k >= n)
            {
                return None;
            }
            self.total = Some(n);
        }
        if self.total.is_some_and(|n| index >= n)
            || (self.total == Some(index + 1) && total.is_none())
        {
            return None;
        }
        let header = p.get(..s.payload)?;
        let mut part = header.to_vec();
        part.extend_from_slice(payload);
        if index == 0 {
            self.initial = header.to_vec()
        }
        if let Some(prev) = self.pieces.insert(index, part.clone())
            && prev != part
        {
            return None;
        }
        if s.payload
            + self
                .pieces
                .values()
                .map(|x| x.len() - s.payload)
                .sum::<usize>()
            > 256
        {
            return None;
        }
        Some(())
    }
    pub fn complete(&self) -> bool {
        self.total
            .is_some_and(|n| self.pieces.len() == usize::from(n))
    }
    pub fn finish(self, s: Stream) -> Option<Vec<u8>> {
        if !self.complete() {
            return None;
        }
        let mut data = self.initial;
        for p in self.pieces.values() {
            data.extend_from_slice(&p[s.payload..])
        }
        (data.len() >= s.min_length).then_some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> Stream {
        Stream {
            index: Some(2),
            length: 4,
            payload: 5,
            min_length: 7,
            base: 1,
            count: None,
            last: Some(3),
            last_mask: Some(128),
        }
    }

    #[test]
    fn short_and_padded_frames_have_identical_logical_payloads() {
        let s = Stream {
            index: None,
            base: 0,
            last: None,
            last_mask: None,
            ..spec()
        };
        assert!(s.valid(1, 12));
        for frame in [
            vec![1, 42, 0, 0, 2, 68, 90],
            vec![1, 42, 0, 0, 2, 68, 90, 255, 255, 255, 255, 255],
        ] {
            let mut parts = Fragments::default();
            parts.push(s, &frame).unwrap();
            assert_eq!(parts.finish(s).unwrap(), [1, 42, 0, 0, 2, 68, 90]);
        }
        let mut parts = Fragments::default();
        parts.push(s, &[1, 42, 0, 0, 1, 68, 255]).unwrap();
        assert!(parts.finish(s).is_none());
    }

    #[test]
    fn variable_frames_reject_gaps_conflicts_truncation_and_oversize() {
        let s = spec();
        assert!(s.valid(1, 12));
        let head = [1, 42, 1, 0, 1, 32];
        let tail = [1, 42, 2, 128, 2, 74, 91];
        let mut parts = Fragments::default();
        parts.push(s, &tail).unwrap();
        assert!(!parts.complete());
        parts.push(s, &tail).unwrap();
        parts.push(s, &head).unwrap();
        assert_eq!(parts.finish(s).unwrap(), [1, 42, 1, 0, 1, 32, 74, 91]);
        for bad in [
            [1, 42, 1, 0, 1, 31],
            [1, 42, 2, 128, 2, 74],
            [1, 42, 0, 0, 1, 32],
            [1, 42, 33, 0, 1, 32],
        ] {
            let mut parts = Fragments::default();
            parts.push(s, &head).unwrap();
            assert!(parts.push(s, &bad).is_none());
        }
        let s = Stream {
            count: Some(3),
            last: None,
            last_mask: None,
            ..s
        };
        let mut parts = Fragments::default();
        parts.push(s, &[1, 42, 1, 2, 1, 32]).unwrap();
        assert!(parts.push(s, &[1, 42, 2, 3, 1, 48]).is_none());
        let mut parts = Fragments::default();
        let mut frame = vec![1, 42, 1, 2, 251];
        frame.resize(256, 0);
        parts.push(s, &frame).unwrap();
        assert!(parts.push(s, &[1, 42, 2, 2, 1, 0]).is_none());
    }
}
