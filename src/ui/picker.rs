use std::ops::Range;

use super::*;
use crate::{settings::FontTarget, workspace::folder::FolderPicker};

impl Workspace {
    pub(super) fn folder_dialog(
        &self,
        picker: &FolderPicker,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let density = self.density();
        let dimensions = self.dialog_size(window);
        let width = dimensions.width;
        let show_hidden = self.settings().show_hidden_directories;
        let ready = self.picker_ready();
        let host = self.hosts().iter().find(|host| host.id == picker.host);
        let recent = host.map_or(&[][..], |host| &host.recent);
        let failed = picker.connecting && picker.error.is_some();
        // Without a login there is nothing to browse.
        let offline = picker.connecting;
        let path = &picker.path;
        let cancel: dialogs::Cancel = |app, win, cx| app.folder_key("escape", win, cx);
        let title = row()
            .h(px(density.picker_title))
            .flex_none()
            .gap(px(10.))
            .child(ink.glyph("folder-open", 19., MINT))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(self.settings().ui_px(style::text::HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink.rgb(TEXT))
                    .child(tr!("打开目录", "Open Folder")),
            )
            .child(
                ink.tool(
                    0,
                    if show_hidden { "eye" } else { "eye-off" },
                    if show_hidden {
                        tr!("不显示隐藏目录", "Hide hidden directories")
                    } else {
                        tr!("显示隐藏目录", "Show hidden directories")
                    },
                )
                .when(show_hidden, |s| s.bg(ink.rgb(SELECTED)))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_hidden_directories(cx))),
            )
            .child(self.dialog_close(cancel, cx));
        let address = row()
            .h(px(density.picker_address))
            .flex_none()
            .gap(px(9.))
            .rounded(px(style::corner::FIELD))
            .px(px(5.))
            .bg(ink.rgb(CANVAS))
            .border_1()
            .border_color(ink.rgb(BORDER))
            .child(self.picker_host(picker, cx))
            .when(!offline, |s| {
                s.child(
                    ink.tool(0, "up", tr!("上一级", "Go up one level"))
                        .when(path == "/", |s| s.opacity(0.35))
                        .on_click(
                            cx.listener(|this, _, win, cx| this.folder_key("backspace", win, cx)),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(self.settings().ui_px(style::text::BODY))
                    .text_color(ink.rgb(if offline { MUTED } else { PATH_TEXT }))
                    .child(if offline {
                        tr!("未连接", "Not connected").to_owned()
                    } else {
                        root::folder(&picker.host, path)
                    }),
            );
        let sidebar = self.settings().sidebar_size as f32;
        let sidebar_detail = px(sidebar * (12. / 14.));
        let recent = div()
            .id("recent-folders")
            .flex()
            .flex_col()
            .flex_none()
            .font(FontTarget::Sidebar.font(self.settings()))
            .w((width * 0.32).min(px(225.)).max(px(9. * sidebar)))
            .min_h_0()
            .my(px(density.picker_margin))
            .pr(px(10.))
            .border_r_1()
            .border_color(ink.rgb(BORDER))
            .child(
                row()
                    .flex_none()
                    .h(px(27.).max(sidebar_detail + px(12.)))
                    .px(px(9.))
                    .text_color(ink.rgb(MUTED))
                    .text_size(sidebar_detail)
                    .child(tr!("最近目录", "Recent Folders")),
            )
            .children(recent.iter().enumerate().map(|(i, dir)| {
                let selected = dir == path;
                let target = dir.clone();
                let name = dir
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("/");
                div()
                    .id(("recent-dir", i))
                    .flex_none()
                    .rounded(density.corner(style::corner::CONTROL))
                    .cursor_pointer()
                    .px(px(9.))
                    .py(px(density.picker_recent.0))
                    .mb(px(density.picker_recent.1))
                    .when(selected, |s| s.bg(ink.rgb(SELECTED)))
                    .when(!selected, |s| s.hover(move |s| s.bg(ink.rgb(HOVER))))
                    .child(
                        div()
                            .truncate()
                            .text_color(ink.rgb(if selected { MINT } else { TEXT }))
                            .text_size(px(sidebar))
                            .line_height(px(sidebar + 6.))
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(ink.rgb(MUTED))
                            .text_size(sidebar_detail)
                            .line_height(sidebar_detail + px(6.))
                            .child(root::folder(&picker.host, dir)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.browse(target.clone(), cx)))
            }))
            .map(|area| scrollbar::scrolled(ink, area));
        let list = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .my(px(density.picker_margin))
            .when_some(picker.error.as_deref(), |s, message| {
                s.child(self.picker_failure(picker, message))
            })
            .when(picker.visible.is_empty() && picker.error.is_none(), |s| {
                let connecting;
                let message = if picker.connecting && picker.loading {
                    let alias = picker.host.alias().unwrap_or_default();
                    connecting = tr_fmt!("正在连接 {alias}…", "Connecting to {alias}…");
                    &connecting
                } else if picker.loading {
                    tr!("正在读取目录…", "Loading folders…")
                } else {
                    tr!("没有可见的子目录", "No visible subfolders")
                };
                s.flex()
                    .items_center()
                    .justify_center()
                    .text_size(self.settings().ui_px(style::text::BODY))
                    .text_color(ink.rgb(MUTED))
                    .child(message.to_owned())
            })
            .when(!picker.visible.is_empty(), |s| {
                s.child(
                    scrollbar::rows(
                        ink,
                        "folder-rows",
                        gpui::uniform_list(
                            "folders",
                            picker.visible.len(),
                            cx.processor(move |this, range: Range<usize>, _, cx| {
                                let Some(picker) = &this.overlays().picker else {
                                    return Vec::new();
                                };
                                range
                                    .filter_map(|i| {
                                        let name = picker.entry(i)?;
                                        let selected = picker.selected == Some(i);
                                        Some(
                                            row()
                                                .id(("folder-entry", i))
                                                .w_full()
                                                .h(density.menu_row(
                                                    px(style::menu::PICKER),
                                                    this.settings(),
                                                ))
                                                .px(px(10.))
                                                .gap(px(10.))
                                                .rounded(density.corner(style::corner::CONTROL))
                                                .cursor_pointer()
                                                .text_size(this.settings().ui_px(style::text::NAME))
                                                .text_color(ink.rgb(TEXT))
                                                .when(selected, |s| s.bg(ink.rgb(SELECTED)))
                                                .when(!selected, |s| {
                                                    s.hover(move |s| s.bg(ink.rgb(HOVER)))
                                                })
                                                .on_click(cx.listener(
                                                    move |this, e: &gpui::ClickEvent, _, cx| {
                                                        // The second click of a double click may
                                                        // meet the folders of the one just entered.
                                                        if e.click_count() <= 1 {
                                                            this.enter_folder(i, cx)
                                                        }
                                                    },
                                                ))
                                                .child(ink.glyph(
                                                    "folder",
                                                    16.,
                                                    if selected { MINT } else { MUTED },
                                                ))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .truncate()
                                                        .child(name.to_owned()),
                                                )
                                                .child(ink.glyph(
                                                    "next",
                                                    14.,
                                                    if selected { MINT } else { QUIET },
                                                )),
                                        )
                                    })
                                    .collect::<Vec<_>>()
                            }),
                        ),
                    )
                    .track(&picker.scroll),
                )
            });
        let footer = row()
            .h(px(density.picker_footer))
            .flex_none()
            .gap(px(10.))
            .border_t_1()
            .border_color(ink.rgb(BORDER))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(self.settings().ui_px(style::text::SMALL))
                    .line_height(self.settings().ui_px(16.))
                    .text_color(ink.rgb(MUTED))
                    .when(!offline && width >= self.settings().ui_extent(520.), |s| {
                        s.child(tr!("单击进入目录", "Click a folder to browse."))
                    }),
            )
            .child(
                row()
                    .id("dismiss-folders")
                    .flex_none()
                    .px(px(13.))
                    .h(px(32.).max(self.settings().ui_px(26.)))
                    .rounded(px(style::corner::CONTROL))
                    .border_1()
                    .border_color(ink.rgb(BORDER))
                    .text_color(ink.rgb(SUBTLE))
                    .cursor_pointer()
                    .hover(move |s| s.bg(ink.rgb(HOVER)).text_color(ink.rgb(TEXT)))
                    .child(tr!("取消", "Cancel"))
                    .on_click(cx.listener(|this, _, win, cx| this.folder_key("escape", win, cx))),
            )
            .child(
                row()
                    .id("confirm-folder")
                    .flex_none()
                    .px(px(13.))
                    .h(px(32.).max(self.settings().ui_px(26.)))
                    .rounded(px(style::corner::CONTROL))
                    .border_1()
                    .border_color(ink.rgb(CONFIRM_BORDER))
                    .bg(ink.rgb(CONFIRM_BG))
                    .text_color(ink.rgb(CONFIRM_TEXT))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if failed {
                        tr!("重试", "Retry")
                    } else {
                        tr!("打开", "Open")
                    })
                    .when(!ready && !failed, |s| s.opacity(0.4))
                    .when(ready || failed, |s| {
                        s.cursor_pointer()
                            .hover(move |s| {
                                s.bg(ink.rgb(CONFIRM_HOVER))
                                    .border_color(ink.rgb(CONFIRM_BORDER_HOVER))
                            })
                            .active(move |s| s.bg(ink.rgb(CONFIRM_PRESSED)))
                            .on_click(
                                cx.listener(|this, _, win, cx| this.folder_key("enter", win, cx)),
                            )
                    }),
            );
        dialogs::dialog(
            self.large_dialog(POPUP_BORDER, window)
                .px(px(18.))
                .child(title)
                .child(address)
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .gap(px(10.))
                        .when(!offline, |s| s.child(recent))
                        .child(list),
                )
                .child(footer),
            cancel,
            cx,
        )
        .child(self.dialog_grip(window, cx))
        .when(picker.choosing_host, |s| {
            s.child(self.picker_hosts(picker, window, cx))
        })
    }

    /// The host whose folders are listed. A click lists the others.
    fn picker_host(&self, picker: &FolderPicker, cx: &Context<Self>) -> Stateful<Div> {
        let ink = self.ink();
        let host = self.hosts().iter().find(|host| host.id == picker.host);
        let label = host.map_or("", |host| host.label()).to_owned();
        let icon = host.map(|host| ink.glyph(host.icon(), 14., MINT));
        row()
            .id("picker-host")
            .flex_none()
            .max_w(self.settings().ui_extent(200.))
            .h(px(26.))
            .px(px(9.))
            .gap(px(6.))
            .rounded(px(style::corner::ROW))
            .cursor_pointer()
            .text_size(self.settings().ui_px(style::text::BODY))
            .text_color(ink.rgb(MINT))
            .bg(ink.rgb(SELECTED))
            .hover(move |s| s.bg(ink.rgb(HOVER)))
            .children(icon)
            .child(div().min_w_0().truncate().child(label))
            .child(ink.glyph(
                if picker.choosing_host {
                    "chevron-up"
                } else {
                    "down"
                },
                13.,
                MINT,
            ))
            .on_click(cx.listener(|this, _, _, cx| this.choose_picker_host(true, cx)))
    }

    /// The hosts to browse below the address, and an entry that connects another one.
    fn picker_hosts(&self, picker: &FolderPicker, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let density = self.density();
        let dimensions = self.dialog_size(window);
        // Below the address.
        let top = px(density.picker_title + density.picker_address + 5.);
        let row_height = px(style::menu::ENTRY).max(self.settings().ui_px(28.));
        let item = || {
            row()
                .flex_none()
                .h(density.menu_row(row_height, self.settings()))
                .px(px(10.))
                .gap(px(10.))
                .rounded(density.corner(style::corner::ROW))
                .cursor_pointer()
                .hover(move |s| s.bg(ink.rgb(HOVER)))
        };
        let hosts = self.hosts().locations();
        let menu = div()
            .absolute()
            .left(px(18.))
            .top(top)
            .w(self.settings().ui_extent(260.))
            .max_h(dimensions.height - top - px(14.))
            .occlude()
            .flex()
            .flex_col()
            .p(density.popup_padding(5.))
            .rounded(px(style::corner::POPUP))
            .shadow_md()
            .border_1()
            .border_color(ink.rgb(POPUP_BORDER))
            .bg(ink.rgb(POPUP_BG))
            .text_size(self.settings().ui_px(style::text::BODY))
            .text_color(ink.rgb(TEXT))
            .child(
                div()
                    .id("picker-hosts")
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .children(hosts.enumerate().map(|(i, host)| {
                        let target = host.id.clone();
                        let selected = host.id == picker.host;
                        item()
                            .id(("picker-host", i))
                            .when(selected, |s| s.bg(ink.rgb(SELECTED)))
                            .child(ink.glyph(host.icon(), 15., if selected { MINT } else { MUTED }))
                            .child(self.location_name(host))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.pick_folder(target.clone(), cx)
                            }))
                    }))
                    .map(|area| scrollbar::scrolled(ink, area)),
            )
            .child(ink.separator())
            .child(
                item()
                    .id("picker-connect")
                    .child(ink.glyph("plus", 15., MUTED))
                    .child(launcher::connect_label())
                    .on_click(cx.listener(|this, _, win, cx| {
                        this.choose_picker_host(false, cx);
                        this.choose_host(win, cx);
                    })),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .on_any_mouse_down(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                // The second click of the double click that opened the list.
                if event.click_count <= 1 {
                    this.choose_picker_host(false, cx);
                }
            }))
            .child(
                div()
                    .relative()
                    .w(dimensions.width)
                    .h(dimensions.height)
                    .child(menu.on_any_mouse_down(|_, _, cx| cx.stop_propagation())),
            )
    }

    /// Why the host or its folder cannot be shown. The lines after the first one name what to
    /// look at, such as a file.
    fn picker_failure(&self, picker: &FolderPicker, message: &str) -> scrollbar::Scrolled {
        let ink = self.ink();
        let (reason, details) = message.split_once('\n').unwrap_or((message, ""));
        let alias = picker.host.alias().unwrap_or_default();
        div()
            .id("picker-failure")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(9.))
            .py(px(8.))
            .text_size(self.settings().ui_px(style::text::BODY))
            .line_height(self.settings().ui_px(21.))
            .child(
                div()
                    .flex_none()
                    .text_size(self.settings().ui_px(style::text::HEADING))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink.rgb(ERROR))
                    .child(if picker.connecting {
                        tr_fmt!("无法连接 {alias}", "Could not connect to {alias}")
                    } else {
                        tr!("无法读取目录", "Could not read the folder").to_owned()
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(ink.rgb(TEXT))
                    .child(reason.to_owned()),
            )
            .when(!details.is_empty(), |s| {
                s.child(
                    div()
                        .flex_none()
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(style::corner::CONTROL))
                        .bg(ink.rgb(CANVAS))
                        .text_color(ink.rgb(TEXT))
                        .child(details.to_owned()),
                )
            })
            .map(|area| scrollbar::scrolled(ink, area))
    }
}
