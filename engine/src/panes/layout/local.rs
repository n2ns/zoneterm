//! Local splits subdivide a cell without changing the outer grid or its ratios.
//! Each cut references the pane order immediately before that cut was made.
//! The next pane is its right or lower half. No terminal IDs need rebinding.

use super::{Area, Arrangement, MIN_HEIGHT, MIN_WIDTH, PaneLayout};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Cut {
    at: usize,
    down: bool,
    ratio: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DividerId {
    Column(usize),
    Row(usize),
    Local(usize),
}

impl DividerId {
    pub fn key(self) -> (&'static str, usize) {
        match self {
            Self::Column(i) => ("pane-divider", i),
            Self::Row(i) => ("pane-row", i),
            Self::Local(i) => ("pane-local", i),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Divider {
    pub id: DividerId,
    pub horizontal: bool,
    pub bounds: Area,
    pub edge: f32,
    count: usize,
}

impl Divider {
    fn length(self) -> f32 {
        if self.horizontal {
            self.bounds.height
        } else {
            self.bounds.width
        }
    }

    fn minimum(self) -> f32 {
        if self.horizontal {
            MIN_HEIGHT
        } else {
            MIN_WIDTH
        }
    }
}

impl Cut {
    fn divider(&self, index: usize, bounds: Area) -> Divider {
        let mut divider = Divider {
            id: DividerId::Local(index),
            horizontal: self.down,
            bounds,
            count: 2,
            edge: 0.,
        };
        divider.edge = PaneLayout::edge(
            &[0., self.ratio, 1.],
            1,
            2,
            divider.length(),
            divider.minimum(),
        );
        divider
    }

    fn half(&self, mut rect: Area, second: bool) -> Area {
        let edge = self.divider(0, rect).edge;
        let (origin, length) = if self.down {
            (&mut rect.top, &mut rect.height)
        } else {
            (&mut rect.left, &mut rect.width)
        };
        if second {
            *origin += edge;
            *length -= edge;
        } else {
            *length = edge;
        }
        rect
    }
}

impl PaneLayout {
    pub(super) fn validate_cuts(&mut self, count: usize) {
        let base = self.outer_count(count);
        if base == 0
            || self
                .cuts
                .iter()
                .enumerate()
                .any(|(i, cut)| cut.at >= base + i || !(0.0..=1.0).contains(&cut.ratio))
        {
            self.cuts.clear();
        }
    }

    pub fn outer_count(&self, count: usize) -> usize {
        count.saturating_sub(self.cuts.len())
    }

    pub(in crate::panes) fn split_cell(&mut self, index: usize, count: usize, down: bool) {
        self.zoomed = None;
        self.resizing = None;
        if count == 1 {
            self.arrange(if down {
                Arrangement::Rows
            } else {
                Arrangement::Columns
            });
        } else {
            self.cuts.push(Cut {
                at: index,
                down,
                ratio: 0.5,
            });
        }
    }

    pub(in crate::panes) fn remove_cell(
        &mut self,
        mut index: usize,
        count: usize,
    ) -> Option<usize> {
        let original = index;
        let base = self.outer_count(count);
        self.zoomed = None;
        self.resizing = None;
        // Undo the leaf's own cut. Later cuts keep their siblings and ratios.
        for i in (0..self.cuts.len()).rev() {
            let cut = &mut self.cuts[i];
            if index < cut.at {
                cut.at -= 1;
            } else if index <= cut.at + 1 {
                let sibling = original - usize::from(index > cut.at);
                self.cuts.remove(i);
                return Some(sibling);
            } else {
                index -= 1;
            }
        }
        self.columns_changed(base, base - 1);
        None
    }

    pub fn area(&self, index: usize, count: usize, width: f32, height: f32) -> Area {
        if count == 1 || self.cuts.is_empty() {
            return self.outer_area(index, count, width, height);
        }
        self.cell(index, self.outer_count(count), width, height, &self.cuts)
    }

    fn cell(&self, index: usize, base: usize, width: f32, height: f32, cuts: &[Cut]) -> Area {
        let Some((cut, previous)) = cuts.split_last() else {
            return self.outer_area(index, base, width, height);
        };
        let parent = index - usize::from(index > cut.at);
        let rect = self.cell(parent, base, width, height, previous);
        if parent == cut.at {
            cut.half(rect, index > parent)
        } else {
            rect
        }
    }

    pub fn dividers(
        &self,
        count: usize,
        width: f32,
        height: f32,
    ) -> impl Iterator<Item = Divider> + '_ {
        let base = self.outer_count(count);
        let (cols, rows) = self.shape(base);
        let bounds = Area {
            left: 0.,
            top: 0.,
            width,
            height,
        };
        let columns = (1..cols).map(move |i| Divider {
            id: DividerId::Column(i),
            horizontal: false,
            count: cols,
            bounds: if base.is_multiple_of(cols) {
                bounds
            } else {
                Area {
                    height: self.outer_area(base - 1, base, width, height).top,
                    ..bounds
                }
            },
            edge: Self::edge(&self.x, i, cols, width, MIN_WIDTH),
        });
        let rows = (1..rows).map(move |i| Divider {
            id: DividerId::Row(i),
            horizontal: true,
            count: rows,
            bounds,
            edge: Self::edge(&self.y, i, rows, height, MIN_HEIGHT),
        });
        let local = self.cuts.iter().enumerate().map(move |(i, cut)| {
            let rect = self.cell(cut.at, base, width, height, &self.cuts[..i]);
            cut.divider(i, rect)
        });
        columns.chain(rows).chain(local).filter(|d| {
            d.length() > d.minimum() * d.count as f32
                || self.resizing.is_some_and(|(id, _)| d.id == id)
        })
    }

    pub fn drag_divider(&mut self, divider: Divider, position: f32) {
        let length = divider.length();
        match divider.id {
            DividerId::Local(i) => {
                let min = divider.minimum();
                if length > 2. * min {
                    self.cuts[i].ratio = ((position - min) / (length - 2. * min)).clamp(0., 1.);
                }
            }
            DividerId::Column(i) | DividerId::Row(i) => {
                self.drag_split(divider.horizontal, i, divider.count, length, position);
            }
        }
    }
}
