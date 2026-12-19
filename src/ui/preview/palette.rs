//! Shared syntax and bracket colors for read-only previews.
use crate::{
    colors::{
        BACKGROUND,
        contrast::{Role, readable},
    },
    theme::Ink,
    workspace::preview_content::{Line, Token},
};
use gpui::{HighlightStyle, Hsla, StyledText, rgb};

#[derive(Clone, Copy)]
pub(in crate::ui) struct Palette {
    light: bool,
    background: u32,
    key: Hsla,
    string: Hsla,
    number: Hsla,
    boolean: Hsla,
    null: Hsla,
    brackets: [Hsla; 3],
}

impl Palette {
    pub(super) fn new(ink: Ink) -> Self {
        Self::on(ink.light, ink.color(BACKGROUND))
    }

    pub(in crate::ui) fn on(light: bool, background: u32) -> Self {
        let color = |day, night| {
            let fg = if light { day } else { night };
            rgb(readable(fg, background, Role::Alert)).into()
        };
        Self {
            light,
            background,
            key: color(0x0550ae, 0x9cdcfe),
            string: color(0xa31515, 0xf0ad8c),
            number: color(0x116329, 0xb5cea8),
            boolean: color(0x6639ba, 0xc8a6ff),
            null: color(0xb42358, 0xff8fa3),
            brackets: [
                color(0x885600, 0xffd700),
                color(0x9b229b, 0xe88df1),
                color(0x007179, 0x50d4e9),
            ],
        }
    }

    pub(in crate::ui) fn color(&self, token: Token) -> Option<Hsla> {
        Some(match token {
            Token::Key => self.key,
            Token::String => self.string,
            Token::Number => self.number,
            Token::Boolean => self.boolean,
            Token::Null => self.null,
            Token::Bracket(depth) => self.brackets[depth % self.brackets.len()],
            Token::Syntax { light, dark } => {
                let fg = if self.light { light } else { dark }?;
                rgb(readable(fg, self.background, Role::Alert)).into()
            }
        })
    }

    pub(super) fn line(&self, line: &Line) -> StyledText {
        StyledText::new(line.text.clone()).with_highlights(line.spans.iter().filter_map(
            |(range, token)| {
                let style = HighlightStyle {
                    color: Some(self.color(*token)?),
                    ..Default::default()
                };
                Some((range.clone(), style))
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use gpui::WindowAppearance;

    #[test]
    fn adjacent_bracket_levels_stay_distinct_across_the_cycle() {
        for theme in [Theme::Light, Theme::Dark]
            .into_iter()
            .chain(Theme::PRESETS.map(|(theme, _)| theme))
        {
            let palette = Palette::new(Ink::new(theme, WindowAppearance::Dark));
            for depth in 0..palette.brackets.len() {
                assert_ne!(
                    palette.color(Token::Bracket(depth)),
                    palette.color(Token::Bracket(depth + 1)),
                    "{theme:?}"
                );
            }
        }
    }
}
