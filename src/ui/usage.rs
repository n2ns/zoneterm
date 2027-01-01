//! The limit lines in the title bar, the panel below them and the popup about a low one.
use super::*;
use crate::workspace::usage::{CRITICAL, Hovered, Notice, Ranked, WARNING, left, rank, unix_now};
use engine::host::usage::{Client, Report, Window as Limit};

/// The shortest the lines get, and the room on either side of them.
const MIN_LINE: f32 = 36.;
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

/// What is left as the filled part of a line, in the color of the client. A low one starts with
/// the alert color, over at most half of it, so that the client can still be told. The caller
/// gives the size of the line.
fn bar(ink: Ink, client: Client, percent: u8) -> Div {
    div().flex_none().rounded(px(3.)).bg(ink.rgb(BORDER)).child(
        div()
            .h_full()
            .w(gpui::relative(f32::from(percent) / 100.))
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
}

impl Workspace {
    /// The least room that the limit lines take in the title bar.
    pub(super) fn usage_width(&self) -> f32 {
        if self.usage_lines().is_empty() {
            0.
        } else {
            MIN_LINE + 2. * MARGIN
        }
    }

    /// The lines fill the room between the search box and the buttons on the right. Without
    /// lines, that room moves the window.
    pub(super) fn usage_bars(&self, cx: &Context<Self>) -> gpui::AnyElement {
        let lines = self.usage_lines();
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
                    .flex_col()
                    .flex_1()
                    .min_w(px(MIN_LINE))
                    .h(px(titlebar::SEARCH_HEIGHT))
                    .justify_center()
                    .gap(px(gap))
                    .cursor_pointer()
                    .children(lines.iter().map(|(client, window)| {
                        bar(ink, *client, left(window)).w_full().h(px(height))
                    }))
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

    /// The limits of the host, below their lines: what to use first, then the rest.
    pub(super) fn usage_panel(&self, window: &Window, cx: &Context<Self>) -> Div {
        let ink = self.ink();
        let muted = ink.rgb(MUTED);
        let details = self.usage_details();
        let now = unix_now();
        let ranked = rank(&details, now);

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
                    .chain(
                        d.failure
                            .as_ref()
                            .map(|report| (name(d.client).to_owned(), failure(report).to_owned())),
                    )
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

    fn usage_entry(&self, ink: Ink, ranked: &Ranked, now: u64) -> Div {
        let muted = ink.rgb(MUTED);
        let percent = left(&ranked.period);
        let mut label = name(ranked.client).to_owned();
        if !ranked.scope.is_empty() {
            label = format!("{label} · {}", ranked.scope);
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
                "比匀速少 {behind}%，省着用",
                "{behind}% ahead of an even pace, go easy"
            )
        } else {
            tr!("和匀速持平", "On an even pace").to_owned()
        }];
        notes.extend(ranked.shorter.iter().map(|w| {
            let (length, percent) = (length(w), left(w));
            let reset = reset(w).map_or_else(String::new, |reset| format!(" · {reset}"));
            format!("{length} {percent}%{reset}")
        }));
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                row()
                    .gap(px(8.))
                    .when(ranked.first, |s| {
                        s.child(
                            div()
                                .flex_none()
                                .px(px(6.))
                                .rounded(px(style::corner::SMALL))
                                .bg(ink.rgb(ACTION_BG))
                                .text_color(ink.rgb(CONFIRM_TEXT))
                                .child(tr!("先用", "Use first")),
                        )
                    })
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
            .child(bar(ink, ranked.client, percent).w_full().h(px(4.)))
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
