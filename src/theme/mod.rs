//! Built-in appearance, folder inheritance and terminal palette selection.
mod directory;
mod solarized;
mod terminal;
mod vscode;
mod workbench;
mod zed;

use crate::colors::{self, Palette, Scheme};
pub(crate) use directory::DirectoryThemes;
use gpui::WindowAppearance;
use serde::{Deserialize, Serialize};
pub(crate) use workbench::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Scope {
    #[default]
    App,
    Terminals,
    Folder,
    Tab,
}

// Keep the original terminal_scheme field and its five on-disk spellings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum TerminalDefault {
    #[default]
    #[serde(rename = "follow_theme")]
    FollowApp,
    #[serde(untagged)]
    Custom(Theme),
}

impl TerminalDefault {
    pub(crate) fn resolve(self, app: Theme) -> Theme {
        match self {
            Self::FollowApp => app,
            Self::Custom(theme) => theme,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Theme {
    Light,
    #[default]
    Dark,
    System,
    DarkPlus,
    LightPlus,
    DarkModern,
    LightModern,
    KimbieDark,
    #[serde(rename = "solarized_dark", alias = "solarizeddark")]
    SolarizedDark,
    #[serde(rename = "solarized_light", alias = "solarizedlight")]
    SolarizedLight,
    Dracula,
    #[serde(rename = "one_dark")]
    OneDark,
    #[serde(rename = "zed_one_dark")]
    ZedOneDark,
    #[serde(rename = "zed_one_light")]
    ZedOneLight,
}

impl Theme {
    pub(crate) const PRESETS: [(Self, &'static str); 9] = [
        (Self::ZedOneDark, "Zed One Dark"),
        (Self::ZedOneLight, "Zed One Light"),
        (Self::DarkPlus, "Dark+"),
        (Self::LightPlus, "Light+"),
        (Self::DarkModern, "Dark Modern"),
        (Self::LightModern, "Light Modern"),
        (Self::KimbieDark, "Kimbie Dark"),
        (Self::SolarizedDark, "Solarized Dark"),
        (Self::SolarizedLight, "Solarized Light"),
    ];

    pub(crate) const TERMINAL_PRESETS: [(Self, &'static str); 2] =
        [(Self::Dracula, "Dracula"), (Self::OneDark, "One Dark")];

    fn preset(self) -> Option<(&'static Workbench, &'static Palette)> {
        Some(match self {
            Self::DarkPlus => (&vscode::DARK_PLUS, &colors::VSCODE_DARK_PLUS),
            Self::LightPlus => (&vscode::LIGHT_PLUS, &colors::VSCODE_LIGHT_PLUS),
            Self::DarkModern => (&vscode::DARK_MODERN, &colors::VSCODE_DARK_MODERN),
            Self::LightModern => (&vscode::LIGHT_MODERN, &colors::VSCODE_LIGHT_MODERN),
            Self::KimbieDark => (&vscode::KIMBIE_DARK, &colors::VSCODE_KIMBIE_DARK),
            Self::SolarizedDark => (&solarized::DARK, Scheme::SolarizedDark.palette(false)),
            Self::SolarizedLight => (&solarized::LIGHT, Scheme::SolarizedLight.palette(true)),
            Self::Dracula => (&terminal::DRACULA, Scheme::Dracula.palette(false)),
            Self::OneDark => (&terminal::ONE_DARK, Scheme::OneDark.palette(false)),
            Self::ZedOneDark => (&zed::DARK, &colors::ZED_ONE_DARK),
            Self::ZedOneLight => (&zed::LIGHT, &colors::ZED_ONE_LIGHT),
            Self::Dark | Self::Light | Self::System => return None,
        })
    }

    pub fn is_light(self, appearance: WindowAppearance) -> bool {
        match self {
            Self::System => matches!(
                appearance,
                WindowAppearance::Light | WindowAppearance::VibrantLight
            ),
            Self::Light => true,
            _ => self.preset().is_some_and(|(_, palette)| palette.light),
        }
    }

    pub fn palette(self, light: bool) -> &'static Palette {
        self.preset().map_or_else(
            || Scheme::FollowTheme.palette(light),
            |(_, palette)| palette,
        )
    }

    pub fn terminal_palette(self, appearance: WindowAppearance) -> &'static Palette {
        self.palette(self.is_light(appearance))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn presets_pair_the_workbench_and_terminal() {
        for (theme, name) in Theme::PRESETS.into_iter().chain(Theme::TERMINAL_PRESETS) {
            let dark = Ink::new(theme, WindowAppearance::Dark);
            let light = Ink::new(theme, WindowAppearance::Light);
            let palette = theme.palette(dark.light);
            assert!(dark == light, "{name}");
            assert_eq!(dark.light, palette.light, "{name}");
            assert_ne!(dark.color(PANEL), dark.color(TEXT), "{name}");
            assert_ne!(dark.color(PANEL), dark.color(PANE_DIVIDER), "{name}");

            let json = serde_json::to_string(&theme).unwrap();
            assert_eq!(serde_json::from_str::<Theme>(&json).unwrap(), theme);
        }
    }

    #[test]
    fn legacy_terminal_settings_round_trip() {
        for (name, selected) in [
            ("follow_theme", TerminalDefault::FollowApp),
            (
                "solarized_light",
                TerminalDefault::Custom(Theme::SolarizedLight),
            ),
            (
                "solarized_dark",
                TerminalDefault::Custom(Theme::SolarizedDark),
            ),
            ("dracula", TerminalDefault::Custom(Theme::Dracula)),
            ("one_dark", TerminalDefault::Custom(Theme::OneDark)),
        ] {
            let value = serde_json::json!(name);
            assert_eq!(
                serde_json::from_value::<TerminalDefault>(value.clone()).unwrap(),
                selected
            );
            assert_eq!(serde_json::to_value(selected).unwrap(), value);
        }
        assert_eq!(
            serde_json::from_value::<Theme>(serde_json::json!("solarizeddark")).unwrap(),
            Theme::SolarizedDark
        );
    }

    #[test]
    fn solarized_reuses_existing_schemes() {
        for (theme, scheme, background) in [
            (Theme::SolarizedDark, Scheme::SolarizedDark, 0x002b36),
            (Theme::SolarizedLight, Scheme::SolarizedLight, 0xfdf6e3),
        ] {
            let ink = Ink::new(theme, WindowAppearance::Dark);
            assert_eq!(ink.color(colors::BACKGROUND), background);
            let palette = theme.palette(ink.light);
            assert!(std::ptr::eq(palette, scheme.palette(ink.light)));
            assert_eq!(palette.background, background);
        }
    }
}
