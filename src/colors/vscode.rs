//! VS Code's integrated terminal uses the panel background and inherits the
//! cursor color from the foreground. Plus and Modern share the ANSI tables.
//! https://github.com/microsoft/vscode/tree/main/extensions/theme-defaults/themes

use super::Palette;

// https://github.com/microsoft/vscode/blob/main/src/vs/workbench/contrib/terminal/common/terminalColorRegistry.ts
const DARK_ANSI: [u32; 16] = [
    0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666,
    0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xe5e5e5,
];
const LIGHT_ANSI: [u32; 16] = [
    0x000000, 0xcd3131, 0x107c10, 0x949800, 0x0451a5, 0xbc05bc, 0x0598bc, 0x555555, 0x666666,
    0xf14c4c, 0x14ce14, 0xb5ba00, 0x3b8eea, 0xd670d6, 0x29b8db, 0xa5a5a5,
];

const fn palette(light: bool, foreground: u32, background: u32) -> Palette {
    Palette {
        light,
        foreground,
        background,
        cursor: foreground,
        selection: (foreground, if light { 0xadd6ff } else { 0x264f78 }),
        ansi: if light { LIGHT_ANSI } else { DARK_ANSI },
    }
}

pub static VSCODE_DARK_PLUS: Palette = palette(false, 0xcccccc, 0x1e1e1e);
pub static VSCODE_LIGHT_PLUS: Palette = palette(true, 0x333333, 0xffffff);
pub static VSCODE_DARK_MODERN: Palette = palette(false, 0xcccccc, 0x181818);
pub static VSCODE_LIGHT_MODERN: Palette = palette(true, 0x3b3b3b, 0xf8f8f8);

// Kimbie Dark supplies workbench colors but sets no terminal colors, so the terminal keeps
// the default dark foreground and ANSI table on the editor background.
pub static VSCODE_KIMBIE_DARK: Palette = Palette {
    selection: (0xffe2c2, 0x63492e),
    ..palette(false, 0xcccccc, 0x221a0f)
};
