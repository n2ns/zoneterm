//! Prepare virtual rows with the same Markdown parser used by TextView.
use super::{Token, syntax};
use gpui::SharedString;
use gpui_base::text::{
    MarkdownExtensions,
    editor_host::{BlockNode, LinkMark, parse_markdown},
};
use std::{
    collections::HashMap,
    ops::Range,
    sync::{Arc, OnceLock, Weak},
};

/// Syntax tokens by language and code.
pub(crate) type Code = HashMap<(SharedString, SharedString), Vec<(Range<usize>, Token)>>;

pub(crate) struct Document {
    pub blocks: Vec<BlockNode>,
    pub links: Vec<(SharedString, LinkMark)>,
    /// Set once `highlight` has finished.
    pub code: OnceLock<Arc<Code>>,
}

impl Document {
    pub fn parse(source: &str) -> Result<Arc<Self>, SharedString> {
        let extensions = MarkdownExtensions::default().raw_html(false);
        let mut blocks = parse_markdown(source, Arc::new(extensions))?;
        let mut links = Vec::new();
        blocks.retain(|node| match node {
            BlockNode::Definition {
                identifier,
                url,
                title,
                ..
            } => {
                links.push((
                    identifier.clone(),
                    LinkMark {
                        url: url.clone(),
                        title: title.clone(),
                        identifier: None,
                    },
                ));
                false
            }
            BlockNode::Break { .. } | BlockNode::Unknown => false,
            _ => true,
        });
        split_items(&mut blocks);
        Ok(Arc::new(Self {
            blocks,
            links,
            code: OnceLock::new(),
        }))
    }

    /// Highlight the fenced code while the document is still open. One block can take longer than
    /// several frames, so run this on a background thread.
    pub fn highlight(document: &Weak<Self>) {
        let mut code = Code::new();
        for index in 0.. {
            let Some(document) = document.upgrade() else {
                return;
            };
            let Some(block) = document.blocks.get(index) else {
                let _ = document.code.set(Arc::new(code));
                return;
            };
            highlight_code(block, &mut code);
        }
    }
}

fn highlight_code(node: &BlockNode, tokens: &mut Code) {
    let block = match node {
        BlockNode::CodeBlock(block) => block,
        BlockNode::Root { children, .. }
        | BlockNode::Blockquote { children, .. }
        | BlockNode::Surface { children, .. }
        | BlockNode::List { children, .. }
        | BlockNode::ListItem { children, .. } => {
            for child in children {
                highlight_code(child, tokens);
            }
            return;
        }
        _ => return,
    };
    let Some(lang) = block.lang() else { return };
    let code = block.code();
    if code.len() > 16 * 1024 || code.lines().any(|s| s.len() > 2048) {
        return;
    }
    let Some(lines) = syntax::fenced(&lang, &code) else {
        return;
    };
    let mut spans = Vec::new();
    let mut offset = 0;
    for (line, raw) in lines.into_iter().zip(code.split_inclusive('\n')) {
        let at = |range: Range<usize>| offset + range.start..offset + range.end;
        spans.extend(
            line.spans
                .into_iter()
                .map(|(range, token)| (at(range), token)),
        );
        offset += raw.len();
    }
    tokens.insert((lang, code), spans);
}

// The renderer adds a 0.25em inset to every item after the first.
// Keep native list markers and indentation, but lay out one item per row.
fn split_items(blocks: &mut Vec<BlockNode>) {
    if !blocks.iter().any(|b| matches!(b, BlockNode::List { .. })) {
        return;
    }
    for block in std::mem::take(blocks) {
        let BlockNode::List {
            children,
            ordered,
            start,
            span,
        } = block
        else {
            blocks.push(block);
            continue;
        };
        for (index, mut item) in children.into_iter().enumerate() {
            if let BlockNode::ListItem { children, .. } = &mut item {
                split_items(children);
            }
            blocks.push(BlockNode::List {
                children: vec![item],
                ordered,
                start: ordered.then(|| start.unwrap_or(1).saturating_add(index as u32)),
                span,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_ordinals_and_nested_bullets() {
        let doc = Document::parse("7. a\n   - one\n   - two\n8. b\n").unwrap();
        let [
            BlockNode::List {
                start: Some(7),
                children,
                ..
            },
            BlockNode::List { start: Some(8), .. },
        ] = doc.blocks.as_slice()
        else {
            panic!("expected two numbered rows");
        };
        let BlockNode::ListItem { children, .. } = &children[0] else {
            panic!("expected item")
        };
        assert!(matches!(
            children.as_slice(),
            [
                BlockNode::Paragraph(_),
                BlockNode::List { ordered: false, .. },
                BlockNode::List { ordered: false, .. }
            ]
        ));
    }
}
