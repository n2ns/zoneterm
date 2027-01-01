//! How much a task in a directory is likely to cost.
//!
//! The logarithm of a cost is predicted from the mean of its directory, drawn towards the mean of
//! all directories as far as the directory has few records (partial pooling, with the variance
//! components of a one-way analysis). The limit adds the 80th percentile of the past errors.
//! Whether directories help at all is tested on the user's own records: every task is predicted
//! from the ones that had ended before it, and the directory counts only if its error is lower
//! than that of one limit for all with 95% confidence.
use super::history::{History, PAUSE, Turn};
use n2n_protocol::usage::Costs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt::Write;

/// The share of the tasks that stay below a limit.
const SHARE: f64 = 0.8;
/// Cheaper work is not a task.
const SMALLEST: f64 = 0.01;
/// The fewest earlier tasks for a prediction.
const FEWEST: usize = 30;
/// The most predictions of a test.
const TESTED: usize = 500;
const SAMPLES: usize = 2000;

/// A task or a single prompt, with the logarithm of its cost.
#[derive(Clone, Debug)]
pub(super) struct Unit {
    directory: u64,
    start: u64,
    end: u64,
    cost: f64,
}

/// Whether the directory predicts tasks and prompts, as tested last.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Trust {
    pub long: bool,
    pub short: bool,
    pub tested_at: u64,
}

fn by_session(turns: &[Turn]) -> Vec<Vec<&Turn>> {
    let mut sessions: HashMap<_, Vec<&Turn>> = HashMap::new();
    // A prompt without an answer, such as a command of the client, is no work.
    for turn in turns.iter().filter(|t| t.directory != 0 && t.usd > 0.) {
        sessions
            .entry((turn.codex, turn.session))
            .or_default()
            .push(turn);
    }
    let mut sessions: Vec<_> = sessions.into_values().collect();
    for turns in &mut sessions {
        turns.sort_by_key(|t| (t.start, t.end));
    }
    sessions
}

fn unit(turns: &[&Turn]) -> Option<Unit> {
    let usd: f64 = turns.iter().map(|t| t.usd).sum();
    // Where most of the turns ran.
    let directory = turns
        .iter()
        .max_by_key(|a| {
            (
                turns.iter().filter(|b| a.directory == b.directory).count(),
                a.directory,
            )
        })?
        .directory;
    (usd >= SMALLEST).then(|| Unit {
        directory,
        start: turns[0].start,
        end: turns.iter().map(|t| t.end).max().unwrap_or_default(),
        cost: usd.ln(),
    })
}

fn sorted(mut units: Vec<Unit>) -> Vec<Unit> {
    units.sort_by(|a, b| {
        (a.start, a.end, a.directory)
            .cmp(&(b.start, b.end, b.directory))
            .then(a.cost.total_cmp(&b.cost))
    });
    units
}

/// The work of a session without a long pause, with its subagents.
pub(super) fn tasks(turns: &[Turn]) -> Vec<Unit> {
    let mut units = Vec::new();
    for session in by_session(turns) {
        let (mut first, mut end) = (0, 0);
        for (i, turn) in session.iter().enumerate() {
            if i > first && turn.start.saturating_sub(end) > PAUSE {
                units.extend(unit(&session[first..i]));
                first = i;
            }
            end = end.max(turn.end);
        }
        units.extend(unit(&session[first..]));
    }
    sorted(units)
}

/// Each prompt with the subagents that started during its work.
pub(super) fn prompts(turns: &[Turn]) -> Vec<Unit> {
    let mut units = Vec::new();
    for session in by_session(turns) {
        let mut first = 0;
        for (i, turn) in session.iter().enumerate() {
            if i > first && !turn.subagent {
                units.extend(unit(&session[first..i]));
                first = i;
            }
        }
        units.extend(unit(&session[first..]));
    }
    sorted(units)
}

/// The value that `share` of the values stay below.
pub(super) fn quantile(values: &mut [f64], share: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    let at = share * (values.len() - 1) as f64;
    let (low, part) = (at as usize, at.fract());
    values[low] + (values[(low + 1).min(values.len() - 1)] - values[low]) * part
}

fn mean(values: impl ExactSizeIterator<Item = f64>) -> f64 {
    let count = values.len() as f64;
    values.sum::<f64>() / count
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Global,
    Directory,
    Pooled,
}

struct Fit {
    all: f64,
    /// The mean and the weight of each directory.
    directories: HashMap<u64, (f64, f64)>,
    limit: f64,
}

impl Fit {
    fn new(units: &[&Unit], kind: Kind) -> Self {
        let all = mean(units.iter().map(|u| u.cost));
        let mut groups: HashMap<u64, Vec<f64>> = HashMap::new();
        for unit in units {
            groups.entry(unit.directory).or_default().push(unit.cost);
        }
        let (n, k) = (units.len() as f64, groups.len() as f64);
        // In a fixed order, so that the sums are the same in every run.
        let mut stats: Vec<_> = groups
            .iter()
            .map(|(id, costs)| {
                let own = mean(costs.iter().copied());
                let spread: f64 = costs.iter().map(|c| (c - own).powi(2)).sum();
                (*id, own, costs.len() as f64, spread)
            })
            .collect();
        stats.sort_by_key(|s| s.0);
        let (mut within, mut between) = (1., 0.);
        if k >= 2. && n > k {
            within = stats.iter().map(|s| s.3).sum::<f64>() / (n - k);
            let of_means = stats.iter().map(|s| s.2 * (s.1 - all).powi(2)).sum::<f64>() / (k - 1.);
            let size = (n - stats.iter().map(|s| s.2 * s.2).sum::<f64>() / n) / (k - 1.);
            between = f64::max(0., (of_means - within) / size);
        }
        let weight = |count: f64| match kind {
            Kind::Global => 0.,
            Kind::Directory => 1.,
            Kind::Pooled if between == 0. => 0.,
            Kind::Pooled => count / (count + within / between),
        };
        let mut fit = Self {
            all,
            directories: stats.iter().map(|s| (s.0, (s.1, weight(s.2)))).collect(),
            limit: 0.,
        };
        let mut errors: Vec<_> = units
            .iter()
            .map(|u| u.cost - fit.center(u.directory))
            .collect();
        fit.limit = quantile(&mut errors, SHARE);
        fit
    }

    fn center(&self, directory: u64) -> f64 {
        self.directories
            .get(&directory)
            .map_or(self.all, |(own, weight)| {
                self.all + weight * (own - self.all)
            })
    }

    fn limit(&self, directory: u64) -> f64 {
        self.center(directory) + self.limit
    }
}

/// The quantile loss of each prediction, and how many costs stayed below their limit.
fn walk(units: &[Unit], kind: Kind) -> (Vec<f64>, usize) {
    let first = units.len().saturating_sub(TESTED);
    let (mut losses, mut below) = (Vec::new(), 0);
    for unit in &units[first..] {
        let past: Vec<_> = units.iter().filter(|u| u.end < unit.start).collect();
        if past.len() < FEWEST {
            continue;
        }
        let miss = unit.cost - Fit::new(&past, kind).limit(unit.directory);
        below += usize::from(miss <= 0.);
        losses.push((SHARE * miss).max((SHARE - 1.) * miss));
    }
    (losses, below)
}

/// The mean difference of two losses relative to the second, and its 95% interval. Blocks of
/// neighbouring tasks are drawn together, because they resemble each other.
fn compare(losses: &[f64], base: &[f64]) -> [f64; 3] {
    let scale = mean(base.iter().copied());
    let differences: Vec<_> = losses.iter().zip(base).map(|(a, b)| a - b).collect();
    let (count, block) = (differences.len(), (differences.len() / 20).max(1));
    let mut state = 1u64;
    let mut random = |below: usize| {
        // SplitMix64 with a fixed seed: the same records always give the same answer.
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % below as u64) as usize
    };
    let mut means: Vec<_> = (0..SAMPLES)
        .map(|_| {
            let (mut sum, mut drawn) = (0., 0);
            while drawn < count {
                let start = random(count - block + 1);
                for value in differences[start..start + block].iter().take(count - drawn) {
                    sum += value;
                    drawn += 1;
                }
            }
            sum / count as f64
        })
        .collect();
    [
        mean(differences.iter().copied()) / scale,
        quantile(&mut means, 0.025) / scale,
        quantile(&mut means, 0.975) / scale,
    ]
}

fn helps(units: &[Unit]) -> bool {
    let (base, _) = walk(units, Kind::Global);
    base.len() >= FEWEST && compare(&walk(units, Kind::Pooled).0, &base)[2] < 0.
}

pub(super) fn test(history: &History, now: u64) -> Trust {
    Trust {
        long: helps(&tasks(&history.turns)),
        short: helps(&prompts(&history.turns)),
        tested_at: now,
    }
}

/// `None` when too little is recorded.
pub(super) fn costs(history: &History, directory: u64) -> Option<Costs> {
    let (tasks, prompts) = (tasks(&history.turns), prompts(&history.turns));
    if tasks.len() < FEWEST || prompts.len() < FEWEST {
        return None;
    }
    let trust = history.trust?;
    let limit = |units: &[Unit], trusted: bool| {
        let kind = if trusted { Kind::Pooled } else { Kind::Global };
        Fit::new(&units.iter().collect::<Vec<_>>(), kind)
            .limit(directory)
            .exp() as f32
    };
    let mut hours: Vec<_> = tasks
        .iter()
        .map(|t| (t.end - t.start) as f64 / 3600.)
        .collect();
    Some(Costs {
        long: limit(&tasks, trust.long),
        short: limit(&prompts, trust.short),
        hours: quantile(&mut hours, SHARE) as f32,
        tasks: tasks.iter().filter(|t| t.directory == directory).count() as u32,
        by_directory: [trust.long, trust.short],
    })
}

/// The test as a table, for `n2n-server usage-backtest`.
pub(super) fn report(history: &History) -> String {
    let mut text = String::new();
    for (name, units) in [
        ("tasks", tasks(&history.turns)),
        ("prompts", prompts(&history.turns)),
    ] {
        let (base, _) = walk(&units, Kind::Global);
        let _ = writeln!(
            text,
            "{name}: {} recorded, {} predicted",
            units.len(),
            base.len()
        );
        if base.is_empty() {
            continue;
        }
        for (model, kind) in [
            ("one limit for all", Kind::Global),
            ("directory alone", Kind::Directory),
            ("directory, pooled", Kind::Pooled),
        ] {
            let (losses, below) = walk(&units, kind);
            let [change, low, high] = compare(&losses, &base).map(|x| x * 100.);
            let _ = writeln!(
                text,
                "  {model:<18} loss {:.3}  below limit {:.0}%  change {change:+.1}% [{low:+.1}%, {high:+.1}%]",
                mean(losses.iter().copied()),
                below as f64 / losses.len() as f64 * 100.,
            );
        }
        let _ = writeln!(
            text,
            "  used: {}",
            if helps(&units) {
                "directory, pooled"
            } else {
                "one limit for all"
            }
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 200 tasks of an hour in two directories, where the second costs `factor` times as much.
    fn history(factor: f64) -> History {
        let turns = (0..200u64)
            .map(|i| Turn {
                codex: false,
                session: i,
                directory: 1 + i % 2,
                start: i * 7200,
                end: i * 7200 + 3600,
                usd: (1. + (i * 7 % 10) as f64) * if i % 2 == 0 { 1. } else { factor },
                subagent: false,
                resets_at: 0,
            })
            .collect();
        let mut history = History::default();
        history.turns = turns;
        history.trust = Some(test(&history, 0));
        history
    }

    #[test]
    fn a_directory_counts_only_when_it_predicts() {
        let differ = history(20.);
        let (cheap, dear) = (costs(&differ, 1).unwrap(), costs(&differ, 2).unwrap());
        assert_eq!(cheap.by_directory, [true, true]);
        assert!(dear.long > 10. * cheap.long, "{dear:?} {cheap:?}");
        assert_eq!((cheap.tasks, cheap.hours), (100, 1.));
        let same = history(1.);
        assert_eq!(costs(&same, 1).unwrap().by_directory, [false, false]);
        assert_eq!(costs(&same, 1).unwrap().long, costs(&same, 2).unwrap().long);
        assert!(costs(&History::default(), 1).is_none());
    }

    #[test]
    fn a_pause_ends_a_task_and_subagents_belong_to_their_prompt() {
        let turn = |start, end, subagent| Turn {
            codex: true,
            session: 1,
            directory: 1,
            start,
            end,
            usd: 1.,
            subagent,
            resets_at: 0,
        };
        // The long first turn is no pause. The third one starts after a pause.
        let turns = [
            turn(0, 9000, false),
            turn(100, 200, true),
            turn(9100, 9200, false),
            turn(20000, 20100, false),
        ];
        let usd =
            |units: Vec<Unit>| -> Vec<f64> { units.iter().map(|u| u.cost.exp().round()).collect() };
        assert_eq!(usd(tasks(&turns)), [3., 1.]);
        assert_eq!(usd(prompts(&turns)), [2., 1., 1.]);
    }
}
