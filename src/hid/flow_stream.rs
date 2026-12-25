//! Bounded, length-prefixed fragments. No state leaks between receiver slots.
use super::{HidDevice, read_until};
use crate::hid::traffic::MonitorIo as _;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Stream {
    pub next: Vec<u8>,
    pub prefix: Vec<u8>,
    pub length_mask: u8,
    pub tag: u8,
    pub marker: Vec<u8>,
    pub json_type: u8,
    pub binary_type: u8,
    pub binary_prefix: Vec<u8>,
    pub fields: [String; 4],
}
impl Stream {
    pub fn valid(&self) -> bool {
        (1..=1024).contains(&self.next.len())
            && self.prefix.len() < 1024
            && self.length_mask > 0
            && self.length_mask & self.tag == 0
            && (1..=32).contains(&self.marker.len())
            && self.fields.iter().all(|s| !s.is_empty() && s.len() <= 64)
    }
    pub fn read(&self, d: &HidDevice, ms: u16, end: Instant) -> Option<Vec<u8>> {
        let mut pending = Vec::new();
        while Instant::now() < end {
            d.monitor_write(&self.next).ok()?;
            let wait = end
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(ms.into()) as u64;
            if let Some(r) = read_until(d, wait, |r| self.feed(&mut pending, r)) {
                return Some(r);
            }
        }
        None
    }
    pub fn feed(&self, pending: &mut Vec<u8>, r: &[u8]) -> Option<Vec<u8>> {
        let (&header, chunk) = r.strip_prefix(self.prefix.as_slice())?.split_first()?;
        if header & !self.length_mask != self.tag {
            return None;
        }
        pending.extend_from_slice(chunk.get(..usize::from(header & self.length_mask))?);
        if pending.len() > 8192 {
            pending.clear();
            return None;
        }
        loop {
            let h = pending
                .windows(self.marker.len())
                .position(|p| p == self.marker)?
                + self.marker.len();
            let code = *pending.get(h)?;
            let len = (usize::from(code & 240) << 4) | usize::from(*pending.get(h + 1)?);
            if len < 2 {
                pending.drain(..h);
                continue;
            }
            let body = pending.get(h + 2..h + len)?;
            let result = if code & 15 == self.json_type {
                serde_json::from_slice::<serde_json::Value>(body.split(|b| *b == 0).next()?)
                    .ok()
                    .map(|doc| {
                        let num = |i: usize| doc.get(&self.fields[i]).and_then(|v| v.as_u64());
                        let mut data = vec![
                            num(0).and_then(|v| u8::try_from(v).ok()).unwrap_or(255),
                            num(1).and_then(|v| u8::try_from(v).ok()).unwrap_or(0),
                        ];
                        data.extend_from_slice(
                            &num(2)
                                .and_then(|v| u16::try_from(v).ok())
                                .unwrap_or(0)
                                .to_le_bytes(),
                        );
                        if let Some(name) = doc
                            .get(&self.fields[3])
                            .and_then(|v| v.as_str())
                            .filter(|n| {
                                !n.is_empty() && n.len() < 80 && !n.chars().any(char::is_control)
                            })
                        {
                            data.extend_from_slice(name.as_bytes());
                        }
                        data
                    })
            } else if code & 15 == self.binary_type {
                body.strip_prefix(self.binary_prefix.as_slice())
                    .and_then(|r| r.get(..2))
                    .map(|s| s.to_vec())
            } else {
                None
            };
            pending.drain(..h + len);
            if result.is_some() {
                return result;
            }
        }
    }
}
