use super::*;
use crate::{
    settings::FontTarget, shortcuts::Action, tabs::activity, workspace::hosts::HostContext,
};

pub(super) const RAIL_WIDTH: f32 = 48.;
const TOOL_ICON: f32 = 22.;
const TOOL_HEIGHT: f32 = 36.;
const TOOL_GAP: f32 = 10.;
const TOOL_PADDING_Y: f32 = 12.;
const TOOL_INSET: f32 = 7.;
const RAIL_BORDER: f32 = 1.;

pub(crate) const LAYOUT_FROM_BOTTOM: f32 = FOOT + TOOL_PADDING_Y + 2. * TOOL_HEIGHT + TOOL_GAP;

pub(super) fn over_layout_button(p: gpui::Point<gpui::Pixels>, height: gpui::Pixels) -> bool {
    let top = height - px(LAYOUT_FROM_BOTTOM);
    (top..top + px(TOOL_HEIGHT)).contains(&p.y)
        && (px(TOOL_INSET)..px(RAIL_WIDTH - TOOL_INSET - RAIL_BORDER)).contains(&p.x)
}

pub(super) enum SidebarRow<'a> {
    /// The workspaces below are on this host.
    Location(&'a HostContext),
    Folder(ProjectRow<'a>),
    Session(&'a Tab),
}

pub(super) struct ProjectRow<'a> {
    pub index: usize,
    pub root: &'a str,
    pub tabs: &'a [Tab],
    collapsed: bool,
}

pub(super) fn folder_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("/")
}

impl Workspace {
    // Keep render and scroll order aligned after pinning or collapsing a group.
    pub(super) fn sidebar_rows(
        &self,
        include_collapsed: bool,
    ) -> impl Iterator<Item = SidebarRow<'_>> {
        // Workspaces of one host are next to each other. One location needs no heading.
        let mut previous = self.project_roots().next().map(root::host);
        let grouped = self
            .project_roots()
            .any(|root| Some(root::host(root)) != previous);
        if grouped {
            previous = None;
        }
        self.project_roots()
            .enumerate()
            .flat_map(move |(index, root)| {
                let host = root::host(root);
                let heading = (previous.as_ref() != Some(&host))
                    .then(|| SidebarRow::Location(self.hosts().of(root)));
                previous = Some(host);
                let tabs = self.project_tabs(root);
                let collapsed = !include_collapsed && self.sidebar_state().collapsed.contains(root);
                let folder = ProjectRow {
                    index,
                    root,
                    tabs,
                    collapsed,
                };
                let visible = if collapsed { &tabs[..0] } else { tabs };
                heading
                    .into_iter()
                    .chain(std::iter::once(SidebarRow::Folder(folder)))
                    .chain(self.pinned_first(visible).map(SidebarRow::Session))
            })
    }

    fn pinned_first<'a>(&'a self, tabs: &'a [Tab]) -> impl Iterator<Item = &'a Tab> {
        let pinned = move |tab: &&Tab| self.tabs().is_pinned(tab.id);
        tabs.iter()
            .filter(pinned)
            .chain(tabs.iter().filter(move |t| !pinned(t)))
    }

    pub(crate) fn ordered_sessions(&self) -> impl Iterator<Item = usize> {
        let tabs = self
            .project_root()
            .map_or(&[][..], |root| self.project_tabs(root));
        self.pinned_first(tabs).map(|tab| tab.id)
    }

    pub(crate) fn reveal_tab(&self, id: usize) {
        if let Some(index) = self.sidebar_rows(false).position(|item| match item {
            SidebarRow::Location(_) => false,
            SidebarRow::Session(t) => t.id == id,
            SidebarRow::Folder(folder) => {
                folder.collapsed && folder.tabs.iter().any(|t| t.id == id)
            }
        }) {
            self.scroll().scroll_to_item(index);
        }
    }

    pub(crate) fn tab_indicator(&self, tab: &Tab) -> Option<Div> {
        let ink = self.ink();
        if tab.idle.sleeping {
            Some(div().child(ink.glyph("moon", 13., MUTED)))
        } else if tab.has_activity() {
            Some(ink.dot(tab.status))
        } else {
            None
        }
    }

    pub(super) fn collapsed_sidebar_width(&self) -> f32 {
        RAIL_WIDTH
    }

    fn sidebar_extra(&self) -> f32 {
        self.settings()
            .sidebar_size
            .saturating_sub(FontTarget::Sidebar.defaults().1) as f32
    }

    pub(super) fn icon_rail(&self) -> bool {
        self.sidebar_state().hidden && !self.fullscreen_sidebar_visible()
    }

    fn session_height(&self) -> gpui::Pixels {
        px(self.settings().sidebar_size as f32 + 18.)
    }

    pub(super) fn tab_row(
        &self,
        tab: &Tab,
        compact: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let ink = self.ink();
        let font_size = self.settings().sidebar_size as f32;
        let id = tab.id;
        let active = self.tabs().active == Some(id);
        let view = cx.entity();
        let pinned = self.tabs().is_pinned(id);
        let indicator = self.tab_indicator(tab);
        row()
            .id(("tab", id))
            .group("session-line")
            .relative()
            .flex_none()
            .h(self.session_height())
            .w_full()
            .rounded(px(4.))
            .cursor_pointer()
            .text_color(ink.rgb(if tab.exited {
                QUIET
            } else if active {
                TEXT
            } else {
                0xc6c7ce
            }))
            .when(active, |s| s.bg(ink.rgb(0x262b2e)))
            .when(!active, |s| s.hover(move |s| s.bg(ink.rgb(HOVER))))
            .map(|s| draggable(s, tab, true, cx))
            .drag_over::<TerminalDrag>(move |s, drag, _, cx| {
                if drag.from_sidebar
                    && let Some((a, b)) = view.read(cx).tabs().move_indices(drag.id, id)
                {
                    let s = if a < b {
                        s.border_b_2()
                    } else {
                        s.border_t_2()
                    };
                    s.border_color(ink.focus())
                } else {
                    s
                }
            })
            .on_drop(cx.listener(move |this, drag: &TerminalDrag, window, cx| {
                if !drag.from_sidebar {
                    return;
                }
                // GPUI can interpret a few pixels of movement within the same row as a drop.
                if drag.id == id {
                    this.activate(id, cx);
                    this.focus().focus(window, cx);
                } else {
                    this.move_tab(drag.id, id, cx);
                }
            }))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.focus_workspace(window, cx);
                this.activate(id, cx);
                if event.click_count() == 2 {
                    this.begin_edit(cx);
                }
            }))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.is_middle_click() {
                    cx.stop_propagation();
                    this.close(id, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, win, cx| {
                    cx.stop_propagation();
                    this.show_tab_menu(id, event.position, win, cx);
                }),
            )
            .child(ink.session_icon(tab.agent))
            .pl(px(if compact { 10. } else { 28. }))
            .pr(px(4.))
            .gap(px(if compact { 3. } else { 6. }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(font_size))
                    .line_height(px(font_size + 6.))
                    .child(tab.display_name()),
            )
            .when_some(indicator, |s, dot| s.child(dot))
            .child(
                row()
                    .flex_none()
                    .relative()
                    .size(px(22.))
                    .justify_center()
                    .when(pinned, |s| {
                        s.child(
                            div()
                                .absolute()
                                .group_hover("session-line", |s| s.opacity(0.))
                                .child(ink.glyph("pinned", 13., MUTED)),
                        )
                    })
                    .child(
                        row()
                            .id(("row-close", id))
                            .group("tool")
                            .size_full()
                            .justify_center()
                            .rounded(px(4.))
                            .opacity(0.)
                            .group_hover("session-line", |s| s.opacity(1.))
                            .hover(move |s| s.bg(rgb(ink.tool_hover("close"))))
                            .tooltip(|_, cx| cx.new(|_| Tip(panes::close_label().into())).into())
                            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                // The next row moves under the second click of a double click.
                                if e.click_count() <= 1 {
                                    this.close(id, cx);
                                }
                            }))
                            .child(ink.tool_icon("close", CLOSE_GLYPH, ink.color(MUTED))),
                    ),
            )
    }

    pub(super) fn expanded_sidebar_width(&self, width: f32) -> f32 {
        self.sidebar_width(
            width,
            self.sidebar_state().width,
            self.panes().layout().outer_count(self.panes().len()),
        )
    }

    pub(crate) fn sidebar_width(&self, width: f32, preferred: Option<f32>, columns: usize) -> f32 {
        let default = if width < 900. {
            184.
        } else if width < 1080. {
            232.
        } else {
            256.
        };
        let extra = self.sidebar_extra() * 6.;
        // Leave room for both compact settings controls and the terminal columns.
        let reserve = (144. * self.panes().layout().shape(columns).0 as f32).max(420.);
        let minimum = 168.;
        let limit = (width - reserve).max(minimum);
        preferred
            .unwrap_or(default + extra)
            .clamp((minimum + extra).min(limit), limit)
    }

    pub(super) fn sidebar_divider(&self, sidebar: f32, cx: &Context<Self>) -> impl IntoElement {
        let ink = self.ink();
        let dragging = self.sidebar_state().drag_offset.is_some();
        let finish =
            |this: &mut Self, e: &gpui::MouseUpEvent, win: &mut Window, cx: &mut Context<Self>| {
                if let Some(offset) = this.end_sidebar_drag() {
                    this.resize_sidebar(e.position.x - offset, win);
                    cx.stop_propagation();
                    cx.notify();
                }
            };
        div()
            .id("sidebar-divider")
            .group("divider")
            .absolute()
            .occlude()
            .cursor_col_resize()
            .when(!dragging, |s| {
                s.top(px(TITLE))
                    .bottom(px(FOOT))
                    .left(px(sidebar - 4.))
                    .w(px(8.))
            })
            .when(dragging, |s| s.inset_0())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    this.start_sidebar_drag(event.position.x - px(sidebar));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, win, cx| {
                if let Some(offset) = this.sidebar_state().drag_offset {
                    if e.dragging() {
                        this.resize_sidebar(e.position.x - offset, win);
                    } else {
                        this.end_sidebar_drag();
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(finish))
            .on_mouse_up_out(MouseButton::Left, cx.listener(finish))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .w(px(2.))
                    .bg(ink.focus())
                    .when(dragging, |s| {
                        s.left(px(sidebar - 1.)).top(px(TITLE)).bottom(px(FOOT))
                    })
                    .when(!dragging, |s| {
                        s.left(px(3.))
                            .bottom_0()
                            .opacity(0.)
                            .group_hover("divider", |s| s.opacity(1.))
                    }),
            )
    }

    fn location_heading(&self, host: &HostContext, compact: bool) -> Div {
        let ink = self.ink();
        let font_size = self.settings().sidebar_size as f32 - 1.;
        row()
            .flex_none()
            .h(px((font_size + 12.).max(28.)))
            .px(px(if compact { 3. } else { 6. }))
            .gap(px(6.))
            .text_size(px(font_size))
            .text_color(ink.rgb(QUIET))
            .child(ink.glyph(host.icon(), 14., QUIET))
            .child(div().min_w_0().truncate().child(host.label().to_owned()))
            .children(self.connection_dot(host))
    }

    /// Whether the connection to an SSH host is open.
    pub(super) fn connection_dot(&self, host: &HostContext) -> Option<Div> {
        let color = if host.connected()? { MINT } else { QUIET };
        Some(
            div()
                .flex_none()
                .size(px(6.))
                .rounded_full()
                .bg(self.ink().rgb(color)),
        )
    }

    fn directory_row(
        &self,
        project: ProjectRow<'_>,
        compact: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ProjectRow {
            index,
            root,
            tabs,
            collapsed,
        } = project;
        let ink = self.ink();
        let active = self.project_root() == Some(root);
        let font_size = self.settings().sidebar_size as f32;
        let height = (font_size + 10.).max(32.);
        let path: gpui::SharedString = root.to_owned().into();
        let mut line = row()
            .id(("project", index))
            .group("project-line")
            .flex_none()
            .h(px(height));
        let arrow_width = px(if compact { 18. } else { 22. });
        if tabs.is_empty() {
            line = line.pl(arrow_width);
        } else {
            let target = path.clone();
            line = line.child(
                row()
                    .id("collapse-project")
                    .w(arrow_width)
                    .h(px(height - 4.))
                    .flex_none()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(ink.rgb(HOVER)))
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.toggle_group(&target, win, cx);
                    }))
                    .child(ink.glyph(if collapsed { "next" } else { "down" }, 14., QUIET)),
            );
        }

        let summary = if collapsed {
            activity::summary(tabs)
        } else {
            None
        };

        let target = path.clone();
        let label = row()
            .id("select-project")
            .flex_1()
            .min_w_0()
            .h(px(height - 4.))
            .rounded(px(5.))
            .cursor_pointer()
            .text_color(ink.rgb(if active { TEXT } else { MUTED }))
            .hover(move |s| s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT)))
            .on_click(cx.listener(move |this, _, win, cx| {
                this.focus_workspace(win, cx);
                this.switch_project(&target, cx);
            }))
            .when(!compact, |s| {
                s.child(ink.glyph("folder", 15., if active { MINT } else { QUIET }))
            });
        let hint: gpui::SharedString = root::label(root).into();
        let close = path.clone();
        line.pr(px(2.))
            .child(
                label
                    .px(px(if compact { 1. } else { 4. }))
                    .gap(px(5.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(font_size))
                            .line_height(px(font_size + 6.))
                            .truncate()
                            .child(folder_name(root::path(root)).to_owned()),
                    )
                    .when_some(summary, |s, status| s.child(ink.dot(status)))
                    .tooltip(move |_, cx| cx.new(|_| Tip(hint.clone())).into()),
            )
            .child(
                ink.tool(index, "close", tr!("关闭工作区", "Close Workspace"))
                    .size(px(22.))
                    .opacity(0.)
                    .group_hover("project-line", |s| s.opacity(1.))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, win, cx| {
                        this.focus().focus(win, cx);
                        // The next row moves under the second click of a double click.
                        if e.click_count() <= 1 {
                            this.request_close_project(&close, cx);
                        }
                    })),
            )
            .child(self.directory_launch_button(index, root, 24., cx))
    }

    pub(super) fn activity_rail(&self, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let settings = self.overlays().preferences.is_some();
        let panel_visible = !settings && !self.icon_rail();
        use overlays::SidebarView;
        let current = self.sidebar_state().view();
        let button = |icon: &'static str, label: &'static str, active: bool| {
            row()
                .id(icon)
                .group("tool")
                .flex_none()
                .w_full()
                .h(px(TOOL_HEIGHT))
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .when(active, |s| s.bg(ink.rgb(0x262b2e)))
                .when(!active, |s| s.hover(move |s| s.bg(ink.rgb(HOVER))))
                .tooltip(move |_, cx| cx.new(|_| Tip(label.into())).into())
                .child(ink.tool_icon(
                    icon,
                    TOOL_ICON,
                    ink.color(if active { TEXT } else { MUTED }),
                ))
        };
        let view = |icon, label, target| {
            let peek = target == SidebarView::Workspace && self.sidebar_state().peeking;
            button(icon, label, peek || (panel_visible && current == target))
                // Keep tracking the pointer while expanded. Collapsing under a
                // stationary pointer must not look like a new hover.
                .when(target == SidebarView::Workspace && !settings, |s| {
                    s.on_hover(cx.listener(Self::hover_workspace))
                })
                .on_click(cx.listener(move |app, _, win, cx| app.select_sidebar(target, win, cx)))
        };
        let shade = if ink.light { 0.045 } else { 0.15 };
        let rail = div();
        #[cfg(any(test, feature = "window-test"))]
        let rail = {
            let bounds = self.sidebar_state().rail_bounds.clone();
            rail.on_children_prepainted(move |children, _, _| {
                bounds.set(Some(
                    children.try_into().expect("five rail tools and a spacer"),
                ));
            })
        };
        rail.flex()
            .flex_col()
            .flex_none()
            .w(px(RAIL_WIDTH))
            .h_full()
            .gap(px(TOOL_GAP))
            .px(px(TOOL_INSET))
            .py(px(TOOL_PADDING_Y))
            .bg(ink.rgb(PANEL).blend(rgb(0).opacity(shade)))
            .border_r(px(RAIL_BORDER))
            .border_color(ink.rgb(BORDER))
            .child(view(
                "workspace",
                tr!("工作区", "Workspace"),
                SidebarView::Workspace,
            ))
            .child(view(
                "files",
                tr!("目录", "Explorer"),
                SidebarView::Explorer,
            ))
            .child(view(
                "pulse",
                tr!("AI 活动", "AI Activity"),
                SidebarView::Activity,
            ))
            .child(div().flex_1())
            .child(
                button(
                    "layout",
                    tr!("分屏布局", "Pane Layout"),
                    self.overlays().menu == Some(Menu::Layout),
                )
                .on_click(cx.listener(|app, _, win, cx| app.toggle_menu(Menu::Layout, win, cx))),
            )
            .child(
                button("settings", Action::Settings.label(), settings).on_click(cx.listener(
                    move |app, _, win, cx| {
                        if settings {
                            app.focus_workspace(win, cx);
                        } else {
                            app.run_shortcut(Action::Settings, win, cx);
                        }
                    },
                )),
            )
    }

    fn workspace_panel(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let ink = self.ink();
        let compact = width < 176.;
        let inset = if compact { 3. } else { 8. };
        let header = row()
            .flex_none()
            .h(px(HEAD))
            .pl(px(12.))
            .pr(px(inset + 2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(self.settings().sidebar_size as f32))
                    .text_color(ink.rgb(TEXT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tr!("工作区", "Workspace")),
            )
            .child(
                ink.tool(0, "plus", tr!("打开新工作区", "Open New Workspace"))
                    .size(px(24.))
                    .on_click(cx.listener(|app, _, win, cx| app.choose_folder(win, cx))),
            );
        let mut list = div()
            .id("sessions")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(inset));
        for item in self.sidebar_rows(false) {
            list = match item {
                SidebarRow::Location(host) => list.child(self.location_heading(host, compact)),
                SidebarRow::Folder(folder) => list.child(self.directory_row(folder, compact, cx)),
                // The insertion line depends on the current row order,
                // so let GPUI hit-test each frame during a drag.
                SidebarRow::Session(tab) if cx.has_active_drag() => {
                    list.child(self.tab_row(tab, compact, cx))
                }
                SidebarRow::Session(tab) => list.child(
                    Strip::Session {
                        id: tab.id,
                        compact,
                        title: tab.display_name(),
                        agent: tab.agent,
                        status: tab.status,
                        sleeping: tab.idle.sleeping,
                        exited: tab.exited,
                        pinned: self.tabs().is_pinned(tab.id),
                        active: self.tabs().active == Some(tab.id),
                        ink,
                    }
                    .cached(
                        ("session-row", tab.id),
                        gpui::StyleRefinement::default()
                            .w_full()
                            .h(self.session_height())
                            .flex_none(),
                        self.settings(),
                        window,
                        cx,
                    ),
                ),
            };
        }
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(scrollbar::scrolled(ink, list).track(self.scroll()))
    }

    /// Only the workspace list floats. The rail, saved view and terminal bounds stay in place.
    pub(super) fn workspace_peek(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let edge = self.expanded_sidebar_width(f32::from(window.viewport_size().width));
        let width = edge - RAIL_WIDTH;
        let view = cx.entity();
        div()
            .absolute()
            .left(px(RAIL_WIDTH))
            .top(px(TITLE))
            .bottom(px(FOOT))
            .w(px(width))
            .occlude()
            .shadow_lg()
            .font(FontTarget::Sidebar.font(self.settings()))
            .bg(self.ink().rgb(PANEL))
            .child(self.workspace_panel(width, window, cx))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, win, _| {
                        let mouse = view.clone();
                        win.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, win, cx| {
                            let p = e.position;
                            let over_icon = p.x < px(RAIL_WIDTH)
                                && (px(TITLE)..px(TITLE + TOOL_PADDING_Y + TOOL_HEIGHT + TOOL_GAP))
                                    .contains(&p.y);
                            let over_panel = (px(RAIL_WIDTH)..px(edge)).contains(&p.x)
                                && (px(TITLE)..win.viewport_size().height - px(FOOT))
                                    .contains(&p.y);
                            if phase == gpui::DispatchPhase::Capture && !over_icon && !over_panel {
                                mouse.update(cx, Self::dismiss_workspace_peek);
                            }
                        });
                        win.on_mouse_event(move |_: &gpui::MouseExitEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture {
                                view.update(cx, Self::dismiss_workspace_peek);
                            }
                        });
                    },
                )
                .absolute(),
            )
    }

    pub(super) fn sidebar(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let ink = self.ink();
        let rail = self.icon_rail();
        let panel_width = (width - self.collapsed_sidebar_width()).max(0.);
        row()
            .flex_none()
            .w(px(width))
            .h_full()
            .font(FontTarget::Sidebar.font(self.settings()))
            .bg(ink.rgb(PANEL))
            .child(self.activity_rail(cx))
            .when(!rail, |s| {
                let panel = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .border_r_1()
                    .border_color(ink.rgb(BORDER));
                s.child(if self.sidebar_state().activity {
                    panel.child(self.activity_panel(panel_width, cx))
                } else if self.sidebar_state().tree.is_some() && self.project_root().is_none() {
                    panel.child(
                        div()
                            .p(px(10.))
                            .text_color(ink.rgb(MUTED))
                            .child(tr!("没有打开的工作区", "No open workspace")),
                    )
                } else if let Some(tree) = &self.sidebar_state().tree {
                    panel.child(self.directory_tree(tree, panel_width, cx))
                } else {
                    panel.child(self.workspace_panel(panel_width, window, cx))
                })
            })
    }
}
