//! Cross-workspace activity, using the same terminal identity and status as the task menu.
use super::*;
use crate::{
    Status,
    shortcuts::Action,
    tabs::activity::{PRIORITY, needs_attention},
};

fn elapsed(seconds: u64) -> String {
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    if minutes < 60 {
        format!("{minutes}:{seconds:02}")
    } else {
        format!("{}:{:02}:{seconds:02}", minutes / 60, minutes % 60)
    }
}

impl Workspace {
    pub(super) fn activity_panel(&self, width: f32, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let size = self.settings().sidebar_size as f32;
        let compact = width < 176.;
        let rows = self
            .tabs()
            .iter()
            .filter(|tab| tab.activity_agent().is_some());
        let count = rows.clone().count();
        let header = row()
            .id("activity-header")
            .flex_none()
            .h(px(HEAD))
            .pl(px(12.))
            .pr(px(8.))
            .gap(px(6.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink.rgb(TEXT))
                    .child(tr!("AI 活动", "AI Activity")),
            )
            .when(!compact && count > 0, |s| {
                s.child(
                    div()
                        .text_size(px(size - 1.))
                        .text_color(ink.rgb(MUTED))
                        .child(count.to_string()),
                )
            })
            .when(self.next_pending().is_some(), |s| {
                s.child(
                    ink.tool(0, "forward", Action::NextPending.label())
                        .on_click(cx.listener(|this, _, win, cx| {
                            this.run_shortcut(Action::NextPending, win, cx)
                        })),
                )
            });
        let mut list = div()
            .id("ai-activity")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .px(px(if compact { 3. } else { 8. }));
        if count == 0 {
            list = list.child(
                div()
                    .p_2()
                    .text_size(px(size - 1.))
                    .text_color(ink.rgb(MUTED))
                    .child(tr!("暂无 AI 会话", "No AI sessions")),
            );
        }
        let mut pending_header = false;
        for status in PRIORITY {
            let mut group = rows
                .clone()
                .filter(|tab| {
                    if tab.idle.sleeping {
                        status == Status::Idle
                    } else {
                        tab.status == status
                    }
                })
                .peekable();
            if group.peek().is_none() {
                continue;
            }
            let pending = needs_attention(status);
            if !pending || !pending_header {
                let label = if pending {
                    tr!("需要处理", "Needs attention")
                } else {
                    tasks::status_label(status)
                };
                list = list.child(
                    row().flex_none().h(px(size + 14.)).px(px(6.)).child(
                        div()
                            .truncate()
                            .text_size(px(size - 1.))
                            .text_color(ink.rgb(MUTED))
                            .child(label),
                    ),
                );
            }
            pending_header = pending;
            list = list.children(group.map(|tab| self.activity_item(tab, size, compact, cx)));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(list)
    }

    fn activity_item(
        &self,
        tab: &Tab,
        size: f32,
        compact: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ink = self.ink();
        let id = tab.id;
        let details = || {
            div()
                .min_w_0()
                .text_size(px((size - 2.).max(10.)))
                .line_height(px(size + 5.))
                .text_color(ink.rgb(MUTED))
        };
        let label = row()
            .gap(px(6.))
            .children(self.tab_indicator(tab))
            .child(ink.session_icon(tab.activity_agent()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(size))
                    .line_height(px(size + 7.))
                    .text_color(ink.rgb(TEXT))
                    .child(tasks::task_name(tab)),
            );
        let path = row()
            .gap(px(6.))
            .child(
                details()
                    .flex_1()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start()
                    .child(tab.directory.clone()),
            )
            .when(tab.activity_timed(), |s| {
                s.child(
                    details()
                        .flex_none()
                        .child(elapsed(tab.status_since.elapsed().as_secs())),
                )
            });
        div()
            .id(("ai-task", id))
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(6.))
            .px(px(if compact { 5. } else { 8. }))
            .py(px(6.))
            .cursor_pointer()
            .hover(move |s| s.bg(ink.rgb(HOVER)))
            .when(self.tabs().active == Some(id), |s| s.bg(ink.rgb(0x262b2e)))
            .child(label)
            .when_some(
                tab.reply_preview
                    .as_ref()
                    .filter(|_| tab.status == Status::Done),
                |s, text| s.child(details().truncate().child(text.to_string())),
            )
            .child(path)
            .on_click(cx.listener(move |this, _, win, cx| this.switch_from_menu(id, win, cx)))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn time_in_status() {
        assert_eq!(super::elapsed(4), "0:04");
        assert_eq!(super::elapsed(3599), "59:59");
        assert_eq!(super::elapsed(3601), "1:00:01");
    }
}
