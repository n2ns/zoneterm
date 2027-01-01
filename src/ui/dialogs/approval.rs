use super::*;
use engine::app_name;

impl Workspace {
    /// Asked at the first start, and when a new version supports another client.
    pub(in crate::ui) fn approval_dialog(&self, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let later: Cancel = |app, win, cx| app.answer_approval(None, win, cx);
        let clients: Vec<_> = self.settings().undecided_approvals().collect();
        let clients = clients.iter().map(|agent| agent.label());
        let clients = clients.collect::<Vec<_>>().join(tr!("、", ", "));
        let button = |id, label, allow: bool| {
            row()
                .id(id)
                .cursor_pointer()
                .px(px(16.))
                .h(style::dialog_button(self.settings()))
                .rounded(px(style::corner::CONTROL))
                .bg(ink.rgb(HOVER))
                .hover(move |s| s.bg(ink.rgb(MENU_HOVER)))
                .text_color(ink.rgb(if allow { DANGER } else { TEXT }))
                .child(label)
                .on_click(
                    cx.listener(move |app, _, win, cx| app.answer_approval(Some(allow), win, cx)),
                )
        };
        dialog(
            self.small_dialog(BORDER)
                .p(px(22.))
                .gap(px(12.))
                .child(self.dialog_title(
                    tr!("允许 AI 自动执行操作？", "Let AI clients act without asking?"),
                    later,
                    cx,
                ))
                .child(
                    div()
                        .id("approval-message")
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .line_height(self.settings().ui_px(22.))
                        .text_color(ink.rgb(MUTED))
                        .child(tr_fmt!("适用于：{clients}", "Applies to: {clients}"))
                        .child(div().text_color(ink.rgb(DANGER)).child(tr!(
                            "选择「自动允许」后，AI 可跳过确认执行命令、删除文件、请求提权或访问工作区外的文件。仅在信任所打开的目录时使用。",
                            "With auto-approval, AI can run commands, delete files, request elevation or access files outside the workspace without confirmation. Use it only in folders you trust."
                        )))
                        .child(tr!(
                            "可随时在「设置 → AI 助手」中按客户端修改，对新终端生效。直接关闭此窗口则不启用，下次启动再询问。",
                            concat!("You can change this for each client in Settings → AI Agents. It applies to new terminals. If you close this dialog, auto-approval stays off and ", app_name!(), " asks again at the next start.")
                        ))
                        .map(|area| scrollbar::scrolled(ink, area)),
                )
                .child(
                    row()
                        .flex_none()
                        .mt(px(8.))
                        .gap(px(10.))
                        .justify_end()
                        .child(button(
                            "approval-allow",
                            tr!("自动允许", "Auto-approve"),
                            true,
                        ))
                        .child(button("approval-ask", tr!("每次询问", "Keep asking"), false)),
                ),
            later,
            cx,
        )
    }
}
