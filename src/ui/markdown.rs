mod highlight;

use super::*;
use crate::colors::contrast::{Role, readable};
use crate::settings::FontTarget;
use crate::workspace::{preview::FilePreview, preview_content::markdown::Document};
use gpui::{ImageCacheError, ImageSource, SharedString, StyleRefinement};
use gpui_base::text::{
    TextViewStyle,
    editor_host::{BlockNode, FlowPosition, RenderContext},
};
use std::rc::Rc;

type Appearance = (Ink, SharedString, u32, SharedString, u32);

pub(crate) struct Layout {
    document: Arc<Document>,
    highlighted: bool,
    appearance: Appearance,
    list: gpui::ListState,
    context: Rc<RenderContext>,
}

fn heading_scale(level: u8) -> f32 {
    match level {
        1 => 1.9,
        2 => 1.5,
        3 => 1.25,
        4 => 1.125,
        5 => 1.05,
        _ => 1.,
    }
}

// Measure section spacing inside each virtual row. Outer margins are
// excluded from GPUI list heights and would disappear on long documents.
fn gap_above(previous: Option<&BlockNode>, current: &BlockNode) -> f32 {
    use BlockNode::*;
    match (previous, current) {
        (None, _) => 0.,
        (Some(Heading { level: 1 | 2, .. }), _) => 1.1,
        (Some(Heading { .. }), Heading { level, .. }) => heading_scale(*level) * 0.25,
        (Some(HorizontalRule { .. }), _) => 0.,
        (_, Heading { level, .. }) => {
            let section = match level {
                1 => 1.1,
                2 => 1.6,
                _ => 1.4,
            };
            heading_scale(*level) * section * 0.7
        }
        _ => 0.,
    }
}

impl Workspace {
    pub(super) fn markdown_document(
        &self,
        preview: &FilePreview,
        document: &Arc<Document>,
    ) -> impl IntoElement + use<> {
        let ink = self.ink();
        let settings = self.settings();
        let body = FontTarget::Markdown.preview_size(settings);
        let appearance = (
            ink,
            settings.markdown_font.clone(),
            settings.markdown_size,
            settings.preview_font.clone(),
            settings.preview_size,
        );
        let mut cached = preview.markdown.borrow_mut();
        if cached
            .as_ref()
            .is_none_or(|layout| !Arc::ptr_eq(&layout.document, document))
        {
            *cached = Some(Layout {
                document: document.clone(),
                highlighted: document.code.get().is_some(),
                appearance: appearance.clone(),
                list: gpui::ListState::new(
                    document.blocks.len(),
                    gpui::ListAlignment::Top,
                    px(250.),
                ),
                context: Rc::new(self.markdown_context(document)),
            });
        }
        let layout = cached.as_mut().unwrap();
        if layout.appearance != appearance {
            layout.appearance = appearance;
            layout.list.remeasure();
            layout.context = Rc::new(self.markdown_context(document));
        }
        // Code blocks cache their colors until the context changes.
        if layout.highlighted != document.code.get().is_some() {
            layout.highlighted = true;
            layout.context = Rc::new(self.markdown_context(document));
        }
        let context = layout.context.clone();
        let doc = document.clone();
        let rows = gpui::list(layout.list.clone(), move |i, win, cx| {
            let block = &doc.blocks[i];
            let previous = i.checked_sub(1).map(|j| &doc.blocks[j]);
            let next = doc.blocks.get(i + 1);
            let flush = next.is_none()
                || matches!(next, Some(BlockNode::Heading { .. }))
                || matches!(
                    (block, next),
                    (BlockNode::List { .. }, Some(BlockNode::List { .. }))
                );
            let flow = FlowPosition::at(&[block], 0, flush);
            div()
                .id(("md-block", i))
                .w_full()
                .pt(body * gap_above(previous, block))
                .child(block.render(i, flow, &context, win, cx))
                .into_any_element()
        })
        .size_full();
        div()
            .size_full()
            .min_w_0()
            .px(gpui::relative(0.05))
            .py(body)
            .overflow_hidden()
            .bg(ink.rgb(colors::BACKGROUND))
            .font(FontTarget::Markdown.font(settings))
            .text_size(body)
            .line_height(gpui::relative(1.5))
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .child(rows)
    }

    fn markdown_context(&self, document: &Document) -> RenderContext {
        let ink = self.ink();
        let settings = self.settings();
        let body = FontTarget::Markdown.preview_size(settings);
        let border = ink.rgb(BORDER);
        let foreground = ink.rgb(colors::FOREGROUND);
        let rule = ink.rgb(colors::BACKGROUND).blend(foreground.opacity(0.25));
        let link = rgb(readable(
            if ink.light { 0x0969da } else { 0x58a6ff },
            ink.color(colors::BACKGROUND),
            Role::Alert,
        ));
        let literal = rgb(readable(
            if ink.light { 0x8250df } else { 0xd2a8ff },
            ink.color(HOVER),
            Role::Alert,
        ));
        let code = StyleRefinement::default()
            .font(FontTarget::Preview.font(settings))
            .text_size(FontTarget::Preview.preview_size(settings));
        // Shrink columns and wrap cells first. Only the table scrolls when
        // its minimum column widths cannot fit in the current viewport.
        let mut table = StyleRefinement::default().bg(ink.rgb(colors::BACKGROUND));
        table.overflow.x = Some(gpui::Overflow::Scroll);
        let style = TextViewStyle::default()
            .with_dark(!ink.light)
            .with_foreground(foreground.into())
            .with_muted_foreground(ink.rgb(MUTED).into())
            .with_border(border.into())
            .with_link(link.into())
            .with_paragraph_gap(gpui::rems(0.9))
            .with_heading(move |level| {
                let scale = heading_scale(level);
                let heading = StyleRefinement::default()
                    .font_weight(if level <= 2 {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .text_size(body * scale)
                    .line_height(gpui::relative(1.3));
                if level <= 2 {
                    heading.border_b_1().border_color(rule).pb(body * 0.25)
                } else {
                    heading
                }
            })
            .with_list_style(
                StyleRefinement::default()
                    .text_color(foreground)
                    .min_w(body * 2.6),
            )
            .with_code_background(ink.rgb(PANEL).into())
            .with_code_block(
                code.clone()
                    .mt(body * 0.55)
                    .whitespace_normal()
                    .line_height(gpui::relative(1.5))
                    .rounded(px(6.)),
            )
            .with_inline_code_style(
                code.text_color(literal)
                    .bg(ink.rgb(HOVER))
                    .rounded(px(4.))
                    .px(px(4.)),
            )
            .with_blockquote_style(StyleRefinement::default().border_l_4().border_color(border))
            .with_table(table)
            .with_table_cell(
                StyleRefinement::default()
                    .whitespace_normal()
                    .px(px(10.))
                    .py(px(6.)),
            )
            .with_table_head(
                StyleRefinement::default()
                    .bg(ink.rgb(PANEL))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .with_table_row_hover(ink.rgb(HOVER).into());

        // Keep preview local. Returning an error renders alt text without fetching the image.
        let palette = preview::Palette::on(ink.light, ink.color(PANEL));
        let mut context = RenderContext::new(style)
            .with_body_font_size(body)
            .on_link_click(|_, _, _, _| {})
            .with_image_source(|_| {
                ImageSource::Custom(Arc::new(|_, _| {
                    Some(Err(ImageCacheError::Asset("Images disabled".into())))
                }))
            });
        // Code blocks keep this callback, so it must not own the document.
        if let Some(code) = document.code.get().cloned() {
            context = context.with_code_block_highlighter(move |block| {
                highlight::highlight(palette, &code, block)
            });
        }
        for (key, link) in &document.links {
            context = context.with_link_reference(key.clone(), link.clone());
        }
        context
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_gaps_are_measured_in_body_units() {
        let doc = Document::parse("# Title\n\nBody\n\n## Section\n\n- A\n- B").unwrap();
        let [title, body, section, first, second] = doc.blocks.as_slice() else {
            panic!("expected two headings, a paragraph and two items");
        };
        assert_eq!(gap_above(None, title), 0.);
        assert_eq!(gap_above(Some(title), body), 1.1);
        assert!((gap_above(Some(body), section) - 1.68).abs() < 0.001);
        assert_eq!(gap_above(Some(section), first), 1.1);
        assert_eq!(gap_above(Some(first), second), 0.);
    }
}
