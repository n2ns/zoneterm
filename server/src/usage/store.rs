//! What all windows on a host share about usage: the last answers of the clients, when they may be
//! asked again, and the figures of the session records. Nothing here names an account or a path.
use super::history::{History, RESET_GRACE};
use super::plans;
use n2n_protocol::usage::{Answer, Client, Report, Window};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const FIRST_WAIT: u64 = 15 * MINUTE;
const LONGEST_WAIT: u64 = 4 * HOUR;
/// How far back the use on other computers is looked at, and the shortest time that tells.
const RECENT: u64 = 3 * HOUR;
const SHORTEST: u64 = 10 * MINUTE;
/// A plan is measured from weeks of which this percentage was used while watching.
const MEASURED: f64 = 20.;
/// How many such weeks replace the published value.
const WEEKS: usize = 3;
const WEEK: u32 = 7 * 1440;
const KEPT: u64 = 30 * 24 * HOUR;

/// Not `~/.n2n-server`, where an installation removes everything that is not in use.
pub(super) fn dir(home: &Path) -> Option<PathBuf> {
    let dir = home
        .join(".local/state")
        .join(n2n_protocol::APP_ID)
        .join("usage");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .ok()?;
    Some(dir)
}

pub(super) fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Replace the file at once, so that a reader without the lock sees the old or the new one.
pub(super) fn write(path: &Path, value: &impl Serialize) -> Option<()> {
    let new = path.with_extension(format!("{}.new", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&new)
        .ok()?;
    let written = serde_json::to_vec(value)
        .ok()
        .and_then(|bytes| file.write_all(&bytes).ok())
        .and_then(|()| std::fs::rename(&new, path).ok());
    if written.is_none() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

/// Wait for the lock `name`. It is held until the file is dropped.
pub(super) fn lock(dir: &Path, name: &str) -> Option<File> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join(name).with_extension("lock"))
        .ok()?;
    // SAFETY: the descriptor is open.
    while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return None;
        }
    }
    Some(file)
}

/// How long to wait after this many failures in a row: 15, 30, 60 and 120 minutes, then 4 hours.
/// `random` from 0 to 1 adds up to a fifth, so that computers do not ask at the same time.
fn wait(failures: u32, random: f64) -> u64 {
    let wait = FIRST_WAIT << failures.saturating_sub(1).min(8);
    ((wait as f64 * (1. + random / 5.)) as u64).min(LONGEST_WAIT)
}

fn random() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    f64::from(nanos % 1000) / 1000.
}

/// How much of the longest limit was used at a time.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Sample {
    at: u64,
    used: f64,
    resets_at: u64,
}

/// What a client answered when it was asked, or what it recorded itself.
pub(super) struct Asked {
    pub report: Report,
    /// As the client names it.
    pub plan: Option<String>,
}

impl From<Report> for Asked {
    fn from(report: Report) -> Self {
        Self { report, plan: None }
    }
}

/// What is known about one client.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Record {
    /// The last answer, encoded.
    report: String,
    asked_at: u64,
    failures: u32,
    retry_at: Option<u64>,
    /// As the client names it.
    pub plan: String,
    /// When the plan was last looked up.
    pub plan_at: u64,
    samples: Vec<Sample>,
    /// The first and the last sample of each week.
    weeks: Vec<[Sample; 2]>,
}

fn longest(windows: &[Window]) -> Option<&Window> {
    windows
        .iter()
        .filter(|w| w.scope.is_empty() && w.resets_at.is_some())
        .max_by_key(|w| w.minutes)
}

impl Record {
    fn path(dir: &Path, client: Client) -> PathBuf {
        dir.join(client.name()).with_extension("json")
    }

    pub(super) fn load(dir: &Path, client: Client) -> Self {
        read(&Self::path(dir, client)).unwrap_or_default()
    }

    pub(super) fn save(&self, dir: &Path, client: Client) -> Option<()> {
        write(&Self::path(dir, client), self)
    }

    fn report(&self) -> Option<Report> {
        Report::decode(&self.report)
    }

    /// Whether the client need not or must not be asked now.
    pub(super) fn settled(&self, max_age: u64, now: u64) -> bool {
        if self.retry_at.is_some_and(|at| at > now) {
            return true;
        }
        let reset = matches!(self.report(), Some(Report::Ready { windows, .. })
            if windows.iter().any(|w| w.resets_at.is_some_and(|at| at <= now)));
        let max_age = if reset { max_age.min(MINUTE) } else { max_age };
        self.retry_at.is_none() && now.saturating_sub(self.asked_at) < max_age
    }

    /// Keep an answer. After a failure the last values stay, and the next query has to wait.
    pub(super) fn receive(&mut self, asked: Asked, now: u64) {
        // The values can come from a cache of the client.
        self.asked_at = match asked.report {
            Report::Ready { checked_at, .. } => checked_at,
            _ => now,
        };
        if let Some(plan) = asked.plan {
            self.plan = plan;
            self.plan_at = now;
        }
        if matches!(asked.report, Report::Failed | Report::Outdated) {
            self.failures += 1;
            self.retry_at = Some(now + wait(self.failures, random()));
            if !matches!(self.report(), Some(Report::Ready { .. })) {
                self.report = asked.report.encode();
            }
            return;
        }
        self.failures = 0;
        self.retry_at = None;
        self.values(&asked.report);
    }

    /// Take over values that the client recorded during its own work, if they are newer and of
    /// the same account: the longest limit has the same reset.
    pub(super) fn recorded(&mut self, asked: Asked) {
        let (
            Some(Report::Ready {
                checked_at,
                windows,
            }),
            Report::Ready {
                checked_at: at,
                windows: new,
            },
        ) = (self.report(), &asked.report)
        else {
            return;
        };
        let same = |w: &Window| {
            new.iter().any(|n| {
                n.scope == w.scope
                    && n.minutes == w.minutes
                    && n.resets_at
                        .zip(w.resets_at)
                        .is_some_and(|(a, b)| a.abs_diff(b) <= RESET_GRACE)
            })
        };
        let known = windows
            .iter()
            .max_by_key(|w| (w.resets_at.is_some(), w.minutes));
        if *at > checked_at && known.is_some_and(same) {
            // These values come from the service too, so it answers again.
            self.asked_at = self.asked_at.max(*at);
            self.failures = 0;
            self.retry_at = None;
            if let Some(plan) = asked.plan {
                self.plan = plan;
                self.plan_at = *at;
            }
            self.values(&asked.report);
        }
    }

    fn values(&mut self, report: &Report) {
        self.report = report.encode();
        let Report::Ready {
            checked_at,
            windows,
        } = report
        else {
            return;
        };
        // The groups of Antigravity have no records to compare with, so the busiest stands for all.
        let window = longest(windows).or_else(|| {
            windows
                .iter()
                .filter(|w| w.minutes == Some(WEEK) && w.resets_at.is_some())
                .max_by(|a, b| a.used.total_cmp(&b.used))
        });
        let Some(window) = window else {
            return;
        };
        let sample = Sample {
            at: *checked_at,
            used: window.used.into(),
            resets_at: window.resets_at.unwrap_or_default(),
        };
        if self.samples.last().is_some_and(|last| last.at >= sample.at) {
            return;
        }
        self.samples.retain(|s| s.at + RECENT >= sample.at);
        self.samples.push(sample);
        if window.minutes != Some(WEEK) {
            return;
        }
        self.weeks.retain(|[_, last]| last.at + KEPT >= sample.at);
        match self
            .weeks
            .iter_mut()
            .find(|[first, _]| first.resets_at.abs_diff(sample.resets_at) <= RESET_GRACE)
        {
            Some(week) => week[1] = sample,
            None => self.weeks.push([sample; 2]),
        }
    }

    /// The worth of a full week in USD. Use on other computers makes a measured week look
    /// smaller than it is, so the larger ones count.
    fn measured(&self, client: Client, history: &History, one_account: bool) -> Option<f64> {
        let mut measured: Vec<f64> = match client {
            Client::Codex => history
                .weeks
                .iter()
                .filter(|w| w.plan == self.plan && w.minutes == WEEK)
                .map(|w| (w.high - w.low, w.usd))
                .collect::<Vec<_>>(),
            // Its records do not tell which account paid.
            Client::Claude if one_account => self
                .weeks
                .iter()
                .map(|[first, last]| {
                    let usd = history.spent(false, last.resets_at, first.at, last.at);
                    (last.used - first.used, usd)
                })
                .collect(),
            _ => Vec::new(),
        }
        .into_iter()
        .filter(|(used, _)| *used >= MEASURED)
        .map(|(used, usd)| usd / used * 100.)
        .collect();
        (measured.len() >= WEEKS).then(|| super::model::quantile(&mut measured, 0.75))
    }

    /// What is used per hour beyond the records of this computer. Percentages are whole
    /// numbers, so one of them may be rounding.
    fn elsewhere(&self, client: Client, history: &History, week_usd: f64) -> f64 {
        let Some(last) = self.samples.last() else {
            return 0.;
        };
        let Some(first) = self
            .samples
            .iter()
            .find(|s| s.resets_at.abs_diff(last.resets_at) <= RESET_GRACE && s.used <= last.used)
        else {
            return 0.;
        };
        let seconds = last.at - first.at;
        if seconds < SHORTEST {
            return 0.;
        }
        let used = (last.used - first.used - 1.).max(0.) / 100. * week_usd;
        let here = match client {
            Client::Agy => 0.,
            _ => history.spent(client == Client::Codex, last.resets_at, first.at, last.at),
        };
        (used - here).max(0.) / seconds as f64 * HOUR as f64
    }

    pub(super) fn answer(&self, client: Client, history: &History, one_account: bool) -> Answer {
        let plan = plans::plan(client, &self.plan);
        let measured = self.measured(client, history, one_account);
        let week_usd = measured.unwrap_or(plan.week_usd);
        Answer {
            report: self.report().unwrap_or(Report::Failed),
            plan: plan.name,
            week_usd: week_usd as f32,
            guessed: plan.guessed && measured.is_none(),
            elsewhere: self.elsewhere(client, history, week_usd) as f32,
            retry_at: self.retry_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::history::Turn;
    use super::*;

    fn week(at: u64, used: f32) -> Asked {
        Asked {
            report: Report::Ready {
                checked_at: at,
                windows: vec![Window {
                    used,
                    minutes: Some(WEEK),
                    resets_at: Some(1_000_000),
                    scope: String::new(),
                }],
            },
            plan: Some("prolite".into()),
        }
    }

    #[test]
    fn failures_in_a_row_wait_longer_and_keep_the_values() {
        let minutes: Vec<_> = (1..=7).map(|n| wait(n, 0.) / MINUTE).collect();
        assert_eq!(minutes, [15, 30, 60, 120, 240, 240, 240]);
        assert_eq!(wait(1, 1.), 18 * MINUTE);

        let mut record = Record::default();
        record.receive(week(1000, 10.), 1000);
        let mut now = 2000;
        for failures in 1..=3 {
            record.receive(Report::Failed.into(), now);
            let retry_at = record.retry_at.unwrap();
            assert!(retry_at >= now + wait(failures, 0.));
            // Asking by hand does not get around it.
            assert!(record.settled(0, retry_at - 1));
            assert!(!record.settled(900, retry_at));
            now = retry_at;
        }
        let answer = record.answer(Client::Codex, &History::default(), true);
        assert!(matches!(
            answer.report,
            Report::Ready {
                checked_at: 1000,
                ..
            }
        ));
        assert_eq!((answer.plan.as_str(), answer.week_usd), ("Pro 100", 927.));
        // Values from the work of the client end the wait. Those of another account do not.
        let mut other = week(now, 50.);
        if let Report::Ready { windows, .. } = &mut other.report {
            windows[0].resets_at = Some(2_000_000);
        }
        record.recorded(other);
        assert!(record.retry_at.is_some());
        record.recorded(week(now, 11.));
        assert_eq!((record.retry_at, record.failures), (None, 0));
    }

    #[test]
    fn two_windows_ask_once() {
        let dir = tempfile::tempdir().unwrap();
        let asked = std::sync::atomic::AtomicU32::new(0);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    let _lock = lock(dir.path(), "codex").unwrap();
                    let mut record = Record::load(dir.path(), Client::Codex);
                    if !record.settled(900, 1000) {
                        asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        record.receive(week(1000, 10.), 1000);
                        record.save(dir.path(), Client::Codex).unwrap();
                    }
                });
            }
        });
        assert_eq!(asked.into_inner(), 1);
    }

    #[test]
    fn use_elsewhere_is_what_the_records_do_not_explain() {
        let mut filled = Record::default();
        filled.receive(week(0, 10.), 0);
        filled.receive(week(HOUR, 21.), HOUR);
        let mut history = History::default();
        let rate = |history: &History| filled.answer(Client::Codex, history, true).elsewhere;
        // 10 of 927 USD in an hour, after one percent for rounding.
        assert!((rate(&history) - 92.7).abs() < 0.1);
        history.turns.push(Turn {
            codex: true,
            session: 1,
            directory: 1,
            start: 0,
            end: HOUR,
            usd: 90.,
            subagent: false,
            resets_at: 1_000_000,
        });
        assert!((rate(&history) - 2.7).abs() < 0.1);
    }
}
