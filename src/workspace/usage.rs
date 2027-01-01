//! The subscription limits of the AI clients on the host of the current terminal: when they
//! are asked, what is kept, and the popup about a window that is almost used up.
use super::{Menu, Workspace};
use crate::settings;
use gpui::{AppContext, Context};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zoneterm_engine::host::{
    Host,
    usage::{self, Client, Report, Window},
};

/// The usage endpoints are rate limited, and the limit is shared with the user's sessions.
const INTERVAL: Duration = Duration::from_secs(15 * 60);
/// How often one client can be asked by hand.
const COOLDOWN: Duration = Duration::from_secs(60);
/// How long the pointer rests on the lines before the panel opens, and how long it may be
/// away before the panel closes.
const PEEK_OPEN: Duration = Duration::from_millis(150);
const PEEK_CLOSE: Duration = Duration::from_millis(300);
const TICK: Duration = Duration::from_secs(5);
/// Older values are not shown.
const MAX_AGE: u64 = 24 * 60 * 60;
/// The percentages left at which a line turns to a warning and to an error color.
pub(crate) const WARNING: u8 = 30;
pub(crate) const CRITICAL: u8 = 10;
/// The percentage left at which the popup tells about a window.
const NOTICE: u8 = 20;
const NOTICE_TIME: Duration = Duration::from_secs(10);
/// A later query may report a slightly moved reset time.
const RESET_GRACE: u64 = 10 * 60;
const ANNOUNCED: &str = "usage.json";

#[derive(Default)]
pub(crate) struct Usage {
    entries: HashMap<(Host, Client), Entry>,
    notices: Vec<Notice>,
    serial: usize,
    watching: Option<gpui::Task<()>>,
    /// The panel is open because the pointer is on the lines or on it. It takes no keys.
    peeking: bool,
    /// Whether the pointer is on the lines, and on the panel.
    pointer_on: [bool; 2],
    peek_timer: Option<gpui::Task<()>>,
}

#[derive(Default)]
struct Entry {
    /// The last values, and when the client fetched them.
    values: Option<(u64, Vec<Window>)>,
    /// Why the last query gave none.
    failure: Option<Report>,
    asked: Option<Instant>,
    busy: bool,
}

pub(crate) struct Notice {
    pub serial: usize,
    pub client: Client,
    pub host: Host,
    pub window: Window,
    _timer: gpui::Task<()>,
}

/// One group of limits that has a period to use up, and how far ahead or behind its use is.
#[derive(Debug, PartialEq)]
pub(crate) struct Ranked {
    pub client: Client,
    /// The model group of Antigravity, else empty.
    pub scope: String,
    /// The longest window, whose rest is lost when it is reset.
    pub period: Window,
    /// The percentage left minus the percentage of the period left: positive when using it
    /// evenly would have used more by now.
    pub surplus: i32,
    /// The other windows of the group, the shortest first.
    pub shorter: Vec<Window>,
    /// When a used-up shorter window opens again.
    pub blocked_until: Option<u64>,
    /// Whether this is the one to use now.
    pub first: bool,
}

/// The groups of `windows` that a line can stand for.
fn groups(client: Client, windows: &[Window]) -> Vec<Vec<&Window>> {
    let mut groups: Vec<Vec<&Window>> = Vec::new();
    for window in windows {
        // A limit of one model of Claude or Codex is part of the general one.
        if client != Client::Agy && !window.scope.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|g| g[0].scope == window.scope) {
            Some(group) => group.push(window),
            None => groups.push(vec![window]),
        }
    }
    groups
}

/// Which limits to use first: the more of one would be lost at its reset, the earlier it comes.
/// Used-up ones come last.
pub(crate) fn rank(usage: &[ClientUsage], now: u64) -> Vec<Ranked> {
    let mut ranked = Vec::new();
    for usage in usage {
        let Some((_, windows)) = &usage.values else {
            continue;
        };
        for mut group in groups(usage.client, windows) {
            group.sort_by_key(|w| w.minutes.unwrap_or(u32::MAX));
            // Without a reset time the period has not started, so nothing of it can be lost.
            let Some(at) = group
                .iter()
                .rposition(|w| w.minutes.is_some_and(|m| m > 0) && w.resets_at.is_some())
            else {
                continue;
            };
            let period = group.remove(at).clone();
            let length = f64::from(period.minutes.unwrap_or_default()) * 60.;
            let rest = period.resets_at.unwrap_or_default().saturating_sub(now) as f64;
            let time_left = (rest / length * 100.).clamp(0., 100.);
            ranked.push(Ranked {
                client: usage.client,
                scope: period.scope.clone(),
                surplus: (f64::from(left(&period)) - time_left).round() as i32,
                blocked_until: group
                    .iter()
                    .filter(|w| left(w) == 0)
                    .filter_map(|w| w.resets_at)
                    .max(),
                shorter: group.into_iter().cloned().collect(),
                period,
                first: false,
            });
        }
    }
    ranked.sort_by_key(|r| (left(&r.period) == 0, -r.surplus));
    if let Some(first) = ranked
        .iter_mut()
        .find(|r| left(&r.period) > 0 && r.blocked_until.is_none() && r.surplus > 0)
    {
        first.first = true;
    }
    ranked
}

/// What the pointer can rest on to keep the panel open.
#[derive(Clone, Copy)]
pub(crate) enum Hovered {
    Lines,
    Panel,
}

/// What the panel shows about one client.
pub(crate) struct ClientUsage {
    pub client: Client,
    /// Unix seconds of the values, and the windows that have not been reset.
    pub values: Option<(u64, Vec<Window>)>,
    pub failure: Option<Report>,
    pub busy: bool,
}

/// A window that the popup has told about.
#[derive(Serialize, Deserialize)]
struct Announced {
    host: String,
    client: String,
    minutes: u32,
    resets_at: u64,
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(crate) fn left(window: &Window) -> u8 {
    (100. - window.used).clamp(0., 100.) as u8
}

/// The window that stands for one group of limits: the shortest one, unless a longer one is
/// running out first.
fn leading<'a>(windows: impl Iterator<Item = &'a Window> + Clone) -> Option<&'a Window> {
    let shortest = windows
        .clone()
        .min_by_key(|w| w.minutes.unwrap_or(u32::MAX))?;
    let lowest = windows.min_by_key(|w| left(w))?;
    Some(
        if left(lowest) <= WARNING && left(lowest) < left(shortest) {
            lowest
        } else {
            shortest
        },
    )
}

/// The window that the line of `client` shows. A limit of one model of Claude or Codex does
/// not count. Antigravity has only groups, and the one with the least left is shown.
fn shown(client: Client, windows: &[Window]) -> Option<&Window> {
    if client != Client::Agy {
        return leading(windows.iter().filter(|w| w.scope.is_empty()));
    }
    windows
        .iter()
        .filter_map(|group| leading(windows.iter().filter(move |w| w.scope == group.scope)))
        .min_by_key(|w| left(w))
}

/// The general windows to tell about, the one with the least left first.
fn low(client: Client, windows: &[Window]) -> Vec<&Window> {
    let mut low: Vec<_> = windows
        .iter()
        .filter(|w| {
            client != Client::Agy
                && w.scope.is_empty()
                && w.minutes.is_some()
                && w.resets_at.is_some()
                && (1..=NOTICE).contains(&left(w))
        })
        .collect();
    low.sort_by_key(|w| left(w));
    low
}

/// Record the windows of `low` that were not told about, and return the first of them.
fn announce(host: &str, client: Client, low: Vec<Window>) -> Option<Window> {
    let now = unix_now();
    settings::update(ANNOUNCED, |announced: &mut Vec<Announced>| {
        announced.retain(|a| a.resets_at + RESET_GRACE > now);
        let mut first = None;
        for window in low {
            let (Some(minutes), Some(resets_at)) = (window.minutes, window.resets_at) else {
                continue;
            };
            if announced.iter().any(|a| {
                a.host == host
                    && a.client == client.name()
                    && a.minutes == minutes
                    && a.resets_at.abs_diff(resets_at) <= RESET_GRACE
            }) {
                continue;
            }
            announced.push(Announced {
                host: host.into(),
                client: client.name().into(),
                minutes,
                resets_at,
            });
            first.get_or_insert(window);
        }
        Ok(first)
    })
    // Without the record the popup would return after every query.
    .ok()
    .flatten()
}

impl Workspace {
    /// The host of the current terminal, else the one of the current workspace.
    pub(crate) fn usage_host(&self) -> Host {
        match self.current() {
            Some(tab) => self.hosts.host_of(&tab.directory),
            None => self.host().id.clone(),
        }
    }

    fn entry_values(entry: &Entry) -> Option<(u64, Vec<Window>)> {
        let now = unix_now();
        let (checked_at, windows) = entry.values.as_ref()?;
        let windows: Vec<_> = windows
            .iter()
            .filter(|w| w.resets_at.is_none_or(|at| at > now))
            .cloned()
            .collect();
        (now.saturating_sub(*checked_at) < MAX_AGE && !windows.is_empty())
            .then_some((*checked_at, windows))
    }

    /// The clients that have a line, in their fixed order, and what each line shows.
    pub(crate) fn usage_lines(&self) -> Vec<(Client, Window)> {
        let host = self.usage_host();
        Client::ALL
            .into_iter()
            .filter_map(|client| {
                let entry = self.usage.entries.get(&(host.clone(), client))?;
                let (_, windows) = Self::entry_values(entry)?;
                Some((client, shown(client, &windows)?.clone()))
            })
            .collect()
    }

    /// The clients of the card: the ones that are installed on the host.
    pub(crate) fn usage_details(&self) -> Vec<ClientUsage> {
        let host = self.usage_host();
        Client::ALL
            .into_iter()
            .filter_map(|client| {
                let entry = self.usage.entries.get(&(host.clone(), client))?;
                (entry.failure != Some(Report::Missing)).then(|| ClientUsage {
                    client,
                    values: Self::entry_values(entry),
                    failure: entry.failure.clone(),
                    busy: entry.busy,
                })
            })
            .collect()
    }

    /// Whether the pointer has opened the panel and nothing else covers the window.
    pub(crate) fn usage_peeking(&self) -> bool {
        self.usage.peeking
            && self.overlays.menu.is_none()
            && self.overlays.search.is_none()
            && !self.overlays.blocks_chrome()
    }

    /// The pointer has entered or left the lines or the panel.
    pub(crate) fn hover_usage(&mut self, part: Hovered, over: bool, cx: &mut Context<Self>) {
        // Going from one to the other, the entry can arrive before the exit.
        self.usage.pointer_on[part as usize] = over;
        let over = self.usage.pointer_on.contains(&true);
        if over == self.usage.peeking {
            self.usage.peek_timer = None;
            return;
        }
        let delay = if over { PEEK_OPEN } else { PEEK_CLOSE };
        self.usage.peek_timer = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(delay).await;
            let _ = view.update(cx, |app, cx| {
                app.usage.peeking = over;
                cx.notify();
            });
        }));
    }

    /// Keep the panel open until a click outside or Esc, or close it.
    pub(crate) fn pin_usage(&mut self, win: &mut gpui::Window, cx: &mut Context<Self>) {
        self.usage.peeking = false;
        self.usage.peek_timer = None;
        self.usage.pointer_on = Default::default();
        self.toggle_menu(Menu::Usage, win, cx);
    }

    /// The popups that are open, the oldest first.
    pub(crate) fn usage_notices(&self) -> &[Notice] {
        &self.usage.notices
    }

    pub(crate) fn dismiss_usage_notice(&mut self, serial: usize, cx: &mut Context<Self>) {
        self.usage.notices.retain(|n| n.serial != serial);
        cx.notify();
    }

    pub(crate) fn refresh_usage(&mut self, cx: &mut Context<Self>) {
        self.ask_usage(true, cx);
    }

    /// Ask while the window has the focus.
    pub(super) fn watch_usage(&mut self, cx: &mut Context<Self>) {
        // Tests must not run the clients of the user.
        if cfg!(any(test, feature = "window-test")) {
            return;
        }
        self.usage.watching = Some(cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let asked = view.update(cx, |app, cx| {
                    if app.terminal_focus.active {
                        app.ask_usage(false, cx);
                    }
                });
                if asked.is_err() {
                    return;
                }
            }
        }));
    }

    fn ask_usage(&mut self, by_hand: bool, cx: &mut Context<Self>) {
        let host = self.usage_host();
        if !usage::available(&host) || !self.hosts.get(&host).is_some_and(|h| h.ready()) {
            return;
        }
        for client in Client::ALL {
            let entry = self
                .usage
                .entries
                .entry((host.clone(), client))
                .or_default();
            let wait = if by_hand { COOLDOWN } else { INTERVAL };
            // An old client would read every transcript each time it is asked.
            if entry.busy
                || entry.asked.is_some_and(|at| at.elapsed() < wait)
                || (!by_hand && entry.failure == Some(Report::Outdated))
            {
                continue;
            }
            entry.busy = true;
            entry.asked = Some(Instant::now());
            let host = host.clone();
            cx.spawn(async move |view, cx| {
                let target = host.clone();
                let report = cx
                    .background_spawn(async move { usage::query(&target, client, wait) })
                    .await;
                let _ = view.update(cx, |app, cx| app.receive_usage(host, client, report, cx));
            })
            .detach();
            cx.notify();
        }
    }

    fn receive_usage(
        &mut self,
        host: Host,
        client: Client,
        report: Option<Report>,
        cx: &mut Context<Self>,
    ) {
        let entry = self
            .usage
            .entries
            .entry((host.clone(), client))
            .or_default();
        entry.busy = false;
        cx.notify();
        match report.unwrap_or(Report::Failed) {
            Report::Ready {
                checked_at,
                windows,
            } => {
                entry.failure = None;
                let low: Vec<_> = low(client, &windows).into_iter().cloned().collect();
                entry.values = Some((checked_at, windows));
                if !low.is_empty() {
                    self.announce_usage(host, client, low, cx);
                }
            }
            failure => {
                // Only a passing failure leaves the old values true.
                if failure != Report::Failed && failure != Report::Outdated {
                    entry.values = None;
                }
                entry.failure = Some(failure);
            }
        }
    }

    fn announce_usage(
        &mut self,
        host: Host,
        client: Client,
        low: Vec<Window>,
        cx: &mut Context<Self>,
    ) {
        let name = host.name().into_owned();
        cx.spawn(async move |view, cx| {
            let Some(window) = cx
                .background_spawn(async move { announce(&name, client, low) })
                .await
            else {
                return;
            };
            let _ = view.update(cx, |app, cx| {
                app.usage.serial += 1;
                let serial = app.usage.serial;
                let timer = cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(NOTICE_TIME).await;
                    let _ = view.update(cx, |app, cx| app.dismiss_usage_notice(serial, cx));
                });
                // Several clients can run low at once, and each popup stays for its time.
                app.usage
                    .notices
                    .retain(|n| n.client != client || n.host != host);
                app.usage.notices.push(Notice {
                    serial,
                    client,
                    host,
                    window,
                    _timer: timer,
                });
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(used: f32, minutes: u32, scope: &str) -> Window {
        Window {
            used,
            minutes: Some(minutes),
            resets_at: Some(unix_now() + 3600),
            scope: scope.into(),
        }
    }

    #[test]
    fn ranks_by_what_a_reset_would_lose() {
        const DAY: u64 = 24 * 60 * 60;
        let now = unix_now();
        let week = |left: f32, days: u64, scope: &str| Window {
            used: 100. - left,
            minutes: Some(10080),
            resets_at: Some(now + days * DAY),
            scope: scope.into(),
        };
        let usage = |client, windows| ClientUsage {
            client,
            values: Some((now, windows)),
            failure: None,
            busy: false,
        };
        let mut session = window(100., 300, "");
        session.resets_at = Some(now + 60);
        let mut unused = window(0., 10080, "B");
        unused.resets_at = None;
        let ranked = rank(
            &[
                usage(Client::Claude, vec![week(70., 6, "")]),
                usage(Client::Codex, vec![week(90., 1, ""), session]),
                usage(Client::Agy, vec![week(70., 2, "A"), unused]),
            ],
            now,
        );
        let order: Vec<_> = ranked
            .iter()
            .map(|r| (r.client, r.surplus, r.first))
            .collect();
        // The first one cannot be used now, so the next one is marked.
        assert_eq!(
            order,
            [
                (Client::Codex, 76, false),
                (Client::Agy, 41, true),
                (Client::Claude, -16, false),
            ]
        );
        assert_eq!(ranked[0].blocked_until, Some(now + 60));
    }

    #[test]
    fn a_line_shows_the_short_window_until_a_long_one_runs_out() {
        let mut windows = [
            window(20., 300, ""),
            window(60., 10080, ""),
            window(99., 300, "M"),
        ];
        assert_eq!(left(shown(Client::Claude, &windows).unwrap()), 80);
        windows[1].used = 75.;
        assert_eq!(
            shown(Client::Claude, &windows).unwrap().minutes,
            Some(10080)
        );
    }

    #[test]
    fn agy_shows_its_lowest_group_and_is_not_announced() {
        let windows = [window(10., 300, "A"), window(90., 300, "B")];
        assert_eq!(shown(Client::Agy, &windows).unwrap().scope, "B");
        assert!(low(Client::Agy, &windows).is_empty());
    }

    #[test]
    fn announces_only_general_windows_that_are_low_but_not_used_up() {
        let windows = [
            window(85., 300, ""),
            window(100., 10080, ""),
            window(95., 10080, "M"),
            window(50., 1440, ""),
        ];
        let low = low(Client::Codex, &windows);
        assert_eq!(low.len(), 1);
        assert_eq!(low[0].minutes, Some(300));
    }
}
