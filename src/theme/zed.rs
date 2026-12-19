//! Zed-inspired surfaces with independent terminal and workbench contrast.
use super::Workbench;
use crate::colors::{ZED_ONE_DARK, ZED_ONE_LIGHT};

pub(super) const DARK: Workbench = Workbench {
    background: ZED_ONE_DARK.background,
    foreground: ZED_ONE_DARK.foreground,
    text: 0xdce1eb,
    strip: 0x2f343e,
    title: 0x3b414d,
    inactive_title: 0x323844,
    panel: 0x2f343e,
    divider: 0x79859a,
    border: 0x464b57,
    strong_border: 0x596272,
    tab: 0x363d49,
    input: ZED_ONE_DARK.background,
    raised: 0x414c5d,
    hover: 0x3d4450,
    selected: 0x414c5d,
    accent_bg: 0x35485f,
    accent_hover: 0x405773,
    mint: ZED_ONE_DARK.cursor,
    quiet: 0x9da8bb,
    muted: 0xb4bdcd,
    subtle: 0xc5cdd9,
    accent: 0x6ca4e6,
};

pub(super) const LIGHT: Workbench = Workbench {
    background: ZED_ONE_LIGHT.background,
    foreground: ZED_ONE_LIGHT.foreground,
    text: 0x333c4c,
    strip: 0xf1f3f6,
    title: 0xe6eaf0,
    inactive_title: 0xf5f7fa,
    panel: 0xf1f3f6,
    divider: 0x7d899b,
    border: 0xd5dae2,
    strong_border: 0xb3bdcc,
    tab: 0xe8ecf2,
    input: 0xffffff,
    raised: 0xdce2ec,
    hover: 0xe1e6ed,
    selected: 0xd6e3f4,
    accent_bg: 0xdbe9fa,
    accent_hover: 0xc7ddf6,
    mint: ZED_ONE_LIGHT.cursor,
    quiet: 0x626e80,
    muted: 0x535e70,
    subtle: 0x485467,
    accent: 0x3878c0,
};

#[test]
fn zed_presets_keep_text_legible_on_neutral_surfaces() {
    use crate::colors::contrast::{Role, readable};

    for (ui, terminal) in [(DARK, &ZED_ONE_DARK), (LIGHT, &ZED_ONE_LIGHT)] {
        for surface in [ui.background, ui.panel, ui.title, ui.hover, ui.selected] {
            assert_eq!(readable(ui.text, surface, Role::Text), ui.text);
            assert_eq!(readable(ui.muted, surface, Role::Inactive), ui.muted);
        }
        let (fg, bg) = terminal.selection;
        assert_eq!(readable(fg, bg, Role::Text), fg);
        for color in &terminal.ansi[1..] {
            assert_eq!(readable(*color, terminal.background, Role::Alert), *color);
        }
    }
}
