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
        Self::anchored_button(button, cx, move |this, bounds, win, cx| {
            this.open_launcher(target.clone(), bounds, win, cx)
        })
    }

    pub(super) fn anchored_button(
        button: Stateful<Div>,
        cx: &Context<Self>,
        open: impl Fn(&mut Self, Bounds<gpui::Pixels>, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let target = bounds.clone();
        div()
            .flex_none()
            .on_children_prepainted(move |children, _, _| {
                target.set(children[0]);
            })
            .child(
                button.on_click(
                    cx.listener(move |this, _, win, cx| open(this, bounds.get(), win, cx)),
                ),
            )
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
            } else {
                (Anchor::TopRight, Anchor::BottomRight, 5.)
            };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.close_launcher(cx);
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
                                    .on_click(cx.listener(move |this, _, win, cx| {
                                        this.launch_from_launcher(agent, win, cx)
                                    }))
                                    .child(ink.session_icon(agent))
                                    .child(name)
                            })),
                    ),
            )
    }
}
