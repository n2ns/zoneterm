//! Resolve text contrast after terminal color overrides, outside the grid lock.
use super::{Cell, Color, Flags, NamedColor, Snapshot, Span, Style, graphics, resolve};
use crate::colors::contrast::{Role, readable};

const DEFAULT: u8 = 16;

fn ansi_role(index: u8) -> Role {
    match index {
        1 | 3 | 9 | 11 => Role::Alert,
        _ => Role::Text,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ink {
    Original,
    Ansi(u8),
    Custom(Role),
}

impl Ink {
    pub(super) fn for_cell(cell: &Cell) -> Self {
        let inverse = cell.flags.contains(Flags::INVERSE);
        let (fg, bg) = if inverse {
            (cell.bg, cell.fg)
        } else {
            (cell.fg, cell.bg)
        };
        let index = match fg {
            Color::Named(NamedColor::Foreground) => Some(DEFAULT),
            Color::Named(name) if name <= NamedColor::BrightWhite => Some(name as u8),
            Color::Indexed(i @ 0..=15) => Some(i),
            _ => None,
        };
        // DIM is applied before inversion, so after inversion it affects the background.
        if !inverse && cell.flags.contains(Flags::DIM) {
            return Self::Custom(if index.map(ansi_role) == Some(Role::Alert) {
                Role::Alert
            } else {
                Role::Dim
            });
        }
        match index {
            Some(i) if bg == Color::Named(NamedColor::Background) => Self::Ansi(i),
            Some(i) => Self::Custom(ansi_role(i)),
            None => Self::Custom(Role::Text),
        }
    }
}

// Keep each pane's default-background ANSI colors separate, including OSC overrides.
pub(super) struct Ansi([u32; 17]);

impl Ansi {
    pub(super) fn new(view: &Snapshot) -> Self {
        Self(std::array::from_fn(|i| {
            let index = i as u8;
            let source = if index == DEFAULT {
                Color::Named(NamedColor::Foreground)
            } else {
                Color::Indexed(index)
            };
            let fg = resolve(source, &view.colors, view.palette);
            readable(fg, view.background, ansi_role(index))
        }))
    }
}

// Only custom backgrounds, dim text and extended colors need a window-wide cache.
#[derive(Default)]
pub(super) struct Cache([Option<(u32, u32, Role, u32)>; 32]);

impl Cache {
    pub(super) fn paint_style(&mut self, span: &Span, ansi: &Ansi) -> Style {
        let mut style = span.style;
        if !span.ascii && graphics::preserve_color(&span.text) {
            return style;
        }
        style.fg = match span.ink {
            Ink::Original => style.fg,
            Ink::Ansi(i) => ansi.0[i as usize],
            Ink::Custom(role) => self.custom(style.fg, style.bg, role),
        };
        style
    }

    fn custom(&mut self, fg: u32, bg: u32, role: Role) -> u32 {
        let key = fg ^ bg.rotate_left(13) ^ role as u32;
        let index = key.wrapping_mul(0x9e3779b9) >> 27;
        let slot = &mut self.0[index as usize];
        if let Some((a, b, r, color)) = *slot
            && (a, b, r) == (fg, bg, role)
        {
            return color;
        }
        let color = readable(fg, bg, role);
        *slot = Some((fg, bg, role, color));
        color
    }
}
