// N2N: only cold history uses this representation. The terminal still exposes
// contiguous rows, and the first reader restores just the row it requested.
use std::ops::{Deref, DerefMut};
use std::sync::{Mutex, OnceLock};

use crate::grid::GridCell;
use crate::term::cell::{Cell, Flags};

type Restore<T> = Box<dyn FnOnce(usize) -> Vec<T> + Send>;

// The width may grow while packed. A reader only needs the original payload
// once. Taking it here releases the packed bytes as soon as cells are read.
pub(super) struct ColdRow<T> {
    pub columns: usize,
    pub hard_width: Option<usize>,
    pub decoded: OnceLock<Vec<T>>,
    restore: Mutex<Option<Restore<T>>>,
}

impl<T> ColdRow<T> {
    #[cold]
    fn read(&self) -> &Vec<T> {
        self.decoded.get_or_init(|| {
            let restore = self.restore.lock().unwrap().take().unwrap();
            restore(self.columns)
        })
    }
}

pub(super) enum Cells<T> {
    Live(Vec<T>),
    Cold(Box<ColdRow<T>>),
}

impl<T: std::fmt::Debug> std::fmt::Debug for Cells<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.deref().fmt(f)
    }
}

impl<T> Default for Cells<T> {
    fn default() -> Self {
        Self::Live(Vec::new())
    }
}

impl<T: Clone> Clone for Cells<T> {
    fn clone(&self) -> Self {
        Self::Live(self.to_vec())
    }
}

impl<T> Deref for Cells<T> {
    type Target = Vec<T>;

    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Live(cells) => cells,
            Self::Cold(row) => row.read(),
        }
    }
}

impl<T> DerefMut for Cells<T> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Vec<T> {
        match self {
            Self::Live(cells) => cells,
            Self::Cold(..) => self.thaw(),
        }
    }
}

impl<T> Cells<T> {
    #[cold]
    fn thaw(&mut self) -> &mut Vec<T> {
        if let Self::Cold(row) = self {
            row.read();
            *self = Self::Live(row.decoded.take().unwrap());
        }
        let Self::Live(cells) = self else {
            unreachable!()
        };
        cells
    }
}

#[cfg(feature = "serde")]
impl<T: serde::Serialize> serde::Serialize for Cells<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.deref().serialize(serializer)
    }
}

#[cfg(feature = "serde")]
impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for Cells<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Vec::deserialize(d).map(Self::Live)
    }
}

impl Cells<Cell> {
    pub(super) fn compact(&mut self) -> bool {
        if let Self::Cold(row) = self {
            if row.decoded.get().is_none() {
                return false;
            }
        }
        let cells = self.as_slice();
        if cells.len() < 16 {
            return false;
        }
        // Store characters separately from runs of identical attributes.
        // Flags include wide spacers and soft wraps. CellExtra retains links,
        // underline colors and combining characters.
        let mut runs: Vec<(usize, Cell)> = Vec::new();
        let mut text = String::with_capacity(cells.len());
        for cell in cells {
            text.push(cell.c);
            if let Some((count, style)) = runs.last_mut() {
                if cell.fg == style.fg
                    && cell.bg == style.bg
                    && cell.flags == style.flags
                    && cell.extra == style.extra
                {
                    *count += 1;
                    continue;
                }
            }
            runs.push((1, cell.clone()));
        }
        text.truncate(text.trim_end_matches(' ').len());
        let packed = text.len() + runs.len() * size_of::<(usize, Cell)>() + 128;
        if packed >= std::mem::size_of_val(cells) {
            return false;
        }
        let columns = cells.len();
        // A hard line has no continuation or spacer which could merge with
        // another row on reflow. Only those lines contribute extra rows to
        // the conservative lower bound used when shrinking a pane.
        let hard_width = (!runs.iter().any(|(_, c)| {
            c.flags
                .intersects(Flags::WRAPLINE | Flags::LEADING_WIDE_CHAR_SPACER)
        }))
        .then(|| {
            cells
                .iter()
                .rposition(|c| !c.is_empty())
                .map_or(0, |i| i + 1)
        });
        let text = text.into_boxed_str();
        let runs = runs.into_boxed_slice();
        let restore: Restore<Cell> = Box::new(move |width| {
            let mut cells = Vec::with_capacity(width);
            let mut chars = text.chars();
            for (count, style) in runs {
                for _ in 0..count {
                    cells.push(Cell {
                        c: chars.next().unwrap_or(' '),
                        ..style.clone()
                    });
                }
            }
            cells.resize_with(width, Cell::default);
            cells
        });
        *self = Self::Cold(Box::new(ColdRow {
            columns,
            hard_width,
            decoded: OnceLock::new(),
            restore: Mutex::new(Some(restore)),
        }));
        true
    }
}
