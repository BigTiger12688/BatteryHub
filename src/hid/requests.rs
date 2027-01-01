//! On-demand device metadata for a support request. No HID reports, protocol
//! probes, serial numbers, instance paths, battery history or AI task data.
use super::{HidApi, engine, lengths, product, safety};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize)]
pub struct Candidate {
    model: String,
    ids: String,
    connection: &'static str,
    info: String,
    suggested: bool,
}

#[derive(Default)]
struct Interfaces {
    name: String,
    releases: BTreeSet<u16>,
    kinds: BTreeSet<&'static str>,
    caps: BTreeSet<String>,
    battery: BTreeSet<String>,
    unreadable: bool,
    partial: bool,
}

// The client appends the device type before opening a 1024-byte GitHub draft.
const INFO_LIMIT: usize = 1024 - "\nDevice type: microphone".len();

impl Interfaces {
    fn append_battery(&self, text: &mut String) {
        text.push_str("\nHID battery caps: ");
        if self.battery.is_empty() {
            text.push_str(if self.unreadable {
                "unreadable"
            } else {
                "none declared"
            });
            return;
        }
        if self.unreadable {
            text.push_str("partial; ");
        }
        for (i, value) in self.battery.iter().enumerate() {
            let prefix = if i == 0 { "" } else { "; " };
            if text.len() + prefix.len() + value.len() + "; ...".len() > INFO_LIMIT {
                text.push_str("; ...");
                break;
            }
            text.push_str(prefix);
            text.push_str(value);
        }
    }
}

fn clean_name(name: &str) -> String {
    let name = name.trim();
    // Some Bluetooth stacks use a MAC address in place of a friendly name.
    if name.contains(['\\', '/', '@'])
        || name.chars().any(char::is_control)
        || name.split_whitespace().any(|word| {
            let hex = word.replace([':', '-', '(', ')', '[', ']'], "");
            hex.len() == 12 && hex.bytes().all(|b| b.is_ascii_hexdigit())
        })
    {
        return String::new();
    }
    name.chars().take(80).collect()
}

// The same physical interface can expose several collections with the same
// usage and lengths but different report IDs. Keep only the two-digit HID
// collection number from the hardware segment. Never include the path,
// instance ID or serial in a public support request.
fn collection_hint(path: &[u8]) -> String {
    let mut parts = path.split(|b| *b == b'#');
    let Some(prefix) = parts.next() else {
        return String::new();
    };
    if !prefix.eq_ignore_ascii_case(br"\\?\hid") {
        return String::new();
    }
    let Some(hardware) = parts.next() else {
        return String::new();
    };
    for component in hardware.split(|b| *b == b'&') {
        if let [a, b, c, hi, lo] = *component
            && [a, b, c].eq_ignore_ascii_case(b"col")
            && hi.is_ascii_hexdigit()
            && lo.is_ascii_hexdigit()
        {
            return format!(
                " col{}{}",
                hi.to_ascii_uppercase() as char,
                lo.to_ascii_uppercase() as char
            );
        }
    }
    String::new()
}

fn describe(
    kinds: &BTreeSet<&str>,
    ids: &str,
    caps: &BTreeSet<String>,
    releases: &BTreeSet<u16>,
) -> String {
    let mut text = format!("BatteryHub {} · Windows", env!("CARGO_PKG_VERSION"));
    if !kinds.is_empty() {
        text.push_str(&format!(
            "\nHID usages: {}",
            kinds.iter().copied().collect::<Vec<_>>().join(" / ")
        ));
    }
    if !ids.is_empty() {
        text.push_str(&format!("\nVID:PID {ids}"));
    }
    if !releases.is_empty() {
        let values = releases
            .iter()
            .take(8)
            .map(|v| format!("{v:04X}"))
            .collect::<Vec<_>>();
        text.push_str(&format!("\nHID release: {}", values.join(", ")));
        if releases.len() > 8 {
            text.push_str(", ...");
        }
    }
    if !caps.is_empty() {
        text.push_str("\nHID: interface usagePage:usage input/output/feature");
        let mut sorted: Vec<_> = caps.iter().collect();
        if sorted.len() > 16 {
            // Preserve vendor and standard battery interfaces when a large
            // composite device would otherwise fill the report with keys.
            sorted.sort_by_key(|line| {
                let usage = line.split_ascii_whitespace().nth(1).unwrap_or_default();
                !(usage.starts_with("FF")
                    || usage.starts_with("0084:")
                    || usage.starts_with("0085:")
                    || usage == "0006:0020")
            });
        }
        // Keep whole lines and leave room for scope, descriptor status and
        // at least one complete field even with extreme interface numbers.
        let reserve = "\n+ 18446744073709551615 more\nHID scope: incomplete".len()
            + "\nHID battery caps: partial; feature FF 0085:0065 -2147483648..2147483647; ..."
                .len();
        let mut shown = 0;
        for line in sorted.into_iter().take(16) {
            if text.len() + 1 + line.len() + reserve > INFO_LIMIT {
                break;
            }
            text.push('\n');
            text.push_str(line);
            shown += 1;
        }
        if caps.len() > shown {
            text.push_str(&format!("\n+ {} more", caps.len() - shown));
        }
    }
    text
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Unit(String),
    Unresolved(usize),
}

fn hid_candidates(api: &HidApi, missing: &[super::Device]) -> Vec<Candidate> {
    let owners = super::discovery::request_owners(api);
    let mut groups = BTreeMap::<_, Interfaces>::new();
    for (index, dev) in api
        .device_list()
        .enumerate()
        .filter(|(_, d)| !safety::blocked(d))
    {
        let link = match dev.bus_type() {
            hidapi::BusType::Bluetooth => "Bluetooth",
            hidapi::BusType::Usb => "USB HID",
            _ => continue,
        };
        let (owner, partial) = owners(dev);
        let incomplete = partial || owner.is_none();
        let key = owner.map(Owner::Unit).unwrap_or(Owner::Unresolved(index));
        let group = groups
            .entry((
                dev.vendor_id(),
                dev.product_id(),
                link,
                dev.release_number(),
                key,
            ))
            .or_default();
        group.partial |= incomplete;
        group.releases.insert(dev.release_number());
        if group.name.is_empty() {
            group.name = clean_name(&product(dev, ""));
        }
        if let Some(kind) = match (dev.usage_page(), dev.usage()) {
            (1, 2) => Some("mouse"),
            (1, 6) => Some("keyboard"),
            (1, 4 | 5 | 8) => Some("controller"),
            (0x0b, _) => Some("telephony"),
            (0x0d, _) => Some("digitizer"),
            _ => None,
        } {
            group.kinds.insert(kind);
        }
        let sizes = if link == "Bluetooth" {
            if let Some(data) = super::discovery::request_caps(dev, api) {
                group.unreadable |= data.incomplete;
                group.battery.extend(data.fields.iter().cloned());
                Some(data.sizes)
            } else {
                // Preserve any existing sizes without reopening a failed path.
                group.unreadable = true;
                super::discovery::cached_lengths(dev, api)
            }
        } else {
            lengths(dev)
        };
        let sizes = sizes
            .map(|(i, o, f)| format!("{i}/{o}/{f}"))
            .unwrap_or_else(|| "?".into());
        let iface = dev.interface_number();
        let iface = if iface < 0 {
            "?".into()
        } else {
            iface.to_string()
        };
        group.caps.insert(format!(
            "if{iface} {:04X}:{:04X} {sizes}{}",
            dev.usage_page(),
            dev.usage(),
            collection_hint(dev.path().to_bytes())
        ));
    }
    let mut out = Vec::new();
    for ((vid, pid, connection, _, _), group) in groups {
        let ids = format!("{vid:04X}:{pid:04X}");
        let mut info = describe(&group.kinds, &ids, &group.caps, &group.releases);
        if group.partial {
            info.push_str("\nHID scope: incomplete");
        }
        if connection == "Bluetooth" {
            group.append_battery(&mut info);
        }
        out.push(Candidate {
            suggested: missing.iter().any(|d| d.detail == ids) && connection == "USB HID",
            model: group.name,
            info,
            ids,
            connection,
        });
    }
    out
}

pub fn support_candidates() -> Vec<Candidate> {
    let missing = safety::unsupported();
    let mut out = super::discovery::api()
        .ok()
        .map(|api| {
            let before = super::discovery::ReadStamp::capture();
            let mut devices = hid_candidates(&api, &missing);
            if !before.current() {
                devices.clear();
            }
            devices
        })
        .unwrap_or_default();
    // Paired headsets and other non-HID devices need no HID collection.
    for (name, info) in crate::windows_devices::bluetooth_request_info() {
        let model = clean_name(&name);
        if model.is_empty()
            || out
                .iter()
                .any(|d| d.connection == "Bluetooth" && d.model == model)
        {
            continue;
        }
        out.push(Candidate {
            model,
            ids: String::new(),
            connection: "Bluetooth",
            info: format!("BatteryHub {} · Windows\n{info}", env!("CARGO_PKG_VERSION")),
            suggested: false,
        });
    }
    out.sort_by_key(|d| (!d.suggested, d.model.is_empty(), d.model.to_lowercase()));
    out
}

/// Numeric descriptor data only. The GitHub classifier does not open hardware.
#[derive(serde::Deserialize)]
pub struct RequestInterface {
    pub iface: i32,
    pub page: u16,
    pub usage: u16,
    pub sizes: (u16, u16, u16),
}

/// Only compare a declared device type to a known model, never infer it from
/// generic keyboard or mouse collections on a composite receiver.
pub fn request_kind(vid: u16, pid: u16) -> Option<&'static str> {
    let db = engine::snapshot();
    let id = engine::key((vid, pid));
    // The compact index omits the reply selectors. Resolve only this ID.
    let cfg = db.configs.load(&id)?;
    if shared(vid, pid, &cfg)
        || matches!(cfg.radio.as_deref(), Some(super::vendor::Radio::Indexed(_)))
        || cfg.flows.iter().any(|f| f.detect_keyboard)
    {
        return None;
    }
    // A presentation icon can reflect a product line or platform. When
    // there is a decoder, use the category it would report on this ID.
    if let Some(first) = cfg.flows.first() {
        let kind = first.request_kind()?;
        return cfg
            .flows
            .iter()
            .all(|f| f.request_kind() == Some(kind))
            .then_some(kind);
    }
    cfg.icon
        .filter(|icon| *icon != crate::DeviceIcon::Battery)
        .map(crate::DeviceIcon::key)
}

fn shared(vid: u16, pid: u16, cfg: &engine::Config) -> bool {
    // Different paths can coexist even under a single driver name. An
    // adaptive name preference, a mandatory product filter or a second set
    // of radio routes cannot be disambiguated by numeric descriptors alone.
    super::models::polling_routes(vid, pid).len() > 1
        || cfg.flows.iter().any(|f| f.needs_product_identity())
        || cfg
            .flows
            .windows(2)
            .any(|f| f[0].request_kind() != f[1].request_kind())
        || cfg.flows.len() > 1 && cfg.flows.iter().any(|f| f.prefer.is_some())
        || cfg.wireless.as_ref().is_some_and(|w| {
            !w.routes.is_empty() && !cfg.flows.is_empty()
                || w.routes.iter().any(|r| r.names.is_some())
                || w.routes.windows(2).any(|r| r[0].kind != r[1].kind)
        })
}

fn route_matches(
    route: &super::mice::Route,
    pid: u16,
    c: &RequestInterface,
    all: &[RequestInterface],
) -> bool {
    !route.exclude.as_ref().is_some_and(|ids| ids.contains(&pid))
        && route.accepts(c.iface, (c.page, c.usage), c.sizes)
        && route.sibling.as_ref().is_none_or(|peer| {
            all.iter()
                .any(|s| peer.accepts(s.iface, (s.page, s.usage), s.sizes))
        })
}

/// Use the same collection checks as the reader where available. A native
/// driver without a descriptor predicate stays unverified, even for a known ID.
fn known_layout(
    vid: u16,
    pid: u16,
    c: &RequestInterface,
    all: &[RequestInterface],
    cfg: &engine::Config,
    release: Option<u16>,
) -> Option<bool> {
    let usage = (c.page, c.usage);
    let (i, o, _) = c.sizes;
    if let Some(input) = super::profile_policy::shared((vid, pid)) {
        return Some(
            usage == input.collection
                && i == input.report.1
                && usize::from(o) == input.output.len(),
        );
    }
    if let Some(w) = cfg.wireless.as_ref().filter(|w| !w.routes.is_empty()) {
        return Some(w.routes.iter().any(|r| route_matches(r, pid, c, all)));
    }
    let endpoint = (!cfg.endpoints.is_empty())
        .then(|| cfg.endpoints.iter().any(|e| e.request_matches(c, all)));
    if endpoint == Some(true) || cfg.flows.is_empty() {
        return endpoint;
    }
    // A VID:PID can expose a legacy endpoint and a different, equally valid
    // HID flow. The numeric checks are shared with the runtime selector.
    let mut result = Some(false);
    for flow in &cfg.flows {
        match flow.request_layout(c, release) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => result = None,
        }
    }
    result.or(endpoint)
}

// Distinct channels may belong to a single receiver. Two collections
// claiming the same channel cannot be grouped using a numeric table alone.
enum Channels {
    Missing,
    Matched,
    Ambiguous,
}

fn channels(
    layouts: &[RequestInterface],
    index: impl Fn(&RequestInterface) -> Option<usize>,
) -> Channels {
    let mut seen = BTreeSet::new();
    for i in layouts.iter().filter_map(index) {
        if !seen.insert(i) {
            return Channels::Ambiguous;
        }
    }
    if seen.is_empty() {
        Channels::Missing
    } else {
        Channels::Matched
    }
}

fn indexed_channels(p: &super::logitech::Indexed, layouts: &[RequestInterface]) -> Channels {
    channels(layouts, |c| p.channel([c.page, c.usage], || Some(c.sizes)))
}

fn known_request(
    vid: u16,
    pid: u16,
    layouts: &[RequestInterface],
    release: Option<u16>,
) -> (&'static str, Vec<String>) {
    let cfg = engine::config(&engine::key((vid, pid)));
    if shared(vid, pid, &cfg) {
        return ("shared-id", vec![]);
    }
    if layouts.iter().any(|c| !(0..=255).contains(&c.iface)) {
        return ("needs-info", vec![]);
    }
    if let Some(policy) = super::logitech::indexed(&cfg) {
        let status = match indexed_channels(policy, layouts) {
            Channels::Missing => "layout-mismatch",
            Channels::Ambiguous => "needs-review",
            Channels::Matched if policy.receiver_id(pid) => "shared-id",
            Channels::Matched => "layout-match",
        };
        return (status, vec![]);
    }
    let mut matched = false;
    for c in layouts {
        match known_layout(vid, pid, c, layouts, &cfg, release) {
            None => return ("id-only", vec![]),
            Some(true) if matched => return ("needs-review", vec![]),
            Some(true) => matched = true,
            Some(false) => {}
        }
    }
    (
        if matched {
            "layout-match"
        } else {
            "layout-mismatch"
        },
        vec![],
    )
}

// The two names below are output tokens consumed by the patch workflow.
// Only an existing same-vendor keyboard binding can supply a candidate.
fn keyboard_candidates(vid: u16, layouts: &[RequestInterface]) -> (BTreeSet<&'static str>, usize) {
    let db = engine::snapshot();
    let mut tables = BTreeSet::new();
    let mut matching = BTreeSet::new();
    let prefix = format!("{vid:04X}:");
    let extendible = super::models::sonix_vendor(vid);
    for (id, cfg) in db
        .configs
        .range(prefix.clone()..)
        .take_while(|(id, _)| id.starts_with(&prefix))
    {
        if cfg.icon != Some(crate::DeviceIcon::Keyboard) || super::custom::native::deleted(id) {
            continue;
        }
        if super::models::pair(id).is_none() {
            continue;
        }
        if extendible && !cfg.endpoints.is_empty() {
            for (index, c) in layouts.iter().enumerate() {
                if c.sizes.2 == 0
                    && cfg
                        .endpoints
                        .iter()
                        .any(|e| !e.usb_only && e.matches(c.iface, (c.page, c.usage), c.sizes))
                    && cfg.reports.iter().any(|name| {
                        db.wire(id, name).is_some_and(|w| {
                            w.transport.is_some() && w.collection == (c.page, c.usage)
                        })
                    })
                {
                    tables.insert("SONiX");
                    matching.insert(index);
                }
            }
        }
        for f in &cfg.flows {
            for (index, c) in layouts.iter().enumerate() {
                let (i, o, b) = c.sizes;
                if f.signature_layout(c.page, c.usage, [i, o, b]) {
                    tables.insert("BY");
                    matching.insert(index);
                }
            }
        }
    }
    (tables, matching.len())
}

fn wildcard(vid: u16, pid: u16, layouts: &[RequestInterface]) -> Option<(String, Channels)> {
    let id = format!("{vid:04X}:*");
    if super::custom::native::deleted(&id) {
        return None;
    }
    let cfg = engine::config(&id);
    let active = engine::snapshot();
    let base = active.adapters.get(&id)?;
    if let Some(policy) = super::logitech::indexed(&cfg) {
        return Some((
            base.name
                .strip_suffix(" (experimental)")
                .unwrap_or(&base.name)
                .to_owned(),
            indexed_channels(policy, layouts),
        ));
    }
    let matches = channels(layouts, |c| {
        cfg.endpoints
            .iter()
            .position(|s| s.brand.is_some() && s.request_matches(c, layouts))
            .or_else(|| {
                cfg.flows
                    .iter()
                    .position(|f| f.family_candidate(pid, c, layouts))
                    .map(|i| i + cfg.endpoints.len())
            })
    });
    let label = if cfg.endpoints.is_empty() {
        base.name.as_str()
    } else {
        base.adapter.as_str()
    };
    Some((label.to_owned(), matches))
}

fn discover_routes(id: (u16, u16), layouts: &[RequestInterface], families: &mut BTreeSet<String>) {
    use super::mice::{Scope, discovery};
    for scope in [Scope::Direct, Scope::Group] {
        let Some(key) = discovery(id, scope) else {
            continue;
        };
        let Some(w) = engine::config(&key).wireless else {
            continue;
        };
        if w.routes
            .iter()
            .any(|r| layouts.iter().any(|c| route_matches(r, id.1, c, layouts)))
        {
            families.insert(key.strip_prefix("auto:").unwrap_or(&key).to_owned());
        }
    }
}

/// A layout is evidence for triage, never permission to poll a new receiver.
pub fn request_match(
    vid: u16,
    pid: u16,
    layouts: &[RequestInterface],
) -> (&'static str, Vec<String>) {
    request_match_with_release(vid, pid, layouts, None)
}

/// Consider a single HID revision only when the request supplied one.
pub fn request_match_with_release(
    vid: u16,
    pid: u16,
    layouts: &[RequestInterface],
    release: Option<u16>,
) -> (&'static str, Vec<String>) {
    let plain = |status| (status, vec![]);
    if matches!(vid, 0 | 0xffff) || matches!(pid, 0 | 0xffff) || layouts.is_empty() {
        return plain("needs-info");
    }
    if super::profile_policy::reserved((vid, pid)) {
        return plain("needs-review");
    }
    let reserved = super::matched(vid, pid);
    if reserved && !super::custom::native::binding((vid, pid)).ends_with(":*") {
        return known_request(vid, pid, layouts, release);
    }
    // A standard power collection does not justify a vendor query. Metadata
    // alone cannot establish that it actually contains a battery percentage.
    if layouts
        .iter()
        .any(|c| matches!(c.page, 0x84 | 0x85) || (c.page, c.usage) == (6, 0x20))
    {
        return plain("standard");
    }
    let keyboard = layouts.iter().any(|c| (c.page, c.usage) == (1, 6));
    let (tables, count) = keyboard_candidates(vid, layouts);
    let mut families = BTreeSet::new();
    discover_routes((vid, pid), layouts, &mut families);
    for c in layouts {
        let usage = (c.page, c.usage);
        if let Some(name) = super::autodetect::family((vid, pid), c.iface, usage, c.sizes) {
            families.insert(name);
        }
    }
    let candidate = match wildcard(vid, pid, layouts) {
        Some((_, Channels::Ambiguous)) => return plain("needs-review"),
        Some((name, Channels::Matched)) => Some(name),
        // The regular reader claims this family before experimental probes.
        // An incompatible family layout must not suggest an unreachable probe.
        _ if reserved => return plain("needs-capture"),
        _ => None,
    };
    if !tables.is_empty() {
        let status = if keyboard
            && tables.len() == 1
            && count == 1
            && families.is_empty()
            && candidate.is_none()
            && layouts.iter().all(|l| (0..=255).contains(&l.iface))
        {
            "pid-add"
        } else {
            "needs-review"
        };
        return (
            status,
            tables
                .into_iter()
                .map(str::to_owned)
                .chain(families)
                .collect(),
        );
    }
    if let Some(name) = candidate {
        if !families.is_empty() || layouts.iter().any(|c| !(0..=255).contains(&c.iface)) {
            return plain("needs-review");
        }
        return ("vendor", vec![name]);
    }
    let status = match families.len() {
        0 => "needs-capture",
        1 => "auto-detect",
        _ => "needs-review",
    };
    (status, families.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_collection_layouts_stay_distinct_without_instance_ids() {
        let mut caps = BTreeSet::new();
        for col in ["02", "03", "04", "02"] {
            let path = format!(r"\\?\HID#VID_35BB&PID_A226&MI_03&COL{col}#private&colCD#guid");
            caps.insert(format!(
                "if3 FF02:0002 64/64/0{}",
                collection_hint(path.as_bytes())
            ));
        }
        let info = describe(
            &BTreeSet::new(),
            "35BB:A226",
            &caps,
            &BTreeSet::from([0x0100]),
        );
        assert_eq!(info.matches("if3 FF02:0002 64/64/0 col").count(), 3);
        assert!(!info.contains("private") && !info.contains("CD"));
        assert_eq!(
            collection_hint(br"\\?\hid#vid_1234&pid_5678&col0a#unit"),
            " col0A"
        );
        for path in [
            r"\\?\hid#VID_1234&PID_5678#private&col03",
            r"\\?\hid#vid_1234&col011",
            r"\\?\hid#vid_1234&col0z",
            "col01",
            "",
        ] {
            assert_eq!(collection_hint(path.as_bytes()), "");
        }
    }

    #[test]
    #[ignore = "metadata only, requires a stable Windows HID inventory"]
    fn attached_support_drafts_keep_interface_owners_local() {
        use crate::hid::{access, discovery};
        let _watch = discovery::watch_inventory();
        let api = discovery::api().unwrap();
        let pairs: BTreeSet<_> = api
            .device_list()
            .map(|d| (d.vendor_id(), d.product_id()))
            .collect();
        let counters = || {
            pairs
                .iter()
                .map(|pair| serde_json::to_value(access::counters(*pair)).unwrap())
                .collect::<Vec<_>>()
        };
        let before = counters();
        let expected = hid_candidates(&api, &[]);
        // Uncached report sizes require a metadata-only handle. They must
        // never cause a transfer and subsequent scans reuse this metadata.
        let hydrated = counters();
        let mut opened = 0;
        for (a, b) in before.iter().zip(&hydrated) {
            for key in ["enumerations", "reads", "writes"] {
                assert_eq!(a[key], b[key]);
            }
            opened += b["opens"].as_u64().unwrap_or(0) - a["opens"].as_u64().unwrap_or(0);
        }
        assert!(opened <= api.device_list().count() as u64);
        assert!(!expected.is_empty());
        let public = serde_json::to_value(&expected).unwrap();
        for _ in 0..8 {
            let scanned = discovery::api().unwrap();
            assert!(std::sync::Arc::ptr_eq(&api, &scanned));
            assert_eq!(
                serde_json::to_value(hid_candidates(&scanned, &[])).unwrap(),
                public
            );
        }
        let owner = discovery::request_owners(&api);
        let report = public.to_string();
        for d in api.device_list() {
            if let (Some(token), _) = owner(d) {
                assert!(!report.contains(&token));
            }
        }
        for row in &expected {
            assert_eq!(row.info.matches("VID:PID ").count(), 1);
            assert!(!row.info.contains("\\?\\") && !row.info.contains("HID#"));
            assert!(row.info.len() + "\nDevice type: microphone".len() <= 1024);
        }
        assert_eq!(hydrated, counters());
        println!(
            "reports={} incomplete={} metadata_opens={opened} repeated_scans=8",
            expected.len(),
            expected
                .iter()
                .filter(|r| r.info.contains("HID scope: incomplete"))
                .count()
        );
    }

    #[test]
    fn bluetooth_metadata_is_not_a_reading_and_does_not_change_interface_lines() {
        let mut group = Interfaces::default();
        let base = "if? 0001:0002 47/0/2";
        let draft = |g: &Interfaces| {
            let mut info = base.to_owned();
            g.append_battery(&mut info);
            info
        };
        assert_eq!(
            draft(&group),
            format!("{base}\nHID battery caps: none declared")
        );
        group.unreadable = true;
        assert_eq!(
            draft(&group),
            format!("{base}\nHID battery caps: unreadable")
        );
        let field = "input 12 0085:0065 0..255";
        group.battery.insert(field.into());
        assert_eq!(
            draft(&group),
            format!("{base}\nHID battery caps: partial; {field}")
        );
        group.unreadable = false;
        assert_eq!(draft(&group), format!("{base}\nHID battery caps: {field}"));
    }

    #[test]
    fn composite_bluetooth_draft_stays_in_budget_with_whole_caps() {
        let group = Interfaces {
            unreadable: true,
            kinds: BTreeSet::from(["mouse", "keyboard", "controller", "telephony", "digitizer"]),
            releases: BTreeSet::from([65535]),
            caps: (0..24)
                .map(|n| format!("if2147483647 FFFF:FFFF 65535/65535/65535 col{n:02X}"))
                .collect(),
            battery: (0..32)
                .map(|n| format!("feature {n:02X} 0085:0065 -2147483648..2147483647"))
                .collect(),
            ..Default::default()
        };
        let mut text = describe(&group.kinds, "0001:0002", &group.caps, &group.releases);
        text.push_str("\nHID scope: incomplete");
        group.append_battery(&mut text);
        assert!(text.contains("partial; feature 00 0085:0065 -2147483648..2147483647"));
        assert!(text.ends_with("; ...") && text.contains(" more\n"));
        assert!(text.len() + "\nDevice type: microphone".len() <= 1024);
    }

    #[test]
    fn large_composite_requests_keep_battery_collections_and_mark_the_omission() {
        let mut caps: BTreeSet<_> = (0..24)
            .map(|i| format!("if0 0001:0006 9/2/0 col{i:02X}"))
            .collect();
        for page in ["FF00:000E", "0084:0004", "0085:0020", "0006:0020"] {
            caps.insert(format!("if9 {page} 32/32/0"));
        }
        let report = describe(&BTreeSet::new(), "1234:ABCD", &caps, &BTreeSet::from([1]));
        assert_eq!(report.matches("\nif9 ").count(), 4);
        assert_eq!(report.matches("\nif0 ").count(), 12);
        assert!(report.contains("+ 12 more"));
        assert!(report.len() + "\nHID scope: incomplete\nDevice type: microphone".len() <= 1024);
    }

    #[test]
    fn report_metadata_is_scoped_and_deduplicated() {
        let caps = BTreeSet::from([
            "if1 FF00:0001 64/64/0".to_string(),
            "if1 FF00:0001 64/64/0".to_string(),
        ]);
        let report = describe(
            &BTreeSet::from(["mouse"]),
            "1234:ABCD",
            &caps,
            &BTreeSet::from([0x0102, 0x0110]),
        );
        assert!(report.contains("HID release: 0102, 0110"));
        assert!(report.contains("VID:PID 1234:ABCD"));
        assert!(report.contains("HID usages: mouse"));
        assert_eq!(report.matches("if1").count(), 1);
        for name in [
            r"HID\VID_1234",
            "AA:BB:CC:DD:EE:FF",
            "Headset (AA-BB-CC-DD-EE-FF)",
            "new\nline",
        ] {
            assert!(clean_name(name).is_empty());
        }
        assert_eq!(clean_name("耳机 Pro+"), "耳机 Pro+");
    }
    fn iface(iface: i32, page: u16, usage: u16, sizes: (u16, u16, u16)) -> RequestInterface {
        RequestInterface {
            iface,
            page,
            usage,
            sizes,
        }
    }
    #[test]
    fn keyboard_vendor_page_does_not_imply_a_mouse_query_channel() {
        // A shared VID and a 32-byte report do not establish an F7 or duplex mouse endpoint.
        for pid in [0x1020, 0x3020] {
            let (status, _) = request_match(0x3151, pid, &[iface(2, 0xff00, 0x000e, (32, 32, 0))]);
            assert!(
                matches!(status, "needs-capture" | "needs-review" | "layout-mismatch"),
                "3151:{pid:04X} {status}"
            );
        }
    }
    #[test]
    fn numeric_hid_flows_and_legacy_endpoints_share_the_same_id() {
        // Raigor's battery collection alone cannot prove mouse vs keyboard.
        assert_eq!(request_kind(0x32c2, 0x0018), None);
        let near = |i, o| iface(1, 0xffa0, 2, (i, o, 0));
        for (i, o) in [(128, 128), (64, 64), (64, 256)] {
            assert_eq!(
                request_match(0x363c, 0xed00, &[near(i, o)]).0,
                "layout-match"
            );
        }
        assert_eq!(
            request_match(0x363c, 0xed00, &[near(64, 128)]).0,
            "layout-mismatch"
        );
        for (mi, status) in [(0, "layout-mismatch"), (1, "layout-match")] {
            assert_eq!(
                request_match(0x258a, 0x0138, &[iface(mi, 0xff02, 2, (8, 0, 520))]).0,
                status
            );
        }
        // Report D0 or E0 is essential and is absent from a request form.
        assert_eq!(
            request_match(0x35bb, 0xa008, &[iface(1, 0xff02, 2, (64, 64, 0))]).0,
            "id-only"
        );
        assert_eq!(
            request_match(0x320f, 0x22ba, &[iface(1, 0xff1c, 0x92, (64, 64, 0))]).0,
            "shared-id"
        );
    }
    #[test]
    fn shared_identifiers_are_selected_by_rule_conditions() {
        let layouts = [
            iface(0, 1, 6, (9, 2, 0)),
            iface(2, 0xff60, 0x61, (33, 33, 0)),
        ];
        for (v, p) in [
            (0xa8a5, 0x2255),
            (0x3837, 0x1015),
            (0x1915, 0x0723),
            (0x1d57, 0xfa60),
            (0x2516, 0x01b7),
            (0x3434, 0xd030),
            (0x3367, 0x1970),
            (0x3554, 0xfb40),
            (0x36b0, 0x3002),
            (0x320f, 0x22a0),
            (0x05ac, 0x024f),
            (0x2dc8, 0x202e),
            (0x2dc8, 0x2028),
            (0x10d6, 0xb011),
            (0x38a6, 0x0001),
            (0x320f, 0x5055),
        ] {
            assert_eq!(
                request_match(v, p, &layouts).0,
                "shared-id",
                "{v:04X}:{p:04X}"
            );
            assert_eq!(request_kind(v, p), None);
        }
        assert_eq!(request_match(0x36b0, 0x3004, &layouts).0, "id-only");
        assert_eq!(request_match(0x3434, 0xd032, &layouts).0, "layout-match");
        assert_eq!(request_kind(0x3434, 0xd032), Some("mouse"));
    }
    #[test]
    fn lookup_category_comes_from_the_decoder_instead_of_the_library_icon() {
        assert_eq!(request_kind(0x1532, 0x0a49), Some("headset"));
        assert_eq!(request_kind(0x0b05, 0x1ace), None);
    }
    #[test]
    fn unknown_ids_require_a_vendor_rule_and_its_report_sizes() {
        let keyboard = || iface(0, 1, 6, (9, 2, 0));
        let raw = || iface(2, 0xff60, 0x61, (33, 33, 0));
        let by = || iface(1, 0xff02, 2, (20, 20, 0));
        let id = 0xbeef;
        assert_eq!(
            request_match(0x342d, id, &[keyboard(), raw()]),
            ("pid-add", vec!["SONiX".to_owned()])
        );
        assert_eq!(
            request_match(0x41e4, id, &[keyboard(), by()]),
            ("pid-add", vec!["BY".to_owned()])
        );
        assert_eq!(
            request_match(0x342d, id, &[keyboard(), raw(), raw()]).0,
            "needs-review"
        );
        assert_eq!(request_match(0x41e4, id, &[by()]).0, "needs-review");
        assert_ne!(
            request_match(0x41e4, id, &[keyboard(), iface(1, 0xff02, 2, (20, 19, 0))]).0,
            "pid-add"
        );
        assert_ne!(request_match(0x1234, id, &[keyboard(), by()]).0, "pid-add");
        assert_eq!(
            request_match(0x3434, id, &[keyboard(), raw()]),
            ("vendor", vec!["Keychron".to_owned()])
        );
        assert_ne!(
            request_match(
                0x3434,
                id,
                &[keyboard(), iface(2, 0xff60, 0x61, (32, 33, 0))]
            )
            .0,
            "vendor"
        );
        assert_eq!(
            request_match(
                0x046d,
                0xc542,
                &[keyboard(), iface(1, 0xff00, 1, (7, 7, 0))]
            ),
            ("vendor", vec!["Logitech HID++".to_owned()])
        );
        assert_eq!(
            request_match(0x1234, id, &[keyboard(), iface(1, 0xff02, 2, (17, 17, 0))]).0,
            "auto-detect"
        );
    }
    #[test]
    fn wildcard_flow_never_claims_an_exact_id_or_ignores_receiver_requirements() {
        let receiver = |i, o, f| iface(2, 0xff01, 1, (i, o, f));
        let audio = |usage, i, o| iface(3, 0xff00, usage, (i, o, 0));
        for (v, p, layouts, status) in [
            (0x5253, 0x1019, vec![receiver(65, 65, 65)], "vendor"),
            (0x5253, 0x1019, vec![receiver(0, 0, 1024)], "vendor"),
            (0x5253, 0x1019, vec![receiver(65, 65, 64)], "needs-capture"),
            (
                0x5253,
                0x1019,
                vec![receiver(65, 65, 1025)],
                "needs-capture",
            ),
            (0x5253, 0x1019, vec![audio(1, 65, 65)], "needs-capture"),
            (
                0x5253,
                0x1019,
                vec![receiver(65, 65, 65), receiver(65, 65, 65)],
                "needs-review",
            ),
            (0x0b0e, 0x2e51, vec![audio(5, 64, 64)], "vendor"),
            (
                0x0b0e,
                0x2e51,
                vec![audio(1, 64, 64), audio(5, 65, 65)],
                "vendor",
            ),
            (0x0b0e, 0x2e51, vec![audio(1, 64, 0)], "needs-capture"),
            (0x0b0e, 0x1000, vec![audio(5, 64, 64)], "needs-capture"),
        ] {
            assert_eq!(request_match(v, p, &layouts).0, status, "{v:04X}:{p:04X}");
        }
    }

    #[test]
    fn revision_locked_flow_checks_the_provided_revision_before_retiring_a_trial() {
        let layouts = [iface(0, 1, 2, (8, 0, 0)), iface(2, 0xffff, 2, (0, 0, 65))];
        let status = |rev| request_match_with_release(0x374a, 0xa337, &layouts, rev).0;
        assert_eq!(status(None), "id-only");
        assert_eq!(status(Some(0x0800)), "layout-match");
        assert_eq!(status(Some(0x0801)), "layout-mismatch");
    }

    #[test]
    fn exact_and_ranged_feature_routes_ignore_unrelated_collections_in_either_order() {
        let receiver = |len| iface(2, 0xff01, 1, (65, 65, len));
        let pointer = || iface(0, 1, 2, (8, 0, 0));
        for pid in [0x1020, 0x1021] {
            for (layouts, expected) in [
                (vec![pointer(), receiver(65)], "layout-match"),
                (vec![receiver(65), pointer()], "layout-match"),
                (vec![receiver(65), receiver(65)], "needs-review"),
                (vec![pointer(), receiver(1024)], "id-only"),
                (vec![pointer(), receiver(64)], "layout-mismatch"),
                (vec![receiver(1025)], "layout-mismatch"),
                (vec![pointer()], "layout-mismatch"),
            ] {
                assert_eq!(request_match(0x5253, pid, &layouts).0, expected);
            }
        }
    }

    #[test]
    fn indexed_request_uses_the_reader_layout_and_distinguishes_receiver_channels() {
        let mouse = || iface(0, 1, 2, (8, 0, 0));
        let short = || iface(1, 0xff00, 1, (7, 7, 0));
        let long = || iface(1, 0xff00, 2, (20, 20, 0));
        for (pid, ok, wrong) in [
            (0xc542, "vendor", "needs-capture"),
            (0xc534, "shared-id", "layout-mismatch"),
        ] {
            for layouts in [
                vec![mouse()],
                vec![iface(1, 0xff00, 1, (6, 7, 0))],
                vec![iface(1, 0xff00, 2, (20, 19, 0))],
                vec![iface(1, 0xff00, 2, (20, 21, 0))],
                vec![iface(1, 0xff00, 1, (7, 0, 7))],
                vec![iface(1, 0xff00, 3, (20, 20, 0))],
            ] {
                assert_eq!(request_match(0x046d, pid, &layouts).0, wrong);
            }
            for layouts in [
                vec![mouse(), short()],
                vec![long()],
                vec![short(), long()],
                vec![iface(2, 0xff00, 2, (32, 20, 0))],
            ] {
                assert_eq!(request_match(0x046d, pid, &layouts).0, ok);
            }
            assert_eq!(
                request_match(0x046d, pid, &[short(), short()]).0,
                "needs-review"
            );
        }
    }
    #[test]
    fn request_checks_all_required_sibling_descriptors() {
        let primary = || iface(2, 0xff60, 97, (33, 33, 0));
        assert_eq!(request_match(0x388d, 2, &[primary()]).0, "layout-mismatch");
        for peer in [
            iface(0, 1, 0, (64, 63, 0)),
            iface(1, 1, 0, (64, 64, 0)),
            iface(0, 1, 1, (64, 64, 0)),
        ] {
            assert_eq!(
                request_match(0x388d, 2, &[primary(), peer]).0,
                "layout-mismatch"
            );
        }
        assert_eq!(
            request_match(0x388d, 2, &[primary(), iface(0, 1, 0, (64, 64, 0))]).0,
            "layout-match"
        );
    }
    #[test]
    fn direct_discovery_requires_the_complete_layout() {
        let mut routes = BTreeSet::new();
        discover_routes(
            (0x3151, 0xbeef),
            &[iface(2, 0xffff, 2, (0, 0, 64))],
            &mut routes,
        );
        assert!(routes.is_empty());
        discover_routes(
            (0x3151, 0xbeef),
            &[iface(2, 0xffff, 2, (0, 0, 65))],
            &mut routes,
        );
        assert_eq!(routes, BTreeSet::from(["ajazz-3151".to_string()]));
    }
}
