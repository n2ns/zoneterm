use super::*;
use crate::{settings::FontTarget, workspace::handoff::HandoffStep};

impl Workspace {
    pub(in crate::ui) fn handoff_popup(&self, window: &Window, cx: &Context<Self>) -> Div {
        let Some(draft) = &self.overlays().handoff else {
            return div();
        };
        let ink = self.ink();
        let target = draft.target;
        let step = draft.step(self.current()).unwrap_or_else(|| {
            window.request_animation_frame();
            HandoffStep::Waiting
        });
        let (enabled, action) = match step {
            HandoffStep::Create => (true, tr!("新建终端", "New Terminal")),
            HandoffStep::Insert => (true, tr!("填入输入框", "Insert Text")),
            HandoffStep::Unavailable => (false, tr!("目标终端已不可用", "Terminal unavailable")),
            HandoffStep::Waiting => (false, tr!("等待 AI 就绪…", "Waiting for AI…")),
        };
        let choices =
            row()
                .gap(px(8.))
                .children(self.host().agents.iter().copied().map(|agent| {
                    let selected = agent == draft.agent;
                    row()
                        .id(("handoff-agent", agent as usize))
                        .flex_1()
                        .min_w_0()
                        .h(px(38.))
                        .gap(px(6.))
                        .justify_center()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(ink.rgb(if selected { MINT } else { BORDER }))
                        .text_color(ink.rgb(if selected { MINT } else { TEXT }))
                        .when(selected, |s| s.bg(ink.rgb(0x20332f)))
                        .when(target.is_some() && !selected, |s| s.opacity(0.4))
                        .when(target.is_none(), |s| {
                            s.cursor_pointer()
                                .hover(move |s| s.bg(ink.rgb(HOVER)))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.choose_handoff_agent(agent, cx)
                                }))
                        })
                        .child(ink.session_icon(Some(agent)))
                        .child(div().min_w_0().truncate().child(agent.label()))
                }));
        let actions = row()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(self.settings().ui_px(12.))
                    .text_color(ink.rgb(MUTED))
                    .child(tr!(
                        "仅填入选中的文字，不会自动发送。",
                        "Inserts the selection without sending it."
                    )),
            )
            .child(
                row()
                    .id("handoff-cancel")
                    .cursor_pointer()
                    .px(px(14.))
                    .h(px(34.))
                    .rounded(px(6.))
                    .bg(ink.rgb(HOVER))
                    .hover(move |s| s.bg(ink.rgb(0x36373d)))
                    .child(tr!("取消", "Cancel"))
                    .on_click(cx.listener(|app, _, win, cx| app.cancel_handoff(win, cx))),
            )
            .child(
                row()
                    .id("handoff-confirm")
                    .px(px(14.))
                    .h(px(34.))
                    .rounded(px(6.))
                    .bg(ink.rgb(0x203e38))
                    .text_color(ink.rgb(MINT))
                    .child(action)
                    .when(!enabled, |s| s.opacity(0.6))
                    .when(enabled, |s| {
                        s.cursor_pointer()
                            .hover(move |s| s.bg(ink.rgb(0x2c534a)))
                            .on_click(cx.listener(move |app, event: &ClickEvent, win, cx| {
                                if event.click_count() == 1 {
                                    app.confirm_handoff(target, win, cx)
                                }
                            }))
                    }),
            );
        backdrop().child(
            panel(ink, BORDER)
                .w(self
                    .settings()
                    .ui_extent((28. + 140. * self.host().agents.len() as f32).max(588.))
                    .min(window.viewport_size().width - px(24.)))
                .gap(px(12.))
                .p(px(18.))
                .text_size(self.settings().ui_px(13.))
                .text_color(ink.rgb(TEXT))
                .child(
                    row()
                        .gap(px(12.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(self.settings().ui_px(16.))
                                .child(tr!("交接给 AI", "Hand Off to AI")),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .text_size(self.settings().ui_px(12.))
                                .text_color(ink.rgb(MUTED))
                                .child(draft.directory.clone()),
                        ),
                )
                .child(
                    div()
                        .id("handoff-preview")
                        .overflow_y_scroll()
                        .h(
                            (window.viewport_size().height - self.settings().ui_extent(204.))
                                .clamp(px(60.), px(250.)),
                        )
                        .bg(ink.rgb(colors::BACKGROUND))
                        .p(px(12.))
                        .rounded(px(7.))
                        .font(FontTarget::Terminal.font(self.settings()))
                        .text_size(FontTarget::Terminal.preview_size(self.settings()))
                        .line_height(px(self.metrics().cell_h))
                        .child(draft.text.clone()),
                )
                .child(choices)
                .child(actions),
        )
    }
}
