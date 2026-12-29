use super::*;
use crate::panes::Destination;
use crate::settings::FontTarget;
use crate::workspace::input::Rename;
use gpui::{DispatchPhase, MouseMoveEvent, Pixels};
use std::{cell::Cell, rc::Rc};

pub(super) fn close_label() -> &'static str {
    tr!("关闭终端", "Close Terminal")
}

fn on_name(bounds: Bounds<Pixels>, x: Pixels) -> bool {
    bounds.left() <= x && x < bounds.right()
}

const TOOL_WIDTH: f32 = 28.;
const TOOL_GAP: f32 = 8.;

fn active_edge(ink: Ink, inset: f32, top: f32) -> Div {
    div()
        .absolute()
        .top(px(top))
        .left(px(inset))
        .right(px(inset))
        .h(px(2.))
        .bg(ink.tab_edge())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct PaneTools {
    pub launch: bool,
    split: bool,
    pub zoom: bool,
}

impl PaneTools {
    fn fit(space: f32, multi: bool) -> Self {
        Self {
            launch: space >= 3. * TOOL_WIDTH,
            split: space >= 4. * TOOL_WIDTH,
            zoom: multi && space >= 5. * TOOL_WIDTH,
        }
    }

    fn width(self) -> f32 {
        (2 + self.launch as u8 + self.split as u8 + self.zoom as u8) as f32 * TOOL_WIDTH
    }
}

struct TabBar {
    start: usize,
    count: usize,
    width: f32,
    tools: PaneTools,
}

impl Workspace {
    fn tab_bar_zoom_requested(&self, event: &ClickEvent) -> bool {
        // Windows counts consecutive double-clicks as 1, 2, 3, 4.
        let clicks = event.click_count();
        self.panes().len() > 1 && clicks >= 2 && clicks.is_multiple_of(2)
    }

    fn tab_bar(&self, groups: &crate::panes::Groups, id: usize, rect: layout::Area) -> TabBar {
        let members = groups.members(id);
        let width = rect.width;
        let space = width - tab_gutter(width) * 2. - if rect.left > 0. { 1. } else { 0. };
        // Icons and controls keep their size. Scale only the title allowance,
        // identically for painting, drop hit testing and the insertion preview.
        let scale = self.settings().tab_size as f32 / 13.;
        let min_width = (32. + 58. * scale).round();
        let next = if members.len() > 1 { 24. } else { 0. };
        let tools = PaneTools::fit(space - min_width - TOOL_GAP - next, groups.len() > 1);
        let space = space - tools.width();
        // Below the label padding and fixed controls, keep only More.
        // Close and the other pane actions remain available in its menu.
        if space < TOOL_GAP + next {
            return TabBar {
                start: 0,
                count: 0,
                width: width.max(1.),
                tools,
            };
        }
        // A lone tab owns the entire title area up to the first tool.
        if members.len() == 1 {
            return TabBar {
                start: 0,
                count: 1,
                width: space.max(1.),
                tools,
            };
        }
        let max_width = (54. + 184. * scale).round();
        let space = space - TOOL_GAP;
        let overflow = space < members.len() as f32 * min_width;
        let space = (space - if overflow { 24. } else { 0. }).max(1.);
        let count = members
            .len()
            .min(((space / min_width).floor() as usize).max(1));
        let pos = members.iter().position(|&t| t == id).unwrap();
        let start = pos.saturating_sub(count / 2).min(members.len() - count);
        TabBar {
            start,
            count,
            width: (space / count as f32).min(max_width),
            tools,
        }
    }

    fn tab_label(
        &self,
        id: usize,
        selected: bool,
        width: f32,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tab = self.tabs().get(id).unwrap();
        let ink = self.tab_ink(tab);
        let active = self.active() == Some(id);
        let single = selected && self.panes().members(id).len() == 1;
        let background = ink.color(if active {
            CANVAS
        } else if selected && !single {
            TAB_BG
        } else {
            STRIP
        });
        let pinned = self.tabs().is_pinned(id);
        let renaming = self.text().edit.as_ref().filter(|edit| edit.id == id);
        let name_bounds = Rc::new(Cell::new(Bounds::default()));
        let measured = name_bounds.clone();
        row()
            .id(("terminal-tab", id))
            .map(|button| self.file_target(button, id, cx))
            .when(!single, |s| s.group("pane-tab"))
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(HEAD - TAB_TOP))
            .mt(px(TAB_TOP))
            .pl(px(if width > 130. { 10. } else { 4. }))
            .pr(px(3.))
            .gap(px(if width > 130. { 6. } else { 4. }))
            .overflow_hidden()
            .rounded_t(px(style::corner::TAB))
            .cursor_pointer()
            // A single tab shares the header's idle and hover backgrounds with its tools.
            .when(!single, |s| s.bg(rgb(background)))
            .when(!single && !active, |s| {
                s.hover(move |s| s.bg(ink.rgb(HOVER)))
            })
            .when(
                self.project_tab_count() > 1 && self.panes().layout().zoomed().is_none(),
                |s| draggable(s, tab, false, cx),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, win, cx| {
                if this.tab_bar_zoom_requested(event) {
                    this.zoom_pane(id, win, cx);
                } else {
                    // The first click on another tab only selects it.
                    let rename =
                        this.active() == Some(id) && on_name(name_bounds.get(), event.position().x);
                    this.focus().focus(win, cx);
                    this.activate(id, cx);
                    if rename {
                        this.begin_edit(cx);
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, win, cx| {
                    cx.stop_propagation();
                    this.show_tab_menu(id, event.position, win, cx);
                }),
            )
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.is_middle_click() {
                    cx.stop_propagation();
                    this.close(id, cx);
                }
            }))
            .when(active && !single, |s| s.child(active_edge(ink, 0., 0.)))
            .when(width >= 75., |s| s.child(ink.session_icon(tab.agent)))
            // A place for the status, also without an AI client, so the name never moves.
            .child(
                row()
                    .flex_none()
                    .size(px(14.))
                    .justify_center()
                    .children(self.tab_indicator(tab)),
            )
            .children(renaming.map(|edit| self.rename_field(edit, ink, cx)))
            .when(renaming.is_none(), |s| {
                s.child(
                    div()
                        .flex()
                        .min_w_0()
                        .flex_1()
                        .on_children_prepainted(move |children, _, _| measured.set(children[0]))
                        .text_size(px(self.settings().tab_size as f32))
                        .line_height(px(self.settings().tab_size as f32 + 6.))
                        .text_color(rgb(ink.tab_text(active, background)))
                        .when(single || !active, |s| {
                            let group = if single { "pane-header" } else { "pane-tab" };
                            s.group_hover(group, move |s| {
                                s.text_color(rgb(ink.tab_text(selected, ink.color(HOVER))))
                            })
                        })
                        .when(active, |s| s.font_weight(FontWeight::MEDIUM))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .when(active, |s| s.cursor_text())
                                .child(tab.display_name()),
                        ),
                )
            })
            .when(pinned && width > 92., |s| {
                s.child(ink.glyph("pinned", 12., MUTED))
            })
            .children(drop_files::chips(&tab.view.previews, id, width, cx))
    }

    /// The field that replaces the name in a tab. It stays inside the tab, so nothing moves.
    fn rename_field(&self, edit: &Rename, ink: Ink, cx: &Context<Self>) -> Stateful<Div> {
        let id = edit.id;
        let size = self.settings().tab_size as f32;
        row()
            .id(("rename", id))
            .flex_1()
            .min_w_0()
            .max_w(px(20. * size))
            .h(px((size + 10.).min(HEAD - 4.)))
            // The border and padding surround the name, whose text keeps its place.
            .ml(px(-5.))
            .px(px(4.))
            .overflow_hidden()
            .rounded(px(style::corner::TAB))
            .border_1()
            .border_color(ink.focus())
            .bg(ink.rgb(CANVAS))
            .text_size(px(size))
            .line_height(px(size + 6.))
            .text_color(ink.rgb(TEXT))
            .font_weight(FontWeight::MEDIUM)
            .cursor_text()
            // A press here must not drag the tab.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(
                cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.save_edit(cx)),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, win, cx| {
                cx.stop_propagation();
                // The first click of a double click on the name opened this field.
                if this.tab_bar_zoom_requested(event) && this.rename_selected() {
                    this.zoom_pane(id, win, cx);
                } else if event.click_count() == 1 {
                    this.deselect_rename(cx);
                }
            }))
            .child(self.text_field(
                &edit.text,
                tr!("终端名称", "Terminal name"),
                edit.selected,
                ink,
                cx,
            ))
    }

    pub(super) fn pane(
        &self,
        index: usize,
        rect: layout::Area,
        divider: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let width = rect.width;
        let id = self.panes().visible()[index];
        let tab = self.tabs().get(id).unwrap();
        let ink = self.tab_ink(tab);
        let members = self.panes().members(id);
        let active = self.active() == Some(id);
        let active_header = members.len() == 1 && active;
        let bar = self.tab_bar(self.panes().groups(), id, rect);
        let header = row()
            .id(("header", id))
            .relative()
            .flex_none()
            .h(px(HEAD))
            .w_full()
            .font(FontTarget::Tab.font(self.settings()))
            .bg(ink.rgb(if active_header { CANVAS } else { STRIP }))
            .group("pane-header")
            .when(members.len() == 1, |s| {
                s.hover(move |s| s.bg(ink.rgb(HOVER)))
            })
            .when(bar.count > 0, |s| s.px(px(tab_gutter(width))))
            .children(
                members[bar.start..bar.start + bar.count]
                    .iter()
                    .map(|&t| self.tab_label(t, t == id, bar.width, cx)),
            )
            // Without room for a tab, the field takes the free space of the title.
            .children(
                self.text()
                    .edit
                    .as_ref()
                    .filter(|edit| bar.count == 0 && edit.id == id)
                    .map(|edit| self.rename_field(edit, ink, cx).ml(px(2.))),
            )
            .child(
                div()
                    .id(("tab-bar-space", id))
                    .flex_1()
                    .h_full()
                    .on_click(cx.listener(move |this, event, win, cx| {
                        if this.tab_bar_zoom_requested(event) {
                            this.zoom_pane(id, win, cx);
                        }
                    })),
            )
            // Reserve the same slots during hover, focus changes and tab drags.
            .children((bar.count > 0).then(|| {
                row()
                    .id(("pane-actions", id))
                    .flex_none()
                    .when(!active, |s| {
                        s.opacity(0.).group_hover("pane-header", |s| s.opacity(1.))
                    })
                    .when(members.len() > bar.count, |s| {
                        let next = members
                            [(members.iter().position(|&t| t == id).unwrap() + 1) % members.len()];
                        s.child(
                            ink.tab_tool(
                                id,
                                "forward",
                                tr!("切换到组内下一个标签", "Next Tab in Group"),
                            )
                            .w(px(24.))
                            .on_click(cx.listener(
                                move |this, _, win, cx| {
                                    this.focus().focus(win, cx);
                                    this.activate(next, cx)
                                },
                            )),
                        )
                    })
                    .child(
                        Strip::Tools {
                            ink,
                            id,
                            tools: bar.tools,
                            zoomed: self.panes().layout().zoomed() == Some(id),
                            cwd: tab.cwd.clone(),
                        }
                        .cached(
                            ("tools", id),
                            gpui::StyleRefinement::default()
                                .w(px(bar.tools.width() - TOOL_WIDTH))
                                .h(px(TOOL_WIDTH))
                                .flex_none(),
                            self.settings(),
                            window,
                            cx,
                        ),
                    )
            }))
            .child(Self::measured_button(|bounds| {
                let available = width - if rect.left > 0. { 1. } else { 0. };
                ink.tab_tool(id, "more", tr!("更多操作", "More Actions"))
                    .h(px(TOOL_WIDTH))
                    .w(px(available.clamp(0., TOOL_WIDTH)))
                    .on_click(cx.listener(move |this, _, win, cx| {
                        let bounds = bounds.get();
                        let pos = point(
                            bounds.right() - this.tab_popup_width(),
                            bounds.bottom() + px(4.),
                        );
                        this.show_tab_menu(id, pos, win, cx);
                    }))
            }))
            .when(active_header, |s| {
                s.child(active_edge(ink, tab_gutter(width), TAB_TOP))
            });
        div()
            .id(("pane", id))
            .map(|pane| self.file_target(pane, id, cx))
            .absolute()
            .left(px(rect.left))
            .top(px(rect.top))
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .min_w_0()
            .h(px(rect.height))
            .overflow_hidden()
            .bg(rgb(self.terminal_palette(id).background))
            .border_color(rgb(divider))
            .when(rect.left > 0., |s| s.border_l_1())
            .when(rect.top > 0., |s| s.border_t_1())
            .child(header)
            .child(self.terminal(id, cx))
            .when_some(
                tab.restart_offer().filter(|offer| {
                    offer.visible
                        && self
                            .overlays()
                            .find
                            .as_ref()
                            .is_none_or(|find| find.id != id)
                }),
                |s, offer| s.child(self.restart_bar(id, offer, ink, width, cx)),
            )
            .when(tab.disconnected, |s| {
                s.child(self.reconnect_bar(id, ink, width, cx))
            })
            .when_some(
                self.overlays().find.as_ref().filter(|f| f.id == id),
                |s, find| s.child(self.find_bar(find, ink, width, cx)),
            )
            .when(tab.idle.sleeping, |s| {
                s.child(
                    div()
                        .absolute()
                        .inset_0()
                        .top(px(HEAD))
                        .bg(rgb(self.terminal_palette(id).background))
                        .flex()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .text_color(ink.rgb(MUTED))
                        .child(match self.hosts().of(&tab.directory) {
                            host if host.connecting || !host.loaded => {
                                let alias = host.label();
                                tr_fmt!("正在连接 {alias}…", "Connecting to {alias}…")
                            }
                            _ => tr!("正在恢复会话…", "Restoring session…").into(),
                        }),
                )
            })
    }

    pub(super) fn tools_at(&self, id: usize, index: usize, area: layout::Area) -> PaneTools {
        let count = self.panes().visible().len();
        let rect = self
            .panes()
            .layout()
            .area(index.min(count - 1), count, area.width, area.height);
        self.tab_bar(self.panes().groups(), id, rect).tools
    }

    pub(super) fn zoom_label(&self, id: usize) -> (&'static str, &'static str) {
        if self.panes().zooms(id) {
            ("restore", tr!("恢复分屏布局", "Restore Pane Layout"))
        } else {
            ("maximize", tr!("最大化窗格", "Maximize Pane"))
        }
    }

    pub(super) fn pane_tools(
        &self,
        id: usize,
        tools: PaneTools,
        ink: Ink,
        cx: &Context<Self>,
    ) -> Div {
        let button = |name, hint| ink.tab_tool(id, name, hint).size(px(TOOL_WIDTH));
        row()
            .size_full()
            .when(tools.launch, |s| {
                let cwd = self.tabs().get(id).unwrap().cwd.clone();
                s.child(Self::launch_button(
                    button("plus", tr!("在此窗格新建终端", "New Terminal in This Pane"))
                        .capture_any_mouse_down(cx.listener(
                            move |this, event: &gpui::MouseDownEvent, _, cx| {
                                if matches!(event.button, MouseButton::Left | MouseButton::Right) {
                                    this.activate(id, cx);
                                }
                            },
                        )),
                    LaunchTarget::Current(cwd),
                    cx,
                ))
            })
            .when(tools.split, |s| {
                s.child(
                    button("split", tr!("向右拆分当前窗格", "Split Current Pane Right")).on_click(
                        cx.listener(move |this, _, win, cx| {
                            this.focus().focus(win, cx);
                            this.split_current(id, win, cx);
                        }),
                    ),
                )
            })
            .when(tools.zoom, |s| {
                let (icon, label) = self.zoom_label(id);
                s.child(
                    button(icon, label)
                        .on_click(cx.listener(move |this, _, win, cx| this.zoom_pane(id, win, cx))),
                )
            })
            .child(button("close", close_label()).on_click(cx.listener(
                move |this, event: &ClickEvent, _, cx| {
                    // The next tab moves under the second click of a double click.
                    if event.click_count() <= 1 {
                        this.close(id, cx);
                    }
                },
            )))
    }

    pub(super) fn drop_target(
        &self,
        drag: TerminalDrag,
        window: &Window,
        area: layout::Area,
    ) -> Option<Destination> {
        if self.panes().layout().zoomed().is_some() {
            return None;
        }
        let x = f32::from(window.mouse_position().x) - area.left;
        let y = f32::from(window.mouse_position().y) - area.top;
        let from = self.panes().index(drag.id)?;
        let (index, rect) = (0..self.panes().len()).find_map(|i| {
            let rect = self
                .panes()
                .layout()
                .area(i, self.panes().len(), area.width, area.height);
            ((rect.left..rect.left + rect.width).contains(&x)
                && (rect.top..rect.top + rect.height).contains(&y))
            .then_some((i, rect))
        })?;
        let target = self.panes()[index];
        let members = self.panes().members(target);
        if y - rect.top < HEAD {
            let bar = self.tab_bar(self.panes().groups(), target, rect);
            let offset =
                x - rect.left - tab_gutter(rect.width) - if rect.left > 0. { 1. } else { 0. };
            let boundary = bar.start + ((offset / bar.width).round() as usize).min(bar.count);
            let slot = boundary - usize::from(members[..boundary].contains(&drag.id));
            let pinned = members
                .iter()
                .filter(|&&t| t != drag.id && self.tabs().is_pinned(t))
                .count();
            let slot = if self.tabs().is_pinned(drag.id) {
                slot.min(pinned)
            } else {
                slot.max(pinned)
            };
            return Some(Destination::Merge { target, slot });
        }
        let before = if self.panes().members(drag.id).len() == 1 {
            from > index
        } else if self.panes().layout().mode() == layout::Arrangement::Rows {
            y - rect.top < rect.height * 0.5
        } else {
            x - rect.left < rect.width * 0.5
        };
        Some(Destination::Split { target, before })
    }

    pub(super) fn drop_preview(&self, window: &Window, area: layout::Area) -> Option<Div> {
        let ink = self.ink();
        let drag = self.pointer().drag?;
        let target = self.drop_target(drag, window, area)?;
        let columns = self.panes().plan(drag.id, target)?;
        let index = columns.iter().position(|&id| id == drag.id)?;
        let width = f32::from(window.viewport_size().width);
        let next_sidebar = self.rail_width(width, columns.layout().outer_count(columns.len()));
        let rect = columns
            .layout()
            .area(index, columns.len(), width - next_sidebar, area.height);
        let slot = rect.width;
        // Use the same inset as the final tab highlight.
        // Reserve a left divider after the first column.
        let inset = tab_gutter(slot) + ACCENT_INSET;
        let divider = if rect.left == 0. { 0. } else { 1. };
        let left = next_sidebar - area.left + rect.left + divider + inset;
        let frame_width = (slot - divider - 2. * inset).max(0.);
        if let Destination::Merge { slot, .. } = target {
            let bar = self.tab_bar(columns.groups(), drag.id, rect);
            let (start, highlight) = if bar.count == 0 {
                (left, frame_width)
            } else {
                (left + (slot - bar.start) as f32 * bar.width, bar.width)
            };
            return Some(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(0.)
                    .drag_over::<TerminalDrag>(|s, _, _, _| s.opacity(1.))
                    .child(
                        div()
                            .absolute()
                            .left(px(start))
                            .top(px(rect.top + TAB_TOP + if rect.top > 0. { 1. } else { 0. }))
                            .h(px(HEAD - 1.))
                            .w(px(highlight))
                            .border_l_2()
                            .border_color(ink.focus())
                            .bg(ink.drop_fill(0x30)),
                    )
                    .child(
                        row()
                            .absolute()
                            .left(px(left))
                            .w(px(frame_width))
                            .top(px(rect.top + HEAD))
                            .h(px(30.))
                            .justify_center()
                            .bg(ink.rgb(ACCENT_DEEP))
                            .text_size(self.settings().ui_px(style::text::BODY))
                            .text_color(ink.rgb(MINT))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .child(tr!("移动标签到此处", "Drop tab here")),
                            ),
                    ),
            );
        }
        let inserting = columns.len() > self.panes().len();
        // Draw the preview only over the content.
        Some(
            div()
                .absolute()
                .inset_0()
                .opacity(0.)
                .drag_over::<TerminalDrag>(|s, _, _, _| s.opacity(1.))
                .child(
                    row()
                        .absolute()
                        .top(px(rect.top + HEAD + if rect.top > 0. { 1. } else { 0. }))
                        .bottom(px(area.height - rect.top - rect.height + TAB_TOP))
                        .left(px(left))
                        .w(px(frame_width))
                        .justify_center()
                        .overflow_hidden()
                        .bg(ink.drop_fill(0x22))
                        .border_2()
                        .border_color(ink.focus())
                        .rounded(px(style::corner::CONTROL))
                        .when(frame_width > 104., |s| {
                            s.child(
                                row()
                                    .rounded(px(style::corner::FIELD))
                                    .px(px(if frame_width < 120. { 6. } else { 12. }))
                                    .h(px(34.))
                                    .gap(px(7.))
                                    .bg(ink.rgb(ACCENT_DEEP))
                                    .text_size(self.settings().ui_px(style::text::BODY))
                                    .text_color(ink.rgb(MINT))
                                    .child(ink.glyph(
                                        if inserting { "split" } else { "drag" },
                                        16.,
                                        MINT,
                                    ))
                                    .child(div().min_w_0().truncate().child(if inserting {
                                        tr!("在此分屏", "Split here")
                                    } else {
                                        tr!("移到这里", "Move here")
                                    })),
                            )
                        }),
                ),
        )
    }

    fn terminal(&self, id: usize, cx: &Context<Self>) -> Div {
        let view = cx.entity();
        let tab = self.tabs().get(id).unwrap();
        // The scrollbar is in it, so it covers no text.
        let padding = if self.panes().len() > 2 { 10. } else { 16. };
        let mut panel = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .py(px(12.))
            .px(px(padding))
            .overflow_hidden()
            .cursor(self.terminal_cursor(id))
            .on_any_mouse_down(cx.listener(move |this, e, w, cx| this.mouse_down(id, e, w, cx)))
            // Moves with a button down are handled window-wide below, so a drag keeps working
            // outside the pane.
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, w, cx| {
                if e.pressed_button.is_none() {
                    this.mouse_move(id, e, w, cx)
                }
            }))
            .on_scroll(cx.listener(move |this, e, w, cx| this.wheel(id, e, w, cx)));
        for button in [MouseButton::Left, MouseButton::Middle] {
            panel = panel
                .on_mouse_up(
                    button,
                    cx.listener(move |this, e, w, cx| this.mouse_up(id, e, w, cx)),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(move |this, e, w, cx| this.mouse_up(id, e, w, cx)),
                );
        }
        let bar = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(padding).min(px(scrollbar::WIDTH)))
            .child(scrollbar::scrollbar(
                self.tab_ink(tab),
                scrollbar::Scroller::Terminal(view.clone(), id),
                tab.view.grip.clone(),
            ));
        panel
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let app = view.read(cx);
                        let active = app.active() == Some(id)
                        && !app.overlays().blocks_chrome()
                        // Its keys must not go to an input method.
                        && app.overlays().menu.is_none()
                        && app.overlays().search.is_none()
                        && app.overlays().find.is_none()
                        && app.overlays().preferences.is_none();
                        let drag = view.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                            #[cfg(any(test, feature = "window-test"))]
                            crate::workspace::window_test::session_alerts::isolate_move(
                                e, phase, window, cx,
                            );
                            if phase == DispatchPhase::Bubble && e.pressed_button.is_some() {
                                drag.update(cx, |this, cx| this.mouse_move(id, e, window, cx));
                            }
                        });
                        if active {
                            window.handle_input(
                                app.focus(),
                                ElementInputHandler::new(bounds, view.clone()),
                                cx,
                            );
                        }
                        view.update(cx, |this, cx| {
                            this.paint_terminal(id, bounds, active, window, cx)
                        });
                    },
                )
                .size_full(),
            )
            .child(bar)
    }
}
