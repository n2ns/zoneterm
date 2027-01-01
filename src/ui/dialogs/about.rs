use super::*;
use engine::app_id;

const REPOSITORY: &str = concat!("https://github.com/n2ns/", app_id!());

impl Workspace {
    pub(in crate::ui) fn about_dialog(&self, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let close: Cancel = |app, win, cx| app.set_about(false, win, cx);
        dialog(
            self.small_dialog(BORDER)
                .child(
                    div()
                        .id("about-content")
                        .min_h_0()
                        .py(px(30.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.))
                        .child(app_icon(52.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(self.settings().ui_px(style::text::TITLE))
                                .text_color(ink.rgb(TEXT))
                                .child(crate::WINDOW_TITLE),
                        )
                        .child(div().text_color(ink.rgb(MUTED)).child(tr_fmt!(
                            "版本 {}",
                            "Version {}",
                            env!("CARGO_PKG_VERSION")
                        )))
                        .child(
                            row()
                                .id("about-repository")
                                .gap(px(6.))
                                .cursor_pointer()
                                .text_color(ink.rgb(MINT))
                                .hover(|s| s.underline())
                                .on_click(|_, _, cx| cx.open_url(REPOSITORY))
                                .child(ink.glyph("star", 15., MINT))
                                .child(tr!("在 GitHub 上点 Star", "Star on GitHub")),
                        )
                        .map(|area| scrollbar::scrolled(ink, area)),
                )
                .child(
                    self.dialog_close(close, cx)
                        .absolute()
                        .top(px(8.))
                        .right(px(8.)),
                ),
            close,
            cx,
        )
    }
}
