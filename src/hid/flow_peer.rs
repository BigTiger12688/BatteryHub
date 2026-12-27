//! Discover a peer either by receiver collection or by a framed address query.
use super::*;
use std::{collections::BTreeMap, sync::Mutex, time::Instant};
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Directory {
    #[serde(default)]
    scan_step: usize,
    #[serde(default)]
    pid_bytes: Option<[u8; 2]>,
    pub(super) collection: u8,
    control: u8,
    start: u16,
    stride: u8,
    entries: Vec<(u16, String, String)>,
}
impl Directory {
    pub(super) fn valid(&self, steps: &[Step]) -> bool {
        self.scan_step < steps.len()
            && self.start < 1024
            && self
                .pid_bytes
                .is_some_and(|[h, l]| h != l && h < self.stride && l < self.stride)
    }
    pub(super) fn restore_compatible(&mut self, base: &Self) {
        self.scan_step = base.scan_step;
        self.pid_bytes = base.pid_bytes;
    }

    pub(super) fn run(&self, api: &HidApi, c: &DeviceInfo, f: &Flow) -> Option<Device> {
        let id = super::super::special::receiver_key(c.path().to_str().ok()?)?;
        let ctrl = api.device_list().find(|v| {
            v.vendor_id() == c.vendor_id()
                && v.product_id() == c.product_id()
                && v.interface_number() == c.interface_number()
                && !super::super::blocked(v)
                && v.path()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(&format!("&col{:02}#", self.control))
                && v.path()
                    .to_str()
                    .ok()
                    .and_then(super::super::special::receiver_key)
                    .as_ref()
                    == Some(&id)
                && lengths(v).is_some_and(|(a, b, _)| {
                    f.sizes
                        .iter()
                        .all(|&[i, x, y]| (x..=y).contains(&if i == 0 { a } else { b }))
                })
        })?;
        let ctrl = crate::hid::access::open(ctrl, api).ok()?;
        let mut selected = None;
        let mut d = f.execute(|s, q, a, test| {
            if std::ptr::eq(s, f.steps.get(self.scan_step)?) {
                let r = s.transfer(&ctrl, q, 0, a, test)?;
                selected = r
                    .get(self.start as usize..)?
                    .chunks(usize::from(self.stride).max(1))
                    .map_while(|v| {
                        let [hi, lo] = self.pid_bytes?;
                        let pid = u16::from_be_bytes([*v.get(hi as usize)?, *v.get(lo as usize)?]);
                        (pid != 0).then_some(pid)
                    })
                    .find_map(|p| self.entries.iter().find(|v| v.0 == p));
                Some(selected?.0.to_le_bytes().to_vec())
            } else {
                s.transfer(&crate::hid::access::open(c, api).ok()?, q, 0, a, test)
            }
        })?;
        let (_, key, name) = selected?;
        d.name.clone_from(name);
        d.key.clone_from(key);
        Some(d)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Address {
    #[serde(default)]
    level_step: usize,
    #[serde(default)]
    name_step: Option<usize>,
    pub(super) exclude: Vec<[u16; 2]>,
    prefer: u16,
    token: String,
    bridge_pid: u16,
    via: String,
    targets: [u8; 2],
    offsets: [usize; 3],
    echo: [usize; 2],
    nak: [u8; 2],
    length: [usize; 3],
    skip: u16,
}
#[derive(Default)]
struct Peer {
    revision: u64,
    address: Option<u8>,
    name: Option<String>,
    skip: Option<Instant>,
    absent: bool,
}
enum Reply {
    Data(Vec<u8>),
    Nak(u8),
}
impl Flow {
    /// Old saved rules omitted the byte orders and optional name-step index.
    /// Only inherit missing values from the same installed flow.
    pub(in crate::hid) fn inherit_peer_layout(&mut self, base: &Self) {
        if let (Some(v), Some(b)) = (&mut self.address, &base.address) {
            v.name_step = v.name_step.or(b.name_step);
        }
        if let (Some(v), Some(b)) = (&mut self.directory, &base.directory) {
            v.pid_bytes = v.pid_bytes.or(b.pid_bytes);
        }
        if let (Some(v), Some(b)) = (&mut self.slot_table, &base.slot_table) {
            v.inherit(b);
        }
    }
}
impl Address {
    pub(super) fn allows(&self, pid: u16) -> bool {
        !self.exclude.iter().any(|&[a, b]| (a..=b).contains(&pid))
    }
    pub(super) fn selects(&self, pid: u16, usage: u16, present: impl FnOnce(u16) -> bool) -> bool {
        self.allows(pid) && (usage == self.prefer || !present(self.prefer))
    }
    pub(super) fn valid(&self, steps: &[Step]) -> bool {
        let Some(name) = self.name_step else {
            return false;
        };
        let [addr, min, name_at] = self.offsets;
        let [cmd, n] = self.echo;
        let [length_at, mask, base] = self.length;
        name != self.level_step
            && [self.level_step, name].into_iter().all(|i| {
                steps.get(i).is_some_and(|s| {
                    s.op == Op::Output
                        && addr < s.request.len()
                        && cmd.checked_add(n).is_some_and(|end| end <= s.request.len())
                })
            })
            && min <= 1024
            && name_at < 1024
            && length_at < 1024
            && mask <= 255
            && base <= 1024
    }
    pub(super) fn restore_compatible(&mut self, base: &Self) {
        self.level_step = base.level_step;
        self.name_step = base.name_step;
    }

    fn decode(&self, s: &Step, q: &[u8], r: &[u8]) -> Option<Reply> {
        if !s.accepts(r)
            || !s.echo.iter().all(|&[a, b, n]| {
                q.get(a as usize..(a + n) as usize)
                    .is_some_and(|v| r.get(b as usize..(b + n) as usize) == Some(v))
            })
        {
            return None;
        }
        let [cmd, n] = self.echo;
        if *r.get(cmd)? == self.nak[0] {
            return Some(Reply::Nak(*r.get(cmd + 1)?));
        }
        if r.get(cmd..cmd + n)? != q.get(cmd..cmd + n)? {
            return None;
        }
        let [pos, mask, base] = self.length;
        let end = (usize::from(*r.get(pos)?) & mask) + base;
        Some(Reply::Data(r.get(..end)?.to_vec()))
    }
    pub(super) fn run(&self, api: &HidApi, c: &DeviceInfo, f: &Flow) -> Option<Device> {
        let pid = c.product_id();
        if !self.selects(pid, c.usage(), |preferred| {
            api.device_list().any(|i| {
                i.vendor_id() == c.vendor_id()
                    && i.product_id() == pid
                    && i.usage() == preferred
                    && !super::super::blocked(i)
                    && lengths(i).is_some_and(|(a, b, n)| f.accepts(api, i, [a, b, n]))
            })
        }) {
            return None;
        }
        static PEERS: Mutex<BTreeMap<String, Peer>> = Mutex::new(BTreeMap::new());
        let mut peers = PEERS.lock().ok()?;
        let peer = peers
            .entry(super::super::opaque(c.path().to_bytes()))
            .or_default();
        // A cached negative reply or name must not mask a newly edited command.
        let revision = super::super::custom::native::revision();
        if peer.revision != revision {
            *peer = Peer {
                revision,
                ..Peer::default()
            };
        }
        if peer.absent || peer.skip.is_some_and(|t| t > Instant::now()) {
            return None;
        }
        let d = crate::hid::access::open(c, api).ok()?;
        let product = super::super::product(c, &f.name);
        let [bridge, direct] = self.targets;
        let link = peer.address.map_or_else(
            || product.contains(&self.token) || pid == self.bridge_pid,
            |a| a == bridge,
        );
        let mut all_nak = true;
        for dst in if link {
            [bridge, direct]
        } else {
            [direct, bridge]
        } {
            if peer.address.is_some_and(|a| a != dst) {
                continue;
            }
            let [address, min, name_len] = self.offsets;
            let send = |s: &Step| {
                let mut q = s.build(&[])?;
                *q.get_mut(address)? = dst;
                super::super::query(&d, &q, s.timeout.into(), |r| self.decode(s, &q, r))
            };
            let mut value = match send(f.steps.get(self.level_step)?) {
                Some(Reply::Nak(code)) if dst == bridge && (link || code == self.nak[1]) => {
                    Device {
                        connected: false,
                        name: peer.name.take().unwrap_or_else(|| product.clone()),
                        kind: f.kind.clone(),
                        ..Device::default()
                    }
                }
                Some(Reply::Data(r)) if r.len() >= min => {
                    let mut v = f.execute(|s, _, _, _| {
                        if std::ptr::eq(s, f.steps.get(self.level_step)?) {
                            Some(r.clone())
                        } else {
                            Some(vec![])
                        }
                    })?;
                    if peer.name.is_none() {
                        peer.name = Some(
                            (|| {
                                let Reply::Data(buf) = send(f.steps.get(self.name_step?)?)? else {
                                    return None;
                                };
                                let len = usize::from(*buf.get(name_len)?);
                                let name =
                                    std::str::from_utf8(buf.get(name_len + 1..name_len + 1 + len)?)
                                        .ok()?
                                        .trim();
                                (!name.is_empty() && !name.chars().any(char::is_control))
                                    .then(|| name.to_owned())
                            })()
                            .unwrap_or_else(|| product.clone()),
                        )
                    }
                    v.name.clone_from(peer.name.as_ref()?);
                    v
                }
                Some(Reply::Nak(_)) => continue,
                _ => {
                    all_nak = false;
                    continue;
                }
            };
            value.key = f.key.to_ascii_lowercase();
            value.via = if dst == bridge {
                self.via.clone()
            } else {
                super::super::CABLE.into()
            };
            peer.address = Some(dst);
            return Some(value);
        }
        if !link && peer.address.is_none() {
            peer.absent = all_nak;
            peer.skip = Some(Instant::now() + Duration::from_secs(self.skip.into()))
        }
        peer.address = None;
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peer_layout_edits_validate_and_legacy_overrides_inherit() {
        use serde_json::json;
        for (id, section, field, allowed, invalid) in [
            (
                "0B05:1ACE",
                "directory",
                "pidBytes",
                json!([0, 1]),
                json!([0, 4]),
            ),
            ("0B0E:*", "address", "nameStep", json!(1), json!(2)),
            (
                "260D:0042",
                "slotTable",
                "rowFields",
                json!([0, 2, 1]),
                json!([1, 1, 0]),
            ),
        ] {
            let base = &engine::BASE.configs.load(id).unwrap().flows[0];
            let mut v = serde_json::to_value(base).unwrap();
            v[section][field] = invalid;
            let bad: Flow = serde_json::from_value(v.clone()).unwrap();
            assert!(!bad.compatible(base), "{id}");
            v[section][field] = allowed;
            let edited: Flow = serde_json::from_value(v.clone()).unwrap();
            assert!(edited.compatible(base), "{id}");
            v[section].as_object_mut().unwrap().remove(field);
            let mut old: Flow = serde_json::from_value(v).unwrap();
            old.inherit_peer_layout(base);
            assert_eq!(&old, base, "{id}");
        }
        let base = &engine::BASE.configs.load("0B0E:*").unwrap().flows[0];
        let mut changed = base.clone();
        let a = changed.address.as_mut().unwrap();
        a.level_step = 1;
        a.name_step = Some(0);
        assert!(changed.compatible(base));
        let base = &engine::BASE.configs.load("1B1C:0A3D").unwrap().flows[0];
        let mut v = serde_json::to_value(base).unwrap();
        for (step, mask, ok) in [(3, 1, true), (0, 4, false), (4, 1, false), (1, 0, false)] {
            v["bus"]["scanStep"] = json!(step);
            v["bus"]["maskAt"] = json!(mask);
            let changed: Flow = serde_json::from_value(v.clone()).unwrap();
            assert_eq!(changed.compatible(base), ok);
        }
    }
    #[test]
    fn address_and_sequence_must_match() {
        let cfg = engine::config("0B0E:*");
        let f = &cfg.flows[0];
        let s = &f.steps[0];
        let addr = f.address.as_ref().unwrap();
        let mut q = s.build(&[]).unwrap();
        q[1] = 4;
        q[3] = 32;
        let r = [5, 0, 4, 32, 200, 18, 2, 1, 95];
        assert!(matches!(addr.decode(s, &q, &r), Some(Reply::Data(_))));
        assert!(addr.decode(s, &q, &r[..8]).is_none());
        q[3] += 1;
        assert!(addr.decode(s, &q, &r).is_none());
        assert!(!super::super::super::vendor::matched(0x0b0e, 0x111d));
    }
}
