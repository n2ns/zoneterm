//! What the search box and the AI history list, and how a query filters them.
use crate::{Agent, SessionId, Tab, history::Conversation, root};
use gpui::ScrollHandle;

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

    pub(crate) fn group(&self) -> &str {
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

#[test]
fn history_grouping_survives_multi_term_filtering() {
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
fn filter_matches_multiple_terms_and_resets_selection() {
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
