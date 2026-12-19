use gpui::{Bounds, Pixels, point, px, size};

// Include font-rendered graphics as well as the shapes drawn by Graphic.
pub(super) fn preserve_color(text: &str) -> bool {
    matches!(text.chars().next(), Some(
        '\u{2500}'..='\u{259f}' // Box drawing and blocks
        | '\u{2800}'..='\u{28ff}' // Braille patterns
        | '\u{e0a0}'..='\u{e0d7}' // Powerline
        | '\u{1fb00}'..='\u{1fbff}' // Symbols for Legacy Computing
    ))
}

// Draw TUI rules and block elements to the cell edges, independently of font bearings.
// Shared edges must round to the same physical pixel at fractional display scales.
#[derive(Clone, Copy)]
pub(super) enum Graphic {
    Rule { vertical: bool, heavy: bool },
    Quarters(u8),
}

impl Graphic {
    pub(super) fn parse(text: &str) -> Option<Self> {
        // Quadrants are ordered left to right, top to bottom.
        Some(match text {
            "─" | "━" | "│" | "┃" => Self::Rule {
                vertical: matches!(text, "│" | "┃"),
                heavy: matches!(text, "━" | "┃"),
            },
            "█" => Self::Quarters(15),
            "▀" => Self::Quarters(3),
            "▄" => Self::Quarters(12),
            "▌" => Self::Quarters(5),
            "▐" => Self::Quarters(10),
            "▘" => Self::Quarters(1),
            "▝" => Self::Quarters(2),
            "▖" => Self::Quarters(4),
            "▗" => Self::Quarters(8),
            "▛" => Self::Quarters(7),
            "▜" => Self::Quarters(11),
            "▙" => Self::Quarters(13),
            "▟" => Self::Quarters(14),
            "▚" => Self::Quarters(9),
            "▞" => Self::Quarters(6),
            _ => return None,
        })
    }

    pub(super) fn draw(
        self,
        cell: Bounds<Pixels>,
        scale: f32,
        mut fill: impl FnMut(Bounds<Pixels>),
    ) {
        let snap = |p: Pixels| (p * scale).round() / scale;
        let x = [snap(cell.left()), snap(cell.center().x), snap(cell.right())];
        let y = [snap(cell.top()), snap(cell.center().y), snap(cell.bottom())];
        match self {
            Self::Rule { vertical, heavy } => {
                let weight = if heavy { 0.12 } else { 0.06 };
                let thickness = snap(cell.size.height * weight).max(px(1. / scale));
                let start = |p| snap(p - thickness * 0.5);
                let (origin, extent) = if vertical {
                    (
                        point(start(cell.center().x), y[0]),
                        size(thickness, y[2] - y[0]),
                    )
                } else {
                    (
                        point(x[0], start(cell.center().y)),
                        size(x[2] - x[0], thickness),
                    )
                };
                fill(Bounds::new(origin, extent));
            }
            Self::Quarters(mask) => {
                for row in 0..2 {
                    let (left, right) = match (mask >> (row * 2)) & 3 {
                        1 => (0, 1),
                        2 => (1, 2),
                        3 => (0, 2),
                        _ => continue,
                    };
                    fill(Bounds::new(
                        point(x[left], y[row]),
                        size(x[right] - x[left], y[row + 1] - y[row]),
                    ));
                }
            }
        }
    }
}

#[test]
fn rules_and_blocks_share_physical_pixel_edges() {
    for scale in [1., 1.25, 1.5, 2.] {
        let cell = Bounds::new(point(px(2.5), px(5.)), size(px(9.), px(21.)));
        for symbol in ["─", "━", "█", "▀", "▄"] {
            let graphic = Graphic::parse(symbol).unwrap();
            let mut next = cell;
            next.origin.x += cell.size.width;
            graphic.draw(cell, scale, |a| {
                graphic.draw(next, scale, |b| {
                    assert!((a.right() - b.left()).abs() < px(0.001));
                });
            });
        }
        Graphic::parse("▌").unwrap().draw(cell, scale, |a| {
            Graphic::parse("▐").unwrap().draw(cell, scale, |b| {
                assert!((a.right() - b.left()).abs() < px(0.001));
            });
        });
    }
    assert!(Graphic::parse("─\u{301}").is_none());
}
