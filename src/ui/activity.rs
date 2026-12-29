//! Cross-workspace activity, using the same terminal identity and status as the task menu.
use super::*;
use crate::{Status, shortcuts::Action, tabs::activity::PRIORITY};

pub(super) fn elapsed(seconds: u64) -> String {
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
        let density = self.density();
        let rows = self
            .tabs()
            .iter()
            .filter(|tab| tab.activity_agent().is_some());
        let count = rows.clone().count();
        let header = density
            .line_below(row(), ink)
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
        let mut first = true;
        // Sleeping tabs have no live status and can include deferred restores.
        for status in PRIORITY.map(Some).into_iter().chain([None]) {
            let mut group = rows
                .clone()
                .filter(|tab| (!tab.idle.sleeping).then_some(tab.status) == status)
                .peekable();
            if group.peek().is_none() {
                continue;
            }
            let (label, color) = match status {
                Some(status) => (tasks::status_label(status), rgb(ink.status_color(status))),
                None => (tr!("休眠", "Sleeping"), ink.rgb(MUTED)),
            };
            let heading = if std::mem::take(&mut first) {
                row()
            } else {
                density.line_above(row(), ink)
            };
            list = list.child(
                heading
                    .flex_none()
                    .h(px(density.status_group(size)))
                    .px(px(6.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(size - 1.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color)
                            .child(label),
                    ),
            );
            list =
                list.children(group.map(|tab| self.activity_item(tab, label, size, compact, cx)));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(scrollbar::scrolled(ink, list))
    }

    fn activity_item(
        &self,
        tab: &Tab,
        status: &'static str,
        size: f32,
        compact: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let ink = self.ink();
        let id = tab.id;
        let name = tasks::task_name(tab);
        let density = self.density();
        let (name_leading, detail_leading) = density.item_leading;
        let folder = root::label(&tab.directory);
        let reply = tab
            .reply_preview
            .as_ref()
            .filter(|_| matches!(tab.status, Status::Done | Status::Waiting));
        // A wide compact item has two lines, which can leave no room for the whole name or path.
        // The tooltip has both.
        let two_lines = density.compact && !compact;
        let hint = if two_lines {
            format!("{status} · {name} · {folder}")
        } else {
            format!("{status} · {name}")
        };
        let hint = gpui::SharedString::from(hint);
        let details = || {
            div()
                .min_w_0()
                .text_size(px((size - 2.).max(10.)))
                .line_height(px(size + detail_leading))
                .text_color(ink.rgb(MUTED))
        };
        let time = tab.activity_timed().then(|| {
            details()
                .flex_none()
                .child(elapsed(tab.status_since.elapsed().as_secs()))
        });
        let (label_time, path_time) = if two_lines {
            (time, None)
        } else {
            (None, time)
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
                    .line_height(px(size + name_leading))
                    .text_color(ink.rgb(TEXT))
                    .child(name),
            )
            .children(label_time);
        let path = row().gap(px(6.)).map(|s| match reply {
            Some(text) if two_lines => s
                .child(details().flex_1().truncate().child(text.to_string()))
                .child(
                    details()
                        .flex_none()
                        .max_w(gpui::relative(0.4))
                        .truncate()
                        .child(sidebar::folder_name(root::path(&tab.directory)).to_owned()),
                ),
            _ => s
                .child(
                    details()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis_start()
                        .child(folder.clone()),
                )
                .children(path_time),
        });
        div()
            .id(("ai-task", id))
            .role(gpui::Role::Button)
            .aria_label(hint.clone())
            .flex_none()
            .flex()
            .flex_col()
            .rounded(density.corner(style::corner::CONTROL))
            .px(px(if compact { 5. } else { 8. }))
            .py(px(density.item_padding))
            .cursor_pointer()
            .hover(move |s| s.bg(ink.rgb(HOVER)))
            .when(self.active() == Some(id), |s| s.bg(ink.rgb(CURRENT)))
            .child(label)
            .when_some(reply.filter(|_| !two_lines), |s, text| {
                s.child(details().truncate().child(text.to_string()))
            })
            .child(path)
            .when(two_lines, |s| {
                s.tooltip(move |_, cx| cx.new(|_| Tip(hint.clone())).into())
            })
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
