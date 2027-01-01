//! The limit lines in the title bar with the clients for the next tasks, the panel below them and
//! the popup about a low one.
use super::*;
use crate::workspace::usage::{CRITICAL, Hovered, Notice, Ranked, WARNING, left, unix_now};
use engine::host::usage::{Client, CostReport, Report, Window as Limit};

/// The shortest the lines get, and the room on either side of them.
const MIN_LINE: f32 = 36.;
/// Longer lines are no easier to read.
const MAX_LINE: f32 = 300.;
/// The gap between the lines and the tasks, and its parts.
const TASK_GAP: f32 = 12.;
const PART_GAP: f32 = 5.;
const TASK_ICON: f32 = 18.;
/// The long and the short marks of the scale below a line of the panel.
const MARKS: [f32; 2] = [6., 3.];
/// Lines of old values.
const STALE_OPACITY: f32 = 0.4;
pub(super) const MARGIN: f32 = 16.;
/// The colored start of a line that is running out.
const ALERT: f32 = 12.;

fn name(client: Client) -> &'static str {
    match client {
        Client::Claude => "Claude",
        Client::Codex => "Codex",
        Client::Agy => "Antigravity",
    }
}

/// The name in the title bar. Antigravity is told by its model group.
fn short_name(ranked: &Ranked) -> String {
    if ranked.scope.is_empty() {
        name(ranked.client).into()
    } else {
        ranked.scope.clone()
    }
}

fn icon(client: Client) -> Agent {
    match client {
        Client::Claude => Agent::Claude,
        Client::Codex => Agent::Codex,
        Client::Agy => Agent::Antigravity,
    }
}

/// A task in the title bar, and the client to use for it if one has enough left.
struct Task {
    label: &'static str,
    client: Option<(Client, String)>,
}

/// Both tasks, as one when the same client fits them.
fn next_tasks(ranked: &[Ranked]) -> Vec<Task> {
    let [long, short] = [0, 1].map(|task| {
        let first = ranked.iter().find(|r| r.first[task]);
        first.map(|r| (r.client, short_name(r)))
    });
    if long == short {
        let label = tr!("长/短任务", "Task/Ask");
        return vec![Task {
            label,
            client: long,
        }];
    }
    vec![
        Task {
            label: tr!("长任务", "Task"),
            client: long,
        },
        Task {
            label: tr!("短任务", "Ask"),
            client: short,
        },
    ]
}

/// A cost or a rest in USD.
fn usd(amount: f32) -> String {
    if amount < 10. {
        format!("${amount:.1}")
    } else {
        format!("${amount:.0}")
    }
}

fn color(client: Client) -> Color {
    match client {
        Client::Claude => USAGE_CLAUDE,
        Client::Codex => USAGE_CODEX,
        Client::Agy => USAGE_AGY,
    }
}

fn alert(percent: u8) -> Option<Color> {
    if percent <= CRITICAL {
        Some(USAGE_CRITICAL)
    } else if percent <= WARNING {
        Some(USAGE_WARNING)
    } else {
        None
    }
}

fn length(window: &Limit) -> String {
    match window.minutes {
        Some(10080) => tr!("周额度", "Weekly").into(),
        Some(minutes) if minutes >= 1440 => {
            let days = minutes / 1440;
            tr_fmt!("{days} 天", "{days}-day")
        }
        Some(minutes) if minutes >= 60 => {
            let hours = minutes / 60;
            tr_fmt!("{hours} 小时", "{hours}-hour")
        }
        Some(minutes) => tr_fmt!("{minutes} 分钟", "{minutes}-minute"),
        None => tr!("额度", "Limit").into(),
    }
}

/// The length of a window, with the model or group that it is limited to.
fn title(window: &Limit) -> String {
    let length = length(window);
    if window.scope.is_empty() {
        length
    } else {
        format!("{} · {length}", window.scope)
    }
}

fn duration(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    if days > 0 {
        tr_fmt!("{days} 天 {hours} 小时", "{days}d {hours}h")
    } else if hours > 0 {
        tr_fmt!("{hours} 小时 {minutes} 分", "{hours}h {minutes}m")
    } else {
        tr_fmt!("{minutes} 分钟", "{minutes}m")
    }
}

fn reset(window: &Limit) -> Option<String> {
    let time = duration(window.resets_at?.saturating_sub(unix_now()));
    Some(tr_fmt!("{time}后重置", "resets in {time}"))
}

fn age(checked_at: u64) -> String {
    let seconds = unix_now().saturating_sub(checked_at);
    if seconds < 60 {
        tr!("刚刚", "just now").into()
    } else {
        let time = duration(seconds);
        tr_fmt!("{time}前", "{time} ago")
    }
}

fn failure(report: &Report) -> &'static str {
    match report {
        Report::SignedOut => tr!("未登录", "Not signed in"),
        Report::NoLimits => tr!("没有额度信息", "No usage limits"),
        Report::Outdated => tr!("版本过旧，请更新客户端", "Too old, update the client"),
        _ => tr!("查询失败", "Query failed"),
    }
}

/// The height of each of `count` lines and the gap between them. One line is 20 pixels high,
/// and several are 24 together.
fn thickness(count: usize) -> (f32, f32) {
    match count {
        0 | 1 => (20., 0.),
        2 => (10., 4.),
        _ => (6., 3.),
    }
}

/// The parts of a scale: the days of a long period and the hours of a short one.
fn parts(window: &Limit) -> u32 {
    match window.minutes {
        Some(minutes) if minutes >= 2880 => (minutes / 1440).min(31),
        Some(minutes) if minutes >= 120 => (minutes / 60).min(24),
        _ => 1,
    }
}

/// The part of the period that is left, if it has started.
fn time_left(window: &Limit) -> Option<f32> {
    let seconds = window.minutes.filter(|m| *m > 0)? as f32 * 60.;
    let rest = window.resets_at?.saturating_sub(unix_now()) as f32;
    Some((rest / seconds).min(1.))
}

/// What is left as the filled part of a line, in the color of the client. A low one starts with
/// the alert color, over at most half of it, so that the client can still be told. Notches divide
/// the line like a ruler, and a pointer stands where an even use would be now. The caller gives
/// the width.
fn bar(ink: Ink, client: Client, window: &Limit, height: f32) -> Div {
    let percent = left(window);
    let filled = f32::from(percent) / 100.;
    let parts = parts(window);
    div()
        .flex_none()
        .relative()
        .h(px(height))
        .rounded(px(3.))
        .bg(ink.rgb(BORDER))
        .child(
            div()
                .h_full()
                .w(gpui::relative(filled))
                .rounded(px(3.))
                .bg(ink.rgb(color(client)))
                .children(alert(percent).map(|color| {
                    div()
                        .h_full()
                        .w(px(ALERT))
                        .max_w(gpui::relative(0.5))
                        .rounded_l(px(3.))
                        .bg(ink.rgb(color))
                })),
        )
        .children((1..parts).map(|part| {
            let at = part as f32 / parts as f32;
            div()
                .absolute()
                .top_0()
                .left(gpui::relative(at))
                .w(px(1.))
                .h_full()
                .bg(ink.rgb(if at < filled { TITLE_BG } else { MUTED }))
        }))
        .children(time_left(window).map(|at| {
            div()
                .absolute()
                .top(px(-1.))
                .bottom(px(-1.))
                .left(gpui::relative(at))
                .ml(px(-1.))
                .w(px(2.))
                .bg(ink.rgb(TEXT))
        }))
}

impl Workspace {
    /// The least room that the limit lines take in the title bar.
    pub(super) fn usage_width(&self) -> f32 {
        if self.usage_lines().next().is_none() {
            0.
        } else {
            MIN_LINE + 2. * MARGIN
        }
    }

    /// The lines and the next tasks take the room between the search box and the buttons on the
    /// right. Without lines, that room moves the window.
    pub(super) fn usage_bars(&self, window: &Window, cx: &Context<Self>) -> gpui::AnyElement {
        let lines: Vec<_> = self.usage_lines().collect();
        if lines.is_empty() {
            return window_controls::drag_region().into_any_element();
        }
        let ink = self.ink();
        let margin = || window_controls::drag_region().flex_none().w(px(MARGIN));
        let (height, gap) = thickness(lines.len());
        row()
            .flex_1()
            .h_full()
            .child(margin())
            .child(
                div()
                    .id("usage")
                    .flex()
                    .flex_1()
                    .items_center()
                    .min_w(px(MIN_LINE))
                    .h(px(titlebar::SEARCH_HEIGHT))
                    .gap(px(TASK_GAP))
                    .cursor_pointer()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .max_w(px(MAX_LINE))
                            .gap(px(gap))
                            .children(lines.iter().map(|line| {
                                bar(ink, line.client, &line.window, height)
                                    .w_full()
                                    .when(line.stale, |s| s.opacity(STALE_OPACITY))
                            })),
                    )
                    .children(self.next_tasks(window))
                    .on_hover(
                        cx.listener(|this, over, _, cx| {
                            this.hover_usage(Hovered::Lines, *over, cx)
                        }),
                    )
                    .on_click(cx.listener(|this, _, win, cx| this.pin_usage(win, cx))),
            )
            .child(margin())
            .into_any_element()
    }

    /// The clients for the next tasks. In a narrow window they lose their names, and then give way
    /// to the lines.
    fn next_tasks(&self, window: &Window) -> Option<Div> {
        if !matches!(self.usage_costs(), Some(CostReport::Ready(_))) {
            return None;
        }
        let tasks = next_tasks(&self.usage_ranked(&self.usage_details()));
        let ink = self.ink();
        let size = self.settings().ui_px(style::text::SMALL);
        let none = tr!("暂无", "none");
        let text_width = |text: &str| {
            let run = gpui::TextRun {
                len: text.len(),
                font: crate::settings::FontTarget::Interface.font(self.settings()),
                color: ink.rgb(TEXT).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let text = text.to_owned().into();
            f32::from(
                window
                    .text_system()
                    .shape_line(text, size, &[run], None)
                    .width,
            )
        };
        let width = |names: bool| {
            let parts = tasks.iter().map(|task| {
                text_width(task.label)
                    + PART_GAP
                    + match &task.client {
                        Some((_, name)) if names => TASK_ICON + PART_GAP + text_width(name),
                        Some(_) => TASK_ICON,
                        None => text_width(none),
                    }
            });
            parts.sum::<f32>() + TASK_GAP * tasks.len() as f32
        };
        let (start, end) = self.usage_span(window);
        let room = end - start - MIN_LINE;
        let names = width(true) <= room;
        (names || width(false) <= room).then(|| {
            row()
                .flex_none()
                .gap(px(TASK_GAP))
                .text_size(size)
                .children(tasks.into_iter().map(|task| {
                    row()
                        .gap(px(PART_GAP))
                        .child(div().text_color(ink.rgb(MUTED)).child(task.label))
                        .map(|s| match task.client {
                            Some((client, name)) => s
                                .child(ink.session_icon(Some(icon(client))))
                                .when(names, |s| {
                                    s.child(div().text_color(ink.rgb(TEXT)).child(name))
                                }),
                            None => s.child(div().text_color(ink.rgb(MUTED)).child(none)),
                        })
                }))
        })
    }

    /// What tasks cost in the current directory, as the ground for the clients of the next ones.
    fn usage_basis(&self) -> Option<String> {
        Some(match self.usage_costs()? {
            CostReport::Reading => tr!(
                "正在统计本机会话记录，完成后推荐长短任务用哪个",
                "Reading the session records to recommend a client for the next tasks"
            )
            .to_owned(),
            CostReport::TooFew => tr!(
                "本机会话记录太少，还不能推荐",
                "Too few session records for a recommendation"
            )
            .to_owned(),
            CostReport::Ready(costs) => {
                let (long, short) = (usd(costs.long), usd(costs.short));
                let count = costs.tasks;
                let basis = match costs.by_directory {
                    [true, true] => tr_fmt!(
                        "按本目录 {count} 个任务估计",
                        "from {count} tasks in this folder"
                    ),
                    [false, false] => tr!(
                        "按所有目录估计，按目录区分还不够准",
                        "from all folders, as telling them apart is not more accurate yet"
                    )
                    .to_owned(),
                    [true, false] => tr_fmt!(
                        "长任务按本目录 {count} 个任务估计，短任务按所有目录",
                        "long ones from {count} tasks in this folder, prompts from all folders"
                    ),
                    [false, true] => tr!(
                        "长任务按所有目录估计，短任务按本目录",
                        "long ones from all folders, prompts from this one"
                    )
                    .to_owned(),
                };
                tr_fmt!(
                    "八成长任务不超过 {long}，八成短任务（一次提问）不超过 {short}（API 价）。{basis}",
                    "80% of long tasks stay below {long} and 80% of prompts below {short} at API prices, {basis}"
                )
            }
        })
    }

    /// The limits of the host, below their lines: what to use first, then the rest.
    pub(super) fn usage_panel(&self, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let muted = ink.rgb(MUTED);
        let details = self.usage_details();
        let now = unix_now();
        let ranked = self.usage_ranked(&details);

        let (start, end) = self.usage_span(window);
        let width = (end - start)
            .max(f32::from(self.settings().ui_extent(480.)))
            .min(f32::from(window.viewport_size().width) - 8.);
        let right = (f32::from(window.viewport_size().width) - end)
            .min(f32::from(window.viewport_size().width) - width - 4.)
            .max(4.);
        let max = (f32::from(window.viewport_size().height) - TITLE - FOOT - 24.).max(80.);

        let status = if details.iter().any(|d| d.busy) {
            Some(tr!("正在查询…", "Checking…").to_owned())
        } else {
            let oldest = details
                .iter()
                .filter_map(|d| Some(d.values.as_ref()?.0))
                .min();
            oldest.map(age)
        };

        // What the ranking does not show: limits of one model, groups that have not started
        // and clients that gave no values.
        let others: Vec<_> = details
            .iter()
            .flat_map(|d| {
                let windows = d.values.iter().flat_map(|(_, windows)| windows);
                windows
                    .filter(|w| {
                        !ranked.iter().any(|r| {
                            r.client == d.client && (r.period == **w || r.shorter.contains(w))
                        })
                    })
                    .map(|w| {
                        let percent = left(w);
                        let text = format!("{} · {} · {percent}%", name(d.client), title(w));
                        (text, reset(w).unwrap_or_default())
                    })
                    .chain(d.failure.as_ref().map(|report| {
                        let wait = d.subscription.retry_at.and_then(|at| at.checked_sub(now));
                        let note = match wait {
                            Some(wait) if *report != Report::Outdated => {
                                let (why, time) = (failure(report), duration(wait));
                                tr_fmt!("{why}，{time}后再试", "{why}, next try in {time}")
                            }
                            _ => failure(report).to_owned(),
                        };
                        (name(d.client).to_owned(), note)
                    }))
            })
            .collect();

        let list = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(12.))
            .py(px(10.))
            .children(ranked.iter().map(|r| self.usage_entry(ink, r, now)))
            .when(!others.is_empty(), |s| {
                s.child(ink.separator())
                    .children(others.into_iter().map(|(what, note)| {
                        row()
                            .gap(px(8.))
                            .text_size(self.settings().ui_px(style::text::SMALL))
                            .child(div().flex_1().min_w_0().truncate().child(what))
                            .child(div().flex_none().text_color(muted).child(note))
                    }))
            })
            .when(!ranked.is_empty(), |s| {
                s.child(
                    div()
                        .text_size(self.settings().ui_px(style::text::SMALL))
                        .text_color(muted)
                        .child(tr!(
                            "竖标是匀速使用时现在该剩的位置：彩色没到竖标就是用快了",
                            "The pointer on a line stands where an even use would be now. A line that ends before it was used faster"
                        )),
                )
            })
            .children(self.usage_basis().map(|text| {
                div()
                    .text_size(self.settings().ui_px(style::text::SMALL))
                    .text_color(muted)
                    .child(text)
            }))
            .child(
                row()
                    .gap(px(8.))
                    .text_size(self.settings().ui_px(style::text::SMALL))
                    .child(div().flex_1().text_color(muted).children(status))
                    .child(
                        div()
                            .id("usage-refresh")
                            .px(px(9.))
                            .py(px(3.))
                            .rounded(px(style::corner::CONTROL))
                            .bg(ink.rgb(RAISED))
                            .cursor_pointer()
                            .child(tr!("刷新", "Refresh"))
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_usage(cx))),
                    ),
            );

        self.menu_frame(window, cx)
            .right(px(right))
            .w(px(width))
            .text_size(self.settings().ui_px(style::text::BODY))
            .text_color(ink.rgb(TEXT))
            .child(
                div()
                    .id("usage-panel")
                    .on_hover(
                        cx.listener(|this, over, _, cx| {
                            this.hover_usage(Hovered::Panel, *over, cx)
                        }),
                    )
                    .max_h(px(max))
                    .child(list)
                    .map(|area| scrollbar::scrolled(ink, area)),
            )
    }

    /// The marks of a ruler below a line of the panel, with the days or hours they stand for.
    fn usage_scale(&self, ink: Ink, window: &Limit) -> Div {
        let parts = parts(window);
        let size = self.settings().ui_px(style::text::TINY);
        div()
            .relative()
            .w_full()
            .h(px(MARKS[0]) + size * 1.2)
            .text_size(size)
            .line_height(size * 1.2)
            .text_color(ink.rgb(MUTED))
            .children((0..=2 * parts).map(|half| {
                let (long, last) = (half % 2 == 0, half == 2 * parts);
                div()
                    .absolute()
                    .top_0()
                    .left(gpui::relative(half as f32 / (2 * parts) as f32))
                    .when(last, |s| s.ml(px(-1.)))
                    .w(px(1.))
                    .h(px(MARKS[usize::from(!long)]))
                    .bg(ink.rgb(MUTED))
            }))
            .children((1..parts).map(|part| {
                // Centered below its mark.
                row()
                    .absolute()
                    .top(px(MARKS[0]))
                    .left(gpui::relative(part as f32 / parts as f32))
                    .ml(px(-10.))
                    .w(px(20.))
                    .justify_center()
                    .child(part.to_string())
            }))
            .child(
                div()
                    .absolute()
                    .top(px(MARKS[0]))
                    .right_0()
                    .child(match window.minutes {
                        Some(minutes) if minutes >= 2880 => tr_fmt!("{parts} 天", "{parts} days"),
                        Some(minutes) if minutes >= 120 => tr_fmt!("{parts} 小时", "{parts} hours"),
                        _ => String::new(),
                    }),
            )
    }

    fn usage_entry(&self, ink: Ink, ranked: &Ranked, now: u64) -> Div {
        let muted = ink.rgb(MUTED);
        let percent = left(&ranked.period);
        let mut label = name(ranked.client).to_owned();
        if !ranked.scope.is_empty() {
            label = format!("{label} · {}", ranked.scope);
        }
        let Ranked { subscription, .. } = ranked;
        if !subscription.plan.is_empty() {
            label = format!("{label} · {}", subscription.plan);
        }
        let period = length(&ranked.period);
        let surplus = ranked.surplus;
        let behind = -surplus;
        let mut notes = vec![if percent == 0 {
            tr!("已用完", "Used up").to_owned()
        } else if let Some(at) = ranked.blocked_until {
            let time = duration(at.saturating_sub(now));
            tr_fmt!(
                "短时额度用完，{time}后恢复",
                "Short limit used up, back in {time}"
            )
        } else if surplus > 0 {
            tr_fmt!(
                "比匀速多 {surplus}%，不用会浪费",
                "{surplus}% to spare, lost at the reset"
            )
        } else if surplus < 0 {
            tr_fmt!(
                "比匀速多用了 {behind}%",
                "{behind}% more used than at an even pace"
            )
        } else if ranked.period.resets_at.is_none() {
            tr!("还没开始用", "Not started").to_owned()
        } else {
            tr!("和匀速持平", "On an even pace").to_owned()
        }];
        let task = match ranked.first {
            [true, true] => Some(tr!("长短任务", "both tasks")),
            [true, false] => Some(tr!("长任务", "a long task")),
            [false, true] => Some(tr!("短任务", "a prompt")),
            [false, false] => None,
        };
        if let Some(task) = task {
            notes[0] += &if surplus < 0 {
                tr_fmt!(
                    "，但在剩余够做{task}的里面超得最少",
                    ", but the least of those with enough left for {task}"
                )
            } else {
                tr_fmt!(
                    "，在剩余够做{task}的里面最先用",
                    ", the first of those with enough left for {task}"
                )
            };
        }
        if let Some(left) = ranked.usd.filter(|_| percent > 0) {
            let left = usd(left);
            let mut worth = if subscription.guessed {
                tr_fmt!(
                    "约剩 {left}（API 价，套餐不确定，按最低档估计）",
                    "About {left} left at API prices, if this is the smallest plan it can be"
                )
            } else {
                tr_fmt!("约剩 {left}（API 价）", "About {left} left at API prices")
            };
            // Less is rounding.
            if subscription.elsewhere >= 1. {
                let hourly = usd(subscription.elsewhere);
                worth += &if ranked.client == Client::Agy {
                    tr_fmt!(
                        "，最近每小时用 {hourly}",
                        ", {hourly} an hour used recently"
                    )
                } else {
                    tr_fmt!(
                        "，别处每小时用 {hourly}",
                        ", {hourly} an hour used elsewhere"
                    )
                };
            }
            notes.push(worth);
        }
        notes.extend(ranked.shorter.iter().map(|w| {
            let (length, percent) = (length(w), left(w));
            let reset = reset(w).map_or_else(String::new, |reset| format!(" · {reset}"));
            format!("{length} {percent}%{reset}")
        }));
        let tags = [tr!("长任务", "Task"), tr!("短任务", "Ask")];
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                row()
                    .gap(px(8.))
                    .children(
                        tags.into_iter()
                            .zip(ranked.first)
                            .filter(|(_, first)| *first)
                            .map(|(tag, _)| {
                                div()
                                    .flex_none()
                                    .px(px(6.))
                                    .rounded(px(style::corner::SMALL))
                                    .bg(ink.rgb(ACTION_BG))
                                    .text_color(ink.rgb(CONFIRM_TEXT))
                                    .child(tag)
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(label),
                    )
                    .child(div().flex_none().child(tr_fmt!(
                        "{period}剩 {percent}%",
                        "{period}: {percent}% left"
                    )))
                    .children(
                        reset(&ranked.period)
                            .map(|text| div().flex_none().text_color(muted).child(text)),
                    ),
            )
            .child(bar(ink, ranked.client, &ranked.period, 6.).w_full())
            .child(self.usage_scale(ink, &ranked.period))
            .children(notes.into_iter().map(|note| {
                div()
                    .text_size(self.settings().ui_px(style::text::SMALL))
                    .text_color(muted)
                    .child(note)
            }))
    }

    pub(super) fn usage_popups(&self, cx: &Context<Self>) -> Option<Div> {
        let notices = self.usage_notices();
        (!notices.is_empty()).then(|| {
            div()
                .absolute()
                .right(px(12.))
                .bottom(px(FOOT + 10.))
                .flex()
                .flex_col()
                .items_end()
                .gap(px(8.))
                .children(notices.iter().map(|notice| self.usage_popup(notice, cx)))
        })
    }

    fn usage_popup(&self, notice: &Notice, cx: &Context<Self>) -> Stateful<Div> {
        let ink = self.ink();
        let serial = notice.serial;
        let percent = left(&notice.window);
        let client = name(notice.client);
        let window = title(&notice.window);
        let host = match &notice.host {
            engine::host::Host::Ssh(alias) => format!(" · {alias}"),
            _ => String::new(),
        };
        div()
            .id(("usage-notice", serial))
            .flex()
            .flex_col()
            .gap(px(5.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(style::corner::POPUP))
            .shadow_lg()
            .bg(ink.rgb(POPUP_BG))
            .border_1()
            .border_color(ink.rgb(alert(percent).unwrap_or(color(notice.client))))
            .text_size(self.settings().ui_px(style::text::BODY))
            .text_color(ink.rgb(TEXT))
            .cursor_pointer()
            .occlude()
            .on_click(cx.listener(move |this, _, _, cx| this.dismiss_usage_notice(serial, cx)))
            .child(tr_fmt!(
                "{client} {window}还剩 {percent}%{host}",
                "{client} {window} limit: {percent}% left{host}"
            ))
            .children(
                reset(&notice.window).map(|text| div().text_color(ink.rgb(MUTED)).child(text)),
            )
    }
}
