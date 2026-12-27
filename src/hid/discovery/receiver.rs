//! A VID/PID selects a protocol, not a physical receiver. A missing collection
//! must not turn a second copy of the same product into the sender or reader.
use super::{BTreeMap, DeviceInfo, HidApi, OnceLock, Ordering, Product, WATCHERS};

type Groups = BTreeMap<String, String>;

// A path can be present yet temporarily inaccessible. Even on the first scan
// without a previous descriptor, it must not prove a negative role test.
pub(super) fn unseen(
    paths: &super::Paths,
    entries: &BTreeMap<String, super::Entry>,
    missing: &BTreeMap<String, super::Unavailable>,
    groups: &Groups,
) -> Vec<(Product, Option<String>)> {
    if paths.len() == entries.len() {
        return Vec::new();
    }
    paths
        .iter()
        .filter(|p| !entries.contains_key(*p))
        .filter_map(|p| {
            let id = super::interface_product(&p.encode_utf16().take(26).collect::<Vec<_>>())
                .or_else(|| missing.get(p).map(|r| r.product))?;
            Some((id, groups.get(p).cloned()))
        })
        .collect()
}

pub(super) fn uncertain(
    id: Product,
    group: Option<&str>,
    unseen: &[(Product, Option<String>)],
) -> bool {
    unseen.iter().any(|(pair, other)| {
        *pair == id && !matches!((group, other.as_deref()), (Some(a), Some(b)) if a != b)
    })
}

pub(in crate::hid) struct Receiver<'a> {
    api: &'a HidApi,
    origin: &'a DeviceInfo,
    epoch: u64,
    unplug: u64,
    watching: bool,
    standalone: OnceLock<Groups>,
}

impl<'a> Receiver<'a> {
    pub(in crate::hid) fn new(api: &'a HidApi, origin: &'a DeviceInfo) -> Self {
        Self {
            api,
            origin,
            epoch: super::generation(),
            unplug: super::hotplug_revision(),
            watching: WATCHERS.load(Ordering::Acquire) != 0,
            standalone: OnceLock::new(),
        }
    }

    fn current(&self) -> bool {
        self.epoch == super::generation()
            && self.unplug == super::hotplug_revision()
            && self.watching == (WATCHERS.load(Ordering::Acquire) != 0)
    }

    fn snapshot(&self) -> Option<super::Arc<super::Inventory>> {
        super::current().filter(|i| std::ptr::eq(self.api, &*i.api))
    }

    // None is ambiguous. In particular, it cannot prove a keyboard is absent
    // for a flow that only accepts non-keyboards.
    pub(in crate::hid) fn relation(&self, other: &DeviceInfo) -> Option<bool> {
        let origin = self.origin;
        if (origin.vendor_id(), origin.product_id()) != (other.vendor_id(), other.product_id())
            || origin.release_number() != other.release_number()
            || origin.bus_type() as u32 != other.bus_type() as u32
        {
            return Some(false);
        }
        if !self.current() {
            return None;
        }
        if std::ptr::eq(origin, other) {
            if self.watching {
                self.snapshot()?;
            }
            return Some(true);
        }
        let a = origin.path().to_str().ok()?.to_ascii_lowercase();
        let b = other.path().to_str().ok()?.to_ascii_lowercase();
        let result = if self.watching {
            // Never let an old scan resolve its paths through a new inventory.
            let inventory = self.snapshot()?;
            let group = |path: &str, expected: &DeviceInfo| {
                let entry = inventory.entries.get(path)?;
                let info = self.api.device_list().nth(entry.index)?;
                std::ptr::eq(expected, info).then(|| entry.unit.split_once('@').map(|(_, s)| s))
            };
            related(&a, group(&a, origin)?, &b, group(&b, other)?)
        } else {
            // Standalone scans have no inventory. Read only SetupAPI metadata
            // and only on the first plausible peer, never a HID report.
            let groups = self.standalone.get_or_init(super::containers);
            related(
                &a,
                groups.get(&a).map(String::as_str),
                &b,
                groups.get(&b).map(String::as_str),
            )
        };
        self.current().then_some(result).flatten()
    }

    pub(in crate::hid) fn contains(&self, other: &DeviceInfo) -> bool {
        self.relation(other) == Some(true)
    }

    pub(in crate::hid) fn inputs(
        &self,
        relevant: impl Fn((u16, u16)) -> bool,
    ) -> Option<Vec<(u16, u16)>> {
        if self.watching {
            let inventory = self.snapshot()?;
            if !inventory.unseen.is_empty() {
                let path = self.origin.path().to_str().ok()?.to_ascii_lowercase();
                let group = inventory
                    .entries
                    .get(&path)?
                    .unit
                    .split_once('@')
                    .map(|(_, v)| v);
                if uncertain(
                    (self.origin.vendor_id(), self.origin.product_id()),
                    group,
                    &inventory.unseen,
                ) {
                    return None;
                }
            }
        }
        let mut inputs = Vec::new();
        for device in self.api.device_list() {
            let pair = (device.usage_page(), device.usage());
            if relevant(pair) && self.relation(device)? {
                inputs.push(pair);
            }
        }
        self.current().then_some(inputs)
    }
}

fn related(a: &str, left: Option<&str>, b: &str, right: Option<&str>) -> Option<bool> {
    match (left, right) {
        (Some(x), Some(y)) => return Some(x == y),
        (None, None) => {}
        _ => return None,
    }
    // Without a container only sibling collections of the very same HID
    // instance may be joined. Never infer a link between different USB paths.
    let collection = |path: &str| {
        let mut fields = path.split('#');
        let (_, number) = fields.nth(1)?.rsplit_once("&col")?;
        let (instance, index) = fields.next()?.rsplit_once('&')?;
        if instance.is_empty()
            || number.len() != 2
            || index.len() != 4
            || !number
                .bytes()
                .chain(index.bytes())
                .all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        Some((
            crate::hid::special::receiver_key(path)?,
            u8::from_str_radix(number, 16).ok()?,
        ))
    };
    let (one, i) = collection(a)?;
    let (two, j) = collection(b)?;
    (one == two && i != j).then_some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "hid#vid_1234&pid_abcd&mi_02&col01#8&abc&0&0001#x";
    const B: &str = "hid#vid_1234&pid_abcd&mi_02&col02#8&abc&0&0002#x";

    #[test]
    #[ignore = "metadata only, requires a stable Windows HID inventory"]
    fn attached_collection_routing_reuses_the_inventory_without_device_io() {
        use crate::hid::{access, discovery};
        let _watch = discovery::watch_inventory();
        let api = discovery::api().unwrap();
        let count = || {
            api.device_list()
                .map(|d| {
                    serde_json::to_value(access::counters((d.vendor_id(), d.product_id()))).unwrap()
                })
                .collect::<Vec<_>>()
        };
        let before = count();
        let inventory = discovery::current().unwrap();
        assert!(!inventory.entries.is_empty());
        let mut matched = 0;
        let mut checked = 0;
        for origin in api.device_list() {
            let unit = discovery::unit(origin);
            let receiver = Receiver::new(&api, origin);
            assert!(receiver.contains(origin));
            for other in api.device_list() {
                let peer = discovery::unit(other);
                if !unit.contains('@') || !peer.contains('@') {
                    continue;
                }
                let expected = unit == peer
                    && origin.release_number() == other.release_number()
                    && origin.bus_type() as u32 == other.bus_type() as u32;
                assert_eq!(receiver.contains(other), expected);
                checked += 1;
                matched += usize::from(expected && !std::ptr::eq(origin, other));
            }
            assert!(receiver.standalone.get().is_none());
        }
        assert_eq!(before, count());
        assert!(discovery::current().is_some_and(|v| super::super::Arc::ptr_eq(&inventory, &v)));
        println!(
            "collections={} comparisons={checked} sibling_pairs={matched}",
            before.len()
        );
    }

    #[test]
    fn unenumerated_collections_can_only_veto_their_own_product_and_container() {
        let p = r"\\?\hid#vid_1234&pid_abcd&mi_03#8&1&0&0001#x".to_owned();
        let paths = super::super::Paths::from([p.clone()]);
        let empty = BTreeMap::new();
        let id = (0x1234, 0xabcd);
        let one = unseen(
            &paths,
            &empty,
            &BTreeMap::new(),
            &Groups::from([(p, "one".into())]),
        );
        assert!(uncertain(id, Some("one"), &one));
        assert!(uncertain(id, None, &one));
        assert!(!uncertain(id, Some("two"), &one));
        assert!(!uncertain((id.0, 0x1234), Some("one"), &one));
        let unknown = unseen(&paths, &empty, &BTreeMap::new(), &Groups::new());
        assert!(uncertain(id, Some("two"), &unknown));
    }

    #[test]
    fn known_containers_override_an_apparent_path_match() {
        assert_eq!(related(A, Some("a"), B, Some("b")), Some(false));
        assert_eq!(related(A, Some("a"), B, None), None);
        assert_eq!(related(A, None, B, Some("b")), None);
        let other = B.replace("mi_02", "mi_03").replace("abc&", "123&");
        assert_eq!(related(A, Some("a"), &other, Some("a")), Some(true));
        assert_eq!(related(A, Some("a"), &other, Some("b")), Some(false));
    }

    #[test]
    fn fallback_needs_distinct_collections_on_one_identifiable_interface() {
        assert_eq!(related(A, None, B, None), Some(true));
        for unknown in [
            B.replace("mi_02", "mi_03"),
            B.replace("abc&", "123&"),
            B.replace("col02", "col01"),
            B.replace("&col02", ""),
            B.replace("col02", "colzz"),
            B.replace("0002#", "0002ff#"),
            "hid#vid_1234&pid_abcd#8&abc&0&0002#x".into(),
        ] {
            assert_eq!(related(A, None, &unknown, None), None, "{unknown}");
        }
    }
}
