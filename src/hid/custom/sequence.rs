//! Bounded one-byte sequence numbers for status requests. No expressions,
//! user-supplied code or unbounded packet rewriting.
use super::*;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Sequence {
    pub offset: usize,
    pub echo: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<Checksum>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Checksum {
    #[serde(rename = "type")]
    pub kind: Algorithm,
    pub start: usize,
    pub offset: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Algorithm {
    Sum8,
    NegSum8,
    Xor8,
}

impl Checksum {
    pub(crate) fn calculate(self, bytes: &[u8]) -> Option<u8> {
        let range = bytes.get(self.start..self.offset)?;
        let sum = range.iter().copied().fold(0u8, u8::wrapping_add);
        Some(match self.kind {
            Algorithm::Sum8 => sum,
            Algorithm::NegSum8 => sum.wrapping_neg(),
            Algorithm::Xor8 => range.iter().fold(0, |a, b| a ^ b),
        })
    }
}

impl Sequence {
    pub(crate) fn valid(self, bytes: &[u8], mask: &[u8]) -> bool {
        self.offset >= 2
            && self.offset < bytes.len()
            && self.echo.checked_sub(1).and_then(|i| mask.get(i)) == Some(&0)
            && self.checksum.is_none_or(|c| {
                c.start <= self.offset
                    && self.offset < c.offset
                    && c.offset < bytes.len()
                    && c.calculate(bytes) == Some(bytes[c.offset])
            })
    }

    pub(crate) fn frame(self, bytes: &[u8], value: u8) -> Option<Vec<u8>> {
        let mut frame = bytes.to_vec();
        *frame.get_mut(self.offset)? = value;
        if let Some(c) = self.checksum {
            let v = c.calculate(&frame)?;
            *frame.get_mut(c.offset)? = v;
        }
        Some(frame)
    }
}

/// One byte from an already accepted physical reply in this poll.
/// Only the template payload may change. No computed addresses or expressions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Parameter {
    pub report: usize,
    pub from: usize,
    pub offset: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub echo: Option<usize>,
}

pub(crate) fn render(
    bytes: &mut [u8],
    params: &[Parameter],
    checksum: Option<Checksum>,
    packets: &[impl AsRef<[u8]>],
) -> Option<()> {
    for p in params {
        *bytes.get_mut(p.offset)? = *packets.get(p.report)?.as_ref().get(p.from)?;
    }
    if let Some(c) = checksum {
        let value = c.calculate(bytes)?;
        *bytes.get_mut(c.offset)? = value;
    }
    Some(())
}

pub(crate) fn echoes(params: &[Parameter], sent: &[u8], reply: &[u8]) -> bool {
    params.iter().all(|p| {
        p.echo
            .is_none_or(|e| sent.get(p.offset).is_some_and(|b| Some(b) == reply.get(e)))
    })
}

#[derive(Default)]
pub(super) struct Counters(VecDeque<(Product, Query, u8)>);
impl Counters {
    pub(super) fn next(&mut self, pair: Product, q: &Query, seed: u8) -> u8 {
        let value = self
            .0
            .iter()
            .position(|(k, t, _)| *k == pair && t == q)
            .and_then(|i| self.0.remove(i))
            .map_or(seed, |(_, _, n)| n);
        if self.0.len() >= MAX_PROFILES * 2 {
            self.0.pop_front();
        }
        self.0.push_back((pair, q.clone(), value.wrapping_add(1)));
        value
    }
}
