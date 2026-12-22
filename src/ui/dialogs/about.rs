use super::*;

const REPOSITORY: &str = "https://github.com/n2ns/n2n-terminal";

impl Workspace {
    pub(in crate::ui) fn about_dialog(&self, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let dismiss = || cx.listener(|app, _: &ClickEvent, win, cx| app.set_about(false, win, cx));
        backdrop()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("about-backdrop")
                    .on_click(dismiss()),
            )
            .child(
                panel(ink, BORDER)
                    .relative()
                    .occlude()
                    .w(self.settings().ui_extent(310.))
                    .max_w_full()
                    .py(px(30.))
                    .items_center()
                    .gap(px(10.))
                    .child(app_icon(52.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(self.settings().ui_px(19.))
                            .text_color(ink.rgb(TEXT))
                            .child(crate::WINDOW_TITLE),
                    )
                    .child(div().text_color(ink.rgb(MUTED)).child(tr_fmt!(
                        "版本 {}",
                        "Version {}",
                        env!("CARGO_PKG_VERSION")
                    )))
                    .child(
                        div()
                            .id("about-repository")
                            .cursor_pointer()
                            .text_color(ink.rgb(MINT))
                            .hover(|s| s.underline())
                            .on_click(|_, _, cx| cx.open_url(REPOSITORY))
                            .child("GitHub"),
                    )
                    .child(
                        ink.tool(0, "close", tr!("关闭", "Close"))
                            .absolute()
                            .top(px(8.))
                            .right(px(8.))
                            .on_click(dismiss()),
                    ),
            )
    }
}
