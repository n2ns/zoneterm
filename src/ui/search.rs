use super::*;
use crate::workspace::search::entries::Target;
use crate::workspace::ssh::Prompt;
use zeroize::Zeroizing;

impl Workspace {
    /// The input method's composition as text fields show it. It may be part of a password.
    pub(super) fn composed(&self) -> Zeroizing<String> {
        match &self.overlays().prompt {
            Some(prompt) => prompt.shown(&self.text().marked),
            None => self.text().marked.clone().into(),
        }
    }

    pub(super) fn query_field(
        &self,
        query: &str,
        hint: &'static str,
        ink: Ink,
        cx: &Context<Self>,
    ) -> Div {
        self.text_field(query, hint, false, ink, cx)
    }

    /// A one-line field with the caret at the end. The next input replaces a `selected` text.
    pub(super) fn text_field(
        &self,
        query: &str,
        hint: &'static str,
        selected: bool,
        ink: Ink,
        cx: &Context<Self>,
    ) -> Div {
        let view = cx.entity();
        let composed = self.composed();
        let (marked, caret) =
            crate::workspace::input::marked_text(&composed, self.text().marked_selection.end);
        let (before, after) = marked.split_at(caret);
        let (query, selected) = if selected && !marked.is_empty() {
            ("", false)
        } else {
            (query, selected)
        };
        // GPUI copies the text that it draws and does not erase it. An answer that a login
        // shows, such as a one-time code, is drawn by character, so no copy holds all of it.
        let apart = self.overlays().prompt.as_ref().is_some_and(Prompt::echoes);
        let pieces = |a: &str, b: &str| -> Vec<String> {
            if apart {
                a.chars().chain(b.chars()).map(String::from).collect()
            } else {
                vec![format!("{a}{b}")]
            }
        };
        row()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(
                div()
                    .min_w_0()
                    .text_ellipsis_start()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .when(selected, |s| s.bg(ink.drop_fill(0x50)))
                    .when(apart, |s| s.flex().justify_end())
                    .children(pieces(query, before)),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, win, cx| {
                        let app = view.read(cx);
                        let overlays = app.overlays();
                        if overlays.pending_close.is_some() && overlays.prompt.is_none() {
                            return;
                        }
                        win.handle_input(
                            app.focus(),
                            ElementInputHandler::new(bounds, view.clone()),
                            cx,
                        );
                        view.update(cx, |app, _| app.set_caret(bounds, win));
                        win.paint_quad(gpui::fill(bounds, ink.rgb(MINT)));
                    },
                )
                .w(px(1.))
                .h(self.settings().ui_px(18.))
                .flex_none(),
            )
            .when(!after.is_empty(), |s| s.children(pieces(after, "")))
            .when(query.is_empty() && marked.is_empty(), |s| {
                s.child(div().text_color(ink.rgb(QUIET)).ml(px(5.)).child(hint))
            })
    }

    pub(crate) fn search_popup(&self, win: &Window, cx: &Context<Self>) -> Div {
        let Some(search) = &self.overlays().search else {
            return div();
        };
        let ink = self.ink();
        let density = self.density();
        let hint = if search.history {
            tr!(
                "搜索 AI 历史 · 名称、目录或 AI",
                "Search AI history by name, folder, or agent"
            )
        } else {
            tr!(
                "搜索终端、AI 或目录",
                "Search terminals, AI agents, or folders"
            )
        };
        let field = row()
            .h(px(density.search_field))
            .px(px(14.))
            .flex_none()
            .gap(px(10.))
            .border_b_1()
            .border_color(ink.rgb(BORDER))
            .child(ink.glyph("search", 17., MINT))
            .child(self.query_field(&search.query, hint, ink, cx))
            .child(
                ink.tool(0, "close", tr!("关闭搜索", "Close search"))
                    .on_click(cx.listener(|this, _, win, cx| this.finish_search(None, win, cx))),
            );
        let list = div()
            .id("search-list")
            .max_h(px(
                (f32::from(win.viewport_size().height) - 140.).clamp(44., 360.)
            ))
            .when(search.visible.is_empty(), |s| {
                s.child(div().p_3().text_color(ink.rgb(MUTED)).child(
                    if search.history && search.entries.is_empty() {
                        tr!("暂无可恢复的 AI 会话", "No AI sessions to resume")
                    } else if search.history {
                        tr!("没有匹配的 AI 会话", "No matching AI sessions")
                    } else {
                        tr!("没有匹配的终端或目录", "No matching terminals or folders")
                    },
                ))
            })
            .children(
                search
                    .visible
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(position, i)| {
                        let entry = &search.entries[i];
                        let selected = search.selected == position;
                        let (icon, kind, detail) = match entry.target {
                            Target::Tab(_, agent) => (
                                ink.session_icon(agent),
                                agent.map_or(tr!("普通终端", "Shell"), Agent::label),
                                entry.path.clone(),
                            ),
                            Target::Directory => (
                                ink.glyph("folder", 16., MUTED).into_any_element(),
                                tr!("新建终端", "New Terminal"),
                                root::label(&entry.path),
                            ),
                            Target::History(agent, ref id) => (
                                ink.session_icon(Some(agent)),
                                agent.label(),
                                history_detail(&entry.path, id.as_str()),
                            ),
                        };
                        let item = row()
                            .id(("search-result", i))
                            .h(self.settings().ui_extent(density.search_result))
                            .w_full()
                            .px(px(10.))
                            .gap(px(10.))
                            .rounded(density.corner(style::corner::ROW))
                            .cursor_pointer()
                            .when(selected, |s| s.bg(ink.rgb(SELECTED)))
                            .when(!selected, |s| s.hover(move |s| s.bg(ink.rgb(HOVER))))
                            .child(icon)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .truncate()
                                            .line_height(
                                                self.settings().ui_px(density.search_lines.0),
                                            )
                                            .text_color(ink.rgb(if selected { MINT } else { TEXT }))
                                            .child(entry.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_ellipsis_start()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_color(ink.rgb(MUTED))
                                            .text_size(self.settings().ui_px(style::text::SMALL))
                                            .line_height(
                                                self.settings().ui_px(density.search_lines.1),
                                            )
                                            .child(detail),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(ink.rgb(MUTED))
                                    .text_size(self.settings().ui_px(style::text::SMALL))
                                    .child(kind),
                            )
                            .on_click(cx.listener(move |this, _, win, cx| {
                                this.finish_search(Some(i), win, cx)
                            }));
                        // The group header and first result share a scroll item so
                        // keyboard indices always point to selectable entries.
                        if search.group_start(position) {
                            let header = if position > 0 {
                                density.line_above(row(), ink)
                            } else {
                                row()
                            }
                            .h(density.menu_row(px(style::menu::GROUP), self.settings()))
                            .px(px(10.))
                            .gap(px(8.))
                            .text_size(self.settings().ui_px(style::text::SMALL))
                            .text_color(ink.rgb(MUTED))
                            .child(ink.glyph("folder", 15., MUTED))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .text_ellipsis_start()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(entry.group().to_owned()),
                            );
                            div().child(header).child(item).into_any_element()
                        } else {
                            item.into_any_element()
                        }
                    }),
            )
            .map(|area| scrollbar::scrolled(ink, area))
            .track(&search.scroll);
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(style::SEARCH_BACKDROP))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(TITLE + 6.))
            .on_any_mouse_down(cx.listener(|this, _, win, cx| {
                cx.stop_propagation();
                this.finish_search(None, win, cx);
            }))
            .child(
                div()
                    .w(self
                        .settings()
                        .ui_extent(568.)
                        .min(win.viewport_size().width - px(24.)))
                    .bg(ink.rgb(POPUP_BG))
                    .text_color(ink.rgb(TEXT))
                    .rounded(px(style::corner::POPUP))
                    .shadow_lg()
                    .border_1()
                    .border_color(ink.rgb(POPUP_BORDER))
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .child(field)
                    .child(div().p(density.popup_padding(6.)).child(list)),
            )
            .child(dialogs::press_guard(cx))
    }
}

fn history_detail(path: &str, id: &str) -> String {
    let start = id.ceil_char_boundary(id.len().saturating_sub(8));
    let prefix = if start == 0 { "" } else { "…" };
    format!("{path} · {prefix}{}", &id[start..])
}

#[test]
fn history_detail_uses_the_id_suffix_without_numeric_conversion() {
    assert_eq!(history_detail("/work", "abc_12"), "/work · abc_12");
    assert_eq!(
        history_detail("/work", "agent-00id0123"),
        "/work · …00id0123"
    );
}
