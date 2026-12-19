//! Adapt the shared source highlighter to TextView's byte offsets.
use crate::{ui::preview::Palette, workspace::preview_content::syntax};
use gpui::HighlightStyle;
use gpui_base::text::CodeBlock;
use std::{cell::RefCell, ops::Range, sync::Arc};

type Spans = Vec<(Range<usize>, HighlightStyle)>;
type Highlighter = Arc<dyn Fn(&CodeBlock) -> Spans + Send + Sync>;

// TextView keys its block cache by callback identity. Rebuild only when
// the code surface changes, not on every frame.
pub(super) fn highlighter(light: bool, background: u32) -> Highlighter {
    thread_local! {
        static LAST: RefCell<Option<(bool, u32, Highlighter)>> = const { RefCell::new(None) };
    }
    LAST.with_borrow_mut(|entry| {
        if let Some((day, bg, callback)) = entry
            && (*day, *bg) == (light, background)
        {
            return callback.clone();
        }
        let palette = Palette::on(light, background);
        let callback: Highlighter = Arc::new(move |block| highlight(palette, block));
        *entry = Some((light, background, callback.clone()));
        callback
    })
}

fn highlight(palette: Palette, block: &CodeBlock) -> Spans {
    let Some(lang) = block.lang() else {
        return Vec::new();
    };
    // TextView runs this callback on the rendering thread.
    let code = block.code();
    if code.len() > 16 * 1024 || code.lines().any(|s| s.len() > 2048) {
        return Vec::new();
    }
    let Some(lines) = syntax::fenced(&lang, &code) else {
        return Vec::new();
    };
    let mut spans = Vec::new();
    let mut offset = 0;
    for (line, raw) in lines.into_iter().zip(code.split_inclusive('\n')) {
        for (range, token) in line.spans {
            if let Some(color) = palette.color(token) {
                spans.push((
                    offset + range.start..offset + range.end,
                    HighlightStyle {
                        color: Some(color),
                        ..Default::default()
                    },
                ));
            }
        }
        offset += raw.len();
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_follow_the_palette_and_preserve_utf8_offsets() {
        let code = "let text = \"预览\";\nlet x = 42;";
        let block = CodeBlock::from_code(code, Some("Rust"));
        let dark = highlighter(false, 0x17181c);
        assert!(Arc::ptr_eq(&dark, &highlighter(false, 0x17181c)));
        let spans = dark(&block);
        assert!(!spans.is_empty());
        assert_ne!(spans, highlighter(true, 0xffffff)(&block));
        for (range, _) in spans {
            assert!(code.get(range).is_some());
        }
    }

    #[test]
    fn shell_aliases_work_and_unsupported_fences_keep_their_text() {
        let shell = CodeBlock::from_code("& 'n2n.exe' 'Ubuntu_26'", Some("powershell"));
        assert!(!highlighter(true, 0xffffff)(&shell).is_empty());
        for block in [
            CodeBlock::from_code("let x = 42;", Some("unknown-language")),
            CodeBlock::from_code("1".repeat(4096), Some("json")),
        ] {
            assert!(highlighter(false, 0x17181c)(&block).is_empty());
        }
    }
}
