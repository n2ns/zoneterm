//! Read one bounded file from the shell host on a background worker.
mod json;
pub(crate) mod markdown;
pub(crate) mod syntax;

use crate::tabs::images::{preview_format, render_image};
use gpui::RenderImage;
use std::{io::Cursor, ops::Range, sync::Arc};
use zoneterm_engine::host::Host;
use zoneterm_engine::host::{self, Query};

pub(crate) struct Line {
    pub text: String,
    pub spans: Vec<(Range<usize>, Token)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Token {
    Key,
    String,
    Number,
    Boolean,
    Null,
    Bracket(usize),
    Syntax {
        light: Option<u32>,
        dark: Option<u32>,
    },
}

pub(crate) enum Content {
    Text(Vec<String>),
    Styled(Vec<Line>),
    Markdown(Arc<markdown::Document>),
    Image(Arc<RenderImage>),
    Unsupported,
    TooLarge,
    Unavailable,
}

const MAX_BYTES: usize = 8 << 20;
const MAX_TEXT: usize = 2 << 20;
const MAX_LINES: usize = 50_000;
const MAX_LINE_BYTES: usize = 8192;
const MAX_EDGE: u32 = 4096;

/// The preview of a file, and its bytes if it can be edited.
pub(crate) fn load(query: &Query, host: &Host, path: &str) -> (Content, Option<Vec<u8>>) {
    if !path.starts_with('/') || path.starts_with("//") || path.contains('\0') {
        return (Content::Unavailable, None);
    }
    let content = match host::read_file(query, host, path, MAX_BYTES) {
        host::FileRead::Data(data) => {
            let content = decode(path, &data);
            let text = matches!(
                content,
                Content::Text(_) | Content::Styled(_) | Content::Markdown(_)
            );
            return (content, (text && editable(&data)).then_some(data));
        }
        host::FileRead::NotFile => Content::Unsupported,
        host::FileRead::TooLarge => Content::TooLarge,
        host::FileRead::Unavailable => Content::Unavailable,
    };
    (content, None)
}

/// The preview of formatted JSON can show lines that are too long for the editor.
fn editable(data: &[u8]) -> bool {
    std::str::from_utf8(data).is_ok_and(|text| check_lines(text).is_ok())
}

fn check_lines(text: &str) -> Result<(), Content> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (index, line) in text.lines().enumerate() {
        if line.len() > MAX_LINE_BYTES || index == MAX_LINES {
            return Err(Content::TooLarge);
        }
        if line.chars().any(|c| c.is_control() && c != '\t') {
            return Err(Content::Unsupported);
        }
    }
    Ok(())
}

pub(super) fn is_markdown(path: &str) -> bool {
    let ext = path.rsplit_once('.').map_or("", |(_, ext)| ext);
    ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown")
}

pub(crate) fn decode(path: &str, data: &[u8]) -> Content {
    if let Ok(format) = image::guess_format(data)
        && preview_format(format)
    {
        let mut reader = image::ImageReader::with_format(Cursor::new(data), format);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_EDGE);
        limits.max_image_height = Some(MAX_EDGE);
        limits.max_alloc = Some(64 << 20);
        reader.limits(limits);
        return match reader.decode() {
            Ok(image) => Content::Image(render_image(image.into_rgba8())),
            Err(image::ImageError::Limits(_)) => Content::TooLarge,
            Err(_) => Content::Unsupported,
        };
    }
    if data.len() > MAX_TEXT {
        return Content::TooLarge;
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return Content::Unsupported;
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // A minified JSON document can exceed the per-line limit before layout.
    // Malformed input stays visible as plain text under the usual limits.
    let ext = path.rsplit_once('.').map_or("", |(_, ext)| ext);
    let json = ext.eq_ignore_ascii_case("json");
    if json && let Some(lines) = json::format(text) {
        return Content::Styled(lines);
    }
    if let Err(content) = check_lines(text) {
        return content;
    }
    if is_markdown(path) {
        if let Ok(document) = markdown::Document::parse(text) {
            return Content::Markdown(document);
        }
    } else if !json
        && !text.is_empty()
        && let Some(lines) = syntax::file(path, text)
    {
        return Content::Styled(lines);
    }
    Content::Text(
        text.lines()
            .map(|line| line.replace('\t', "    "))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn reads_local_files_and_refuses_others() {
        let temporary = tempfile::tempdir().unwrap();
        let directory = temporary.path();
        let file = directory.join("示例.txt");
        std::fs::write(&file, "hello\n").unwrap();
        let fifo = directory.join("fifo");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let (_owner, query) = Query::cancellable();
        let read = |path: &std::path::Path| {
            load(
                &query,
                &Host::from_name(host::LOCAL),
                path.to_str().unwrap(),
            )
            .0
        };
        assert!(matches!(read(&file), Content::Text(lines) if lines == ["hello"]));
        assert!(matches!(read(directory), Content::Unsupported));
        assert!(matches!(read(&fifo), Content::Unsupported));
        assert!(matches!(
            read(&directory.join("missing")),
            Content::Unavailable
        ));
        let large = directory.join("large.txt");
        std::fs::write(&large, vec![b'x'; MAX_BYTES + 1]).unwrap();
        assert!(matches!(read(&large), Content::TooLarge));
    }

    #[test]
    fn accepts_utf8_source_and_rejects_binary_content() {
        let Content::Styled(lines) = decode("a.rs", "\u{feff}示例\r\n\tcode\n".as_bytes()) else {
            panic!("expected source text");
        };
        assert_eq!(lines[0].text, "示例");
        assert_eq!(lines[1].text, "    code");
        for data in [b"x\0", b"x\xff", b"x\x1b"] {
            assert!(matches!(decode("a.rs", data), Content::Unsupported));
        }
    }

    #[test]
    fn json_layout_precedes_line_limits_and_preserves_plain_text_fallback() {
        let source = format!("\u{feff}[{}0]", "1,".repeat(MAX_LINE_BYTES));
        let Content::Styled(lines) = decode("config.JSON", source.as_bytes()) else {
            panic!("expected formatted JSON");
        };
        assert_eq!(lines.len(), MAX_LINE_BYTES + 3);
        assert_eq!(lines[1].text, "  1,");
        for (path, text) in [("a.json", "{ invalid"), ("a.txt", "[1,2]")] {
            let Content::Text(lines) = decode(path, text.as_bytes()) else {
                panic!("expected plain text");
            };
            assert_eq!(lines, [text]);
        }
        assert!(matches!(decode("a.json", b"{}\0"), Content::Unsupported));
        // The editor shows the lines as they are in the file.
        assert!(!editable(source.as_bytes()));
        assert!(editable("\u{feff}[1,\r\n\t2]".as_bytes()));
    }

    #[test]
    fn markdown_keeps_validated_source_including_indentation() {
        use gpui_base::text::editor_host::BlockNode;
        let source = "P1 tasks\r\n\r\n\tcode\n";
        for path in ["README.MD", "/docs/a.Markdown"] {
            let Content::Markdown(body) = decode(path, source.as_bytes()) else {
                panic!("expected Markdown");
            };
            assert!(
                matches!(body.blocks.as_slice(), [BlockNode::Paragraph(_), BlockNode::CodeBlock(code)] if code.code().trim() == "code")
            );
            assert!(matches!(decode(path, b"\0"), Content::Unsupported));
        }
    }

    #[test]
    fn bounds_text_layout_and_decoded_dimensions() {
        assert!(matches!(
            decode("a.md", &vec![b'\n'; MAX_LINES + 1]),
            Content::TooLarge
        ));
        assert!(matches!(
            decode("a.txt", &vec![b'x'; MAX_LINE_BYTES + 1]),
            Content::TooLarge
        ));
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::new(MAX_EDGE + 1, 1)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        assert!(matches!(decode("a.png", png.get_ref()), Content::TooLarge));
    }

    #[test]
    fn decodes_only_one_frame_and_uses_gpui_channel_order() {
        use image::ImageFormat::{Gif, Jpeg, Png, WebP};
        let rgb = image::RgbImage::from_pixel(2, 1, image::Rgb([5, 40, 200]));
        for format in [Png, Jpeg, Gif, WebP] {
            let mut file = Cursor::new(Vec::new());
            rgb.write_to(&mut file, format).unwrap();
            let Content::Image(image) = decode("image", file.get_ref()) else {
                panic!("expected {format:?} preview");
            };
            assert_eq!(image.frame_count(), 1);
            if format == Png {
                assert_eq!(image.as_bytes(0).unwrap()[..4], [200, 40, 5, 255]);
            }
        }
    }
}
