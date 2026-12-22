//! Pane geometry: arrangement, divider ratios, zoom and the rounded rectangles that
//! layout, hit testing and drop previews share.

mod local;
use local::Cut;
pub use local::{Divider, DividerId};

/// The smallest pane width that dividers may produce.
pub const MIN_WIDTH: f32 = 144.;
/// The smallest pane height that dividers may produce.
pub const MIN_HEIGHT: f32 = 118.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Arrangement {
    #[default]
    Columns,
    Rows,
    Grid,
}

#[derive(Clone, Copy)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaneLayout {
    zoomed: Option<usize>,
    mode: Arrangement,
    // Divider positions are relative to the space left after reserving each pane's minimum size.
    x: Vec<f32>,
    y: Vec<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    cuts: Vec<Cut>,
    #[serde(skip)]
    resizing: Option<(DividerId, f32)>,
}

impl PaneLayout {
    pub fn restore(&mut self, count: usize, old_active: usize, active: usize) {
        self.zoomed = (self.zoomed == Some(old_active)).then_some(active);
        self.resizing = None;
        self.validate_cuts(count);
        let (cols, rows) = self.shape(self.outer_count(count));
        for (splits, n) in [(&mut self.x, cols), (&mut self.y, rows)] {
            if splits.len() != n + 1
                || splits.first() != Some(&0.)
                || splits.last() != Some(&1.)
                || !splits.is_sorted()
            {
                splits.clear();
            }
        }
    }

    pub fn zoomed(&self) -> Option<usize> {
        self.zoomed
    }

    pub fn visible<'a>(&'a self, columns: &'a [usize]) -> &'a [usize] {
        if self.zoomed.is_some() {
            self.zoomed.as_slice()
        } else {
            columns
        }
    }

    pub fn toggle_zoom(&mut self, id: usize) {
        self.zoomed = (self.zoomed != Some(id)).then_some(id);
    }

    /// Keep the zoomed pane when another of its tabs is selected.
    pub(super) fn zoom_to(&mut self, id: usize) {
        self.zoomed = Some(id);
    }

    pub(super) fn activate(&mut self, id: usize) {
        if self.zoomed != Some(id) {
            self.zoomed = None;
        }
    }

    pub(super) fn columns_changed(&mut self, old: usize, new: usize) {
        self.zoomed = None;
        self.resizing = None;
        let (old_x, old_y) = self.shape(old);
        let (new_x, new_y) = self.shape(new);
        if old_x != new_x {
            self.x.clear();
        }
        if old_y != new_y {
            self.y.clear();
        }
    }

    pub fn cancel_resize(&mut self) -> bool {
        self.resizing.take().is_some()
    }

    pub fn shape(&self, count: usize) -> (usize, usize) {
        match self.mode {
            Arrangement::Columns => (count, 1),
            Arrangement::Rows => (1, count),
            Arrangement::Grid => (count.min(2), count.div_ceil(2)),
        }
    }

    pub fn edge(splits: &[f32], index: usize, count: usize, length: f32, min: f32) -> f32 {
        if index == count {
            return length;
        }
        let extra = length - count as f32 * min;
        let edge = if splits.len() == count + 1 && extra > 0. {
            index as f32 * min + splits[index] * extra
        } else {
            length * index as f32 / count as f32
        };
        edge.round()
    }

    fn resize(
        splits: &mut Vec<f32>,
        index: usize,
        count: usize,
        length: f32,
        min: f32,
        position: f32,
    ) {
        let extra = length - count as f32 * min;
        if extra <= 0. {
            return;
        }
        if splits.len() != count + 1 {
            *splits = (0..=count).map(|i| i as f32 / count as f32).collect();
        }
        let p = (position - index as f32 * min) / extra;
        splits[index] = p.clamp(splits[index - 1], splits[index + 1]);
    }

    pub fn mode(&self) -> Arrangement {
        self.mode
    }

    /// Choose the longest shared edge in the menu direction. On ties keep the
    /// first pane in layout order. Merely touching a corner does not count.
    pub fn neighbor(
        &self,
        index: usize,
        count: usize,
        area: Area,
        direction: Direction,
    ) -> Option<usize> {
        let forward = matches!(direction, Direction::Right | Direction::Down);
        let edges = |i| {
            let rect = self.area(i, count, area.width, area.height);
            let x = (rect.left, rect.left + rect.width);
            let y = (rect.top, rect.top + rect.height);
            match direction {
                Direction::Left | Direction::Right => (x, y),
                Direction::Up | Direction::Down => (y, x),
            }
        };
        let ((start, end), (low, high)) = edges(index);
        let mut best = None;
        let mut longest = 0.;
        for i in 0..count {
            let ((near, far), (a, b)) = edges(i);
            let adjacent = if forward { end == near } else { start == far };
            let overlap = high.min(b) - low.max(a);
            if adjacent && i != index && overlap > longest {
                best = Some(i);
                longest = overlap;
            }
        }
        best
    }

    /// Switch arrangements. A new arrangement starts with even splits; every
    /// arrangement change leaves zoom.
    pub fn arrange(&mut self, mode: Arrangement) {
        if self.mode != mode || !self.cuts.is_empty() {
            *self = Self {
                mode,
                ..Default::default()
            };
        }
        self.zoomed = None;
    }

    /// Split positions along one axis: rows when `horizontal`, columns otherwise.
    pub fn splits(&self, horizontal: bool) -> &[f32] {
        if horizontal { &self.y } else { &self.x }
    }

    /// The divider being dragged: its axis, index and pointer offset from the edge.
    pub fn resizing(&self) -> Option<(DividerId, f32)> {
        self.resizing
    }

    pub fn start_resize(&mut self, id: DividerId, offset: f32) {
        self.resizing = Some((id, offset));
    }

    /// Move divider `index` of `count` panes along `length` to `position`.
    pub fn drag_split(
        &mut self,
        horizontal: bool,
        index: usize,
        count: usize,
        length: f32,
        position: f32,
    ) {
        let (splits, min) = if horizontal {
            (&mut self.y, MIN_HEIGHT)
        } else {
            (&mut self.x, MIN_WIDTH)
        };
        Self::resize(splits, index, count, length, min, position);
    }

    // Preview, hit testing and layout share rounded bounds. An unpaired pane fills the last row.
    fn outer_area(&self, index: usize, count: usize, width: f32, height: f32) -> Area {
        let (cols, rows) = self.shape(count);
        let (col, row) = (index % cols, index / cols);
        let left = Self::edge(&self.x, col, cols, width, MIN_WIDTH);
        let right = if index + 1 == count {
            width
        } else {
            Self::edge(&self.x, col + 1, cols, width, MIN_WIDTH)
        };
        let top = Self::edge(&self.y, row, rows, height, MIN_HEIGHT);
        let bottom = Self::edge(&self.y, row + 1, rows, height, MIN_HEIGHT);
        Area {
            left,
            top,
            width: right - left,
            height: bottom - top,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbors_follow_local_splits_and_the_longest_shared_edge() {
        use Direction::*;
        let mut layout = PaneLayout::default();
        let area = layout.area(0, 1, 900., 600.);
        layout.split_cell(0, 2, true);
        assert_eq!(layout.neighbor(0, 3, area, Right), Some(2));
        assert_eq!(layout.neighbor(0, 3, area, Down), Some(1));
        assert_eq!(layout.neighbor(1, 3, area, Up), Some(0));
        assert_eq!(layout.neighbor(1, 3, area, Left), None);
        assert_eq!(layout.neighbor(2, 3, area, Left), Some(0));
        let cut = layout
            .dividers(3, area.width, area.height)
            .find(|d| d.id == DividerId::Local(0))
            .unwrap();
        layout.drag_divider(cut, 200.);
        assert_eq!(layout.neighbor(2, 3, area, Left), Some(1));

        layout.arrange(Arrangement::Rows);
        layout.split_cell(0, 2, false);
        assert_eq!(layout.neighbor(0, 3, area, Down), Some(2));
        assert_eq!(layout.neighbor(0, 3, area, Right), Some(1));
        assert_eq!(layout.neighbor(1, 3, area, Up), None);
    }

    #[test]
    fn grid_neighbors_do_not_wrap_or_cross_corners() {
        use Direction::*;
        let mut layout = PaneLayout::default();
        let area = layout.area(0, 1, 900., 600.);
        layout.arrange(Arrangement::Grid);
        assert_eq!(layout.neighbor(1, 4, area, Right), None);
        assert_eq!(layout.neighbor(2, 4, area, Up), Some(0));
        assert_eq!(layout.neighbor(1, 3, area, Down), Some(2));
        assert_eq!(layout.neighbor(2, 3, area, Left), None);
        layout.split_cell(0, 4, true);
        assert_eq!(layout.neighbor(0, 5, area, Right), Some(2));
        assert_eq!(layout.neighbor(1, 5, area, Down), Some(3));
        assert_eq!(layout.neighbor(2, 5, area, Down), Some(4));
    }

    #[test]
    fn restore_keeps_ratios_and_zoom_but_discards_drag_and_bad_edges() {
        let mut layout = PaneLayout {
            mode: Arrangement::Grid,
            x: vec![0., 0.25, 1.],
            y: vec![0., 1.4, 1.],
            zoomed: Some(20),
            resizing: Some((DividerId::Column(1), 0.)),
            cuts: Vec::new(),
        };
        let bytes = serde_json::to_vec(&layout).unwrap();
        layout = serde_json::from_slice(&bytes).unwrap();
        assert!(!layout.cancel_resize());
        layout.restore(4, 20, 3);
        assert_eq!(layout.zoomed(), Some(3));
        assert_eq!(layout.x, [0., 0.25, 1.]);
        assert!(layout.y.is_empty());
        layout.restore(1, 1, 1);
        assert!(layout.x.is_empty());
        assert_eq!(layout.zoomed(), None);
    }

    #[test]
    fn resize_only_changes_neighbors_and_respects_minimum() {
        let mut layout = PaneLayout::default();
        PaneLayout::resize(&mut layout.x, 1, 3, 900., MIN_WIDTH, 415.);
        assert_eq!(layout.area(1, 3, 900., 400.).left, 415.);
        assert_eq!(layout.area(2, 3, 900., 400.).left, 600.);
        PaneLayout::resize(&mut layout.x, 2, 3, 900., MIN_WIDTH, -50.);
        assert_eq!(layout.area(2, 3, 900., 400.).left, 415. + MIN_WIDTH);
        PaneLayout::resize(&mut layout.x, 2, 3, 900., MIN_WIDTH, 1000.);
        assert_eq!(layout.area(2, 3, 900., 400.).left, 900. - MIN_WIDTH);
        assert_eq!(layout.area(1, 3, 390., 400.).left, 130.);
        assert_eq!(layout.area(1, 3, 900., 400.).left, 415.);
    }

    #[test]
    fn zoom_and_reordering_preserve_widths_and_insertion_matches_preview() {
        let mut layout = PaneLayout::default();
        PaneLayout::resize(&mut layout.x, 1, 2, 800., MIN_WIDTH, 528.);
        layout.toggle_zoom(2);
        assert_eq!(layout.visible(&[1, 2]), [2]);
        layout.toggle_zoom(2);
        assert_eq!(layout.visible(&[1, 2]), [1, 2]);
        assert_eq!(layout.area(1, 2, 800., 400.).left, 528.);
        layout.toggle_zoom(2);
        layout.activate(1);
        assert_eq!(layout.zoomed(), None);
        layout.columns_changed(2, 2);
        assert_eq!(layout.area(1, 2, 800., 400.).left, 528.);
        let preview = layout.area(1, 3, 800., 400.).left;
        layout.columns_changed(2, 3);
        assert_eq!(layout.area(1, 3, 800., 400.).left, preview);
        layout.columns_changed(3, 2);
        assert_eq!(layout.area(1, 2, 800., 400.).left, 400.);
    }

    #[test]
    fn grid_resizes_both_axes_and_expands_odd_last_row() {
        let mut layout = PaneLayout {
            mode: Arrangement::Grid,
            ..Default::default()
        };
        PaneLayout::resize(&mut layout.x, 1, 2, 800., MIN_WIDTH, 355.);
        PaneLayout::resize(&mut layout.y, 1, 2, 500., MIN_HEIGHT, 211.);
        let area = layout.area(3, 4, 800., 500.);
        assert_eq!(
            (area.left, area.top, area.width, area.height),
            (355., 211., 445., 289.)
        );
        let odd = layout.area(2, 3, 800., 500.);
        assert_eq!(
            (odd.left, odd.top, odd.width, odd.height),
            (0., 211., 800., 289.)
        );
        let preview = layout.area(4, 5, 800., 500.);
        layout.columns_changed(4, 5);
        assert_eq!(layout.area(4, 5, 800., 500.).top, preview.top);
        layout.mode = Arrangement::Rows;
        assert_eq!(layout.shape(3), (1, 3));
        assert_eq!(layout.area(2, 3, 800., 500.).top, 333.);
    }
}
