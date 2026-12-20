//! Windows UI dictionaries. Selected BatteryHub translations from
//! https://github.com/krisgfx9/Wireless-Device-Battery-Monitor/tree/2c90c5c0b35dce82df7c3b0258453d1f63767e13/lang
//! by the upstream translation contributors (GPL-3.0-or-later), adapted
//! and supplemented for the shorter controls in the Rust dashboard.
//!
//! labels.tsv uses the English UI text as its first column. The first row
//! gives locale codes and native names. English and Simplified Chinese are
//! supplied by the caller to allow new labels to work immediately.

use std::{collections::BTreeMap, sync::OnceLock};
use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;

const DATA: &str = include_str!("lang/labels.tsv");

pub fn languages() -> &'static [(&'static str, &'static str)] {
    static LANGUAGES: OnceLock<Vec<(&str, &str)>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let mut choices = vec![("zh-CN", "简体中文"), ("en", "English")];
        choices.extend(
            DATA.lines()
                .next()
                .unwrap_or_default()
                .split('\t')
                .skip(1)
                .filter_map(|s| s.split_once('=')),
        );
        choices
    })
}

fn resolve(locale: &str) -> usize {
    let base = locale.split(['-', '_']).next().unwrap_or_default();
    if base.eq_ignore_ascii_case("zh") {
        let traditional = locale.split(['-', '_']).any(|part| {
            ["TW", "HK", "MO", "Hant"]
                .iter()
                .any(|v| v.eq_ignore_ascii_case(part))
        });
        return if traditional { 2 } else { 0 };
    }
    languages()
        .iter()
        .position(|(code, _)| {
            code.split('-')
                .next()
                .is_some_and(|language| language.eq_ignore_ascii_case(base))
        })
        .unwrap_or(1)
}

pub fn system() -> String {
    let mut name = [0u16; 85];
    // SAFETY: buffer size in UTF-16 code units, including the terminating NUL.
    let count = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    if count <= 1 {
        return "en".into();
    }
    let tag = String::from_utf16_lossy(&name[..count as usize - 1]);
    languages()[resolve(&tag)].0.to_owned()
}

pub fn translate<'a>(locale: &str, cn: &'a str, en: &'a str) -> &'a str {
    static ROWS: OnceLock<BTreeMap<&str, Vec<&str>>> = OnceLock::new();
    let index = resolve(locale);
    match index {
        0 => cn,
        1 => en,
        _ => ROWS
            .get_or_init(|| {
                DATA.lines()
                    .skip(1)
                    .filter_map(|line| {
                        let (key, values) = line.split_once('\t')?;
                        Some((key, values.split('\t').collect()))
                    })
                    .collect()
            })
            .get(en)
            .and_then(|row| row.get(index - 2))
            .copied()
            .filter(|s| !s.is_empty())
            .unwrap_or(en),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_tags_and_fallback() {
        assert_eq!(translate("zh-Hans", "设置", "Settings"), "设置");
        assert_eq!(translate("zh-HK", "设置", "Settings"), "設定");
        assert_eq!(translate("ja-JP", "设置", "Settings"), "設定");
        assert_eq!(translate("en-US", "设置", "Settings"), "Settings");
        assert_eq!(translate("unlisted", "设置", "Settings"), "Settings");
        assert_eq!(translate("ja", "新", "New label"), "New label");
    }

    #[test]
    fn every_row_matches_the_language_list() {
        let mut keys = std::collections::BTreeSet::new();
        for line in DATA.lines().skip(1) {
            let cells: Vec<_> = line.split('\t').collect();
            assert_eq!(cells.len(), languages().len() - 1, "{}", cells[0]);
            assert!(keys.insert(cells[0]));
            assert!(cells.iter().all(|s| !s.is_empty()));
        }
        assert!(keys.len() >= 125);
    }
}
