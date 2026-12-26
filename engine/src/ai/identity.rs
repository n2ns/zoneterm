use std::fmt::Write as _;

use super::{
    activity::Activity,
    protocol::{self, Change, Effect},
    registry::Owners,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::Agent;

enum Monitor<'a> {
    Foreground(Option<Agent>, Option<u32>),
    Stopped,
    Source(Agent, u32, Option<(&'a str, &'a str)>),
    Cwd(String),
    Exit(u8),
    Launcher(u32),
    Identity(Agent, &'static str, String),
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

    pub(crate) fn dispatch(&mut self, activity: &mut Activity, payload: &[u8]) -> Change {
        let previous = activity.input_owner();
        let mut replaced = false;
        let mut effect = Effect::None;
        let mut ended = None;
        let changed = if let Some((name, event, data)) = protocol::decode(payload) {
            if name == "shell" {
                if event == "end" && activity.agent().is_some() {
                    self.awaiting_exit = self.exit_target(activity);
                } else if event == "running" {
                    self.awaiting_exit = None;
                }
            }
            if let Some(candidate) = &mut self.early
                && candidate.agent().is_some_and(|a| a.command() == name)
            {
                let owner = candidate.input_owner();
                candidate.unsigned_event(name, event, data);
                replaced = owner != candidate.input_owner();
                false
            } else {
                activity.unsigned_event(name, event, data)
            }
        } else if let Some(signal) = self.monitor(payload) {
            // Late tool and exit hooks cannot establish or replace an owner.
            if let Monitor::Source(
                Agent::Claude,
                group,
                Some((
                    event @ ("end" | "pre_tool" | "approval" | "subagent" | "post_tool" | "batch"),
                    id,
                )),
            ) = signal
            {
                if activity.claude_update(group, event, id) {
                    return Change {
                        switched: event == "end",
                        notify: true,
                        effect: if event == "end" {
                            Effect::ClearTitle
                        } else {
                            Effect::None
                        },
                        ..Change::default()
                    };
                }
                if let Some(candidate) = &mut self.early {
                    candidate.claude_update(group, event, id);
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
                Monitor::Identity(agent, event, id) => {
                    replaced = event == "owner";
                    activity.native_event(agent.command(), event, &id);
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
        if let Some(body) = payload.strip_prefix(b"7504;") {
            let pid = verified(body, token, ":")?
                .strip_prefix("launcher=")?
                .parse::<u32>()
                .ok()?;
            return (pid > 1).then_some(Monitor::Launcher(pid));
        }
        let Some(body) = payload.strip_prefix(b"7506;") else {
            let (agent, event, id) = self.owners.decode(payload, token)?;
            return Some(Monitor::Identity(agent, event, id));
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
                            Some(data.split_once(':')?)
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

pub(crate) fn signature(signed: &str, token: &[u8]) -> String {
    let digest = Sha256::new_with_prefix(signed)
        .chain_update(b":")
        .chain_update(token)
        .finalize();
    let mut mac = String::with_capacity(64);
    for byte in digest {
        write!(mac, "{byte:02x}").unwrap();
    }
    mac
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
