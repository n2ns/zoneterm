use super::*;
use crate::{session::Launch, workspace::hosts::HostContext};
use gpui::Anchor;
use std::{cell::Cell, rc::Rc};
use zoneterm_engine::host::Host;

impl Workspace {
    pub(super) fn directory_launch_button(
        &self,
        index: usize,
        root: &str,
        side: f32,
        cx: &Context<Self>,
    ) -> Div {
        Self::launch_button(
            self.ink()
                .tool(index, "plus", crate::shortcuts::Action::New.label())
                .size(px(side)),
            LaunchTarget::Workspace(root.to_owned()),
            cx,
        )
    }

    pub(super) fn launch_button(
        button: Stateful<Div>,
        target: LaunchTarget,
        cx: &Context<Self>,
    ) -> Div {
        Self::measured_button(|bounds| {
            let menu = Self::launch_menu_handler(target.clone(), bounds.clone(), cx);
            button
                .on_mouse_down(MouseButton::Right, menu)
                .on_click(cx.listener(move |this, _, win, cx| {
                    this.new_terminal(target.clone(), bounds.get(), win, cx);
                }))
        })
    }

    fn launch_menu_handler(
        target: LaunchTarget,
        bounds: Rc<Cell<Bounds<gpui::Pixels>>>,
        cx: &Context<Self>,
    ) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |this, _, win, cx| {
            cx.stop_propagation();
            this.open_launcher(target.clone(), bounds.get(), win, cx);
        })
    }

    pub(super) fn home_launch_button(&self, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let target = LaunchTarget::Current(self.directory().to_owned());
        Self::measured_button(|bounds| {
            let button = |id| {
                row()
                    .id(id)
                    .cursor_pointer()
                    .py_2()
                    .hover(move |s| s.bg(ink.rgb(ACTION_HOVER)))
            };
            let menu = Self::launch_menu_handler(target.clone(), bounds.clone(), cx);
            let arrow = Self::launch_menu_handler(target.clone(), bounds.clone(), cx);
            row()
                .id("start")
                .rounded(px(7.))
                .overflow_hidden()
                .bg(ink.rgb(ACTION_BG))
                .on_mouse_down(MouseButton::Right, menu)
                .child(
                    button("start-default")
                        .pl_3()
                        .pr_1()
                        .gap_2()
                        .on_click(cx.listener(move |this, _, win, cx| {
                            this.new_terminal(target.clone(), bounds.get(), win, cx);
                        }))
                        .child(ink.glyph("plus", 15., MINT))
                        .child(
                            div()
                                .text_color(ink.rgb(MINT))
                                .child(crate::shortcuts::Action::New.label()),
                        ),
                )
                .child(
                    button("start-choose")
                        .pl_1()
                        .pr_3()
                        .h_full()
                        .on_mouse_down(MouseButton::Left, arrow)
                        .child(ink.glyph("chevron-up", 14., MINT)),
                )
        })
    }

    pub(super) fn measured_button(
        build: impl FnOnce(Rc<Cell<Bounds<gpui::Pixels>>>) -> Stateful<Div>,
    ) -> Div {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let target = bounds.clone();
        div()
            .flex_none()
            .on_children_prepainted(move |children, _, _| {
                target.set(children[0]);
            })
            .child(build(bounds))
    }

    pub(super) fn launch_popup(
        &self,
        target: &LaunchTarget,
        button: Bounds<gpui::Pixels>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let density = self.density();
        let host = self.target_host(target);
        // The AI clients of an SSH host follow after the login.
        let pending = if host.connecting {
            Some(tr!("正在连接…", "Connecting…"))
        } else if host.detecting() {
            Some(tr!("正在检测 AI 客户端…", "Looking for AI clients…"))
        } else {
            None
        };
        let windows = host.id == Host::Windows;
        let shell = if windows {
            "PowerShell"
        } else {
            tr!("普通终端", "Shell")
        };
        let agents = host.agents.iter().copied();
        let entries = std::iter::once((None, None, shell))
            .chain(windows.then_some((
                None,
                Some(Launch::Cmd),
                tr!("命令提示符", "Command Prompt"),
            )))
            .chain(agents.map(|agent| (Some(agent), Some(Launch::New(agent)), agent.label())));
        // A pane belongs to its workspace, so only a new tab can be in another location.
        let elsewhere = matches!(
            target,
            LaunchTarget::Current(_) | LaunchTarget::Workspace(_)
        );
        let place = match target {
            LaunchTarget::Workspace(root) => Some(root.as_str()),
            _ => self.project_root(),
        };
        let place = match place.map(root::path) {
            Some(path) if path != "/" => sidebar::folder_name(path),
            _ => host.label(),
        };
        let item = |id: gpui::ElementId| {
            row()
                .id(id)
                .flex_none()
                .cursor_pointer()
                .rounded(density.corner(5.))
                .h(density.menu_row(px(36.), self.settings()))
                .px(px(11.))
                .gap(px(10.))
                .hover(move |s| s.bg(ink.rgb(MENU_HOVER)))
                .text_color(ink.rgb(TEXT))
        };
        let caption = |text: String| {
            div()
                .flex_none()
                .truncate()
                .px(px(11.))
                .py(px(density.caption_padding))
                .text_size(self.settings().ui_px(12.))
                .text_color(ink.rgb(MUTED))
                .child(text)
        };
        let height = window.viewport_size().height - px(TITLE + FOOT + 24.);
        // Only the centered home button opens upward.
        let (anchor, corner, offset) =
            if self.panes().is_empty() && matches!(target, LaunchTarget::Current(_)) {
                (Anchor::BottomLeft, Anchor::TopLeft, -5.)
            } else if button.is_empty() && matches!(target, LaunchTarget::Workspace(_)) {
                (Anchor::TopCenter, Anchor::TopCenter, 0.)
            } else {
                (Anchor::TopRight, Anchor::BottomRight, 5.)
            };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_any_mouse_down(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                // A double click on a directory row lands its second click here.
                if event.click_count <= 1 {
                    this.close_launcher(cx);
                }
            }))
            .child(
                gpui::anchored()
                    .anchor(anchor)
                    .attach(button, corner)
                    .offset(point(px(0.), px(offset)))
                    .snap_to_window_with_margin(gpui::Edges {
                        top: px(TITLE + 4.),
                        bottom: px(FOOT + 4.),
                        ..gpui::Edges::all(px(8.))
                    })
                    .child(
                        div()
                            .id("launcher")
                            .flex()
                            .flex_col()
                            .w(self.settings().ui_extent(236.))
                            .max_h(height)
                            .p(density.popup_padding(5.))
                            .shadow_lg()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(ink.rgb(BORDER))
                            .bg(ink.rgb(POPUP_BG))
                            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                            .child(caption(tr_fmt!("在 {place} 里新建", "New in {place}")))
                            .children(entries.map(|(agent, launch, name)| {
                                item(name.into())
                                    .on_click(cx.listener(move |this, e: &ClickEvent, win, cx| {
                                        if e.click_count() <= 1 {
                                            this.launch_from_launcher(launch.clone(), win, cx)
                                        }
                                    }))
                                    .child(ink.session_icon(agent))
                                    .child(name)
                            }))
                            .children(pending.map(|text| caption(text.to_owned())))
                            .when(elsewhere, |s| {
                                let others =
                                    self.hosts().locations().filter(|other| other.id != host.id);
                                s.child(self.menu_separator())
                                    .child(caption(
                                        tr!("在其他位置新建", "New in another location").to_owned(),
                                    ))
                                    .children(others.enumerate().map(|(i, other)| {
                                        let name = other.id.clone();
                                        item(("launch-location", i).into())
                                            .on_click(cx.listener(
                                                move |this, e: &ClickEvent, win, cx| {
                                                    if e.click_count() <= 1 {
                                                        let name = name.clone();
                                                        this.close_launcher(cx);
                                                        this.focus().focus(win, cx);
                                                        this.pick_terminal_folder(name, cx)
                                                    }
                                                },
                                            ))
                                            .child(ink.glyph(other.icon(), 16., MUTED))
                                            .child(self.location_name(other))
                                    }))
                                    .child(
                                        item("launch-connect".into())
                                            .on_click(cx.listener(
                                                |this, e: &ClickEvent, win, cx| {
                                                    if e.click_count() <= 1 {
                                                        this.close_launcher(cx);
                                                        this.choose_terminal_host(win, cx)
                                                    }
                                                },
                                            ))
                                            .child(ink.glyph("plus", 16., MUTED))
                                            .child(connect_label()),
                                    )
                            })
                            .map(|area| scrollbar::scrolled(ink, area)),
                    ),
            )
    }

    fn menu_separator(&self) -> Div {
        let color = self.ink().rgb(BORDER);
        div().flex_none().h(px(1.)).my(px(4.)).bg(color)
    }

    /// The name of a location and, at the right, its kind.
    pub(super) fn location_name(&self, host: &HostContext) -> Div {
        let ink = self.ink();
        row()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(host.label().to_owned()),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(self.settings().ui_px(12.))
                    .text_color(ink.rgb(MUTED))
                    .child(host.kind()),
            )
    }
}

pub(super) fn connect_label() -> &'static str {
    tr!("连接 SSH 主机…", "Connect to SSH Host…")
}
