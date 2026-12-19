//! Visible entries in preorder. Collapsing a directory discards its descendants.

use crate::dirs::Entry;

pub(crate) struct Tree {
    pub(crate) rows: Vec<Node>,
}

pub(crate) struct Node {
    pub(crate) path: String,
    pub(crate) is_dir: bool,
    pub(crate) depth: usize,
    pub(crate) expanded: bool,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
}

impl Node {
    fn new(path: String, depth: usize, is_dir: bool) -> Self {
        Self {
            path,
            is_dir,
            depth,
            expanded: false,
            loading: false,
            error: None,
        }
    }

    pub(crate) fn label(&self) -> &str {
        if self.depth == 0 {
            &self.path
        } else {
            self.path.rsplit('/').next().unwrap_or(&self.path)
        }
    }
}

impl Tree {
    pub(crate) fn new(root: String) -> Self {
        Self {
            rows: vec![Node::new(root, 0, true)],
        }
    }

    /// Keep the root listing, including a pending read of the root itself.
    pub(crate) fn collapse_all(&mut self) {
        self.rows.retain_mut(|node| {
            if node.depth == 1 {
                node.expanded = false;
                node.loading = false;
                node.error = None;
            }
            node.depth <= 1
        });
    }

    /// Return the directory to read only when expanding a row.
    pub(crate) fn toggle(&mut self, index: usize) -> Option<String> {
        let node = self.rows.get_mut(index).filter(|n| n.is_dir)?;
        node.error = None;
        node.expanded = !node.expanded;
        node.loading = node.expanded;
        if node.expanded {
            return Some(node.path.clone());
        }
        let depth = node.depth;
        let start = index + 1;
        let count = self.rows[start..]
            .iter()
            .take_while(|n| n.depth > depth)
            .count();
        self.rows.drain(start..start + count);
        None
    }

    pub(crate) fn finish(
        &mut self,
        path: &str,
        result: Result<Vec<Entry>, String>,
        show_hidden: bool,
    ) {
        // Other branches may have inserted or removed rows since the read began.
        let Some(index) = self.rows.iter().position(|n| n.loading && n.path == path) else {
            return;
        };
        let node = &mut self.rows[index];
        node.loading = false;
        let entries = match result {
            Ok(entries) => entries,
            Err(message) => {
                node.expanded = false;
                node.error = Some(message);
                return;
            }
        };
        let depth = node.depth + 1;
        let parent = path.trim_end_matches('/');
        let children = entries
            .into_iter()
            .filter(|entry| show_hidden || !entry.name.starts_with('.'))
            .map(|entry| Node::new(format!("{parent}/{}", entry.name), depth, entry.is_dir));
        self.rows.splice(index + 1..index + 1, children);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> Entry {
        Entry {
            name: name.into(),
            is_dir: true,
        }
    }

    fn file(name: &str) -> Entry {
        Entry {
            name: name.into(),
            is_dir: false,
        }
    }

    #[test]
    fn files_are_leaves_and_share_the_hidden_filter() {
        let mut tree = Tree::new("/root".into());
        for hidden in [false, true] {
            tree.toggle(0);
            tree.finish(
                "/root",
                Ok(vec![dir(".git"), file(".env"), file("README.md")]),
                hidden,
            );
            assert_eq!(tree.rows.len(), if hidden { 4 } else { 2 });
            let index = tree.rows.len() - 1;
            assert_eq!(tree.rows[index].path, "/root/README.md");
            assert_eq!(tree.toggle(index), None);
            assert!(!tree.rows[index].expanded && !tree.rows[index].loading);
            tree.toggle(0);
        }
    }

    #[test]
    fn collapse_all_keeps_the_root_listing_and_rejects_pending_branch_reads() {
        let mut tree = Tree::new("/".into());
        tree.toggle(0);
        tree.collapse_all();
        assert!(tree.rows[0].loading);
        tree.finish(
            "/",
            Ok(vec![dir("a"), dir("b"), dir("c"), file("README.md")]),
            false,
        );
        tree.toggle(3);
        tree.finish("/c", Err("denied".into()), false);
        tree.toggle(2);
        tree.toggle(1);
        tree.finish("/a", Ok(vec![dir("src"), file("Cargo.toml")]), false);
        tree.collapse_all();
        tree.finish("/b", Ok(vec![file("late")]), false);
        assert!(tree.rows[0].expanded);
        assert!(
            tree.rows[1..]
                .iter()
                .all(|n| !n.loading && !n.expanded && n.error.is_none())
        );
        assert_eq!(
            tree.rows.iter().map(Node::label).collect::<Vec<_>>(),
            ["/", "a", "b", "c", "README.md"]
        );
        assert_eq!(tree.toggle(2).as_deref(), Some("/b"));
    }

    #[test]
    fn collapsing_removes_only_descendants_and_ignores_late_reads() {
        let mut tree = Tree::new("/".into());
        assert_eq!(tree.toggle(0).as_deref(), Some("/"));
        tree.finish("/", Ok(vec![dir("a"), dir(".hidden"), dir("b")]), false);
        assert_eq!(tree.rows.len(), 3);
        assert_eq!(tree.toggle(2).as_deref(), Some("/b"));
        tree.toggle(1);
        tree.finish("/a", Ok(vec![dir("child")]), false);
        tree.finish("/b", Ok(vec![dir(".visible")]), true);
        assert_eq!(tree.toggle(2).as_deref(), Some("/a/child"));
        assert_eq!(tree.toggle(1), None);
        tree.finish("/a/child", Ok(vec![dir("late")]), false);
        assert_eq!(tree.rows.len(), 4);
        assert_eq!(tree.rows[3].path, "/b/.visible");
        assert_eq!(tree.rows[3].depth, 2);
        tree.toggle(0);
        tree.toggle(0);
        tree.toggle(0);
        tree.finish("/", Err("late".into()), false);
        assert_eq!(tree.rows.len(), 1);
        assert!(tree.rows[0].error.is_none());
    }

    #[test]
    fn failed_read_can_be_retried_and_labels_preserve_linux_names() {
        let path = "/home/user";
        let mut tree = Tree::new(path.into());
        assert_eq!(tree.rows[0].label(), path);
        tree.toggle(0);
        tree.finish(path, Err("denied".into()), false);
        assert_eq!(tree.rows[0].error.as_deref(), Some("denied"));
        assert_eq!(tree.toggle(0).as_deref(), Some(path));
        assert!(tree.rows[0].error.is_none());
        tree.finish(path, Ok(vec![dir("项目 2"), dir("项目 10")]), false);
        assert_eq!(tree.rows[1].label(), "项目 2");
        assert_eq!(tree.rows[2].label(), "项目 10");
    }
}
