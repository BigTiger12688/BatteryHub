//! Hardware bindings reuse the native pollers (and therefore their keys,
//! transport arbitration and sleep handling). No second polling loop.
use super::{Reading, mice::Protocol, vgn::Family};
use crate::battery::calibration::Profile;
use serde::{Deserialize, Deserializer};
use std::{
    collections::BTreeMap,
    sync::{Arc, LazyLock, RwLock},
};

type Pair = (u16, u16);
type Index = BTreeMap<Pair, Arc<Binding>>;
pub(super) type Curves = BTreeMap<String, [u16; 21]>;
pub(super) type Protocols = BTreeMap<Family, Wire>;

fn pair(s: &str) -> Option<Pair> {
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

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", deny_unknown_fields)]
pub(super) enum Driver {
    Vgn {
        family: Family,
        receiver: bool,
    },
    Mouse {
        protocol: Protocol,
        #[serde(deserialize_with = "hex_pair")]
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
    pub product: String,
    pub name: String,
    pub driver: Driver,
    #[serde(default)]
    pub curve: Option<String>,
    #[serde(default, deserialize_with = "read_power")]
    power: Arc<Profile>,
}
fn read_power<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<Profile>, D::Error> {
    Profile::deserialize(d).map(Arc::new)
}
impl Binding {
    pub(super) fn resolve(&mut self, curves: &Curves) -> Result<(), String> {
        if !self.power.valid() {
            return Err(format!("设备库电量参数无效 {}", self.product));
        }
        if let Some(name) = &self.curve {
            Arc::make_mut(&mut self.power).discharge =
                Some(*curves.get(name).ok_or("设备库缺少电压曲线")?);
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

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Wire {
    #[serde(deserialize_with = "hex_pair")]
    pub collection: Pair,
    pub request: Vec<u8>,
    frames: Vec<Frame>,
}
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Frame {
    length: u8,
    percent: u8,
    mask: u8,
    when: Vec<Test>,
    charging: Vec<Test>,
}
/// [offset, value], [offset, min, max], or [offset, min, max, mask].
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
enum Test {
    Equal(u8, u8),
    Range(u8, u8, u8),
    Mask(u8, u8, u8, u8),
}
impl Test {
    fn matches(&self, r: &[u8]) -> bool {
        let (i, lo, hi, mask) = match *self {
            Self::Equal(i, v) => (i, v, v, 255),
            Self::Range(i, a, b) => (i, a, b, 255),
            Self::Mask(i, a, b, m) => (i, a, b, m),
        };
        r.get(i as usize)
            .is_some_and(|v| (lo..=hi).contains(&(v & mask)))
    }
}
impl Wire {
    pub fn decode(&self, r: &[u8]) -> Option<Reading> {
        let f = self
            .frames
            .iter()
            .find(|f| r.len() >= usize::from(f.length) && f.when.iter().all(|t| t.matches(r)))?;
        Reading::new(
            *r.get(f.percent as usize)? & f.mask,
            !f.charging.is_empty() && f.charging.iter().all(|t| t.matches(r)),
        )
    }
}

#[derive(Deserialize)]
struct Embedded {
    curves: Curves,
    protocols: Protocols,
    rules: Vec<serde_json::Value>,
}
// Independent of the update cache and profile preferences. Looking up a
// product must work during validation, discovery, and offline CLI scans.
static BASE: LazyLock<(Index, Protocols, Curves)> = LazyLock::new(|| {
    let doc: Embedded = serde_json::from_slice(include_bytes!("../../device-library/library.json"))
        .expect("embedded library");
    let mut index = Index::new();
    for row in doc.rules.into_iter().filter(|r| r.get("driver").is_some()) {
        let mut b: Binding = serde_json::from_value(row).expect("embedded binding");
        b.resolve(&doc.curves).expect("embedded calibration");
        assert!(
            index
                .insert(b.ids().expect("hardware ID"), Arc::new(b))
                .is_none()
        );
    }
    assert!(
        doc.curves
            .values()
            .all(|c| c.windows(2).all(|w| w[0] < w[1]))
    );
    (index, doc.protocols, doc.curves)
});
static EXTRA: RwLock<Index> = RwLock::new(Index::new());

pub(crate) fn power(v: u16, p: u16) -> Option<Arc<Profile>> {
    Some(lookup(v, p)?.power.clone())
}
pub(super) fn wire(f: Family) -> &'static Wire {
    &BASE.1[&f]
}
pub(super) fn lookup(v: u16, p: u16) -> Option<Arc<Binding>> {
    EXTRA
        .read()
        .ok()
        .and_then(|e| e.get(&(v, p)).cloned())
        .or_else(|| BASE.0.get(&(v, p)).cloned())
}
pub(super) fn sonix_vendor(vid: u16) -> bool {
    BASE.0
        .range((vid, 0)..=(vid, u16::MAX))
        .any(|(_, b)| matches!(b.driver, Driver::Sonix { .. }))
}

// Signed extensions may add IDs to an existing supplier/engine combination.
// The shipped command bytes, identity merges and polling routes are pinned.
pub(super) fn validate(
    index: &Index,
    protocols: &Protocols,
    curves: &Curves,
) -> Result<(), String> {
    if index.is_empty() && protocols.is_empty() && curves.is_empty() {
        return Ok(());
    }
    if curves.len() > 128
        || curves.iter().any(|(k, c)| {
            k.is_empty()
                || k.len() > 64
                || c[0] < 500
                || c[20] > 20000
                || !c.windows(2).all(|w| w[0] < w[1])
        })
        || !BASE.2.iter().all(|(k, c)| curves.get(k) == Some(c))
        || *protocols != BASE.1
        || !BASE.0.iter().all(|(p, b)| {
            index
                .get(p)
                .is_some_and(|n| n.driver == b.driver && n.name == b.name)
        })
    {
        return Err("设备库不得删除或覆盖随应用提供的协议与设备".into());
    }
    for (&(v, p), b) in index {
        if let Some(curve) = &b.curve
            && BASE.2.contains_key(curve)
            && !BASE
                .0
                .range((v, 0)..=(v, u16::MAX))
                .any(|(_, old)| old.curve == b.curve && old.engine() == b.engine())
        {
            return Err(format!("设备库电压曲线不匹配 {}", b.product));
        }
        if BASE.0.contains_key(&(v, p)) {
            continue;
        }
        let supported =
            BASE.0
                .range((v, 0)..=(v, u16::MAX))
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
                });
        let existing = lookup(v, p);
        if !supported
            || super::profile_policy::reserved((v, p))
            || existing.map_or_else(|| super::matched(v, p), |old| old.driver != b.driver)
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
    *EXTRA.write().unwrap_or_else(|e| e.into_inner()) = additions;
}

// Shared by offline request triage and the collision regression test.
// These are driver entry points, not proof that a collection can be read.
pub(super) fn polling_routes(v: u16, p: u16) -> Vec<&'static str> {
    use super::{
        boards, controllers, dareu, gaming, headsets, keyboards, keychron, lark, logitech, mice,
        playstation, rapoo, receivers, shared, sound_pad, special, vendor, vgn,
    };
    let targets = [
        ("Vgn", vgn::model(v, p).is_some()),
        ("Keychron", v == 0x3434 && keychron::known(p)),
        ("Logitech", v == 0x046D && logitech::known(p)),
        (
            "PlayStation",
            v == 0x054C && playstation::model(p).is_some(),
        ),
        ("Controller", controllers::matched(v, p)),
        ("Keyboard", keyboards::matched(v, p)),
        ("Headset", headsets::matched(v, p)),
        ("SoundPad", sound_pad::matched(v, p)),
        ("Vendor", vendor::matched(v, p)),
        ("Mouse", mice::matched(v, p)),
        ("Receiver", receivers::matched(v, p)),
        ("Board", boards::matched(v, p)),
        ("Shared", shared::matched(v, p)),
        ("Gaming", gaming::matched(v, p)),
        ("Special", special::matched(v, p)),
        ("Rapoo", rapoo::matched(v, p)),
        ("Dareu", dareu::matched(v, p)),
        ("Lark", lark::reserved(v, p)),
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
    for &(vid, pid) in BASE.0.keys() {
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
    for (&(v, p), binding) in &BASE.0 {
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
