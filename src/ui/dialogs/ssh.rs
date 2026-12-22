use super::*;
use crate::workspace::ssh::HostPicker;
use n2n_terminal::host::ssh::Kind;
use std::ops::Range;

impl Workspace {
    fn dialog_button(&self, id: &'static str, label: &'static str, main: bool) -> Stateful<Div> {
        let ink = self.ink();
        row()
            .id(id)
            .cursor_pointer()
            .px(px(16.))
            .h(px(34.).max(self.settings().ui_px(26.)))
            .rounded(px(6.))
            .bg(ink.rgb(if main { 0x203b34 } else { HOVER }))
            .hover(move |s| s.bg(ink.rgb(if main { 0x284c42 } else { 0x36373d })))
            .text_color(ink.rgb(if main { 0xb4efda } else { TEXT }))
            .child(label)
    }

    fn dialog_title(&self, title: impl IntoElement) -> Div {
        div()
            .text_size(self.settings().ui_px(17.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.ink().rgb(TEXT))
            .child(title)
    }

    /// What the SSH login asks, above everything else.
    pub(in crate::ui) fn prompt_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        let prompt = self.overlays().prompt.as_ref()?;
        let ink = self.ink();
        let alias = self.ssh_alias().unwrap_or_default();
        let muted = || div().text_color(ink.rgb(MUTED));
        let (title, body, confirm) = match &prompt.question.kind {
            Kind::HostKey {
                server,
                algorithm,
                fingerprint,
            } => (
                tr!("首次连接这台主机", "First connection to this host").to_owned(),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(muted().line_height(self.settings().ui_px(22.)).child(tr_fmt!(
                        "请核对 {server} 的密钥指纹。只有与主机管理员提供的指纹一致时才信任，之后会记录到 known_hosts。",
                        "Compare the key fingerprint of {server}. Trust it only if it matches the one from the host's administrator. It is then recorded in known_hosts."
                    )))
                    .child(
                        div()
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .bg(ink.rgb(colors::BACKGROUND))
                            .text_color(ink.rgb(TEXT))
                            .child(algorithm.clone())
                            .child(div().child(fingerprint.clone())),
                    ),
                tr!("信任并连接", "Trust and Connect"),
            ),
            Kind::Notice(text) => (
                tr_fmt!("登录 {alias}", "Log in to {alias}"),
                muted()
                    .line_height(self.settings().ui_px(22.))
                    .child(text.clone()),
                tr!("继续", "Continue"),
            ),
            Kind::Secret { label, .. } => (
                tr_fmt!("登录 {alias}", "Log in to {alias}"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(muted().child(label.clone()))
                    .child(
                        row()
                            .h(px(36.).max(self.settings().ui_px(28.)))
                            .px(px(10.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(ink.rgb(0x4fb89d))
                            .bg(ink.rgb(colors::BACKGROUND))
                            .child(self.query_field(&prompt.shown(&prompt.text), "", ink, cx)),
                    ),
                tr!("继续", "Continue"),
            ),
        };
        Some(
            backdrop().child(
                panel(ink, 0x383a41)
                    .w(self.settings().ui_extent(440.))
                    .max_w_full()
                    .p(px(22.))
                    .gap(px(12.))
                    .child(self.dialog_title(title))
                    .children(
                        prompt
                            .question
                            .note
                            .map(|note| div().text_color(ink.rgb(0xff9d95)).child(note)),
                    )
                    .child(body)
                    .child(
                        row()
                            .mt(px(8.))
                            .gap(px(10.))
                            .justify_end()
                            .child(
                                self.dialog_button("cancel-login", tr!("取消", "Cancel"), false)
                                    .on_click(cx.listener(|this, _, _, cx| this.cancel_prompt(cx))),
                            )
                            .child(
                                self.dialog_button("answer-login", confirm, true)
                                    .on_click(cx.listener(|this, _, _, cx| this.answer_prompt(cx))),
                            ),
                    ),
            ),
        )
    }

    pub(in crate::ui) fn host_dialog(&self, picker: &HostPicker, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let row_height = px(35.).max(self.settings().ui_px(28.));
        let count = picker.names.as_ref().map_or(0, Vec::len);
        let message = |text: &'static str| {
            div()
                .py(px(18.))
                .line_height(self.settings().ui_px(22.))
                .text_color(ink.rgb(MUTED))
                .child(text)
        };
        let list = match &picker.names {
            None => message(tr!("正在读取 SSH 配置…", "Reading the SSH configuration…")),
            Some(names) if names.is_empty() => message(tr!(
                "~/.ssh/config 中没有主机。请先在其中添加 Host 条目。",
                "~/.ssh/config lists no hosts. Add a Host entry to it first."
            )),
            // Half a row shows that the list goes on.
            Some(_) => div().h(row_height * (count as f32).min(9.5)).child(
                gpui::uniform_list(
                    "ssh-hosts",
                    count,
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        let Some(picker) = &this.overlays().hosts else {
                            return Vec::new();
                        };
                        let names = picker.names.as_deref().unwrap_or_default();
                        range
                            .filter_map(|i| {
                                let selected = picker.selected == i;
                                Some(
                                    row()
                                        .id(("ssh-host", i))
                                        .w_full()
                                        .h(row_height)
                                        .px(px(10.))
                                        .gap(px(10.))
                                        .rounded(px(6.))
                                        .cursor_pointer()
                                        .text_color(ink.rgb(TEXT))
                                        .when(selected, |s| s.bg(ink.rgb(0x20332f)))
                                        .when(!selected, |s| s.hover(move |s| s.bg(ink.rgb(HOVER))))
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.open_host(i, cx)
                                            }),
                                        )
                                        .child(ink.glyph(
                                            "terminal",
                                            15.,
                                            if selected { MINT } else { MUTED },
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(names.get(i)?.clone()),
                                        ),
                                )
                            })
                            .collect()
                    }),
                )
                .track_scroll(&picker.scroll)
                .size_full(),
            ),
        };
        backdrop()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .id("ssh-hosts-backdrop")
                    .on_click(cx.listener(|this, _, _, cx| this.host_key("escape", cx))),
            )
            .child(
                panel(ink, 0x383a41)
                    .relative()
                    .occlude()
                    .w(self.settings().ui_extent(406.))
                    .max_w_full()
                    .p(px(18.))
                    .gap(px(10.))
                    .child(
                        row()
                            .justify_between()
                            .child(self.dialog_title(crate::shortcuts::Action::Connect.label()))
                            .child(ink.tool(0, "close", tr!("取消", "Cancel")).on_click(
                                cx.listener(|this, _, _, cx| this.host_key("escape", cx)),
                            )),
                    )
                    .child(list)
                    .when(count > 0, |s| {
                        s.child(
                            div()
                                .text_size(self.settings().ui_px(12.))
                                .text_color(ink.rgb(MUTED))
                                .child(tr!("在新窗口中连接", "Opens in a new window")),
                        )
                    }),
            )
    }
}
