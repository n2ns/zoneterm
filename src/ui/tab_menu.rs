use super::*;
use crate::panes::Direction::{Down, Left, Right, Up};
use crate::shortcuts::Action;
use gpui::{Pixels, Point};

type Handler = fn(&mut Workspace, usize, &mut Window, &mut Context<Workspace>);

impl Workspace {
    pub(super) fn tab_popup_width(&self) -> Pixels {
        let width = if crate::i18n::language() == crate::i18n::Language::En {
            276.
        } else {
            222.
        };
        self.settings().ui_extent(width)
    }

    pub(super) fn context_popup(
        &self,
        menu: &crate::workspace::ContextMenu,
        pos: Point<Pixels>,
        area: layout::Area,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        use crate::workspace::ContextMenu;
        // Keep the menu compact on short windows.
        let row_height = if window.viewport_size().height < px(430.) {
            style::menu::SHORT
        } else {
            style::menu::GROUP
        };
        let item = |icon: &'static str, label: &'static str, enabled: bool| {
            row()
                .id(icon)
                .flex_none()
                .h(self.density().menu_row(px(row_height), self.settings()))
                .px(px(10.))
                .gap(px(10.))
                .rounded(self.density().corner(style::corner::SMALL))
                .text_color(ink.rgb(TEXT))
                .child(ink.glyph(icon, 15., MUTED))
                .child(div().min_w_0().truncate().child(label))
                .when(!enabled, |s| s.opacity(0.4))
                .when(enabled, |s| {
                    s.cursor_pointer().hover(move |s| s.bg(ink.rgb(MENU_HOVER)))
                })
        };
        let popup = div()
            .id("context-popup")
            .w(self.tab_popup_width())
            .max_h(window.viewport_size().height - px(12.))
            .p(self.density().popup_padding())
            .rounded(px(style::corner::POPUP))
            .border_1()
            .border_color(ink.rgb(POPUP_BORDER))
            .bg(ink.rgb(POPUP_BG))
            .shadow_lg()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation());
        let popup = match menu {
            ContextMenu::File(file) => popup.child(
                item(
                    "terminal",
                    tr!("发送到当前终端", "Send to Active Terminal"),
                    file.available(),
                )
                .when(file.available(), |s| {
                    s.on_click(cx.listener(|app, _, win, cx| app.send_tree_file(win, cx)))
                }),
            ),
            ContextMenu::Tab(id) => {
                let id = *id;
                let pinned = self.tabs().is_pinned(id);
                let index = self.panes().index(id);
                let item = |icon, label, enabled, run: Handler| {
                    item(icon, label, enabled).when(enabled, |s| {
                        s.on_click(cx.listener(move |this, _, win, cx| {
                            this.run_tab_menu_item(id, run, win, cx);
                        }))
                    })
                };
                popup
                    .child(item(
                        "edit",
                        Action::Rename.label(),
                        true,
                        |app, id, _, cx| {
                            app.activate(id, cx);
                            app.begin_edit(cx);
                        },
                    ))
                    .child(item(
                        if pinned { "pinned" } else { "pin" },
                        if pinned {
                            tr!("取消固定", "Unpin Tab")
                        } else {
                            tr!("固定标签", "Pin Tab")
                        },
                        true,
                        |app, id, _, _| {
                            app.toggle_tab_pin(id);
                        },
                    ))
                    .child(item(
                        "settings",
                        tr!("终端主题…", "Terminal Theme…"),
                        true,
                        Self::open_tab_theme,
                    ))
                    .child(ink.separator())
                    .when_some(index, |s, index| {
                        let count = self.panes().len();
                        let layout = self.panes().layout();
                        let tools = self.tools_at(id, index, area);
                        let moves = [Left, Right, Up, Down].into_iter().filter_map(|dir| {
                            let enabled = layout.neighbor(index, count, area, dir).is_some();
                            // Keep both slots in a single row or column. Mixed layouts
                            // only need the directions with an actual destination.
                            let axis = if matches!(dir, Left | Right) {
                                layout::Arrangement::Columns
                            } else {
                                layout::Arrangement::Rows
                            };
                            if !enabled
                                && (layout.outer_count(count) != count || layout.mode() != axis)
                            {
                                return None;
                            }
                            let (icon, label, run): (_, _, Handler) = match dir {
                                Left => (
                                    "back",
                                    tr!("移入左侧窗格", "Move to Left Pane"),
                                    |app, id, win, cx| app.merge_neighbor(id, Left, win, cx),
                                ),
                                Right => (
                                    "forward",
                                    tr!("移入右侧窗格", "Move to Right Pane"),
                                    |app, id, win, cx| app.merge_neighbor(id, Right, win, cx),
                                ),
                                Up => (
                                    "chevron-up",
                                    tr!("移入上方窗格", "Move to Pane Above"),
                                    |app, id, win, cx| app.merge_neighbor(id, Up, win, cx),
                                ),
                                Down => (
                                    "down",
                                    tr!("移入下方窗格", "Move to Pane Below"),
                                    |app, id, win, cx| app.merge_neighbor(id, Down, win, cx),
                                ),
                            };
                            Some(item(icon, label, enabled, run))
                        });
                        s.when(!tools.launch, |s| {
                            s.child(item(
                                "plus",
                                Action::New.label(),
                                true,
                                |app, id, win, cx| {
                                    app.activate(id, cx);
                                    let anchor =
                                        Bounds::new(win.mouse_position(), Default::default());
                                    app.new_terminal(
                                        LaunchTarget::Current(app.directory().to_owned()),
                                        anchor,
                                        win,
                                        cx,
                                    );
                                },
                            ))
                        })
                        .when(count > 1 && !tools.zoom, |s| {
                            let (icon, label) = self.zoom_label(id);
                            s.child(item(icon, label, true, Self::zoom_pane))
                        })
                        .child(item(
                            "split",
                            tr!("在右侧新建终端", "New Terminal to the Right"),
                            true,
                            |app, id, win, cx| app.split_in_direction(id, false, win, cx),
                        ))
                        .child(item(
                            "split-down",
                            tr!("在下方新建终端", "New Terminal Below"),
                            true,
                            |app, id, win, cx| app.split_in_direction(id, true, win, cx),
                        ))
                        .child(item(
                            "terminal",
                            tr!("拆出此标签", "Move Tab to New Pane"),
                            self.panes().members(id).len() > 1,
                            |app, id, win, cx| {
                                app.split_current(id, win, cx);
                            },
                        ))
                        .children(moves)
                        .child(item(
                            "collapse",
                            tr!("收起窗格", "Collapse Pane"),
                            count > 1,
                            |app, id, win, cx| app.collapse(id, win, cx),
                        ))
                        .child(ink.separator())
                    })
                    .child(item(
                        "close",
                        panes::close_label(),
                        true,
                        |app, id, _, cx| app.close(id, cx),
                    ))
                    .when(index.is_some(), |s| {
                        s.child(item(
                            "minus",
                            tr!("关闭其他未固定终端", "Close Other Unpinned Terminals"),
                            self.other_unpinned(id).next().is_some(),
                            |app, id, _, _| {
                                app.ask_close(crate::CloseTarget::Others(id));
                            },
                        ))
                    })
                    .when_some(
                        self.tabs().get(id).and_then(Tab::restart_offer),
                        |s, offer| {
                            s.child(ink.separator())
                                .when(offer.thread.is_some(), |s| {
                                    s.child(item(
                                        "refresh",
                                        tr!("恢复 AI 会话", "Resume AI Session"),
                                        !offer.checking(),
                                        |app, id, win, cx| app.restart_ai(id, true, win, cx),
                                    ))
                                })
                                .child(item(
                                    "plus-ai",
                                    tr!("新建 AI 会话", "New AI Session"),
                                    !offer.checking(),
                                    |app, id, win, cx| app.restart_ai(id, false, win, cx),
                                ))
                        },
                    )
            }
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_any_mouse_down(cx.listener(|this, _, win, cx| {
                cx.stop_propagation();
                this.close_context_menu(win, cx);
            }))
            .child(
                gpui::anchored()
                    .position(pos)
                    .snap_to_window_with_margin(gpui::Edges::all(px(6.)))
                    .child(scrollbar::scrolled(ink, popup)),
            )
            .child(dialogs::press_guard(cx))
    }
}
