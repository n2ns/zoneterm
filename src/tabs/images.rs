//! Thumbnails of the images dropped on a terminal.
use gpui::{App, AppContext, Context, Entity, RenderImage, Task};
use std::{path::Path, sync::Arc};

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

    pub(crate) fn append(&mut self, previews: Vec<Preview>, cx: &mut App) {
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
