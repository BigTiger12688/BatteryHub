//! Portable appearance files. The webview validates the design schema and
//! selects the references. Only the native side opens paths or commits assets.
use super::{
    card_media::{self, Asset as Media, Store},
    profile_export,
    sounds::{self, Sounds},
};
use base64::prelude::*;
use batteryhub::monitor::sounds::imported;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{borrow::Cow, collections::BTreeMap, path::Path};
use tauri::{Manager, WebviewWindow};

const MAX_FILE: usize = 48 * 1024 * 1024;
const MAX_ASSETS: usize = 512;
// Seven regular events, three game warnings and one default per mode.
// Each imported clip is at most eight seconds of uncompressed mono PCM.
const MAX_SOUNDS: usize = 7 + 3 + 2;
const INVALID: &str = "design_invalid";
const SIZE: &str = "design_size";
const PICKER: &str = "design_picker";
const PCM: &str = "audio/L16-le;rate=24000;channels=1";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Design<'a> {
    format: &'a str,
    version: u8,
    kind: &'a str,
    data: &'a RawValue,
    #[serde(default, borrow)]
    assets: Vec<Embedded<'a>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Embedded<'a> {
    id: String,
    mime: String,
    sha256: String,
    #[serde(borrow)]
    base64: Cow<'a, str>,
}

fn parse(json: &str) -> Result<Design<'_>, &'static str> {
    if json.len() > MAX_FILE {
        return Err(SIZE);
    }
    let file: Design = serde_json::from_str(json).map_err(|_| INVALID)?;
    if file.format != "BatteryHub.Design"
        || file.version != 1
        || file.kind.is_empty()
        || file.kind.len() > 64
        || !file
            .kind
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c == b'-')
        || file.assets.len() > MAX_ASSETS
    {
        return Err(INVALID);
    }
    Ok(file)
}

// Multiple layers and conditional layouts can all refer to the same image.
fn references(
    media: Vec<Media>,
    sounds: Vec<String>,
) -> Result<BTreeMap<String, String>, &'static str> {
    let mut refs = BTreeMap::new();
    for Media { id, mime } in media {
        if id.len() != 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            || !mime.starts_with("image/")
            || mime.len() > 24
            || refs.get(&id).is_some_and(|v| *v != mime)
        {
            return Err(INVALID);
        }
        refs.insert(id, mime);
    }
    let images = refs.len();
    for id in sounds {
        if !imported(&id) {
            return Err(INVALID);
        }
        refs.insert(id, PCM.to_owned());
    }
    if refs.len() > MAX_ASSETS || refs.len() - images > MAX_SOUNDS {
        return Err(SIZE);
    }
    Ok(refs)
}

// A media ID is its SHA-256. A sound ID is the digest of the *original*
// audio file, so its portable PCM clip needs a separate integrity check.
fn check(id: &str, mime: &str, bytes: &[u8]) -> Result<String, &'static str> {
    let hash = card_media::digest(bytes);
    if mime == PCM {
        if !sounds::valid_pcm(bytes) {
            return Err("sound_invalid");
        }
    } else {
        if id != hash {
            return Err(INVALID);
        }
        card_media::validate_design(mime, bytes)?;
    }
    Ok(hash)
}

fn package(
    kind: &str,
    json: &str,
    refs: BTreeMap<String, String>,
    store: &Store,
    bank: &Sounds,
) -> Result<String, String> {
    let mut file = parse(json)?;
    if file.kind != kind || !file.assets.is_empty() {
        return Err(INVALID.into());
    }
    let mut budget = MAX_FILE - json.len();
    for (id, mime) in refs {
        let data = if mime == PCM {
            bank.samples(&id)?
        } else {
            store.load(&id)?
        };
        budget = budget.checked_sub(data.len().div_ceil(3) * 4).ok_or(SIZE)?;
        let sha256 = check(&id, &mime, &data)?;
        file.assets.push(Embedded {
            id,
            mime,
            sha256,
            base64: BASE64_STANDARD.encode(data).into(),
        });
    }
    let text = serde_json::to_string(&file).map_err(|_| INVALID)?;
    if text.len() > MAX_FILE {
        return Err(SIZE.into());
    }
    Ok(text)
}

fn restore(
    json: &str,
    mut refs: BTreeMap<String, String>,
    store: &Store,
    bank: &Sounds,
) -> Result<BTreeMap<String, String>, String> {
    let file = parse(json)?;
    if refs.len() != file.assets.len() {
        return Err(INVALID.into());
    }
    // Validate the entire set before writing even the first file. Refuse
    // missing, duplicate, unreferenced or type-conflicting entries.
    let mut images = Vec::new();
    let mut clips = Vec::new();
    for Embedded {
        id,
        mime,
        sha256,
        base64,
    } in file.assets
    {
        if refs.remove(&id).as_ref() != Some(&mime) {
            return Err(INVALID.into());
        }
        let limit = if mime == PCM {
            sounds::MAX_PCM
        } else {
            card_media::MAX_IMAGE
        };
        if base64.len() > limit.div_ceil(3) * 4 {
            return Err(SIZE.into());
        }
        let bytes = BASE64_STANDARD
            .decode(base64.as_bytes())
            .map_err(|_| INVALID)?;
        if check(&id, &mime, &bytes)? != sha256 {
            return Err(INVALID.into());
        }
        if mime == PCM {
            clips.push((id, bytes));
        } else {
            images.push(bytes);
        }
    }
    for bytes in images {
        store.restore(bytes)?;
    }
    let mut mapping = BTreeMap::new();
    for (old, pcm) in clips {
        mapping.insert(old.clone(), bank.restore(&old, &pcm)?);
    }
    Ok(mapping)
}

fn read_file(path: &Path) -> Result<String, &'static str> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err(INVALID);
    }
    let bytes = card_media::read(path, MAX_FILE)
        .map_err(|e| if e == "media_size" { SIZE } else { INVALID })?;
    let mut json = String::from_utf8(bytes).map_err(|_| INVALID)?;
    if json.starts_with('\u{feff}') {
        json.remove(0);
    }
    parse(&json)?;
    Ok(json)
}

fn main_only(window: &WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(super) fn save_dialog(
    owner: windows_sys::Win32::Foundation::HWND,
    kind: &str,
    text: &str,
) -> Result<bool, String> {
    let name = format!("BatteryHub-{kind}.json");
    profile_export::save_text(owner, &name, text, false)
        .map(|value| value == true)
        .map_err(|_| "design_write".to_owned())
}

pub(super) fn open_dialog(
    owner: windows_sys::Win32::Foundation::HWND,
) -> Result<Option<String>, String> {
    card_media::pick_file(owner, "BatteryHub JSON (*.json)\0*.json\0\0")
        .map_err(|_| PICKER)?
        .as_deref()
        .map(read_file)
        .transpose()
        .map_err(str::to_owned)
}

#[tauri::command]
pub(super) async fn export_design_file(
    window: WebviewWindow,
    kind: String,
    json: String,
    media: Vec<Media>,
    sounds: Vec<String>,
) -> Result<bool, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let text = package(
            &kind,
            &json,
            references(media, sounds)?,
            &window.state::<Store>(),
            &window.state::<Sounds>(),
        )?;
        let owner = window.hwnd().map_err(|_| PICKER)?;
        save_dialog(owner.0, &kind, &text)
    })
    .await
    .map_err(|_| PICKER)?
}

#[tauri::command]
pub(super) async fn pick_design_file(window: WebviewWindow) -> Result<Option<String>, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let owner = window.hwnd().map_err(|_| PICKER)?;
        open_dialog(owner.0)
    })
    .await
    .map_err(|_| PICKER)?
}

#[tauri::command]
pub(super) async fn import_design_assets(
    window: WebviewWindow,
    json: String,
    media: Vec<Media>,
    sounds: Vec<String>,
) -> Result<BTreeMap<String, String>, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let mapping = restore(
            &json,
            references(media.clone(), sounds)?,
            &window.state::<Store>(),
            &window.state::<Sounds>(),
        )?;
        card_media::notify_hover(&window, &media);
        Ok::<_, String>(mapping)
    })
    .await
    .map_err(|_| INVALID)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg"><circle r="4"/></svg>"#;
    const DESIGN: &str =
        r#"{"format":"BatteryHub.Design","version":1,"kind":"card","data":{"items":[]}}"#;
    const CLIP: &[u8] = &[0, 0, 2, 0, 4, 0, 1, 0];

    fn sample() -> (String, BTreeMap<String, String>) {
        let src = Store::new(true);
        let bank = Sounds::new(true);
        let media = Media {
            id: card_media::digest(SVG),
            mime: "image/svg+xml".into(),
        };
        src.restore(SVG.to_vec()).unwrap();
        let id = bank
            .restore(&format!("local-{}", "1".repeat(64)), CLIP)
            .unwrap();
        let refs = references(vec![media.clone(), media], vec![id.clone(), id]).unwrap();
        let file = package("card", DESIGN, refs.clone(), &src, &bank).unwrap();
        assert_eq!(parse(&file).unwrap().assets.len(), 2);
        (file, refs)
    }

    #[test]
    fn portable_file_restores_each_asset_once_and_never_overwrites_existing_artwork() {
        let (file, refs) = sample();
        let dir = std::env::temp_dir().join(format!("bh-design-{:x}", getrandom::u64().unwrap()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("主题 设计.JSON");
        fs::write(&path, format!("\u{feff}{file}")).unwrap();
        assert_eq!(read_file(&path).unwrap(), file);
        let store = Store::Local(dir.clone());
        let bank = Sounds::new(true);
        for _ in 0..2 {
            let ids = restore(&file, refs.clone(), &store, &bank).unwrap();
            assert_eq!(ids.len(), 1);
            assert_eq!(bank.samples(ids.values().next().unwrap()).unwrap(), CLIP);
            assert_eq!(store.load(&card_media::digest(SVG)).unwrap(), SVG);
        }
        let image = dir.join(card_media::digest(SVG));
        fs::write(&image, b"other").unwrap();
        assert!(restore(&file, refs, &store, &bank).is_err());
        assert_eq!(fs::read(&image).unwrap(), b"other");
        fs::remove_file(image).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn reject_unknown_missing_duplicate_or_tampered_assets_before_import() {
        let (file, refs) = sample();
        let bank = Sounds::new(true);
        let dest = Store::new(true);
        let no_assets = BTreeMap::new();
        assert!(restore(&file, no_assets, &dest, &bank).is_err());
        assert!(restore(DESIGN, refs.clone(), &dest, &bank).is_err());
        let mut duplicate = parse(&file).unwrap();
        duplicate.assets[1].id = duplicate.assets[0].id.clone();
        assert!(
            restore(
                &serde_json::to_string(&duplicate).unwrap(),
                refs.clone(),
                &dest,
                &bank
            )
            .is_err()
        );
        let mut forged = parse(&file).unwrap();
        forged.assets[1].sha256 = "0".repeat(64);
        assert!(restore(&serde_json::to_string(&forged).unwrap(), refs, &dest, &bank).is_err());
        assert!(dest.load(&card_media::digest(SVG)).is_err());
        assert!(bank.samples(&forged.assets[1].id).is_err());
        let unsafe_svg =
            br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        assert!(check(&card_media::digest(unsafe_svg), "image/svg+xml", unsafe_svg).is_err());
        assert!(check(&card_media::digest(SVG), "image/png", SVG).is_err());
        assert!(check("sound", PCM, &[0, 0]).is_err());
        assert!(check("sound", PCM, &[1]).is_err());
        assert!(check("sound", PCM, &vec![1; sounds::MAX_PCM + 2]).is_err());
    }

    #[test]
    fn sound_design_round_trips_both_defaults_and_all_ten_event_choices() {
        let source = Sounds::new(true);
        let ids: Vec<_> = (1..=12u8)
            .map(|i| {
                source
                    .restore(
                        &format!("local-{}", "0".repeat(64)),
                        &vec![i; sounds::MAX_PCM],
                    )
                    .unwrap()
            })
            .collect();
        let json = serde_json::json!({
            "format": "BatteryHub.Design", "version": 1, "kind": "sounds",
            "data": {
                "normal_sound": {"tone":ids[0],"event_tones":{
                    "low":ids[1],"critical":ids[2],"emergency":ids[3],"today":ids[4],
                    "full":ids[5],"likely_full":ids[6],"charge_limit":ids[7]
                }},
                "game_sound": {"tone":ids[8],"event_tones":{
                    "low":ids[9],"critical":ids[10],"emergency":ids[11]
                }}
            }
        })
        .to_string();
        let mut list = ids.clone();
        list.push(ids[0].clone());
        let refs = references(vec![], list.clone()).unwrap();
        assert_eq!(refs.len(), 12);
        list.push(format!("local-{}", "0".repeat(64)));
        assert_eq!(references(vec![], list), Err(SIZE));
        let store = Store::new(true);
        let file = package("sounds", &json, refs.clone(), &store, &source).unwrap();
        let target = Sounds::new(true);
        let mapping = restore(&file, refs, &store, &target).unwrap();
        assert_eq!(mapping.len(), 12);
        for (index, id) in ids.iter().enumerate() {
            let pcm = target.samples(&mapping[id]).unwrap();
            assert_eq!(pcm.len(), sounds::MAX_PCM);
            assert!(pcm.iter().all(|&b| b as usize == index + 1));
        }
    }

    #[test]
    fn only_valid_bounded_designs_and_catalogue_keys_cross_the_native_boundary() {
        for invalid in [
            DESIGN.replace("card", "../file"),
            DESIGN.replace("Design", "Other"),
            DESIGN.replace(":1,", ":2,"),
            DESIGN.replace("\"data\":", "\"path\":\"x\",\"data\":"),
        ] {
            assert!(parse(&invalid).is_err());
        }
        assert!(
            references(
                vec![Media {
                    id: "../image".into(),
                    mime: "image/png".into()
                }],
                vec![]
            )
            .is_err()
        );
        assert!(references(vec![], vec!["../sound".into()]).is_err());
        assert!(references(vec![], vec!["glass".into()]).is_err());
        let empty = BTreeMap::new();
        let store = Store::new(true);
        let bank = Sounds::new(true);
        assert!(package("sound", DESIGN, empty.clone(), &store, &bank).is_err());
        let text = package("card", DESIGN, empty.clone(), &store, &bank).unwrap();
        assert!(restore(&text, empty, &store, &bank).unwrap().is_empty());
        assert_eq!(parse(&text).unwrap().data.get(), r#"{"items":[]}"#);
    }
}
