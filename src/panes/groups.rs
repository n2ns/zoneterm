// Tab IDs survive a move. Each ID belongs to exactly one pane, whose selected
// tab is the only one with a live terminal surface.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Groups {
    tabs: Vec<Vec<usize>>,
    selected: Vec<usize>,
}

#[derive(Clone, Copy, Debug)]
pub enum Destination {
    Split { target: usize, before: bool },
    Merge { target: usize, slot: usize },
}

impl std::ops::Deref for Groups {
    type Target = [usize];
    fn deref(&self) -> &[usize] {
        &self.selected
    }
}

impl Groups {
    // Validate the entire layout before creating PTYs. Each terminal must appear in exactly one pane.
    pub fn rebind(&mut self, ids: &std::collections::HashMap<usize, usize>) -> bool {
        if self.tabs.len() != self.selected.len() {
            return false;
        }
        let mut seen = std::collections::HashSet::new();
        for (tabs, selected) in self.tabs.iter_mut().zip(&mut self.selected) {
            if !tabs.contains(selected) {
                return false;
            }
            for id in tabs {
                let Some(&new) = ids.get(id) else {
                    return false;
                };
                if !seen.insert(new) {
                    return false;
                }
                *id = new;
            }
            *selected = ids[selected];
        }
        seen.len() == ids.len()
    }

    pub fn index(&self, id: usize) -> Option<usize> {
        self.tabs.iter().position(|group| group.contains(&id))
    }

    pub fn members(&self, id: usize) -> &[usize] {
        self.index(id).map_or(&[], |i| &self.tabs[i])
    }

    pub fn select(
        &mut self,
        id: usize,
        current: Option<usize>,
        new_slot: impl FnOnce(&[usize]) -> usize,
    ) {
        if let Some(i) = self.index(id) {
            self.selected[i] = id;
        } else if let Some(i) = current.and_then(|c| self.index(c)) {
            let group = &mut self.tabs[i];
            group.insert(new_slot(group), id);
            self.selected[i] = id;
        } else {
            self.tabs.push(vec![id]);
            self.selected.push(id);
        }
    }

    pub fn remove(&mut self, id: usize) -> Option<usize> {
        let i = self.index(id)?;
        let tabs = &mut self.tabs[i];
        let slot = tabs.iter().position(|&t| t == id)?;
        tabs.remove(slot);
        if tabs.is_empty() {
            self.tabs.remove(i);
            self.selected.remove(i);
        } else if self.selected[i] == id {
            self.selected[i] = tabs[slot.min(tabs.len() - 1)];
        }
        self.selected
            .get(i)
            .or_else(|| self.selected.last())
            .copied()
    }

    pub(super) fn reorder(&mut self, order: &[usize]) {
        self.selected = order.iter().map(|&i| self.selected[i]).collect();
        self.tabs = order
            .iter()
            .map(|&i| std::mem::take(&mut self.tabs[i]))
            .collect();
    }

    pub(super) fn collapse(&mut self, from: usize, to: usize) -> usize {
        let group = self.tabs.remove(from);
        self.selected.remove(from);
        let target = to - usize::from(from < to);
        self.tabs[target].extend(group);
        self.selected[target]
    }

    pub(super) fn insert_pane(&mut self, index: usize, id: usize) {
        self.tabs.insert(index, vec![id]);
        self.selected.insert(index, id);
    }

    // Both the preview and actual drop use the same plan. Resolve the target
    // before removing the source, which may also be the selected tab there.
    pub fn plan(&self, id: usize, dest: Destination) -> Option<Self> {
        let mut result = self.clone();
        let target = match dest {
            Destination::Split { target, .. } | Destination::Merge { target, .. } => target,
        };
        let mut to = self.index(target)?;
        if let Some(from) = self.index(id) {
            if self.tabs[from].len() == 1 {
                if from == to {
                    return None;
                }
                if from < to {
                    to -= 1;
                }
            }
            result.remove(id);
        }
        match dest {
            Destination::Merge { slot, .. } => {
                let group = &mut result.tabs[to];
                group.insert(slot.min(group.len()), id);
                result.selected[to] = id;
            }
            Destination::Split { before, .. } => {
                let i = to + usize::from(!before);
                result.insert_pane(i, id);
            }
        }
        (result != *self).then_some(result)
    }

    pub fn sort_pins(&mut self, pinned: &std::collections::HashSet<usize>) {
        for tabs in &mut self.tabs {
            tabs.sort_by_key(|id| !pinned.contains(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Destination::*, Groups};

    #[test]
    fn inserts_new_tab_at_requested_slot_in_current_pane_only() {
        let mut panes = Groups {
            tabs: vec![vec![1, 3], vec![4]],
            selected: vec![3, 4],
        };
        panes.select(5, Some(3), |members| {
            assert_eq!(members, [1, 3]);
            1
        });
        assert_eq!(panes.members(5), [1, 5, 3]);
        assert_eq!(panes.members(4), [4]);
        assert_eq!(&*panes, [5, 4]);
    }

    #[test]
    fn split_merge_and_switch_preserve_independent_selections() {
        let mut panes = Groups::default();
        panes.select(1, None, <[usize]>::len);
        panes.select(2, Some(1), <[usize]>::len);
        panes = panes
            .plan(
                2,
                Split {
                    target: 2,
                    before: false,
                },
            )
            .unwrap();
        panes.select(3, Some(2), <[usize]>::len);
        panes.select(1, Some(3), |_| panic!("existing tab must not be inserted"));
        assert_eq!(&*panes, [1, 3]);
        panes = panes.plan(3, Merge { target: 1, slot: 0 }).unwrap();
        assert_eq!(&*panes, [3, 2]);
        assert_eq!(panes.members(1), [3, 1]);
        panes = panes.plan(1, Merge { target: 3, slot: 0 }).unwrap();
        assert_eq!(panes.members(3), [1, 3]);
        assert_eq!(panes.remove(1), Some(3));
        assert_eq!(panes.remove(2), Some(3));
        assert!(
            panes
                .plan(
                    3,
                    Split {
                        target: 3,
                        before: true
                    }
                )
                .is_none()
        );
    }
    #[test]
    fn moving_last_tab_removes_empty_pane() {
        let mut panes = Groups::default();
        panes.select(1, None, <[usize]>::len);
        panes = panes
            .plan(
                2,
                Split {
                    target: 1,
                    before: true,
                },
            )
            .unwrap();
        panes = panes.plan(2, Merge { target: 1, slot: 1 }).unwrap();
        assert_eq!(&*panes, [2]);
        assert_eq!(panes.members(2), [1, 2]);
        assert_eq!(panes.remove(2), Some(1));
        assert_eq!(panes.remove(1), None);
        assert!(panes.is_empty());
    }
}
