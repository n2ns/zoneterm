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
        let dimensions = self.picker_size(window);
        let width = dimensions.width;
        let show_hidden = self.settings().show_hidden_directories;
        let ready = !picker.loading && picker.error.is_none();
        let path = &picker.path;
        let title = row()
            .h(px(50.))
            .flex_none()
            .gap(px(10.))
            .child(ink.glyph("folder-open", 19., MINT))
            .child(
                div()
                    .text_size(self.settings().ui_px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink.rgb(TEXT))
                    .child(if cfg!(windows) && self.ssh_alias().is_none() {
                        tr!("打开 WSL 目录", "Open WSL Folder")
                    } else {
                        tr!("打开目录", "Open Folder")
                    }),
            )
            .child(
                div()
                    .text_size(self.settings().ui_px(12.))
                    .text_color(ink.rgb(MUTED))
                    .truncate()
                    .child(self.host().name.clone()),
            )
            .child(div().flex_1())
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
                .when(show_hidden, |s| s.bg(ink.rgb(0x20332f)))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_hidden_directories(cx))),
            )
            .child(
                ink.tool(0, "close", tr!("取消", "Cancel"))
                    .on_click(cx.listener(|this, _, win, cx| this.folder_key("escape", win, cx))),
            );
        let address = row()
            .h(px(36.))
            .flex_none()
            .gap(px(9.))
            .rounded(px(7.))
            .px(px(6.))
            .bg(ink.rgb(colors::BACKGROUND))
            .border_1()
            .border_color(ink.rgb(BORDER))
            .child(
                ink.tool(0, "up", tr!("上一级", "Go up one level"))
                    .when(path == "/", |s| s.opacity(0.35))
                    .on_click(
                        cx.listener(|this, _, win, cx| this.folder_key("backspace", win, cx)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(self.settings().ui_px(13.))
                    .text_color(ink.rgb(0xbcc1ca))
                    .child(path.clone()),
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
            .my(px(10.))
            .pr(px(10.))
            .border_r_1()
            .border_color(ink.rgb(BORDER))
            .overflow_y_scroll()
            .child(
                row()
                    .flex_none()
                    .h(px(27.).max(sidebar_detail + px(12.)))
                    .px(px(9.))
                    .text_color(ink.rgb(MUTED))
                    .text_size(sidebar_detail)
                    .child(tr!("最近目录", "Recent Folders")),
            )
            .children(self.host().recent.iter().enumerate().map(|(i, dir)| {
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
                    .rounded(px(6.))
                    .cursor_pointer()
                    .px(px(9.))
                    .py(px(6.))
                    .mb(px(2.))
                    .when(selected, |s| s.bg(ink.rgb(0x20332f)))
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
                            .child(dir.clone()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.browse(target.clone(), cx)))
            }));
        let list = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .my(px(10.))
            .when(picker.visible.is_empty(), |s| {
                let message = if picker.loading {
                    tr!("正在读取目录…", "Loading folders…")
                } else {
                    picker
                        .error
                        .as_deref()
                        .unwrap_or(tr!("没有可见的子目录", "No visible subfolders"))
                };
                s.flex()
                    .items_center()
                    .justify_center()
                    .text_size(self.settings().ui_px(13.))
                    .text_color(ink.rgb(if picker.error.is_some() {
                        0xffaaa0
                    } else {
                        MUTED
                    }))
                    .child(message.to_owned())
            })
            .when(!picker.visible.is_empty(), |s| {
                s.child(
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
                                            .h(px(35.))
                                            .px(px(10.))
                                            .gap(px(10.))
                                            .rounded(px(6.))
                                            .cursor_pointer()
                                            .text_size(this.settings().ui_px(14.))
                                            .text_color(ink.rgb(TEXT))
                                            .when(selected, |s| s.bg(ink.rgb(0x20332f)))
                                            .when(!selected, |s| {
                                                s.hover(move |s| s.bg(ink.rgb(HOVER)))
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.enter_folder(i, cx)
                                            }))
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
                    )
                    .track_scroll(&picker.scroll)
                    .size_full(),
                )
            });
        let footer = row()
            .h(px(60.))
            .flex_none()
            .gap(px(10.))
            .border_t_1()
            .border_color(ink.rgb(BORDER))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(self.settings().ui_px(12.))
                    .line_height(self.settings().ui_px(16.))
                    .text_color(ink.rgb(MUTED))
                    .when(width >= self.settings().ui_extent(520.), |s| {
                        s.child(tr!("单击进入目录", "Click a folder to browse."))
                    }),
            )
            .child(
                row()
                    .id("dismiss-folders")
                    .flex_none()
                    .px(px(13.))
                    .h(px(32.).max(self.settings().ui_px(26.)))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(ink.rgb(BORDER))
                    .text_color(ink.rgb(0xc4c8d0))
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
                    .rounded(px(6.))
                    .border_1()
                    .border_color(ink.rgb(0x395d53))
                    .bg(ink.rgb(0x203b34))
                    .text_color(ink.rgb(0xb4efda))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if picker.selected.is_some() {
                        tr!("打开所选目录", "Open Selected Folder")
                    } else {
                        tr!("打开当前目录", "Open Current Folder")
                    })
                    .when(!ready, |s| s.opacity(0.4))
                    .when(ready, |s| {
                        s.cursor_pointer()
                            .hover(move |s| s.bg(ink.rgb(0x284c42)).border_color(ink.rgb(0x517e70)))
                            .active(move |s| s.bg(ink.rgb(0x1b312c)))
                            .on_click(
                                cx.listener(|this, _, win, cx| this.folder_key("enter", win, cx)),
                            )
                    }),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x04040799))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(width)
                    .h(dimensions.height)
                    .relative()
                    .flex()
                    .flex_col()
                    .px(px(18.))
                    .rounded(px(13.))
                    .bg(ink.rgb(PANEL))
                    .border_1()
                    .border_color(ink.rgb(0x383a41))
                    .shadow_md()
                    .child(title)
                    .child(address)
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .gap(px(10.))
                            .child(recent)
                            .child(list),
                    )
                    .child(footer)
                    .child(
                        div()
                            .absolute()
                            .right(px(4.))
                            .bottom(px(4.))
                            .child(ink.glyph("resize-grip", 14., MUTED)),
                    ),
            )
            .child(self.picker_grip(picker, window, cx))
    }

    fn picker_grip(
        &self,
        picker: &FolderPicker,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let current = self.picker_size(window);
        let viewport = window.viewport_size();
        let finish =
            |this: &mut Self, e: &gpui::MouseUpEvent, win: &mut Window, cx: &mut Context<Self>| {
                this.resize_picker(e.position, win, true, cx);
            };
        div()
            .id("picker-grip")
            .absolute()
            .occlude()
            .cursor(gpui::CursorStyle::ResizeUpLeftDownRight)
            .when(picker.resize_origin.is_none(), |s| {
                s.right((viewport.width - current.width) / 2.)
                    .bottom((viewport.height - current.height) / 2.)
                    .size(px(21.))
            })
            .when(picker.resize_origin.is_some(), |s| s.inset_0())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.start_picker_resize(e.position, current);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, win, cx| {
                this.resize_picker(e.position, win, !e.dragging(), cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(finish))
            .on_mouse_up_out(MouseButton::Left, cx.listener(finish))
    }
}
