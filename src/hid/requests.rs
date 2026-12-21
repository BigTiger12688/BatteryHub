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

fn describe(kinds: &BTreeSet<&str>, ids: &str, caps: &BTreeSet<String>) -> String {
    let mut text = format!("BatteryHub {} · Windows", env!("CARGO_PKG_VERSION"));
    if !kinds.is_empty() {
        text.push_str(&format!(
            "\nType: {}",
            kinds.iter().copied().collect::<Vec<_>>().join(" / ")
        ));
    }
    if !ids.is_empty() {
        text.push_str(&format!("\nVID:PID {ids}"));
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
            info: describe(&group.kinds, &ids, &group.caps),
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
            info: describe(&BTreeSet::new(), "", &BTreeSet::new()),
            suggested: false,
        });
    }
    out.sort_by_key(|d| (!d.suggested, d.model.is_empty(), d.model.to_lowercase()));
    out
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
        let report = describe(&BTreeSet::from(["mouse"]), "1234:ABCD", &caps);
        assert!(report.contains("VID:PID 1234:ABCD"));
        assert!(report.contains("Type: mouse"));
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
