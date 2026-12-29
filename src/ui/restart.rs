use super::*;
use crate::tabs::restart::Restart;

impl Workspace {
    pub(super) fn restart_bar(
        &self,
        id: usize,
        offer: &Restart,
        ink: Ink,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let compact = width < self.settings().ui_extent(246.).into();
        let button = |resume: bool| {
            let icon = if resume { "refresh" } else { "plus" };
            let label = if resume {
                tr!("恢复会话", "Resume")
            } else {
                tr!("新会话", "New chat")
            };
            row()
                .id((icon, id))
                .justify_center()
                .flex_none()
                .w(if compact {
                    px(26.)
                } else {
                    self.settings().ui_extent(80.)
                })
                .h(px(26.))
                .rounded(px(style::corner::SMALL))
                .text_color(ink.rgb(if resume { MINT } else { TEXT }))
                .when(compact, |s| s.child(ink.glyph(icon, 15., TEXT)))
                .when(!compact, |s| s.child(label))
                .when(offer.checking(), |s| s.opacity(0.5))
                .when(!offer.checking(), |s| {
                    s.cursor_pointer()
                        .hover(move |s| s.bg(ink.rgb(HOVER)))
                        .on_click(
                            cx.listener(move |app, _, win, cx| app.restart_ai(id, resume, win, cx)),
                        )
                })
        };
        row()
            .absolute()
            .top(px(HEAD + 8.))
            .right(px(8.))
            .max_w(px((width - 16.).max(1.)))
            .h(px(36.))
            .px(px(6.))
            .gap(px(4.))
            .rounded(px(style::corner::CONTROL))
            .bg(ink.rgb(POPUP_BG))
            .border_1()
            .border_color(ink.rgb(BORDER))
            .shadow_md()
            .occlude()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .text_size(self.settings().ui_px(style::text::BODY))
            .text_color(ink.rgb(TEXT))
            .when(width > 170., |s| {
                s.child(ink.session_icon(Some(offer.agent)))
            })
            .child(div().min_w_0().truncate().child(if offer.checking() {
                tr!("正在验证…", "Verifying…").to_owned()
            } else {
                tr_fmt!("{} 已退出", "{} exited", offer.agent.label())
            }))
            .when(offer.thread.is_some(), |s| s.child(button(true)))
            .child(button(false))
            .child(
                ink.tab_tool(id, "close", tr!("关闭提示", "Dismiss"))
                    .w(px(26.))
                    .on_click(cx.listener(move |app, _, _, cx| app.dismiss_restart(id, cx))),
            )
    }
    /// Offer to log in again. It covers every terminal of the host that lost its connection.
    pub(super) fn reconnect_bar(&self, id: usize, ink: Ink, width: f32, cx: &Context<Self>) -> Div {
        let busy = self.reconnecting(id);
        // On this computer only a session that could not be checked is lost.
        let ssh = self
            .tabs()
            .get(id)
            .is_some_and(|tab| self.hosts().host_of(&tab.directory).is_ssh());
        row()
            .absolute()
            .top(px(HEAD + 8.))
            .right(px(8.))
            .max_w(px((width - 16.).max(1.)))
            .h(px(36.))
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(style::corner::CONTROL))
            .bg(ink.rgb(POPUP_BG))
            .border_1()
            .border_color(ink.rgb(BORDER))
            .shadow_md()
            .occlude()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .text_size(self.settings().ui_px(style::text::BODY))
            .text_color(ink.rgb(TEXT))
            .child(div().min_w_0().truncate().child(if busy {
                tr!("正在重新连接…", "Reconnecting…")
            } else if ssh {
                tr!("未连接", "Disconnected")
            } else {
                tr!("会话未恢复", "Session not resumed")
            }))
            .when(!busy, |s| {
                s.child(
                    row()
                        .id(("reconnect", id))
                        .flex_none()
                        .px(px(8.))
                        .h(px(26.))
                        .rounded(px(style::corner::SMALL))
                        .cursor_pointer()
                        .text_color(ink.rgb(MINT))
                        .hover(move |s| s.bg(ink.rgb(HOVER)))
                        .child(if ssh {
                            tr!("重新连接", "Reconnect")
                        } else {
                            tr!("重试", "Retry")
                        })
                        .on_click(cx.listener(move |app, _, _, cx| app.reconnect(id, cx))),
                )
            })
    }
}
