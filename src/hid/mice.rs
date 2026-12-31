//! Several mouse brands share their supplier's protocol. Match products and
//! report layouts explicitly, since other products reuse these vendor IDs.
#[cfg(test)]
use super::Reading;
use super::{Device, DeviceInfo, HidApi, HidDevice, lengths, query, read_until};
use crate::hid::traffic::{self, MonitorIo as _, Stage};
use std::{collections::BTreeMap, sync::Mutex};
use std::{thread, time::Duration};

static TRACKED: Mutex<BTreeMap<ProductId, Device>> = Mutex::new(BTreeMap::new());
pub(super) fn track_disconnect(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    if let Ok(mut last) = TRACKED.lock() {
        last.retain(|&(vid, pid), device| {
            if !super::traffic::targeted((vid, pid))
                || super::absence(device) == super::Absence::Unavailable
                || api
                    .device_list()
                    .any(|c| c.vendor_id() == vid && c.product_id() == pid && !super::blocked(c))
            {
                return true;
            }
            if !super::ignored(vid, pid) {
                device.connected = false;
                device.radio_silent = false;
                device.asleep = false;
                device.charging = false;
                device.percent = -1;
                let _ = tx.send(device.clone());
            }
            false
        });
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize, PartialOrd, Ord,
)]
pub(super) enum Protocol {
    Compx,
    BitMouse,
    Holtek,
    DriverCore,
    Vaxee,
    Thunderobot,
}
#[cfg(test)]
use super::vgn;

struct Model {
    name: String,
    canonical: (u16, u16),
    wired: bool,
}

fn model(vid: u16, pid: u16) -> Option<Model> {
    let binding = super::models::lookup(vid, pid)?;
    let super::models::Driver::Mouse {
        protocol: _,
        canonical,
        wired,
    } = binding.driver
    else {
        return None;
    };
    Some(Model {
        name: binding.name.clone(),
        canonical,
        wired,
    })
}

pub(super) fn matched(vid: u16, pid: u16) -> bool {
    model(vid, pid).is_some()
}

#[cfg(test)]
fn compx_battery(r: &[u8]) -> Option<Reading> {
    super::engine::report((0x046a, 0x0330), "Compx").decode(r)
}

#[cfg(test)]
fn bit_request(command: u8, zero: bool, cable: bool) -> [u8; 8] {
    let mut q = [8, 0, 0x72, 2, 0, u8::from(!zero || !cable), command, 1];
    q[1] = if zero {
        0x7D
    } else {
        q[2..].iter().copied().fold(0u8, u8::wrapping_add)
    };
    q
}

#[cfg(test)]
fn driver_core_reading(r: &[u8], wired: bool) -> Option<Reading> {
    let w = super::engine::report((0x373e, 9), "Core");
    w.decode(r.strip_prefix(&[0]).unwrap_or(r))
        .filter(|v| v.percent > 0 || wired)
}

type ProductId = (u16, u16);
pub(super) fn remember(info: &DeviceInfo, d: &Device) {
    let id = (info.vendor_id(), info.product_id());
    if engine::config(&engine::key(id))
        .wireless
        .is_some_and(|w| w.track_disconnect == Some(true))
        && let Ok(mut last) = TRACKED.lock()
    {
        last.insert(id, d.clone().with_hid(info));
    }
}

// The same predicates are used for enumeration, request triage and live I/O.
use super::{
    engine,
    models::{Frame, Wire},
};
use serde::{Deserialize, Serialize};
type Sizes = (u16, u16, u16);
pub(super) type Tests = Vec<[u8; 4]>;
pub(super) fn matches_bytes(data: &[u8], tests: &Tests) -> bool {
    tests.iter().all(|&[i, lo, hi, mask]| {
        data.get(i as usize)
            .is_some_and(|v| (lo..=hi).contains(&(v & mask)))
    })
}
pub(super) fn valid_tests(tests: &Tests) -> bool {
    tests.len() <= 32 && tests.iter().all(|&[_, a, b, m]| a <= b && m != 0)
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Wireless {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discovery: Option<Discovery>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) slots: Option<super::shared::Slots>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) routes: Vec<Route>,
    #[serde(skip_serializing_if = "Option::is_none")]
    track_disconnect: Option<bool>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Discovery {
    pub(super) scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) vendor: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) excluded_vendors: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) excluded_products: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) layouts: Vec<Layout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) interval_sec: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) reject_charging: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) kind: Option<String>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Scope {
    Experimental,
    Group,
    Direct,
}
impl Discovery {
    pub(super) fn accepts(&self, (v, p): ProductId) -> bool {
        self.vendor.is_none_or(|n| n == v)
            && !self.excluded_vendors.contains(&v)
            && !self
                .excluded_products
                .contains(&(u32::from(v) << 16 | u32::from(p)))
    }
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Layout {
    #[serde(skip_serializing_if = "Option::is_none")]
    interface: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    usage: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min_page: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    except: Option<ProductId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sizes: Vec<[u16; 3]>,
}
impl Layout {
    pub(super) fn valid(&self) -> bool {
        self.interface.is_none_or(|i| (-1..=255).contains(&i))
            && self.sizes.len() <= 3
            && self.sizes.iter().all(|&[i, a, b]| i <= 2 && a <= b)
    }
    pub(super) fn accepts(&self, iface: i32, (page, usage): ProductId, (i, o, f): Sizes) -> bool {
        self.interface.is_none_or(|v| v == iface)
            && self.page.is_none_or(|v| v == page)
            && self.usage.is_none_or(|v| v == usage)
            && self.min_page.is_none_or(|v| v <= page)
            && self.except != Some((page, usage))
            && self.sizes.iter().all(|&[index, a, b]| {
                [i, o, f]
                    .get(index as usize)
                    .is_some_and(|v| (a..=b).contains(v))
            })
    }
    pub(super) fn accepts_info(&self, c: &DeviceInfo, sz: Sizes) -> bool {
        self.accepts(c.interface_number(), (c.usage_page(), c.usage()), sz)
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Route {
    pub report: String,
    pub layouts: Vec<Layout>,
    pub key: String,
    pub kind: String,
    pub via: String,
    pub grace_sec: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timeouts: Vec<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<Feature>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<super::vgn::Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<StreamPlan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing: Option<Pair>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Layout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sibling: Option<Layout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_name: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_if: Option<NameFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<NameFilter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_charging: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub infer_kind: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wired: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wired_except: Option<[u16; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature_send: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternate: Option<Vec<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strip_zero: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero: Option<Zero>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge_wired: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleep_unless: Option<Tests>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleep_invalid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_sleeping_charge: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unknown_invalid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_retry: Option<Tests>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<Tests>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ascii_name: Option<AsciiName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checksum: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude: Option<Vec<u16>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim_suffix: Option<Vec<String>>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct NameFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contains: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reject: Vec<String>,
}
impl NameFilter {
    pub(super) fn accepts(&self, name: &str) -> bool {
        let lower = name.trim().to_ascii_lowercase();
        self.exact
            .as_ref()
            .is_none_or(|v| v.eq_ignore_ascii_case(&lower))
            && (self.contains.is_empty()
                || self
                    .contains
                    .iter()
                    .any(|s| lower.contains(&s.to_ascii_lowercase())))
            && !self
                .reject
                .iter()
                .any(|s| lower.contains(&s.to_ascii_lowercase()))
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Feature {
    waits: Vec<u16>,
    attempts: u8,
    pad: bool,
    report_id: u8,
    reject_echo: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retry_ms: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stop_on_mismatch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    queue: Option<Queue>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Queue {
    request: Vec<u8>,
    delay_ms: u16,
    report_id: u8,
    drain: Vec<u8>,
    drain_ms: u16,
    frame: Frame,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StreamPlan {
    pub size: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub require_link: Option<bool>,
    pub period_ms: u16,
    pub fresh_ms: u16,
    pub wait_ms: u16,
    pub read_ms: u16,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Pair {
    request: Vec<u8>,
    timeout: u16,
    frame: Frame,
    prefix: String,
    names: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct AsciiName {
    when: Tests,
    start: u8,
    end: u8,
    prefix: String,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Zero {
    Minimum,
    Offline,
    Reject,
}
impl Wireless {
    // Discovery can target devices without an exact binding. Keep reviewed
    // collection and exclusion boundaries even when loading a local override.
    pub(crate) fn compatible(&self, base: &Self) -> bool {
        let discovery = match (&self.discovery, &base.discovery) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.scope == b.scope
                    && a.vendor == b.vendor
                    && b.excluded_products
                        .iter()
                        .all(|p| a.excluded_products.contains(p))
                    && b.excluded_vendors
                        .iter()
                        .all(|v| a.excluded_vendors.contains(v))
                    && a.layouts.iter().all(|l| b.layouts.contains(l))
            }
            _ => false,
        };
        let slots = match (&self.slots, &base.slots) {
            (None, None) => true,
            (Some(a), Some(b)) => a.compatible(b),
            _ => false,
        };
        discovery
            && slots
            && self.routes.len() == base.routes.len()
            && self.routes.iter().all(|a| {
                base.routes.iter().any(|b| {
                    a.report == b.report
                        && a.group == b.group
                        && a.sibling == b.sibling
                        && a.feature_send == b.feature_send
                        && a.layouts.iter().all(|l| b.layouts.contains(l))
                        && a.stream.as_ref().map(|s| s.size) == b.stream.as_ref().map(|s| s.size)
                        && a.link.as_ref().map(|l| l.request.len())
                            == b.link.as_ref().map(|l| l.request.len())
                        && a.pairing.as_ref().map(|p| p.request.len())
                            == b.pairing.as_ref().map(|p| p.request.len())
                        && a.feature.as_ref().map(|f| {
                            (
                                f.pad,
                                f.queue.as_ref().map(|q| (q.request.len(), q.drain.len())),
                            )
                        }) == b.feature.as_ref().map(|f| {
                            (
                                f.pad,
                                f.queue.as_ref().map(|q| (q.request.len(), q.drain.len())),
                            )
                        })
                        && a.alternate.as_ref().map(Vec::len) == b.alternate.as_ref().map(Vec::len)
                        && b.exclude
                            .iter()
                            .flatten()
                            .all(|pid| a.exclude.as_ref().is_some_and(|v| v.contains(pid)))
                })
            })
    }
    pub(crate) fn references(&self) -> Vec<&str> {
        self.routes
            .iter()
            .map(|r| r.report.as_str())
            .chain(self.slots.iter().map(|s| s.report.as_str()))
            .collect()
    }
    pub(crate) fn valid(&self) -> bool {
        self.routes.len() <= 8
            && self.routes.iter().all(Route::valid)
            && self.slots.as_ref().is_none_or(|s| s.valid())
            && self.discovery.as_ref().is_none_or(|d| {
                d.excluded_products.len() <= 1024
                    && d.excluded_vendors.len() <= 128
                    && d.layouts.len() <= 8
                    && d.layouts.iter().all(Layout::valid)
                    && match d.scope {
                        Scope::Experimental => !d.layouts.is_empty() && d.kind.is_some(),
                        Scope::Group | Scope::Direct => {
                            d.vendor.is_some_and(|v| v > 0 && v < 65535) && !self.routes.is_empty()
                        }
                    }
            })
    }
}

impl Route {
    fn valid(&self) -> bool {
        !self.report.is_empty()
            && self.report.len() <= 64
            && (1..=8).contains(&self.layouts.len())
            && self
                .layouts
                .iter()
                .chain(&self.priority)
                .chain(&self.sibling)
                .all(Layout::valid)
            && [&self.key, &self.kind, &self.via]
                .iter()
                .all(|s| !s.is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
            && self.grace_sec <= 86400
            && self.timeouts.len() <= 4
            && self.timeouts.iter().all(|t| (1..=5000).contains(t))
            && self
                .alternate
                .as_ref()
                .is_none_or(|r| (1..=1024).contains(&r.len()))
            && self.stream.as_ref().is_none_or(|s| {
                (1..=1024).contains(&s.size)
                    && s.period_ms >= 500
                    && s.fresh_ms > 0
                    && (10..=1000).contains(&s.read_ms)
                    && s.wait_ms > 0
            })
            && self.pairing.as_ref().is_none_or(|p| {
                p.frame.valid()
                    && (1..=1024).contains(&p.request.len())
                    && (1..=5000).contains(&p.timeout)
                    && p.names
                        .keys()
                        .all(|k| k.parse::<u8>().is_ok_and(|n| n.to_string() == *k))
                    && p.names
                        .values()
                        .all(|s| s.len() <= 128 && !s.chars().any(char::is_control))
            })
            && self.link.as_ref().is_none_or(|l| l.valid())
            && self
                .online
                .iter()
                .chain(&self.sleep_unless)
                .chain(&self.wake_retry)
                .all(valid_tests)
            && self
                .ascii_name
                .as_ref()
                .is_none_or(|a| a.start < a.end && valid_tests(&a.when))
            && self.checksum.is_none_or(|[a, b, _]| a < b)
            && self
                .feature
                .as_ref()
                .map_or(!self.timeouts.is_empty(), |f| {
                    (1..=8).contains(&f.waits.len())
                        && (1..=4).contains(&f.attempts)
                        && f.retry_ms.unwrap_or(0) <= 2000
                        && f.waits.iter().copied().map(u32::from).sum::<u32>()
                            * u32::from(f.attempts)
                            <= 8000
                        && f.queue.as_ref().is_none_or(|q| {
                            q.frame.valid()
                                && (1..=1024).contains(&q.request.len())
                                && (1..=1024).contains(&q.drain.len())
                                && q.delay_ms <= 2000
                                && q.drain_ms <= 2000
                        })
                })
    }
    pub(super) fn accepts(&self, iface: i32, usage: ProductId, sz: Sizes) -> bool {
        self.layouts.iter().any(|l| l.accepts(iface, usage, sz))
    }
    fn data<'a>(&self, r: &'a [u8]) -> Option<&'a [u8]> {
        if r.len() < usize::from(self.min_size.unwrap_or_default()) {
            return None;
        }
        let data = if self.strip_zero == Some(true) {
            r.strip_prefix(&[0]).unwrap_or(r)
        } else {
            r
        };
        data.get(usize::from(self.skip.unwrap_or_default())..)
    }
    pub(super) fn has_charge_signal(&self, w: &Wire, raw: &[u8]) -> bool {
        self.data(raw)
            .and_then(|data| w.frames.iter().find(|f| f.accepts(data)))
            .is_some_and(|f| f.has_charging())
    }
    pub(super) fn decode(&self, w: &Wire, raw: &[u8], wired: bool) -> Option<Device> {
        let data = self.data(raw)?;
        if let Some([a, b, i]) = self.checksum {
            let sum = data
                .get(a as usize..b as usize)?
                .iter()
                .copied()
                .fold(0u8, u8::wrapping_add);
            if sum != *data.get(i as usize)? {
                return None;
            }
        }
        let frame = w.frames.iter().find(|f| f.accepts(data))?;
        let raw = frame.raw(data)?;
        let charging = frame.charging(data) || wired && self.charge_wired == Some(true);
        let asleep = self
            .sleep_unless
            .as_ref()
            .is_some_and(|t| !matches_bytes(data, t))
            || self.sleep_invalid == Some(true) && raw > 100;
        if !asleep && raw > 100 && self.unknown_invalid != Some(true) {
            return None;
        }
        let mut d = Device {
            charging: charging && (!asleep || self.ignore_sleeping_charge != Some(true)),
            asleep,
            low_signal: !asleep && frame.low(data),
            full_signal: frame.full(data).is_some(),
            full: !asleep && frame.full(data) == Some(true),
            millivolts: frame.voltage(data)?.into(),
            ..Device::default()
        };
        if !asleep && raw <= 100 {
            d.percent = raw.into();
            if raw == 0 {
                match self.zero {
                    Some(Zero::Minimum) => d.percent = 1,
                    Some(Zero::Offline) => {
                        d.connected = wired;
                        d.percent = -1;
                    }
                    Some(Zero::Reject) if !wired => return None,
                    _ => {}
                }
            }
        }
        if self
            .online
            .as_ref()
            .is_some_and(|t| !matches_bytes(data, t))
        {
            d.connected = false;
            d.percent = -1;
        }
        if let Some(a) = &self.ascii_name
            && matches_bytes(data, &a.when)
            && let Some(s) = data.get(a.start as usize..a.end as usize)
            && s.iter().all(|b| matches!(b, 32..=126))
        {
            d.name = format!("{}{}", a.prefix, std::str::from_utf8(s).ok()?);
        }
        Some(d)
    }
    fn read_feature(
        &self,
        d: &HidDevice,
        f: &Feature,
        w: &Wire,
        size: u16,
        wired: bool,
    ) -> Option<Device> {
        let len = usize::from(size);
        if !(1..=4096).contains(&len) {
            return None;
        }
        let mut request = w.request.clone();
        if f.pad {
            if request.len() > len {
                return None;
            }
            request.resize(len, 0);
        }
        let mut buf = vec![0; len];
        for attempt in 0..f.attempts {
            super::traffic::check_deadline()?;
            if super::traffic::attempt(attempt > 0, || d.monitor_set(&request)).is_err() {
                if f.stop_on_mismatch == Some(true) {
                    return None;
                }
                continue;
            }
            for &wait in &f.waits {
                super::traffic::wait_for_retry(wait.into())?;
                buf.fill(0);
                buf[0] = f.report_id;
                let Ok(n) = d.monitor_get(&mut buf) else {
                    if f.stop_on_mismatch == Some(true) {
                        return None;
                    }
                    break;
                };
                let r = buf.get(..n)?;
                if f.reject_echo && r.starts_with(&request[..request.len().min(n)]) {
                    continue;
                }
                let Some(dev) = self.decode(w, r, wired) else {
                    if f.stop_on_mismatch == Some(true) {
                        return None;
                    }
                    continue;
                };
                if attempt + 1 < f.attempts
                    && self
                        .wake_retry
                        .as_ref()
                        .is_some_and(|t| self.data(r).is_some_and(|bytes| matches_bytes(bytes, t)))
                {
                    super::traffic::wait_for_retry(f.retry_ms.unwrap_or_default().into())?;
                    break;
                }
                return Some(dev);
            }
        }
        let q = f.queue.as_ref()?;
        super::traffic::check_deadline()?;
        d.monitor_set(&q.request).ok()?;
        thread::sleep(Duration::from_millis(q.delay_ms.into()));
        buf.fill(0);
        buf[0] = q.report_id;
        let n = d.monitor_get(&mut buf).ok()?;
        let r = buf.get(..n)?;
        if r.first() != Some(&q.report_id) || r.len() <= q.frame.percent as usize {
            return None;
        }
        // Always drain, even when the returned gauge failed to decode. The
        // cleanup write is a different command with no expected reply.
        let v = q.frame.decode(r);
        if v.is_some() {
            traffic::stage_reply();
        }
        let _cleanup = traffic::stage(Stage::Other);
        let _ = d.monitor_set(&q.drain);
        thread::sleep(Duration::from_millis(q.drain_ms.into()));
        Some(v?.device(String::new(), "", &self.kind, wired))
    }
    fn read(
        &self,
        d: &HidDevice,
        w: &Wire,
        size: u16,
        wired: bool,
        timeout: Option<u16>,
        resting: impl Fn() -> bool,
    ) -> Option<Device> {
        let link = self.link.as_ref().map(|l| l.probe(d, resting));
        if let Some(status) = link
            && !status.allows_battery()
        {
            return self.link.as_ref()?.status(status);
        }
        super::traffic::check_deadline()?;
        let _stage = traffic::stage(Stage::Measurement);
        let result = if let Some(f) = &self.feature {
            self.read_feature(d, f, w, size, wired)
        } else {
            let mut first_sent = false;
            self.timeouts.iter().enumerate().find_map(|(i, t)| {
                let req = if i > 0 {
                    self.alternate.as_ref().unwrap_or(&w.request)
                } else {
                    &w.request
                };
                let timeout = timeout.unwrap_or(*t).into();
                let decode = |r: &[u8]| self.decode(w, r, wired);
                let first_retry = i == 1 && first_sent;
                let mut send = |wait| {
                    super::traffic::check_deadline()?;
                    super::traffic::attempt(i > 0, || {
                        if self.feature_send == Some(true) {
                            d.monitor_set(req).ok()?;
                        } else {
                            super::meter::active();
                            d.monitor_write(req).ok()?;
                        }
                        first_sent |= i == 0;
                        read_until(d, wait, decode)
                    })
                };
                if i > 0 && (i > 1 || req == &w.request) {
                    super::endpoints::retry_window(
                        timeout,
                        first_retry,
                        |ms| super::listen_until(d, ms, decode, false),
                        send,
                    )
                } else {
                    send(timeout)
                }
            })
        };
        if result.is_some() {
            traffic::stage_reply();
        }
        if link.is_some() {
            crate::trace(if result.as_ref().is_some_and(Device::live) {
                "receiver battery=live"
            } else {
                "receiver battery=no-valid-report"
            });
        }
        result.or_else(|| self.link.as_ref()?.status(link?))
    }
    // The listener and foreground inventory must agree before either one
    // publishes a reading. A copied rule may still name the original key.
    pub(super) fn device_key(&self, pair: ProductId, canonical: ProductId) -> String {
        if self.key.contains(':') {
            super::custom::native::device_key(pair, &self.key).into_owned()
        } else {
            let key = format!("{}:{}", self.key, engine::key(canonical));
            super::custom::native::device_key(pair, &key).into_owned()
        }
    }

    fn run(
        &self,
        api: &HidApi,
        info: &DeviceInfo,
        sz: Sizes,
        id: &str,
        timeout: Option<u16>,
        binding: (Option<&Model>, &str),
    ) -> Option<Device> {
        let (model, default) = binding;
        let product = super::product(info, "");
        if self.names.as_ref().is_some_and(|n| !n.accepts(&product)) {
            return None;
        }
        let pair = (info.vendor_id(), info.product_id());
        let wired = self
            .wired
            .or_else(|| model.map(|m| m.wired))
            .unwrap_or_else(|| {
                self.wired_except
                    .is_some_and(|[mask, v]| pair.1 & mask != v)
            });
        let wire = engine::report_by_id(id, &self.report)?;
        let canonical = model.map_or(pair, |m| m.canonical);
        let scoped = self.device_key(pair, canonical);
        let recent = (!wired && self.feature.is_none() && self.feature_send != Some(true))
            .then(|| super::power::recent(info, self, &wire, id, &scoped))
            .flatten();
        let _batch = super::traffic::begin(info, 0, None, Some(id));
        if recent.is_none() && !super::traffic::reserve() {
            return None;
        }
        let shared = recent.is_some();
        let scan = if shared {
            None
        } else {
            super::power::begin(info, self, &wire)
        };
        let reusable = self.feature.is_none()
            && self.feature_send != Some(true)
            && self.pairing.is_none()
            && !wire.request.is_empty();
        let mut paired = None;
        let response = recent.or_else(|| {
            super::session::transaction(info, api, reusable, |d| {
                let result = self.read(d, &wire, sz.2, wired, timeout, || {
                    !wired && scan.as_ref().is_some_and(|s| s.resting(pair, &scoped, id))
                })?;
                if !super::traffic::denied()
                    && let Some(p) = &self.pairing
                {
                    paired = p.identify(d, info, &result);
                }
                Some(result)
            })
        });
        if super::traffic::denied() {
            return None;
        }
        let Some(mut s) = response else {
            super::meter::result(info, 0, None);
            return None;
        };
        s.key = scoped;
        let mut product = product.as_str();
        if let Some(suffixes) = &self.trim_suffix {
            for suffix in suffixes {
                product = product
                    .strip_suffix(suffix)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(product)
            }
        }
        if s.name.is_empty() {
            s.name = if !product.is_empty()
                && (self.product_name == Some(true)
                    || self.product_if.as_ref().is_some_and(|f| f.accepts(product)))
            {
                product.into()
            } else {
                self.name.as_deref().unwrap_or(default).into()
            };
        }
        if let (Some(p), Some(name)) = (&self.pairing, paired) {
            let key = format!("{}:{}", p.prefix, super::opaque(name.as_bytes()));
            s.key = super::custom::native::device_key(pair, &key).into_owned();
            s.name = name;
        }
        s.kind = self.kind.clone();
        s.via = if s.charging && self.via_charging.is_some() {
            self.via_charging.clone()?
        } else if self.wired_except.is_some() && wired {
            super::CABLE.into()
        } else {
            self.via.clone()
        };
        s.grace_sec = self.grace_sec;
        if id.starts_with("auto:") {
            s.library_id = Some(id.into())
        }
        if let Some(scan) = scan {
            scan.identify(&s, id);
        }
        if shared {
            // The listener already counted this report and any physical writes.
            crate::energy::observe(&s.key, crate::energy::Event::Skipped);
        } else {
            super::meter::result(info, 0, Some(&s));
        }
        Some(s)
    }
}
#[derive(Default)]
struct PairState {
    model: Option<u8>,
    silent: bool,
    unlinked: bool,
}

static KNOWN: super::attached::Attached<PairState> = super::attached::Attached::new();

pub(super) fn sync_receivers(present: &impl Fn(&String) -> bool) {
    KNOWN.sync(present);
}

impl PairState {
    fn identify(
        &mut self,
        status: &Device,
        read: impl FnOnce() -> Option<Option<u8>>,
    ) -> Option<u8> {
        if !status.connected {
            // Keep the old identity on the offline row. Only a new positive
            // link, not an ambiguous timeout, may re-arm an unanswered probe.
            self.unlinked |= !status.no_response;
            return self.model;
        }
        if status.asleep || status.no_response {
            return self.model;
        }
        if self.unlinked {
            *self = Self::default();
        }
        if !self.silent {
            match read() {
                Some(model) => self.model = model,
                None => self.silent = true,
            }
        }
        self.model
    }
}

impl Pair {
    fn identify(&self, d: &HidDevice, info: &DeviceInfo, status: &Device) -> Option<String> {
        let state = KNOWN.get(super::identity::cache_key(info));
        let model = state.lock().ok()?.identify(status, || {
            let _stage = traffic::stage(Stage::Other);
            query(d, &self.request, self.timeout.into(), |r| {
                self.frame.accepts(r).then(|| self.frame.raw(r))
            })
            .inspect(|value| {
                if value.is_some() {
                    traffic::stage_reply();
                }
            })
        })?;
        self.names.get(&model.to_string()).cloned()
    }
}
pub(super) fn discovery(id: ProductId, scope: Scope) -> Option<String> {
    if matches!(id.1, 0 | 65535) {
        return None;
    }
    let snapshot = engine::snapshot();
    snapshot
        .discovery
        .iter()
        .find(|key| {
            let Some(d) = snapshot.configs[*key]
                .wireless
                .as_ref()
                .and_then(|w| w.discovery.as_ref())
            else {
                return false;
            };
            d.scope == scope
                && d.vendor == Some(id.0)
                && !super::custom::native::deleted(key)
                && engine::config(key).wireless.is_some_and(|w| {
                    w.discovery
                        .is_some_and(|d| d.scope == scope && d.accepts(id))
                })
        })
        .cloned()
}
pub(super) fn single(api: &HidApi, info: &DeviceInfo, id: &str, default: &str) -> Option<Device> {
    let snapshot = engine::snapshot();
    if !snapshot
        .configs
        .get(id)?
        .wireless
        .as_ref()?
        .routes
        .iter()
        .any(|r| r.group != Some(true))
    {
        return None;
    }
    let sz = lengths(info)?;
    let cfg = engine::config(id);
    let m = model(info.vendor_id(), info.product_id());
    let r = cfg.wireless.as_ref()?.routes.iter().find(|r| {
        r.group != Some(true)
            && r.layouts.iter().any(|l| l.accepts_info(info, sz))
            && r.names
                .as_ref()
                .is_none_or(|n| n.accepts(&super::product(info, "")))
    })?;
    r.run(api, info, sz, id, cfg.timeout_ms, (m.as_ref(), default))
}
fn group_rule(id: ProductId, exp: bool) -> Option<String> {
    if matches!(id.1, 0 | 65535) {
        return None;
    }
    let key = engine::key(id);
    if let Some(c) = engine::snapshot().configs.get(&key) {
        return c
            .wireless
            .as_ref()
            .is_some_and(|w| w.routes.iter().any(|r| r.group == Some(true)))
            .then_some(key);
    }
    if !exp {
        return None;
    }
    let name = discovery(id, Scope::Group)?;
    (!super::matched(id.0, id.1)).then_some(name)
}
pub(super) fn family_candidate(vid: u16, pid: u16) -> bool {
    group_rule(
        (vid, pid),
        super::safety::EXPERIMENTAL.load(std::sync::atomic::Ordering::Acquire),
    )
    .is_some()
}
type Collection<'a> = (&'a DeviceInfo, Sizes);
fn family_device(
    api: &HidApi,
    id: ProductId,
    all: &mut [Collection<'_>],
) -> Option<(Device, bool)> {
    let key = group_rule(
        id,
        super::safety::EXPERIMENTAL.load(std::sync::atomic::Ordering::Acquire),
    )?;
    let cfg = engine::config(&key);
    let known = model(id.0, id.1);
    for r in &cfg.wireless.as_ref()?.routes {
        if r.group != Some(true)
            || r.exclude.as_ref().is_some_and(|p| p.contains(&id.1))
            || r.sibling
                .as_ref()
                .is_some_and(|l| !all.iter().any(|(c, sz)| l.accepts_info(c, *sz)))
        {
            continue;
        }
        if let Some(priority) = &r.priority {
            all.sort_by_key(|(c, sz)| !priority.accepts_info(c, *sz));
        }
        for &(info, sz) in all.iter() {
            if !r.layouts.iter().any(|l| l.accepts_info(info, sz)) {
                continue;
            }
            let probe = if key != engine::key(id) {
                let Some(guard) = super::access::Probe::start(info, &key) else {
                    continue;
                };
                Some(guard)
            } else {
                None
            };
            let Some(mut s) = r.run(
                api,
                info,
                sz,
                &key,
                cfg.timeout_ms,
                (known.as_ref(), known.as_ref().map_or("", |m| &m.name)),
            ) else {
                continue;
            };
            if let Some(guard) = probe {
                guard.success();
            }
            if r.infer_kind == Some(true) {
                let count = |u| {
                    all.iter()
                        .filter(|(c, _)| (c.usage_page(), c.usage()) == (1, u))
                        .count()
                };
                if s.name.to_ascii_lowercase().contains("keyboard")
                    || count(6) >= 2
                    || count(2) == 0 && count(6) == 1
                {
                    s.kind = "keyboard".into()
                }
            }
            super::safety::detected(id.0, id.1);
            return Some((s.with_hid(info), r.merge == Some(true)));
        }
    }
    None
}

type FamilyMap = BTreeMap<String, Device>;
fn keep_receiver_replies(off: &mut FamilyMap) {
    // A verified negative link reply is current evidence from a USB endpoint.
    // Do not discard it when all radios in this scan are quiet. Never invent
    // a row for an absent receiver from the previous inventory.
    off.retain(|_, row| row.radio_silent && !row.connected && !row.replayed);
}
fn hide_silent(live: &FamilyMap, off: &mut FamilyMap, last: &mut FamilyMap) {
    // A partial check of one receiver says nothing about other receivers.
    // Preserve the previous inventory and emit only evidence from this pass.
    if super::traffic::focused() {
        keep_receiver_replies(off);
        off.retain(|key, _| !live.contains_key(key));
        return;
    }
    if live.is_empty() {
        keep_receiver_replies(off);
        return;
    }
    for (key, s) in last.iter() {
        if super::absence(s) == super::Absence::Unavailable {
            continue;
        }
        off.entry(key.clone()).or_insert_with(|| s.clone());
    }
    off.retain(|key, _| !live.contains_key(key));
    for s in off.values_mut() {
        s.connected = false;
        s.charging = false;
        s.percent = -1;
    }
    last.clone_from(live);
}

/// Group collections by product before querying so a receiver is asked only
/// once, on its preferred endpoint, even when it exposes several report pages.
pub(super) fn poll_families(api: &HidApi, tx: &std::sync::mpsc::Sender<Device>) {
    static LAST: Mutex<FamilyMap> = Mutex::new(BTreeMap::new());
    let mut families: BTreeMap<ProductId, Vec<Collection<'_>>> = BTreeMap::new();
    let experimental = super::safety::EXPERIMENTAL.load(std::sync::atomic::Ordering::Acquire);
    for c in super::poll_targets(api) {
        let id = (c.vendor_id(), c.product_id());
        if super::blocked(c) || matches!(c.bus_type(), hidapi::BusType::Bluetooth) {
            continue;
        }
        let Some(rule) = group_rule(id, experimental) else {
            continue;
        };
        if rule == engine::key(id) {
            if super::custom::blocks_auxiliary(id) {
                continue;
            }
        } else if !super::access::permitted(c) || super::custom::configured(id.0, id.1) {
            continue;
        }
        if let Some(sz) = lengths(c) {
            families.entry(id).or_default().push((c, sz));
        }
    }
    let mut live = FamilyMap::new();
    let mut off = FamilyMap::new();
    for (id, mut all) in families {
        let Some((s, compx)) = family_device(api, id, &mut all) else {
            continue;
        };
        if !compx {
            let _ = tx.send(s);
        } else if !s.connected {
            off.insert(s.key.clone(), s);
        } else if let Some(prev) = live.values_mut().find(|prev| {
            prev.name == s.name && prev.key != s.key && !super::identity::distinct(prev, &s)
        }) {
            prev.charging |= s.charging;
        } else {
            super::combine(&mut live, s);
        }
    }
    if let Ok(mut last) = LAST.lock() {
        hide_silent(&live, &mut off, &mut last);
    } else {
        keep_receiver_replies(&mut off);
    }
    for (_, s) in live.into_iter().chain(off) {
        let _ = tx.send(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_probe_can_recover_after_loss_without_repeating_on_uncertain_status() {
        let mut pair = PairState::default();
        let on = Device {
            percent: 68,
            ..Default::default()
        };
        let mut off = Device {
            connected: false,
            no_response: true,
            ..Default::default()
        };
        assert_eq!(pair.identify(&on, || Some(Some(9))), Some(9));
        assert_eq!(pair.identify(&on, || None), Some(9));
        assert_eq!(pair.identify(&off, || panic!("unexpected query")), Some(9));
        assert_eq!(pair.identify(&on, || panic!("duplicate query")), Some(9));
        off.no_response = false;
        assert_eq!(pair.identify(&off, || panic!("unexpected query")), Some(9));
        assert_eq!(pair.identify(&on, || Some(Some(7))), Some(7));
        assert_eq!(pair.identify(&off, || panic!("unexpected query")), Some(7));
        assert_eq!(pair.identify(&on, || None), None);
    }

    fn route(id: &str) -> Route {
        engine::config(id).wireless.unwrap().routes.remove(0)
    }
    fn decode_core(id: &str, r: &[u8], wired: bool) -> Option<Device> {
        let plan = route(id);
        plan.decode(&engine::report_by_id(id, &plan.report)?, r, wired)
    }
    fn driver(v: u16, p: u16, u: ProductId, len: u16) -> Option<String> {
        let id = engine::key((v, p));
        route(&id).accepts(1, u, (0, 0, len)).then_some(id)
    }
    #[test]
    fn glorious_distinguishes_wake_and_empty_battery() {
        let mut r = [0, 0xa0, 0, 2, 2, 0, 0x83, 0, 0];
        let sleeping = decode_core("33E4:5419", &r, false).unwrap();
        assert!(sleeping.asleep);
        assert_eq!(sleeping.percent, -1);
        r[1] = 0xa1;
        let cable = decode_core("33E4:5419", &r, true).unwrap();
        assert_eq!(cable.percent, 1);
        assert!(cable.charging);
        r[6] = 0x84;
        assert!(decode_core("33E4:5419", &r, true).is_none());
        assert_eq!(
            driver(0x258A, 0x2022, (0xff01, 1), 65),
            Some("258A:2022".into())
        );
        assert_eq!(driver(0x36a7, 0xa874, (0xffff, 1), 65), None);
    }
    #[test]
    fn lamzu_accepts_both_offsets_and_preserves_offline() {
        let mut r = [0, 0xa1, 0, 2, 2, 0, 0x83, 1, 0, 0, 0];
        assert!(!decode_core("373E:0016", &r, false).unwrap().connected);
        let cable = decode_core("373E:0016", &r, true).unwrap();
        assert!(cable.connected && cable.charging);
        assert_eq!(cable.percent, -1);
        r[8] = 87;
        for data in [&r[..], &r[1..]] {
            assert_eq!(decode_core("373E:0016", data, false).unwrap().percent, 87);
        }
        r[1] = 0xa2;
        assert!(decode_core("373E:0016", &r, false).is_none());
    }
    #[test]
    fn wlmouse_permits_vendor_usage_and_zero() {
        assert_eq!(
            driver(0x36a7, 0xa883, (0xffff, 1), 129),
            Some("36A7:A883".into())
        );
        assert!(driver(0x36a7, 0xa883, (0xff00, 1), 65).is_none());
        let mut r = [0, 0xa2, 0, 2, 2, 0, 0x83, 0, 0];
        assert_eq!(decode_core("36A7:A883", &r, false).unwrap().percent, 0);
        r[1] = 0xa0;
        assert!(decode_core("36A7:A883", &r, false).unwrap().asleep);
        r[3] = 4;
        assert!(decode_core("36A7:A883", &r, false).is_none());
    }
    #[test]
    fn kysona_exclusions_and_model_ids() {
        let permits_compx = |v, p| {
            discovery((v, p), Scope::Group).is_some_and(|key| {
                engine::config(&key)
                    .wireless
                    .unwrap()
                    .routes
                    .iter()
                    .any(|r| {
                        r.report == "Compx"
                            && !r.exclude.as_ref().is_some_and(|ids| ids.contains(&p))
                    })
            })
        };
        let family_allowed = |v, p, e| group_rule((v, p), e).is_some();
        let pair = route("3710:5406").pairing.unwrap();
        let pulsar_name = |cid: u8, mid: u8| {
            let mut r = [8, 16, 0, 0, 0, 2, cid, mid, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            r[16] = r[..16].iter().fold(85u8, |s, b| s.wrapping_sub(*b));
            pair.frame.accepts(&r).then_some(())?;
            pair.names
                .get(&pair.frame.raw(&r)?.to_string())
                .map(String::as_str)
        };

        for id in [
            (0x35bb, 0xa009),
            (0x373b, 0x1154),
            (0x3710, 0x2403),
            (0x379a, 0x1804),
            (0x3554, 0xfa09),
            (0x33e4, 0x3817),
        ] {
            assert!(!permits_compx(id.0, id.1));
        }
        assert!(permits_compx(0x33e4, 0x3519));
        assert!(family_allowed(0x3554, 0xfb40, false));
        assert!(!family_allowed(0x3554, 0xfffe, false));
        assert!(!family_allowed(0x3554, 0xffff, true));
        assert_eq!(pulsar_name(87, 77), Some("Pulsar X2N CrazyLight Medium"));
        assert_eq!(pulsar_name(87, 147), Some("Pulsar X2 CrazyLight 2 Medium"));
        assert!(pulsar_name(86, 77).is_none());
        assert!(pulsar_name(87, 0).is_none());
        assert!(
            route("3554:FB40")
                .trim_suffix
                .unwrap()
                .contains(&" Wireless Receiver".into())
        );
    }
    #[test]
    fn group_preserves_only_current_receiver_evidence_without_other_online_products() {
        let quiet = Device {
            key: "quiet".into(),
            radio_silent: true,
            connected: false,
            percent: -1,
            ..Default::default()
        };
        let stale = Device {
            key: "cached".into(),
            replayed: true,
            ..quiet.clone()
        };
        let missing = Device {
            key: "gone".into(),
            radio_silent: false,
            ..quiet.clone()
        };
        let mut off = FamilyMap::from([quiet.clone(), stale, missing].map(|d| (d.key.clone(), d)));
        let mut last = FamilyMap::new();
        hide_silent(&FamilyMap::new(), &mut off, &mut last);
        assert_eq!(off.len(), 1);
        assert!(!off["quiet"].live() && off["quiet"].radio_silent);
        let active = Device {
            key: quiet.key.clone(),
            percent: 75,
            ..Default::default()
        };
        hide_silent(
            &FamilyMap::from([(active.key.clone(), active)]),
            &mut off,
            &mut last,
        );
        assert!(off.is_empty());
        hide_silent(&FamilyMap::new(), &mut off, &mut last);
        assert!(off.is_empty());
    }

    #[test]
    fn partial_family_read_cannot_disconnect_an_untouched_receiver() {
        use crate::hid::traffic::{Focus, focus};
        let old = Device {
            key: "untouched".into(),
            percent: 52,
            usb_id: Some((1, 2)),
            ..Default::default()
        };
        let mut last = FamilyMap::from([(old.key.clone(), old.clone())]);
        let mut off = FamilyMap::new();
        let woke = Device {
            key: "woke".into(),
            percent: 67,
            usb_id: Some((1, 3)),
            ..Default::default()
        };
        let live = FamilyMap::from([(woke.key.clone(), woke)]);
        let mut plan = Focus::default();
        plan.pairs.insert((1, 3));
        plan.untouched.insert(old.key.clone());
        focus(Some(plan));
        hide_silent(&live, &mut off, &mut last);
        focus(None);
        assert!(off.is_empty());
        assert_eq!(last.len(), 1);
        assert_eq!(last["untouched"], old);
    }

    #[test]
    fn sleeping_kysona_is_held_until_a_live_device_replaces_it() {
        let old = Device {
            key: "old".into(),
            percent: 81,
            charging: true,
            ..Device::default()
        };
        let mut last = FamilyMap::from([(old.key.clone(), old)]);
        let mut off = last.clone();
        hide_silent(&FamilyMap::new(), &mut off, &mut last);
        assert!(off.is_empty());
        let new = Device {
            key: "new".into(),
            ..Device::default()
        };
        hide_silent(
            &FamilyMap::from([(new.key.clone(), new)]),
            &mut off,
            &mut last,
        );
        assert!(!off["old"].connected && !off["old"].charging);
        assert_eq!(off["old"].percent, -1);
        assert!(last.contains_key("new"));
    }
    #[test]
    fn compx_cherry_xtrfy_capture() {
        // Upstream cherry.cpp, XTRFY 1K receiver.
        let mut r = [
            8, 4, 0, 0, 0, 2, 0x5F, 0, 0x0F, 0xF4, 0, 0, 0, 0, 0, 0, 0xE5,
        ];
        assert_eq!(
            compx_battery(&r),
            Some(Reading {
                percent: 95,
                charging: false,
                full: None,
                low: false,
                mv: 4084
            })
        );
        r[6] = 10;
        assert!(compx_battery(&r).is_none());
        assert!(compx_battery(&vgn::da_request(4)).is_none());
        assert!(compx_battery(&r[..6]).is_none());
    }
    #[test]
    fn dongle_and_cable_have_one_identity() {
        for (v1, p1, v2, p2) in [
            (0x3554, 0xF58A, 0x373B, 0x1272),
            (0x373B, 0x1085, 0x3554, 0xF58F),
            (0x36A7, 0xA868, 0x36A7, 0xA869),
            (0x373B, 0x1216, 0x373B, 0x124C),
            (0x373B, 0x1155, 0x373B, 0x1154),
            (0x373E, 0x0016, 0x37B0, 0x001F),
            (0x33E4, 0x5417, 0x33E4, 0x5419),
        ] {
            let rx = model(v1, p1).unwrap();
            let cable = model(v2, p2).unwrap();
            assert_eq!(rx.canonical, cable.canonical);
            assert!(!rx.wired && cable.wired);
        }
        assert!(!matched(0x3554, 0xFA09)); // keyboard, same VID
        assert!(!matched(0x35BB, 0xA009)); // headset, same collection
    }
    #[test]
    fn driver_core_rejects_echo_and_sleeping_receiver() {
        for status in [0, 0xA0, 0xA4] {
            assert!(driver_core_reading(&[0, status, 0, 2, 2, 0, 0x83, 0, 0], false).is_none());
        }
        assert_eq!(
            driver_core_reading(&[0, 0xA1, 0, 2, 2, 0, 0x83, 1, 50], false),
            Reading::new(50, true)
        );
        assert!(driver_core_reading(&[0xA1, 0, 2, 2, 0, 0x83, 0, 0], false).is_none());
    }
    #[test]
    fn bitmouse_read_requests_are_model_specific() {
        assert_eq!(bit_request(7, false, false), [8, 0x7D, 0x72, 2, 0, 1, 7, 1]);
        assert_eq!(
            bit_request(15, false, false),
            [8, 0x85, 0x72, 2, 0, 1, 15, 1]
        );
        assert_eq!(bit_request(8, true, true), [8, 0x7D, 0x72, 2, 0, 0, 8, 1]);
    }

    #[test]
    fn edits_move_level_without_an_old_byte_veto() {
        for (id, mut bytes) in [
            ("33E4:5419", vec![0, 161, 0, 2, 2, 0, 131, 1, 255, 72, 0]),
            ("373E:0016", vec![0, 161, 0, 2, 2, 0, 131, 1, 255, 72, 0]),
            ("36A7:A883", vec![0, 161, 0, 2, 2, 0, 131, 1, 255, 72, 0]),
        ] {
            let r = route(id);
            let mut w = engine::report_by_id(id, &r.report).unwrap();
            assert!(r.decode(&w, &bytes, false).is_none_or(|d| d.percent < 0));
            let mut frame = serde_json::to_value(&w.frames[0]).unwrap();
            frame["length"] = 9.into();
            frame["percent"] = 8.into();
            w.frames[0] = serde_json::from_value(frame).unwrap();
            assert_eq!(r.decode(&w, &bytes, false).unwrap().percent, 72);
            bytes[9] = 58;
            assert_eq!(r.decode(&w, &bytes, false).unwrap().percent, 58);
        }
    }
    #[test]
    fn wireless_files_keep_local_references_and_guard_discovery() {
        for (id, cfg) in &engine::BASE.configs {
            let Some(w) = cfg.wireless.as_ref() else {
                continue;
            };
            let copy: Wireless = serde_json::from_slice(&serde_json::to_vec(w).unwrap()).unwrap();
            assert!(copy.valid() && copy.compatible(w), "{id}");
            for name in copy.references() {
                assert!(engine::BASE.wire(id, name).is_some(), "{id}/{name}");
            }
        }
        let base = engine::BASE.configs["auto:compx"]
            .wireless
            .as_ref()
            .unwrap();
        let mut broadened = base.clone();
        broadened
            .discovery
            .as_mut()
            .unwrap()
            .excluded_products
            .clear();
        assert!(!broadened.compatible(base));
        let base = engine::BASE.configs["3554:FB40"].wireless.as_ref().unwrap();
        let mut broadened = base.clone();
        broadened.routes[0].sibling = None;
        assert!(!broadened.compatible(base));
    }
    #[test]
    fn status_without_percent_is_not_empty() {
        let plan = route("3554:FB40");
        let mut r = [8, 4, 0, 0, 0, 2, 255, 1, 15, 160, 0, 0, 0, 0, 0, 0, 0];
        r[16] = r[..16].iter().fold(85u8, |s, b| s.wrapping_sub(*b));
        let w = engine::report_by_id("3554:FB40", &plan.report).unwrap();
        let d = plan.decode(&w, &r, false).unwrap();
        assert_eq!((d.percent, d.millivolts, d.charging), (-1, 4000, true));
        assert!(plan.accepts(1, (0xff02, 2), (17, 17, 0)));
        assert!(plan.sibling.unwrap().accepts(1, (0xff04, 2), (0, 0, 8)));
    }
}

// Narrow smoke tests for the two receiver layouts used during migration.
// Neither test starts the scheduler, persists a profile or touches history.
#[cfg(test)]
mod attached_receivers {
    use super::*;
    #[test]
    #[ignore = "USB descriptor inspection only, no report requests"]
    fn descriptors() {
        println!("{}", crate::hid::dump());
    }
    #[test]
    #[ignore = "Windows battery inventory and cached Bluetooth service levels"]
    fn windows_inventory() {
        println!("{}", crate::windows_devices::dump());
    }
    #[test]
    #[ignore = "One normal keyboard and mouse poll on the reviewed receiver collections"]
    fn read_status() {
        let api = HidApi::new().unwrap();
        for (id, usage, size, kind) in [
            ((0x3434, 0xd030), (0xff60, 0x61), 33, "keyboard"),
            ((0x3554, 0xfb56), (0xff02, 2), 17, "mouse"),
        ] {
            let inputs: Vec<_> = api
                .device_list()
                .filter(|info| {
                    (info.vendor_id(), info.product_id()) == id
                        && (info.usage_page(), info.usage()) == usage
                        && matches!(info.bus_type(), hidapi::BusType::Usb)
                        && !crate::hid::blocked(info)
                        && lengths(info).is_some_and(|(i, o, _)| i == size && o == size)
                })
                .collect();
            assert_eq!(inputs.len(), 1, "expected one {kind} status collection");
            let start = std::time::Instant::now();
            let row = crate::hid::single(&api, inputs[0]).expect("status response");
            println!(
                "{} {:04X}:{:04X} {} {} connected={} live={} raw={} mV={} charging={} elapsed={:?}",
                engine::key(id),
                usage.0,
                usage.1,
                row.name,
                row.via,
                row.connected,
                row.live(),
                row.percent,
                row.millivolts,
                row.charging,
                start.elapsed()
            );
            assert_eq!(row.kind, kind);
            assert!(row.live());
        }
    }
}
