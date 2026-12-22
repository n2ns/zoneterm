use super::*;
use crate::{
    Status,
    i18n::{Language, language},
    shortcuts::Action,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    // The title-bar menus, which macOS shows in the menu bar instead.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    File,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Edit,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    View,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Help,
    Layout,
    Tasks(Status),
    Inbox,
    Terminals,
}

impl Menu {
    pub(crate) fn in_footer(self) -> bool {
        matches!(self, Self::Inbox | Self::Terminals)
    }
}

// macOS shows these commands in the menu bar instead (`app_menu`).
#[cfg(windows)]
const MENUS: [(Menu, &str, &str); 4] = [
    (Menu::File, "文件", "File"),
    (Menu::Edit, "编辑", "Edit"),
    (Menu::View, "视图", "View"),
    (Menu::Help, "帮助", "Help"),
];
#[cfg(target_os = "macos")]
const MENUS: [(Menu, &str, &str); 0] = [];
// On macOS the brand area leaves room for the system window buttons.
const BRAND_WIDTH: f32 = if cfg!(target_os = "macos") { 78. } else { 46. };
const START: f32 = BRAND_WIDTH + 2.;
pub(super) const BUTTON: f32 = 32.;
const SEARCH_GAP: f32 = 4.;
// Separates the Windows caption buttons, which macOS does not draw.
const SEPARATOR: f32 = if cfg!(windows) { 21. } else { 0. };
pub(super) const TOOLS: f32 = window_controls::WIDTH + SEPARATOR;
pub(super) const COMPACT: f32 = 816.;

pub(super) fn brand() -> Div {
    row()
        .flex_none()
        .w(px(BRAND_WIDTH))
        .h_full()
        .justify_center()
        .window_control_area(gpui::WindowControlArea::Drag)
        .when(cfg!(windows), |s| s.child(app_icon(24.)))
}

impl Workspace {
    // Both edge panels float above the panes so they never resize a PTY.
    pub(super) fn fullscreen_chrome(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use overlays::FullscreenPanel::{Sidebar, TitleBar};
        let view = cx.entity();
        let width = self.expanded_sidebar_width(f32::from(window.viewport_size().width));
        let bottom = window.viewport_size().height - px(FOOT);
        div()
            .absolute()
            .top_0()
            .left_0()
            .bottom(px(FOOT))
            .w_full()
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, win, _| {
                        let mouse = view.clone();
                        win.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, _, cx| {
                            if phase != gpui::DispatchPhase::Capture || e.pressed_button.is_some() {
                                return;
                            }
                            let overlays = mouse.read(cx).overlays();
                            let current = overlays.revealed;
                            let p = e.position;
                            let panel =
                                if current == Some(Sidebar) && p.x < px(width) && p.y < bottom {
                                    Some(Sidebar)
                                } else if current == Some(TitleBar) && p.y < px(TITLE) {
                                    Some(TitleBar)
                                } else if overlays.menu.is_some() {
                                    None
                                } else if p.y < px(3.) {
                                    Some(TitleBar)
                                } else if p.x < px(3.) && p.y < bottom {
                                    Some(Sidebar)
                                } else {
                                    None
                                };
                            if panel != current {
                                mouse.update(cx, |this, cx| this.reveal_panel(panel, cx));
                            }
                        });
                        win.on_mouse_event(move |_: &gpui::MouseExitEvent, phase, _, cx| {
                            if phase == gpui::DispatchPhase::Capture {
                                view.update(cx, |this, cx| this.reveal_panel(None, cx));
                            }
                        });
                    },
                )
                .absolute(),
            )
            .when(self.fullscreen_titlebar_visible(), |s| {
                s.child(self.title_bar(window, cx).occlude().shadow_md())
            })
            .when(self.fullscreen_sidebar_visible(), |s| {
                s.child(self.sidebar(width, window, cx).occlude().shadow_lg())
            })
    }

    fn menu_width(&self, window: &Window) -> f32 {
        // Keep enough room for the search button and four simultaneous AI states.
        let width = f32::from(window.viewport_size().width);
        let compact = width < COMPACT;
        let minimum = if compact { 38. } else { 56. };
        let reserve = if compact { 670. } else { COMPACT };
        let available = minimum + (width - reserve).max(0.) / MENUS.len() as f32;
        let desired = minimum + self.settings().ui_size.saturating_sub(14) as f32 * 2.;
        desired.min(available)
    }

    pub(super) fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let ink = self.ink();
        let width = f32::from(window.viewport_size().width);
        let navigation_end = START + self.menu_width(window) * MENUS.len() as f32;
        let left = navigation_end + 2. * BUTTON + SEARCH_GAP;
        let cwd = self
            .current()
            .map(|tab| tab.cwd.as_str())
            .filter(|path| !path.is_empty());
        // Keep the path suffix visible even when the menus grow at larger font sizes.
        let min_search = if cwd.is_some() { 104. } else { BUTTON };
        let right = TOOLS + self.activity_width(window);
        let search_width = (width - 2. * left.max(right) - 24.).clamp(min_search, 396.);
        let full_search = if language() == Language::En {
            194.
        } else {
            144.
        };
        let full_search = f32::from(self.settings().ui_extent(full_search));
        // At minimum width a centered search box would push the caption buttons offscreen.
        let search_gap = ((width - search_width) / 2. - left)
            .min(width - left - right - search_width - SEARCH_GAP)
            .max(SEARCH_GAP);
        row()
            .w_full()
            .h(px(TITLE))
            .flex_none()
            .bg(ink.rgb(TITLE_BG))
            .pl(px(2.))
            .child(brand())
            .child(
                Strip::Navigation {
                    ink,
                    menu: self.overlays().menu,
                    compact: width < COMPACT,
                }
                .cached(
                    "navigation",
                    gpui::StyleRefinement::default()
                        .w(px(navigation_end - START))
                        .h_full()
                        .flex_none(),
                    self.settings(),
                    window,
                    cx,
                ),
            )
            .child(window_controls::drag_region().flex_none().w(px(search_gap)))
            .children(
                [
                    ("back", tr!("上一个工作区", "Previous Workspace"), false),
                    ("forward", tr!("下一个工作区", "Next Workspace"), true),
                ]
                .map(|(name, hint, forward)| {
                    let target = self.adjacent_project(forward);
                    ink.tool(0, name, hint)
                        .size(px(BUTTON))
                        .when(target.is_none(), |s| s.opacity(0.36).cursor_default())
                        .when_some(target, |s, index| {
                            s.on_click(cx.listener(move |this, _, win, cx| {
                                this.focus_workspace(win, cx);
                                this.switch_project_index(index, cx);
                            }))
                        })
                }),
            )
            .child(
                row()
                    .id("session-search")
                    .group("tool")
                    .ml(px(SEARCH_GAP))
                    .w(px(search_width))
                    .min_w(px(BUTTON))
                    .h(px(28.))
                    .justify_center()
                    .gap(px(7.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(ink.rgb(BORDER))
                    .bg(ink.rgb(0x222329))
                    .text_color(ink.rgb(MUTED))
                    .text_size(self.settings().ui_px(12.))
                    .cursor_pointer()
                    .hover(move |s| s.border_color(ink.rgb(QUIET)).text_color(ink.rgb(TEXT)))
                    .on_click(cx.listener(|this, _, win, cx| this.open_search(win, cx)))
                    .child(ink.tool_icon("search", TOOL_GLYPH, ink.color(MUTED)))
                    .when_some(cwd, |s, path| {
                        s.pl(px(8.))
                            .pr(px(2.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_ellipsis_start()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(path.to_owned()),
                            )
                            .child(
                                ink.tool(
                                    0,
                                    "copy",
                                    tr!("复制当前目录路径", "Copy current directory path"),
                                )
                                .size(px(24.))
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.copy_current_directory(cx);
                                    },
                                )),
                            )
                    })
                    .when(cwd.is_none(), |s| {
                        if search_width >= full_search {
                            s.child(Action::Search.label())
                        } else if search_width >= f32::from(self.settings().ui_extent(76.)) {
                            s.child(tr!("搜索", "Search"))
                        } else {
                            s
                        }
                    }),
            )
            .child(window_controls::drag_region())
            .child(self.activity_buttons(window, cx))
            .when(cfg!(windows), |s| {
                s.child(
                    row()
                        .flex_none()
                        .w(px(SEPARATOR))
                        .h_full()
                        .justify_center()
                        .window_control_area(gpui::WindowControlArea::Drag)
                        .child(div().w(px(1.)).h(px(14.)).bg(ink.rgb(BORDER))),
                )
            })
            .child(window_controls::controls(window, ink, cx))
    }

    pub(super) fn navigation(&self, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        row().size_full().children(MENUS.map(|(menu, zh, en)| {
            row()
                .id(en)
                .w(px(self.menu_width(window)))
                .h(px(28.))
                .flex_none()
                .rounded(px(5.))
                .justify_center()
                .text_size(
                    self.settings()
                        .ui_px(14.)
                        .min(px(self.menu_width(window) / 2.55)),
                )
                .line_height(px(24.))
                .text_color(ink.rgb(0xc6c7ce))
                .hover(move |s| s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT)))
                .when(self.overlays().menu == Some(menu), |s| {
                    s.bg(ink.rgb(0x34353a)).text_color(ink.rgb(TEXT))
                })
                .on_click(cx.listener(move |this, _, win, cx| this.toggle_menu(menu, win, cx)))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.overlays().menu != Some(menu)
                        && MENUS.iter().any(|(m, ..)| this.overlays().menu == Some(*m))
                    {
                        this.hover_menu(menu, cx);
                    }
                }))
                .child(match language() {
                    Language::Zh => zh,
                    Language::En => en,
                })
        }))
    }

    pub(super) fn menu_frame(&self, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let width = self.menu_width(window);
        let tools_end = window.viewport_size().width - px(TOOLS);
        let tools_start = tools_end - px(self.activity_width(window));
        let frame = div().absolute();
        let frame = match self.overlays().menu {
            Some(Menu::Layout) => frame.bottom(px(sidebar::LAYOUT_FROM_BOTTOM + 4.)),
            Some(m) if m.in_footer() => frame.bottom(px(FOOT + 4.)),
            _ => frame.top(px(TITLE)),
        };
        frame
            .bg(ink.rgb(POPUP_BG))
            .border_1()
            .border_color(ink.rgb(0x393a40))
            .rounded(px(8.))
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(
                cx.listener(move |this, event: &gpui::MouseDownEvent, win, cx| {
                    let p = event.position;
                    let size = win.viewport_size();
                    if p.y >= size.height - px(FOOT) {
                        let bell = size.width - px(inbox::RIGHT);
                        let count = size.width - px(terminals::RIGHT);
                        if (bell - px(inbox::WIDTH)..bell).contains(&p.x)
                            || (!this.tabs().is_empty()
                                && (count - this.settings().ui_extent(terminals::COUNT_WIDTH)
                                    ..count)
                                    .contains(&p.x))
                        {
                            return;
                        }
                    }
                    let rail = !this.fullscreen() || this.fullscreen_sidebar_visible();
                    if rail && sidebar::over_layout_button(p, size.height) {
                        return;
                    }
                    let over_menu =
                        p.x >= px(START) && p.x < px(START + width * MENUS.len() as f32);
                    let over_tools = p.x >= tools_start && p.x < tools_end;
                    if p.y >= px(TITLE) || !(over_menu || over_tools) {
                        this.close_menu(cx);
                    }
                }),
            )
    }

    /// Whether a menu command applies now. The macOS menu bar uses the same rules.
    pub(crate) fn menu_enabled(&self, action: Action) -> bool {
        let active = self.tabs().active.is_some();
        match action {
            Action::Close
            | Action::Rename
            | Action::Paste
            | Action::Handoff
            | Action::Find
            | Action::Split
            | Action::Columns
            | Action::Rows
            | Action::Grid => active,
            Action::ToggleSidebar => !self.fullscreen(),
            Action::Open => self.ssh_alias().is_none(),
            Action::Collapse => self.panes().len() > 1,
            Action::Next => self.project_tab_count() > 1,
            Action::NextCompleted => self.next_completed().is_some(),
            Action::NextPending => self.next_pending().is_some(),
            _ => true,
        }
    }

    pub(super) fn menu_popup(&self, menu: Menu, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let key = |action| self.settings().shortcuts.key(action);
        let invoke = |action| {
            cx.listener(move |app, _: &ClickEvent, win, cx| {
                app.run_menu_command(action, win, cx);
            })
        };
        let popup = || {
            let width = if language() == Language::En {
                308.
            } else {
                252.
            };
            let width = f32::from(self.settings().ui_extent(width));
            let left = MENUS
                .iter()
                .position(|(m, ..)| *m == menu)
                .map_or(px(8.), |i| px(START + self.menu_width(window) * i as f32));
            self.menu_frame(window, cx)
                .left(
                    left.min(window.viewport_size().width - px(width + 4.))
                        .max(px(4.)),
                )
                .w(px(width))
                .p(px(4.))
        };
        let shortcut = |hint: &str| {
            div()
                .flex_none()
                .text_size(self.settings().ui_px(12.))
                .text_color(ink.rgb(MUTED))
                .child(hint.to_owned())
        };
        let line = |label: &'static str, hint: &str| {
            row()
                .h(px(32.))
                .px(px(10.))
                .gap(px(6.))
                .justify_between()
                .text_color(ink.rgb(TEXT))
                .child(div().min_w_0().truncate().child(label))
                .child(shortcut(hint))
        };
        let item = |action: Action, enabled: bool| {
            let label = match action {
                Action::ToggleSidebar if self.sidebar_state().hidden => {
                    tr!("展开侧边栏", "Show Sidebar")
                }
                Action::ToggleSidebar => tr!("收起侧边栏", "Hide Sidebar"),
                Action::Fullscreen if self.fullscreen() => tr!("退出全屏", "Exit Full Screen"),
                _ => action.label(),
            };
            line(label, key(action))
                .id(("menu-action", action as usize))
                .rounded(px(4.))
                .when(!enabled, |s| s.opacity(0.38))
                .when(enabled, |s| {
                    s.hover(move |s| s.bg(ink.rgb(0x36373d)))
                        .on_click(invoke(action))
                })
        };
        let active = self.tabs().active.is_some();
        let item = |action| item(action, self.menu_enabled(action));
        match menu {
            Menu::Terminals => self.terminals_popup(window, cx),
            Menu::Tasks(status) => self.tasks_popup(status, window, cx),
            Menu::Inbox => self.inbox_popup(window, cx),
            Menu::File => popup()
                .child(item(Action::New))
                .child(item(Action::Open))
                .child(item(Action::Connect))
                .child(item(Action::Settings))
                .child(item(Action::History))
                .child(item(Action::Close)),
            Menu::Edit => popup()
                .child(item(Action::Rename))
                .child(item(Action::Paste))
                .child(item(Action::Handoff))
                .child(item(Action::Find)),
            Menu::View => popup()
                .child(item(Action::ToggleSidebar))
                .child(item(Action::Split))
                .child(item(Action::Columns))
                .child(item(Action::Rows))
                .child(item(Action::Grid))
                .child(item(Action::Collapse))
                .child(item(Action::Next))
                .child(item(Action::Fullscreen))
                .child(item(Action::Search))
                .child(item(Action::NextCompleted))
                .child(item(Action::NextPending)),
            Menu::Layout => popup()
                .children(
                    [
                        (layout::Arrangement::Columns, Action::Columns, "split"),
                        (layout::Arrangement::Rows, Action::Rows, "split-down"),
                        (layout::Arrangement::Grid, Action::Grid, "layout"),
                    ]
                    .map(|(mode, action, icon)| {
                        row()
                            .id(("layout-option", mode as usize))
                            .h(px(34.))
                            .px(px(10.))
                            .gap(px(10.))
                            .rounded(px(4.))
                            .text_color(ink.rgb(TEXT))
                            .child(ink.glyph(icon, 16., MUTED))
                            .child(div().flex_1().min_w_0().truncate().child(action.label()))
                            .child(shortcut(key(action)))
                            .when(
                                self.panes().len() > 1 && self.panes().layout().mode() == mode,
                                |s| s.child(ink.glyph("check", 15., MINT)),
                            )
                            .when(!active, |s| s.opacity(0.38))
                            .when(active, |s| {
                                s.cursor_pointer()
                                    .hover(move |s| s.bg(ink.rgb(0x36373d)))
                                    .on_click(invoke(action))
                            })
                    }),
                )
                .child(div().h(px(1.)).my(px(4.)).bg(ink.rgb(BORDER)))
                .child(item(Action::Fullscreen)),
            Menu::Help => popup()
                .child(line(tr!("切换终端", "Switch Terminals"), key(Action::Next)))
                .child(line(
                    tr!("调整列顺序", "Reorder Columns"),
                    tr!("拖动顶部标签", "Drag a tab"),
                ))
                .child(line(
                    panes::close_label(),
                    match key(Action::Close) {
                        "" => tr!("中键点击标签", "Middle-click a tab"),
                        binding => binding,
                    },
                ))
                .child(line(
                    if cfg!(windows) {
                        tr!("浏览 WSL 目录", "Browse WSL Folders")
                    } else {
                        tr!("浏览目录", "Browse Folders")
                    },
                    match key(Action::Open) {
                        "" => tr!("工作区旁的 +", "Workspace +"),
                        binding => binding,
                    },
                ))
                .child(line(
                    Action::Search.label(),
                    match key(Action::Search) {
                        "" => tr!("顶部搜索框", "Top search box"),
                        binding => binding,
                    },
                ))
                .child(line(
                    tr!("切换全屏模式", "Toggle Full Screen"),
                    key(Action::Fullscreen),
                ))
                .child(div().h(px(1.)).my(px(4.)).bg(ink.rgb(BORDER)))
                .child(
                    line(
                        tr!("关于 N2N Terminal", "About N2N Terminal"),
                        concat!("v", env!("CARGO_PKG_VERSION")),
                    )
                    .id("about")
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(ink.rgb(0x36373d)))
                    .on_click(cx.listener(|app, _, win, cx| app.set_about(true, win, cx))),
                ),
        }
    }
}
