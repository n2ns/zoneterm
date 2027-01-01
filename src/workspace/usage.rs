//! The subscription limits of the AI clients on the host of the current terminal: when they
//! are asked, what is kept, which one fits the next task, and the popup about a window that is
//! almost used up.
use super::{Menu, Workspace};
use crate::{root, settings};
use engine::host::{
    Host,
    usage::{self, Answer, Client, CostReport, Costs, Report, Window},
};
use gpui::{AppContext, Context};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often n2n-server is asked. It reads what the clients record, and asks a client itself only
/// when nothing younger than `FRESH` is known: the usage endpoints are rate limited, and the limit
/// is shared with the user's sessions.
const INTERVAL: Duration = Duration::from_secs(5 * 60);
const FRESH: Duration = Duration::from_secs(15 * 60);
/// How often one client can be asked by hand.
const COOLDOWN: Duration = Duration::from_secs(60);
/// How long the pointer rests on the lines before the panel opens, and how long it may be
/// away before the panel closes.
const PEEK_OPEN: Duration = Duration::from_millis(150);
const PEEK_CLOSE: Duration = Duration::from_millis(300);
const TICK: Duration = Duration::from_secs(5);
/// Older values are not shown.
const MAX_AGE: u64 = 24 * 60 * 60;
/// Values of this age in seconds have a dimmed line, and older ones recommend nothing.
const STALE: u64 = 30 * 60;
const EXPIRED: u64 = 2 * 60 * 60;
/// The share of a 5-hour limit that a long task and a prompt need with a plan of 20 dollars, and
/// the worth of a week of such a plan. Larger plans need less.
const SHORT_LIMIT: [f32; 2] = [50., 5.];
const SMALL_PLAN: f32 = 250.;
/// The percentages left at which a line starts with a warning and with an error color.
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
    /// What tasks cost, by host and directory.
    costs: HashMap<(Host, String), CostEntry>,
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
    subscription: Subscription,
    asked: Option<Instant>,
    busy: bool,
}

/// What the limits of a client are worth.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Subscription {
    pub plan: String,
    pub week_usd: f32,
    /// The client does not tell the exact plan.
    pub guessed: bool,
    /// USD per hour that other computers and programs use.
    pub elsewhere: f32,
    /// When the client is asked again after a failure, in unix seconds.
    pub retry_at: Option<u64>,
}

#[derive(Default)]
struct CostEntry {
    report: Option<CostReport>,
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
    pub subscription: Subscription,
    /// What is left of the period in USD, where the worth of the group is known.
    pub usd: Option<f32>,
    /// Whether this is the one for the next long task, and for a prompt.
    pub first: [bool; 2],
}

impl Ranked {
    /// Whether enough is left for a task that costs `usd` and takes `hours`, after what others
    /// use meanwhile.
    fn holds(&self, usd: f32, hours: f32, short_limit: f32) -> bool {
        let worth = self.subscription.week_usd;
        let needed = (short_limit * SMALL_PLAN / worth).min(short_limit);
        self.usd
            .is_some_and(|left| left - self.subscription.elsewhere * hours >= usd)
            && left(&self.period) > 0
            && self
                .shorter
                .iter()
                .all(|w| left(w) > 0 && f32::from(left(w)) >= needed)
    }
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
/// Used-up ones come last. The first one that holds a task of `costs` is the one for it.
pub(crate) fn rank(usage: &[ClientUsage], costs: Option<&Costs>, now: u64) -> Vec<Ranked> {
    let mut ranked = Vec::new();
    for usage in usage {
        let Some((checked_at, windows)) = &usage.values else {
            continue;
        };
        for mut group in groups(usage.client, windows) {
            group.sort_by_key(|w| w.minutes.unwrap_or(u32::MAX));
            let Some(at) = group.iter().rposition(|w| w.minutes.is_some_and(|m| m > 0)) else {
                continue;
            };
            let period = group.remove(at).clone();
            let length = f64::from(period.minutes.unwrap_or_default()) * 60.;
            // Without a reset time the period has not started, so all of it is left.
            let time_left = period.resets_at.map_or(100., |at| {
                (at.saturating_sub(now) as f64 / length * 100.).clamp(0., 100.)
            });
            // Only the worth of the Gemini models of Antigravity has been measured.
            let measured = usage.client != Client::Agy || period.scope == "Gemini";
            let fresh = now.saturating_sub(*checked_at) <= EXPIRED;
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
                usd: (measured && fresh)
                    .then(|| usage.subscription.week_usd * f32::from(left(&period)) / 100.),
                subscription: usage.subscription.clone(),
                period,
                first: [false; 2],
            });
        }
    }
    ranked.sort_by_key(|r| (left(&r.period) == 0, -r.surplus));
    if let Some(costs) = costs {
        let tasks = [(costs.long, costs.hours), (costs.short, 0.)];
        for (task, (usd, hours)) in tasks.into_iter().enumerate() {
            if let Some(first) = ranked
                .iter_mut()
                .find(|r| r.holds(usd, hours, SHORT_LIMIT[task]))
            {
                first.first[task] = true;
            }
        }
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
    pub subscription: Subscription,
    pub busy: bool,
}

/// A line of the title bar.
pub(crate) struct Line {
    pub client: Client,
    pub window: Window,
    /// The values are old.
    pub stale: bool,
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
    pub(crate) fn usage_lines(&self) -> Vec<Line> {
        let host = self.usage_host();
        Client::ALL
            .into_iter()
            .filter_map(|client| {
                let entry = self.usage.entries.get(&(host.clone(), client))?;
                let (checked_at, windows) = Self::entry_values(entry)?;
                Some(Line {
                    client,
                    window: shown(client, &windows)?.clone(),
                    stale: unix_now().saturating_sub(checked_at) > STALE,
                })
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
                    subscription: entry.subscription.clone(),
                    busy: entry.busy,
                })
            })
            .collect()
    }

    /// The start directory of the current terminal, else the one of the current workspace.
    fn usage_directory(&self) -> Option<String> {
        let root = match self.current() {
            Some(tab) => tab.directory.as_str(),
            None => self.project_root()?,
        };
        Some(root::path(root).to_owned())
    }

    /// What tasks in the directory of the current terminal cost.
    pub(crate) fn usage_costs(&self) -> Option<CostReport> {
        let directory = self.usage_directory()?;
        self.usage
            .costs
            .get(&(self.usage_host(), directory))?
            .report
    }

    /// The limits in the order to use them, with the ones for the next tasks.
    pub(crate) fn usage_ranked(&self, details: &[ClientUsage]) -> Vec<Ranked> {
        let costs = match self.usage_costs() {
            Some(CostReport::Ready(costs)) => Some(costs),
            _ => None,
        };
        rank(details, costs.as_ref(), unix_now())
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
        self.ask_costs(&host, cx);
        for client in Client::ALL {
            let entry = self
                .usage
                .entries
                .entry((host.clone(), client))
                .or_default();
            let (wait, fresh) = if by_hand {
                (COOLDOWN, COOLDOWN)
            } else {
                (INTERVAL, FRESH)
            };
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
                let answer = cx
                    .background_spawn(async move { usage::query(&target, client, fresh) })
                    .await;
                let _ = view.update(cx, |app, cx| app.receive_usage(host, client, answer, cx));
            })
            .detach();
            cx.notify();
        }
    }

    fn ask_costs(&mut self, host: &Host, cx: &mut Context<Self>) {
        let Some(directory) = self.usage_directory() else {
            return;
        };
        let key = (host.clone(), directory);
        let entry = self.usage.costs.entry(key.clone()).or_default();
        // The first reading of the records takes several calls.
        let reading = entry.report == Some(CostReport::Reading);
        if entry.busy || (!reading && entry.asked.is_some_and(|at| at.elapsed() < INTERVAL)) {
            return;
        }
        entry.busy = true;
        entry.asked = Some(Instant::now());
        cx.spawn(async move |view, cx| {
            let (host, directory) = key.clone();
            let report = cx
                .background_spawn(async move { usage::costs(&host, &directory) })
                .await;
            let _ = view.update(cx, |app, cx| {
                let entry = app.usage.costs.entry(key).or_default();
                entry.busy = false;
                // A failure leaves the old figures, which change slowly.
                entry.report = report.or(entry.report);
                cx.notify();
            });
        })
        .detach();
    }

    fn receive_usage(
        &mut self,
        host: Host,
        client: Client,
        answer: Option<Answer>,
        cx: &mut Context<Self>,
    ) {
        let entry = self
            .usage
            .entries
            .entry((host.clone(), client))
            .or_default();
        entry.busy = false;
        cx.notify();
        let report = match answer {
            Some(answer) => {
                entry.subscription = Subscription {
                    plan: answer.plan,
                    week_usd: answer.week_usd,
                    guessed: answer.guessed,
                    elsewhere: answer.elsewhere,
                    retry_at: answer.retry_at,
                };
                answer.report
            }
            None => Report::Failed,
        };
        match report {
            Report::Ready {
                checked_at,
                windows,
            } => {
                // After a failure n2n-server answers with the last values.
                entry.failure = entry.subscription.retry_at.map(|_| Report::Failed);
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
            subscription: Subscription {
                week_usd: 1000.,
                ..Default::default()
            },
            busy: false,
        };
        let costs = Costs {
            long: 400.,
            short: 1.,
            hours: 2.,
            tasks: 30,
            by_directory: [true; 2],
        };
        let mut session = window(100., 300, "");
        session.resets_at = Some(now + 60);
        let mut unused = window(0., 10080, "B");
        unused.resets_at = None;
        let mut clients = [
            usage(Client::Claude, vec![week(70., 6, "")]),
            usage(Client::Codex, vec![week(90., 1, ""), session]),
            usage(Client::Agy, vec![week(70., 2, "Gemini"), unused]),
        ];
        let ranked = rank(&clients, Some(&costs), now);
        let order: Vec<_> = ranked
            .iter()
            .map(|r| (r.client, r.surplus, r.first))
            .collect();
        // The first one cannot be used now, so the next one is marked.
        assert_eq!(
            order,
            [
                (Client::Codex, 76, [false; 2]),
                (Client::Agy, 41, [true; 2]),
                (Client::Agy, 0, [false; 2]),
                (Client::Claude, -16, [false; 2]),
            ]
        );
        assert_eq!(ranked[0].blocked_until, Some(now + 60));

        // Use on other computers leaves 300 of 700 dollars for a task of two hours.
        clients[2].subscription.elsewhere = 200.;
        let first = |clients: &[ClientUsage]| -> Vec<_> {
            let ranked = rank(clients, Some(&costs), now);
            ranked.iter().map(|r| (r.client, r.first)).collect()
        };
        assert_eq!(
            first(&clients)[1..],
            [
                (Client::Agy, [false, true]),
                (Client::Agy, [false; 2]),
                (Client::Claude, [true, false]),
            ]
        );
        // Old values recommend nothing, and neither does a small plan.
        clients[2].values.as_mut().unwrap().0 = now - EXPIRED - 1;
        clients[0].subscription.week_usd = 100.;
        assert_eq!(first(&clients)[1].1, [false; 2]);
        assert_eq!(first(&clients)[3].1, [false, true]);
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
