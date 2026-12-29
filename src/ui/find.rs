//! Show find controls over the pane header without resizing the PTY.
use super::*;
use crate::workspace::find::Find;

impl Workspace {
    pub(super) fn find_bar(
        &self,
        find: &Find,
        ink: Ink,
        width: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let toggle = |regex, active, label: &'static str, hint: &'static str| {
            row()
                .id(label)
                .size(px(25.))
                .justify_center()
                .rounded(px(style::corner::SMALL))
                .cursor_pointer()
                .text_color(ink.rgb(if active { MINT } else { MUTED }))
                .when(active, |s| s.bg(ink.rgb(HOVER)))
                .hover(move |s| s.bg(ink.rgb(HOVER)))
                .tooltip(move |_, cx| cx.new(|_| Tip(hint.into())).into())
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_find_option(regex, cx)))
        };
        row()
            .id("terminal-find")
            .absolute()
            .right(px(0.))
            .top(px(0.))
            .w(px((width - 2.).clamp(0., 440.)))
            .h(px(HEAD))
            .px(px(5.))
            .gap(px(2.))
            .bg(ink.rgb(POPUP_BG))
            .border_1()
            .border_color(ink.rgb(BORDER))
            .text_color(ink.rgb(TEXT))
            .text_size(self.settings().ui_px(style::text::BODY))
            .whitespace_nowrap()
            .occlude()
            .on_mouse_down_out(
                cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.close_find(cx)),
            )
            .when(width >= 290., |s| s.child(ink.glyph("search", 15., MUTED)))
            .child(self.query_field(&find.query, tr!("查找", "Find"), ink, cx))
            .child(
                div()
                    .text_color(ink.rgb(MUTED))
                    .text_size(self.settings().ui_px(style::text::SMALL))
                    .max_w(px((width - 140.).clamp(27., 130.)))
                    .text_ellipsis()
                    .overflow_hidden()
                    .child(find.counter()),
            )
            .child(toggle(
                false,
                find.case_sensitive,
                "Aa",
                tr!("区分大小写", "Match case"),
            ))
            .child(toggle(
                true,
                find.regex,
                ".*",
                tr!("正则表达式", "Regular expression"),
            ))
            .when(width >= 225., |s| {
                s.child(
                    ink.tool(find.id, "chevron-up", tr!("上一处", "Previous match"))
                        .on_click(cx.listener(|this, _, _, cx| this.step_find(false, cx))),
                )
                .child(
                    ink.tool(find.id, "down", tr!("下一处", "Next match"))
                        .on_click(cx.listener(|this, _, _, cx| this.step_find(true, cx))),
                )
            })
            .child(
                ink.tool(find.id, "close", tr!("关闭查找", "Close find"))
                    .on_click(cx.listener(|this, _, _, cx| this.close_find(cx))),
            )
    }
}
