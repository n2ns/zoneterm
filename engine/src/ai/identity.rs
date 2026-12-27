use super::{
    activity::Activity,
    protocol::{self, Change, Effect, Record},
    registry::Owners,
    status::Owned,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use n2n_protocol::reports::{Event, osc, signature};
use subtle::ConstantTimeEq;

use crate::Agent;

enum Monitor<'a> {
    Foreground(Option<Agent>, Option<u32>),
    Stopped,
    Source(Agent, u32, Option<(Event, &'a str)>),
    Cwd(String),
    Exit(u8),
    Launcher(u32),
    Identity(Agent, Owned),
}

// Each PTY owns a binding. Only its own monitor can bind the foreground PID.
#[derive(Default)]
pub struct Binding {
    token: String,
    owners: Owners,
    // A signed report can precede the monitor's first foreground sample.
    // Keep one candidate invisible until the PTY confirms its process group.
    early: Option<Box<Activity>>,
    // OSC 633 can clear the UI before the foreground monitor confirms exit.
    awaiting_exit: Option<(Agent, Option<crate::SessionId>)>,
}

impl Binding {
    pub fn new(token: String) -> Self {
        Self {
            token,
            ..Self::default()
        }
    }

    pub(crate) fn has_pending_source(&self) -> bool {
        self.early.is_some()
    }

    // Capture only an unambiguous signed ID before clearing the foreground binding.
    pub(crate) fn exit_target(
        &self,
        activity: &Activity,
    ) -> Option<(Agent, Option<crate::SessionId>)> {
        let thread = activity
            .signed_id()
            .or(activity.ended_session.as_ref())
            .filter(|_| !self.has_pending_source());
        Some((activity.agent()?, thread.cloned()))
    }

    /// The prompt of a Windows shell is back, so no client runs in front of it. Its wrapper
    /// reports that too, unless something ended it.
    pub(crate) fn prompt(&mut self, activity: &mut Activity) -> Change {
        if activity.agent().is_none() && self.early.is_none() {
            return Change::default();
        }
        let ended = self.exit_target(activity);
        self.early = None;
        activity.bind_foreground(None, None);
        Change {
            switched: true,
            notify: true,
            effect: Effect::ClearTitle,
            ended,
        }
    }

    pub(crate) fn dispatch(&mut self, activity: &mut Activity, payload: &[u8]) -> Change {
        let previous = activity.input_owner();
        let mut replaced = false;
        let mut effect = Effect::None;
        let mut ended = None;
        let changed = if let Some(record) = protocol::decode(payload) {
            match record {
                Record::ShellRunning => {
                    self.awaiting_exit = None;
                    false
                }
                Record::ShellEnd => {
                    if activity.agent().is_some() {
                        self.awaiting_exit = self.exit_target(activity);
                    }
                    activity.shell_end()
                }
                Record::Client(agent, event, data) => {
                    if let Some(candidate) = &mut self.early
                        && candidate.agent() == Some(agent)
                    {
                        let owner = candidate.input_owner();
                        candidate.unsigned_event(agent, event, data);
                        replaced = owner != candidate.input_owner();
                        false
                    } else {
                        activity.unsigned_event(agent, event, data)
                    }
                }
            }
        } else if let Some(signal) = self.monitor(payload) {
            // Late tool and exit hooks cannot establish or replace an owner.
            if let Monitor::Source(agent, group, Some((event, id))) = signal
                && agent.adapter().status.hooks
                && event.follows_turn()
            {
                if activity.tool_event(agent, group, event, id) {
                    let ended = event == Event::End;
                    return Change {
                        switched: ended,
                        notify: true,
                        effect: if ended {
                            Effect::ClearTitle
                        } else {
                            Effect::None
                        },
                        ..Change::default()
                    };
                }
                if let Some(candidate) = &mut self.early {
                    candidate.tool_event(agent, group, event, id);
                }
                return Change::default();
            }
            if matches!(signal, Monitor::Foreground(None, _) | Monitor::Exit(_)) {
                ended = self.exit_target(activity).or(self.awaiting_exit.take());
            } else if !matches!(signal, Monitor::Cwd(_)) {
                self.awaiting_exit = None;
            }
            match signal {
                Monitor::Launcher(pid) => {
                    return Change {
                        effect: Effect::Launcher(pid),
                        ..Change::default()
                    };
                }
                Monitor::Identity(agent, owned) => {
                    replaced = owned.replaced;
                    activity.owner_event(agent, &owned);
                }
                Monitor::Cwd(path) => effect = Effect::Cwd(path),
                // The client still runs, so it has no exit target.
                Monitor::Stopped => {
                    self.early = None;
                    replaced = activity.bind_foreground(None, None);
                    effect = Effect::ClearTitle;
                }
                Monitor::Foreground(agent, group) => {
                    replaced = activity.bind_foreground(agent, group);
                    if replaced || agent.is_none() {
                        effect = Effect::ClearTitle;
                    }
                    if let Some(candidate) = self.early.take()
                        && let (Some(agent), Some(group)) = (agent, group)
                        && candidate.owns_group(agent, group)
                    {
                        *activity = *candidate;
                    }
                }
                Monitor::Source(agent, group, event) => {
                    if activity.owns_group(agent, group) {
                        self.early = None;
                    } else if !self
                        .early
                        .as_ref()
                        .is_some_and(|a| a.owns_group(agent, group))
                    {
                        let mut candidate = Box::<Activity>::default();
                        candidate.bind_foreground(Some(agent), Some(group));
                        self.early = Some(candidate);
                        replaced = true;
                    }
                    if let Some((event, id)) = event {
                        let owner = self.early.as_deref_mut().unwrap_or(activity);
                        let before = owner.input_owner();
                        owner.signed_event(agent, event, id);
                        replaced |= before != owner.input_owner();
                    }
                }
                Monitor::Exit(code) => {
                    replaced = true;
                    self.early = None;
                    activity.command_exit(code);
                    effect = Effect::Exit;
                }
            }
            true
        } else {
            return Change::default();
        };
        let switched = replaced || previous != activity.input_owner();
        Change {
            switched,
            notify: changed || switched,
            effect,
            ended,
        }
    }

    fn monitor<'a>(&mut self, payload: &'a [u8]) -> Option<Monitor<'a>> {
        let token = self.token.as_bytes();
        if let Some(body) = osc::body(payload, osc::LAUNCHER) {
            let pid = verified(body, token, ":")?
                .strip_prefix("launcher=")?
                .parse::<u32>()
                .ok()?;
            return (pid > 1).then_some(Monitor::Launcher(pid));
        }
        let Some(body) = osc::body(payload, osc::MONITOR) else {
            let (agent, owned) = self.owners.decode(payload, token)?;
            return Some(Monitor::Identity(agent, owned));
        };
        let (kind, value) = verified(body, token, ":")?.split_once(':')?;
        match kind {
            "fg" if value.is_empty() => Some(Monitor::Foreground(None, None)),
            "stopped" if value.is_empty() => Some(Monitor::Stopped),
            "fg" | "source" => {
                let mut parts = value.splitn(3, ':');
                let name = parts.next()?;
                let group = parts.next().map(str::parse::<u32>).transpose().ok()?;
                if group.is_some_and(|p| p <= 1) {
                    return None;
                }
                let agent = Agent::from_command(name)?;
                if kind == "source" {
                    let event = match parts.next() {
                        Some(data)
                            if agent.adapter().status.source != super::status::Source::Owner =>
                        {
                            let (event, id) = data.split_once(':')?;
                            Some((Event::parse(event)?, id))
                        }
                        Some(_) => return None,
                        None => None,
                    };
                    Some(Monitor::Source(agent, group?, event))
                } else if parts.next().is_some() {
                    None
                } else {
                    Some(Monitor::Foreground(Some(agent), group))
                }
            }
            "cwd" => {
                let path = argument(value)?;
                (path.starts_with('/') && !path.starts_with("//")).then_some(Monitor::Cwd(path))
            }
            "exit" => Some(Monitor::Exit(value.parse().ok()?)),
            _ => None,
        }
    }
}

pub(super) fn verified<'a>(body: &'a [u8], token: &[u8], separator: &str) -> Option<&'a str> {
    let (signed, mac) = std::str::from_utf8(body).ok()?.rsplit_once(separator)?;
    (!token.is_empty() && bool::from(signature(signed, token).as_bytes().ct_eq(mac.as_bytes())))
        .then_some(signed)
}

pub(super) fn argument(encoded: &str) -> Option<String> {
    let value = String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?;
    (!value.chars().any(char::is_control)).then_some(value)
}

/// The extensions of Pi and OpenCode run in the client, so they sign with their own code.
#[test]
#[ignore = "requires Node.js"]
fn extensions_sign_like_the_helper() {
    use n2n_protocol::reports::{SIGNED, sign};
    use std::process::Command;
    for (body, key, _) in SIGNED {
        let script = format!(
            "{}\nprocess.stdout.write(sign(process.argv[1], process.argv[2]));",
            include_str!("foreground.ts")
        );
        let output = Command::new("node")
            .args(["--input-type=module", "--eval", &script, body, key])
            .output()
            .expect("node");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), sign(body, key));
    }
}
