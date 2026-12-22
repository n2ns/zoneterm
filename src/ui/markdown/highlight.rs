//! Color the tokens of a document's fenced code with the current palette.
use crate::{ui::preview::Palette, workspace::preview_content::markdown::Code};
use gpui::HighlightStyle;
use gpui_base::text::CodeBlock;
use std::ops::Range;

pub(super) fn highlight(
    palette: Palette,
    code: &Code,
    block: &CodeBlock,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let tokens = block
        .lang()
        .and_then(|lang| code.get(&(lang, block.code())));
    tokens
        .into_iter()
        .flatten()
        .filter_map(|(range, token)| {
            let style = HighlightStyle {
                color: Some(palette.color(*token)?),
                ..Default::default()
            };
            Some((range.clone(), style))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::preview_content::markdown::Document;
    use std::sync::Arc;

    fn spans(source: &str, light: bool) -> Vec<(Range<usize>, HighlightStyle)> {
        let document = Document::parse(source).unwrap();
        let mut node = &document.blocks[0];
        while let gpui_base::text::editor_host::BlockNode::List { children, .. }
        | gpui_base::text::editor_host::BlockNode::ListItem { children, .. } = node
        {
            node = children.last().unwrap();
        }
        let gpui_base::text::editor_host::BlockNode::CodeBlock(block) = node else {
            panic!("expected code");
        };
        let palette = Palette::on(light, if light { 0xffffff } else { 0x17181c });
        assert!(document.code.get().is_none());
        Document::highlight(&Arc::downgrade(&document));
        let spans = highlight(palette, document.code.get().unwrap(), block);
        let code = block.code();
        assert!(
            spans
                .iter()
                .all(|(range, _)| code.get(range.clone()).is_some())
        );
        spans
    }

    #[test]
    fn colors_follow_the_palette_and_preserve_utf8_offsets() {
        let source = "```Rust\nlet text = \"预览\";\nlet x = 42;\n```";
        let dark = spans(source, false);
        assert!(dark.iter().any(|(range, _)| range.start > 20));
        assert_ne!(dark, spans(source, true));
    }

    #[test]
    fn nested_blocks_and_shell_aliases_work_and_unsupported_fences_keep_their_text() {
        assert!(
            !spans(
                "- a\n\n  ```powershell\n  & 'n2n.exe' 'Ubuntu_26'\n  ```",
                true
            )
            .is_empty()
        );
        for (lang, code) in [
            ("unknown-language", "let x = 42;".to_owned()),
            ("json", "1".repeat(4096)),
        ] {
            assert!(spans(&format!("```{lang}\n{code}\n```"), false).is_empty());
        }
    }
}
