//! Windows UI dictionaries. Selected BatteryHub translations from
//! https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/lang
//! by the upstream translation contributors (GPL-3.0-or-later), adapted
//! and supplemented for the shorter controls in the Rust dashboard.
//!
//! labels.tsv uses the English UI text as its first column. The first row
//! gives locale codes and native names. English and Simplified Chinese are
//! supplied by the caller to allow new labels to work immediately. Other
//! languages use upstream @code and @name, translated synonyms and shorter
//! native labels. zh-TW.tsv supplements missing interface strings, keyed by
//! the static Simplified Chinese source. Other missing labels use English.

use std::{collections::BTreeMap, sync::OnceLock};
use windows::System::UserProfile::GlobalizationPreferences;
use windows_sys::Win32::Globalization::{
    GetUserDefaultUILanguage, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES,
};

#[cfg(test)]
const DATA: &str = include_str!("lang/labels.tsv");
const HEADER: &str = include_str!(concat!(env!("OUT_DIR"), "/labels.header"));
const COLUMNS: &str = include_str!(concat!(env!("OUT_DIR"), "/labels.columns"));
const OFFSETS: &[usize] = include!(concat!(env!("OUT_DIR"), "/labels.offsets"));

// Index only English keys and languages actually selected. All strings
// borrow from the embedded table. No language files are needed at runtime.
fn builtin_label(index: usize, en: &str) -> Option<&'static str> {
    static KEYS: OnceLock<BTreeMap<&str, usize>> = OnceLock::new();
    static VALUES: [OnceLock<Vec<&str>>; OFFSETS.len() - 2] =
        [const { OnceLock::new() }; OFFSETS.len() - 2];
    let column = |i: usize| &COLUMNS[OFFSETS[i]..OFFSETS[i + 1]];
    let values = VALUES.get(index.checked_sub(2)?)?;
    let keys = KEYS.get_or_init(|| column(0).lines().zip(0..).collect());
    let row = *keys.get(en)?;
    values
        .get_or_init(|| column(index - 1).lines().collect())
        .get(row)
        .copied()
        .filter(|s| !s.is_empty())
}
// Traditional Chinese terms adapted from OpenCC's Taiwan conversion and
// reviewed for the device names and terminology used in the interface.
const TRADITIONAL: &str = include_str!("lang/zh-TW.tsv");
// A small reviewed terminology layer for the existing Ukrainian locale.
const UKRAINIAN_OVERRIDES: &str = include_str!("lang/uk.tsv");

#[derive(Debug)]
struct Pack {
    code: String,
    name: String,
    entries: BTreeMap<String, String>,
}
impl Pack {
    fn parse(input: &str) -> Option<Self> {
        let mut entries = BTreeMap::new();
        for line in input.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            if key.is_empty()
                || value.is_empty()
                || value.len() > 1024
                || value.chars().any(char::is_control)
                || value.contains(['{', '}'])
            {
                continue;
            }
            entries.insert(key.to_owned(), value.to_owned());
        }
        let code = entries.remove("@code")?.replace('_', "-");
        let name = entries.remove("@name")?;
        entries.retain(|key, _| !key.starts_with('@'));
        if entries.is_empty()
            || name.chars().count() > 64
            || name.contains('&')
            || code.is_empty()
            || code.len() > 32
            || code
                .split('-')
                .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric()))
        {
            return None;
        }
        Some(Self {
            code,
            name,
            entries,
        })
    }
}

fn ukrainian_overrides() -> &'static Pack {
    static UKRAINIAN: OnceLock<Pack> = OnceLock::new();
    UKRAINIAN.get_or_init(|| {
        Pack::parse(UKRAINIAN_OVERRIDES).expect("invalid bundled Ukrainian overrides")
    })
}

fn local_packs() -> &'static [Pack] {
    use std::io::Read;
    static PACKS: OnceLock<Vec<Pack>> = OnceLock::new();
    PACKS.get_or_init(|| {
        if cfg!(test) {
            return Vec::new();
        }
        let dir = crate::monitor::data_dir().join("lang");
        let Ok(files) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut paths = files
            .flatten()
            .filter(|file| file.file_type().is_ok_and(|t| t.is_file()))
            .map(|file| file.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("txt"))
            })
            .take(128)
            .collect::<Vec<_>>();
        paths.sort();
        let mut seen = std::collections::BTreeSet::new();
        paths
            .into_iter()
            .filter_map(|path| {
                const LIMIT: u64 = 256 * 1024;
                let file = std::fs::File::open(path).ok()?;
                let mut text = String::new();
                let n = file.take(LIMIT + 1).read_to_string(&mut text).ok()?;
                if n as u64 > LIMIT {
                    return None;
                }
                let pack = Pack::parse(&text)?;
                seen.insert(pack.code.to_ascii_lowercase()).then_some(pack)
            })
            .take(74)
            .collect()
    })
}

pub fn builtin_languages() -> &'static [(&'static str, &'static str)] {
    static LANGUAGES: OnceLock<Vec<(&str, &str)>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let mut choices = vec![("zh-CN", "简体中文"), ("en", "English")];
        choices.extend(HEADER.split('\t').skip(1).filter_map(|s| s.split_once('=')));
        choices
    })
}

pub fn languages() -> &'static [(&'static str, &'static str)] {
    static LANGUAGES: OnceLock<Vec<(&str, &str)>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let mut choices = builtin_languages().to_vec();
        for pack in local_packs() {
            if !choices
                .iter()
                .any(|(tag, _)| tag.eq_ignore_ascii_case(&pack.code))
            {
                choices.push((&pack.code, &pack.name));
            }
        }
        choices
    })
}

// A missing match must stay distinct from an explicit English preference
// until we have tried the entire Windows language list.
fn match_index(locale: &str, choices: &[(&str, &str)]) -> Option<usize> {
    let locale = locale.trim();
    if let Some(i) = choices
        .iter()
        .position(|(code, _)| code.eq_ignore_ascii_case(locale))
    {
        return Some(i);
    }
    if is_chinese(locale) {
        let code = if is_traditional(locale) {
            "zh-TW"
        } else {
            "zh-CN"
        };
        return choices.iter().position(|(tag, _)| *tag == code);
    }
    let base = locale.split(['-', '_']).next()?;
    choices.iter().position(|(code, _)| {
        code.split('-')
            .next()
            .is_some_and(|language| language.eq_ignore_ascii_case(base))
    })
}

fn resolve(locale: &str) -> usize {
    match_index(locale, languages()).unwrap_or(1)
}

pub fn supported(locale: &str, choices: &[(&'static str, &str)]) -> Option<&'static str> {
    match_index(locale, choices).map(|i| choices[i].0)
}

pub fn is_chinese(locale: &str) -> bool {
    locale
        .split(['-', '_'])
        .next()
        .is_some_and(|base| base.eq_ignore_ascii_case("zh"))
}

pub fn is_traditional(locale: &str) -> bool {
    is_chinese(locale)
        && locale.split(['-', '_']).any(|part| {
            ["TW", "HK", "MO", "Hant"]
                .iter()
                .any(|v| v.eq_ignore_ascii_case(part))
        })
}

fn display_language() -> Option<String> {
    // SAFETY: the UI LANGID with default sort is an LCID. The buffer size
    // is in UTF-16 code units, including the final NUL.
    let id = unsafe { GetUserDefaultUILanguage() };
    if matches!(id, 0 | 0x1000 | 0x1400) {
        return None;
    }
    let mut name = [0u16; 85];
    let count = unsafe {
        LCIDToLocaleName(
            u32::from(id),
            name.as_mut_ptr(),
            name.len() as i32,
            LOCALE_ALLOW_NEUTRAL_NAMES,
        )
    };
    (count > 1).then(|| String::from_utf16_lossy(&name[..count as usize - 1]))
}

fn preferred_languages() -> Vec<String> {
    let Ok(prefs) = GlobalizationPreferences::Languages() else {
        return vec![];
    };
    (0..prefs.Size().unwrap_or_default())
        .filter_map(|i| prefs.GetAt(i).ok().map(|tag| tag.to_string_lossy()))
        .collect()
}

fn system_choice(display: Option<&str>, preferred: impl FnOnce() -> Vec<String>) -> &'static str {
    let find = |tag: &str| supported(tag, builtin_languages());
    display
        .and_then(find)
        .or_else(|| preferred().iter().find_map(|tag| find(tag)))
        .unwrap_or("en")
}

pub fn system() -> String {
    system_choice(display_language().as_deref(), preferred_languages).to_owned()
}

pub fn translate<'a>(locale: &str, cn: &'a str, en: &'a str) -> &'a str {
    translate_with_packs(locale, cn, en, local_packs())
}

/// Use bundled text for native permission prompts, never a user-editable pack.
pub fn translate_builtin<'a>(locale: &str, cn: &'a str, en: &'a str) -> &'a str {
    translate_with_packs(locale, cn, en, &[])
}

/// Translate reserved headset roles only. Keep component identifiers and custom names intact.
pub fn component_name<'a>(locale: &str, kind: &str, name: &'a str) -> &'a str {
    match (kind, name) {
        ("headset", "Left") => translate(locale, "左耳", "Left ear"),
        ("headset", "Right") => translate(locale, "右耳", "Right ear"),
        ("headset", "Case") => translate(locale, "充电盒", "Case"),
        _ => name,
    }
}

fn translate_with_packs<'a>(locale: &str, cn: &'a str, en: &'a str, packs: &'a [Pack]) -> &'a str {
    static TW: OnceLock<BTreeMap<&str, &str>> = OnceLock::new();
    let index = resolve(locale);
    let language = languages()[index].0;
    if let Some(value) = packs
        .iter()
        .find(|p| p.code.eq_ignore_ascii_case(language))
        .and_then(|p| p.entries.get(en))
    {
        return value;
    }
    match index {
        0 => cn,
        1 => en,
        _ => {
            let corrected = if language == "uk" {
                ukrainian_overrides().entries.get(en).map(String::as_str)
            } else {
                None
            };
            corrected
                .or_else(|| builtin_label(index, en))
                .or_else(|| {
                    if !is_traditional(language) {
                        return None;
                    }
                    TW.get_or_init(|| {
                        TRADITIONAL
                            .lines()
                            .filter_map(|line| line.split_once('\t'))
                            .collect()
                    })
                    .get(cn)
                    .copied()
                })
                .unwrap_or(en)
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traditional_supplement_is_static_and_respects_priority() {
        let source = "设备读取超时";
        let english = "Device read timed out.";
        let custom =
            [
                Pack::parse(
                    "@code = zh_TW\n@name = 私人用語\nDevice read timed out. = 讀取等待過久",
                )
                .unwrap(),
            ];
        assert_eq!(
            translate_with_packs("zh-TW", source, english, &custom),
            "讀取等待過久"
        );
        assert_eq!(translate("zh-Hant", source, english), "裝置讀取逾時");
        assert_eq!(translate("zh-HK", source, english), "裝置讀取逾時");
        assert_eq!(translate("zh-TW", source, "Settings"), "設定");
        assert_eq!(translate("zh-CN", source, english), source);
        assert_eq!(translate("en", source, english), english);
        assert_eq!(
            translate("zh-TW", "未收錄測試文字", "Unknown phrase"),
            "Unknown phrase"
        );
    }

    fn fields(source: &str) -> Vec<&str> {
        let mut result = Vec::new();
        let mut pieces = source.split('{');
        assert!(!pieces.next().unwrap().contains('}'), "{source}");
        for piece in pieces {
            let (name, rest) = piece.split_once('}').expect("unterminated field");
            assert!(!name.is_empty() && !rest.contains('}'), "{source}");
            result.push(name);
        }
        result.sort_unstable();
        result
    }

    #[test]
    fn traditional_supplement_has_unique_keys_and_preserves_fields() {
        let mut seen = std::collections::BTreeSet::new();
        for line in TRADITIONAL.lines() {
            let (key, text) = line
                .split_once('\t')
                .expect("Traditional Chinese dictionary row");
            assert!(seen.insert(key), "Duplicate key {key}");
            for cell in [key, text] {
                assert!(
                    !cell.is_empty() && cell.trim() == cell && !cell.chars().any(char::is_control),
                    "{key}"
                );
            }
            assert_eq!(fields(key), fields(text), "{key}");
            assert_eq!(translate("zh-TW", key, "unused fallback"), text);
        }
    }

    #[test]
    fn custom_pack_is_bounded_plain_text() {
        let pack=Pack::parse("\u{feff}# example\n@code = en_GB\n@name = British English\n@rtl = 0\nSettings = Preferences\nRefresh = \nUnused = {placeholder}").unwrap();
        assert_eq!(pack.code, "en-GB");
        assert_eq!(pack.entries.len(), 1);
        assert_eq!(pack.entries["Settings"], "Preferences");
        assert!(Pack::parse("@code = ../custom\n@name = Example\nSettings = ok").is_none());
        assert!(Pack::parse("@code = ja\n@name = 日本語").is_none());
    }

    #[test]
    fn display_language_then_preferences_then_english() {
        for (tag, expected) in [
            ("en-GB", "en"),
            ("zh-SG", "zh-CN"),
            ("zh-Hant-HK", "zh-TW"),
            ("zh-MO", "zh-TW"),
            ("pt-PT", "pt-BR"),
            ("it-CH", "it-IT"),
            ("de-AT", "de"),
        ] {
            assert_eq!(
                system_choice(Some(tag), || panic!("unnecessary Windows lookup")),
                expected
            );
        }
        assert_eq!(
            system_choice(Some("fi-FI"), || vec![
                "da-DK".into(),
                "fr-CA".into(),
                "en-US".into()
            ]),
            "fr"
        );
        assert_eq!(system_choice(None, || vec!["zh-Hant".into()]), "zh-TW");
        assert_eq!(system_choice(None, Vec::new), "en");
        assert_eq!(system_choice(Some("fi-FI"), || vec!["da-DK".into()]), "en");
        for &(tag, _) in builtin_languages() {
            assert_eq!(supported(tag, languages()), Some(tag));
            assert_eq!(system_choice(Some(tag), Vec::new), tag);
        }
    }

    #[test]
    fn windows_ui_language_resolves_to_a_bundled_dictionary() {
        let locale = system();
        assert!(builtin_languages().iter().any(|(tag, _)| *tag == locale));
        let prefs = preferred_languages();
        assert!(prefs.iter().all(|tag| !tag.is_empty()));
    }

    #[test]
    fn ukrainian_wording_overrides_are_applied() {
        for (english, expected) in [
            ("Offline", "Не підключено"),
            ("Disconnected", "Від’єднано"),
            ("Show disconnected devices", "Показувати від’єднані пристрої"),
            ("Full charge to disconnect", "Час від повного заряду до від’єднання"),
            ("Connection and disconnection", "Підключення й від’єднання"),
            ("Windows session disconnected", "Сеанс Windows від’єднано"),
            ("No devices", "Немає доступних пристроїв"),
            ("No devices found", "Пристроїв не знайдено"),
        ] {
            assert_eq!(translate("uk", "unused", english), expected, "{english}");
        }
        assert_eq!(translate("uk", "unused", "Unknown phrase"), "Unknown phrase");
        let guidance = translate("uk", "unused", "Some devices disconnect while still showing a charge. After three similar disconnects followed by charging, BatteryHub checks the endpoints against the observed gauge step and shows **Full charge to disconnect** with the observed percentage. Manually turning off a device can look the same. This measures the time until disconnection. Sleep followed by more use and early top-ups while still connected do not establish an empty battery.");
        assert!(guidance.contains("Час від повного заряду до від’єднання"));
        assert!(!guidance.contains("відключення"));
    }

    #[test]
    fn language_tags_and_fallback() {
        assert_eq!(translate("zh-Hans", "设置", "Settings"), "设置");
        assert_eq!(translate("zh-HK", "设置", "Settings"), "設定");
        assert_eq!(translate("ja-JP", "设置", "Settings"), "設定");
        assert_eq!(translate("en-US", "设置", "Settings"), "Settings");
        assert_eq!(translate("unlisted", "设置", "Settings"), "Settings");
        assert_eq!(translate("ja", "新", "New label"), "New label");
        assert_eq!(translate("uk-UA", "设置", "Settings"), "Налаштування");
        assert_eq!(translate("ar", "设置", "Settings"), "الإعدادات");
        assert_eq!(translate("tr_TR", "设置", "Settings"), "Ayarlar");
        assert_eq!(translate("vi", "设备", "Device"), "Thiết bị");
    }

    #[test]
    fn context_menu_covers_every_bundled_language() {
        for key in [
            "Device details",
            "Battery history",
            "Rename…",
            "Copy battery level",
            "Copy last battery level",
            "Mute low battery alerts",
            "Restore low battery alerts",
            "Hide device…",
            "Unhide device",
            "Hide",
            "Refresh devices",
            "Add device",
            "Pin device list",
            "Unpin",
            "Settings",
            "Undo",
            "Cut",
            "Copy",
            "Paste",
            "Select all",
            "Press Ctrl+V to paste.",
            "Edit",
            "Export profile",
            "Share",
            "Delete",
        ] {
            let row = DATA
                .lines()
                .find(|line| line.split_once('\t').is_some_and(|(en, _)| en == key))
                .unwrap_or_else(|| panic!("missing menu label {key}"));
            assert!(
                row.split('\t').all(|s| !s.trim().is_empty()),
                "missing translation for {key}"
            );
        }
    }

    #[test]
    fn every_row_matches_the_language_list() {
        let tags: std::collections::BTreeSet<_> =
            languages().iter().map(|(code, _)| code).collect();
        assert_eq!(tags.len(), 26);
        assert_eq!(tags.len(), languages().len());
        let mut keys = std::collections::BTreeSet::new();
        for line in DATA.lines().skip(1) {
            let cells: Vec<_> = line.split('\t').collect();
            assert_eq!(cells.len(), languages().len() - 1, "{}", cells[0]);
            assert!(keys.insert(cells[0]));
            assert!(!cells[0].is_empty());
            for (cell, (locale, _)) in cells[1..].iter().zip(&languages()[2..]) {
                assert_eq!(
                    translate(locale, "", cells[0]),
                    if cell.is_empty() { cells[0] } else { *cell }
                );
                assert!(!cell.trim().is_empty(), "missing {locale}: {}", cells[0]);
                assert_eq!(
                    fields(cell),
                    fields(cells[0]),
                    "mismatched fields in {locale}: {}",
                    cells[0]
                );
                assert_eq!(
                    cell.matches("%s").count(),
                    cells[0].matches("%s").count(),
                    "mismatched substitutions in {locale}: {}",
                    cells[0]
                );
            }
        }
        for required in [
            "Dashboard",
            "Game mode",
            "Background polling",
            "Waiting for full screen",
            "Pre-game check",
            "Settings",
            "Battery history",
            "Custom devices",
            "Help",
            "About the author",
            "General",
            "My AI client",
            "Allow AI capture and copy prompt",
            "Allow and copy prompt",
            "Copy prompt only",
            "Disconnect idle Bluetooth devices",
            "Startup apps",
            "Device detection",
            "Updates",
            "Low battery alert",
            "Refresh",
            "Save",
            "Cancel",
        ] {
            assert!(keys.contains(required), "missing {required}");
        }
    }
}
