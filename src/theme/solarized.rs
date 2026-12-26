//! Solarized workbench colors from VS Code's theme-solarized-dark and
//! theme-solarized-light, with stronger text and pane dividers for ZoneTerm.

use super::Workbench;

pub(super) const DARK: Workbench = Workbench {
    background: 0x002b36,
    foreground: 0x839496,
    text: 0xd6dbdb,
    strip: 0x004052,
    title: 0x002c39,
    inactive_title: 0x0e2931,
    panel: 0x00212b,
    divider: 0x657b83,
    border: 0x16404b,
    strong_border: 0x38616b,
    tab: 0x003847,
    input: 0x003847,
    raised: 0x004454,
    hover: 0x003847,
    selected: 0x005a6f,
    accent_bg: 0x004454,
    accent_hover: 0x005a6f,
    mint: 0x66ddd0,
    quiet: 0x93a1a1,
    muted: 0xa5b6b6,
    subtle: 0xc3d3d3,
    accent: 0x2aa198,
};

pub(super) const LIGHT: Workbench = Workbench {
    background: 0xfdf6e3,
    foreground: 0x657b83,
    text: 0x354f58,
    strip: 0xd9d2c2,
    title: 0xeee8d5,
    inactive_title: 0xf0ece1,
    panel: 0xeee8d5,
    divider: 0x657b83,
    border: 0xddd6c1,
    strong_border: 0xb6ac94,
    tab: 0xd3cbb7,
    input: 0xddd6c1,
    raised: 0xd1cbb8,
    hover: 0xeae0c0,
    selected: 0xdfca88,
    accent_bg: 0xe9daa7,
    accent_hover: 0xdfca88,
    mint: 0x645117,
    quiet: 0x586e75,
    muted: 0x495e65,
    subtle: 0x415961,
    accent: 0x997200,
};
