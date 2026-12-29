//! File names are classified locally without opening their contents.
use super::*;
use crate::colors::contrast::{Role, readable};

pub(super) fn file_icon(ink: Ink, name: &str) -> gpui::Svg {
    let blue = ink.color(FILE_BLUE);
    let (icon, tint) = match name.to_ascii_lowercase().as_str() {
        "readme" | "readme.md" | "readme.rst" | "readme.txt" => ("readme", blue),
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitconfig" => {
            ("git-config", ink.color(MUTED))
        }
        name => match name.rsplit_once('.').map(|(_, ext)| ext) {
            Some("md" | "markdown" | "mdx") => ("markdown", blue),
            Some("json" | "toml" | "yaml" | "yml" | "ini") => ("config", ink.color(FILE_CONFIG)),
            Some(
                "rs" | "go" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "cpp" | "h" | "java"
                | "html" | "css" | "sh",
            ) => ("code", ink.color(MINT)),
            Some("txt" | "rst" | "pdf" | "doc" | "docx") => ("document", ink.color(MUTED)),
            _ => ("file", ink.color(MUTED)),
        },
    };
    glyph(icon, 16., readable(tint, ink.color(PANEL), Role::Icon))
}
