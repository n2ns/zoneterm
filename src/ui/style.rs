//! The corners, text sizes and rows that the whole interface shares.
//!
//! Colors are in `src/theme/workbench.rs`, and what the compact style changes in `density.rs`.
//! Distances that only one layout uses stay in that layout.
use super::*;

/// What covers the window behind a dialog, with its opacity.
pub(super) const DIALOG_BACKDROP: u32 = 0x06080e85;
pub(super) const SEARCH_BACKDROP: u32 = 0x06080e55;

/// The radius of corners.
pub(super) mod corner {
    pub const SWATCH: f32 = 2.;
    pub const TAB: f32 = 3.;
    /// Small buttons, and rows in menus and in the sidebar.
    pub const SMALL: f32 = 4.;
    /// Rows in popups, and buttons in headers.
    pub const ROW: f32 = 5.;
    /// Buttons and rows in dialogs and settings.
    pub const CONTROL: f32 = 6.;
    /// Fields and boxes.
    pub const FIELD: f32 = 7.;
    /// Every popup and menu.
    pub const POPUP: f32 = 8.;
    pub const CARD: f32 = 9.;
    pub const DIALOG: f32 = 12.;
    pub const LOGO: f32 = 15.;
}

/// Text sizes for `Settings::ui_px`, which follows the interface font.
pub(super) mod text {
    pub const TINY: f32 = 11.;
    /// Details, captions and hints.
    pub const SMALL: f32 = 12.;
    pub const BODY: f32 = 13.;
    /// The names in lists.
    pub const NAME: f32 = 14.;
    pub const HEADING: f32 = 15.;
    pub const HANDOFF: f32 = 16.;
    pub const DIALOG: f32 = 17.;
    pub const BRAND: f32 = 18.;
    pub const TITLE: f32 = 19.;
    /// The name of the application on the start page.
    pub const WELCOME: f32 = 28.;
}

/// The standard heights of rows for `Density::menu_row`.
pub(super) mod menu {
    /// The heading of a group, and the menu of a tab or a file.
    pub const GROUP: f32 = 30.;
    /// The menu of a tab or a file in a short window.
    pub const SHORT: f32 = 24.;
    pub const TITLE_BAR: f32 = 32.;
    pub const ENTRY: f32 = 34.;
    /// Folders and hosts in a picker.
    pub const PICKER: f32 = 35.;
    pub const LAUNCHER: f32 = 36.;
}

/// The height of the buttons in a dialog.
pub(super) fn dialog_button(settings: &crate::settings::Settings) -> gpui::Pixels {
    px(34.).max(settings.ui_px(26.))
}

impl Ink {
    /// The line between the groups of a menu.
    pub(super) fn separator(self) -> Div {
        div().flex_none().h(px(1.)).my(px(4.)).bg(self.rgb(BORDER))
    }
}
