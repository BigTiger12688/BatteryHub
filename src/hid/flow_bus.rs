//! Addressed HID collections. Discover a bitmap once, retain the detected
//! report framing across queries, and evaluate the same steps for each slot.
use super::*;
use std::collections::BTreeSet;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Bus {
    #[serde(default)]
    scan_step: usize,
    #[serde(default)]
    mask_at: usize,
    base: u8,
    slot_mask: u8,
    fallback: u8,
    address: usize,
    header: Vec<u8>,
    numbered_size: u16,
    identity_step: usize,
    level_step: usize,
    range: [u32; 2],
    root_via: String,
    models: Vec<(u32, String, String)>,
    category: (u32, String, String),
}
impl Bus {
    pub(super) fn restore_compatible(&mut self, base: &Self) {
        self.scan_step = base.scan_step;
        self.mask_at = base.mask_at;
    }

    pub(super) fn valid(&self, steps: &[Step]) -> bool {
        // Both leading bytes can be removed by report framing. The root
        // and every enabled child must have distinct, reversible addresses.
        self.address > 1
            && self.slot_mask & 1 == 0
            && (1u8..8).all(|i| self.slot_mask & (1 << i) == 0 || i & self.base == 0)
            && self.range[0] <= self.range[1]
            && self.header.len() <= 64
            && self.scan_step < steps.len()
            && self.mask_at < std::mem::size_of::<u32>()
            && self.identity_step < steps.len()
            && self.scan_step != self.identity_step
            && self.scan_step != self.level_step
            && self.identity_step != self.level_step
            && self.level_step < steps.len()
            && steps
                .iter()
                .all(|s| s.request.len() > self.address && s.op == Op::Property)
    }
    fn targets(&self, mask: Option<u8>) -> impl Iterator<Item = u8> + '_ {
        let bits = mask
            .filter(|v| v & self.slot_mask != 0)
            .unwrap_or(self.fallback)
            & self.slot_mask;
        (0..8)
            .filter(move |i| bits & (1 << i) != 0)
            .map(|i| i | self.base)
    }
    fn parse(&self, r: &[u8], target: u8, prefix: bool) -> Option<Vec<u8>> {
        let row = r.get(usize::from(prefix)..)?;
        if row.first().copied() != Some(target & !self.base)
            || !row.get(1..)?.starts_with(&self.header)
        {
            return None;
        }
        let pos = self.header.len() + 1;
        Some(row.get(pos..pos + 4)?.to_vec())
    }
    fn identity(&self, d: &mut Device, child: u32, pid: u16, raw: String) {
        let lower = raw.to_ascii_lowercase();
        let (hi, kind, fallback) = &self.category;
        // Bragi headsets use both 0Axx and 2Axx. A reported child
        // takes precedence over the physical receiver's product ID.
        let prefix = if child == 0 { u32::from(pid) } else { child } >> 8;
        if let Some((_, name, kind)) = self.models.iter().find(|m| m.0 == child) {
            d.name = name.clone();
            d.kind = kind.clone()
        } else if prefix == *hi
            || *hi == 0x0a && prefix == 0x2a && kind == "headset"
            || lower.contains(kind)
        {
            d.name = if lower.contains("receiver") {
                fallback.clone()
            } else {
                raw
            };
            d.kind = kind.clone()
        } else {
            d.name = raw;
            if let Some(kind) = ["keyboard", "mouse"].iter().find(|k| lower.contains(**k)) {
                d.kind = (*kind).into()
            }
        }
    }
}
fn number(data: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(data.try_into().ok()?))
}
struct Port<'a> {
    bus: &'a Bus,
    device: &'a HidDevice,
    numbered: bool,
    prefixed: Option<bool>,
}
impl Port<'_> {
    fn get(&mut self, step: &Step, packet: &[u8], target: u8) -> Option<Vec<u8>> {
        let mut q = packet.to_vec();
        *q.get_mut(self.bus.address)? = target;
        for prefix in [true, false] {
            if self.prefixed.is_some_and(|v| v != prefix) {
                continue;
            }
            let mut command = q.clone();
            if !prefix {
                command.remove(1);
            } else if self.numbered {
                command.remove(0);
            }
            // Trying another frame is a new request, not a pending reply.
            crate::hid::traffic::wait_for_retry(step.delay.into())?;
            if let Some(value) =
                crate::hid::traffic::attempt(!prefix && self.prefixed.is_none(), || {
                    super::super::query(self.device, &command, step.timeout.into(), |r| {
                        self.bus.parse(r, target, prefix)
                    })
                })
            {
                self.prefixed = Some(prefix);
                return Some(value);
            }
        }
        None
    }
    fn scan(
        &mut self,
        flow: &Flow,
        info: &DeviceInfo,
        scan_session: (crate::hid::traffic::Guard, crate::hid::traffic::Directory),
        mut send: impl FnMut(Device),
    ) {
        let first = &flow.steps[self.bus.scan_step];
        let slots = self
            .get(first, &first.request, self.bus.base)
            .filter(|v| first.accepts(v));
        if crate::hid::traffic::denied() {
            return;
        }
        let (lease, directory) = scan_session;
        drop(lease);
        let mut allow_root_fallback = true;
        let pid = info.product_id();
        let bus = self.bus;
        let mask = slots.as_ref().and_then(|v| v.get(bus.mask_at).copied());
        let mut direct = false;
        for target in bus.targets(mask).chain([bus.base]) {
            if !allow_root_fallback && target == bus.base {
                break;
            }
            let _batch = crate::hid::traffic::begin(info, target, None, None);
            if !crate::hid::traffic::reserve() {
                // A paused, busy or non-targeted child is not evidence that
                // the device should instead be queried as a standalone unit.
                allow_root_fallback = false;
                continue;
            }
            let mut child = 0;
            let Some(mut d) = flow.execute(|s, q, attempt, accept| {
                let is = |n: usize| std::ptr::eq(s, &flow.steps[n]);
                if is(bus.scan_step) {
                    return slots.clone();
                }
                let v = if is(bus.identity_step) && target == bus.base {
                    u32::from(pid).to_le_bytes().to_vec()
                } else {
                    self.get(s, q, target)?
                };
                let val = number(&v)?;
                if is(bus.level_step)
                    && (val > bus.range[1] || val < bus.range[0] && attempt + 1 < s.attempts)
                {
                    return None;
                }
                if !accept(&v) {
                    return None;
                }
                if is(bus.identity_step) {
                    child = val
                }
                Some(v)
            }) else {
                allow_root_fallback &= !crate::hid::traffic::denied();
                crate::hid::meter::result(info, target, None);
                continue;
            };
            allow_root_fallback = false;
            d.key.push_str(&target.to_string());
            bus.identity(&mut d, child, pid, super::super::product(info, &flow.name));
            if target == bus.base {
                direct = true;
                d.via = bus.root_via.clone()
            }
            crate::hid::meter::result(info, target, Some(&d));
            send(d.with_hid(info).with_child(info, target, child))
        }
        if mask.is_some_and(|v| v & bus.slot_mask != 0) {
            directory.remember(bus.targets(mask));
        } else if direct {
            directory.remember([bus.base]);
        } else if mask.is_some() {
            directory.remember([]);
        }
    }
}
pub(in crate::hid) fn poll(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    let snapshot = engine::snapshot();
    let mut seen = BTreeSet::new();
    for c in crate::hid::poll_targets(api) {
        if !crate::hid::traffic::inventory_live() {
            break;
        }
        let id = (c.vendor_id(), c.product_id());
        let key = engine::key(id);
        if seen.contains(&id)
            || !snapshot
                .configs
                .get(&key)
                .is_some_and(|v| v.flows.iter().any(|x| x.bus.is_some()))
            || super::super::blocked(c)
        {
            continue;
        }
        let cfg = engine::config(&key);
        let Some((i, o, f)) = lengths(c) else {
            continue;
        };
        for flow in &cfg.flows {
            let Some(bus) = &flow.bus else { continue };
            if !flow.accepts(api, c, [i, o, f]) {
                continue;
            }
            let Some(scan_session) = crate::hid::traffic::directory(c) else {
                break;
            };
            let Ok(dev) = crate::hid::access::open(c, api) else {
                continue;
            };
            let mut port = Port {
                bus,
                device: &dev,
                numbered: o == bus.numbered_size,
                prefixed: None,
            };
            port.scan(flow, c, scan_session, |d| {
                seen.insert(id);
                let _ = tx.send(d);
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enabled_addresses_must_survive_framing_and_select_one_child() {
        let cfg = engine::config("1B1C:0A3D");
        let f = &cfg.flows[0];
        let mut b = f.bus.clone().unwrap();
        assert!(b.valid(&f.steps));
        b.address = 1;
        assert!(!b.valid(&f.steps));
        b.address = 2;
        b.base |= 1;
        assert!(!b.valid(&f.steps));
        b.slot_mask = 1 << 2;
        assert!(b.valid(&f.steps));
        b.slot_mask |= 1;
        assert!(!b.valid(&f.steps));
    }
    #[test]
    fn bragi_headset_prefix_on_child_or_standalone() {
        let cfg = engine::config("1B1C:2A08");
        let bus = cfg.flows[0].bus.as_ref().unwrap();
        for (child, pid, expected) in [
            (0, 0x2a08, "headset"),
            (0x2a02, 0x2b22, "headset"),
            (0x2b22, 0x2a08, "mouse"),
        ] {
            let mut d = Device {
                kind: "mouse".into(),
                ..Device::default()
            };
            bus.identity(&mut d, child, pid, "Corsair Receiver".into());
            assert_eq!(d.kind, expected);
        }
    }
    #[test]
    fn receiver_directory_and_dedicated_devices_preserve_the_selected_type() {
        for (key, kind, iface, len) in [
            ("1B1C:2B07", "keyboard", 1, 65),
            ("1B1C:2B11", "keyboard", 1, 65),
            ("1B1C:1B65", "mouse", 1, 65),
            ("1B1C:2B2B", "gamepad", 3, 65),
            ("1B1C:0A42", "headset", 3, 64),
            ("1B1C:0A73", "headset", 3, 64),
        ] {
            let cfg = engine::config(key);
            let f = &cfg.flows[0];
            assert!(f.valid() && f.matches_layout(iface, 0xff42, 1, [len, len, 0]));
            assert!(!f.matches_layout(iface, 0xff42, 2, [len, 0, 0]));
            let bus = f.bus.as_ref().unwrap();
            assert_eq!(bus.targets(None).collect::<Vec<_>>(), [9]);
            assert_eq!(bus.targets(Some(6)).collect::<Vec<_>>(), [9, 10]);
            let packet = [2, 1, 2, 0, 72, 3, 0, 0];
            let level = bus.parse(&packet, 9, true).unwrap();
            assert!(bus.parse(&packet, 10, true).is_none());
            let decode = |v| f.decode_samples(&[vec![2, 0, 0, 0], v, vec![0; 4]]);
            let mut d = decode(level).unwrap();
            assert_eq!((d.percent, d.charging, d.full_signal), (84, false, false));
            let pid = u16::from_str_radix(&key[5..], 16).unwrap();
            for child in [0, u32::from(pid)] {
                bus.identity(&mut d, child, pid, "Corsair receiver".into());
                assert_eq!(d.kind, kind);
                assert_eq!(d.name, f.name);
            }
            bus.identity(&mut d, 0x1b7e, pid, "Corsair receiver".into());
            assert_eq!(d.kind, "mouse");
            for invalid in [0u32, 1001, 0x10047] {
                assert!(decode(invalid.to_le_bytes().to_vec()).is_none());
            }
        }
    }
    #[test]
    fn slot_filter_framing_and_multi_byte_fields() {
        let cfg = engine::config("1B1C:0A3D");
        let f = &cfg.flows[0];
        let b = f.bus.as_ref().unwrap();
        assert_eq!(b.targets(Some(0x8a)).collect::<Vec<_>>(), [9, 11, 15]);
        assert_eq!(b.targets(None).collect::<Vec<_>>(), [9, 10, 11]);
        let r = [2, 3, 2, 0, 0x84, 3, 0, 0];
        for (frame, prefix) in [(&r[..], true), (&r[1..], false)] {
            assert!(b.parse(frame, 10, prefix).is_none());
            assert!(b.parse(&frame[..frame.len() - 1], 11, prefix).is_none());
            let v = b.parse(frame, 11, prefix).unwrap();
            assert_eq!(number(&v), Some(900));
            let mut answers = [vec![2, 0, 0, 0], v, vec![0; 4], vec![1, 0, 0, 0]].into_iter();
            let d = f
                .execute(|_, _, _, accept| answers.next().filter(|r| accept(r)))
                .unwrap();
            assert_eq!(d.percent, 90);
            assert!(d.charging && !d.full);
        }
    }
}
