//! Match independent observations, never derive a label from the bytes being tested.
use super::*;
#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
enum Unit {
    Percent,
    Bars(u16),
    Flag,
    Millivolts,
    State,
    Status,
}
use Unit::*;

const LEVELS: &[&str] = &[
    "empty", "critical", "low", "normal", "medium", "high", "full", "unknown", "offline",
];
const STATUSES: &[&str] = &[
    "normal", "offline", "sleeping", "charging", "full", "unknown", "error",
];
fn parse(item: &str) -> Option<(&str, Unit, u16)> {
    if !item.contains('=') && !item.ends_with(['%', '％']) {
        return None;
    }
    let (name, v) = item.rsplit_once('=').unwrap_or(("battery", item));
    if name.is_empty()
        || name.chars().count() > 24
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || "._-".contains(c))
    {
        return None;
    }
    let (unit, n) = if let Some(n) = v.strip_suffix('%').or_else(|| v.strip_suffix('％')) {
        (Percent, n.parse::<u16>().ok().filter(|n| *n <= 100)?)
    } else if let Some((n, total)) = v.split_once('/') {
        let total = total
            .parse::<u16>()
            .ok()
            .filter(|n| (1..=100).contains(n))?;
        (Bars(total), n.parse::<u16>().ok().filter(|n| *n <= total)?)
    } else if let Some(raw) = v.strip_suffix("mV").or_else(|| v.strip_suffix("mv")) {
        (Millivolts, raw.parse::<u16>().ok()?)
    } else if let Some(label) = v.strip_prefix("status:") {
        (Status, STATUSES.iter().position(|s| *s == label)? as u16)
    } else if let Some(pos) = LEVELS.iter().position(|s| *s == v) {
        (State, pos as u16)
    } else if item.contains('=') && matches!(v, "0" | "1") {
        (Flag, u16::from(v == "1"))
    } else {
        return None;
    };
    Some((name, unit, n))
}
fn items(label: &str) -> impl Iterator<Item = &str> {
    label
        .split([' ', ',', '，', ';', '；'])
        .filter(|s| !s.is_empty())
}
pub(in crate::assist) fn valid_label(label: &str) -> bool {
    let mut names = BTreeSet::new();
    !label.is_empty()
        && label.chars().count() <= 75
        && items(label).all(|s| parse(s).is_some_and(|(name, _, _)| names.insert(name)))
        && !names.is_empty()
}

// Labels are independent evidence only when supplied by a human. Preserve
// their provenance separately and never infer an observation from a packet.
pub(in crate::assist) fn compare_labels(label: &str, reading: &Value, src: &Value) -> Value {
    let mut matched = 0;
    let mut conflicts = Vec::new();
    let mut levels = Vec::new();
    let mut unchecked = 0;
    let parts = reading["batteries"].as_array().filter(|a| !a.is_empty());
    let count = parts.map_or(1, Vec::len);
    let mut seen = BTreeSet::new();
    for (name, unit, n) in items(label).filter_map(parse) {
        let (part, field) = name.rsplit_once('.').unwrap_or((name, ""));
        // Use ordinal keys even for parts with spaces or identical roles.
        let index = (0..count)
            .find(|i| part == format!("p{}", i + 1))
            .or_else(|| parts?.iter().position(|c| c["name"] == part));
        let Some(i) = index.or_else(|| {
            (count == 1
                && (part == "battery"
                    || matches!(part, "online" | "charge" | "full" | "mute" | "status")))
            .then_some(0)
        }) else {
            unchecked += 1;
            continue;
        };
        let key = if index.is_none() && part != "battery" {
            part
        } else {
            field
        };
        let cell = parts.map_or(reading, |p| &p[i]);
        let config = src["batteries"].get(i).unwrap_or(src);
        let flag = |property: &str| {
            let via_status = config["status"]["states"].as_array().is_some_and(|states| {
                states.iter().any(|s| {
                    s["label"]
                        == match key {
                            "charge" => "charging",
                            "full" => "full",
                            "online" => "offline",
                            _ => "",
                        }
                })
            });
            let available = (config[key].is_object() || via_status)
                && (key == "online" || cell["online"] != false);
            available
                .then(|| cell[property].as_bool())
                .flatten()
                .map(|b| b == (n == 1))
        };
        let good = match (key, unit) {
            ("", Percent) => Some(cell["percent"].as_u64() == Some(u64::from(n))),
            ("", Bars(max)) => Some(
                cell["level"]
                    .as_str()
                    .is_some_and(|v| v == format!("{n}/{max}")),
            ),
            ("", State) => Some(
                cell["level"]
                    .as_str()
                    .is_some_and(|v| v.eq_ignore_ascii_case(LEVELS[n as usize])),
            ),
            ("charge", Flag) => flag("charging"),
            ("online", Flag) => flag("online"),
            ("full", Flag) => flag("full"),
            ("mute", Flag) => flag("muted"),
            ("status", Status) => cell["status"].as_str().map(|v| v == STATUSES[n as usize]),
            _ => None,
        };
        if good.is_some() && (!seen.insert((i, key)) || good == Some(false)) {
            conflicts.push(format!(
                "p{}{}",
                i + 1,
                if key.is_empty() {
                    String::new()
                } else {
                    format!(".{key}")
                }
            ));
        } else if good == Some(true) {
            if key.is_empty() {
                levels.push(i + 1)
            }
            matched += 1;
        } else {
            unchecked += 1;
        }
    }
    json!({"matched":matched,"conflicts":conflicts,"unchecked":unchecked,"levelParts":levels})
}

type Rows<'a> = Vec<(u16, &'a [u8])>;
/// Keep the best-supported interpretation per offset. Alternatives on different
/// offsets stay visible; fixed high bits do not prove which flags they encode.
fn numeric(unit: Unit, offset: usize, rows: &Rows<'_>) -> Option<Value> {
    if unit == Millivolts {
        if offset + 1 >= rows[0].1.len() {
            return None;
        }
        for (encoding, le) in [("u16le", true), ("u16be", false)] {
            if rows.iter().all(|&(n, d)| {
                let bytes = [d[offset], d[offset + 1]];
                n == if le {
                    u16::from_le_bytes(bytes)
                } else {
                    u16::from_be_bytes(bytes)
                }
            }) {
                return Some(
                    json!({"offset":offset,"mask":65535,"encoding":encoding,"calibrationRequired":true}),
                );
            }
        }
        return None;
    }
    let max = if let Bars(n) = unit { n } else { 100 };
    let width = 16 - max.leading_zeros();
    for inverted in [false, true] {
        for bits in (width..=8).rev() {
            for shift in 0..=8 - bits {
                let mask = (((1u16 << bits) - 1) << shift) as u8;
                if rows.iter().all(|&(n, d)| {
                    u16::from((d[offset] & mask) >> shift) == if inverted { max - n } else { n }
                }) {
                    return Some(
                        json!({"offset":offset,"mask":mask,"max":max,"encoding":"u8","inverted":inverted}),
                    );
                }
            }
        }
    }
    if unit == Percent {
        for (encoding, range) in [
            ("u8", 255),
            ("u16le", 1000),
            ("u16be", 1000),
            ("u16le", 10000),
            ("u16be", 10000),
        ] {
            if encoding != "u8" && offset + 1 >= rows[0].1.len() {
                continue;
            }
            if rows.iter().all(|&(n, d)| {
                let raw = u32::from(match encoding {
                    "u16le" => u16::from_le_bytes([d[offset], d[offset + 1]]),
                    "u16be" => u16::from_be_bytes([d[offset], d[offset + 1]]),
                    _ => d[offset].into(),
                });
                raw <= range && (raw * 100 + range / 2) / range == u32::from(n)
            }) {
                return Some(
                    json!({"offset":offset,"mask":if encoding=="u8"{255}else{65535},
                    "encoding":encoding,"max":range,"inverted":false,"scaled":true}),
                );
            }
        }
    }
    None
}
/// Find a byte (or contiguous subfield) with a stable one-to-one codebook.
/// If multiple different bits explain the states, do not decide between them.
fn codes(unit: Unit, offset: usize, rows: &Rows<'_>) -> Vec<Value> {
    let names = if unit == State { LEVELS } else { STATUSES };
    let mut out = vec![];
    for width in (1..=8).rev() {
        for shift in 0..=8 - width {
            let mask = (((1u16 << width) - 1) << shift) as u8;
            let mut mapping = BTreeMap::new();
            let mut seen = BTreeMap::new();
            if rows.iter().all(|&(value, data)| {
                let raw = (data[offset] & mask) >> shift;
                mapping.insert(raw, value).is_none_or(|old| old == value)
                    && seen.insert(value, raw).is_none_or(|old| old == raw)
            }) {
                let states = mapping
                    .iter()
                    .map(|(&raw, &value)| json!({"raw":raw,"label":names[value as usize]}))
                    .collect::<Vec<_>>();
                out.push(json!({"offset":offset,"mask":mask,"states":states}));
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    out
}

pub(super) fn fields(g: &Group, labels: &BTreeMap<u64, &str>) -> Vec<Value> {
    let mut refs = BTreeMap::<_, Rows>::new();
    for (seq, _, _, data) in &g.rows {
        for (name, unit, n) in items(labels[seq]).filter_map(parse) {
            refs.entry((name, unit)).or_default().push((n, data));
        }
    }
    refs.into_iter()
        .take(16)
        .map(|((name, unit), rows)| match_observation(name, unit, &rows))
        .collect()
}

fn match_observation(name: &str, unit: Unit, rows: &Rows<'_>) -> Value {
    let distinct = rows.iter().map(|r| r.0).collect::<BTreeSet<_>>().len();
    let mut positions = Vec::new();
    let mut matches = 0;
    let mut record = |v: Value| {
        matches += 1;
        if positions.len() < 8 {
            positions.push(v);
        }
    };
    if distinct >= 2 {
        for offset in 1..rows[0].1.len() {
            let fixed = rows.iter().all(|r| r.1[offset] == rows[0].1[offset]);
            if fixed
                && (!matches!(unit, Percent | Millivolts)
                    || rows
                        .iter()
                        .all(|r| r.1.get(offset + 1) == rows[0].1.get(offset + 1)))
            {
                continue;
            }
            match unit {
                Flag => {
                    for bit in 0..8 {
                        let mask = 1u8 << bit;
                        let inverted = (rows[0].1[offset] & mask != 0) ^ (rows[0].0 == 1);
                        if rows
                            .iter()
                            .all(|&(n, d)| (d[offset] & mask != 0) ^ inverted == (n == 1))
                        {
                            record(json!({"offset":offset,"mask":mask,"inverted":inverted}));
                        }
                    }
                }
                State | Status => codes(unit, offset, rows).into_iter().for_each(&mut record),
                _ => {
                    if let Some(v) = numeric(unit, offset, rows) {
                        record(v)
                    }
                }
            }
        }
    }
    let key = match unit {
        Percent => "percent",
        Bars(_) => "bars",
        Flag => "flag",
        Millivolts => "mV",
        State => "state",
        Status => "status",
    };
    json!({"name":name,"unit":key,"distinct":distinct,"matches":matches,"positions":positions})
}
