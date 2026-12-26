use crate::Agent;

/// Per-launch choices that the shell monitor script receives as fixed literals.
#[derive(Clone, Copy, Debug)]
pub struct LaunchPolicy {
    /// Whether each AI client starts with automatic approval, in [`Agent::ALL`] order.
    pub auto_approve: [bool; Agent::ALL.len()],
    /// Whether programs in a local or WSL terminal may read the clipboard with OSC 52.
    pub clipboard_read: bool,
    /// Append missing Windows system directories to this WSL terminal's PATH.
    #[cfg(windows)]
    pub append_windows_system_path: bool,
    /// Optional isolation for tests that exercise idle clients without third-party extensions.
    pub isolate_extensions: bool,
}

impl Default for LaunchPolicy {
    // Matches the settings before the user has decided: nothing is approved.
    fn default() -> Self {
        Self {
            auto_approve: [false; Agent::ALL.len()],
            clipboard_read: false,
            #[cfg(windows)]
            append_windows_system_path: true,
            isolate_extensions: false,
        }
    }
}

impl LaunchPolicy {
    pub fn restrict_approval(&mut self, agent: Agent, allowed: bool) {
        if !allowed && let Some(i) = Agent::ALL.iter().position(|a| *a == agent) {
            self.auto_approve[i] = false;
        }
    }

    pub fn auto_approves(&self, agent: Agent) -> bool {
        Agent::ALL
            .iter()
            .position(|a| *a == agent)
            .is_some_and(|i| self.auto_approve[i])
    }
}
