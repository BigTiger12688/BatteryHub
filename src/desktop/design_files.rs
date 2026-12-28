//! Portable appearance files. The webview validates the design schema and
//! selects the references. Only the native side opens paths or commits assets.
use super::{
    card_media::{self, Asset as Media, Store},
    profile_export,
};
use base64::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use tauri::{Manager, WebviewWindow};

const MAX_FILE: usize = 48 * 1024 * 1024;
const MAX_ASSETS: usize = 512;
const INVALID: &str = "design_invalid";
const SIZE: &str = "design_size";
const PICKER: &str = "design_picker";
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
        || !matches!(
            file.kind,
            "tray-single"
                | "tray-device"
                | "device-tray"
                | "device-taskbar"
                | "icon"
                | "card-overview"
                | "card-tray"
                | "card-hover"
        )
        || file.assets.len() > MAX_ASSETS
    {
        return Err(INVALID);
    }
    Ok(file)
}

// Multiple layers and conditional layouts can all refer to the same image.
fn references(media: Vec<Media>) -> Result<BTreeMap<String, String>, &'static str> {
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
    if refs.len() > MAX_ASSETS {
        return Err(SIZE);
    }
    Ok(refs)
}

// Static backgrounds and masks can share an asset with a decoration.
// Get its role from the card itself, not the received filename or picker.
fn static_assets(
    file: &Design<'_>,
    refs: &BTreeMap<String, String>,
) -> Result<BTreeSet<String>, &'static str> {
    let mut ids = BTreeSet::new();
    if !file.kind.starts_with("card-") {
        return Ok(ids);
    }
    if file.data.get().len() > 2 * 1024 * 1024 {
        return Err(SIZE);
    }
    #[derive(Deserialize)]
    struct Mask {
        media: Media,
    }
    #[derive(Deserialize)]
    struct Rule {
        design: Face,
    }
    #[derive(Deserialize)]
    struct Face {
        mask: Option<Mask>,
        #[serde(rename = "backgroundImage")]
        background: Option<Media>,
        #[serde(default)]
        rules: Vec<Rule>,
    }
    let card: Face = serde_json::from_str(file.data.get()).map_err(|_| INVALID)?;
    let mut add = |mask: Option<Mask>, background: Option<Media>| {
        for asset in [mask.map(|m| m.media), background].into_iter().flatten() {
            if refs.get(&asset.id) != Some(&asset.mime) {
                return Err(INVALID);
            }
            ids.insert(asset.id);
        }
        Ok(())
    };
    add(card.mask, card.background)?;
    for rule in card.rules {
        if !rule.design.rules.is_empty() {
            return Err(INVALID);
        }
        add(rule.design.mask, rule.design.background)?;
    }
    Ok(ids)
}

fn check(id: &str, mime: &str, bytes: &[u8], static_only: bool) -> Result<String, &'static str> {
    let hash = card_media::digest(bytes);
    if id != hash {
        return Err(INVALID);
    }
    card_media::validate_design(mime, bytes, static_only)?;
    Ok(hash)
}

fn package(
    kind: &str,
    json: &str,
    refs: BTreeMap<String, String>,
    store: &Store,
) -> Result<String, String> {
    let mut file = parse(json)?;
    if file.kind != kind || !file.assets.is_empty() {
        return Err(INVALID.into());
    }
    let static_ids = static_assets(&file, &refs)?;
    let mut budget = MAX_FILE - json.len();
    for (id, mime) in refs {
        let data = store.load(&id)?;
        budget = budget.checked_sub(data.len().div_ceil(3) * 4).ok_or(SIZE)?;
        let sha256 = check(&id, &mime, &data, static_ids.contains(&id))?;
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

fn restore(json: &str, mut refs: BTreeMap<String, String>, store: &Store) -> Result<(), String> {
    let file = parse(json)?;
    if refs.len() != file.assets.len() {
        return Err(INVALID.into());
    }
    // Validate the entire set before writing even the first file. Refuse
    // missing, duplicate, unreferenced or type-conflicting entries.
    let static_ids = static_assets(&file, &refs)?;
    let mut images = Vec::new();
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
        if base64.len() > card_media::MAX_IMAGE.div_ceil(3) * 4 {
            return Err(SIZE.into());
        }
        let bytes = BASE64_STANDARD
            .decode(base64.as_bytes())
            .map_err(|_| INVALID)?;
        if check(&id, &mime, &bytes, static_ids.contains(&id))? != sha256 {
            return Err(INVALID.into());
        }
        images.push(bytes);
    }
    for bytes in images {
        store.restore(bytes)?;
    }
    Ok(())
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
) -> Result<bool, String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let text = package(&kind, &json, references(media)?, &window.state::<Store>())?;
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
) -> Result<(), String> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        restore(&json, references(media.clone())?, &window.state::<Store>())?;
        card_media::notify_popups(&window, &media);
        Ok::<_, String>(())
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
        r#"{"format":"BatteryHub.Design","version":1,"kind":"card-overview","data":{"items":[]}}"#;
    const OTHER: &[u8] =
        br#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="3" height="4"/></svg>"#;

    fn sample() -> (String, BTreeMap<String, String>) {
        let store = Store::new(true);
        let mut media = Vec::new();
        for bytes in [SVG, OTHER, SVG] {
            store.restore(bytes.to_vec()).unwrap();
            media.push(Media {
                id: card_media::digest(bytes),
                mime: "image/svg+xml".into(),
            });
        }
        let refs = references(media).unwrap();
        let file = package("card-overview", DESIGN, refs.clone(), &store).unwrap();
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
        for _ in 0..2 {
            restore(&file, refs.clone(), &store).unwrap();
            for bytes in [SVG, OTHER] {
                assert_eq!(store.load(&card_media::digest(bytes)).unwrap(), bytes);
            }
        }
        let image = dir.join(card_media::digest(SVG));
        fs::write(&image, b"other").unwrap();
        assert!(restore(&file, refs, &store).is_err());
        assert_eq!(fs::read(&image).unwrap(), b"other");
        fs::remove_file(image).unwrap();
        fs::remove_file(dir.join(card_media::digest(OTHER))).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn reject_unknown_missing_duplicate_or_tampered_assets_before_import() {
        let (file, refs) = sample();
        let dest = Store::new(true);
        let no_assets = BTreeMap::new();
        assert!(restore(&file, no_assets, &dest).is_err());
        assert!(restore(DESIGN, refs.clone(), &dest).is_err());
        let mut duplicate = parse(&file).unwrap();
        duplicate.assets[1].id = duplicate.assets[0].id.clone();
        assert!(
            restore(
                &serde_json::to_string(&duplicate).unwrap(),
                refs.clone(),
                &dest,
            )
            .is_err()
        );
        let mut forged = parse(&file).unwrap();
        forged.assets[1].sha256 = "0".repeat(64);
        assert!(restore(&serde_json::to_string(&forged).unwrap(), refs, &dest).is_err());
        assert!(dest.load(&card_media::digest(SVG)).is_err());
        assert!(dest.load(&card_media::digest(OTHER)).is_err());
        let unsafe_svg =
            br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
        assert!(
            check(
                &card_media::digest(unsafe_svg),
                "image/svg+xml",
                unsafe_svg,
                false
            )
            .is_err()
        );
        assert!(check(&card_media::digest(SVG), "image/png", SVG, false).is_err());
    }

    #[test]
    fn masks_and_backgrounds_require_static_media_even_when_shared_with_a_decoration() {
        use serde_json::json;
        let animated = b"RIFF\x16\0\0\0WEBPVP8X\x0a\0\0\0\x12\0\0\0\0\0\0\0\0\0";
        for (bytes, mime, allowed) in [
            (SVG, "image/svg+xml", true),
            (animated.as_slice(), "image/webp", false),
        ] {
            let src = Store::new(true);
            src.restore(bytes.to_vec()).unwrap();
            let id = card_media::digest(bytes);
            let asset = json!({"id":id,"mime":mime});
            let refs = BTreeMap::from([(id.clone(), mime.to_owned())]);
            let ordinary = package("card-overview", DESIGN, refs.clone(), &src).unwrap();
            for field in [
                json!({"mask":{"media":asset}}),
                json!({"backgroundImage":asset}),
            ] {
                for mut data in [field.clone(), json!({"rules":[{"design":field}]})] {
                    data["items"] = json!([{"media":asset}]);
                    let mut base: serde_json::Value = serde_json::from_str(DESIGN).unwrap();
                    base["data"] = data.clone();
                    assert_eq!(
                        package("card-overview", &base.to_string(), refs.clone(), &src).is_ok(),
                        allowed
                    );
                    assert!(
                        package("card-overview", &base.to_string(), BTreeMap::new(), &src).is_err()
                    );
                    let mut edited: serde_json::Value = serde_json::from_str(&ordinary).unwrap();
                    edited["data"] = data;
                    let dest = Store::new(true);
                    assert_eq!(
                        restore(&edited.to_string(), refs.clone(), &dest).is_ok(),
                        allowed
                    );
                    assert_eq!(dest.load(&id).is_ok(), allowed);
                }
            }
        }
    }

    #[test]
    fn design_files_are_limited_to_tray_taskbar_and_card_styles() {
        for kind in [
            "tray-single",
            "tray-device",
            "device-tray",
            "device-taskbar",
            "icon",
            "card-overview",
            "card-tray",
            "card-hover",
        ] {
            assert!(parse(&DESIGN.replace("card-overview", kind)).is_ok());
        }
        for kind in [
            "taskbar",
            "sounds",
            "device-sounds",
            "theme",
            "game",
            "card",
            "../tray",
            "",
        ] {
            assert!(parse(&DESIGN.replace("card-overview", kind)).is_err());
        }
        assert!(
            references(vec![Media {
                id: card_media::digest(SVG),
                mime: "audio/wav".into()
            }])
            .is_err()
        );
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
            references(vec![Media {
                id: "../image".into(),
                mime: "image/png".into()
            }])
            .is_err()
        );
        let empty = BTreeMap::new();
        let store = Store::new(true);
        assert!(package("card-tray", DESIGN, empty.clone(), &store).is_err());
        let text = package("card-overview", DESIGN, empty.clone(), &store).unwrap();
        restore(&text, empty, &store).unwrap();
        assert_eq!(parse(&text).unwrap().data.get(), r#"{"items":[]}"#);
    }
}
