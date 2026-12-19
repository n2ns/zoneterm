//! GPUI drawing helpers for the resolved theme.
use super::*;
use crate::colors::contrast::{Role, readable};

impl Ink {
    pub(super) fn focus(self) -> gpui::Rgba {
        rgb(self.accent().unwrap_or_else(|| self.color(MINT)))
    }

    pub(super) fn tab_edge(self) -> Background {
        match self.accent() {
            Some(color) => rgb(color).into(),
            None if self.light => gradient(90., 0x0c866f, 0x1fa385),
            None => gradient(90., 0x60bda6, 0x83d6bd),
        }
    }

    pub(super) fn tab_text(self, selected: bool, background: u32) -> u32 {
        let (color, role) = if selected {
            (TEXT, Role::Text)
        } else {
            (MUTED, Role::Inactive)
        };
        readable(self.color(color), background, role)
    }

    fn tab_tool_hover(self, name: &str) -> u32 {
        let hover = self.tool_hover(name);
        if hover == self.color(HOVER) {
            self.color(BORDER)
        } else {
            hover
        }
    }

    fn tab_tool_color(self, name: &str) -> u32 {
        readable(self.color(MUTED), self.tab_tool_hover(name), Role::Icon)
    }

    // A shared divider may cross several pairs of light and dark panes in a grid.
    pub(super) fn divider_colors(self, backgrounds: impl Iterator<Item = u32>) -> [u32; 2] {
        let colors = [self.color(PANE_DIVIDER), self.color(MINT)];
        backgrounds.fold(colors, |pair, bg| {
            pair.map(|fg| readable(fg, bg, Role::Icon))
        })
    }

    pub(super) fn tab_tool(
        self,
        id: usize,
        name: &'static str,
        hint: &'static str,
    ) -> Stateful<Div> {
        self.tool_with_color(
            id,
            name,
            hint,
            self.tab_tool_color(name),
            self.tab_tool_hover(name),
        )
    }

    pub(super) fn drop_fill(self, alpha: u8) -> gpui::Rgba {
        gpui::rgba((self.accent().unwrap_or(0x56dcb5) << 8) | u32::from(alpha))
    }

    pub(super) fn rgb(self, value: u32) -> gpui::Rgba {
        gpui::rgb(self.color(value))
    }
    pub(super) fn glyph(self, name: &'static str, side: f32, color: u32) -> gpui::Svg {
        glyph(name, side, self.color(color))
    }
    pub(super) fn dot(self, status: crate::Status) -> Div {
        use crate::Status::*;
        let pair = match status {
            Idle => (0x888e9c, 0x747e90),
            Running => (0x50d495, 0x11935a),
            Waiting => (0xffb756, 0xd6760c),
            Done => (0x76adff, 0x357ce4),
            Failed => (0xf77880, 0xce3242),
        };
        div()
            .flex_none()
            .size(px(8.))
            .rounded_full()
            .bg(rgb(if self.light { pair.1 } else { pair.0 }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    fn themes() -> impl Iterator<Item = Theme> {
        [Theme::Dark, Theme::Light]
            .into_iter()
            .chain(Theme::PRESETS.map(|(theme, _)| theme))
            .chain(Theme::TERMINAL_PRESETS.map(|(theme, _)| theme))
    }

    #[test]
    fn tab_labels_and_controls_stay_readable_across_pane_states() {
        for theme in themes() {
            let ink = Ink::new(theme, gpui::WindowAppearance::Dark);
            let check = |fg, bg, role| {
                assert_eq!(
                    readable(fg, bg, role),
                    fg,
                    "{theme:?} #{fg:06x} on #{bg:06x}"
                );
            };
            // Active, selected in an unfocused pane, inactive, and hovered.
            for key in [colors::BACKGROUND, 0x1b1c21, STRIP, HOVER] {
                let bg = ink.color(key);
                if key != STRIP {
                    check(ink.tab_text(true, bg), bg, Role::Text);
                }
                if matches!(key, STRIP | HOVER) {
                    let secondary = ink.tab_text(false, bg);
                    check(secondary, bg, Role::Inactive);
                    assert_eq!(secondary, ink.color(MUTED), "{theme:?}");
                    assert_ne!(secondary, ink.tab_text(true, bg), "{theme:?}");
                }
                check(ink.color(MUTED), bg, Role::Icon);
                check(ink.color(MINT), bg, Role::Icon);
                check(ink.tab_tool_color("close"), bg, Role::Icon);
            }
            check(ink.tab_tool_color("plus"), ink.color(STRIP), Role::Icon);
            for name in ["close", "plus"] {
                let hover = ink.tab_tool_hover(name);
                assert_ne!(hover, ink.color(HOVER), "{theme:?}");
                check(ink.tab_tool_color(name), hover, Role::Icon);
            }
        }
    }

    #[test]
    fn idle_and_dragged_dividers_contrast_with_both_panes() {
        let appearance = gpui::WindowAppearance::Dark;
        for app in themes() {
            let ink = Ink::new(app, appearance);
            for left in themes() {
                for right in themes() {
                    let backgrounds =
                        [left, right].map(|theme| theme.terminal_palette(appearance).background);
                    let [idle, hover] = ink.divider_colors(backgrounds.into_iter());
                    assert_ne!(idle, hover);
                    for fg in [idle, hover] {
                        for bg in backgrounds {
                            assert_eq!(
                                readable(fg, bg, Role::Icon),
                                fg,
                                "{app:?} {left:?} {right:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
