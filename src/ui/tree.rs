//! A read-only tree beside the terminal panes. Only visible rows build UI elements.
use super::*;
use crate::workspace::tree::DirectoryTree;

const TOOL_SIZE: f32 = 22.;

impl Workspace {
    fn branch_row(
        &self,
        tree: &DirectoryTree,
        index: usize,
        width: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ink = self.ink();
        let nodes = &tree.model.rows;
        let node = &nodes[index];
        let empty = node.expanded
            && !node.loading
            && nodes
                .get(index + 1)
                .is_none_or(|next| next.depth <= node.depth);
        let label = if node.loading {
            format!("{} …", node.label())
        } else if let Some(error) = &node.error {
            format!("{} · {error}", node.label())
        } else if empty {
            format!(
                "{} · {}",
                node.label(),
                tr!("无可见项目", "No visible items")
            )
        } else {
            node.label().to_owned()
        };
        let icon = if node.is_dir {
            ink.glyph(if node.expanded { "down" } else { "next" }, 16., MUTED)
        } else {
            file_icon::file_icon(ink, node.label())
        };
        // Leave room for the icon, label and launch button even on deep paths.
        let font_size = self.settings().sidebar_size as f32;
        let max_indent = (width - 30. - scrollbar::WIDTH - TOOL_SIZE - 4. * font_size).max(0.);
        let indent = (node.depth.saturating_sub(1) as f32 * 14.).min(max_indent);
        row()
            .id(("branch", index))
            .group("branch-row")
            .h(px(self.density().file(font_size)))
            .w_full()
            .pl(px(8. + indent))
            // The scrollbar must not cover the button.
            .pr(px(scrollbar::WIDTH))
            .rounded(self.density().corner(style::corner::SMALL))
            .when(!node.is_dir, |s| {
                let path = gpui::SharedString::from(node.path.clone());
                let file = path.clone();
                s.cursor_pointer()
                    .when(
                        self.overlays()
                            .preview
                            .as_ref()
                            .is_some_and(|p| p.path == path),
                        |s| s.bg(ink.rgb(HOVER)),
                    )
                    .on_click(cx.listener(move |app, _, win, cx| {
                        app.preview_file(file.clone(), win, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |app, event: &gpui::MouseDownEvent, win, cx| {
                            cx.stop_propagation();
                            app.show_file_menu(path.clone(), event.position, win, cx);
                        }),
                    )
            })
            .hover(move |s| s.bg(ink.rgb(HOVER)))
            .child(
                row()
                    .id(("branch-label", index))
                    .min_w_0()
                    .flex_1()
                    .h_full()
                    .gap(px(5.))
                    .when(node.is_dir, |s| {
                        s.cursor_pointer().on_click(
                            cx.listener(move |app, _, _, cx| app.toggle_branch(index, cx)),
                        )
                    })
                    .child(icon)
                    .child(div().flex_1().min_w_0().truncate().child(label)),
            )
            .when(node.is_dir, |s| {
                s.child(
                    self.directory_launch_button(
                        index,
                        &root::join(&self.host().id, &node.path),
                        TOOL_SIZE,
                        cx,
                    )
                    .opacity(0.)
                    .group_hover("branch-row", |s| s.opacity(1.)),
                )
            })
    }

    pub(super) fn directory_tree(
        &self,
        tree: &DirectoryTree,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let root = &tree.model.rows[0];
        let tool = |icon, hint| ink.tool(0, icon, hint).size(px(TOOL_SIZE));
        let header = self
            .density()
            .line_below(row(), ink)
            .h(px(HEAD))
            .flex_none()
            .pl(px(10.))
            .pr(px(4.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    // The list of drives has no name of its own.
                    .child(if root.path == "/" {
                        root::folder(&self.host().id, "/")
                    } else {
                        sidebar::folder_name(&root.path).to_owned()
                    }),
            )
            .when(root.path != "/", |s| {
                s.child(
                    tool("up", tr!("上级目录", "Parent Folder"))
                        .on_click(cx.listener(|app, _, _, cx| app.tree_up(cx))),
                )
            })
            // The list of drives is not a folder.
            .when(
                root.path != "/" || self.host().id != zoneterm_engine::host::Host::Windows,
                |s| {
                    s.child(self.directory_launch_button(
                        0,
                        &root::join(&self.host().id, &root.path),
                        TOOL_SIZE,
                        cx,
                    ))
                },
            )
            .child(
                tool("refresh", tr!("刷新", "Refresh"))
                    .on_click(cx.listener(|app, _, _, cx| app.refresh_tree(cx))),
            )
            .child(
                tool("collapse-all", tr!("全部折叠", "Collapse All"))
                    .on_click(cx.listener(|app, _, _, cx| app.collapse_branches(cx))),
            );
        let count = tree.model.rows.len() - 1;
        let size = self.settings().sidebar_size as f32;
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .text_color(ink.rgb(TEXT))
            .text_size(px(size))
            .line_height(px(size + 6.))
            .child(header)
            .when(count == 0, |s| {
                let label = if root.loading {
                    tr!("正在读取目录…", "Loading folders…")
                } else {
                    root.error
                        .as_deref()
                        .unwrap_or(tr!("没有可见项目", "No visible items"))
                };
                s.child(
                    div()
                        .px(px(10.))
                        .py(px(6.))
                        .text_color(ink.rgb(MUTED))
                        .child(label.to_owned()),
                )
            })
            .when(count > 0, |s| {
                s.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(scrollbar::rows(
                            ink,
                            "directory-tree-rows",
                            gpui::uniform_list(
                                "directory-tree",
                                count,
                                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                                    let Some(tree) = &app.sidebar_state().tree else {
                                        return Vec::new();
                                    };
                                    range
                                        .map(|i| app.branch_row(tree, i + 1, width, cx))
                                        .collect::<Vec<_>>()
                                }),
                            ),
                        )),
                )
            })
    }
}
