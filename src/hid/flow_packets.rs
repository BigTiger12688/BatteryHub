//! Reply integrity checks and negotiated output with length-prefixed frames.
use super::super::sound_pad::Control;
use super::*;

/// LSB-first CRC over [start, end) in a normalized reply. A declared payload
/// length, if present, extends the end without including the report padding.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ReplyCrc16 {
    start: u16,
    end: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    length_at: Option<u16>,
    offset: u16,
    polynomial: u16,
    initial: u16,
    little_endian: bool,
}

impl ReplyCrc16 {
    pub(super) fn valid(&self, min: u16) -> bool {
        self.polynomial != 0
            && self.start <= self.end
            && self.end <= min
            && self.offset.checked_add(2).is_some_and(|after| {
                after <= min && (after <= self.start || self.offset >= self.end)
            })
            && match self.length_at {
                Some(at) => at < min && self.end < 1024,
                None => self.start < self.end,
            }
    }

    pub(super) fn matches(&self, data: &[u8]) -> bool {
        let start = usize::from(self.start);
        let mut end = usize::from(self.end);
        let offset = usize::from(self.offset);
        if let Some(at) = self.length_at {
            let Some(&length) = data.get(usize::from(at)) else {
                return false;
            };
            end += usize::from(length);
        }
        // Never clip a damaged length to the report, include the checksum
        // itself, or treat a missing payload as a valid empty message.
        if start >= end || end > 1024 || (start < offset + 2 && end > offset) {
            return false;
        }
        let Some(payload) = data.get(start..end) else {
            return false;
        };
        let mut crc = self.initial;
        for &byte in payload {
            crc ^= u16::from(byte);
            for _ in 0..8 {
                let bit = crc & 1;
                crc >>= 1;
                if bit != 0 {
                    crc ^= self.polynomial;
                }
            }
        }
        let expected = if self.little_endian {
            crc.to_le_bytes()
        } else {
            crc.to_be_bytes()
        };
        data.get(offset..offset + 2) == Some(&expected[..])
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Packets {
    prefix: Vec<u8>,
    marker: Vec<u8>,
    length_at: usize,
    header: usize,
    ack: Option<[u8; 4]>,
    crc: Option<usize>,
    seq: usize,
    echo: Option<[u8; 2]>,
}
impl Packets {
    fn build(&self, bytes: &[u8], seq: u8) -> Option<Vec<u8>> {
        let mut b = bytes.to_vec();
        *b.get_mut(self.seq)? = seq;
        if let Some(pos) = self.crc {
            b.get_mut(pos..pos + 2)?.fill(0);
            let crc = crc(&b, 0);
            b[pos..pos + 2].copy_from_slice(&crc.to_le_bytes())
        }
        Some(b)
    }
    fn next(&self, buf: &mut Vec<u8>, seq: u8, accept: &dyn Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        while buf.len() >= self.header {
            if !buf.starts_with(&self.marker) {
                buf.remove(0);
                continue;
            }
            let n = usize::from(u16::from_le_bytes(
                buf.get(self.length_at..self.length_at + 2)?
                    .try_into()
                    .ok()?,
            )) + self.header;
            if n > 1024 || n == 0 {
                buf.remove(0);
                continue;
            }
            if buf.len() < n {
                return None;
            }
            let frame: Vec<_> = buf.drain(..n).collect();
            if self
                .echo
                .is_none_or(|[offset, bits]| frame.get(offset as usize) == Some(&(bits | seq)))
                && accept(&frame)
            {
                return Some(frame);
            }
        }
        None
    }
    fn feed(&self, buf: &mut Vec<u8>, raw: &[u8]) -> Option<()> {
        let (&len, payload) = raw.strip_prefix(self.prefix.as_slice())?.split_first()?;
        buf.extend_from_slice(payload.get(..len as usize)?);
        Some(())
    }
}
pub(in crate::hid) fn crc(data: &[u8], init: u16) -> u16 {
    data.iter().fold(init, |mut crc, b| {
        crc ^= u16::from(*b) << 8;
        for _ in 0..8 {
            crc = (crc << 1) ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 }
        }
        crc
    })
}
struct Link<'a> {
    dev: &'a HidDevice,
    ctrl: Control,
    size: usize,
    seq: u8,
    close: &'a Step,
}
impl Link<'_> {
    fn send(&mut self, s: &Step, q: &[u8]) -> Option<()> {
        let p = s.packets.as_ref()?;
        self.seq = self.seq % 127 + 1;
        let bytes = p.build(q, self.seq)?;
        crate::hid::meter::active();
        let Some([id, offset, ok, busy]) = p.ack else {
            return self.dev.monitor_write(&bytes).ok().map(|_| ());
        };
        for a in 0..s.attempts {
            if a > 0 {
                if std::ptr::eq(s, self.close) {
                    // Drop must still complete the negotiated close.
                    thread::sleep(Duration::from_millis(s.retry_delay.into()))
                } else {
                    crate::hid::traffic::wait_for_retry(s.retry_delay.into())?;
                }
            }
            self.ctrl.write(&bytes)?;
            let reply = self.ctrl.input(id, self.size)?;
            match reply.get(offset as usize)? {
                v if *v == ok => return Some(()),
                v if *v == busy => (),
                _ => return None,
            }
        }
        None
    }
}
impl Drop for Link<'_> {
    fn drop(&mut self) {
        let close = self.close;
        let _ = self.send(close, &close.request);
    }
}
pub(super) fn run(api: &HidApi, c: &DeviceInfo, f: &Flow, dev: &HidDevice) -> Option<Device> {
    let close = f.steps.last()?;
    let mut guard = None;
    let mut buf = Vec::new();
    f.execute(|s, q, a, accept| {
        let Some(p) = &s.packets else {
            return s.transfer(dev, q, 0, a, accept);
        };
        if std::ptr::eq(s, close) {
            return Some(vec![]);
        }
        if a > 0 {
            return None;
        }
        if guard.is_none() {
            guard = Some(Link {
                dev,
                ctrl: Control::open(api, c)?,
                size: usize::from(lengths(c)?.0),
                seq: 0,
                close,
            });
        }
        let link = guard.as_mut()?;
        link.send(s, q)?;
        let seq = link.seq;
        p.next(&mut buf, seq, accept).or_else(|| {
            read_until(dev, s.timeout.into(), |r| {
                p.feed(&mut buf, r)?;
                p.next(&mut buf, seq, accept)
            })
        })
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn segmented_channel_crc_and_length() {
        let cfg = engine::config("1532:054E");
        let f = &cfg.flows[0];
        let step = &f.steps[0];
        let p = step.packets.as_ref().unwrap();
        let b = p.build(&step.request, 1).unwrap();
        assert_eq!(&b[..3], &[2, 128, 7]);
        assert_ne!(&b[3..5], &[0, 0]);
        let mut buf = vec![];
        let s = &f.steps[1];
        let p = s.packets.as_ref().unwrap();
        let accept = |r: &[u8]| s.accepts(r);
        p.feed(&mut buf, &[2, 7, 80, 73, 8, 0, 0, 0, 0]).unwrap();
        assert!(p.next(&mut buf, 1, &accept).is_none());
        p.feed(&mut buf, &[2, 7, 0, 4, 0, 33, 1, 1, 61]).unwrap();
        assert_eq!(p.next(&mut buf, 1, &accept).unwrap()[13], 61)
    }
}
