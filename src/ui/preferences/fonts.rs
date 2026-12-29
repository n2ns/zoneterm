use super::*;
use crate::settings::Settings;

#[derive(Clone, Copy)]
enum FontControl {
    Size(FontTarget),
    LineHeight,
}

impl Workspace {
    fn font_controls(&self, control: FontControl, compact: bool, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let (id, label, value, (min, max), unit) = match control {
            FontControl::Size(target) => (
                target as usize,
                target.label(),
                target.size(self.settings()),
                target.limits(),
                " px",
            ),
            FontControl::LineHeight => (
                FontTarget::ALL.len(),
                tr!("终端行高", "Line height"),
                self.settings().terminal_line_height,
                Settings::LINE_HEIGHT_LIMITS,
                "%",
            ),
        };
        let step = |delta: i32| {
            let disabled = if delta < 0 {
                value <= min
            } else {
                value >= max
            };
            ink.tool(
                100 + id,
                if delta < 0 { "minus" } else { "plus" },
                match (control, delta < 0) {
                    (FontControl::Size(_), true) => tr!("减小字号", "Decrease font size"),
                    (FontControl::Size(_), false) => tr!("增大字号", "Increase font size"),
                    (FontControl::LineHeight, true) => tr!("减小行高", "Decrease line height"),
                    (FontControl::LineHeight, false) => tr!("增大行高", "Increase line height"),
                },
            )
            .when(disabled, |s| s.opacity(0.3))
            .when(!disabled, |s| {
                s.on_click(cx.listener(move |app, _, _, cx| {
                    match control {
                        FontControl::Size(target) => app.change_font_size(target, delta, cx),
                        FontControl::LineHeight => app.set_terminal_line_height(
                            app.settings()
                                .terminal_line_height
                                .saturating_add_signed(5 * delta),
                            cx,
                        ),
                    }
                }))
            })
        };
        let reset = row()
            .id(("font-reset", id))
            .w(px(98.))
            .h(px(36.))
            .flex_none()
            .justify_center()
            .gap(px(5.))
            .rounded(px(style::corner::FIELD))
            .cursor_pointer()
            .text_size(self.settings().ui_px(style::text::SMALL))
            .text_color(ink.rgb(MUTED))
            .hover(move |s| s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT)))
            .on_click(cx.listener(move |app, _, _, cx| match control {
                FontControl::Size(target) => app.reset_font(target, cx),
                FontControl::LineHeight => {
                    app.set_terminal_line_height(Settings::default_line_height(), cx)
                }
            }))
            .child(ink.glyph("recent", 15., MUTED))
            .child(tr!("恢复默认", "Reset"));
        let label = div()
            .w(self.settings().ui_extent(138.))
            .flex_none()
            .font_weight(FontWeight::MEDIUM)
            .child(label);
        let middle = row().flex_1().min_w_0().h(px(36.));
        let middle = match control {
            FontControl::Size(target) => middle
                .id(("font", id))
                .gap(px(9.))
                .px(px(11.))
                .cursor_pointer()
                .rounded(px(style::corner::FIELD))
                .border_1()
                .border_color(ink.rgb(BORDER))
                .bg(ink.rgb(CANVAS))
                .hover(move |s| s.border_color(ink.rgb(QUIET)))
                .on_click(cx.listener(move |app, _, _, cx| app.choose_font(target, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(target.face(self.settings()).to_owned()),
                )
                .child(ink.glyph("down", 15., MUTED))
                .into_any_element(),
            FontControl::LineHeight => middle
                .text_size(self.settings().ui_px(style::text::SMALL))
                .text_color(ink.rgb(MUTED))
                .child(format!("{} px", self.metrics().cell_h))
                .into_any_element(),
        };
        let stepper = row()
            .w(px(132.))
            .h(px(36.))
            .flex_none()
            .px(px(4.))
            .justify_between()
            .rounded(px(style::corner::FIELD))
            .border_1()
            .border_color(ink.rgb(BORDER))
            .bg(ink.rgb(CANVAS))
            .child(step(-1))
            .child(
                div()
                    .text_size(self.settings().ui_px(style::text::BODY))
                    .child(format!("{value}{unit}")),
            )
            .child(step(1));
        let controls = row().flex_none().gap(px(12.)).h(px(36.));
        if compact {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .child(
                    row()
                        .h(px(36.))
                        .flex_none()
                        .justify_between()
                        .child(label)
                        .child(reset),
                )
                .child(controls.child(middle).child(stepper))
        } else {
            controls
                .child(label)
                .child(middle)
                .child(stepper)
                .child(reset)
        }
    }

    fn font_row(&self, target: FontTarget, compact: bool, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let terminal = target == FontTarget::Terminal;
        let height = if terminal {
            self.metrics().cell_h
        } else {
            target.size(self.settings()) as f32 + 10.
        };
        let sample = |text: &'static str| div().truncate().line_height(px(height)).child(text);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .border_b_1()
            .border_color(ink.rgb(BORDER))
            .pt(px(8.))
            .pb(px(7.))
            .child(self.font_controls(FontControl::Size(target), compact, cx))
            .when(terminal, |s| {
                s.child(
                    self.font_controls(FontControl::LineHeight, compact, cx)
                        .mt(px(8.)),
                )
            })
            .child(
                row()
                    .min_h(px(56.))
                    .flex_none()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(self.settings().ui_extent(if compact { 66. } else { 138. }))
                            .flex_none()
                            .text_size(self.settings().ui_px(style::text::SMALL))
                            .text_color(ink.rgb(QUIET))
                            .child(tr!("预览", "Preview")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .font(target.font(self.settings()))
                            .text_size(target.preview_size(self.settings()))
                            .child(sample("Aa 0123 · 中文"))
                            .when(terminal, |s| s.child(sample("Bb 4567 · 终端"))),
                    )
                    .when(target == FontTarget::Preview, |s| {
                        let enabled = self.settings().preview_line_numbers;
                        let switch = self
                            .toggle("settings-preview-line-numbers", enabled)
                            .on_click(
                                cx.listener(|app, _, _, cx| app.toggle_preview_line_numbers(cx)),
                            );
                        s.child(
                            row()
                                .flex_none()
                                .gap(px(10.))
                                .text_size(self.settings().ui_px(style::text::BODY))
                                .child(tr!("显示行号", "Show line numbers"))
                                .child(switch),
                        )
                    }),
            )
    }

    pub(super) fn font_options(&self, compact: bool, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .pt(px(2.))
            .children(FontTarget::ALL.map(|target| self.font_row(target, compact, cx)))
            .child(
                div()
                    .mt(px(6.))
                    .text_size(self.settings().ui_px(style::text::SMALL))
                    .text_color(self.ink().rgb(MUTED))
                    .child(if cfg!(target_os = "macos") {
                        tr!(
                            "Cmd + 滚轮缩放终端字体",
                            "Cmd + scroll to resize terminal text"
                        )
                    } else {
                        tr!(
                            "Ctrl + 滚轮缩放终端字体",
                            "Ctrl + scroll to resize terminal text"
                        )
                    }),
            )
    }

    pub(super) fn font_selector(
        &self,
        page: &Preferences,
        target: FontTarget,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let selected = target.face(self.settings()).to_owned();
        let size = target.size(self.settings()) as f32;
        let query = page.query.to_lowercase();
        let matches: Vec<_> = page
            .fonts
            .iter()
            .filter(|name| name.to_lowercase().contains(&query))
            .cloned()
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .py(px(12.))
            .gap(px(8.))
            .child(
                self.settings_search(page, tr!("键入字体名称筛选", "Filter by font name"), cx)
                    .flex_none(),
            )
            .when(matches.is_empty(), |s| {
                s.child(
                    div()
                        .p_3()
                        .text_color(ink.rgb(MUTED))
                        .child(tr!("未找到匹配字体", "No matching fonts")),
                )
            })
            .when(!matches.is_empty(), |s| {
                s.child(div().flex_1().min_h_0().child(scrollbar::rows(
                    ink,
                    "font-rows",
                    gpui::uniform_list(
                        "font-list",
                        matches.len(),
                        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|i| {
                                    let font = matches[i].clone();
                                    let active = font == selected;
                                    row()
                                        .id(("typeface", i))
                                        .w_full()
                                        .h(px((size + 12.).max(35.)))
                                        .px(px(10.))
                                        .gap(px(12.))
                                        .rounded(px(style::corner::CONTROL))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(ink.rgb(HOVER)))
                                        .when(active, |s| s.bg(ink.rgb(SELECTED)))
                                        .child(
                                            div().flex_1().min_w_0().truncate().child(font.clone()),
                                        )
                                        .child(
                                            div()
                                                .font_family(font.clone())
                                                .text_size(px(size))
                                                .line_height(px(size + 8.))
                                                .text_color(ink.rgb(MUTED))
                                                .child("Aa 0123"),
                                        )
                                        .child(div().w(px(18.)).when(active, |s| {
                                            s.child(ink.glyph("check", 16., MINT))
                                        }))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.pick_font(target, font.clone(), cx);
                                            cx.notify();
                                        }))
                                })
                                .collect::<Vec<_>>()
                        }),
                    ),
                )))
            })
    }
}
