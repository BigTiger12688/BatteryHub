//! On-demand device metadata for a support request. No HID reports, protocol
//! probes, serial numbers, instance paths, battery history or AI task data.
use super::{HidApi, lengths, product, safety};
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
        for line in caps.iter().take(16) {
            text.push('\n');
            text.push_str(line);
        }
        if caps.len() > 16 {
            text.push_str(&format!("\n+ {} more", caps.len() - 16));
        }
    }
    text
}

pub fn support_candidates() -> Vec<Candidate> {
    let missing = safety::unsupported();
    let mut groups = BTreeMap::<_, Interfaces>::new();
    if let Ok(api) = HidApi::new() {
        for dev in api.device_list().filter(|d| !safety::blocked(d)) {
            let link = match dev.bus_type() {
                hidapi::BusType::Bluetooth => "Bluetooth",
                hidapi::BusType::Usb => "USB HID",
                _ => continue,
            };
            let group = groups
                .entry((dev.vendor_id(), dev.product_id(), link))
                .or_default();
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
            let sizes = lengths(dev)
                .map(|(i, o, f)| format!("{i}/{o}/{f}"))
                .unwrap_or_else(|| "?".into());
            let iface = dev.interface_number();
            let iface = if iface < 0 {
                "?".into()
            } else {
                iface.to_string()
            };
            group.caps.insert(format!(
                "if{iface} {:04X}:{:04X} {sizes}",
                dev.usage_page(),
                dev.usage()
            ));
        }
    }
    let mut out = Vec::new();
    for ((vid, pid, connection), group) in groups {
        let ids = format!("{vid:04X}:{pid:04X}");
        out.push(Candidate {
            suggested: missing.iter().any(|d| d.detail == ids) && connection == "USB HID",
            model: group.name,
            info: describe(&group.kinds, &ids, &group.caps, &group.releases),
            ids,
            connection,
        });
    }
    // Paired headsets and other non-HID devices need no HID collection.
    for name in crate::windows_devices::bluetooth_request_names() {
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
            info: describe(&BTreeSet::new(), "", &BTreeSet::new(), &BTreeSet::new()),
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
    use super::models::{self, Driver::*};
    match models::lookup(vid, pid)?.driver {
        Vgn { family, .. } => Some(family.kind()),
        Mouse { .. } | KeychronMouse | RazerMouse => Some("mouse"),
        Sonix { .. } | KeychronKeyboard | RazerKeyboard => Some("keyboard"),
        EightBitDo => Some("gamepad"),
        Logitech => None,
    }
}

/// Use the same collection checks as the reader where available. A native
/// driver without a descriptor predicate stays unverified, even for a known ID.
fn known_layout(vid: u16, pid: u16, c: &RequestInterface) -> Option<bool> {
    use super::models::{self, Driver};
    let usage = (c.page, c.usage);
    let (i, o, f) = c.sizes;
    if let Some(input) = super::profile_policy::shared((vid, pid)) {
        return Some(
            usage == input.collection
                && i == input.report.1
                && usize::from(o) == input.output.len(),
        );
    }
    if let Some(model) = super::vgn::model(vid, pid) {
        return Some(usage == model.family.usage() && model.family.supports(i, o, f));
    }
    if vid == 0x3434 && super::keychron::known(pid) {
        return Some(super::keychron::accepts_layout(pid, usage, c.sizes));
    }
    match models::lookup(vid, pid)?.driver {
        Driver::Sonix { interface } => Some(
            usage == (0xFF60, 0x61)
                && i == 33
                && o == 33
                && (interface < 0 || c.iface == interface),
        ),
        _ => None,
    }
}

fn known_request(
    vid: u16,
    pid: u16,
    layouts: &[RequestInterface],
) -> (&'static str, Vec<&'static str>) {
    let routes = super::models::polling_routes(vid, pid);
    // A composite keyboard/mouse HID descriptor is normal for a receiver.
    // Count driver routes, not generic input collections. Name-gated
    // receivers can also share an ID within a single family.
    if routes.len() > 1
        || super::keyboards::requires_product_name(vid, pid)
        || super::controllers::keyboard_or_controller(vid, pid)
        || super::sound_pad::requires_product_name(vid, pid)
        // PMO/VIA bridge and the name-filtered AULA dongle in shared::poll.
        || matches!((vid, pid), (0x36B0, 0x3002) | (0x320F, 0x22A0))
    {
        return ("shared-id", vec![]);
    }
    if layouts.iter().any(|c| !(0..=255).contains(&c.iface)) {
        return ("needs-info", vec![]);
    }
    let mut matched = false;
    for c in layouts {
        match known_layout(vid, pid, c) {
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

/// A layout is evidence for triage, never permission to poll a new receiver.
pub fn request_match(
    vid: u16,
    pid: u16,
    layouts: &[RequestInterface],
) -> (&'static str, Vec<&'static str>) {
    let plain = |status| (status, vec![]);
    if matches!(vid, 0 | 0xffff) || matches!(pid, 0 | 0xffff) || layouts.is_empty() {
        return plain("needs-info");
    }
    if super::profile_policy::reserved((vid, pid)) {
        return plain("needs-review");
    }
    if super::matched(vid, pid) {
        return known_request(vid, pid, layouts);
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
    let mut tables = BTreeSet::new();
    let mut families = BTreeSet::new();
    for c in layouts {
        let usage = (c.page, c.usage);
        if usage == (0xff60, 0x61) && c.sizes == (33, 33, 0) && super::models::sonix_vendor(vid) {
            tables.insert("SONiX");
        }
        if matches!(usage, (0xff02 | 0xff04, 2))
            && matches!(c.sizes, (20..=1024, 20..=1024, _))
            && matches!(vid, 0x3554 | 0x41e4)
        {
            tables.insert("BY");
        }
        if let Some(name) = super::autodetect::family((vid, pid), c.iface, usage, c.sizes) {
            families.insert(name);
        }
    }
    if !tables.is_empty() {
        let status = if keyboard && tables.len() == 1 && families.is_empty() {
            "pid-add"
        } else {
            "needs-review"
        };
        return (status, tables.into_iter().chain(families).collect());
    }
    if vid == 0x046d {
        return ("vendor", vec!["Logitech HID++"]);
    }
    if vid == 0x3434
        && layouts
            .iter()
            .any(|c| matches!((c.page, c.usage), (0xff60, 0x61) | (0xff0a, 1)))
    {
        return ("vendor", vec!["Keychron"]);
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
}
