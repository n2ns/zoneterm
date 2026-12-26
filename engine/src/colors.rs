use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use serde::{Deserialize, Serialize};

pub mod contrast;
mod vscode;
mod zed;
pub use vscode::{
    VSCODE_DARK_MODERN, VSCODE_DARK_PLUS, VSCODE_KIMBIE_DARK, VSCODE_LIGHT_MODERN,
    VSCODE_LIGHT_PLUS,
};
pub use zed::{ZED_ONE_DARK, ZED_ONE_LIGHT};

pub const BACKGROUND: u32 = 0x101114;
pub const FOREGROUND: u32 = 0xe0e1e6;

const ANSI: [u32; 16] = [
    0x1c2028, 0xf47f84, 0x80ce98, 0xedc47d, 0x7ab0f8, 0xc79bf0, 0x6ed3d5, 0xc3cbd6, 0x778394,
    0xffa2a5, 0x9eeab2, 0xffdc98, 0x9bc9ff, 0xe0b6ff, 0x94edef, 0xf5f7fb,
];
const LIGHT_ANSI: [u32; 16] = [
    0x171a20, 0xa72b38, 0x216739, 0x855700, 0x2059a6, 0x763ca0, 0x00636a, 0x515764, 0x707887,
    0xc43945, 0x297c49, 0x976500, 0x256dd0, 0x9452b9, 0x007d82, 0x687080,
];
const DIM: f32 = 2.0 / 3.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    SolarizedDark,
    SolarizedLight,
    Dracula,
    OneDark,
    #[default]
    FollowTheme,
}

pub struct Palette {
    pub light: bool,
    pub foreground: u32,
    pub background: u32,
    pub cursor: u32,
    pub selection: (u32, u32),
    pub ansi: [u32; 16],
}

pub static DARK: Palette = Palette {
    light: false,
    foreground: FOREGROUND,
    background: BACKGROUND,
    cursor: 0x78e1c1,
    selection: (0xf4fffd, 0x245551),
    ansi: ANSI,
};
pub static LIGHT: Palette = Palette {
    light: true,
    foreground: 0x242832,
    background: 0xffffff,
    cursor: 0x08775e,
    selection: (0x103b34, 0xb9e8de),
    ansi: LIGHT_ANSI,
};

// Solarized and One Dark use ANSI colors from alacritty/alacritty-theme.
const SOLARIZED: [u32; 16] = [
    0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5, 0x002b36,
    0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
];
static SOLARIZED_DARK: Palette = Palette {
    light: false,
    foreground: 0x839496,
    background: 0x002b36,
    cursor: 0x93a1a1,
    selection: (0xfdf6e3, 0x586e75),
    ansi: SOLARIZED,
};
static SOLARIZED_LIGHT: Palette = Palette {
    light: true,
    foreground: 0x586e75,
    background: 0xfdf6e3,
    cursor: 0x586e75,
    selection: (0x002b36, 0x93a1a1),
    ansi: SOLARIZED,
};
static ONE_DARK: Palette = Palette {
    light: false,
    foreground: 0xabb2bf,
    background: 0x282c34,
    cursor: 0x61afef,
    selection: (0xffffff, 0x3e4451),
    ansi: [
        0x1e2127, 0xe06c75, 0x98c379, 0xd19a66, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf, 0x5c6370,
        0xe06c75, 0x98c379, 0xd19a66, 0x61afef, 0xc678dd, 0x56b6c2, 0xffffff,
    ],
};
// Dracula uses the Windows Terminal palette from iTerm2-Color-Schemes.
static DRACULA: Palette = Palette {
    light: false,
    foreground: 0xf8f8f2,
    background: 0x282a36,
    cursor: 0xf8f8f2,
    selection: (0xf8f8f2, 0x44475a),
    ansi: [
        0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2, 0x6272a4,
        0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
    ],
};

impl Scheme {
    pub fn palette(self, light: bool) -> &'static Palette {
        match self {
            Self::FollowTheme if light => &LIGHT,
            Self::FollowTheme => &DARK,
            Self::SolarizedDark => &SOLARIZED_DARK,
            Self::SolarizedLight => &SOLARIZED_LIGHT,
            Self::Dracula => &DRACULA,
            Self::OneDark => &ONE_DARK,
        }
    }
}

fn rgb(value: u32) -> Rgb {
    let [_, r, g, b] = value.to_be_bytes();
    Rgb { r, g, b }
}

fn packed(color: Rgb) -> u32 {
    u32::from_be_bytes([0, color.r, color.g, color.b])
}

fn dim(value: Rgb, light: bool) -> Rgb {
    if light {
        let fade = |c: u8| 255 - ((255 - c) as f32 * DIM) as u8;
        Rgb {
            r: fade(value.r),
            g: fade(value.g),
            b: fade(value.b),
        }
    } else {
        value * DIM
    }
}

pub fn resolve_index(index: usize, colors: &Colors, scheme: &Palette) -> Rgb {
    if let Some(value) = colors[index] {
        return value;
    }
    palette(index, scheme)
}

pub(crate) fn palette(index: usize, scheme: &Palette) -> Rgb {
    let ansi = &scheme.ansi;
    match index {
        0..=15 => rgb(ansi[index]),
        16..=231 => {
            // In xterm's 6 × 6 × 6 color cube, blue changes fastest, then green, then red.
            let levels = [0, 95, 135, 175, 215, 255];
            let n = index - 16;
            Rgb {
                r: levels[n / 36],
                g: levels[n / 6 % 6],
                b: levels[n % 6],
            }
        }
        232..=255 => {
            let gray = 8 + (index - 232) as u8 * 10;
            Rgb {
                r: gray,
                g: gray,
                b: gray,
            }
        }
        i if i == NamedColor::Background as usize => rgb(scheme.background),
        i if i == NamedColor::Cursor as usize => rgb(scheme.cursor),
        259..=266 => dim(
            rgb(ansi[index - NamedColor::DimBlack as usize]),
            scheme.light,
        ),
        i if i == NamedColor::DimForeground as usize => dim(rgb(scheme.foreground), scheme.light),
        _ => rgb(scheme.foreground),
    }
}

pub fn resolve(color: Color, colors: &Colors, scheme: &Palette) -> u32 {
    let index = match color {
        Color::Named(name) => name as usize,
        Color::Indexed(index) => index as usize,
        Color::Spec(value) => return packed(value),
    };
    packed(resolve_index(index, colors, scheme))
}

pub fn cell_colors(cell: &Cell, colors: &Colors, scheme: &Palette) -> (u32, u32) {
    let mut fg = resolve(cell.fg, colors, scheme);
    let mut bg = resolve(cell.bg, colors, scheme);
    if cell.flags.contains(Flags::DIM) {
        let light = if bg == scheme.background || cell.flags.contains(Flags::INVERSE) {
            scheme.light
        } else {
            contrast::light_background(bg)
        };
        fg = packed(dim(rgb(fg), light));
    }
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if cell.flags.contains(Flags::HIDDEN) {
        fg = bg;
    }
    (fg, bg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kimbie_dark_terminal_uses_the_default_dark_terminal_foreground() {
        // Kimbie Dark sets no terminal.foreground, so VS Code's terminal falls back to #CCCCCC.
        assert_eq!(VSCODE_KIMBIE_DARK.foreground, 0xcccccc);
        assert_eq!(VSCODE_KIMBIE_DARK.cursor, 0xcccccc);
        assert_eq!(VSCODE_KIMBIE_DARK.background, 0x221a0f);
    }

    #[test]
    fn light_theme_changes_defaults_and_respects_osc_overrides() {
        let mut colors = Colors::default();
        let cell = Cell::default();
        assert_eq!(cell_colors(&cell, &colors, &LIGHT), (0x242832, 0xffffff));
        assert_ne!(LIGHT.selection, DARK.selection);
        assert_eq!(
            packed(palette(NamedColor::Cursor as usize, &LIGHT)),
            0x08775e
        );
        assert_eq!(
            packed(palette(NamedColor::Cursor as usize, &DARK)),
            0x78e1c1
        );
        let ansi = Cell {
            fg: Color::Indexed(1),
            bg: Color::Spec(rgb(0xabcdef)),
            ..cell
        };
        assert_eq!(
            cell_colors(&ansi, &colors, &LIGHT),
            (LIGHT_ANSI[1], 0xabcdef)
        );
        colors[1] = Some(rgb(0xff7755));
        assert_eq!(cell_colors(&ansi, &colors, &LIGHT), (0xff7755, 0xabcdef));
    }

    #[test]
    fn schemes_are_independent_of_ui_and_apply_to_existing_inverse_cells() {
        let defaults = Colors::default();
        let inverse = Cell {
            flags: Flags::INVERSE,
            ..Cell::default()
        };
        for scheme in [
            Scheme::SolarizedLight,
            Scheme::SolarizedDark,
            Scheme::Dracula,
            Scheme::OneDark,
        ] {
            let palette = scheme.palette(false);
            assert!(std::ptr::eq(palette, scheme.palette(true)));
            assert_eq!(
                cell_colors(&inverse, &defaults, palette),
                (palette.background, palette.foreground)
            );
            for (i, color) in palette.ansi.iter().enumerate() {
                assert_eq!(resolve(Color::Indexed(i as u8), &defaults, palette), *color);
            }
        }
    }

    #[test]
    fn xterm_color_cube_and_gray_ramp() {
        for (index, expected) in [
            (16, 0x000000),
            (21, 0x0000ff),
            (46, 0x00ff00),
            (196, 0xff0000),
            (231, 0xffffff),
            (232, 0x080808),
            (255, 0xeeeeee),
        ] {
            for scheme in [
                &DARK,
                &LIGHT,
                &VSCODE_DARK_PLUS,
                &VSCODE_LIGHT_PLUS,
                &VSCODE_DARK_MODERN,
                &VSCODE_LIGHT_MODERN,
                &VSCODE_KIMBIE_DARK,
                &DRACULA,
                &SOLARIZED_DARK,
                &SOLARIZED_LIGHT,
                &ONE_DARK,
                &ZED_ONE_DARK,
                &ZED_ONE_LIGHT,
            ] {
                assert_eq!(packed(palette(index, scheme)), expected);
            }
        }
    }

    #[test]
    fn osc_overrides_and_resets_existing_sgr_colors() {
        use alacritty_terminal::event::VoidListener;
        use alacritty_terminal::index::{Column, Line};
        use alacritty_terminal::term::{Config, Term, test::TermSize};
        use alacritty_terminal::vte::ansi::Processor;

        let mut term = Term::new(Config::default(), &TermSize::new(8, 2), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"\x1b[31mA\x1b[38;5;1;48;2;1;2;3mB\x1b[0mC");
        let read = |term: &Term<VoidListener>, col| {
            cell_colors(&term.grid()[Line(0)][Column(col)], term.colors(), &DARK)
        };
        assert_eq!(read(&term, 2), (FOREGROUND, BACKGROUND));
        parser.advance(&mut term, b"\x1b]4;1;#ff7755\x07\x1b]11;#202020\x07");
        assert_eq!(read(&term, 0), (0xff7755, 0x202020));
        assert_eq!(read(&term, 1), (0xff7755, 0x010203));
        parser.advance(&mut term, b"\x1b]104;1\x07\x1b]111\x07");
        assert_eq!(read(&term, 0), (ANSI[1], BACKGROUND));
    }

    #[test]
    fn dim_tracks_the_cell_background_when_it_differs_from_the_theme() {
        let mut cell = Cell {
            fg: Color::Spec(rgb(0x666666)),
            bg: Color::Spec(rgb(0x1e1e1e)),
            flags: Flags::DIM,
            ..Cell::default()
        };
        let mut colors = Colors::default();
        assert_eq!(cell_colors(&cell, &colors, &SOLARIZED_LIGHT).0, 0x444444);
        colors[NamedColor::Background as usize] = Some(rgb(0xffffff));
        cell.bg = Color::Named(NamedColor::Background);
        assert_eq!(cell_colors(&cell, &colors, &DARK).0, 0x999999);
    }

    #[test]
    fn dim_precedes_inverse_and_hidden_conceals_the_result() {
        let colors = Colors::default();
        let mut cell = Cell {
            fg: Color::Spec(rgb(0xff9966)),
            bg: Color::Indexed(21),
            flags: Flags::DIM | Flags::INVERSE,
            ..Cell::default()
        };
        assert_eq!(cell_colors(&cell, &colors, &DARK), (0x0000ff, 0xaa6644));
        cell.flags.insert(Flags::HIDDEN);
        assert_eq!(cell_colors(&cell, &colors, &DARK), (0xaa6644, 0xaa6644));
    }
}
