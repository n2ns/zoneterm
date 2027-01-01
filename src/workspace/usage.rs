//! The subscription limits of the AI clients on the host of the current terminal: when they
//! are asked, what is kept, and the popup about a window that is almost used up.
use super::Workspace;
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

/// What the card shows about one client.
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
