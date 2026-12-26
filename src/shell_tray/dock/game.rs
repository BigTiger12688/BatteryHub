//! The ordinary game overlay and its in-app preview share the desktop palettes.
//! Stock pixel artwork and user taskbar designs retain their own colour rules.
use super::{Rgb, Settings, icons, pixels};
use serde::Deserialize;
use std::{collections::HashMap, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Palette {
    pub(super) paper: Rgb,
    pub(super) ink: Rgb,
    pub(super) accent: Rgb,
    pub(super) light: bool,
}

impl Palette {
    pub(crate) fn resolve(settings: &Settings) -> Self {
        let config = &settings.game_overlay;
        match config.appearance.as_str() {
            "custom" if config.style != "dock" => {
                let paper = icons::accent(&config.background);
                let ink = icons::accent(&config.foreground);
                return Self {
                    paper,
                    ink,
                    accent: ink,
                    light: icons::contrast(paper)[0] < 128,
                };
            }
            "light" | "dark" if config.style != "dock" => {
                let light = config.appearance == "light";
                return Self::named(if light { "snow" } else { "onyx" }, light);
            }
            _ => {}
        }
        let dark = settings.dark.unwrap_or_else(pixels::system_is_dark);
        let name = if dark {
            &settings.theme_dark
        } else {
            &settings.theme_light
        };
        Self::named(name, !dark)
    }

    fn named(name: &str, light: bool) -> Self {
        #[derive(Deserialize)]
        struct Source {
            name: String,
            dark: bool,
            background: String,
            foreground: String,
            accent: String,
        }
        static MAP: OnceLock<HashMap<String, Palette>> = OnceLock::new();
        let map = MAP.get_or_init(|| {
            serde_json::from_str::<Vec<Source>>(include_str!("../../../frontend/src/Palettes.json"))
                .expect("invalid desktop palettes")
                .into_iter()
                .map(|v| {
                    (
                        v.name.to_ascii_lowercase().replace(' ', "-"),
                        Palette {
                            paper: icons::accent(&v.background),
                            ink: icons::accent(&v.foreground),
                            accent: icons::accent(&v.accent),
                            light: !v.dark,
                        },
                    )
                })
                .collect()
        });
        *map.get(name)
            .filter(|p| p.light == light)
            .unwrap_or_else(|| &map[if light { "snow" } else { "onyx" }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_defaults_to_actual_desktop_colors_and_custom_is_independent() {
        let mut s = Settings {
            dark: Some(false),
            theme_light: "lagoon".into(),
            theme_dark: "carmine".into(),
            ..Default::default()
        };
        let day = Palette::resolve(&s);
        assert_eq!(day.paper, icons::accent("#dbeeed"));
        assert_eq!(day.ink, icons::accent("#102e31"));
        s.dark = Some(true);
        assert_eq!(Palette::resolve(&s).accent, icons::accent("#ff8cb1"));
        s.game_overlay.appearance = "custom".into();
        s.game_overlay.background = "#192340".into();
        s.game_overlay.foreground = "#ffccaa".into();
        let custom = Palette::resolve(&s);
        assert_eq!(custom.ink, icons::accent("#ffccaa"));
        assert_eq!(custom.paper, icons::accent("#192340"));
        s.dark = Some(false);
        assert_eq!(Palette::resolve(&s), custom);
        s.game_overlay.style = "dock".into();
        assert_eq!(Palette::resolve(&s), day);
    }
}
