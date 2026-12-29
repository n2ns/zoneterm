use super::*;
use crate::{
    Status,
    i18n::{Language, language},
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

struct Counter {
    status: Status,
    count: usize,
    width: f32,
    labeled: bool,
}

fn counters(
    counts: [(Status, usize); 4],
    compact: bool,
    budget: f32,
    language: Language,
) -> impl Iterator<Item = Counter> {
    // Reserve every visible icon and count first, including multi-digit counts.
    let (base, digit) = if compact { (25., 7.) } else { (40., 9.) };
    let mut space = budget;
    let mut buttons = counts.map(|(status, count)| {
        let width = if count == 0 {
            0.
        } else {
            base + digit * count.ilog10() as f32
        };
        space -= width;
        Counter {
            status,
            count,
            width,
            labeled: false,
        }
    });
    // Rightmost first, so decisions keep their label longest.
    for button in buttons.iter_mut().rev().filter(|b| b.count > 0) {
        let extra = match (button.status, language) {
            (Status::Waiting, Language::En) => 11. * digit,
            (Status::Failed, Language::En) => 6. * digit,
            (Status::Waiting, Language::Zh) => 39.,
            (Status::Failed, Language::Zh) => 26.,
            _ => continue,
        } + 6.;
        if space >= extra {
            space -= extra;
            button.width += extra;
            button.labeled = true;
        }
    }
    buttons.into_iter().filter(|b| b.count > 0)
}

impl Workspace {
    fn task_buttons(&self, window: &Window) -> impl Iterator<Item = Counter> {
        use Status::*;
        let mut counts = [(Running, 0), (Done, 0), (Failed, 0), (Waiting, 0)];
        for tab in live(self.tabs()) {
            if let Some((_, count)) = counts.iter_mut().find(|(status, _)| *status == tab.status) {
                *count += 1;
            }
        }
        counters(
            counts,
            window.viewport_size().width < px(titlebar::COMPACT),
            self.activity_budget(window),
            language(),
        )
    }

    pub(crate) fn activity_width(&self, window: &Window) -> f32 {
        self.task_buttons(window).map(|button| button.width).sum()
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
            .children(self.task_buttons(window).map(|button| {
                let Counter {
                    status,
                    count,
                    width,
                    labeled,
                } = button;
                let menu = Menu::Tasks(status);
                let hint: gpui::SharedString = format!("{} · {count}", status_label(status)).into();
                row()
                    .id(("activity", status as usize))
                    .role(gpui::Role::Button)
                    .aria_label(hint.clone())
                    .tooltip(move |_, cx| cx.new(|_| Tip(hint.clone())).into())
                    .h(px(26.))
                    .w(px(width))
                    .flex_none()
                    .gap(px(if compact { 1. } else { 4. }))
                    .text_size(self.settings().ui_px(style::text::BODY).min(px(if compact {
                        style::text::TINY
                    } else {
                        style::text::BODY
                    })))
                    .justify_center()
                    .rounded(px(style::corner::ROW))
                    .cursor_pointer()
                    .when(status == Status::Waiting, |s| s.bg(ink.rgb(RAISED)))
                    .when(self.overlays().menu == Some(menu), |s| s.bg(ink.rgb(HOVER)))
                    .hover(move |s| s.bg(ink.rgb(RAISED)))
                    .child(ink.dot(status))
                    .when(labeled, |s| {
                        s.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(ink.status_color(status)))
                                .child(status_label(status)),
                        )
                    })
                    .child(
                        div()
                            .flex_none()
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
            .h(self.density().popup_header(self.settings()))
            .px(px(10.))
            .gap(px(8.))
            .text_color(rgb(ink.status_color(status)))
            .font_weight(FontWeight::MEDIUM)
            .child(ink.dot(status))
            .child(status_label(status))
            .child(
                div()
                    .text_color(ink.rgb(MUTED))
                    .text_size(self.settings().ui_px(style::text::SMALL))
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
                    let host = self.hosts().host_of(&tab.directory);
                    (task_name(tab), root::folder(&host, &tab.cwd))
                };
                self.task_line(tab.agent, status, name, detail)
                    .when(status == Status::Waiting, |s| {
                        s.child(
                            div()
                                .flex_none()
                                .text_size(self.settings().ui_px(style::text::SMALL))
                                .text_color(ink.rgb(MUTED))
                                .child(activity::elapsed(tab.status_since.elapsed().as_secs())),
                        )
                    })
                    .id(("task", id))
                    .cursor_pointer()
                    .when(self.active() == Some(id), |s| {
                        s.bg(ink.rgb(SELECTED)).child(ink.glyph("check", 15., MINT))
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
        let density = self.density();
        let (title, title_line) = density.notice_title;
        let (detail, detail_line) = density.notice_detail;
        density
            .line_above(row(), ink)
            .h(self.settings().ui_extent(density.notice))
            .flex_none()
            .w_full()
            .px(px(10.))
            .gap(px(10.))
            .rounded(density.notice_corner())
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
                            .text_size(self.settings().ui_px(title))
                            .line_height(self.settings().ui_px(title_line))
                            .text_color(ink.rgb(TEXT))
                            .child(name),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .when(status == Status::Waiting, |s| s.text_ellipsis())
                            .when(status != Status::Waiting, |s| s.text_ellipsis_start())
                            .text_size(self.settings().ui_px(detail))
                            .line_height(self.settings().ui_px(detail_line))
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
            Some(Menu::Tasks(status)) => (("tasks", status as usize), titlebar::tools(window)),
            _ => (("inbox", 0), 8.),
        };
        self.menu_frame(window, cx)
            .right(px(right))
            .w(self
                .settings()
                .ui_extent(354.)
                .min(window.viewport_size().width - px(right + 6.)))
            .p(self.density().popup_padding(5.))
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

#[cfg(test)]
mod tests {
    use super::*;
    use Status::*;

    #[test]
    fn counters_fit_the_smallest_title_bar_and_keep_decisions_first() {
        for lang in [Language::Zh, Language::En] {
            let counts = [(Running, 98), (Done, 10), (Failed, 10), (Waiting, 10)];
            for (compact, budget) in [(true, 135.), (false, 209.)] {
                let buttons = counters(counts, compact, budget, lang).collect::<Vec<_>>();
                assert_eq!(buttons.len(), 4);
                assert!(buttons.iter().map(|b| b.width).sum::<f32>() <= budget);
            }
            let alerts = [(Running, 0), (Done, 0), (Failed, 1), (Waiting, 1)];
            let wide = counters(alerts, false, 300., lang);
            assert_eq!(wide.filter(|b| b.labeled).count(), 2);
            let narrow = counters(alerts, true, 135., lang);
            assert!(narrow.filter(|b| b.status == Waiting).any(|b| b.labeled));
        }
    }
}
