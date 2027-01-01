//! The limit lines in the title bar, their card and the popup about a low one.
use super::*;
use crate::workspace::usage::{CRITICAL, ClientUsage, Notice, WARNING, left, unix_now};
use zoneterm_engine::host::usage::{Client, Report, Window as Limit};

/// The shortest the lines get, and the room on either side of them.
const MIN_LINE: f32 = 36.;
const MARGIN: f32 = 16.;

fn name(client: Client) -> &'static str {
    match client {
        Client::Claude => "Claude",
        Client::Codex => "Codex",
        Client::Agy => "Antigravity",
    }
}

fn color(client: Client, percent: u8) -> Color {
    if percent <= CRITICAL {
        DANGER
    } else if percent <= WARNING {
        USAGE_WARNING
    } else {
        match client {
            Client::Claude => USAGE_CLAUDE,
            Client::Codex => USAGE_CODEX,
            Client::Agy => USAGE_AGY,
        }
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

/// What is left as the filled part of a line. The caller gives its size.
fn bar(ink: Ink, client: Client, percent: u8) -> Div {
    div().flex_none().rounded(px(3.)).bg(ink.rgb(BORDER)).child(
        div()
            .h_full()
            .w(gpui::relative(f32::from(percent) / 100.))
            .rounded(px(3.))
            .bg(ink.rgb(color(client, percent))),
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
        let view = cx.entity();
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
                    .hoverable_tooltip(move |_, cx| {
                        let view = view.clone();
                        cx.new(|cx| UsageCard::new(view, cx)).into()
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_usage(cx))),
            )
            .child(margin())
            .into_any_element()
    }

    fn usage_rows(&self, ink: Ink, usage: ClientUsage) -> Div {
        let muted = ink.rgb(MUTED);
        let mut block = div().flex().flex_col().gap(px(4.)).child(
            row()
                .gap(px(8.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name(usage.client)),
                )
                .child(div().flex_1())
                .child(div().text_color(muted).child(if usage.busy {
                    tr!("正在查询…", "Checking…").to_owned()
                } else {
                    match (&usage.failure, &usage.values) {
                        (Some(report), _) => failure(report).to_owned(),
                        (None, Some((checked_at, _))) => age(*checked_at),
                        (None, None) => String::new(),
                    }
                })),
        );
        for window in usage.values.iter().flat_map(|(_, windows)| windows) {
            let percent = left(window);
            block = block.child(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .w(self.settings().ui_extent(120.))
                            .child(title(window)),
                    )
                    .child(bar(ink, usage.client, percent).w(px(70.)).h(px(4.)))
                    .child(
                        div()
                            .w(self.settings().ui_extent(36.))
                            .child(format!("{percent}%")),
                    )
                    .child(div().flex_1().text_color(muted).children(reset(window))),
            );
        }
        block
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
            zoneterm_engine::host::Host::Ssh(alias) => format!(" · {alias}"),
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
            .border_color(ink.rgb(color(notice.client, percent)))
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

/// Every limit of the host, shown while the pointer is on the lines or on the card.
struct UsageCard {
    view: gpui::Entity<Workspace>,
    _changes: gpui::Subscription,
}

impl UsageCard {
    fn new(view: gpui::Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        let _changes = cx.observe(&view, |_, _, cx| cx.notify());
        Self { view, _changes }
    }
}

impl Render for UsageCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (face, size) = interface_text(window, cx, style::text::SMALL);
        let app = self.view.read(cx);
        let ink = app.ink();
        let view = self.view.clone();
        let rows: Vec<_> = app
            .usage_details()
            .into_iter()
            .map(|usage| app.usage_rows(ink, usage))
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .w(app.settings().ui_extent(380.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(style::corner::POPUP))
            .shadow_md()
            .bg(ink.rgb(POPUP_BG))
            .border_1()
            .border_color(ink.rgb(POPUP_BORDER))
            .font(face)
            .text_size(size)
            .text_color(ink.rgb(TEXT))
            .children(rows)
            .child(
                row().justify_end().child(
                    div()
                        .id("usage-refresh")
                        .px(px(9.))
                        .py(px(3.))
                        .rounded(px(style::corner::CONTROL))
                        .bg(ink.rgb(RAISED))
                        .cursor_pointer()
                        .child(tr!("刷新", "Refresh"))
                        .on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| this.refresh_usage(cx))
                        }),
                ),
            )
    }
}
