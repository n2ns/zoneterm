//! Prepare virtual rows with the same Markdown parser used by TextView.
use gpui::SharedString;
use gpui_base::text::{
    MarkdownExtensions,
    editor_host::{BlockNode, LinkMark, parse_markdown},
};
use std::sync::Arc;

pub(crate) struct Document {
    pub blocks: Vec<BlockNode>,
    pub links: Vec<(SharedString, LinkMark)>,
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
        Ok(Arc::new(Self { blocks, links }))
    }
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
