//! The pane model: which terminals each pane holds (`Groups`) and how the panes are
//! arranged on screen (`PaneLayout`). `Panes` keeps the two consistent: every change
//! to the number of panes also updates the layout's splits and zoom.

mod groups;
mod layout;

use std::collections::HashSet;
use std::ops::Deref;

pub use groups::{Destination, Groups};
pub use layout::{
    Area, Arrangement, Direction, Divider, DividerId, MIN_HEIGHT, MIN_WIDTH, PaneLayout,
};

#[derive(Default)]
pub struct Panes {
    groups: Groups,
    layout: PaneLayout,
}

/// The selected terminal of each pane, in pane order.
impl Deref for Panes {
    type Target = [usize];
    fn deref(&self) -> &[usize] {
        &self.groups
    }
}

impl Panes {
    pub fn new(groups: Groups, layout: PaneLayout) -> Self {
        Self { groups, layout }
    }

    pub fn groups(&self) -> &Groups {
        &self.groups
    }

    pub fn layout(&self) -> &PaneLayout {
        &self.layout
    }

    /// Local splits store siblings together. A grid consumes panes in reading order.
    pub fn arrange(&mut self, mode: Arrangement, area: Area) {
        let count = self.len();
        if mode == Arrangement::Grid && self.layout.outer_count(count) < count {
            let mut order: Vec<_> = (0..count).collect();
            let rects: Vec<_> = (0..count)
                .map(|i| self.layout.area(i, count, area.width, area.height))
                .collect();
            order.sort_by_key(|&i| rects[i].top as usize);
            // A row shares a vertical interval even when adjacent columns
            // have independently resized dividers.
            let mut rest = order.as_mut_slice();
            while let Some(&first) = rest.first() {
                let mut bottom = rects[first].top + rects[first].height;
                let mut end = 1;
                while end < rest.len() && rects[rest[end]].top < bottom {
                    let rect = rects[rest[end]];
                    bottom = bottom.min(rect.top + rect.height);
                    end += 1;
                }
                rest[..end].sort_by_key(|&i| rects[i].left as usize);
                rest = &mut rest[end..];
            }
            self.groups.reorder(&order);
        }
        self.layout.arrange(mode);
    }

    /// Geometry edits that keep the number of panes: zoom and dividers.
    pub fn layout_mut(&mut self) -> &mut PaneLayout {
        &mut self.layout
    }

    /// The panes on screen: only the zoomed one, or all of them.
    pub fn visible(&self) -> &[usize] {
        self.layout.visible(&self.groups)
    }

    /// Whether the pane that holds `id` is zoomed.
    pub fn zooms(&self, id: usize) -> bool {
        let pane = self.groups.index(id);
        pane.is_some() && self.layout.zoomed().and_then(|z| self.groups.index(z)) == pane
    }

    /// The pane that holds `id`.
    pub fn index(&self, id: usize) -> Option<usize> {
        self.groups.index(id)
    }

    /// The terminals in the pane that holds `id`, in tab order.
    pub fn members(&self, id: usize) -> &[usize] {
        self.groups.members(id)
    }

    /// Put a new terminal or one of the cell's existing tabs in the second half.
    pub fn split_cell(&mut self, id: usize, target: usize, down: bool) {
        let Some(index) = self.index(target) else {
            return;
        };
        if let Some(from) = self.index(id) {
            if from != index || self.members(id).len() < 2 {
                return;
            }
            self.groups.remove(id);
        }
        self.layout.split_cell(index, self.len(), down);
        self.groups.insert_pane(index + 1, id);
    }

    /// Select `id` in its pane. A terminal in no pane joins the pane of `current` at the
    /// slot `new_slot` picks, or opens a new pane. Selecting leaves another pane's zoom.
    pub fn select(
        &mut self,
        id: usize,
        current: Option<usize>,
        new_slot: impl FnOnce(&[usize]) -> usize,
    ) {
        let zoomed = self.layout.zoomed().and_then(|z| self.groups.index(z));
        self.groups.select(id, current, new_slot);
        if zoomed.is_some() && zoomed == self.groups.index(id) {
            self.layout.zoom_to(id);
        } else {
            self.layout.activate(id);
        }
    }

    /// The panes after moving `id` to `dest`, without applying it. Drop previews and
    /// drops share this plan.
    pub fn plan(&self, id: usize, dest: Destination) -> Option<Self> {
        let groups = self.groups.plan(id, dest)?;
        let mut layout = self.layout.clone();
        let old = self.len();
        if groups.len() < old {
            layout.remove_cell(self.index(id)?, old);
        } else if groups.len() > old && layout.outer_count(old) < old {
            let Destination::Split { target, .. } = dest else {
                return None;
            };
            layout.split_cell(self.index(target)?, old, layout.mode() == Arrangement::Rows);
        } else {
            layout.columns_changed(old, groups.len());
        }
        Some(Self::new(groups, layout))
    }

    /// Move `id` to `dest`. Returns false when the move changes nothing.
    pub fn relocate(&mut self, id: usize, dest: Destination, pinned: &HashSet<usize>) -> bool {
        let Some(mut next) = self.plan(id, dest) else {
            return false;
        };
        next.sort_pins(pinned);
        *self = next;
        true
    }

    /// Merge the pane of `id` into its neighbour. Returns the neighbour's selection.
    pub fn collapse(&mut self, id: usize, area: Area, pinned: &HashSet<usize>) -> Option<usize> {
        use Direction::*;
        let old = self.groups.len();
        let index = self.index(id)?;
        // Keep the next/previous pane preference, but only among edge neighbours
        // in the layout before removal. A grid row can end at a diagonal.
        let target = [Left, Right, Up, Down]
            .into_iter()
            .filter_map(|dir| self.layout.neighbor(index, old, area, dir))
            .min_by_key(|&i| (i.abs_diff(index), i < index))?;
        let next = self.groups.collapse(index, target);
        self.layout.remove_cell(index, old);
        self.groups.sort_pins(pinned);
        Some(next)
    }

    /// Remove a closed terminal. Returns the terminal to select next, if any.
    pub fn remove(&mut self, id: usize) -> Option<usize> {
        let old = self.groups.len();
        let index = self.index(id)?;
        let next = self.groups.remove(id);
        if old != self.groups.len() {
            if let Some(sibling) = self.layout.remove_cell(index, old) {
                return self.groups.get(sibling).copied();
            }
        } else if self.layout.zoomed() == Some(id)
            && let Some(next) = next
        {
            // The zoomed pane stays zoomed on the tab it shows next.
            self.layout.zoom_to(next);
        }
        next
    }

    /// Keep pinned terminals first in every pane.
    pub fn sort_pins(&mut self, pinned: &HashSet<usize>) {
        self.groups.sort_pins(pinned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two_panes() -> Panes {
        let mut panes = Panes::default();
        panes.select(1, None, |_| 0);
        assert!(panes.relocate(
            2,
            Destination::Split {
                target: 1,
                before: false
            },
            &HashSet::new()
        ));
        panes
    }

    #[test]
    fn grid_preserves_the_positions_and_tabs_of_locally_split_columns() {
        let mut panes = two_panes();
        panes.split_cell(3, 1, true);
        panes.split_cell(4, 2, true);
        // The left divider sits one pixel below the right one.
        let divider = panes
            .layout()
            .dividers(4, 801., 481.)
            .find(|d| d.horizontal)
            .unwrap();
        panes.layout_mut().drag_divider(divider, divider.edge + 1.);
        panes.select(5, Some(3), |_| 1);
        panes.layout_mut().toggle_zoom(5);
        assert_eq!(&panes[..], &[1, 5, 2, 4]);
        panes.arrange(
            Arrangement::Grid,
            Area {
                left: 0.,
                top: 0.,
                width: 801.,
                height: 481.,
            },
        );
        assert_eq!(panes.visible(), &[1, 2, 5, 4]);
        assert_eq!(panes.members(5), &[3, 5]);
        assert_eq!(panes.layout().outer_count(4), 4);
        assert_eq!(panes.layout().mode(), Arrangement::Grid);
    }

    #[test]
    fn directional_splits_land_next_to_the_source() {
        fn check(mode: Arrangement, count: usize, id: usize, down: bool) {
            let mut panes = Panes::default();
            panes.layout_mut().arrange(mode);
            for tab in 1..=count {
                panes.select(tab, None, |_| 0);
            }
            let original = (0..count)
                .map(|i| panes.layout().area(i, count, 1200., 900.))
                .collect::<Vec<_>>();
            panes.split_cell(count + 1, id, down);
            let area = |tab| {
                panes
                    .layout()
                    .area(panes.index(tab).unwrap(), panes.len(), 1200., 900.)
            };
            for other in 1..=count {
                if other != id {
                    assert_eq!(area(other), original[other - 1]);
                }
            }
            let source = area(id);
            let new = area(count + 1);
            if down {
                assert_eq!(source.top + source.height, new.top);
                assert_eq!((source.left, source.width), (new.left, new.width));
            } else {
                assert_eq!(source.left + source.width, new.left);
                assert_eq!((source.top, source.height), (new.top, new.height));
            }
            panes.remove(count + 1);
            for (i, expected) in original.into_iter().enumerate() {
                assert_eq!(panes.layout().area(i, count, 1200., 900.), expected);
            }
        }

        for mode in [Arrangement::Columns, Arrangement::Rows, Arrangement::Grid] {
            for count in 1..=6 {
                for id in 1..=count {
                    check(mode, count, id, false);
                    check(mode, count, id, true);
                }
            }
        }
    }

    #[test]
    fn nested_splits_resize_restore_and_close_independently() {
        let mut panes = two_panes();
        panes.layout_mut().drag_split(false, 1, 2, 1200., 710.);
        panes.select(3, Some(1), <[usize]>::len);
        panes.split_cell(4, 3, false);
        panes.split_cell(5, 4, true);
        panes.split_cell(6, 2, true);
        assert_eq!(panes.members(3), [1, 3]);
        let local = panes
            .layout()
            .dividers(5, 1200., 800.)
            .find(|d| d.id == DividerId::Local(1))
            .unwrap();
        assert_eq!(local.bounds.left, 355.);
        assert_eq!(local.bounds.width, 355.);
        panes.layout_mut().drag_divider(local, 512.);
        let bytes = serde_json::to_vec(panes.layout()).unwrap();
        let mut layout: PaneLayout = serde_json::from_slice(&bytes).unwrap();
        layout.restore(5, 6, 6);
        panes = Panes::new(panes.groups().clone(), layout);
        let area = |p: &Panes, id| p.layout().area(p.index(id).unwrap(), p.len(), 1200., 800.);
        assert_eq!(area(&panes, 5).top, 512.);
        assert_eq!(area(&panes, 6).top, 400.);
        let right = area(&panes, 6);
        panes.remove(1);
        assert_eq!(panes.remove(3), Some(4));
        assert_eq!(area(&panes, 5).width, 710.);
        assert_eq!(area(&panes, 5).top, 512.);
        assert_eq!(area(&panes, 6), right);
        assert_eq!(panes.remove(5), Some(4));
        assert_eq!(area(&panes, 4).height, 800.);
        assert_eq!(area(&panes, 6), right);
        assert_eq!(panes.remove(6), Some(2));
        assert_eq!(panes.layout().outer_count(2), 2);
        assert_eq!(area(&panes, 2).left, 710.);
    }

    #[test]
    fn splitting_a_tab_keeps_its_terminal_and_the_other_grid_cells() {
        let mut panes = Panes::default();
        panes.layout_mut().arrange(Arrangement::Grid);
        for id in 1..=4 {
            panes.select(id, None, |_| 0);
        }
        panes.select(5, Some(3), <[usize]>::len);
        let right = panes.layout().area(3, 4, 1600., 840.);
        panes.split_cell(5, 5, false);
        assert_eq!(&*panes, [1, 2, 3, 5, 4]);
        assert_eq!(panes.members(3), [3]);
        assert_eq!(panes.members(5), [5]);
        assert_eq!(panes.layout().area(4, 5, 1600., 840.), right);
        assert_eq!(panes.layout().area(3, 5, 1600., 840.).left, 400.);
        assert_eq!(panes.remove(5), Some(3));
        assert_eq!(&*panes, [1, 2, 3, 4]);
    }

    #[test]
    fn collapsing_top_right_never_wraps_to_bottom_left() {
        let mut panes = Panes::default();
        panes.layout_mut().arrange(Arrangement::Grid);
        for id in 1..=4 {
            panes.select(id, None, |_| 0);
        }
        panes.select(5, Some(2), <[usize]>::len);
        let area = panes.layout().area(0, 1, 1200., 900.);
        assert_eq!(panes.collapse(5, area, &HashSet::from([2])), Some(1));
        assert_eq!(&*panes, [1, 3, 4]);
        assert_eq!(panes.members(1), [2, 1, 5]);
        assert_eq!(panes.members(3), [3]);
    }

    #[test]
    fn collapsing_into_a_split_column_uses_the_longer_shared_edge() {
        let mut panes = two_panes();
        let area = panes.layout().area(0, 1, 1200., 900.);
        panes.split_cell(3, 2, true);
        let divider = panes
            .layout()
            .dividers(3, area.width, area.height)
            .find(|d| d.id == DividerId::Local(0))
            .unwrap();
        panes.layout_mut().drag_divider(divider, 300.);
        assert_eq!(panes.collapse(1, area, &HashSet::new()), Some(3));
        assert_eq!(&*panes, [2, 3]);
        assert_eq!(panes.members(3), [3, 1]);
    }

    #[test]
    fn pane_count_changes_reset_zoom_and_splits() {
        let mut panes = two_panes();
        assert_eq!(&*panes, [1, 2]);
        panes.layout_mut().drag_split(false, 1, 2, 800., 500.);
        panes.layout_mut().toggle_zoom(2);
        assert_eq!(panes.visible(), [2]);
        // Selecting another pane leaves zoom.
        panes.select(1, Some(2), |_| 0);
        assert_eq!(panes.visible(), [1, 2]);
        assert_eq!(panes.layout().area(1, 2, 800., 400.).left, 500.);
        panes.layout_mut().toggle_zoom(1);
        let area = panes.layout().area(0, 1, 800., 400.);
        assert_eq!(panes.collapse(2, area, &HashSet::new()), Some(1));
        assert_eq!(&*panes, [1]);
        assert_eq!(panes.members(2), [1, 2]);
        assert_eq!(panes.layout().zoomed(), None);
        assert_eq!(panes.layout().splits(false), [] as [f32; 0]);
    }

    #[test]
    fn switching_tabs_inside_the_zoomed_pane_keeps_zoom() {
        let mut panes = two_panes();
        panes.select(3, Some(2), |members| members.len());
        assert_eq!(panes.members(3), [2, 3]);
        panes.layout_mut().toggle_zoom(3);
        assert_eq!(panes.visible(), [3]);
        panes.select(2, Some(3), |_| 0);
        assert_eq!(panes.visible(), [2]);
        // The pane, not the tab, is zoomed: zooming its other tab restores the layout.
        panes.select(3, Some(2), |_| 0);
        assert!(panes.zooms(2) && panes.zooms(3) && !panes.zooms(1));
        panes.select(2, Some(3), |_| 0);
        panes.layout_mut().toggle_zoom(2);
        assert_eq!(panes.visible(), [1, 2]);
    }

    #[test]
    fn removal_keeps_layout_when_the_pane_survives() {
        let mut panes = two_panes();
        panes.select(3, Some(2), |members| members.len());
        assert_eq!(panes.members(3), [2, 3]);
        panes.layout_mut().toggle_zoom(3);
        assert_eq!(panes.remove(3), Some(2));
        // The pane count is unchanged, so the pane stays zoomed on its next tab.
        panes.select(2, None, |members| members.len());
        assert_eq!(panes.layout().zoomed(), Some(2));
        assert_eq!(panes.remove(2), Some(1));
        assert_eq!(panes.layout().zoomed(), None);
        assert!(!panes.relocate(
            1,
            Destination::Merge { target: 1, slot: 0 },
            &HashSet::new()
        ));
    }

    #[test]
    fn relocation_sorts_pins_first() {
        let mut panes = two_panes();
        let pinned = HashSet::from([3]);
        panes.select(3, Some(1), |members| members.len());
        assert_eq!(panes.members(1), [1, 3]);
        assert!(panes.relocate(2, Destination::Merge { target: 1, slot: 0 }, &pinned));
        assert_eq!(panes.members(1), [3, 2, 1]);
        assert_eq!(&*panes, [2]);
    }
}
