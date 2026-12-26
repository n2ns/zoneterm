pub use super::adapters::Agent;
pub(crate) use super::adapters::Owners;

// Expand in adapters/mod.rs so the module path and the dispatch target cannot drift apart.
macro_rules! register {
    ($($variant:ident => $module:ident),+ $(,)?) => {
        $(pub(super) mod $module;)+

        /// An AI command-line client that ZoneTerm can launch, detect and resume.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        pub enum Agent {
            $($variant,)+
        }

        impl Agent {
            pub const ALL: [Self; [$(stringify!($variant)),+].len()] = [$(Self::$variant),+];

            pub(crate) fn adapter(self) -> &'static $crate::ai::adapter::Adapter {
                match self {
                    $(Self::$variant => &$module::ADAPTER,)+
                }
            }

            pub(crate) fn footer(
                self,
                grid: &alacritty_terminal::grid::Grid<alacritty_terminal::term::cell::Cell>,
            ) -> Option<$crate::Status> {
                match self {
                    $(Self::$variant => $module::status::footer(grid),)+
                }
            }

            pub fn display_title<'a>(self, title: &'a str, directory: &str) -> &'a str {
                match self {
                    $(Self::$variant => $module::status::display_title(title, directory),)+
                }
            }

            pub(crate) fn native_status(self, payload: &[u8]) -> Option<&'static str> {
                match self {
                    $(Self::$variant => $module::status::native_status(payload),)+
                }
            }
        }

        /// One set of owner reports per PTY. Clients without reports use zero-sized state.
        #[derive(Default)]
        pub(crate) struct Owners {
            $($module: $module::status::Owner,)+
        }

        impl Owners {
            pub(crate) fn decode(
                &mut self,
                payload: &[u8],
                token: &[u8],
            ) -> Option<(Agent, &'static str, String)> {
                $(
                    if let Some((event, id)) = self.$module.decode(payload, token) {
                        return Some((Agent::$variant, event, id));
                    }
                )+
                None
            }
        }
    };
}

pub(super) use register;

impl Agent {
    pub(crate) fn installer(self) -> &'static str {
        self.adapter().installer
    }

    pub fn requires_verified_resume(self) -> bool {
        self.adapter().resume.creates_missing
    }

    pub fn command(self) -> &'static str {
        self.adapter().command
    }

    pub fn label(self) -> &'static str {
        self.adapter().label
    }

    pub fn from_command(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.command() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_selects_its_own_adapter() {
        for agent in Agent::ALL {
            assert_eq!(Agent::from_command(agent.command()), Some(agent));
            assert!(!agent.label().is_empty());
        }
        for other in ["", "shell", "pi2", "/bin/codex", "agy --help"] {
            assert_eq!(Agent::from_command(other), None);
        }
    }
}
