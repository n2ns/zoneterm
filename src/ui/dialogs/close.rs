use super::*;
use crate::CloseTarget;

impl Workspace {
    pub(in crate::ui) fn close_dialog(&self, target: CloseTarget, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let (title, body, confirm) = match target {
            CloseTarget::Tab(id) => {
                let name = self
                    .tabs()
                    .get(id)
                    .map(Tab::display_name)
                    .unwrap_or_default();
                (
                    tr!("关闭这个终端？", "Close this terminal?"),
                    tr_fmt!(
                        "关闭「{name}」会中断当前 AI 会话。",
                        "Closing “{name}” will interrupt the current AI session."
                    ),
                    tr!("关闭终端", "Close Terminal"),
                )
            }
            CloseTarget::Others(id) => {
                let count = self.other_unpinned(id).count();
                let protected = self.other_unpinned(id).filter(|t| t.protected()).count();
                let mut message = tr_fmt!(
                    "将关闭此工作区内其他 {count} 个未固定的终端，保留所选标签和所有固定标签。",
                    "This closes {count} other unpinned terminals in this workspace. The selected tab and pinned tabs will stay open."
                );
                if protected > 0 {
                    message.push_str(&tr_fmt!(
                        "其中 {protected} 个 AI 会话会被中断。",
                        " AI sessions that will be interrupted: {protected}."
                    ));
                }
                (
                    tr!("关闭其他终端？", "Close other terminals?"),
                    message,
                    tr!("关闭其他终端", "Close Others"),
                )
            }
            CloseTarget::Project(index) => {
                let root = self.project_roots().nth(index).unwrap_or_default();
                let count = self.project_tabs(root).len();
                (
                    tr!("关闭工作区？", "Close this workspace?"),
                    tr_fmt!(
                        "关闭「{root}」会结束该工作区的全部 {count} 个终端，包括固定标签和正在运行的 AI 会话。其他工作区不受影响。",
                        "Closing “{root}” ends all terminals in this workspace ({count}), including pinned tabs and running AI sessions. Other workspaces will stay open."
                    ),
                    tr!("关闭工作区", "Close Workspace"),
                )
            }
            CloseTarget::Window => {
                let count = self.tabs().iter().filter(|t| t.protected()).count();
                let message = if count > 0 {
                    tr_fmt!(
                        "还有 {count} 个 AI 会话正在工作或等待确认。关闭窗口会结束所有终端。",
                        "AI sessions running or awaiting approval: {count}. Closing this window will end all terminals."
                    )
                } else {
                    tr!(
                        "关闭窗口会结束所有终端。",
                        "Closing this window will end all terminals."
                    )
                    .into()
                };
                (
                    tr!("关闭窗口？", "Close this window?"),
                    message,
                    tr!("关闭窗口", "Close Window"),
                )
            }
        };
        backdrop().child(
            panel(ink, 0x383a41)
                .w(self.settings().ui_extent(406.))
                .p(px(22.))
                .gap(px(12.))
                .child(
                    div()
                        .text_size(self.settings().ui_px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink.rgb(TEXT))
                        .child(title),
                )
                .child(
                    div()
                        .text_color(ink.rgb(MUTED))
                        .id("close-message")
                        .max_h(px(140.))
                        .overflow_y_scroll()
                        .line_height(self.settings().ui_px(22.))
                        .child(body),
                )
                .child(
                    row()
                        .mt(px(8.))
                        .gap(px(10.))
                        .justify_end()
                        .child(
                            row()
                                .id("keep-terminal")
                                .cursor_pointer()
                                .px(px(16.))
                                .h(px(34.).max(self.settings().ui_px(26.)))
                                .rounded(px(6.))
                                .bg(ink.rgb(HOVER))
                                .hover(move |s| s.bg(ink.rgb(0x36373d)))
                                .text_color(ink.rgb(TEXT))
                                .child(tr!("取消", "Cancel"))
                                .on_click(
                                    cx.listener(|this, _, win, cx| this.cancel_close(win, cx)),
                                ),
                        )
                        .child(
                            row()
                                .id("confirm-close")
                                .cursor_pointer()
                                .px(px(16.))
                                .h(px(34.).max(self.settings().ui_px(26.)))
                                .rounded(px(6.))
                                .bg(rgb(0xb12e42))
                                .hover(|s| s.bg(rgb(0xc6394d)))
                                .text_color(rgb(0xffffff))
                                .child(confirm)
                                .on_click(cx.listener(move |this, _, win, cx| {
                                    this.confirm_close(target, win, cx)
                                })),
                        ),
                ),
        )
    }
}
