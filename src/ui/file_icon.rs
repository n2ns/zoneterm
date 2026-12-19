//! File names are classified locally without opening their contents.
use super::*;
use crate::colors::contrast::{Role, readable};

pub(super) fn file_icon(ink: Ink, name: &str) -> gpui::Svg {
    let blue = if ink.light { 0x176cab } else { 0x69b7ea };
    let (icon, tint) = match name.to_ascii_lowercase().as_str() {
        "readme" | "readme.md" | "readme.rst" | "readme.txt" => ("readme", blue),
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitconfig" => {
            ("git-config", ink.color(MUTED))
        }
        name => match name.rsplit_once('.').map(|(_, ext)| ext) {
            Some("md" | "markdown" | "mdx") => ("markdown", blue),
            Some("json" | "toml" | "yaml" | "yml" | "ini") => {
                ("config", if ink.light { 0x905e10 } else { 0xe5bd78 })
            }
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
