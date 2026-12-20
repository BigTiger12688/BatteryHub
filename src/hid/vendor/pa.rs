//! Razer wireless headset PA bridges. Receiver forwarding is temporary
//! and is paired with a release on every exit, including failed reads.
use super::super::{Reading, query, read_until, sound_pad::Control};
use hidapi::{DeviceInfo, HidApi, HidDevice};
use std::{thread::sleep, time::Duration};

fn wait(ms: u64) {
    sleep(Duration::from_millis(ms));
}

struct Forward<'a> {
    d: &'a HidDevice,
    pro: bool,
}
impl Forward<'_> {
    fn route(&self, enabled: bool) -> Option<()> {
        let flag = u8::from(enabled);
        if self.pro {
            self.d
                .write(&[1, 0x80, 7, 0x50, 0x41, 14, 8, 2, 0xe1, flag])
                .ok()?;
        } else {
            self.d
                .write(&[2, 0x80, 7, 0, 0, 0x50, 0x41, 14, 0, 2, 0xe1, flag])
                .ok()?;
        }
        wait(if self.pro { 50 } else { 35 });
        Some(())
    }
    fn get(&self, cmd: u8) -> Option<u8> {
        if self.pro {
            let b = [1, 0x80, 8, 0x50, 0x41, 8, 8, 3, cmd];
            (0..4).find_map(|_| {
                query(self.d, &b, 450, |r| {
                    if r.len() >= 17
                        && r[13] == cmd
                        && matches!(r[14], 1 | 2)
                        && (1..=32).contains(&r[15])
                    {
                        Some(r[16])
                    } else {
                        None
                    }
                })
            })
        } else {
            self.route(true)?;
            let b = [2, 0x80, 8, 0, 0, 0x50, 0x41, 8, 0, 3, cmd, 0];
            (0..3).find_map(|_| {
                self.route(true)?;
                query(self.d, &b, 150, |r| {
                    if r.len() >= 16 && r[0] == 2 && r[12] == cmd && r[13] == 1 && r[14] != 0 {
                        Some(r[15])
                    } else {
                        None
                    }
                })
            })
        }
    }
}
impl Drop for Forward<'_> {
    fn drop(&mut self) {
        let _ = self.route(false);
    }
}

pub(super) fn direct(d: &HidDevice, pro: bool) -> Option<Reading> {
    if pro {
        let path = Forward { d, pro };
        path.route(true)?;
        let p = path.get(0x21)?;
        return Reading::new(p, path.get(0x2a).is_some_and(|v| v != 0));
    }
    let p = Forward { d, pro }.get(0x21)?;
    if p > 100 {
        return None;
    }
    Reading::new(p, Forward { d, pro }.get(0x2a).is_some_and(|v| v > 0))
}

fn bridge_packet(macronix: bool, seq: u8, group: u8, body: &[u8]) -> [u8; 64] {
    let mut b = [0; 64];
    b[0] = if macronix { 1 } else { 2 };
    b[1] = 0x80;
    b[2] = 4 + body.len() as u8;
    let start = if macronix { 3 } else { 5 };
    b[start..start + 4].copy_from_slice(&[0x50, 0x41, group, seq]);
    b[start + 4..start + 4 + body.len()].copy_from_slice(body);
    if !macronix {
        let mut crc = 0u16;
        for n in b {
            crc ^= u16::from(n) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    (crc << 1) ^ 0x1021
                } else {
                    crc << 1
                };
            }
        }
        b[3..5].copy_from_slice(&crc.to_le_bytes());
    }
    b
}

#[derive(Default)]
struct Stream(Vec<u8>);
impl Stream {
    fn add(&mut self, b: &[u8], macronix: bool) -> Option<()> {
        let rest = if macronix {
            b.strip_prefix(&[1, 0x80])?
        } else {
            b.strip_prefix(&[2])?
        };
        let (n, data) = rest.split_first()?;
        self.0.extend_from_slice(data.get(..usize::from(*n))?);
        Some(())
    }
    fn find(&mut self, seq: u8, cmd: u8) -> Option<u8> {
        while self.0.len() >= 10 {
            if !self.0.starts_with(b"PI") {
                self.0.remove(0);
                continue;
            }
            let n = 10 + usize::from(u16::from_le_bytes([self.0[8], self.0[9]]));
            if n > 1024 {
                self.0.remove(0);
                continue;
            }
            if self.0.len() < n {
                return None;
            }
            let b = &self.0[..n];
            let v = if cmd == 0xe1 && n >= 13 && b[10] == 14 && b[11] == 0x80 | seq {
                Some(b[12])
            } else if n >= 14 && b[2] == 8 && b[10] == cmd && b[11] == 1 && b[12] >= 1 {
                Some(b[13])
            } else {
                None
            };
            self.0.drain(..n);
            if v.is_some() {
                return v;
            }
        }
        None
    }
}

struct Bridge {
    d: HidDevice,
    control: Control,
    mac: bool,
    seq: u8,
    stream: Stream,
    size: usize,
}
impl Bridge {
    fn command(&mut self, group: u8, body: &[u8]) -> Option<()> {
        self.seq = self.seq % 127 + 1;
        let b = bridge_packet(self.mac, self.seq, group, body);
        if self.mac {
            return self.d.write(&b).ok().map(|_| ());
        }
        for i in 0..5 {
            if i > 0 {
                wait(50);
            }
            self.control.write(&b)?;
            match *self.control.input(2, self.size)?.get(1)? {
                b'O' => return Some(()),
                b'F' => continue,
                _ => return None,
            }
        }
        None
    }
    fn get(&mut self, cmd: u8) -> Option<u8> {
        let start = cmd == 0xe1;
        if start {
            self.command(14, &[2, cmd, 1])?;
        } else {
            self.command(8, &[3, cmd, 0, 0])?;
        }
        let seq = self.seq;
        self.stream.find(seq, cmd).or_else(|| {
            read_until(&self.d, if start { 800 } else { 1000 }, |r| {
                self.stream.add(r, self.mac)?;
                self.stream.find(seq, cmd)
            })
        })
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        let _ = self.command(14, &[2, 0xe1, 0]);
    }
}

pub(super) fn barracuda(api: &HidApi, info: &DeviceInfo, size: usize) -> Option<Reading> {
    let d = info.open_device(api).ok()?;
    let mac = info.product_id() == 0x0552;
    if mac {
        query(&d, &[1, 0x40], 500, |r| {
            r.starts_with(&[1, 0x40, 1, 1]).then_some(())
        })?;
    }
    let mut bridge = Bridge {
        d,
        control: Control::open(api, info)?,
        mac,
        seq: 0,
        stream: Stream::default(),
        size,
    };
    if bridge.get(0xe1)? != 0 {
        return None;
    }
    let p = bridge.get(0x21)?;
    if p > 100 {
        return None;
    }
    Reading::new(p, bridge.get(0x2a) == Some(1))
}

fn v3_packet(direction: u8, cmd: u8) -> [u8; 64] {
    let mut b = [0; 64];
    b[0] = 2;
    b[2] = 0x60;
    b[6] = 4;
    b[9] = direction;
    b[10] = cmd;
    b[62] = b[..62].iter().fold(0, |a, b| a ^ b);
    b
}

pub(super) fn v3(d: &HidDevice) -> Option<Reading> {
    // Wake and request a cable-status sample before the battery GET.
    for (dir, cmd) in [(0, 2), (0, 0x2a), (0x80, 0x2a)] {
        d.write(&v3_packet(dir, cmd)).ok()?;
    }
    wait(250);
    let get = |cmd| {
        query(d, &v3_packet(0x80, cmd), 600, |r| {
            (r.len() >= 15 && r[0] == 2 && r[2] == 0x60 && r[10] == cmd).then(|| (r[13], r[14]))
        })
    };
    let (level, state) = get(0x21)?;
    Reading::new(level, state != 0 || get(0x2a).is_some_and(|(v, _)| v == 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pa_framing_and_fragmentation() {
        let b = bridge_packet(false, 1, 14, &[2, 0xe1, 1]);
        assert_eq!(&b[..3], &[2, 0x80, 7]);
        assert_ne!(&b[3..5], &[0, 0]);
        let mut st = Stream::default();
        st.add(&[2, 7, 0x50, 0x49, 8, 0, 0, 0, 0], false).unwrap();
        assert_eq!(st.find(1, 0x21), None);
        st.add(&[2, 7, 0, 4, 0, 0x21, 1, 1, 61], false).unwrap();
        assert_eq!(st.find(1, 0x21), Some(61));
        assert_eq!(v3_packet(0x80, 0x21)[62], 0xc7);
    }
}
