use super::*;
use crate::workspace::ssh::HostPicker;
use zoneterm_engine::host::ssh::Kind;

impl Workspace {
    fn dialog_button(&self, id: &'static str, label: &'static str, main: bool) -> Stateful<Div> {
        let ink = self.ink();
        row()
            .id(id)
            .cursor_pointer()
            .px(px(16.))
            .h(px(34.).max(self.settings().ui_px(26.)))
            .rounded(px(style::corner::CONTROL))
            .bg(ink.rgb(if main { CONFIRM_BG } else { HOVER }))
            .hover(move |s| s.bg(ink.rgb(if main { CONFIRM_HOVER } else { MENU_HOVER })))
            .text_color(ink.rgb(if main { CONFIRM_TEXT } else { TEXT }))
            .child(label)
    }

    /// What the SSH login asks, above everything else.
    pub(in crate::ui) fn prompt_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        let prompt = self.overlays().prompt.as_ref()?;
        let ink = self.ink();
        let alias = match &prompt.question.jump {
            Some(jump) => tr_fmt!("跳板机 {jump}", "jump host {jump}"),
            None => prompt.question.alias.clone(),
        };
        let muted = || div().text_color(ink.rgb(MUTED));
        let text = |text: String| muted().line_height(self.settings().ui_px(22.)).child(text);
        let key = |algorithm: &str, fingerprint: &str| {
            div()
                .px(px(10.))
                .py(px(8.))
                .rounded(px(style::corner::CONTROL))
                .bg(ink.rgb(CANVAS))
                .text_color(ink.rgb(TEXT))
                .child(algorithm.to_owned())
                .child(div().child(fingerprint.to_owned()))
        };
        // The user has to decide about a changed key, so neither button stands out.
        let decide = matches!(prompt.question.kind, Kind::ChangedKey { .. });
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
                    .child(text(tr_fmt!(
                        "请核对 {server} 的密钥指纹。只有与主机管理员提供的指纹一致时才信任，之后会记录到 known_hosts。",
                        "Compare the key fingerprint of {server}. Trust it only if it matches the one from the host's administrator. It is then recorded in known_hosts."
                    )))
                    .child(key(algorithm, fingerprint)),
                tr!("信任并连接", "Trust and Connect"),
            ),
            Kind::ChangedKey { server, old, new } => (
                tr_fmt!("{alias} 的密钥变了", "The key of {alias} has changed"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(text(tr_fmt!(
                        "如果重装过 {server} 或更换过它的密钥，这是正常的。如果没有，可能有人在冒充它，请先向主机管理员核实。",
                        "This is expected if {server} was reinstalled or got a new key. If not, someone may be impersonating it, so ask the host's administrator first."
                    )))
                    .child(muted().child(tr!("原来的指纹", "Old fingerprint")))
                    .child(key(&old.0, &old.1))
                    .child(muted().child(tr!("现在的指纹", "New fingerprint")))
                    .child(key(&new.0, &new.1))
                    .child(text(
                        tr!(
                            "更新后，known_hosts 中这台主机的旧密钥会被新密钥替换。",
                            "Updating replaces the old key of this host in known_hosts."
                        )
                        .to_owned(),
                    )),
                tr!("更新密钥并连接", "Update Key and Connect"),
            ),
            Kind::Notice(notice) => (
                tr_fmt!("登录 {alias}", "Log in to {alias}"),
                text(notice.clone()),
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
                            .rounded(px(style::corner::CONTROL))
                            .border_1()
                            .border_color(ink.rgb(ACCENT))
                            .bg(ink.rgb(CANVAS))
                            .child(self.query_field(&prompt.shown(&prompt.text), "", ink, cx)),
                    ),
                tr!("继续", "Continue"),
            ),
        };
        let cancel: Cancel = |app, _, cx| app.cancel_prompt(cx);
        Some(dialog(
            self.small_dialog(POPUP_BORDER)
                .p(px(22.))
                .gap(px(12.))
                .child(self.dialog_title(title, cancel, cx))
                .children(
                    prompt
                        .question
                        .note
                        .map(|note| div().flex_none().text_color(ink.rgb(DANGER)).child(note)),
                )
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .child(
                            div()
                                .id("login-message")
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&prompt.scroll)
                                .child(body),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right(px(-17.))
                                .w(px(scrollbar::WIDTH))
                                .child(scrollbar::scrollbar(
                                    ink,
                                    scrollbar::Scroller::Area(prompt.scroll.clone()),
                                    prompt.grip.clone(),
                                )),
                        ),
                )
                .child(
                    row()
                        .flex_none()
                        .mt(px(8.))
                        .gap(px(10.))
                        .justify_end()
                        .child(
                            self.dialog_button("cancel-login", tr!("取消", "Cancel"), false)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_prompt(cx))),
                        )
                        .child(
                            self.dialog_button("answer-login", confirm, !decide)
                                .on_click(cx.listener(|this, _, _, cx| this.answer_prompt(cx))),
                        ),
                ),
            cancel,
            cx,
        ))
    }

    pub(in crate::ui) fn host_dialog(
        &self,
        picker: &HostPicker,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let density = self.density();
        let row_height = density.menu_row(
            px(style::menu::PICKER).max(self.settings().ui_px(28.)),
            self.settings(),
        );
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
            Some(names) => div().flex().flex_col().min_h_0().child(
                div()
                    .id("ssh-hosts")
                    .min_h_0()
                    .children(names.iter().enumerate().filter_map(|(i, names)| {
                        let selected = picker.selected == i;
                        let (first, others) = names.split_first()?;
                        Some(
                            row()
                                .id(("ssh-host", i))
                                .w_full()
                                .flex_none()
                                .min_h(row_height)
                                .px(px(10.))
                                .py(px(density.host_padding))
                                .gap(px(10.))
                                .rounded(density.corner(style::corner::CONTROL))
                                .cursor_pointer()
                                .text_color(ink.rgb(TEXT))
                                .when(selected, |s| s.bg(ink.rgb(SELECTED)))
                                .when(!selected, |s| s.hover(move |s| s.bg(ink.rgb(HOVER))))
                                .on_click(cx.listener(move |this, _, _, cx| this.open_host(i, cx)))
                                .child(ink.glyph(
                                    "server",
                                    15.,
                                    if selected { MINT } else { MUTED },
                                ))
                                .child(
                                    // Names that do not fit go to the next line.
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_x(px(10.))
                                        .child(div().max_w_full().child(first.clone()))
                                        .children(others.iter().map(|name| {
                                            div()
                                                .max_w_full()
                                                .text_size(
                                                    self.settings().ui_px(style::text::SMALL),
                                                )
                                                .text_color(ink.rgb(MUTED))
                                                .child(name.clone())
                                        })),
                                ),
                        )
                    }))
                    .map(|area| scrollbar::scrolled(ink, area))
                    .track(&picker.scroll),
            ),
        };
        let cancel: Cancel = |app, _, cx| app.host_key("escape", cx);
        dialog(
            self.large_dialog(POPUP_BORDER, window)
                .p(px(18.))
                .gap(px(10.))
                .child(self.dialog_title(crate::shortcuts::Action::Connect.label(), cancel, cx))
                .child(list.flex_1())
                .when(count > 0, |s| {
                    s.child(
                        div()
                            .flex_none()
                            .text_size(self.settings().ui_px(style::text::SMALL))
                            .text_color(ink.rgb(MUTED))
                            .child(tr!("连接后选择目录", "Choose a folder after connecting")),
                    )
                }),
            cancel,
            cx,
        )
        .child(self.dialog_grip(window, cx))
    }
}
