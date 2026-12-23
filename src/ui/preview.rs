//! Read-only views sharing the terminal area's full width.
mod palette;
pub(super) use palette::Palette;

use super::{scrollbar::Scroller, *};
use crate::{
    settings::FontTarget,
    workspace::{preview::FilePreview, preview_content::Content},
};
use gpui::{ObjectFit, StyledImage};

impl Workspace {
    pub(super) fn file_preview(&self, preview: &FilePreview, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let path = &preview.path;
        let loaded = preview.content.as_ref().map(|c| c.read(cx));
        let has_rows = match loaded {
            Some(Content::Text(lines)) => !lines.is_empty(),
            Some(Content::Styled(lines)) => !lines.is_empty(),
            _ => false,
        };
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
        let header = row()
            .flex_none()
            .h(px(HEAD))
            .px_3()
            .gap_2()
            .bg(ink.rgb(STRIP))
            .border_b_1()
            .border_color(ink.rgb(BORDER))
            .child(file_icon::file_icon(ink, name))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name.to_owned()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ink.rgb(MUTED))
                    .child(root::folder(&self.host().name, parent)),
            )
            .when(has_rows, |header| {
                let visible = self.settings().preview_line_numbers;
                let hint = if visible {
                    tr!("隐藏行号", "Hide line numbers")
                } else {
                    tr!("显示行号", "Show line numbers")
                };
                header.child(
                    ink.tool_with_color(
                        0,
                        "line-numbers",
                        hint,
                        ink.color(if visible { MINT } else { MUTED }),
                        ink.color(HOVER),
                    )
                    .when(visible, |button| button.bg(ink.drop_fill(0x20)))
                    .on_click(cx.listener(|app, _, _, cx| app.toggle_preview_line_numbers(cx))),
                )
            })
            .child(
                ink.tool(0, "close", tr!("关闭预览", "Close Preview"))
                    .on_click(cx.listener(|app, _, win, cx| app.close_preview(win, cx))),
            );
        let message = |text: &'static str| {
            row()
                .size_full()
                .justify_center()
                .text_color(ink.rgb(MUTED))
                .child(text)
                .into_any_element()
        };
        let content = match loaded {
            None => message(tr!("正在读取文件…", "Loading file…")),
            Some(Content::Unavailable) => {
                message(tr!("文件不存在或无法读取", "File missing or unavailable"))
            }
            Some(Content::TooLarge) => {
                message(tr!("文件过大，无法预览", "File too large to preview"))
            }
            Some(Content::Unsupported) => message(tr!("无法预览此文件", "No preview available")),
            Some(Content::Image(image)) => div()
                .size_full()
                .p_4()
                .child(
                    gpui::img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element(),
            Some(Content::Markdown(document)) => {
                self.markdown_document(preview, document).into_any_element()
            }
            Some(Content::Text(lines)) if lines.is_empty() => message(tr!("空文件", "Empty file")),
            Some(Content::Text(lines)) => self.source_rows(preview, lines.len(), None, cx),
            Some(Content::Styled(lines)) => {
                self.source_rows(preview, lines.len(), Some(Palette::new(ink)), cx)
            }
        };
        let scroller = match loaded {
            Some(Content::Markdown(_)) => {
                let layout = preview.markdown.borrow();
                layout.as_ref().map(|l| Scroller::List(l.blocks.clone()))
            }
            _ if has_rows => {
                let area = preview.scroll.0.borrow().base_handle.clone();
                Some(Scroller::Area(area))
            }
            _ => None,
        };
        let bar = scroller.map(|scroller| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(scrollbar::WIDTH))
                .child(scrollbar::scrollbar(ink, scroller, preview.grip.clone()))
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(content)
                    .children(bar),
            )
    }

    fn source_rows(
        &self,
        preview: &FilePreview,
        count: usize,
        palette: Option<Palette>,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let ink = self.ink();
        let size = FontTarget::Preview.preview_size(self.settings());
        let height = size * 1.55;
        let gutter = self
            .settings()
            .preview_line_numbers
            .then(|| size * (count.to_string().len() as f32 * 0.7 + 1.4));
        gpui::uniform_list(
            preview.path.clone(),
            count,
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let Some(content) = app
                    .overlays()
                    .preview
                    .as_ref()
                    .and_then(|p| p.content.as_ref())
                    .map(|c| c.read(cx))
                else {
                    return Vec::new();
                };
                range
                    .filter_map(|index| {
                        let line = match content {
                            Content::Text(lines) => lines.get(index)?.clone().into_any_element(),
                            Content::Styled(lines) => {
                                palette?.line(lines.get(index)?).into_any_element()
                            }
                            _ => return None,
                        };
                        Some(
                            row()
                                .h(height)
                                .line_height(height)
                                .gap_3()
                                .pr_4()
                                .when(gutter.is_none(), |r| r.pl_4())
                                .when_some(gutter, |r, width| {
                                    r.child(
                                        div()
                                            .w(width)
                                            .flex_none()
                                            .text_right()
                                            .text_color(ink.rgb(MUTED))
                                            .child((index + 1).to_string()),
                                    )
                                })
                                .child(div().flex_none().whitespace_nowrap().child(line)),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&preview.scroll)
        .size_full()
        .py_2()
        .font(FontTarget::Preview.font(self.settings()))
        .text_size(size)
        .with_width_from_item(preview.widest)
        .with_horizontal_sizing_behavior(gpui::ListHorizontalSizingBehavior::Unconstrained)
        .into_any_element()
    }
}
