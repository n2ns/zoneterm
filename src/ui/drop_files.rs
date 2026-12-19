use super::*;
use gpui::{Entity, ExternalPaths, RenderImage, StyledImage, Task};
use std::path::Path;

pub(crate) mod paths;

pub(crate) const LIMIT: usize = 4;

#[derive(Default)]
pub(crate) struct Previews {
    generation: u64,
    pub(crate) images: Vec<Entity<Preview>>,
    pub(crate) pending: Option<Task<()>>,
}

pub(crate) struct Preview {
    pub(crate) image: Arc<RenderImage>,
    pub(crate) name: String,
}

pub(crate) fn preview_format(format: image::ImageFormat) -> bool {
    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
    matches!(format, Png | Jpeg | WebP | Gif)
}

pub(crate) fn render_image(mut image: image::RgbaImage) -> Arc<RenderImage> {
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2); // GPUI expects BGRA.
    }
    Arc::new(RenderImage::new([image::Frame::new(image)]))
}

impl Preview {
    // Keep only the thumbnail. Paths remain available for pasting
    // if decoding fails or the image exceeds the limits.
    pub(crate) fn load(path: &Path) -> Option<Self> {
        let format = image::ImageFormat::from_path(path).ok()?;
        if !preview_format(format) {
            return None;
        }
        let mut reader = image::ImageReader::open(path).ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16384);
        limits.max_image_height = Some(16384);
        limits.max_alloc = Some(128 << 20);
        reader.limits(limits);
        let image = reader.decode().ok()?.thumbnail(480, 320).into_rgba8();
        Some(Self {
            image: render_image(image),
            name: path.file_name()?.to_str()?.to_owned(),
        })
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (font, text_size) = interface_text(window, cx, 12.);
        let ink = window
            .root::<Workspace>()
            .flatten()
            .map(|view| view.read(cx).ink())
            .unwrap_or_else(|| Ink::new(crate::theme::Theme::System, window.appearance()));
        div()
            .flex()
            .flex_col()
            .font(font)
            .w(px(260.).max(text_size * (260. / 12.)))
            .p(px(8.))
            .gap(px(6.))
            .rounded(px(8.))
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
                    .text_size(text_size * (11. / 12.))
                    .text_color(ink.rgb(MUTED))
                    .child(tr!(
                        "点击缩略图移除预览",
                        "Click the thumbnail to remove the preview"
                    )),
            )
    }
}

impl Previews {
    /// A drop can reach the UI before the corresponding foreground update.
    pub(crate) fn bind(&mut self, generation: u64) -> bool {
        if self.generation == generation {
            return false;
        }
        self.generation = generation;
        self.pending = None;
        self.images.clear();
        true
    }

    pub(crate) fn append(&mut self, previews: Vec<Preview>, cx: &mut Context<Workspace>) {
        for preview in previews.into_iter().rev() {
            self.images.push(cx.new(|cx: &mut Context<Preview>| {
                cx.on_release(|item, cx| cx.drop_image(item.image.clone(), None))
                    .detach();
                preview
            }));
        }
        self.images.drain(..self.images.len().saturating_sub(LIMIT));
    }

    #[cfg(any(test, feature = "window-test"))]
    pub(crate) fn has_image(&self) -> bool {
        !self.images.is_empty()
    }

    pub(crate) fn chips(
        &self,
        id: usize,
        width: f32,
        cx: &Context<Workspace>,
    ) -> impl Iterator<Item = Stateful<Div>> {
        let count = ((width - 106.) / 26.) as usize;
        self.images.iter().rev().take(count).map(move |preview| {
            let image = preview.read(cx).image.clone();
            let key = image.id.0;
            let preview = preview.clone();
            div()
                .id(("image-preview", key))
                .size(px(22.))
                .flex_none()
                .overflow_hidden()
                .rounded(px(4.))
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

#[test]
fn a_late_foreground_update_keeps_the_new_clients_drop() {
    let mut previews = Previews::default();
    assert!(previews.bind(7));
    previews.pending = Some(Task::ready(()));
    assert!(!previews.bind(7));
    assert!(previews.pending.is_some());
    assert!(previews.bind(8));
    assert!(previews.pending.is_none());
}
