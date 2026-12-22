use super::*;

impl Workspace {
    pub(super) fn recent_list(&self, width: f32, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let dirs = crate::settings::home_dirs(
            &self.host().pinned,
            &self.host().directory,
            &self.host().recent,
        );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w(px(width - 32.).min(self.settings().ui_extent(432.)))
            .child(
                row()
                    .flex_none()
                    .px(px(10.))
                    .h(px(25.).max(self.settings().ui_px(21.)))
                    .gap_2()
                    .text_color(ink.rgb(MUTED))
                    .text_size(self.settings().ui_px(12.))
                    .child(ink.glyph("recent", 14., MUTED))
                    .child(tr!("最近目录", "Recent Folders"))
                    .child(div().flex_1().h(px(1.)).bg(ink.rgb(BORDER))),
            )
            .child(
                div()
                    .id("home-folders")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(dirs.into_iter().enumerate().map(|(i, dir)| {
                        let current = dir == self.host().directory;
                        let pinned = self.host().pinned.iter().any(|p| p == dir);
                        let target = dir.to_owned();
                        let pin_path = target.clone();
                        row()
                            .flex_none()
                            .h(px(34.))
                            .w_full()
                            .rounded(px(6.))
                            .pr(px(4.))
                            .hover(move |s| s.bg(ink.rgb(HOVER)))
                            .child(
                                row()
                                    .id(("open-recent", i))
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .px(px(10.))
                                    .gap_2()
                                    .cursor_pointer()
                                    .text_size(self.settings().ui_px(13.))
                                    .text_color(ink.rgb(if current { MINT } else { TEXT }))
                                    .on_click(cx.listener(move |this, _, win, cx| {
                                        this.focus().focus(win, cx);
                                        this.open_recent(target.clone(), win, cx);
                                    }))
                                    .child(ink.glyph("folder", 15., MUTED))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .text_ellipsis_start()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(dir.to_owned()),
                                    )
                                    .when(current, |s| {
                                        s.child(
                                            div()
                                                .flex_none()
                                                .text_size(self.settings().ui_px(12.))
                                                .text_color(ink.rgb(MUTED))
                                                .child(tr!("上次目录", "Last opened")),
                                        )
                                    }),
                            )
                            .child(
                                row()
                                    .id(("pin-recent", i))
                                    .size(px(TOOL_SIDE))
                                    .flex_none()
                                    .justify_center()
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(ink.rgb(0x20332f)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_pin(&pin_path, cx);
                                    }))
                                    .child(if pinned {
                                        ink.glyph("pinned", 15., MINT)
                                    } else {
                                        ink.glyph("pin", 15., QUIET)
                                    }),
                            )
                    })),
            )
    }
}
