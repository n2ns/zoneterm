use gpui::{Styled, px, rgb, svg};

pub(super) fn glyph(name: &'static str, side: f32, color: u32) -> gpui::Svg {
    macro_rules! path {
        ($d:literal) => {
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#,
                $d,
                r#""/></svg>"#
            )
            .as_bytes()
        };
    }

    let data = match name {
        "eye" => path!("M2 12Q6 5 12 5T22 12Q18 19 12 19T2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0"),
        "eye-off" => path!("M3 3l18 18M6 7Q4 8 2 12Q6 19 12 19q3 0 5-1M10 5q7-1 12 7l-2 3M9 9a4 4 0 0 0 6 6"),
        "resize-grip" => path!("M5 19L19 5M12 19l7-7M18 19l1-1"),
        "star" => path!("M12 3l2.8 5.7 6.2.9-4.5 4.4 1.1 6.2L12 17.3l-5.6 2.9 1.1-6.2L3 9.6l6.2-.9L12 3Z"),
        "sparkles" => path!("M10 3l2.4 7.6L20 13l-7.6 2.4L10 23l-2.4-7.6L0 13l7.6-2.4L10 3ZM19 1v6m-3-3h6"),
        "keyboard" => path!("M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2ZM6 9h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M6 12h.2m3.8 0h.2m3.8 0h.2m3.8 0h.2M8 15h8"),
        "bell" => path!("M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9M10 21h4"),
        "bell-off" => path!("M3 3l18 18M6 8c0 7-3 7-3 9h14M9 3a6 6 0 0 1 9 5c0 3 1 5 2 6M10 21h4"),
        "layout" => path!("M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z"),
        "workspace" => path!("M4 3h16q2 0 2 2v14q0 2-2 2H4q-2 0-2-2V5q0-2 2-2ZM9 3v18M9 12h13"),
        "more" => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="4" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="20" cy="12" r="1.8"/></svg>"#,
        "maximize" => path!("M4 10V4h6M14 4h6v6M20 14v6h-6M10 20H4v-6"),
        "restore" => path!("M4 10h6V4M14 4v6h6M20 14h-6v6M10 20v-6H4"),
        "settings" => path!(
            "M9.3 4.1 10 2h4l.7 2.1 2 .9 2.1-1 2.7 3.5-1.4 2 .4 2.1 1.5 1.8-1.6 4-2.4.1-1.6 1.3-.4 2.4-4.2.8-1.3-2-2.1-.6-2.1 1-2.9-3.2 1.1-2.2-.6-2.1L2 11.5l1-4.1L5.5 7l1.6-1.5.2-1.1ZM15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0"
        ),
        "sun" => path!(
            "M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5"
        ),
        "moon" => path!("M20.5 14.5A9 9 0 0 1 9.5 3.5 9 9 0 1 0 20.5 14.5Z"),
        "system" => path!("M4 4h16q2 0 2 2v9q0 2-2 2H4q-2 0-2-2V6q0-2 2-2ZM12 17v4m-5 0h10"),
        "server" => path!("M4 4h16q2 0 2 2v3q0 2-2 2H4q-2 0-2-2V6q0-2 2-2ZM4 13h16q2 0 2 2v3q0 2-2 2H4q-2 0-2-2v-3q0-2 2-2ZM6 7.5h.2M6 16.5h.2"),
        "minus" => path!("M5 12h14"),
        "down" => path!("M6 9l6 6 6-6"),
        "chevron-up" => path!("M6 15l6-6 6 6"),
        "recent" => path!("M3 11a9 9 0 1 1 2 7M3 5v6h6m3-4v5l4 2"),
        "pin" => path!("M14 3l7 7-2 1-5 3-1 5-8-8 5-1 3-5zM9 15l-6 6"),
        "pinned" => br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 3h12v2h-1.5v6L20 15v1H4v-1l3.5-4V5H6zM11 16h2v5l-1 2-1-2z"/></svg>"#,
        "search" => path!("M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6"),
        "copy" => path!("M9 9h12v12H9zM5 15H3V3h12v2"),
        "plus" | "plus-ai" => path!("M12 4v16M4 12h16"),
        "tree" => path!("M4 3v15h6M4 7h6m0-3h4l2 2h5v5H10ZM10 15h4l2 2h5v5H10Z"),
        "files" => path!("M8 2h8l5 5v11H8ZM16 2v5h5M4 6v14q0 2 2 2h11"),
        "pulse" => path!("M2 12h5l3-9 4 18 3-9h5"),
        "refresh" => path!("M20 4v6h-6M20 10a8.5 8.5 0 1 0-.9 6.5"),
        "collapse-all" => path!("M7 3h12q2 0 2 2v12M3 7h14v14H3ZM7 14h6"),
        "file" => path!("M5 2h9l5 5v15H5ZM14 2v5h5"),
        "document" => path!("M5 2h9l5 5v15H5ZM14 2v5h5M9 12h6M9 16h4"),
        "line-numbers" => path!("M2 4l2-1v5M2 12a2 2 0 1 1 3 1l-3 2h4M2 18h3l-2 2h1a1.5 1.5 0 1 1-2 2M10 6h12M10 13h12M10 20h12"),
        "readme" => path!("M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M12 7v.5M10 11h2v6m-2 0h4"),
        "markdown" => path!("M2 18V6l5 7 5-7v12M18 6v12m-4-4 4 4 4-4"),
        "git-config" => path!("M12 2 22 12 12 22 2 12ZM8 6l8 8M12 10v6"),
        "code" => path!("M7 7l-5 5 5 5M17 7l5 5-5 5M14 4l-4 16"),
        "config" => path!("M9 3H7v6l-3 3 3 3v6h2M15 3h2v6l3 3-3 3v6h-2"),
        "close" => path!("M5 5l14 14M19 5L5 19"),
        "folder" => {
            path!("M2 18V6a2 2 0 0 1 2-2h5l3 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2Z")
        }
        "folder-open" => path!(
            "M2 18V6a2 2 0 0 1 2-2h5l3 3h6a2 2 0 0 1 2 2v2M2 18l3-7h17l-3 8a2 2 0 0 1-2 1H4a2 2 0 0 1-2-2Z"
        ),
        "split" => path!("M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2ZM12 4v16"),
        "split-down" => path!("M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2ZM2 12h20"),
        "collapse" => path!("M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2ZM8 4v16m9-11-3 3 3 3"),
        "edit" => path!("M3 21l1-5L17 3q1-1 2 0l2 2q1 1 0 2L8 20l-5 1ZM14 6l4 4"),
        "save" => path!("M4 3h13l4 4v14H4ZM8 3v6h8V3M8 21v-7h9v7"),
        "terminal" => path!("M4 5l7 7-7 7m9 0h8"),
        "check" => path!("M3 12l6 6L21 6"),
        "alert-triangle" => path!("M10.5 4Q12 1.5 13.5 4L22 19Q23 21 21 21H3Q1 21 2 19ZM12 9v5m0 3v.2"),
        "circle-x" => path!("M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M8.5 8.5l7 7m-7 0 7-7"),
        "up" => path!("M12 20V4M5 11l7-7 7 7"),
        "back" => path!("M15 6l-6 6 6 6"),
        "forward" | "next" => path!("M9 6l6 6-6 6"),
        "drag" => path!("M8.8 5h.4M14.8 5h.4M8.8 12h.4M14.8 12h.4M8.8 19h.4M14.8 19h.4"),
        _ => unreachable!("unknown glyph: {name}"),
    };
    svg()
        .data(data)
        .size(px(side))
        .flex_none()
        .text_color(rgb(color))
}
