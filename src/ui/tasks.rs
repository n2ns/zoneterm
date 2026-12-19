use super::*;
use crate::{Status, tabs::activity::live};

pub(super) fn status_label(status: Status) -> &'static str {
    match status {
        Status::Idle => tr!("空闲", "Idle"),
        Status::Running => tr!("处理中", "Running"),
        Status::Waiting => tr!("等待输入", "Waiting for input"),
        Status::Done => tr!("已完成", "Completed"),
        Status::Failed => tr!("失败", "Failed"),
    }
}

pub(super) fn task_name(tab: &Tab) -> String {
    let mut name = tab.display_name();
    if tab.activity_agent().is_some_and(|a| a.label() == name) {
        name.push_str(&tr_fmt!(" · 终端 {}", " · Terminal {}", tab.number));
    }
    name
}

impl Workspace {
    fn task_counts(&self) -> impl Iterator<Item = (Status, usize)> {
        use Status::*;
        let mut counts = [(Running, 0), (Waiting, 0), (Done, 0), (Failed, 0)];
        for tab in live(self.tabs()) {
            if let Some((_, count)) = counts.iter_mut().find(|(status, _)| *status == tab.status) {
                *count += 1;
            }
        }
        counts.into_iter().filter(|(_, count)| *count > 0)
    }

    pub(super) fn activity_width(&self, window: &Window) -> f32 {
        self.task_counts().count() as f32 * button_width(window)
    }

    pub(super) fn activity_buttons(&self, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let compact = window.viewport_size().width < px(titlebar::COMPACT);
        row()
            .flex_none()
            .children(self.task_counts().map(|(status, count)| {
                let menu = Menu::Tasks(status);
                row()
                    .id(("activity", status as usize))
                    .h(px(26.))
                    .w(px(button_width(window)))
                    .flex_none()
                    .gap(px(if compact { 2. } else { 6. }))
                    .justify_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(self.overlays().menu == Some(menu), |s| s.bg(ink.rgb(HOVER)))
                    .hover(move |s| s.bg(ink.rgb(0x34353a)))
                    .child(ink.dot(status))
                    .child(
                        div()
                            .text_size(self.settings().ui_px(if compact { 11. } else { 13. }))
                            .text_color(ink.rgb(TEXT))
                            .child(count.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, win, cx| this.toggle_menu(menu, win, cx)))
            }))
    }

    pub(super) fn tasks_popup(&self, status: Status, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let tabs = live(self.tabs()).filter(|tab| tab.status == status);
        let count = tabs.clone().count();
        let header = row()
            .h(px(36.))
            .px(px(10.))
            .gap(px(8.))
            .text_color(ink.rgb(TEXT))
            .font_weight(FontWeight::MEDIUM)
            .child(ink.dot(status))
            .child(status_label(status))
            .child(
                div()
                    .text_color(ink.rgb(MUTED))
                    .text_size(self.settings().ui_px(12.))
                    .child(count.to_string()),
            );
        let list = div()
            .flex()
            .flex_col()
            .when(count == 0, |s| {
                s.child(
                    div()
                        .p_3()
                        .text_color(ink.rgb(MUTED))
                        .child(tr!("当前没有此状态的任务", "No tasks with this status")),
                )
            })
            .children(tabs.map(|tab| {
                let id = tab.id;
                self.task_line(tab.agent, status, task_name(tab), tab.cwd.clone())
                    .id(("task", id))
                    .cursor_pointer()
                    .when(self.tabs().active == Some(id), |s| {
                        s.bg(ink.rgb(0x20332f)).child(ink.glyph("check", 15., MINT))
                    })
                    .hover(move |s| s.bg(ink.rgb(HOVER)))
                    .on_click(cx.listener(move |this, _, win, cx| {
                        this.switch_from_menu(id, win, cx);
                    }))
            }));
        self.task_popup(window, cx, header, list)
    }

    // Notifications use snapshots from the time of the event.
    // Tasks use live data. Both share the row and menu layout.
    pub(super) fn task_line(
        &self,
        agent: Option<Agent>,
        status: Status,
        name: String,
        directory: String,
    ) -> Div {
        let ink = self.ink();
        row()
            .h(self.settings().ui_extent(50.))
            .flex_none()
            .w_full()
            .px(px(10.))
            .gap(px(10.))
            .rounded(px(6.))
            .child(ink.dot(status))
            .child(ink.session_icon(agent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(self.settings().ui_px(14.))
                            .line_height(self.settings().ui_px(20.))
                            .text_color(ink.rgb(TEXT))
                            .child(name),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_start()
                            .text_size(self.settings().ui_px(12.))
                            .line_height(self.settings().ui_px(17.))
                            .text_color(ink.rgb(MUTED))
                            .child(directory),
                    ),
            )
    }

    pub(super) fn task_popup(
        &self,
        window: &Window,
        cx: &Context<Self>,
        header: Div,
        list: Div,
    ) -> Div {
        let max = (f32::from(window.viewport_size().height) - TITLE - FOOT - 54.).clamp(50., 400.);
        let (scroll_id, right) = match self.overlays().menu {
            Some(Menu::Tasks(status)) => (("tasks", status as usize), titlebar::TOOLS),
            _ => (("inbox", 0), 8.),
        };
        self.menu_frame(window, cx)
            .right(px(right))
            .w(self
                .settings()
                .ui_extent(354.)
                .min(window.viewport_size().width - px(right + 6.)))
            .p(px(5.))
            .child(header)
            .child(
                div()
                    .id(scroll_id)
                    .max_h(px(max))
                    .overflow_y_scroll()
                    .child(list),
            )
    }
}

pub(super) fn button_width(window: &Window) -> f32 {
    if window.viewport_size().width < px(titlebar::COMPACT) {
        26.
    } else {
        40.
    }
}
