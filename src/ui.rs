mod activity;
#[cfg(target_os = "macos")]
pub(crate) mod app_menu;
mod dialogs;
pub(crate) mod drop_files;
mod file_icon;
mod find;
pub(crate) mod inbox;
pub(crate) mod search;
pub(crate) mod tab_menu;
pub(crate) mod tasks;
pub(crate) mod terminals;
pub(crate) use search::Search;
pub(crate) mod strip;
use strip::Strip;
pub(crate) mod home;
mod ink;
pub(crate) mod markdown;
pub(crate) mod panes;
pub(crate) mod picker;
mod preview;
pub(crate) mod recent;
mod restart;
pub(crate) mod scrollbar;
pub(crate) mod sidebar;
mod tree;
use crate::theme::{
    BORDER, HOVER, Ink, MINT, MUTED, PANE_DIVIDER, PANEL, POPUP_BG, QUIET, STRIP, TEXT, TITLE_BG,
};
pub(crate) mod launcher;
pub(crate) mod layout;
pub(crate) mod preferences;
pub(crate) use preferences::Preferences;
pub(crate) mod titlebar;
pub(crate) mod window_controls;
pub(crate) use titlebar::Menu;
pub(crate) mod overlays;
pub(crate) use overlays::{LaunchTarget, SidebarState};

pub(crate) const TITLE: f32 = 38.;

use gpui::{
    Bounds, ClickEvent, Context, Div, ElementInputHandler, FontWeight, MouseButton, Render, Window,
    canvas, div, point, prelude::*, px, rgb,
};

use crate::{Agent, Tab, Workspace, colors, root};
use std::sync::{Arc, LazyLock};

use crate::glyph::glyph;
use gpui::{Background, Stateful, linear_color_stop, linear_gradient};

pub(crate) const FOOT: f32 = 22.;
pub(crate) const FOOT_GAP: f32 = 9.;
pub(crate) const HEAD: f32 = 32.;
pub(crate) const TAB_TOP: f32 = 1.;
pub(crate) const ACCENT_INSET: f32 = 0.;
// Compact actions share a hit box. Primary navigation has its own larger rail metrics.
const TOOL_SIDE: f32 = 26.;
const TOOL_GLYPH: f32 = 16.;
const CLOSE_GLYPH: f32 = 14.;

pub(crate) fn tab_gutter(width: f32) -> f32 {
    if width < 305. { 2. } else { 4. }
}

// Tooltips and previews render outside the workspace text-style tree.
pub(crate) fn interface_text(
    window: &Window,
    cx: &gpui::App,
    base: f32,
) -> (gpui::Font, gpui::Pixels) {
    let Some(view) = window.root::<Workspace>().flatten() else {
        return (gpui::font(".SystemUIFont"), px(base));
    };
    let settings = view.read(cx).settings();
    (
        crate::settings::FontTarget::Interface.font(settings),
        settings.ui_px(base),
    )
}

pub(crate) fn row() -> Div {
    div().flex().flex_row().items_center()
}

fn svg_image(bytes: &[u8]) -> Arc<gpui::Image> {
    Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Svg,
        bytes.to_vec(),
    ))
}

fn app_icon(size: f32) -> impl IntoElement {
    static ICON: LazyLock<Arc<gpui::Image>> =
        LazyLock::new(|| svg_image(include_bytes!("../assets/n2n-terminal.svg")));
    gpui::img(Arc::clone(&ICON)).size(px(size)).flex_none()
}

pub(crate) fn gradient(angle: f32, from: u32, to: u32) -> Background {
    linear_gradient(
        angle,
        linear_color_stop(rgb(from), 0.),
        linear_color_stop(rgb(to), 1.),
    )
}

struct Tip(gpui::SharedString);
impl Render for Tip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (face, size) = interface_text(window, cx, 12.);
        let ink = window
            .root::<Workspace>()
            .flatten()
            .map(|view| view.read(cx).ink())
            .unwrap_or_else(|| Ink::new(crate::theme::Theme::System, window.appearance()));
        div()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .shadow_md()
            .bg(ink.rgb(POPUP_BG))
            .border_1()
            .border_color(ink.rgb(0x383941))
            .font(face)
            .text_size(size)
            .text_color(ink.rgb(TEXT))
            .child(self.0.clone())
    }
}

impl Ink {
    pub(crate) fn tool(self, id: usize, name: &'static str, hint: &'static str) -> Stateful<Div> {
        self.tool_with_color(id, name, hint, self.color(MUTED), self.tool_hover(name))
    }

    fn tool_hover(self, name: &str) -> u32 {
        self.color(if name == "close" { 0x6b343c } else { 0x303137 })
    }

    fn tool_icon(self, name: &'static str, side: f32, foreground: u32) -> gpui::Svg {
        glyph(name, side, foreground).group_hover("tool", move |s| s.text_color(self.rgb(TEXT)))
    }

    fn tool_with_color(
        self,
        id: usize,
        name: &'static str,
        hint: &'static str,
        foreground: u32,
        hover: u32,
    ) -> Stateful<Div> {
        let close = name == "close";
        row()
            .id((name, id))
            .group("tool")
            .size(px(TOOL_SIDE))
            .flex_none()
            .justify_center()
            .cursor_pointer()
            .rounded(px(4.))
            .hover(move |s| s.bg(rgb(hover)))
            .tooltip(move |_, cx| cx.new(|_| Tip(hint.into())).into())
            .child(self.tool_icon(
                name,
                if close { CLOSE_GLYPH } else { TOOL_GLYPH },
                foreground,
            ))
    }

    pub(crate) fn session_icon(self, agent: Option<Agent>) -> gpui::AnyElement {
        static OPENAI: LazyLock<Arc<gpui::Image>> =
            LazyLock::new(|| svg_image(include_bytes!("../assets/openai.svg")));
        static CLAUDE: LazyLock<Arc<gpui::Image>> =
            LazyLock::new(|| svg_image(include_bytes!("../assets/claude-color.svg")));
        static PI: LazyLock<Arc<gpui::Image>> =
            LazyLock::new(|| svg_image(include_bytes!("../assets/pi.svg")));
        static AGY: LazyLock<Arc<gpui::Image>> =
            LazyLock::new(|| svg_image(include_bytes!("../assets/antigravity-color.svg")));
        static OPENCODE_LIGHT: LazyLock<Arc<gpui::Image>> = LazyLock::new(|| {
            svg_image(include_bytes!(
                "../assets/opencode-logo-transparent-light.svg"
            ))
        });
        static OPENCODE_DARK: LazyLock<Arc<gpui::Image>> = LazyLock::new(|| {
            svg_image(include_bytes!(
                "../assets/opencode-logo-transparent-dark.svg"
            ))
        });
        let logo = match agent {
            Some(Agent::Codex) => &OPENAI,
            Some(Agent::Claude) => &CLAUDE,
            Some(Agent::Pi) => &PI,
            Some(Agent::Antigravity) => &AGY,
            Some(Agent::OpenCode) if self.light => &OPENCODE_LIGHT,
            Some(Agent::OpenCode) => &OPENCODE_DARK,
            None => return self.glyph("terminal", 18., MUTED).into_any_element(),
        };
        gpui::img(Arc::clone(logo))
            .when(
                self.light && matches!(agent, Some(Agent::Codex | Agent::Pi)),
                |s| s.bg(rgb(0x22242a)).rounded(px(5.)),
            )
            .size(px(18.))
            .flex_none()
            .into_any_element()
    }
}
#[derive(Clone, Copy)]
pub(crate) struct TerminalDrag {
    pub(crate) id: usize,
    pub(crate) from_sidebar: bool,
}

struct DragTab(String, Option<Agent>, Ink, gpui::Font, gpui::Pixels);

impl Render for DragTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .bg(self.2.rgb(PANEL))
            .border_1()
            .border_color(self.2.focus())
            .shadow_md()
            .text_color(self.2.rgb(TEXT))
            .font(self.3.clone())
            .text_size(self.4)
            .rounded(px(5.))
            .py_2()
            .px_3()
            .gap_2()
            .child(self.2.session_icon(self.1))
            .child(div().max_w(px(235.)).truncate().child(self.0.clone()))
    }
}

pub(crate) fn draggable(
    row: Stateful<Div>,
    tab: &Tab,
    from_sidebar: bool,
    cx: &Context<Workspace>,
) -> Stateful<Div> {
    let view = cx.entity();
    let label = tab.display_name();
    let agent = tab.agent;
    row.on_drag(
        TerminalDrag {
            id: tab.id,
            from_sidebar,
        },
        move |drag, _, _, cx| {
            view.update(cx, |this, _| this.start_terminal_drag(*drag));
            use crate::settings::FontTarget;
            let app = view.read(cx);
            let target = if from_sidebar {
                FontTarget::Sidebar
            } else {
                FontTarget::Tab
            };
            let ink = if from_sidebar {
                app.ink()
            } else {
                app.tabs()
                    .get(drag.id)
                    .map_or_else(|| app.ink(), |tab| app.tab_ink(tab))
            };
            let preview = DragTab(
                label.clone(),
                agent,
                ink,
                target.font(app.settings()),
                target.preview_size(app.settings()),
            );
            cx.new(|_| preview)
        },
    )
}

impl Workspace {
    pub(crate) fn rail_width(&self, width: f32, count: usize) -> f32 {
        if self.fullscreen() {
            0.
        } else if self.sidebar_state().hidden {
            self.collapsed_sidebar_width()
        } else {
            self.sidebar_width(width, self.sidebar_state().width, count)
        }
    }

    /// The lines of the message above the panes have this height.
    fn error_line(&self) -> gpui::Pixels {
        self.settings().ui_px(20.)
    }

    /// The height of the message in `width`. One that would cover half of the window scrolls.
    fn error_height(&self, width: f32, window: &Window) -> f32 {
        let Some(text) = self.error().clone() else {
            return 0.;
        };
        let run = gpui::TextRun {
            len: text.len(),
            font: crate::settings::FontTarget::Interface.font(self.settings()),
            color: Default::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = px(self.settings().ui_size as f32);
        let lines = window
            .text_system()
            .shape_text(text.into(), size, &[run], Some(px(width - 32.)), None)
            .map_or(1, |lines| {
                lines.iter().map(|l| 1 + l.wrap_boundaries().len()).sum()
            });
        let height = 16. + lines as f32 * f32::from(self.error_line());
        height.min(f32::from(window.viewport_size().height) / 2.)
    }

    pub(crate) fn pane_area(&self, window: &Window) -> layout::Area {
        let width = f32::from(window.viewport_size().width);
        let sidebar = self.rail_width(width, self.panes().layout().outer_count(self.panes().len()));
        let top = if self.fullscreen() { 0. } else { TITLE }
            + if self.text().edit.is_some() { HEAD } else { 0. }
            + self.error_height(width - sidebar, window);
        layout::Area {
            left: sidebar,
            top,
            width: width - sidebar,
            height: (f32::from(window.viewport_size().height) - top - FOOT).max(0.),
        }
    }

    /// Without a workspace there is no current folder.
    pub(crate) fn status_path(&self) -> Option<gpui::SharedString> {
        let root = self.project_root()?;
        let tab = self.current();
        let path = tab.map_or(self.host().directory.as_str(), |tab| &tab.cwd);
        // A nested SSH shell can name its own directory. Keep the full monitored path
        // when the login shell just abbreviated its home directory in the title.
        if let Some(tab) = tab
            && let Some((host, dir)) = tab.title.split_once(':')
            && let Some((user, _)) = host.split_once('@')
            && tab.title.chars().count() < crate::session::TITLE_LIMIT
        {
            // VTE trims the OSC title. Compare like with like, but copy the
            // original cwd, including whitespace in the last folder name.
            let dir = dir.trim_start();
            let monitored = path.trim_end();
            let abbreviated = dir
                .strip_prefix('~')
                .filter(|tail| tail.is_empty() || tail.starts_with('/'))
                .and_then(|tail| monitored.strip_suffix(tail))
                .is_some_and(|home| home.rsplit('/').next() == Some(user));
            if dir != monitored && !abbreviated && dir.starts_with(['~', '/']) {
                return Some(dir.to_owned().into());
            }
        }
        (!path.is_empty()).then(|| root::folder(self.host().name_of(root), path).into())
    }

    pub(crate) fn status(
        &self,
        live: bool,
        path: Option<gpui::SharedString>,
        count: usize,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let bar = row()
            .flex_none()
            .w_full()
            .h(px(FOOT))
            .pl(px(16.))
            .pr(px(inbox::RIGHT))
            .gap(px(FOOT_GAP))
            .border_t_1()
            .border_color(ink.rgb(BORDER))
            .bg(ink.rgb(TITLE_BG))
            .text_size(self.settings().ui_px(12.))
            .line_height(px(20.))
            .text_color(ink.rgb(MUTED))
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .flex_none()
                    .bg(ink.rgb(if live { MINT } else { QUIET })),
            )
            // On macOS the host name alone says where the shell runs.
            .when(!self.host().kind().is_empty(), |s| {
                s.child(self.host().kind())
            })
            .child(
                div()
                    .max_w(px(160.))
                    .truncate()
                    .mr(px(10.))
                    .text_color(ink.rgb(0xb8bac3))
                    .child(self.host().label().to_owned()),
            );
        bar.when(path.is_some(), |s| s.child(ink.glyph("folder", 14., QUIET)))
            .child(
                row()
                    .min_w_0()
                    .flex_1()
                    .gap(px(4.))
                    .when_some(path, |s, path| {
                        s.child(
                            div()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis_start()
                                .child(path),
                        )
                        .child(
                            ink.tool(
                                0,
                                "copy",
                                tr!("复制当前目录路径", "Copy current directory path"),
                            )
                            .size(px(20.))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.copy_current_directory(cx)),
                            ),
                        )
                    }),
            )
            .child(
                row()
                    .id("terminal-count")
                    .flex_none()
                    .h_full()
                    .w(self.settings().ui_extent(terminals::COUNT_WIDTH))
                    .justify_center()
                    .rounded(px(4.))
                    .when(count > 0, |s| {
                        s.cursor_pointer()
                            .when(self.overlays().menu == Some(Menu::Terminals), |s| {
                                s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT))
                            })
                            .hover(move |s| s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT)))
                            .on_click(cx.listener(|this, _, win, cx| {
                                this.toggle_menu(Menu::Terminals, win, cx);
                            }))
                    })
                    .child(if count == 1 {
                        tr!("共 1 个终端", "1 terminal").to_owned()
                    } else {
                        tr_fmt!("共 {count} 个终端", "{count} terminals")
                    }),
            )
            .child(self.inbox_button(cx))
    }

    pub(crate) fn edit_header(&self, value: &str, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        row()
            .h(px(HEAD))
            .bg(ink.rgb(STRIP))
            .flex_none()
            .w_full()
            .px(px(14.))
            .gap_2()
            .child(ink.glyph("edit", 16., MINT))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .h(px(32.))
                    .px_2()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(ink.rgb(0x4fb89d))
                    .bg(ink.rgb(colors::BACKGROUND))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_ellipsis_start()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .when(value.is_empty() && self.text().marked.is_empty(), |s| {
                                s.text_color(ink.rgb(QUIET))
                            })
                            .child(if value.is_empty() && self.text().marked.is_empty() {
                                tr!("终端名称", "Terminal name").to_owned()
                            } else {
                                format!("{}{}▏", value, self.composed().as_str())
                            }),
                    ),
            )
            .child(
                ink.tool(0, "check", tr!("确认改名", "Rename"))
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
            )
            .child(
                ink.tool(0, "close", tr!("取消", "Cancel"))
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_rename(cx))),
            )
    }
}

impl Workspace {
    /// The window before its own host is known.
    fn startup_message(&self) -> Div {
        let message = self.error().clone().unwrap_or_else(|| {
            if cfg!(windows) {
                tr!("正在连接 WSL…", "Connecting to WSL…").into()
            } else {
                tr!("正在启动 shell…", "Starting the shell…").into()
            }
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .px(px(24.))
            .child(message)
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_fullscreen(window);
        self.begin_render(cx);
        let ink = self.ink();
        let root = div()
            .flex()
            .flex_col()
            .size_full()
            .relative()
            .bg(ink.rgb(colors::BACKGROUND))
            .text_color(ink.rgb(colors::FOREGROUND))
            .font(crate::settings::FontTarget::Interface.font(self.settings()))
            .text_size(px(self.settings().ui_size as f32))
            .track_focus(self.focus())
            .on_key_down(cx.listener(Self::key_down));
        #[cfg(target_os = "linux")]
        let root = root.children(window_controls::resize_borders(window));
        if !self.host().own().loaded {
            return root
                .child(
                    row()
                        .child(window_controls::drag_region())
                        .child(window_controls::controls(window, ink, cx)),
                )
                .child(self.startup_message());
        }
        #[cfg(target_os = "macos")]
        let root = self.menu_bar_actions(root, cx);
        #[cfg(windows)]
        let root = root.on_key_up(cx.listener(Self::ime_switch_on_release));
        let footer = Strip::Footer {
            ink,
            live: self.tabs().iter().any(|t| !t.exited),
            count: self.tabs().len(),
            menu: self.overlays().menu.filter(|m| m.in_footer()),
            unread: self.alerts().inbox.unread() > 0,
            host: self.host().name.clone(),
            path: self.status_path(),
        }
        .cached(
            "status",
            gpui::StyleRefinement::default()
                .w_full()
                .h(px(FOOT))
                .flex_none(),
            self.settings(),
            window,
            cx,
        );
        if let Some(page) = &self.overlays().preferences {
            let sidebar = self.expanded_sidebar_width(f32::from(window.viewport_size().width));
            return root
                .child(self.settings_page(page, sidebar, window, cx))
                .child(footer)
                .child(self.sidebar_divider(sidebar, cx))
                .when_some(self.overlays().pending_close, |s, target| {
                    s.child(self.close_dialog(target, cx).id("close-dialog"))
                })
                .children(self.prompt_dialog(cx).map(|s| s.id("login-dialog")));
        }
        let area = self.pane_area(window);
        let sidebar = area.left;
        let count = self.panes().visible().len();
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .when_some(self.text().edit.as_deref(), |s, v| {
                s.child(self.edit_header(v, cx))
            })
            .when_some(self.error().clone(), |s, e| {
                let height = self.error_height(area.width, window);
                let message = div()
                    .id("error")
                    .flex_none()
                    .h(px(height))
                    .px(px(16.))
                    .py(px(8.))
                    .line_height(self.error_line())
                    .text_color(ink.rgb(0xff9d95))
                    .child(e);
                // Lines are rounded to whole pixels, so a message that fits can seem longer.
                s.child(if height < f32::from(window.viewport_size().height) / 2. {
                    message.into_any_element()
                } else {
                    scrollbar::scrolled(ink, message).into_any_element()
                })
            })
            .when_some(self.overlays().preview.as_ref(), |s, preview| {
                s.child(self.file_preview(preview, cx))
            })
            .when(
                self.overlays().preview.is_none()
                    && self.panes().is_empty()
                    && self.text().edit.is_none(),
                |s| {
                    s.child(if self.tabs().is_empty() {
                        self.start_page(area.width, cx).into_any_element()
                    } else {
                        self.empty_workspace(area.width, cx).into_any_element()
                    })
                },
            )
            .when(
                self.overlays().preview.is_none() && !self.panes().is_empty(),
                |s| {
                    let dividers = ink.divider_colors(
                        self.panes()
                            .visible()
                            .iter()
                            .filter(|_| count > 1)
                            .map(|&id| self.terminal_palette(id).background),
                    );
                    s.child(
                        row()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .relative()
                            .on_drop(cx.listener(move |this, drag: &TerminalDrag, win, cx| {
                                if let Some(target) = this.drop_target(*drag, win, area) {
                                    this.focus().focus(win, cx);
                                    this.relocate(drag.id, target, cx);
                                }
                            }))
                            .children((0..count).map(|i| {
                                self.pane(
                                    i,
                                    self.panes()
                                        .layout()
                                        .area(i, count, area.width, area.height),
                                    dividers[0],
                                    window,
                                    cx,
                                )
                            }))
                            .when(count > 1 && self.pointer().drag.is_none(), |s| {
                                s.children(
                                    self.panes()
                                        .layout()
                                        .dividers(count, area.width, area.height)
                                        .filter_map(|d| {
                                            self.pane_divider(d, area, dividers[1], cx)
                                        }),
                                )
                            })
                            .children(self.drop_preview(window, area)),
                    )
                },
            );
        root.on_modifiers_changed(cx.listener(Self::link_modifiers_changed))
            // If MouseUp was lost, cancel the stale drag on the
            // next move or press before it can affect a new drop.
            .on_drag_move(cx.listener(
                |this, event: &gpui::DragMoveEvent<TerminalDrag>, win, cx| {
                    if !event.event.dragging() {
                        this.cancel_terminal_drag(win, cx);
                    }
                },
            ))
            .capture_any_mouse_down(cx.listener(|this, _, win, cx| {
                this.cancel_terminal_drag(win, cx);
            }))
            .when(!self.fullscreen(), |s| s.child(self.title_bar(window, cx)))
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(!self.fullscreen(), |s| {
                        s.child(self.sidebar(sidebar, window, cx))
                    })
                    .child(body),
            )
            .child(footer)
            .when(self.sidebar_state().peeking, |s| {
                s.child(self.workspace_peek(window, cx))
            })
            .when(!self.sidebar_state().hidden && !self.fullscreen(), |s| {
                s.child(self.sidebar_divider(sidebar, cx))
            })
            .when(
                self.fullscreen()
                    && !self.overlays().blocks_chrome()
                    && self.overlays().search.is_none(),
                |s| s.child(self.fullscreen_chrome(window, cx)),
            )
            .when_some(self.overlays().menu, |s, menu| {
                s.child(self.menu_popup(menu, window, cx))
            })
            .when_some(self.overlays().launcher.as_ref(), |s, (target, bounds)| {
                s.child(self.launch_popup(target, *bounds, window, cx))
            })
            // Each dialog has an ID, so that its buttons do not share the click state of the same
            // button in the views behind it.
            .when_some(self.overlays().picker.as_ref(), |s, picker| {
                s.child(self.folder_dialog(picker, window, cx).id("folder-dialog"))
            })
            .when_some(self.overlays().hosts.as_ref(), |s, picker| {
                s.child(self.host_dialog(picker, window, cx).id("host-dialog"))
            })
            .when_some(self.overlays().context_menu.as_ref(), |s, (menu, pos)| {
                s.child(self.context_popup(menu, *pos, area, window, cx))
            })
            .when(self.overlays().search.is_some(), |s| {
                s.child(self.search_popup(window, cx).id("search-dialog"))
            })
            .when(self.overlays().handoff.is_some(), |s| {
                s.child(self.handoff_popup(window, cx).id("handoff-dialog"))
            })
            .when(self.overlays().about, |s| {
                s.child(self.about_dialog(cx).id("about-dialog"))
            })
            .when_some(self.overlays().pending_close, |s, target| {
                s.child(self.close_dialog(target, cx).id("close-dialog"))
            })
            .children(self.prompt_dialog(cx).map(|s| s.id("login-dialog")))
    }
}
