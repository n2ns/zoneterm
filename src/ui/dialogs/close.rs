use super::*;
use crate::CloseTarget;

impl Workspace {
    pub(in crate::ui) fn close_dialog(&self, target: CloseTarget, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let alternative = match target {
            CloseTarget::Unsaved => Some(tr!("保存", "Save")),
            CloseTarget::Changed => Some(tr!("重新载入", "Reload")),
            _ => None,
        };
        let file = || {
            let path = self.overlays().preview.as_ref().map(|p| p.path.as_ref());
            let path = path.unwrap_or_default();
            path.rsplit('/').next().unwrap_or(path).to_owned()
        };
        let (title, body, confirm) = match target {
            CloseTarget::Unsaved => {
                let name = file();
                (
                    tr!("保存修改？", "Save the changes?"),
                    tr_fmt!(
                        "「{name}」有未保存的修改。放弃后无法恢复。",
                        "“{name}” has unsaved changes. Discarded changes cannot be restored."
                    ),
                    tr!("放弃修改", "Discard"),
                )
            }
            CloseTarget::Changed => {
                let name = file();
                (
                    tr!("文件已在外部改动", "The file has changed"),
                    tr_fmt!(
                        "「{name}」在打开后被其他程序修改或删除，还没有保存。覆盖会丢弃外部改动，重新载入会丢弃你的修改。",
                        "Another program changed or deleted “{name}” since you opened it, so it was not saved. Overwrite discards the changes made elsewhere. Reload discards yours."
                    ),
                    tr!("覆盖", "Overwrite"),
                )
            }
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
                let root = root::label(root);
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
        dialog(
            self.small_dialog(POPUP_BORDER)
                .p(px(22.))
                .gap(px(12.))
                .child(self.dialog_title(title, Self::cancel_close, cx))
                .child(
                    div()
                        .text_color(ink.rgb(MUTED))
                        .id("close-message")
                        .min_h_0()
                        .line_height(self.settings().ui_px(22.))
                        .child(body)
                        .map(|area| scrollbar::scrolled(ink, area)),
                )
                .child(
                    row()
                        .flex_none()
                        .mt(px(8.))
                        .gap(px(10.))
                        .justify_end()
                        .child(
                            row()
                                .id("keep-terminal")
                                .cursor_pointer()
                                .px(px(16.))
                                .h(px(34.).max(self.settings().ui_px(26.)))
                                .rounded(px(style::corner::CONTROL))
                                .bg(ink.rgb(HOVER))
                                .hover(move |s| s.bg(ink.rgb(MENU_HOVER)))
                                .text_color(ink.rgb(TEXT))
                                .child(tr!("取消", "Cancel"))
                                .on_click(
                                    cx.listener(|this, _, win, cx| this.cancel_close(win, cx)),
                                ),
                        )
                        .when_some(alternative, |s, label| {
                            s.child(
                                row()
                                    .id("close-alternative")
                                    .cursor_pointer()
                                    .px(px(16.))
                                    .h(px(34.).max(self.settings().ui_px(26.)))
                                    .rounded(px(style::corner::CONTROL))
                                    .bg(ink.rgb(HOVER))
                                    .hover(move |s| s.bg(ink.rgb(MENU_HOVER)))
                                    .text_color(ink.rgb(MINT))
                                    .child(label)
                                    .on_click(cx.listener(move |this, _, win, cx| {
                                        this.close_alternative(target, win, cx)
                                    })),
                            )
                        })
                        .child(
                            row()
                                .id("confirm-close")
                                .cursor_pointer()
                                .px(px(16.))
                                .h(px(34.).max(self.settings().ui_px(26.)))
                                .rounded(px(style::corner::CONTROL))
                                .bg(ink.rgb(DELETE_BG))
                                .hover(move |s| s.bg(ink.rgb(DELETE_HOVER)))
                                .text_color(ink.rgb(WHITE))
                                .child(confirm)
                                .on_click(cx.listener(move |this, _, win, cx| {
                                    this.confirm_close(target, win, cx)
                                })),
                        ),
                ),
            Self::cancel_close,
            cx,
        )
    }
}
