//! The colors of ZoneTerm's own interface in every theme.
use super::Theme;
use crate::colors;

/// A color of ZoneTerm's own interface. Every one is a constant below, so none can miss a theme.
#[derive(Clone, Copy)]
pub(crate) struct Color {
    dark: u32,
    others: Others,
}

/// Where a color comes from outside the native dark theme.
#[derive(Clone, Copy)]
enum Others {
    Palette(fn(&Workbench) -> u32),
    /// The accent of a preset, and this color in the native light theme.
    Accent(u32),
    /// This color in every light theme, and the dark one in the others.
    Fixed(u32),
}

impl Color {
    const fn palette(dark: u32, pick: fn(&Workbench) -> u32) -> Self {
        Self {
            dark,
            others: Others::Palette(pick),
        }
    }

    const fn accent(dark: u32, light: u32) -> Self {
        Self {
            dark,
            others: Others::Accent(light),
        }
    }

    const fn fixed(dark: u32, light: u32) -> Self {
        Self {
            dark,
            others: Others::Fixed(light),
        }
    }
}

/// The background of a terminal and of the pages in its place.
pub(crate) const CANVAS: Color = Color::palette(colors::BACKGROUND, |p| p.background);
pub(crate) const CANVAS_TEXT: Color = Color::palette(colors::FOREGROUND, |p| p.foreground);
pub(crate) const TEXT: Color = Color::palette(0xe9e9ed, |p| p.text);
/// Text between `TEXT` and `MUTED`.
pub(crate) const SUBTLE: Color = Color::palette(0xc6c7ce, |p| p.subtle);
pub(crate) const PATH_TEXT: Color = Color::palette(0xbcc1ca, |p| p.subtle);
pub(crate) const HOST_TEXT: Color = Color::palette(0xb8bac3, |p| p.subtle);
pub(crate) const MUTED: Color = Color::palette(0xa3a5af, |p| p.muted);
pub(crate) const QUIET: Color = Color::palette(0x888b97, |p| p.quiet);
pub(crate) const MINT: Color = Color::palette(0x78e1c1, |p| p.mint);
pub(crate) const ACCENT: Color = Color::palette(0x4fb89d, |p| p.accent);
pub(crate) const BORDER: Color = Color::palette(0x2a2b31, |p| p.border);
/// The border of popups, menus and dialogs.
pub(crate) const POPUP_BORDER: Color = Color::palette(0x383a41, |p| p.strong_border);
pub(crate) const PANE_DIVIDER: Color = Color::palette(0x606b7c, |p| p.divider);
pub(crate) const PANEL: Color = Color::palette(0x17181c, |p| p.panel);
pub(crate) const STRIP: Color = Color::palette(0x15161a, |p| p.strip);
pub(crate) const TITLE_BG: Color = Color::palette(0x1b1c1e, |p| p.title);
pub(crate) const POPUP_BG: Color = Color::palette(0x202125, |p| p.inactive_title);
pub(crate) const TAB_BG: Color = Color::palette(0x1b1c21, |p| p.tab);
pub(crate) const FIELD_BG: Color = Color::palette(0x222329, |p| p.input);
/// The row or button under the pointer.
pub(crate) const HOVER: Color = Color::palette(0x24252b, |p| p.hover);
pub(crate) const MENU_HOVER: Color = Color::palette(0x36373d, |p| p.raised);
pub(crate) const RAISED: Color = Color::palette(0x34353a, |p| p.raised);
pub(crate) const TOOL_HOVER: Color = Color::palette(0x303137, |p| p.raised);
pub(crate) const CAPTION_HOVER: Color = Color::palette(0x323337, |p| p.raised);
pub(crate) const CARD_HOVER: Color = Color::palette(0x303b48, |p| p.raised);
/// The row of the current terminal or page.
pub(crate) const CURRENT: Color = Color::palette(0x262b2e, |p| p.selected);
/// The chosen entry of a list, a picker or a setting.
pub(crate) const SELECTED: Color = Color::palette(0x20332f, |p| p.accent_bg);
pub(crate) const ACCENT_TINT: Color = Color::palette(0x182e2c, |p| p.accent_bg);
pub(crate) const ACCENT_DEEP: Color = Color::palette(0x143933, |p| p.accent_bg);
/// The main button of a page, and the one that hands off to an AI.
pub(crate) const ACTION_BG: Color = Color::palette(0x203e38, |p| p.accent_bg);
pub(crate) const ACTION_HOVER: Color = Color::palette(0x2c534a, |p| p.accent_hover);
/// The button that confirms a dialog.
pub(crate) const CONFIRM_BG: Color = Color::palette(0x203b34, |p| p.accent_bg);
pub(crate) const CONFIRM_HOVER: Color = Color::palette(0x284c42, |p| p.accent_hover);
pub(crate) const CONFIRM_PRESSED: Color = Color::palette(0x1b312c, |p| p.accent_hover);
pub(crate) const CONFIRM_TEXT: Color = Color::palette(0xb4efda, |p| p.mint);
pub(crate) const CONFIRM_BORDER: Color = Color::accent(0x395d53, 0x8bc5b5);
pub(crate) const CONFIRM_BORDER_HOVER: Color = Color::accent(0x517e70, 0x8bc5b5);
pub(crate) const USAGE_CLAUDE: Color = Color::fixed(0xd97757, 0xc15f3c);
pub(crate) const USAGE_CODEX: Color = Color::fixed(0xe6e6ea, 0x1f1f1f);
pub(crate) const USAGE_AGY: Color = Color::fixed(0x4fc3f7, 0x0288d1);
pub(crate) const USAGE_WARNING: Color = Color::fixed(0xe8c34a, 0x9a7400);
/// Redder than `DANGER`, which looks like the orange of Claude in a thin line.
pub(crate) const USAGE_CRITICAL: Color = Color::fixed(0xff4d4f, 0xb22c41);
pub(crate) const DANGER: Color = Color::fixed(0xff9d95, 0xb22c41);
pub(crate) const ERROR: Color = Color::fixed(0xffaaa0, 0xb22c41);
pub(crate) const DANGER_HOVER: Color = Color::fixed(0x6b343c, 0xffdadd);
/// The button that closes or deletes, in every theme.
pub(crate) const DELETE_BG: Color = Color::fixed(0xb12e42, 0xb12e42);
pub(crate) const DELETE_HOVER: Color = Color::fixed(0xc6394d, 0xc6394d);
pub(crate) const CAPTION_CLOSE: Color = Color::fixed(0xc42b1c, 0xc42b1c);
pub(crate) const WHITE: Color = Color::fixed(0xffffff, 0xffffff);
pub(crate) const LOGO_BG: Color = Color::fixed(0x22242a, 0x22242a);
pub(crate) const FILE_BLUE: Color = Color::fixed(0x69b7ea, 0x176cab);
pub(crate) const FILE_CONFIG: Color = Color::fixed(0xe5bd78, 0x905e10);
pub(crate) const LINK: Color = Color::fixed(0x58a6ff, 0x0969da);
pub(crate) const CODE: Color = Color::fixed(0xd2a8ff, 0x8250df);

pub(super) struct Workbench {
    pub(super) background: u32,
    pub(super) foreground: u32,
    pub(super) text: u32,
    pub(super) strip: u32,
    pub(super) title: u32,
    pub(super) inactive_title: u32,
    pub(super) panel: u32,
    pub(super) divider: u32,
    pub(super) border: u32,
    pub(super) strong_border: u32,
    pub(super) tab: u32,
    pub(super) input: u32,
    pub(super) raised: u32,
    pub(super) hover: u32,
    pub(super) selected: u32,
    pub(super) accent_bg: u32,
    pub(super) accent_hover: u32,
    pub(super) mint: u32,
    pub(super) quiet: u32,
    pub(super) muted: u32,
    pub(super) subtle: u32,
    pub(super) accent: u32,
}

const LIGHT: Workbench = Workbench {
    background: 0xffffff,
    foreground: 0x242832,
    text: 0x242832,
    strip: 0xeff1f5,
    title: 0xeff1f5,
    inactive_title: 0xffffff,
    panel: 0xf6f7fa,
    divider: 0x818c9d,
    border: 0xd9dde5,
    strong_border: 0xd9dde5,
    tab: 0xe5e8ef,
    input: 0xe5e8ef,
    raised: 0xd9dfe8,
    hover: 0xe6eaf0,
    selected: 0xd7eee8,
    accent_bg: 0xd7eee8,
    accent_hover: 0xc0e5da,
    mint: 0x08775e,
    quiet: 0x697281,
    muted: 0x545f70,
    subtle: 0x3e4654,
    accent: 0x08775e,
};

// The tab strip cache tracks both the theme and the current system appearance.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Ink {
    theme: Theme,
    pub(crate) light: bool,
}

impl Ink {
    pub(crate) fn new(theme: Theme, appearance: gpui::WindowAppearance) -> Self {
        Self {
            theme,
            light: theme.is_light(appearance),
        }
    }

    fn preset(self) -> Option<&'static Workbench> {
        self.theme.preset().map(|(workbench, _)| workbench)
    }

    pub(crate) fn accent(self) -> Option<u32> {
        self.preset().map(|p| p.accent)
    }

    pub(crate) fn color(self, color: Color) -> u32 {
        match (color.others, self.preset()) {
            (Others::Palette(pick), Some(palette)) => pick(palette),
            (Others::Palette(pick), None) if self.light => pick(&LIGHT),
            (Others::Accent(_), Some(palette)) => palette.accent,
            (Others::Accent(light) | Others::Fixed(light), _) if self.light => light,
            _ => color.dark,
        }
    }
}
