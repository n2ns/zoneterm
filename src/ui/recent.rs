use super::*;
use crate::workspace::hosts::HostContext;
use zoneterm_engine::host::Host;

const LIMIT: usize = 8;

/// The recent folders of all locations. Those of one location stay in order, and the first ones
/// of each come first, because only their order within a location is known.
fn merged<'a>(
    hosts: impl Iterator<Item = &'a HostContext>,
) -> Vec<(&'a HostContext, &'a str, bool)> {
    let mut rows = Vec::new();
    for host in hosts {
        let pinned = host.pinned.iter().map(String::as_str);
        rows.extend(
            pinned
                .enumerate()
                .map(|(rank, dir)| (false, rank, host, dir)),
        );
        rows.extend(
            host.unpinned()
                .enumerate()
                .map(|(rank, dir)| (true, rank, host, dir.as_str())),
        );
    }
    rows.sort_by_key(|(unpinned, rank, ..)| (*unpinned, *rank));
    rows.truncate(LIMIT);
    rows.into_iter()
        .map(|(unpinned, _, host, dir)| (host, dir, !unpinned))
        .collect()
}

/// The folder that `dir` is in, as the user reads it. The name of `dir` stands before it.
fn parent(host: &Host, dir: &str) -> String {
    match dir.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) if *host == Host::Windows => String::new(),
        Some(("", _)) => "/".into(),
        Some((parent, _)) => root::folder(host, parent),
        None => String::new(),
    }
}

impl Workspace {
    pub(super) fn recent_list(&self, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let rows = merged(self.hosts().locations());
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                row()
                    .flex_none()
                    .px(px(10.))
                    .h(px(25.).max(self.settings().ui_px(21.)))
                    .gap_2()
                    .text_color(ink.rgb(MUTED))
                    .text_size(self.settings().ui_px(style::text::SMALL))
                    .child(ink.glyph("recent", 14., MUTED))
                    .child(tr!("最近打开", "Recent Folders"))
                    .child(div().flex_1().h(px(1.)).bg(ink.rgb(BORDER))),
            )
            .when(rows.is_empty(), |s| {
                s.child(
                    div()
                        .px(px(10.))
                        .py(px(8.))
                        .text_size(self.settings().ui_px(style::text::BODY))
                        .text_color(ink.rgb(MUTED))
                        .child(tr!("还没有打开过目录", "No folders opened yet")),
                )
            })
            .children(
                rows.into_iter()
                    .enumerate()
                    .map(|(i, (host, dir, pinned))| {
                        let target = root::join(&host.id, dir);
                        let pin = (host.id.clone(), dir.to_owned());
                        let forget = pin.clone();
                        let shown = parent(&host.id, dir);
                        row()
                            .id(("recent", i))
                            .group("recent")
                            .flex_none()
                            .h(px(40.))
                            .w_full()
                            .rounded(px(style::corner::CONTROL))
                            .pr(px(4.))
                            .hover(move |s| s.bg(ink.rgb(HOVER)))
                            .child(
                                row()
                                    .id(("open-recent", i))
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .px(px(10.))
                                    .gap(px(12.))
                                    .cursor_pointer()
                                    .text_size(self.settings().ui_px(style::text::BODY))
                                    .text_color(ink.rgb(TEXT))
                                    .on_click(cx.listener(move |this, _, win, cx| {
                                        this.focus().focus(win, cx);
                                        this.open_recent(target.clone(), win, cx);
                                    }))
                                    .child(ink.glyph("folder", 15., MUTED))
                                    .child(
                                        // The widths depend on the list alone, so the columns
                                        // of all rows line up.
                                        div()
                                            .flex_none()
                                            .w(gpui::relative(0.3))
                                            .truncate()
                                            .child(sidebar::folder_name(dir).to_owned()),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .text_size(self.settings().ui_px(style::text::SMALL))
                                            .text_color(ink.rgb(MUTED))
                                            .child(shown),
                                    )
                                    .child(
                                        row()
                                            .flex_none()
                                            .w(gpui::relative(0.24))
                                            .min_w(self.settings().ui_extent(70.))
                                            .max_w(self.settings().ui_extent(110.))
                                            .gap(px(5.))
                                            .text_size(self.settings().ui_px(style::text::SMALL))
                                            .text_color(ink.rgb(MUTED))
                                            .child(ink.glyph(host.icon(), 13., MUTED))
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .child(host.label().to_owned()),
                                            ),
                                    ),
                            )
                            .child(
                                ink.tool(i, "close", tr!("从列表移除", "Remove from List"))
                                    .opacity(0.)
                                    .group_hover("recent", |s| s.opacity(1.))
                                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                                        // The next folder moves under the second click of a
                                        // double click.
                                        if e.click_count() <= 1 {
                                            this.forget_dir(&forget.0, &forget.1, cx);
                                        }
                                    })),
                            )
                            .child(
                                row()
                                    .id(("pin-recent", i))
                                    .size(px(TOOL_SIDE))
                                    .flex_none()
                                    .justify_center()
                                    .rounded(px(style::corner::ROW))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(ink.rgb(SELECTED)))
                                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                                        // As above, because pinned folders come first.
                                        if e.click_count() <= 1 {
                                            this.toggle_pin(&pin.0, &pin.1, cx);
                                        }
                                    }))
                                    .child(if pinned {
                                        ink.glyph("pinned", 15., MINT)
                                    } else {
                                        ink.glyph("pin", 15., QUIET)
                                    }),
                            )
                    }),
            )
    }
}

#[test]
fn recent_folders_of_all_locations_share_one_list() {
    let host = |name: &str, pinned: &[&str], recent: &[&str]| {
        let mut host = HostContext::default();
        host.id = Host::from_name(name);
        host.pinned = pinned.iter().map(|s| s.to_string()).collect();
        host.recent = recent.iter().map(|s| s.to_string()).collect();
        host
    };
    let hosts = [
        host("Ubuntu", &[], &["/a", "/b", "/c"]),
        host("ssh:dev", &["/pin"], &["/a", "/pin"]),
    ];
    let rows: Vec<_> = merged(hosts.iter())
        .into_iter()
        .map(|(host, dir, pinned)| (host.label(), dir, pinned))
        .collect();
    assert_eq!(
        rows,
        [
            ("dev", "/pin", true),
            ("Ubuntu", "/a", false),
            ("dev", "/a", false),
            ("Ubuntu", "/b", false),
            ("Ubuntu", "/c", false),
        ]
    );
    // Pins of a location neither hide its recent folders nor put them behind those of others.
    let hosts = [
        host("Ubuntu", &["/1", "/2", "/3", "/4", "/5"], &["/a", "/b"]),
        host("ssh:dev", &[], &["/x", "/y", "/z"]),
    ];
    let rows = merged(hosts.iter());
    let recent: Vec<_> = rows.iter().skip(5).map(|(_, dir, _)| *dir).collect();
    assert_eq!(recent, ["/a", "/x", "/b"]);
    assert_eq!(
        merged([host("Mac", &[], &["1", "2", "3", "4", "5", "6"])].iter()).len(),
        6
    );
}

#[test]
fn a_recent_folder_stands_beside_the_one_it_is_in() {
    let ubuntu = Host::Wsl("Ubuntu".into());
    for (host, dir, expected) in [
        (ubuntu.clone(), "/home/me/a b", "/home/me"),
        (ubuntu.clone(), "/srv", "/"),
        (ubuntu.clone(), "/", ""),
        (Host::Windows, "/D:/work/app", r"D:\work"),
        (Host::Windows, "/D:/work", r"D:\"),
        (Host::Windows, "/D:", ""),
    ] {
        assert_eq!(parent(&host, dir), expected, "{dir}");
    }
}
