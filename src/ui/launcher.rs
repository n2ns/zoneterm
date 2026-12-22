use super::*;
use gpui::Anchor;
use std::{cell::Cell, rc::Rc};

impl Workspace {
    pub(super) fn directory_launch_button(
        &self,
        index: usize,
        path: &str,
        side: f32,
        cx: &Context<Self>,
    ) -> Div {
        Self::launch_button(
            self.ink()
                .tool(index, "plus", crate::shortcuts::Action::New.label())
                .size(px(side)),
            LaunchTarget::Workspace(path.to_owned()),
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
        let target = LaunchTarget::Current(self.host().directory.clone());
        Self::measured_button(|bounds| {
            let button = |id| {
                row()
                    .id(id)
                    .cursor_pointer()
                    .py_2()
                    .hover(move |s| s.bg(ink.rgb(0x2c534a)))
            };
            let menu = Self::launch_menu_handler(target.clone(), bounds.clone(), cx);
            let arrow = Self::launch_menu_handler(target.clone(), bounds.clone(), cx);
            row()
                .id("start")
                .rounded(px(7.))
                .overflow_hidden()
                .bg(ink.rgb(0x203e38))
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
        cx: &Context<Self>,
    ) -> Div {
        let ink = self.ink();
        let entries = std::iter::once(None).chain(self.host().agents.iter().copied().map(Some));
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
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    // A double click on a directory row lands its second click here.
                    if event.click_count == 1 {
                        this.close_launcher(cx);
                    }
                }),
            )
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
                            .w(self.settings().ui_extent(194.))
                            .p(px(5.))
                            .shadow_lg()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(ink.rgb(BORDER))
                            .bg(ink.rgb(0x202125))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .children(entries.map(|agent| {
                                let name = agent.map_or(tr!("普通终端", "Shell"), Agent::label);
                                row()
                                    .id(agent.map_or("shell", Agent::label))
                                    .cursor_pointer()
                                    .rounded(px(5.))
                                    .h(px(36.))
                                    .px(px(11.))
                                    .gap(px(10.))
                                    .hover(move |s| s.bg(ink.rgb(0x36373d)))
                                    .text_color(ink.rgb(TEXT))
                                    .on_click(cx.listener(move |this, e: &ClickEvent, win, cx| {
                                        if e.click_count() == 1 {
                                            this.launch_from_launcher(agent, win, cx)
                                        }
                                    }))
                                    .child(ink.session_icon(agent))
                                    .child(name)
                            })),
                    ),
            )
    }
}
