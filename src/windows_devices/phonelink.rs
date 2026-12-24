//! Only read the connected phone's battery from the local Phone Link card.
//! Layout and localized messages follow upstream phonelink_protocol.h.
use crate::Device;
use crate::hid::system::{Provider, provider};
use serde::Deserialize;
use std::{fs::File, io::Read, path::PathBuf, sync::Mutex, time::SystemTime};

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

type Tokens = (String, String, String, Option<String>);
fn tooltip(s: &str, rule: &Tokens) -> Option<(i32, bool)> {
    let rest = s.strip_prefix(&rule.1)?;
    let (value, tail) = rest.split_once('%')?;
    if value.len() > 3 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let pct = value.parse::<i32>().ok()?;
    let charging = rule.3.as_deref() == Some(tail);
    if !charging && tail != rule.2 {
        return None;
    }
    (pct <= 100).then_some((pct, charging))
}
impl Card {
    fn visit(&self, ja: &Tokens, result: &mut Option<(i32, bool)>) -> Option<()> {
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
fn parse_card(rule: &Provider, json: &str) -> Option<Device> {
    // The typed visitor also rejects duplicate keys in the fields we use.
    let card: Card = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let spoken = card.speak.as_ref()?;
    let cfg = &rule.src;
    let (name, ja) = cfg
        .tokens
        .iter()
        .find_map(|t| spoken.strip_suffix(&t.0).map(|s| (s, t)))?;
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return None;
    }
    let mut value = None;
    card.visit(ja, &mut value)?;
    let (percent, charging) = value?;
    let mut d = rule.decode(&[percent as u8, u8::from(charging)])?;
    d.name = name.into();
    Some(d)
}
pub fn read() -> Option<Device> {
    static PREVIOUS: Mutex<Option<(SystemTime, u64)>> = Mutex::new(None);
    let mut previous = PREVIOUS.lock().ok()?;
    observe(&mut previous, read_card(), SystemTime::now())
}
fn observe(
    previous: &mut Option<(SystemTime, u64)>,
    card: Option<(SystemTime, Device)>,
    now: SystemTime,
) -> Option<Device> {
    let Some((modified, mut device)) = card else {
        *previous = None;
        return None;
    };
    device.asleep = now.duration_since(modified).unwrap_or_default().as_secs() > 3 * 3600;
    // Do not suppress the transition into sleep, or the reconnect after a
    // missing card. A newly written card is a new observation even at 50% twice.
    let version = (modified, crate::hid::system::revision());
    device.replayed = !device.asleep && *previous == Some(version);
    *previous = (!device.asleep).then_some(version);
    Some(device)
}
fn read_card() -> Option<(SystemTime, Device)> {
    let rule = provider("adaptiveCard").filter(Provider::enabled)?;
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
    Some((metadata.modified().ok()?, parse_card(&rule, &text)?))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeats_are_versions_not_percentages() {
        use std::time::Duration;
        let mut previous = None;
        let t = SystemTime::now();
        let next = t + Duration::from_secs(10);
        let card = |at| {
            Some((
                at,
                Device {
                    percent: 51,
                    ..Default::default()
                },
            ))
        };
        assert!(!observe(&mut previous, card(t), t).unwrap().replayed);
        assert!(observe(&mut previous, card(t), next).unwrap().replayed);
        assert!(!observe(&mut previous, card(next), next).unwrap().replayed);
        assert!(observe(&mut previous, None, next).is_none());
        assert!(!observe(&mut previous, card(next), next).unwrap().replayed);
        let stale = next + Duration::from_secs(10801);
        let d = observe(&mut previous, card(next), stale).unwrap();
        assert!(d.asleep && !d.replayed);
    }
    fn parse(json: &str) -> Option<Device> {
        parse_card(&provider("adaptiveCard")?, json)
    }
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
