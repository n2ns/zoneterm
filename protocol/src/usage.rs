//! What `n2n-server usage` and `usage-costs` answer: the subscription limits of one AI client, and
//! what tasks in a directory have cost.

/// The clients whose limits can be queried, in the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Client {
    Claude,
    Codex,
    Agy,
}

impl Client {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Agy];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Agy => "agy",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|client| client.name() == name)
    }
}

/// One limit window.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// The used percentage, from 0 to 100.
    pub used: f32,
    /// The length of the window, if the client tells it.
    pub minutes: Option<u32>,
    /// Unix seconds.
    pub resets_at: Option<u64>,
    /// The model or model group of a limit that is not general, else empty.
    pub scope: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Ready {
        /// When the client fetched the values, in unix seconds.
        checked_at: u64,
        windows: Vec<Window>,
    },
    /// The client is not installed.
    Missing,
    SignedOut,
    /// The account has no limits to show.
    NoLimits,
    /// The client is too old to be asked.
    Outdated,
    Failed,
}

impl Report {
    pub fn encode(&self) -> String {
        match self {
            Self::Ready {
                checked_at,
                windows,
            } => {
                let number = |n: Option<u64>| n.map_or_else(|| "-".into(), |n| n.to_string());
                let mut text = format!("ready\t{checked_at}\n");
                for window in windows {
                    text.push_str(&format!(
                        "{}\t{}\t{}\t{}\n",
                        window.used,
                        number(window.minutes.map(u64::from)),
                        number(window.resets_at),
                        window.scope.replace(char::is_control, " "),
                    ));
                }
                text
            }
            Self::Missing => "missing\n".into(),
            Self::SignedOut => "signed-out\n".into(),
            Self::NoLimits => "no-limits\n".into(),
            Self::Outdated => "outdated\n".into(),
            Self::Failed => "failed\n".into(),
        }
    }

    pub fn decode(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let head = lines.next()?;
        Some(match head {
            "missing" => Self::Missing,
            "signed-out" => Self::SignedOut,
            "no-limits" => Self::NoLimits,
            "outdated" => Self::Outdated,
            "failed" => Self::Failed,
            _ => Self::Ready {
                checked_at: head.strip_prefix("ready\t")?.parse().ok()?,
                windows: lines
                    .map(|line| {
                        let mut fields = line.splitn(4, '\t');
                        Some(Window {
                            used: fields.next()?.parse().ok()?,
                            minutes: fields.next()?.parse().ok(),
                            resets_at: fields.next()?.parse().ok(),
                            scope: fields.next()?.to_owned(),
                        })
                    })
                    .collect::<Option<_>>()?,
            },
        })
    }
}

/// The limits of one client with what is known about its subscription.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// The last values, also when a later query failed.
    pub report: Report,
    /// The name of the plan, or empty.
    pub plan: String,
    /// What a full week of the plan is worth at API prices, in USD, and whether that is a guess
    /// because the client does not tell the exact plan.
    pub week_usd: f32,
    pub guessed: bool,
    /// What other computers and programs use per hour, in USD.
    pub elsewhere: f32,
    /// When the client may be asked again after failures, in unix seconds.
    pub retry_at: Option<u64>,
}

impl Answer {
    pub fn encode(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\n{}",
            self.plan.replace(char::is_control, " "),
            self.week_usd,
            self.guessed,
            self.elsewhere,
            self.retry_at.map_or_else(|| "-".into(), |n| n.to_string()),
            self.report.encode(),
        )
    }

    pub fn decode(text: &str) -> Option<Self> {
        let (head, report) = text.split_once('\n')?;
        let mut fields = head.split('\t');
        Some(Self {
            plan: fields.next()?.to_owned(),
            week_usd: fields.next()?.parse().ok()?,
            guessed: fields.next()?.parse().ok()?,
            elsewhere: fields.next()?.parse().ok()?,
            retry_at: fields.next()?.parse().ok(),
            report: Report::decode(report)?,
        })
    }
}

/// What most tasks in a directory stay below, in USD at API prices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Costs {
    /// A whole task, and a single prompt.
    pub long: f32,
    pub short: f32,
    /// How long most tasks take.
    pub hours: f32,
    /// The recorded tasks of the directory.
    pub tasks: u32,
    /// Whether each of the two limits follows the directory. Else it is that of all directories.
    pub by_directory: [bool; 2],
}

/// The answer of `usage-costs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CostReport {
    Ready(Costs),
    /// There are more records to read. Ask again.
    Reading,
    /// Too few tasks are recorded.
    TooFew,
}

impl CostReport {
    pub fn encode(&self) -> String {
        match self {
            Self::Ready(c) => format!(
                "{}\t{}\t{}\t{}\t{}\t{}\n",
                c.long, c.short, c.hours, c.tasks, c.by_directory[0], c.by_directory[1]
            ),
            Self::Reading => "reading\n".into(),
            Self::TooFew => "too-few\n".into(),
        }
    }

    pub fn decode(text: &str) -> Option<Self> {
        let line = text.trim_end();
        Some(match line {
            "reading" => Self::Reading,
            "too-few" => Self::TooFew,
            _ => {
                let mut fields = line.split('\t');
                Self::Ready(Costs {
                    long: fields.next()?.parse().ok()?,
                    short: fields.next()?.parse().ok()?,
                    hours: fields.next()?.parse().ok()?,
                    tasks: fields.next()?.parse().ok()?,
                    by_directory: [fields.next()?.parse().ok()?, fields.next()?.parse().ok()?],
                })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_survive_the_round_trip() {
        let ready = Report::Ready {
            checked_at: 7,
            windows: vec![
                Window {
                    used: 12.5,
                    minutes: Some(300),
                    resets_at: None,
                    scope: String::new(),
                },
                Window {
                    used: 100.,
                    minutes: None,
                    resets_at: Some(9),
                    scope: "Claude/GPT".into(),
                },
            ],
        };
        for report in [
            ready.clone(),
            Report::Missing,
            Report::Outdated,
            Report::Failed,
        ] {
            assert_eq!(Report::decode(&report.encode()), Some(report));
        }
        assert_eq!(Report::decode("garbage"), None);
        for report in [ready, Report::Failed] {
            let answer = Answer {
                report,
                plan: "Pro".into(),
                week_usd: 251.5,
                guessed: true,
                elsewhere: 0.,
                retry_at: None,
            };
            assert_eq!(Answer::decode(&answer.encode()), Some(answer));
        }
        let costs = Costs {
            long: 48.5,
            short: 1.,
            hours: 2.,
            tasks: 46,
            by_directory: [true, false],
        };
        for report in [CostReport::Ready(costs), CostReport::Reading] {
            assert_eq!(CostReport::decode(&report.encode()), Some(report));
        }
    }
}
