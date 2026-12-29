use super::*;
use crate::workspace::sidebar::SidebarRow;

pub(crate) const RIGHT: f32 = inbox::RIGHT + inbox::WIDTH + FOOT_GAP;
pub(crate) const COUNT_WIDTH: f32 = 100.;

impl Workspace {
    pub(super) fn terminals_popup(&self, window: &Window, cx: &Context<Self>) -> Div {
        let max = (f32::from(window.viewport_size().height) - TITLE - FOOT - 32.).min(460.);
        self.menu_frame(window, cx)
            .right(px(RIGHT))
            .w(self.settings().ui_extent(340.))
            .p(self.density().popup_padding(6.))
            .child(self.terminal_list(max, cx))
    }

    fn terminal_list(&self, max: f32, cx: &Context<Self>) -> scrollbar::Scrolled {
        let ink = self.ink();
        let density = self.density();
        let mut first = true;
        let mut list = div().id("terminal-list").max_h(px(max));
        // Include terminals in collapsed directories and use the
        // same pinned order as the sidebar and terminal cycling.
        for entry in self.sidebar_rows(true) {
            match entry {
                SidebarRow::Location(_) => {}
                SidebarRow::Folder(folder) => {
                    if folder.tabs.is_empty() {
                        continue;
                    }
                    let path: gpui::SharedString = root::label(folder.root).into();
                    let line = if std::mem::take(&mut first) {
                        row()
                    } else {
                        density.line_above(row(), ink)
                    };
                    list = list.child(
                        line.id(("terminal-folder", folder.index))
                            .h(density.menu_row(px(style::menu::GROUP), self.settings()))
                            .px(px(9.))
                            .gap(px(7.))
                            .text_size(self.settings().ui_px(style::text::SMALL))
                            .text_color(ink.rgb(MUTED))
                            .child(ink.glyph("folder", 14., MUTED))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis_start()
                                    .child(path.clone()),
                            )
                            .tooltip(move |_, cx| cx.new(|_| Tip(path.clone())).into()),
                    );
                }
                SidebarRow::Session(tab) => {
                    let id = tab.id;
                    let current = Some(id) == self.active();
                    list = list.child(
                        row()
                            .id(("switch-terminal", id))
                            .h(density.menu_row(px(style::menu::ENTRY), self.settings()))
                            .pl(px(20.))
                            .pr(px(10.))
                            .gap(px(9.))
                            .rounded(density.corner(style::corner::ROW))
                            .text_size(self.settings().ui_px(style::text::NAME))
                            .text_color(ink.rgb(if tab.exited { QUIET } else { TEXT }))
                            .cursor_pointer()
                            .when(current, |s| s.bg(ink.rgb(SELECTED)))
                            .hover(move |s| s.bg(ink.rgb(HOVER)))
                            .child(ink.session_icon(tab.agent))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(tab.display_name()),
                            )
                            .when(self.tabs().is_pinned(id), |s| {
                                s.child(ink.glyph("pinned", 12., MUTED))
                            })
                            .children(self.tab_indicator(tab))
                            .when(current, |s| s.child(ink.glyph("check", 15., MINT)))
                            .on_click(cx.listener(move |app, _, win, cx| {
                                app.switch_from_menu(id, win, cx);
                            })),
                    );
                }
            }
        }
        scrollbar::scrolled(ink, list)
    }
}
