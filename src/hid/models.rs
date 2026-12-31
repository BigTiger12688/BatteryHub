//! Hardware bindings reuse the native pollers (and therefore their keys,
//! transport arbitration and sleep handling). No second polling loop.
use super::{Reading, mice::Protocol, vgn::Family};
use crate::battery::calibration::Profile;
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, RwLock},
};

type Pair = (u16, u16);
pub(super) type Index = BTreeMap<Pair, Arc<Binding>>;

pub(super) type Protocols = BTreeMap<String, Wire>;

pub(super) fn pair(s: &str) -> Option<Pair> {
    let (a, b) = s.split_once(':')?;
    let p = (
        u16::from_str_radix(a, 16).ok()?,
        u16::from_str_radix(b, 16).ok()?,
    );
    (format!("{:04X}:{:04X}", p.0, p.1) == s).then_some(p)
}
fn hex_pair<'de, D: Deserializer<'de>>(d: D) -> Result<Pair, D::Error> {
    pair(&String::deserialize(d)?).ok_or_else(|| serde::de::Error::custom("expected XXXX:XXXX"))
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", deny_unknown_fields)]
pub(super) enum Driver {
    Vgn {
        family: Family,
        receiver: bool,
    },
    Mouse {
        protocol: Protocol,
        #[serde(deserialize_with = "hex_pair", serialize_with = "pair_text")]
        canonical: Pair,
        wired: bool,
    },
    Sonix {
        interface: i32,
    },
    KeychronMouse,
    KeychronKeyboard,
    EightBitDo,
    Logitech,
    RazerMouse,
    RazerKeyboard,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    #[serde(default, rename = "powerPolicy")]
    pub power_policy: Option<crate::energy::PowerPolicy>,
    #[serde(default)]
    pub config: Arc<super::engine::Config>,
    pub shared: Option<String>,
    pub product: String,
    pub name: String,
    pub driver: Driver,
    #[serde(default)]
    pub curve: Option<[u16; 21]>,
    #[serde(default)]
    pub templates: Protocols,
    #[serde(default, deserialize_with = "read_power")]
    power: Arc<Profile>,
}
fn read_power<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Profile>, D::Error> {
    Profile::deserialize(d).map(Arc::new)
}
impl Binding {
    pub(super) fn portable_source(&self) -> serde_json::Value {
        let mut source =
            serde_json::json!({"driver": self.driver, "shared": self.shared, "curve": self.curve});
        let power = serde_json::json!(self.power.as_ref());
        if power.as_object().is_some_and(|p| !p.is_empty()) {
            source["power"] = power;
        }
        source
    }
    pub(super) fn resolve(&mut self) -> Result<(), String> {
        if !self.power.valid() {
            return Err(format!("设备库电量参数无效 {}", self.product));
        }
        if let Some(values) = self.curve {
            if values[0] < 500 || values[20] > 20000 || !values.windows(2).all(|w| w[0] < w[1]) {
                return Err("设备库电压曲线不匹配".into());
            }
            Arc::make_mut(&mut self.power).discharge = Some(values);
        }
        Ok(())
    }
    pub fn ids(&self) -> Result<Pair, String> {
        pair(&self.product)
            .filter(|&(v, p)| !matches!(v, 0 | 65535) && !matches!(p, 0 | 65535))
            .ok_or_else(|| format!("无效的硬件 ID {}", self.product))
    }
    pub fn generic_name(&self) -> bool {
        matches!(
            self.driver,
            Driver::Logitech | Driver::Sonix { .. } | Driver::RazerMouse | Driver::RazerKeyboard
        )
    }
    pub fn engine(&self) -> String {
        match self.driver {
            Driver::Mouse { protocol, .. } => format!("{protocol:?}"),
            Driver::Vgn { family, .. } => format!("{family:?}"),
            Driver::Sonix { .. } => "SONiX".into(),
            other => format!("{other:?}"),
        }
    }
}

fn pair_text<S: serde::Serializer>(pair: &Pair, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&super::engine::key(*pair))
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Wire {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<Transport>,
    #[serde(deserialize_with = "hex_pair", serialize_with = "pair_text")]
    pub collection: Pair,
    pub request: Vec<u8>,
    pub frames: Vec<Frame>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Transport {
    #[serde(rename = "type")]
    mode: String,
    id: u8,
    length: u16,
    shift: u8,
    #[serde(default)]
    output: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    echo_end: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    charge_report: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Frame {
    pub(super) length: u8,
    pub percent: u8,
    mask: u8,
    when: Vec<Test>,
    charging: Vec<Test>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    low: Vec<Test>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    full: Vec<Test>,
    #[serde(default)]
    online: Vec<Test>,
    #[serde(default)]
    muted: Vec<Test>,
    pub label: Option<String>,
    #[serde(default)]
    exact: bool,
    #[serde(default)]
    trailing_sum: bool,
    #[serde(default)]
    invert_last: bool,
    sum: Option<u8>,
    nonzero: Option<u8>,
    voltage: Option<[u8; 2]>,
    millivolts: Option<[u16; 2]>,
}
impl Frame {
    pub fn low(&self, r: &[u8]) -> bool {
        !self.low.is_empty() && self.low.iter().all(|t| t.matches(r))
    }
    pub fn full(&self, r: &[u8]) -> Option<bool> {
        (!self.full.is_empty()).then(|| self.full.iter().all(|t| t.matches(r)))
    }
    pub fn online(&self, r: &[u8]) -> bool {
        self.online.iter().all(|t| t.matches(r))
    }
    pub fn muted(&self, r: &[u8]) -> bool {
        !self.muted.is_empty() && self.muted.iter().all(|t| t.matches(r))
    }
    pub(super) fn valid(&self) -> bool {
        let n = self.length;
        n > 0
            && self.percent < n
            && self.mask != 0
            && !self.when.is_empty()
            && self.nonzero.is_none_or(|i| i < n)
            && self.voltage.is_none_or(|[h, l]| h < n && l < n && h != l)
            && self
                .millivolts
                .is_none_or(|[a, b]| a < b && self.voltage.is_some())
            && self.label.as_ref().is_none_or(|v| {
                !v.trim().is_empty() && v.chars().count() <= 40 && !v.chars().any(char::is_control)
            })
            && self.low.iter().chain(&self.full).all(|t| {
                let (i, mask) = match *t {
                    Test::Equal(i, _) | Test::Range(i, ..) => (i, 255),
                    Test::Mask(i, _, _, m) => (i, m),
                };
                (i != self.percent || mask & self.mask == 0)
                    && !self.voltage.is_some_and(|v| v.contains(&i))
            })
            && [
                &self.when,
                &self.charging,
                &self.online,
                &self.muted,
                &self.low,
                &self.full,
            ]
            .iter()
            .all(|a| {
                a.len() <= 32
                    && a.iter().all(|t| match *t {
                        Test::Equal(i, _) => i < n,
                        Test::Range(i, a, b) => i < n && a <= b,
                        Test::Mask(i, a, b, m) => i < n && a <= b && m != 0,
                    })
            })
    }
    pub fn raw(&self, r: &[u8]) -> Option<u8> {
        Some(*r.get(self.percent as usize)? & self.mask)
    }
    pub fn accepts(&self, r: &[u8]) -> bool {
        self.checked(r).is_some()
    }
    pub fn decode(&self, r: &[u8]) -> Option<Reading> {
        self.checked(r)?;
        self.fields(r)
    }
    fn checked(&self, r: &[u8]) -> Option<()> {
        let n = self.length as usize;
        let bytes = r.get(..n)?;
        let sum = |b: &[u8]| b.iter().copied().fold(0u8, u8::wrapping_add);
        if self.exact && r.len() != n
            || !self.when.iter().all(|t| t.matches(r))
            || self
                .nonzero
                .is_some_and(|i| r[i as usize..].iter().all(|b| *b == 0))
            || self.sum.is_some_and(|v| sum(bytes) != v)
            || self.trailing_sum && sum(&bytes[..n - 1]) != bytes[n - 1]
        {
            return None;
        }
        Some(())
    }
    pub(super) fn charging(&self, r: &[u8]) -> bool {
        !self.charging.is_empty()
            && self
                .charging
                .iter()
                .enumerate()
                .all(|(i, t)| t.matches(r) != (self.invert_last && i + 1 == self.charging.len()))
    }
    pub(super) fn has_charging(&self) -> bool {
        !self.charging.is_empty()
    }
    // Check this when loading a rule, never for each incoming packet. A
    // condition fixed by an online bit or by the frame signature cannot
    // distinguish charging from discharging. Also reject impossible masks.
    pub(super) fn valid_link_charge(&self, online: u8) -> bool {
        if !self.has_charging() {
            return true;
        }
        let mut variable = false;
        for condition in &self.charging {
            let (i, _, _, mask) = condition.parts();
            if (i == self.percent && mask & self.mask != 0)
                || ((self.trailing_sum || self.sum.is_some()) && i == self.length.saturating_sub(1))
            {
                return false;
            }
            let mut yes = false;
            let mut no = false;
            for b in 0u8..=255 {
                if (i == self.percent && b & self.mask != online)
                    || self
                        .when
                        .iter()
                        .any(|t| t.parts().0 == i && !t.accepts_byte(b))
                {
                    continue;
                }
                let matched = self.charging.iter().enumerate().all(|(j, t)| {
                    t.parts().0 != i
                        || t.accepts_byte(b) != (self.invert_last && j + 1 == self.charging.len())
                });
                yes |= matched;
                no |= !matched;
                if yes && no {
                    break;
                }
            }
            if !yes {
                return false;
            }
            variable |= no;
        }
        variable
    }
    pub(super) fn voltage(&self, r: &[u8]) -> Option<u16> {
        if let Some([h, l]) = self.voltage {
            let mv = u16::from_be_bytes([*r.get(h as usize)?, *r.get(l as usize)?]);
            if mv != 0 && self.millivolts.is_some_and(|[a, b]| !(a..=b).contains(&mv)) {
                return None;
            }
            return Some(mv);
        }
        Some(0)
    }
    pub fn fields(&self, r: &[u8]) -> Option<Reading> {
        let mut reading = Reading::new(self.raw(r)?, self.charging(r))?.voltage(self.voltage(r)?);
        reading.low = self.low(r);
        reading.full = self.full(r);
        Some(reading)
    }
}
/// [offset, value], [offset, min, max], or [offset, min, max, mask].
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
enum Test {
    Equal(u8, u8),
    Range(u8, u8, u8),
    Mask(u8, u8, u8, u8),
}
impl Test {
    fn parts(&self) -> (u8, u8, u8, u8) {
        match *self {
            Self::Equal(i, v) => (i, v, v, 255),
            Self::Range(i, a, b) => (i, a, b, 255),
            Self::Mask(i, a, b, m) => (i, a, b, m),
        }
    }
    fn accepts_byte(&self, b: u8) -> bool {
        let (_, lo, hi, mask) = self.parts();
        (lo..=hi).contains(&(b & mask))
    }
    fn matches(&self, r: &[u8]) -> bool {
        r.get(self.parts().0 as usize)
            .is_some_and(|&b| self.accepts_byte(b))
    }
}
impl Wire {
    pub fn compatible(&self, base: &Self) -> bool {
        self.same_layout(base)
    }
    pub(super) fn same_layout(&self, base: &Self) -> bool {
        self.transport == base.transport
            && self.collection == base.collection
            && self.request.len() == base.request.len()
            && self.request.first() == base.request.first()
            && if !base.frames.is_empty() && base.frames.iter().all(|b| b.label.is_some()) {
                (1..=24).contains(&self.frames.len())
                    && self.frames.iter().all(|f| f.valid() && f.label.is_some())
            } else {
                self.frames.len() == base.frames.len()
                    && self
                        .frames
                        .iter()
                        .zip(&base.frames)
                        .all(|(f, b)| f.valid() && f.label.is_some() == b.label.is_some())
            }
    }
    pub fn decode(&self, r: &[u8]) -> Option<Reading> {
        self.frames
            .iter()
            .find(|f| r.len() >= usize::from(f.length) && f.when.iter().all(|t| t.matches(r)))?
            .decode(r)
    }
}

// Independent of the update cache and profile preferences. Looking up a
// product must work during validation, discovery, and offline CLI scans.
static BASE: LazyLock<Arc<Index>> = LazyLock::new(super::custom::catalog::base_models);
static EXTRA: RwLock<Index> = RwLock::new(Index::new());

// Rebuild the small curve index only on activation, never scan all rules on
// each poll. A shared table is provenance, not validation for every revision.
type CurveBindings = BTreeMap<[u16; 21], usize>;
fn curve_index(index: &Index) -> CurveBindings {
    let mut counts = CurveBindings::new();
    for b in index.values() {
        if let Some(curve) = b
            .config
            .calibration
            .as_ref()
            .and_then(|c| c.curve)
            .or(b.curve)
        {
            *counts.entry(curve).or_default() += 1;
        }
    }
    counts
}
static CURVES: LazyLock<RwLock<CurveBindings>> = LazyLock::new(|| RwLock::new(curve_index(&BASE)));
pub(crate) fn curve_bindings(curve: &[u16; 21]) -> usize {
    CURVES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(curve)
        .copied()
        .unwrap_or_default()
}

pub(crate) fn power(v: u16, p: u16) -> Option<Arc<Profile>> {
    lookup(v, p).map(|b| b.power.clone())
}
pub(crate) fn device_power(d: &crate::Device) -> Arc<Profile> {
    // An independently decoded personal profile can share a receiver ID
    // with a native binding. Its own units and conversion take precedence.
    if let Some(settings) = &d.calibration {
        let mut profile = Profile::default();
        settings.apply(&mut profile);
        return Arc::new(profile);
    }
    let binding = d.input_id.filter(|_| !d.key.starts_with("custom:"));
    let mut profile = crate::battery::calibration::lookup(binding);
    let id = super::custom::native::rule_id(d);
    let fallback = if id.is_none() {
        binding.map(super::engine::key)
    } else {
        None
    };
    if let Some(id) = id.or(fallback.as_deref()) {
        super::engine::with_config(id, |cfg| {
            if cfg.calibration.is_some()
                || cfg.step_percent.is_some()
                || cfg.sample_seconds.is_some()
                || cfg.charge_signal.is_some()
            {
                let p = Arc::make_mut(&mut profile);
                p.step_percent = cfg.step_percent.or(p.step_percent);
                p.sample_seconds = cfg.sample_seconds.or(p.sample_seconds);
                p.charge_signal = cfg.charge_signal.or(p.charge_signal);
                if let Some(settings) = &cfg.calibration {
                    settings.apply(p);
                }
            }
        });
    }
    profile
}
#[cfg(test)]
pub(super) fn wire(f: Family) -> Wire {
    super::engine::snapshot().fallback(&f.template())
}
pub(super) fn lookup(v: u16, p: u16) -> Option<Arc<Binding>> {
    EXTRA
        .read()
        .ok()
        .and_then(|e| e.get(&(v, p)).cloned())
        .or_else(|| {
            let base = BASE.get(&(v, p))?;
            let active = super::engine::snapshot();
            let id = super::engine::key((v, p));
            (active.configs.contains_key(&id)
                && !active.adapters.contains_key(&id)
                && !active.local.contains_key(&id))
            .then(|| base.clone())
        })
}
pub(super) fn sonix_vendor(vid: u16) -> bool {
    let vendor = |index: &Index| {
        index
            .range((vid, 0)..=(vid, u16::MAX))
            .any(|(_, b)| matches!(b.driver, Driver::Sonix { .. }))
    };
    EXTRA.read().is_ok_and(|index| vendor(&index)) || vendor(&BASE)
}

// The typed decoder and route validation decide support. Vendor membership
// alone cannot establish (or exclude) compatibility with a protocol.
pub(super) fn portable_driver(b: &Binding, pair: Pair) -> bool {
    match b.driver {
        Driver::Mouse {
            canonical, wired, ..
        } => !wired && canonical == pair,
        Driver::Sonix { interface } => (0..=255).contains(&interface),
        _ => true,
    }
}

pub(super) fn validate_update(
    index: &Index,
    declared: &std::collections::BTreeSet<String>,
    changes: &std::collections::BTreeSet<String>,
    withdrawn: &std::collections::BTreeSet<String>,
    snapshot: &super::engine::Snapshot,
) -> Result<(), String> {
    if index.is_empty() {
        return Ok(());
    }
    if !BASE.iter().all(|(p, b)| {
        withdrawn.contains(&b.product)
            || index.get(p).is_some_and(|n| n.driver == b.driver)
            || (changes.contains(&b.product) && snapshot.adapters.contains_key(&b.product))
    }) {
        return Err("设备库不得删除或覆盖随应用提供的协议与设备".into());
    }
    for (&(v, p), b) in index {
        if !declared.contains(&b.product)
            && b.curve.is_some()
            && !BASE
                .range((v, 0)..=(v, u16::MAX))
                .any(|(_, old)| old.curve.is_some() && old.engine() == b.engine())
        {
            return Err(format!("设备库电压曲线不匹配 {}", b.product));
        }
        if BASE.contains_key(&(v, p)) {
            continue;
        }
        let supported = if declared.contains(&b.product) {
            portable_driver(b, (v, p))
        } else {
            BASE.range((v, 0)..=(v, u16::MAX))
                .any(|(_, other)| match (b.driver, other.driver) {
                    (
                        Driver::Mouse {
                            protocol,
                            canonical,
                            wired,
                        },
                        Driver::Mouse { protocol: old, .. },
                    ) => protocol == old && !wired && canonical == (v, p),
                    (Driver::Sonix { interface }, Driver::Sonix { .. }) => {
                        (0..=255).contains(&interface)
                    }
                    _ => b.driver == other.driver,
                })
        };
        // The signed package is independent of a caller's local selection.
        let local = super::engine::snapshot().local.contains_key(&b.product);
        let existing = lookup(v, p);
        if !supported
            || super::profile_policy::reserved((v, p))
            || (!local
                && existing.map_or_else(|| super::matched(v, p), |old| old.driver != b.driver))
        {
            return Err(format!("设备库驱动不匹配或冲突 {}", b.product));
        }
    }
    Ok(())
}
pub(super) fn activate(index: &Index, owned: &std::collections::BTreeSet<Pair>) {
    let additions = index
        .iter()
        .filter(|(k, _)| !owned.contains(*k))
        .map(|(&k, b)| (k, b.clone()))
        .collect();
    let counts = curve_index(if index.is_empty() { &BASE } else { index });
    *EXTRA.write().unwrap_or_else(|e| e.into_inner()) = additions;
    *CURVES.write().unwrap_or_else(|e| e.into_inner()) = counts;
}

// Shared by offline request triage and the collision regression test.
// These are driver entry points, not proof that a collection can be read.
pub(super) fn polling_routes(v: u16, p: u16) -> Vec<&'static str> {
    use super::{
        boards, endpoints, flow, gaming, logitech, mice, rapoo, receivers, scheduled, shared,
        sound_pad, special, vendor,
    };
    let targets = [
        (
            "Vgn",
            lookup(v, p).is_some_and(|m| matches!(m.driver, Driver::Vgn { .. })),
        ),
        ("Keychron", endpoints::known(v, p)),
        ("Logitech", logitech::known(v, p)),
        ("PlayStation", flow::adapter(v, p, "PlayStation")),
        (
            "Controller",
            flow::adapter(v, p, "Controller")
                || lookup(v, p).is_some_and(|b| b.driver == Driver::EightBitDo),
        ),
        ("Keyboard", flow::adapter(v, p, "Keyboard")),
        ("Headset", flow::adapter(v, p, "Headset")),
        ("SoundPad", sound_pad::matched(v, p)),
        ("Vendor", vendor::matched(v, p)),
        ("Mouse", mice::matched(v, p)),
        ("Receiver", receivers::matched(v, p)),
        ("Board", boards::matched(v, p)),
        ("Shared", shared::matched(v, p)),
        ("Gaming", gaming::matched(v, p)),
        ("Special", special::matched(v, p)),
        ("Rapoo", rapoo::matched(v, p)),
        ("Dareu", flow::adapter(v, p, "Dareu")),
        ("Scheduled", scheduled::reserved(v, p)),
    ];
    targets
        .iter()
        .filter_map(|(name, active)| active.then_some(*name))
        .collect()
}

#[test]
fn request_triage_never_confirms_a_binding_from_a_generic_keyboard_collection() {
    let keyboard = super::RequestInterface {
        iface: 0,
        page: 1,
        usage: 6,
        sizes: (9, 2, 0),
    };
    for &(vid, pid) in BASE.keys() {
        let (status, drivers) = super::request_match(vid, pid, std::slice::from_ref(&keyboard));
        assert!(drivers.is_empty());
        if polling_routes(vid, pid).len() > 1 {
            assert_eq!(status, "shared-id", "{vid:04X}:{pid:04X}");
        } else {
            assert!(
                matches!(
                    status,
                    "shared-id" | "layout-mismatch" | "id-only" | "needs-review"
                ),
                "{vid:04X}:{pid:04X} {status}"
            );
        }
    }
}

// Check the real matchers without opening HID devices. A match in an earlier
// family can otherwise hide an unrelated binding before poll() sees its interface.
#[test]
fn bundled_bindings_have_a_reviewed_polling_route() {
    for (&(v, p), binding) in BASE.iter() {
        let hits = polling_routes(v, p);
        let expected = match binding.driver {
            Driver::Vgn { .. } => "Vgn",
            Driver::Mouse { .. } => "Mouse",
            Driver::Sonix { .. } => "Board",
            Driver::KeychronMouse | Driver::KeychronKeyboard => "Keychron",
            Driver::Logitech => "Logitech",
            Driver::EightBitDo => "Controller",
            Driver::RazerKeyboard | Driver::RazerMouse => "Vendor",
        };
        let reviewed = match hits.as_slice() {
            // Same protocol in the model-specific and shared lookup tables.
            ["Mouse", "Shared"] => matches!(
                binding.driver,
                Driver::Mouse {
                    protocol: Protocol::DriverCore | Protocol::BitMouse,
                    ..
                }
            ),
            ["Vgn", "Shared"] => {
                matches!(
                    binding.driver,
                    Driver::Vgn {
                        family: Family::Rongyuan,
                        ..
                    }
                ) || ((v, p) == (0xA8A5, 0x2255)
                    && matches!(
                        binding.driver,
                        Driver::Vgn {
                            family: Family::Tjx,
                            ..
                        }
                    ))
            }
            // F99 Max and BY are selected by name and interface before SONiX.
            ["Receiver", "Board"] => (v, p) == (0x05AC, 0x024F) && expected == "Board",
            [only] => *only == expected,
            _ => false,
        };
        assert!(
            reviewed && super::matched(v, p) && !super::safety::blocked_product((v, p)),
            "Review polling route for {} ({}): expected {expected}, got {hits:?}",
            binding.product,
            binding.name
        );
    }
}
