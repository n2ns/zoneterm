//! Spacing of ZoneTerm's own lists. The values of the compact interface are all here. Its colors
//! come from `Ink`, so every theme applies to both.
use super::*;
use crate::settings::Settings;

/// The height of a row: this much more than the font size, but at least the second value.
type RowHeight = (f32, f32);

pub(super) struct Density {
    pub compact: bool,
    session: RowHeight,
    folder: RowHeight,
    file: RowHeight,
    location: RowHeight,
    status_group: RowHeight,
    /// The space between the rows of the workspace list.
    pub gap: f32,
    /// The space above and below the text of an AI session.
    pub item_padding: f32,
    /// Added to the font size for the line height of the name and the details of an AI session.
    pub item_leading: (f32, f32),
    popup_header: f32,
    /// The row with the current folder in the list of notifications.
    pub popup_folder: f32,
    pub popup_empty: f32,
    /// The height of a notification or a task, then size and line height of its two texts.
    pub notice: f32,
    pub notice_title: (f32, f32),
    pub notice_detail: (f32, f32),
    /// The query and the results of the search. A result has two texts with these line heights.
    pub search_field: f32,
    pub search_result: f32,
    pub search_lines: (f32, f32),
    /// The caption of a group in a menu has this space above and below it.
    pub caption_padding: f32,
    /// The parts of the folder picker.
    pub picker_title: f32,
    pub picker_address: f32,
    pub picker_footer: f32,
    pub picker_margin: f32,
    /// The space inside a recent folder there, and below it.
    pub picker_recent: (f32, f32),
    /// The space above and below the names of an SSH host.
    pub host_padding: f32,
}

const STANDARD: Density = Density {
    compact: false,
    session: (18., 0.),
    folder: (10., 32.),
    file: (11., 26.),
    location: (12., 28.),
    status_group: (14., 0.),
    gap: 2.,
    item_padding: 6.,
    item_leading: (7., 5.),
    popup_header: 36.,
    popup_folder: 34.,
    popup_empty: 72.,
    notice: 50.,
    notice_title: (14., 20.),
    notice_detail: (12., 17.),
    search_field: 44.,
    search_result: 44.,
    search_lines: (19., 16.),
    caption_padding: 5.,
    picker_title: 50.,
    picker_address: 36.,
    picker_footer: 60.,
    picker_margin: 10.,
    picker_recent: (6., 2.),
    host_padding: 4.,
};

// The least heights leave room for the buttons in a row, which keep their size.
const COMPACT: Density = Density {
    compact: true,
    session: (9., 24.),
    folder: (9., 28.),
    file: (7., 24.),
    location: (8., 24.),
    status_group: (9., 0.),
    gap: 1.,
    item_padding: 3.,
    item_leading: (5., 3.),
    popup_header: 28.,
    popup_folder: 28.,
    popup_empty: 48.,
    notice: 38.,
    notice_title: (13., 18.),
    notice_detail: (12., 16.),
    search_field: 36.,
    search_result: 36.,
    search_lines: (18., 16.),
    caption_padding: 3.,
    picker_title: 42.,
    picker_address: 32.,
    picker_footer: 48.,
    picker_margin: 6.,
    picker_recent: (3., 1.),
    host_padding: 2.,
};

impl Density {
    fn of(settings: &Settings) -> &'static Self {
        if settings.compact_ui {
            &COMPACT
        } else {
            &STANDARD
        }
    }

    pub fn session(&self, font: f32) -> f32 {
        Self::row(self.session, font)
    }

    pub fn folder(&self, font: f32) -> f32 {
        Self::row(self.folder, font)
    }

    pub fn file(&self, font: f32) -> f32 {
        Self::row(self.file, font)
    }

    pub fn location(&self, font: f32) -> f32 {
        Self::row(self.location, font)
    }

    pub fn status_group(&self, font: f32) -> f32 {
        Self::row(self.status_group, font)
    }

    fn row((extra, least): RowHeight, font: f32) -> f32 {
        (font + extra).max(least)
    }

    /// The header of a popup, whose button grows with the interface font.
    pub fn popup_header(&self, settings: &Settings) -> gpui::Pixels {
        let height = px(self.popup_header);
        if self.compact {
            height.max(settings.ui_px(24.))
        } else {
            height
        }
    }

    /// The height of a row in a menu or a picker that has the `standard` one in the standard
    /// interface. The icons in it keep their size.
    pub fn menu_row(&self, standard: gpui::Pixels, settings: &Settings) -> gpui::Pixels {
        if self.compact {
            px(26.).max(settings.ui_px(20.)).min(standard)
        } else {
            standard
        }
    }

    /// The space around the list in a popup that has the `standard` one otherwise.
    pub fn popup_padding(&self, standard: f32) -> gpui::Pixels {
        px(if self.compact { 4. } else { standard })
    }

    /// The corners of a row that has `standard` ones in the standard interface.
    pub fn corner(&self, standard: f32) -> gpui::Pixels {
        px(if self.compact { 3. } else { standard })
    }

    /// The corners of a notification or a task. Compact ones are separated by lines instead.
    pub fn notice_corner(&self) -> gpui::Pixels {
        px(if self.compact { 0. } else { 6. })
    }

    /// A line above `part`, only in the compact interface.
    pub fn line_above<E: Styled>(&self, part: E, ink: Ink) -> E {
        if self.compact {
            part.border_t_1().border_color(ink.rgb(BORDER))
        } else {
            part
        }
    }

    /// A line below the header of a panel, only in the compact interface.
    pub fn line_below<E: Styled>(&self, header: E, ink: Ink) -> E {
        if self.compact {
            header.border_b_1().border_color(ink.rgb(BORDER))
        } else {
            header
        }
    }
}

impl Workspace {
    pub(super) fn density(&self) -> &'static Density {
        Density::of(self.settings())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{settings::FontTarget, theme::Theme};

    #[test]
    fn compact_rows_are_lower_and_fit_their_text_and_buttons_at_every_font_size() {
        let (min, max) = FontTarget::Sidebar.limits();
        for size in min..=max {
            let font = size as f32;
            for (row, line, button) in [
                (Density::session as fn(&Density, f32) -> f32, 6., 22.),
                (Density::folder, 6., 24.),
                (Density::file, 6., 22.),
            ] {
                let compact = row(&COMPACT, font);
                assert!(compact < row(&STANDARD, font), "{size} px");
                assert!(compact >= (font + line).max(button), "{size} px");
            }
            for row in [Density::location, Density::status_group] {
                assert!(row(&COMPACT, font) < row(&STANDARD, font), "{size} px");
            }
        }
    }

    #[test]
    fn compact_notices_fit_their_text_at_every_font_size() {
        let (min, max) = FontTarget::Interface.limits();
        for ui_size in min..=max {
            let mut settings = Settings::default();
            settings.ui_size = ui_size;
            for density in [&STANDARD, &COMPACT] {
                let text = settings.ui_px(density.notice_title.1 + density.notice_detail.1);
                assert!(settings.ui_extent(density.notice) > text, "{ui_size} px");
                // "Mark all as read" is in the header.
                let button = px(26.).max(settings.ui_px(22.));
                assert!(density.popup_header(&settings) >= button, "{ui_size} px");
            }
        }
    }

    #[test]
    fn compact_menus_are_lower_and_fit_their_text_at_every_font_size() {
        let (min, max) = FontTarget::Interface.limits();
        let mut settings = Settings::default();
        for ui_size in min..=max {
            settings.ui_size = ui_size;
            // From the menu of a tab to the launcher.
            for standard in [style::menu::GROUP, style::menu::LAUNCHER].map(px) {
                assert_eq!(STANDARD.menu_row(standard, &settings), standard);
                let compact = COMPACT.menu_row(standard, &settings);
                assert!(compact < standard, "{ui_size} px");
                assert!(compact >= px(ui_size as f32 + 6.), "{ui_size} px");
            }
            // The menu of a tab has lower rows in a short window.
            assert_eq!(
                COMPACT.menu_row(px(style::menu::SHORT), &settings),
                px(style::menu::SHORT)
            );
            for density in [&STANDARD, &COMPACT] {
                let lines = settings.ui_px(density.search_lines.0 + density.search_lines.1);
                assert!(
                    settings.ui_extent(density.search_result) > lines,
                    "{ui_size} px"
                );
                let button = px(32.).max(settings.ui_px(26.));
                assert!(px(density.picker_footer) > button, "{ui_size} px");
            }
        }
    }

    #[test]
    fn separators_are_visible_in_every_theme() {
        for theme in [Theme::Dark, Theme::Light]
            .into_iter()
            .chain(Theme::PRESETS.map(|(theme, _)| theme))
        {
            let ink = Ink::new(theme, gpui::WindowAppearance::Dark);
            for background in [PANEL, POPUP_BG] {
                assert_ne!(ink.color(BORDER), ink.color(background), "{theme:?}");
            }
        }
    }
}
