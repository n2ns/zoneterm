use super::*;
use crate::tabs::images::{Preview, Previews};
use gpui::{ExternalPaths, StyledImage};

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (font, text_size) = interface_text(window, cx, style::text::SMALL);
        let ink = window
            .root::<Workspace>()
            .flatten()
            .map(|view| view.read(cx).ink())
            .unwrap_or_else(|| Ink::new(crate::theme::Theme::System, window.appearance()));
        div()
            .flex()
            .flex_col()
            .font(font)
            .w(px(260.).max(text_size * (260. / style::text::SMALL)))
            .p(px(8.))
            .gap(px(6.))
            .rounded(px(style::corner::POPUP))
            .shadow_md()
            .bg(ink.rgb(PANEL))
            .border_1()
            .border_color(ink.rgb(BORDER))
            .child(gpui::img(self.image.clone()).w_full().h(px(160.)))
            .child(
                div()
                    .truncate()
                    .text_size(text_size)
                    .text_color(ink.rgb(TEXT))
                    .child(self.name.clone()),
            )
            .child(
                div()
                    .text_size(text_size * (style::text::TINY / style::text::SMALL))
                    .text_color(ink.rgb(MUTED))
                    .child(tr!(
                        "点击缩略图移除预览",
                        "Click the thumbnail to remove the preview"
                    )),
            )
    }
}

/// Thumbnails of the images dropped on terminal `id`.
pub(super) fn chips(
    previews: &Previews,
    id: usize,
    width: f32,
    cx: &Context<Workspace>,
) -> impl Iterator<Item = Stateful<Div>> {
    let count = ((width - 106.) / 26.) as usize;
    previews
        .images
        .iter()
        .rev()
        .take(count)
        .map(move |preview| {
            let image = preview.read(cx).image.clone();
            let key = image.id.0;
            let preview = preview.clone();
            div()
                .id(("image-preview", key))
                .size(px(22.))
                .flex_none()
                .overflow_hidden()
                .rounded(px(style::corner::SMALL))
                .cursor_pointer()
                .child(
                    gpui::img(image)
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover),
                )
                .tooltip(move |_, _| preview.clone().into())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |app, _, _, cx| app.remove_preview(id, key, cx)))
        })
}

impl Workspace {
    pub(crate) fn file_target(
        &self,
        target: Stateful<Div>,
        id: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ink = self.ink();
        target
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(ink.rgb(HOVER)))
            .on_drop(cx.listener(move |app, paths: &ExternalPaths, window, cx| {
                app.drop_files(id, paths, window, cx)
            }))
    }
}
