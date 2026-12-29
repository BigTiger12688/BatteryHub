//! Feature-only collections, including those held exclusively by Windows.
use super::*;
use std::collections::BTreeSet;
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::{HidD_GetFeature, HidD_SetFeature},
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
};

type Report = [u8; 65];
struct Features(HANDLE);
impl Drop for Features {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Features {
    fn open(info: &DeviceInfo) -> Option<Self> {
        let path: Vec<u16> = info
            .path()
            .to_str()
            .ok()?
            .encode_utf16()
            .chain([0])
            .collect();
        let h = crate::hid::access::opening(
            (info.vendor_id(), info.product_id()),
            || unsafe {
                CreateFileW(
                    path.as_ptr(),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            },
            |h| *h == INVALID_HANDLE_VALUE,
        )?;
        (h != INVALID_HANDLE_VALUE).then_some(h).map(Self)
    }
    fn send(&self, mut r: Report) -> Option<()> {
        crate::hid::traffic::io(true).then_some(())?;
        unsafe { HidD_SetFeature(self.0, r.as_mut_ptr().cast(), 65) }.then_some(())
    }
    fn get(&self, id: u8) -> Option<Report> {
        let mut r = [0; 65];
        r[0] = id;
        crate::hid::traffic::io(false).then_some(())?;
        unsafe { HidD_GetFeature(self.0, r.as_mut_ptr().cast(), 65) }.then_some(r)
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Default)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Table {
    instance: Option<u8>,
    stable: Option<u16>,
    prefer: Option<u16>,
    priority: bool,
    scan: Option<[u8; 6]>,
    #[serde(rename = "scanStep")]
    scan_step: usize,
    #[serde(rename = "rowFields")]
    row_fields: Option<[u8; 3]>,
    models: Vec<(u16, String, String)>,
    label: String,
}
impl Table {
    pub(super) fn valid(&self, steps: &[Step]) -> bool {
        if self.scan_step >= steps.len()
            || !steps
                .iter()
                .all(|s| s.op == Op::Slots && s.request.len() <= 65)
        {
            return false;
        }
        let Some([count, start, stride, max, address, shift]) = self.scan else {
            return self.row_fields.is_none() && self.scan_step == 0;
        };
        let Some([flag, hi, lo]) = self.row_fields else {
            return false;
        };
        count < 65
            && address < 65
            && shift < 8
            && max > 0
            && max <= u8::MAX >> shift
            && u16::from(start) + u16::from(stride) * u16::from(max) <= 65
            && flag < stride
            && hi < stride
            && lo < stride
            && flag != hi
            && flag != lo
            && hi != lo
    }
    pub(super) fn restore_compatible(&mut self, base: &Self) {
        self.scan_step = base.scan_step;
        self.row_fields = base.row_fields;
    }
    pub(super) fn inherit(&mut self, base: &Self) {
        if self.scan.is_some() && self.row_fields.is_none() {
            self.row_fields = base.row_fields
        }
    }

    fn children(&self, r: &[u8]) -> Option<Vec<(u8, u16)>> {
        let [count, start, stride, max, _, _] = self.scan?;
        let mut list = Vec::new();
        for i in 0..(*r.get(count as usize)?).min(max) {
            let pos = start as usize + i as usize * stride as usize;
            let [flag, hi, lo] = self.row_fields?;
            let row = r.get(pos..)?;
            if *row.get(flag as usize)? != 0 {
                list.push((
                    i + 1,
                    u16::from_be_bytes([*row.get(hi as usize)?, *row.get(lo as usize)?]),
                ))
            }
        }
        Some(list)
    }
    fn identify(&self, mut d: Device, pid: u16) -> Device {
        if let Some(stable) = self.stable {
            if stable != pid {
                d.key.push_str(&format!(":{pid:04X}"))
            }
            if let Some((_, name, kind)) = self.models.iter().find(|t| t.0 == pid) {
                d.name.clone_from(name);
                d.kind.clone_from(kind)
            } else {
                d.name = format!("{} {pid:04X}", self.label)
            }
        }
        d
    }
    // The first occurrence retains the historic cable-compatible key.
    // Reserve its place even if that child's battery query timed out.
    fn collides(&self, seen: &mut BTreeSet<Option<u16>>, child: u16) -> bool {
        !seen.insert(self.stable.map(|_| child))
    }
    fn command(&self, slot: u8, q: &[u8]) -> Option<Report> {
        let mut cmd = [0; 65];
        cmd.get_mut(..q.len())?.copy_from_slice(q);
        if let Some([_, _, _, max, addr, shift]) = self.scan {
            if slot > max {
                return None;
            }
            // checked_shl only checks the shift count. Never discard high
            // bits and accidentally query a different child or the root.
            *cmd.get_mut(addr as usize)? = slot.checked_mul(1u8.checked_shl(shift.into())?)?;
        }
        Some(cmd)
    }
    pub(super) fn addressed(&self, step: usize, slot: u8, q: &[u8]) -> Option<Report> {
        self.command(if step == self.scan_step { 0 } else { slot }, q)
    }
    fn read(h: &Features, s: &Step, cmd: Report) -> Option<Vec<u8>> {
        crate::hid::traffic::check_deadline()?;
        h.send(cmd)?;
        for n in 0..s.reads.unwrap_or(s.attempts) {
            if n == 0 {
                // Finish the submitted SET/GET pair even if the scan expired.
                thread::sleep(Duration::from_millis(s.delay.into()));
            } else {
                crate::hid::traffic::wait_for_retry(s.delay.into())?;
            }
            let Some(r) = h.get(cmd[0]) else {
                if s.discard > 0 {
                    continue;
                }
                return None;
            };
            if n >= s.discard && s.accepts(&r) && s.matches_echo(&cmd, &r) {
                return Some(r.to_vec());
            }
        }
        None
    }
}
pub(in crate::hid) fn poll(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    let snap = engine::snapshot();
    let mut ids = BTreeSet::new();
    for c in crate::hid::poll_targets(api) {
        let pair = (c.vendor_id(), c.product_id());
        let key = engine::key(pair);
        if let Some(table) = snap
            .configs
            .get(&key)
            .and_then(|cfg| cfg.flows.first())
            .and_then(|f| f.slot_table.as_ref())
        {
            ids.insert((!table.priority, pair));
        }
    }
    let mut found = BTreeSet::new();
    for (_, pair) in ids {
        if !crate::hid::traffic::inventory_live() {
            break;
        }
        let cfg = engine::config(&engine::key(pair));
        let Some(f) = cfg.flows.first() else { continue };
        let Some(t) = &f.slot_table else { continue };
        if t.prefer.is_some_and(|p| found.contains(&(pair.0, p))) {
            continue;
        }
        let mut matches = api
            .device_list()
            .take_while(|_| crate::hid::traffic::inventory_live())
            .filter(|d| {
                (d.vendor_id(), d.product_id()) == pair
                    && !super::super::blocked(d)
                    && t.instance.is_none_or(|n| {
                        d.interface_number() == i32::from(n)
                            || d.path()
                                .to_string_lossy()
                                .to_ascii_lowercase()
                                .contains(&format!("mi_{n:02x}"))
                    })
                    && lengths(d).is_some_and(|(i, o, z)| f.accepts(api, d, [i, o, z]))
            });
        let Some(info) = matches.next() else { continue };
        if matches.next().is_some() || !crate::hid::traffic::inventory_live() {
            continue;
        }
        let Some(first) = f.steps.get(t.scan_step) else {
            continue;
        };
        let handle = std::cell::OnceCell::new();
        let open = || handle.get_or_init(|| Features::open(info)).as_ref();
        let mut reply = None;
        let slots = if t.scan.is_some() {
            let Some((_scan_session, directory)) = crate::hid::traffic::directory(info) else {
                continue;
            };
            let Some(h) = open() else { continue };
            reply = t
                .command(0, &first.request)
                .and_then(|cmd| Table::read(h, first, cmd));
            let Some(slots) = reply.as_ref().and_then(|r| t.children(r)) else {
                continue;
            };
            directory.remember(slots.iter().map(|(slot, _)| *slot));
            slots
        } else {
            vec![(0, pair.1)]
        };
        let mut occupied = BTreeSet::new();
        for (slot, child) in slots {
            let _batch = crate::hid::traffic::begin(info, slot, None, None);
            let duplicate = t.collides(&mut occupied, child);
            if !crate::hid::traffic::reserve() {
                continue;
            }
            let Some(h) = open() else { break };
            let result = f.execute_at(slot, |s, q, a, accept| {
                if a != 0 {
                    return None;
                }
                let r = if std::ptr::eq(s, first) && t.scan.is_some() {
                    reply.clone()?
                } else {
                    Table::read(h, s, q.try_into().ok()?)?
                };
                accept(&r).then_some(r)
            });
            if let Some(d) = result {
                found.insert(pair);
                let mut d = t.identify(d, child);
                if duplicate {
                    d.key.push_str(&format!(":slot-{slot}"));
                }
                let mut d = d.with_hid(info);
                if t.scan.is_some() {
                    d = d.with_child(info, slot, child.into());
                }
                crate::hid::meter::result(info, slot, Some(&d));
                if tx.send(d).is_err() {
                    return;
                }
            } else {
                crate::hid::meter::result(info, slot, None);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addressed_feature_replies_cannot_cross_children_or_accept_the_directory_again() {
        let cfg = engine::BASE.configs.load("260D:0037").unwrap();
        let flow = &cfg.flows[0];
        assert!(flow.matches_layout(3, 12, 1, [0, 0, 65]));
        assert!(!flow.matches_layout(2, 12, 1, [24, 0, 0]));
        let table = flow.slot_table.as_ref().unwrap();
        let mut directory = [0; 65];
        directory[..11].copy_from_slice(&[10, 2, 4, 0, 160, 0, 0, 1, 1, 0, 96]);
        assert_eq!(table.children(&directory).unwrap(), [(1, 96)]);
        for (power, pct) in [(1, 72), (0, 76)] {
            let mut reply = [0; 65];
            reply[..10].copy_from_slice(&[10, 0x12, 4, 7, 128, 0, 0, power, pct, 100]);
            let decode = |slot, frame: &[u8]| {
                flow.execute_at(slot, |step, sent, _, accept| {
                    assert_eq!(sent.len(), 65);
                    let data = if sent[4] == 160 {
                        assert_eq!(&sent[..5], &[10, 0, 6, 0, 160]);
                        &directory[..]
                    } else {
                        assert_eq!(&sent[..5], &[10, slot << 4, 4, 7, 128]);
                        frame
                    };
                    let accepted = accept(data);
                    if accepted {
                        assert!(step.accepts(data) && step.matches_echo(sent, data));
                    }
                    accepted.then(|| data.to_vec())
                })
            };
            let d = decode(1, &reply).unwrap();
            assert_eq!((d.percent, d.charging), (i32::from(pct), power == 1));
            assert_eq!(table.identify(d.clone(), 96).name, "DAREU EK87 Pro");
            assert_ne!(table.identify(d, 97).name, "DAREU EK87 Pro");
            assert!(decode(2, &reply).is_none());
            assert!(decode(1, &directory).is_none());
            assert!(decode(1, &reply[..9]).is_none());
            reply[1] = 0x22;
            assert!(decode(1, &reply).is_none());
            assert!(decode(2, &reply).is_some());
            reply[3] = 1;
            assert!(decode(2, &reply).is_none());
        }
    }
    #[test]
    fn slot_addresses_fit_on_the_wire_without_wrapping_to_another_device() {
        let cfg = engine::config("260D:1131");
        let flow = &cfg.flows[0];
        let mut table = flow.slot_table.clone().unwrap();
        for shift in 0..=8 {
            for max in 1..=19 {
                table.scan = Some([7, 8, 3, max, 1, shift]);
                let expected = u8::try_from(u16::from(max) << shift).ok();
                assert_eq!(table.valid(&flow.steps), expected.is_some());
                assert_eq!(table.command(max, &[10, 0]).map(|cmd| cmd[1]), expected);
                assert!(table.command(max + 1, &[10, 0]).is_none());
            }
        }
    }
    #[test]
    fn duplicate_model_slots_do_not_depend_on_read_order_or_success() {
        let mut table = Table {
            stable: Some(42),
            ..Default::default()
        };
        let mut seen = BTreeSet::new();
        assert!(!table.collides(&mut seen, 42));
        assert!(!table.collides(&mut seen, 43));
        assert!(table.collides(&mut seen, 42));
        table.stable = None;
        seen.clear();
        assert!(!table.collides(&mut seen, 42));
        assert!(table.collides(&mut seen, 43));
    }
    #[test]
    fn direct_and_paired_keys_and_dynamic_denominator() {
        let mut r = [0; 65];
        r[1] = 2;
        r[3..5].copy_from_slice(&[7, 128]);
        r[7..10].copy_from_slice(&[1, 3, 4]);
        let read = |key: &str, data: &[u8]| {
            let cfg = engine::config(key);
            let f = &cfg.flows[0];
            let t = f.slot_table.as_ref()?;
            let mut slots = [0; 65];
            slots[1] = 2;
            slots[4] = 160;
            slots[7..11].copy_from_slice(&[1, 1, 0, 70]);
            if t.scan.is_some() {
                assert_eq!(t.children(&slots)?, [(1, 70)])
            }
            let d = f.execute(|_, q, _, accept| {
                let v = if q[4] == 160 { &slots[..] } else { data };
                accept(v).then(|| v.to_vec())
            })?;
            Some(t.identify(d, 70))
        };
        let direct = read("260D:0046", &r).unwrap();
        let radio = read("260D:0042", &r).unwrap();
        assert_eq!(direct.key, radio.key);
        assert_eq!(radio.percent, 75);
        assert!(radio.charging);
        r[8] = 5;
        assert!(read("260D:1131", &r).is_none());
        r[9] = 0;
        assert_eq!(read("260D:1131", &r).unwrap().percent, 5);
    }
}
