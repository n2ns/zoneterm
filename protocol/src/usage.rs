//! What `n2n-server usage` answers: the subscription limits of one AI client.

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
        for report in [ready, Report::Missing, Report::Outdated, Report::Failed] {
            assert_eq!(Report::decode(&report.encode()), Some(report));
        }
        assert_eq!(Report::decode("garbage"), None);
    }
}
