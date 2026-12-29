//! Evidence from the existing Bluetooth PnP enumeration. No new handles or queries.
//! Container IDs can change on re-pair. Names alone never identify a peripheral.
use super::bluetooth::Group;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Inventory {
    // A present container can veto a link even if it has no battery or
    // its address is ambiguous. Never use a raw address as the device key.
    entries: BTreeMap<String, Option<String>>,
}

impl Inventory {
    pub(crate) fn present(&self, key: &str) -> bool {
        crate::idle::container(key).is_some_and(|id| self.entries.contains_key(&id))
    }

    pub(crate) fn unique(&self, key: &str) -> Option<&str> {
        self.entries.get(&crate::idle::container(key)?)?.as_deref()
    }

    pub(crate) fn from_peers<'a>(peers: impl Iterator<Item = (&'a str, &'a [u64])>) -> Self {
        let mut entries = BTreeMap::new();
        let mut observed = std::collections::BTreeSet::new();
        let mut shared = std::collections::BTreeSet::new();
        for (id, addresses) in peers {
            // A multi-radio container can veto a match of either radio.
            for address in addresses
                .iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
            {
                if !observed.insert(address) {
                    shared.insert(address);
                }
            }
            if !super::pnp::peripheral_container(id) {
                continue;
            }
            let token = addresses
                .first()
                .copied()
                .filter(|a| (1..0xffff_ffff_ffff).contains(a) && addresses.iter().all(|v| v == a));
            entries.insert(id.to_ascii_uppercase(), token);
        }
        let entries = entries
            .into_iter()
            .map(|(id, value)| {
                let mark = value.filter(|a| !shared.contains(a)).map(|a| {
                    let digest = Sha256::new()
                        .chain_update(b"BatteryHub/local-peer/1")
                        .chain_update(a.to_le_bytes())
                        .finalize();
                    format!("{digest:x}")
                });
                (id, mark)
            })
            .collect();
        Self { entries }
    }
}

static INVENTORY: Mutex<Option<Arc<Inventory>>> = Mutex::new(None);

pub(super) fn collect(groups: &BTreeMap<String, Group>) -> Inventory {
    Inventory::from_peers(
        groups
            .iter()
            .map(|(id, g)| (id.as_str(), g.addresses.as_slice())),
    )
}
pub(super) fn publish(next: Inventory) {
    let mut snapshot = INVENTORY.lock().unwrap_or_else(|e| e.into_inner());
    if snapshot.as_deref() != Some(&next) {
        *snapshot = Some(Arc::new(next));
    }
}

pub(crate) fn latest() -> Option<Arc<Inventory>> {
    INVENTORY.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
