//! A power connection is evidence of a cable, not a new battery sample.
//! A cached measurement can follow a source change only across a common,
//! uninterrupted physical endpoint with the same rule.
use super::{Device, DeviceInfo, Flow, HidApi, RetainedLevel, lengths};
use crate::hid::{CABLE, WIRELESS, blocked, custom, discovery, identity};
use std::{collections::BTreeMap, sync::Mutex};

type Key = (u16, u16, u16, String);
static LAST: Mutex<BTreeMap<Key, Receipt>> = Mutex::new(BTreeMap::new());

struct Receipt {
    receiver: Option<String>,
    cable: Option<String>,
    revision: u64,
    flow: Flow,
    level: RetainedLevel,
    ttl: u16,
}

impl Receipt {
    fn retain(&mut self, revision: u64, present: &impl Fn(&String) -> bool) -> bool {
        if self.revision != revision
            || self.level.received.elapsed().as_secs() >= u64::from(self.ttl)
            || self.cable.as_ref().is_some_and(|c| !present(c))
        {
            return false;
        }
        self.receiver.take_if(|r| !present(r));
        self.receiver.is_some() || self.cable.is_some()
    }

    fn follows(&self, rx: Option<&str>, cable: &str, flow: &Flow, revision: u64) -> bool {
        if self.revision != revision || &self.flow != flow {
            return false;
        }
        // Never transfer a sample to a different receiver, even on the same cable.
        if let Some(rx) = rx
            && self.receiver.as_deref() != Some(rx)
        {
            return false;
        }
        match self.cable.as_deref() {
            Some(previous) => previous == cable,
            None => rx.is_some(),
        }
    }
}

pub(super) fn sync(present: &impl Fn(&String) -> bool) {
    if let Ok(mut last) = LAST.lock() {
        let revision = custom::native::revision();
        last.retain(|_, v| v.retain(revision, present));
    }
}

pub(super) fn run(
    api: &HidApi,
    info: &DeviceInfo,
    flow: &Flow,
    [rx, tx, iface, page, usage, i, o, ttl]: [u16; 8],
) -> Option<Device> {
    let vid = info.vendor_id();
    let pid = info.product_id();
    if rx == tx || (pid != rx && pid != tx) {
        return None;
    }
    let revision = custom::native::revision();
    let radio_attached = discovery::Attachment::capture((vid, rx));
    let wire_attached = discovery::Attachment::capture((vid, tx));
    let mut radios = api.device_list().filter(|c| {
        c.vendor_id() == vid
            && c.product_id() == rx
            && c.interface_number() == i32::from(iface)
            && c.usage_page() == page
            && c.usage() == usage
            && !blocked(c)
            && lengths(c).is_some_and(|v| (v.0, v.1) == (i, o))
    });
    let receiver = radios.next();
    let mut cables = api
        .device_list()
        .filter(|c| c.vendor_id() == vid && c.product_id() == tx && !blocked(c));
    let cable = cables.next();
    if receiver.or(cable)?.path() != info.path() {
        return None;
    }

    // A composite peripheral can expose several sibling collections. Only
    // treat distinct paths as one cable if Windows supplies the same unit.
    let ambiguous = receiver.is_some_and(|r| radios.any(|v| v.path() != r.path()))
        || cable.is_some_and(|c| {
            let unit = discovery::unit(c);
            cables.any(|v| {
                v.path() != c.path() && (!unit.contains('@') || discovery::unit(v) != unit)
            })
        });
    let key = (
        vid,
        rx,
        tx,
        custom::native::device_key((vid, pid), &flow.key).into_owned(),
    );
    let cable = cable.filter(|_| !ambiguous).map(identity::cache_key);
    let fresh = receiver.and_then(|c| {
        let dev = crate::hid::access::open(c, api).ok()?;
        flow.execute(|s, q, a, test| s.transfer(&dev, q, 0, a, test))
    });
    if !radio_attached.current()
        || !wire_attached.current()
        || revision != custom::native::revision()
    {
        return None;
    }
    let missing = fresh.is_none();
    let mut d = fresh.unwrap_or_else(|| Device {
        key: flow.key.clone(),
        name: flow.name.clone(),
        kind: flow.kind.clone(),
        via: WIRELESS.into(),
        connected: false,
        grace_sec: flow.grace.unwrap_or(60),
        ..Device::default()
    });
    let receiver = receiver.map(identity::cache_key);
    if let Ok(mut last) = LAST.lock() {
        if ambiguous || ttl == 0 {
            last.remove(&key);
        } else if !missing {
            if d.live() && !d.replayed && d.key == flow.key {
                last.insert(
                    key,
                    Receipt {
                        receiver,
                        cable: cable.clone(),
                        revision,
                        flow: flow.clone(),
                        level: RetainedLevel::new(d.percent),
                        ttl,
                    },
                );
            } else {
                last.remove(&key);
            }
        } else if let Some(c) = cable.as_ref()
            && let Some(prior) = last.get_mut(&key)
        {
            if prior.follows(receiver.as_deref(), c, flow, revision) {
                prior.cable = Some(c.clone());
                d.connected = true;
                prior.level.restore(&mut d, ttl.into());
            } else {
                last.remove(&key);
            }
        }
    }
    if cable.is_some() {
        d.via = CABLE.into();
        d.connected = true;
        d.charging = d.percent != 100 && !d.full;
    }
    Some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gauge() -> Receipt {
        Receipt {
            receiver: Some("rx".into()),
            cable: None,
            revision: 2,
            flow: crate::hid::engine::BASE
                .configs
                .load("2F0E:0203")
                .unwrap()
                .flows[0]
                .clone(),
            level: RetainedLevel::new(54),
            ttl: 900,
        }
    }

    #[test]
    fn transfer_needs_a_continuous_endpoint_and_unchanged_rule() {
        let mut receipt = gauge();
        let original = receipt.flow.clone();
        assert!(receipt.follows(Some("rx"), "tx", &original, 2));
        assert!(!receipt.follows(None, "tx", &original, 2));
        assert!(!receipt.follows(Some("rx2"), "tx", &original, 2));
        assert!(!receipt.follows(Some("rx"), "tx", &original, 3));
        let mut edited = original.clone();
        edited.steps[0].request[1] ^= 1;
        assert!(!receipt.follows(Some("rx"), "tx", &edited, 2));
        receipt.cable = Some("tx".into());
        assert!(!receipt.follows(Some("rx"), "other-tx", &original, 2));
        assert!(!receipt.follows(Some("rx2"), "tx", &original, 2));
        assert!(receipt.retain(2, &|key| key == "tx"));
        assert!(receipt.follows(None, "tx", &original, 2));
        assert!(!receipt.follows(Some("rx"), "tx", &original, 2));
        assert!(!receipt.retain(2, &|_| false));
    }

    #[test]
    fn unplug_rule_change_and_expiry_revoke_power_only_replay() {
        assert!(!gauge().retain(2, &|_| false));
        assert!(!gauge().retain(3, &|_| true));
        let mut receipt = gauge();
        receipt.cable = Some("wire".into());
        assert!(!receipt.retain(2, &|path| path == "rx"));
        receipt.level.received -= std::time::Duration::from_secs(900);
        assert!(!receipt.retain(2, &|_| true));
    }
}
