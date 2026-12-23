use super::*;
use crate::shortcuts::{Action, Shortcuts};

#[derive(Default)]
pub(crate) struct Editor {
    pub(crate) recording: Option<Action>,
    pub(crate) confirm_reset: bool,
    pub(crate) scroll: gpui::ScrollHandle,
    pub(crate) error: Option<String>,
}

impl Editor {
    pub(crate) fn searching(&self) -> bool {
        self.recording.is_none() && !self.confirm_reset
    }

    pub(crate) fn query_changed(&mut self) {
        self.scroll.set_offset(Default::default());
        self.error = None;
    }

    pub(crate) fn cancel(&mut self) {
        self.recording = None;
        self.confirm_reset = false;
        self.error = None;
    }
}

impl Workspace {
    pub(crate) fn shortcut_controls(&self, action: Action, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let binding = self.settings().shortcuts.key(action);
        let control =
            |id: &'static str,
             name: &'static str,
             enabled: bool,
             edit: fn(&mut Shortcuts, Action) -> Result<(), String>| {
                row()
                    .id((id, action as usize))
                    .min_h(px(27.))
                    .px(px(7.))
                    .rounded(px(5.))
                    .text_color(ink.rgb(MUTED))
                    .child(name)
                    .when(!enabled, |s| s.opacity(0.36))
                    .when(enabled, |s| {
                        s.cursor_pointer()
                            .hover(move |s| s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT)))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.change_shortcut(|keys| edit(keys, action), cx);
                            }))
                    })
            };
        row()
            .w(self.settings().ui_extent(124.))
            .flex_none()
            .justify_between()
            .text_size(self.settings().ui_px(12.))
            .child(control(
                "clear-shortcut",
                tr!("清除", "Clear"),
                !binding.is_empty() && action != Action::Fullscreen,
                |keys, action| {
                    keys.clear(action);
                    Ok(())
                },
            ))
            .child(control(
                "reset-shortcut",
                tr!("恢复默认", "Reset"),
                binding != action.default_key(),
                Shortcuts::reset,
            ))
    }

    pub(crate) fn shortcut_toolbar(
        &self,
        page: &Preferences,
        editor: &Editor,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let confirm = editor.confirm_reset;
        let changed = self.settings().shortcuts != Shortcuts::default();
        row()
            .h(px(50.))
            .flex_none()
            .gap(px(12.))
            .child(
                self.settings_search(
                    page,
                    tr!("搜索操作名称或快捷键", "Search actions or shortcuts"),
                    cx,
                )
                .id("shortcut-query")
                .flex_1()
                .min_w_0()
                .cursor_text()
                .border_1()
                .border_color(ink.rgb(BORDER))
                .on_click(cx.listener(|app, _, win, cx| app.focus_shortcut_query(win, cx)))
                .when(!page.query.is_empty(), |s| {
                    s.child(
                        row()
                            .id("clear-shortcut-query")
                            .size(px(22.))
                            .justify_center()
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(ink.rgb(HOVER)))
                            .child(ink.glyph("close", 14., MUTED))
                            .on_click(cx.listener(|app, _, _, cx| {
                                cx.stop_propagation();
                                app.clear_settings_query(cx);
                            })),
                    )
                }),
            )
            .child(
                row()
                    .id("reset-all-shortcuts")
                    .w(self.settings().ui_extent(124.))
                    .h(px(34.))
                    .flex_none()
                    .justify_center()
                    .gap(px(6.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(ink.rgb(if confirm { 0xffaaa0 } else { BORDER }))
                    .text_size(self.settings().ui_px(13.))
                    .text_color(ink.rgb(if confirm { 0xffaaa0 } else { TEXT }))
                    .child(ink.glyph(
                        if confirm { "check" } else { "recent" },
                        15.,
                        if confirm { 0xffaaa0 } else { MUTED },
                    ))
                    .child(if confirm {
                        tr!("确认恢复", "Confirm reset")
                    } else {
                        tr!("全部恢复默认", "Reset all")
                    })
                    .when(!changed, |s| s.opacity(0.52))
                    .when(changed, |s| {
                        s.cursor_pointer()
                            .hover(move |s| s.bg(ink.rgb(HOVER)))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if confirm {
                                    app.change_shortcut(
                                        |keys| {
                                            *keys = Shortcuts::default();
                                            Ok(())
                                        },
                                        cx,
                                    );
                                } else {
                                    app.ask_reset_shortcuts(cx);
                                }
                            }))
                    }),
            )
    }

    pub(crate) fn shortcut_list(
        &self,
        page: &Preferences,
        editor: &Editor,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let visible = self.settings().shortcuts.filtered(&page.query);
        let (note, color) = if let Some(error) = &editor.error {
            (error.clone(), 0xffaaa0)
        } else if editor.confirm_reset {
            (
                tr!(
                    "将重置全部快捷键，包括未显示的操作。按 Esc 取消。",
                    "Reset all shortcuts, including hidden ones? Press Esc to cancel."
                )
                .into(),
                0xffaaa0,
            )
        } else if let Some(action) = editor.recording {
            (
                tr_fmt!(
                    "正在设置「{}」 · 请按下新快捷键，Esc 取消",
                    "Press a shortcut for “{}” or Esc to cancel.",
                    action.label()
                ),
                MINT,
            )
        } else {
            (
                tr!("点击当前快捷键进行修改。已绑定的按键优先于终端和 AI。", "Click a shortcut to edit it. Shortcuts take priority over terminal and AI input.").into(),
                MUTED,
            )
        };
        // On narrow pages place the default below the action to keep both controls visible.
        let compact = width < f32::from(self.settings().ui_extent(670.));
        let actions_width = f32::from(self.settings().ui_extent(124.));
        let key_width = if compact {
            actions_width
        } else {
            f32::from(self.settings().ui_extent(140.))
        };
        let stacked = compact && width < actions_width * 3. + 64.;
        let columns = || {
            row()
                .px(px(if compact { 8. } else { 12. }))
                .gap(px(if compact { 8. } else { 14. }))
                .flex_none()
        };
        let default_label = tr!("默认值", "Default");
        let label =
            |text: &'static str, width| div().w(px(width)).flex_none().text_center().child(text);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.shortcut_toolbar(page, editor, cx))
            .child(
                row()
                    .flex_none()
                    .min_h(px(46.))
                    .line_height(self.settings().ui_px(18.))
                    .text_size(self.settings().ui_px(13.))
                    .text_color(ink.rgb(color))
                    .child(div().flex_1().min_w_0().child(note)),
            )
            .child(
                columns()
                    .when(stacked, |s| s.hidden())
                    .h(px(32.))
                    .bg(ink.rgb(STRIP))
                    .rounded(px(5.))
                    .text_size(self.settings().ui_px(12.))
                    .text_color(ink.rgb(MUTED))
                    .child(div().flex_1().child(tr!("操作", "Action")))
                    .child(label(tr!("当前快捷键", "Current shortcut"), key_width))
                    .when(!compact, |s| s.child(label(default_label, key_width)))
                    .child(label(tr!("管理", "Manage"), actions_width)),
            )
            .child(
                div()
                    .id("shortcut-list")
                    .mr(px(-scrollbar::WIDTH))
                    .pr(px(scrollbar::WIDTH))
                    .flex_1()
                    .min_h_0()
                    .when(visible.is_empty(), |s| {
                        s.child(
                            div()
                                .py(px(28.))
                                .text_center()
                                .text_color(ink.rgb(MUTED))
                                .child(tr!(
                                    "没有匹配的快捷键或操作",
                                    "No matching shortcuts or actions"
                                )),
                        )
                    })
                    .children(visible.into_iter().map(|action| {
                        let binding = self.settings().shortcuts.key(action);
                        let default = action.default_key();
                        let recording = editor.recording == Some(action);
                        let custom = binding != default;
                        let default = if default.is_empty() { "—" } else { default };
                        let button = if recording {
                            tr!("请按键…", "Press a key…")
                        } else if binding.is_empty() {
                            tr!("未绑定", "Unbound")
                        } else {
                            binding
                        };
                        columns()
                            .when(stacked, |s| s.flex_wrap().py(px(8.)).justify_between())
                            .min_h(px(if compact { 54. } else { 44. }))
                            .border_b_1()
                            .border_color(ink.rgb(BORDER))
                            .when(recording, |s| s.bg(ink.rgb(0x20332f)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().w_full().child(action.label()))
                                    .when(compact, |s| {
                                        s.flex()
                                            .flex_col()
                                            .when(stacked, |s| s.flex_none().w_full())
                                            .line_height(self.settings().ui_px(18.))
                                            .child(
                                                div()
                                                    .text_size(self.settings().ui_px(12.))
                                                    .text_color(ink.rgb(MUTED))
                                                    .child(format!("{default_label}  {default}")),
                                            )
                                    }),
                            )
                            .child(
                                row()
                                    .id(("record", action as usize))
                                    .w(px(key_width))
                                    .min_h(px(28.))
                                    .justify_center()
                                    .flex_none()
                                    .cursor_pointer()
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(ink.rgb(if recording { MINT } else { BORDER }))
                                    .bg(ink.rgb(colors::BACKGROUND))
                                    .text_size(self.settings().ui_px(13.))
                                    .text_color(ink.rgb(if recording || custom {
                                        MINT
                                    } else if binding.is_empty() {
                                        QUIET
                                    } else {
                                        TEXT
                                    }))
                                    .hover(move |s| s.border_color(ink.rgb(MINT)))
                                    .child(div().text_center().min_w_0().child(button.to_owned()))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.toggle_recording(action, recording, cx);
                                    })),
                            )
                            .when(!compact, |s| {
                                s.child(
                                    label(default, key_width)
                                        .text_size(self.settings().ui_px(13.))
                                        .text_color(ink.rgb(MUTED)),
                                )
                            })
                            .child(self.shortcut_controls(action, cx))
                    }))
                    .map(|area| scrollbar::scrolled(ink, area))
                    .track(&editor.scroll),
            )
    }
}
