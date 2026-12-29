use super::*;

pub(super) const WIDTH: f32 = 32.;
pub(super) const RIGHT: f32 = 1.;

impl Workspace {
    pub(super) fn inbox_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let ink = self.ink();
        ink.tool(0, "bell", tr!("通知中心", "Notifications"))
            .w(px(WIDTH))
            .h_full()
            .rounded(px(style::corner::SMALL))
            .relative()
            .when(self.overlays().menu == Some(Menu::Inbox), |s| {
                s.bg(ink.rgb(HOVER))
            })
            .when(self.alerts().inbox.unread() > 0, |s| {
                s.child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .right(px(5.))
                        .size(px(7.))
                        .rounded_full()
                        .bg(ink.rgb(MINT)),
                )
            })
            .on_click(cx.listener(|this, _, win, cx| this.toggle_menu(Menu::Inbox, win, cx)))
    }

    fn mute_button(&self, id: usize, root: &str, cx: &Context<Self>) -> Stateful<Div> {
        let key = (
            self.hosts().host_of(root).name().into_owned(),
            crate::root::path(root).to_owned(),
        );
        let muted = self.settings().muted_dirs.contains(&key);
        let (glyph, hint) = if muted {
            (
                "bell-off",
                tr!(
                    "恢复此目录的系统通知",
                    "Unmute system notifications for this folder"
                ),
            )
        } else {
            (
                "bell",
                tr!(
                    "静音此目录的系统通知",
                    "Mute system notifications for this folder"
                ),
            )
        };
        self.ink()
            .tool(id, glyph, hint)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_mute(key.clone(), cx)))
    }

    pub(super) fn inbox_popup(&self, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let density = self.density();
        let unread = self.alerts().inbox.unread();
        let header = row()
            .h(density.popup_header(self.settings()))
            .px(px(10.))
            .gap(px(8.))
            .flex_none()
            .text_size(self.settings().ui_px(style::text::BODY))
            .text_color(ink.rgb(TEXT))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!("通知中心", "Notifications")),
            )
            .when(unread > 0, |s| {
                s.child(div().text_color(ink.rgb(MINT)).child(unread.to_string()))
                    .child(div().flex_1())
                    .child(
                        row()
                            .id("inbox-read")
                            .h(px(26.).max(self.settings().ui_px(22.)))
                            .px(px(6.))
                            .rounded(px(style::corner::ROW))
                            .cursor_pointer()
                            .text_color(ink.rgb(MUTED))
                            .text_size(self.settings().ui_px(style::text::SMALL))
                            .hover(move |s| s.bg(ink.rgb(HOVER)))
                            .child(tr!("全部已读", "Mark all as read"))
                            .on_click(cx.listener(|this, _, _, cx| this.mark_all_read(cx))),
                    )
            });
        let mut list = div().flex().flex_col();
        if let Some(tab) = self.current() {
            list = list.child(
                density
                    .line_above(row(), ink)
                    .id("inbox-current")
                    .flex_none()
                    .h(px(density.popup_folder))
                    .px(px(10.))
                    .gap(px(8.))
                    .text_color(ink.rgb(QUIET))
                    .text_size(self.settings().ui_px(style::text::SMALL))
                    .child(ink.glyph("folder", 14., QUIET))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_ellipsis_start()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(crate::root::label(&tab.directory)),
                    )
                    .child(self.mute_button(1, &tab.directory, cx)),
            );
        }
        if self.alerts().inbox.entries().next().is_none() {
            list = list.child(
                density
                    .line_above(row(), ink)
                    .h(px(density.popup_empty))
                    .justify_center()
                    .text_size(self.settings().ui_px(style::text::BODY))
                    .text_color(ink.rgb(QUIET))
                    .child(tr!("暂无通知", "No notifications")),
            );
        }
        let entries = self.alerts().inbox.entries().map(|n| {
            // Terminal numbers can be reused. Resolve past notifications
            // by tab.id, which is unique within the window.
            let id = n.tab_id;
            let closed = !self.tabs().contains(id);
            self.task_line(
                Some(n.agent),
                n.status,
                n.name.clone(),
                crate::root::label(&n.directory),
            )
            .id(("notice", n.serial))
            .when(n.unread, |s| s.bg(ink.rgb(ACCENT_TINT)))
            .when(closed, |s| {
                s.child(
                    div()
                        .flex_none()
                        .text_size(self.settings().ui_px(style::text::TINY))
                        .text_color(ink.rgb(QUIET))
                        .child(tr!("已关闭", "Closed")),
                )
            })
            .when(!closed || n.unread, |s| {
                s.cursor_pointer()
                    .hover(move |s| s.bg(ink.rgb(HOVER)))
                    .on_click(cx.listener(move |this, _, win, cx| this.open_notice(id, win, cx)))
            })
            .child(self.mute_button(n.serial, &n.directory, cx))
        });
        self.task_popup(window, cx, header, list.children(entries))
    }
}
