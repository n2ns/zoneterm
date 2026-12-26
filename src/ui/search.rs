use super::*;
use crate::{SessionId, history::Conversation, workspace::ssh::Prompt};
use gpui::ScrollHandle;
use zeroize::Zeroizing;

#[derive(PartialEq, Eq)]
pub(crate) enum Target {
    Tab(usize, Option<Agent>),
    Directory,
    History(Agent, SessionId),
}

#[derive(PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) target: Target,
    pub(crate) title: String,
    pub(crate) path: String,
    root: Option<String>,
    pub(crate) keywords: String,
}

impl Entry {
    pub(crate) fn session(tab: &Tab) -> Self {
        let title = tab.display_name();
        let kind = tab
            .agent
            .map_or(tr!("普通终端 shell", "terminal shell"), Agent::label);
        let command = tab.agent.map_or("", Agent::command);
        let host = root::host(&tab.directory).unwrap_or_default();
        let path = root::label(&root::join(&host, &tab.cwd));
        let keywords = format!("{title} {kind} {command} {} {path}", tab.directory).to_lowercase();
        Self {
            target: Target::Tab(tab.id, tab.agent),
            title,
            path,
            root: None,
            keywords,
        }
    }

    /// The folder at a workspace root.
    pub(crate) fn directory(path: &str) -> Self {
        Self {
            target: Target::Directory,
            title: root::path(path)
                .rsplit('/')
                .find(|s| !s.is_empty())
                .unwrap_or("/")
                .to_owned(),
            path: path.to_owned(),
            root: None,
            keywords: format!("{path} {}", root::label(path)).to_lowercase(),
        }
    }

    pub(crate) fn conversation(item: &Conversation) -> Self {
        let Conversation {
            agent,
            id,
            title,
            directory,
            root,
            auto_approve: _,
        } = item;
        Self {
            target: Target::History(*agent, id.clone()),
            title: title.clone(),
            path: directory.clone(),
            root: root.clone(),
            keywords: format!(
                "{title} {directory} {} {} {} {id}",
                item.project_root(),
                agent.label(),
                agent.command()
            )
            .to_lowercase(),
        }
    }

    fn group(&self) -> &str {
        self.root.as_deref().unwrap_or(&self.path)
    }
}

#[derive(Default)]
pub(crate) struct Search {
    pub(crate) history: bool,
    pub(crate) entries: Vec<Entry>,
    pub(crate) visible: Vec<usize>,
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) scroll: ScrollHandle,
}

impl Search {
    pub(crate) fn history(items: &[Conversation], current: &str) -> Self {
        let mut entries: Vec<_> = items.iter().map(Entry::conversation).collect();
        // Show the current project first and preserve newest-first order within each project.
        entries.sort_by(|a, b| {
            (a.group() != current, a.group()).cmp(&(b.group() != current, b.group()))
        });
        Self {
            history: true,
            entries,
            ..Default::default()
        }
    }

    pub(crate) fn group_start(&self, pos: usize) -> bool {
        self.history
            && (pos == 0
                || self.entries[self.visible[pos - 1]].group()
                    != self.entries[self.visible[pos]].group())
    }

    pub(crate) fn filter(&mut self) {
        self.refilter(None);
    }

    pub(crate) fn update_entry(&mut self, index: usize, entry: Entry) -> bool {
        if self.entries[index] == entry {
            return false;
        }
        self.entries[index] = entry;
        let selected = self.visible.get(self.selected).copied();
        self.refilter(selected);
        true
    }

    pub(crate) fn refilter(&mut self, selected: Option<usize>) {
        let query = self.query.to_lowercase();
        self.visible.clear();
        self.visible
            .extend(self.entries.iter().enumerate().filter_map(|(i, e)| {
                query
                    .split_whitespace()
                    .all(|part| e.keywords.contains(part))
                    .then_some(i)
            }));
        if let Some(index) = selected.and_then(|id| self.visible.iter().position(|&i| i == id)) {
            self.selected = index;
            self.scroll.scroll_to_item(index);
        } else {
            self.selected = 0;
            self.scroll.set_offset(Default::default());
        }
    }
}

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
        let view = cx.entity();
        let composed = self.composed();
        let (marked, caret) =
            crate::workspace::input::marked_text(&composed, self.text().marked_selection.end);
        let (before, after) = marked.split_at(caret);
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
                        view.update(cx, |app, _| app.set_caret(bounds));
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
            .h(px(44.))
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
                            .h(self.settings().ui_extent(44.))
                            .w_full()
                            .px(px(10.))
                            .gap(px(10.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .when(selected, |s| s.bg(ink.rgb(0x20332f)))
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
                                            .line_height(self.settings().ui_px(19.))
                                            .text_color(ink.rgb(if selected { MINT } else { TEXT }))
                                            .child(entry.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_ellipsis_start()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_color(ink.rgb(MUTED))
                                            .text_size(self.settings().ui_px(12.))
                                            .line_height(self.settings().ui_px(16.))
                                            .child(detail),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(ink.rgb(MUTED))
                                    .text_size(self.settings().ui_px(12.))
                                    .child(kind),
                            )
                            .on_click(cx.listener(move |this, _, win, cx| {
                                this.finish_search(Some(i), win, cx)
                            }));
                        // The group header and first result share a scroll item so
                        // keyboard indices always point to selectable entries.
                        if search.group_start(position) {
                            let header = row()
                                .h(px(30.))
                                .px(px(10.))
                                .gap(px(8.))
                                .text_size(self.settings().ui_px(12.))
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
            .bg(gpui::rgba(0x06080e55))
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
                    .bg(ink.rgb(0x202125))
                    .text_color(ink.rgb(TEXT))
                    .rounded(px(10.))
                    .shadow_lg()
                    .border_1()
                    .border_color(ink.rgb(0x393a40))
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .child(field)
                    .child(div().p(px(6.)).child(list)),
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

#[test]
pub(crate) fn history_grouping_survives_multi_term_filtering() {
    let item = |i, agent, path: &str, title: &str| Conversation {
        agent,
        id: SessionId::parse(agent, &uuid::Uuid::from_u128(i).to_string()).unwrap(),
        title: title.into(),
        directory: path.into(),
        root: None,
        auto_approve: false,
    };
    let mut records = [
        item(1, Agent::Codex, "/a", "设置"),
        item(2, Agent::Pi, "/z", "编辑"),
        item(3, Agent::Antigravity, "/z", "设置"),
    ];
    records[2].root = Some("/z".into());
    records[2].directory = "/tmp".into();
    let mut search = Search::history(&records, "/z");
    search.filter();
    assert_eq!(search.entries[0].title, "编辑");
    assert!(search.group_start(0));
    assert!(!search.group_start(1));
    assert_eq!(search.entries[1].path, "/tmp");
    assert!(search.group_start(2));
    search.query = "AGY /z 设置".into();
    search.filter();
    assert_eq!(search.visible, [1]);
    assert!(search.group_start(0));
    assert!(matches!(
        &search.entries[1].target,
        Target::History(Agent::Antigravity, id) if id == &records[2].id
    ));
}

#[test]
fn updated_results_keep_the_selected_destination_when_matches_shift() {
    let mut search = Search {
        entries: vec![Entry::directory("/tmp"), Entry::directory("/app/two")],
        query: "app".into(),
        ..Default::default()
    };
    search.filter();
    assert_eq!(search.visible, [1]);
    assert!(search.update_entry(0, Entry::directory("/app/one")));
    assert_eq!(search.visible, [0, 1]);
    assert_eq!(search.selected, 1);
    assert!(!search.update_entry(0, Entry::directory("/app/one")));
    assert!(search.update_entry(1, Entry::directory("/other")));
    assert_eq!(search.visible, [0]);
    assert_eq!(search.selected, 0);
}

#[test]
pub(crate) fn filter_matches_multiple_terms_and_resets_selection() {
    let mut search = Search {
        entries: vec![
            Entry::directory("/tmp/one"),
            Entry::directory("/work/测试项目"),
        ],
        selected: 1,
        query: "测试 WORK".into(),
        ..Default::default()
    };
    search.filter();
    assert_eq!(search.visible, [1]);
    assert_eq!(search.selected, 0);
    search.query.clear();
    search.filter();
    assert_eq!(search.visible, [0, 1]);
}

#[test]
fn the_top_folder_of_a_host_is_named_by_its_path() {
    for (root, title) in [("ssh:dev:/", "/"), ("ssh:dev:/srv/app", "app"), ("/", "/")] {
        assert_eq!(Entry::directory(root).title, title);
    }
}
