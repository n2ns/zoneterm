//! The size that the large dialogs share. Dragging the corner of one changes all of them.

use gpui::{Context, Pixels, Point, Size, Window, px, size};

use crate::Workspace;

/// A drag of the corner of a large dialog.
pub(crate) struct DialogResize {
    start: Point<Pixels>,
    original: Size<Pixels>,
    current: Size<Pixels>,
}

impl Workspace {
    pub(crate) fn dialog_size(&self, window: &Window) -> Size<Pixels> {
        let resize = self.overlays.resize.as_ref();
        let preferred = resize
            .map(|resize| resize.current)
            .or(self.settings.picker_size)
            .unwrap_or_else(|| size(self.settings.ui_extent(752.), px(484.)));
        Self::fit_dialog(preferred, window.viewport_size())
    }

    fn fit_dialog(preferred: Size<Pixels>, viewport: Size<Pixels>) -> Size<Pixels> {
        size(
            preferred
                .width
                .max(px(520.))
                .min((viewport.width - px(44.)).max(px(0.))),
            preferred
                .height
                .max(px(300.))
                .min((viewport.height - px(48.)).max(px(0.))),
        )
    }

    pub(crate) fn start_dialog_resize(&mut self, start: Point<Pixels>, original: Size<Pixels>) {
        self.overlays.resize = Some(DialogResize {
            start,
            original,
            current: original,
        });
    }

    pub(crate) fn resize_dialog(
        &mut self,
        point: Point<Pixels>,
        window: &Window,
        finish: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(resize) = &mut self.overlays.resize else {
            return;
        };
        let original = resize.original;
        // The centered dialog expands on both sides of each axis.
        let requested = size(
            original.width + (point.x - resize.start.x) * 2.,
            original.height + (point.y - resize.start.y) * 2.,
        );
        let adjusted = Self::fit_dialog(requested, window.viewport_size());
        resize.current = adjusted;
        if finish {
            self.overlays.resize = None;
            if adjusted != original {
                self.settings.picker_size = Some(adjusted);
                self.save_settings(cx);
                return;
            }
        }
        cx.notify();
    }
}
