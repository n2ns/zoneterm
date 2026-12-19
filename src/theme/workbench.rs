//! Map native dark UI colors to the active workbench palette.
use super::Theme;
use crate::colors;

pub(crate) const MINT: u32 = 0x78e1c1;
pub(crate) const TEXT: u32 = 0xe9e9ed;
pub(crate) const MUTED: u32 = 0xa3a5af;
pub(crate) const QUIET: u32 = 0x888b97;
pub(crate) const BORDER: u32 = 0x2a2b31;
pub(crate) const PANE_DIVIDER: u32 = 0x606b7c;
pub(crate) const PANEL: u32 = 0x17181c;
pub(crate) const HOVER: u32 = 0x24252b;
pub(crate) const STRIP: u32 = 0x15161a;
pub(crate) const TITLE_BG: u32 = 0x1b1c1e;
pub(crate) const POPUP_BG: u32 = 0x202125;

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

    pub(crate) fn color(self, value: u32) -> u32 {
        let palette = match self.preset() {
            Some(palette) => palette,
            None if self.light => &LIGHT,
            None => return value,
        };
        match value {
            colors::BACKGROUND => palette.background,
            colors::FOREGROUND => palette.foreground,
            TEXT => palette.text,
            STRIP => palette.strip,
            TITLE_BG => palette.title,
            POPUP_BG => palette.inactive_title,
            PANEL => palette.panel,
            PANE_DIVIDER => palette.divider,
            BORDER => palette.border,
            0x373940 | 0x383941 | 0x393a40 | 0x383a41 => palette.strong_border,
            0x1b1c21 => palette.tab,
            0x222329 | 0x26272d => palette.input,
            0x34353a | 0x303b48 | 0x36373d | 0x303137 | 0x323337 => palette.raised,
            HOVER | 0x2b2c30 => palette.hover,
            0x262b2e => palette.selected,
            0x143933 | 0x182e2c | 0x20332f | 0x203b34 | 0x203e38 => palette.accent_bg,
            0x1b312c | 0x284c42 | 0x2c534a => palette.accent_hover,
            0x395d53 | 0x517e70 => self.accent().unwrap_or(0x8bc5b5),
            0x4fb89d => palette.accent,
            MINT | 0xb4efda => palette.mint,
            0x6b343c | 0x673942 if self.light => 0xffdadd,
            0xff9d95 | 0xffaaa0 if self.light => 0xb22c41,
            QUIET => palette.quiet,
            MUTED | 0xa2a4af | 0xaaacb6 | 0xa5b8b5 | 0xb2b3b9 => palette.muted,
            0xc5cdd8 | 0xbcc1ca | 0xc4c8d0 | 0xb8bac3 | 0xb9bbc3 | 0xc6c7ce => palette.subtle,
            _ => value,
        }
    }
}
