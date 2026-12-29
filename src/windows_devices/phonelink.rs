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
            && (self
                .text
                .as_ref()
                .is_some_and(|text| *text != format!("{}%", reading.0))
                || result
                    .replace(reading)
                    .is_some_and(|previous| previous != reading))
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
#[derive(PartialEq)]
struct CardVersion {
    modified: SystemTime,
    revision: u64,
    phone: String,
    percent: i32,
    charging: bool,
}
pub(super) struct Pending {
    revision: u64,
    card: Option<(SystemTime, Device)>,
}
impl Pending {
    pub(super) fn deliver(self) -> Option<Device> {
        static PREVIOUS: Mutex<Option<CardVersion>> = Mutex::new(None);
        let mut previous = PREVIOUS.lock().ok()?;
        if self.revision != crate::hid::system::revision() {
            return None;
        }
        observe(&mut previous, self.card, SystemTime::now())
    }
}
pub(super) fn read(targets: Option<&super::Targets>) -> Option<Pending> {
    let revision = crate::hid::system::revision();
    let card = read_card();
    if let (Some(keys), Some((_, device))) = (targets, &card)
        && !keys.contains_key(&device.key)
    {
        return None;
    }
    Some(Pending { revision, card })
}
fn observe(
    previous: &mut Option<CardVersion>,
    card: Option<(SystemTime, Device)>,
    now: SystemTime,
) -> Option<Device> {
    let Some((modified, mut device)) = card else {
        *previous = None;
        return None;
    };
    device.asleep = !now
        .duration_since(modified)
        .is_ok_and(|age| age <= std::time::Duration::from_secs(3 * 3600));
    // Do not suppress the transition into sleep, or the reconnect after a
    // missing card. A newly written card is a new observation even at 50% twice.
    // A filesystem can give two writes the same timestamp. Include the
    // observation in the version without retaining the phone's name.
    let version = CardVersion {
        modified,
        revision: crate::hid::system::revision(),
        phone: super::opaque_id(&device.name),
        percent: device.percent,
        charging: device.charging,
    };
    device.replayed = !device.asleep && previous.as_ref() == Some(&version);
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
    fn timed_out_phone_card_is_fresh_on_the_next_successful_inventory() {
        use super::super::run_inventory;
        use std::{
            sync::{
                atomic::{AtomicBool, Ordering},
                mpsc,
            },
            time::{Duration, Instant},
        };
        static BUSY: AtomicBool = AtomicBool::new(false);
        let revision = super::super::test_revision();
        let t = SystemTime::now();
        let pending = move || {
            Some((
                Default::default(),
                Some(Pending {
                    revision,
                    card: Some((
                        t,
                        Device {
                            percent: 67,
                            ..Default::default()
                        },
                    )),
                }),
                None,
            ))
        };
        let (release, hold) = mpsc::channel();
        assert!(
            run_inventory(&BUSY, Duration::ZERO, move || {
                let result = pending();
                hold.recv().unwrap();
                result
            })
            .is_err()
        );
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while BUSY.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        for repeated in [false, true] {
            let (rows, _) = run_inventory(&BUSY, Duration::from_secs(3), pending).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!((rows[0].percent, rows[0].replayed), (67, repeated));
        }
    }
    #[test]
    fn repeats_are_versions_not_percentages() {
        use std::time::Duration;
        super::super::test_revision();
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
    #[test]
    fn same_file_time_does_not_hide_a_changed_charge_or_phone() {
        super::super::test_revision();
        let mut previous = None;
        let t = SystemTime::now();
        for (name, percent, charging) in [
            ("First", 51, false),
            ("First", 51, true),
            ("First", 52, true),
            ("Second", 52, true),
        ] {
            let d = Device {
                name: name.into(),
                percent,
                charging,
                ..Default::default()
            };
            assert!(
                !observe(&mut previous, Some((t, d.clone())), t)
                    .unwrap()
                    .replayed
            );
            assert!(observe(&mut previous, Some((t, d)), t).unwrap().replayed);
        }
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

    #[test]
    fn future_phone_timestamp_does_not_publish_or_acknowledge_a_live_gauge() {
        super::super::test_revision();
        let now = SystemTime::now();
        let future = now + std::time::Duration::from_secs(86400);
        let mut previous = None;
        let card = || {
            Some((
                future,
                Device {
                    percent: 7,
                    ..Default::default()
                },
            ))
        };
        let anomaly = observe(&mut previous, card(), now).unwrap();
        assert!(!anomaly.live() && !anomaly.replayed && previous.is_none());
        let valid = observe(&mut previous, card(), future).unwrap();
        assert!(valid.live() && !valid.replayed);
    }

    #[test]
    fn phone_age_does_not_round_extra_milliseconds_down_to_the_limit() {
        let now = SystemTime::now();
        let edge = now + std::time::Duration::from_secs(3 * 3600);
        let card = || {
            Some((
                now,
                Device {
                    percent: 79,
                    ..Default::default()
                },
            ))
        };
        let mut previous = None;
        assert!(observe(&mut previous, card(), edge).unwrap().live());
        let d = observe(
            &mut previous,
            card(),
            edge + std::time::Duration::from_millis(1),
        )
        .unwrap();
        assert!(d.asleep && !d.replayed);
    }

    #[test]
    fn conflicting_phone_battery_text_invalidates_an_otherwise_valid_card() {
        let good = r#"{"text":"60%","tooltip":"Battery 60% remaining"}"#;
        let bad = r#"{"text":"4%","tooltip":"Battery 5% remaining"}"#;
        for nodes in [format!("{good},{bad}"), format!("{bad},{good}")] {
            assert!(
                parse(&format!(
                    r#"{{"speak":"Phone - Connected to your PC","items":[{nodes}]}}"#
                ))
                .is_none()
            );
        }
    }

    #[test]
    fn repeated_phone_widgets_must_agree_on_charge_even_at_equal_percent() {
        let same = r#"{"speak":"Phone - Connected to your PC","body":[{"tooltip":"Battery 60% remaining"},{"tooltip":"Battery 60% remaining"}]}"#;
        assert_eq!(parse(same).unwrap().percent, 60);
        assert!(parse(&same.replacen("remaining", "remaining, charging", 1)).is_none());
    }
}
