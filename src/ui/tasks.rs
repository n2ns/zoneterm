use super::*;
use crate::{
    Status,
    tabs::activity::{live, ordered},
};

pub(super) fn status_label(status: Status) -> &'static str {
    match status {
        Status::Idle => tr!("空闲", "Idle"),
        Status::Running => tr!("处理中", "Running"),
        Status::Waiting => tr!("待决策", "Needs input"),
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
        let mut counts = [(Running, 0), (Done, 0), (Failed, 0), (Waiting, 0)];
        for tab in live(self.tabs()) {
            if let Some((_, count)) = counts.iter_mut().find(|(status, _)| *status == tab.status) {
                *count += 1;
            }
        }
        counts.into_iter().filter(|(_, count)| *count > 0)
    }

    pub(crate) fn activity_width(&self, window: &Window) -> f32 {
        self.task_counts()
            .map(|(status, _)| button_width(window, status))
            .sum()
    }

    fn open_tasks(&mut self, status: Status, win: &mut Window, cx: &mut Context<Self>) {
        if status == Status::Waiting {
            let decisions = ordered(self.tabs(), status);
            match decisions.as_slice() {
                [] => return,
                [tab] => {
                    let id = tab.id;
                    self.focus_workspace(win, cx);
                    self.close_find(cx);
                    self.switch_from_menu(id, win, cx);
                    return;
                }
                _ => {}
            }
        }
        self.toggle_menu(Menu::Tasks(status), win, cx);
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
                    .w(px(button_width(window, status)))
                    .flex_none()
                    .gap(px(if compact { 2. } else { 6. }))
                    .justify_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(status == Status::Waiting, |s| s.bg(ink.rgb(0x34353a)))
                    .when(self.overlays().menu == Some(menu), |s| s.bg(ink.rgb(HOVER)))
                    .hover(move |s| s.bg(ink.rgb(0x34353a)))
                    .child(ink.dot(status))
                    .when(status == Status::Waiting && !compact, |s| {
                        s.child(
                            div()
                                .text_size(self.settings().ui_px(13.).min(px(13.)))
                                .text_color(ink.rgb(TEXT))
                                .child(status_label(status)),
                        )
                    })
                    .child(
                        div()
                            .text_size(self.settings().ui_px(if compact { 11. } else { 13. }))
                            .text_color(ink.rgb(TEXT))
                            .child(count.to_string()),
                    )
                    .on_click(cx.listener(move |this, _, win, cx| this.open_tasks(status, win, cx)))
            }))
    }

    pub(super) fn tasks_popup(&self, status: Status, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let tabs = ordered(self.tabs(), status);
        let count = tabs.len();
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
            .children(tabs.into_iter().map(|tab| {
                let id = tab.id;
                let (name, detail) = if status == Status::Waiting {
                    let agent = tab.agent.expect("live agent");
                    (
                        format!("{} · {}", agent.label(), root::label(&tab.directory)),
                        tab.reply_preview
                            .as_deref()
                            .map(str::to_owned)
                            .unwrap_or_else(|| task_name(tab)),
                    )
                } else {
                    let host = self.host().name_of(&tab.directory);
                    (task_name(tab), root::folder(host, &tab.cwd))
                };
                self.task_line(tab.agent, status, name, detail)
                    .when(status == Status::Waiting, |s| {
                        s.child(
                            div()
                                .flex_none()
                                .text_size(self.settings().ui_px(12.))
                                .text_color(ink.rgb(MUTED))
                                .child(activity::elapsed(tab.status_since.elapsed().as_secs())),
                        )
                    })
                    .id(("task", id))
                    .cursor_pointer()
                    .when(self.tabs().active == Some(id), |s| {
                        s.bg(ink.rgb(0x20332f)).child(ink.glyph("check", 15., MINT))
                    })
                    .hover(move |s| s.bg(ink.rgb(HOVER)))
                    .on_click(cx.listener(move |this, _, win, cx| {
                        if !live(this.tabs()).any(|t| t.id == id && t.status == status) {
                            return;
                        }
                        this.close_find(cx);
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
                            .when(status == Status::Waiting, |s| s.text_ellipsis())
                            .when(status != Status::Waiting, |s| s.text_ellipsis_start())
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
                    .child(list)
                    .map(|area| scrollbar::scrolled(self.ink(), area)),
            )
    }
}

pub(super) fn button_width(window: &Window, status: Status) -> f32 {
    match (window.viewport_size().width < px(titlebar::COMPACT), status) {
        (true, Status::Waiting) => 40.,
        (false, Status::Waiting) => 112.,
        (true, _) => 26.,
        (false, _) => 40.,
    }
}
