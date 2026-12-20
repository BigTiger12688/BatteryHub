//! Only read the connected phone's battery from the local Phone Link card.
//! Layout and localized messages follow upstream phonelink_protocol.h.
use crate::Device;
use serde::Deserialize;
use std::{fs::File, io::Read, path::PathBuf};

#[derive(Deserialize, Default)]
#[serde(default)]
struct Card {
    speak: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    tooltip: Option<String>,
    text: Option<String>,
    body: Vec<Card>,
    columns: Vec<Card>,
    items: Vec<Card>,
}

fn tooltip(s: &str, ja: bool) -> Option<(i32, bool)> {
    let rest = s.strip_prefix(if ja {
        "バッテリー 残量 "
    } else {
        "Battery "
    })?;
    let (value, tail) = rest.split_once('%')?;
    if value.len() > 3 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let pct = value.parse::<i32>().ok()?;
    let charging = match (ja, tail) {
        (false, " remaining, charging") => true,
        (false, " remaining") | (true, "") => false,
        _ => return None,
    };
    (pct <= 100).then_some((pct, charging))
}
impl Card {
    fn visit(&self, ja: bool, result: &mut Option<(i32, bool)>) -> Option<()> {
        if !matches!(
            self.kind.as_deref(),
            None | Some(
                "AdaptiveCard" | "Container" | "ColumnSet" | "Column" | "TextBlock" | "Image"
            )
        ) {
            return Some(());
        }
        if let Some(reading) = self.tooltip.as_ref().and_then(|s| tooltip(s, ja))
            && self
                .text
                .as_ref()
                .is_none_or(|text| *text == format!("{}%", reading.0))
            && result
                .replace(reading)
                .is_some_and(|previous| previous != reading)
        {
            return None;
        }
        for child in self.body.iter().chain(&self.columns).chain(&self.items) {
            child.visit(ja, result)?
        }
        Some(())
    }
}
fn parse(json: &str) -> Option<Device> {
    // The typed visitor also rejects duplicate keys in the fields we use.
    let card: Card = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let spoken = card.speak.as_ref()?;
    let (name, ja) = spoken
        .strip_suffix(" - Connected to your PC")
        .map(|s| (s, false))
        .or_else(|| {
            spoken
                .strip_suffix(" - PC に接続しました")
                .map(|s| (s, true))
        })?;
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    let mut value = None;
    card.visit(ja, &mut value)?;
    let (percent, charging) = value?;
    Some(Device {
        key: "phonelink".into(),
        name: name.into(),
        kind: "phone".into(),
        via: "Phone Link".into(),
        percent,
        charging,
        ..Default::default()
    })
}
pub fn read() -> Option<Device> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(
        r"Packages\Microsoft.YourPhone_8wekyb3d8bbwe\LocalState\StartMenu\StartMenuCompanion.json",
    );
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !(1..LIMIT).contains(&metadata.len()) {
        return None;
    }
    let mut text = String::new();
    if file.take(LIMIT).read_to_string(&mut text).ok()? as u64 != metadata.len() {
        return None;
    }
    let mut device = parse(&text)?;
    device.asleep = metadata
        .modified()
        .ok()?
        .elapsed()
        .unwrap_or_default()
        .as_secs()
        > 3 * 3600;
    Some(device)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connected_layout_only() {
        let card = r#"{"speak":"Pixel - Connected to your PC","body":[{"columns":[{"items":[{"text":"61%","tooltip":"Battery 61% remaining, charging"}]}]}],"actions":[{"tooltip":"Battery 24% remaining"}]}"#;
        let d = parse(card).unwrap();
        assert_eq!(
            (d.name.as_str(), d.percent, d.charging),
            ("Pixel", 61, true)
        );
        assert!(parse(&card.replace("Connected", "Disconnected")).is_none());
        assert!(parse(&card.replace("actions", "items")).is_none());
        assert!(parse(&card.replace("61%", "101%")).is_none());
        assert!(parse(&card.replace("61%", "\\u00361%")).is_some());
    }
    #[test]
    fn independent_localized_protocols() {
        let card = r#"{"speak":"端末 - PC に接続しました","tooltip":"バッテリー 残量 5%"}"#;
        assert_eq!(parse(card).unwrap().percent, 5);
        assert!(parse(&card.replace("バッテリー 残量 5%", "Battery 5% remaining")).is_none());
        assert!(parse(&card.replace(r#""speak""#, r#""speak":"other","speak""#)).is_none());
    }
}
