//! Read the original Windows viewer's battery_history.tsv. Users select the
//! old and new keys explicitly because device identities can change across
//! drivers. This module never modifies either application's files.

use crate::history::{History, Point, RETENTION, valid_key, valid_time};
use std::{
    collections::BTreeMap,
    env,
    fs::File,
    io::{ErrorKind, Read},
    path::PathBuf,
};

const MAX_BYTES: u64 = 4 * 1024 * 1024;
type Readings = BTreeMap<String, Vec<Point>>;

#[derive(Clone, Debug)]
pub struct Source {
    pub key: String,
    pub count: usize,
    pub last_time: i64,
    pub last_percent: i32,
}

fn decode_key(hex: &str) -> Option<String> {
    // Upstream encodes each Windows wchar_t as eight hexadecimal characters.
    // Decoding UTF-16 as a whole preserves supplementary characters.
    if hex.is_empty()
        || hex.len() > 256 * 8
        || !hex.len().is_multiple_of(8)
        || !hex.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    let words: Option<Vec<_>> = hex
        .as_bytes()
        .as_chunks::<8>()
        .0
        .iter()
        .map(|chunk| u16::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok())
        .collect();
    let key = String::from_utf16(&words?).ok()?;
    (valid_key(&key) && !key.chars().any(char::is_control)).then_some(key)
}

fn decode_row(row: &[u8], now: i64) -> Option<(String, Point)> {
    // Ignore the unfinished last line if the original viewer is appending.
    let line = std::str::from_utf8(row.strip_suffix(b"\n")?).ok()?;
    let mut columns = line.trim_end_matches('\r').split('\t');
    let time: i64 = columns.next()?.parse().ok()?;
    if !valid_time(time) || !(now.saturating_sub(RETENTION)..=now).contains(&time) {
        return None;
    }
    let key = decode_key(columns.next()?)?;
    let percent: i32 = columns.next()?.parse().ok()?;
    let charging = match columns.next()? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    if columns.next().is_some() || !(0..=100).contains(&percent) {
        return None;
    }
    Some((
        key,
        Point {
            time,
            percent,
            charging,
            gap: false,
        },
    ))
}

fn parse(bytes: &[u8], now: i64) -> Readings {
    let mut readings = Readings::new();
    for row in bytes.split_inclusive(|b| *b == b'\n') {
        if let Some((key, point)) = decode_row(row, now) {
            readings.entry(key).or_default().push(point);
        }
    }
    for samples in readings.values_mut() {
        samples.sort_by_key(|p| p.time);
        samples.dedup_by_key(|p| p.time);
    }
    readings
}

fn read(now: i64) -> Result<Readings, String> {
    let root = env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA unavailable")?;
    let file = PathBuf::from(root)
        .join("WirelessBattery")
        .join("battery_history.tsv");
    let input = match File::open(file) {
        Ok(input) => input,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Readings::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut bytes = Vec::new();
    input
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Legacy history exceeds 4 MiB".into());
    }
    Ok(parse(&bytes, now))
}

pub fn sources(now: i64) -> Result<Vec<Source>, String> {
    let mut sources: Vec<_> = read(now)?
        .into_iter()
        .filter_map(|(key, samples)| {
            let last = samples.last()?;
            Some(Source {
                key,
                count: samples.len(),
                last_time: last.time,
                last_percent: last.percent,
            })
        })
        .collect();
    sources.sort_by_key(|s| std::cmp::Reverse(s.last_time));
    Ok(sources)
}

pub fn import(
    history: &mut History,
    old_key: &str,
    new_key: &str,
    now: i64,
) -> Result<usize, String> {
    if !valid_key(new_key) {
        return Err("Invalid destination device key".into());
    }
    let rows = read(now)?;
    let samples = rows
        .get(old_key)
        .ok_or("No recent samples for the selected key")?;
    Ok(history.merge_legacy(new_key, samples))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Device;

    const NOW: i64 = 1_795_000_000;

    fn line(key: &str, at: i64, percent: i32, state: i32) -> String {
        let encoded: String = key.encode_utf16().map(|w| format!("{w:08X}")).collect();
        format!("{at}\t{encoded}\t{percent}\t{state}\r\n")
    }

    #[test]
    fn decodes_unicode_and_discards_bad_rows_independently() {
        let key = "耳机:🎧";
        let bytes = [
            line(key, NOW, 89, 0),
            line(key, NOW, 89, 0),
            line(key, NOW - 1800, 95, 1),
            line(key, NOW - RETENTION - 1, 99, 1),
            line(key, NOW - 3600, 101, 0),
            line(key, NOW + 1, 90, 1),
            line(key, NOW - 5400, 70, 2),
            line("bad\nkey", NOW, 75, 0),
            "1794000000\t00000041\t33\t0".into(),
        ]
        .concat();
        let parsed = parse(bytes.as_bytes(), NOW);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[key].len(), 2);
        assert_eq!(parsed[key][0].percent, 95);
        assert!(parsed[key][0].charging);
        assert_eq!(decode_key("0000D800"), None);
        assert_eq!(decode_key("00000000"), None);
        assert_eq!(decode_key("INVALID!"), None);
    }

    #[test]
    fn manual_mapping_preserves_current_readings_and_is_idempotent() {
        let data = [
            line("old", NOW - 3600, 60, 0),
            line("other", NOW - 1800, 30, 1),
            line("old", NOW - 1, 75, 1),
            line("old", NOW, 14, 0),
        ]
        .concat();
        let parsed = parse(data.as_bytes(), NOW);
        let d = Device {
            key: "new".into(),
            percent: 56,
            ..Default::default()
        };
        let mut history = History::default();
        history.record(&d, NOW);
        assert_eq!(history.merge_legacy(&d.key, &parsed["old"]), 1);
        assert_eq!(history.merge_legacy(&d.key, &parsed["old"]), 0);
        let summary = history.summary(&d, NOW, 1);
        assert_eq!(summary.count, 2);
        assert_eq!(summary.latest, Some(56));
        assert_eq!(summary.change, Some(-4));
    }
}
