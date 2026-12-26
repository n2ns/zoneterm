//! Scroll positions that are kept with the content. A scrollbar is built again for each frame.
use gpui::{ListState, Pixels, px};
use std::{cell::Cell, rc::Rc};

/// Where the mouse holds the thumb while dragging it, from the top of the thumb.
pub(crate) type Grip = Rc<Cell<Option<Pixels>>>;

/// The blocks of a document, whose heights are known only after they were in view.
#[derive(Clone)]
pub(crate) struct Blocks {
    pub(crate) list: ListState,
    /// The width that `estimate` was used for.
    pub(crate) width: Rc<Cell<Pixels>>,
    /// Stands for the height of the other blocks.
    pub(crate) estimate: Pixels,
}

impl Blocks {
    pub(crate) fn new(count: usize, estimate: Pixels) -> Self {
        Self {
            list: ListState::new(count, gpui::ListAlignment::Top, px(250.)),
            width: Default::default(),
            estimate,
        }
    }
}
