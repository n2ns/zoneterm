use super::{Agent, Deserialize, Serialize, Settings};
use zoneterm_engine::host::Host;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum LaunchDefault {
    #[default]
    Ask,
    Shell,
    Agent(Agent),
}

impl Settings {
    pub(crate) fn launch_default(&self, host: &Host, root: Option<&str>) -> LaunchDefault {
        root.and_then(|root| self.launch_override(host, root))
            .unwrap_or(self.launch_default)
    }

    pub(crate) fn launch_override(&self, host: &Host, root: &str) -> Option<LaunchDefault> {
        self.launch_overrides.get(host, root)
    }

    pub(crate) fn set_launch_default(
        &mut self,
        host: &Host,
        root: Option<&str>,
        value: Option<LaunchDefault>,
    ) {
        if let Some(root) = root {
            self.launch_overrides.set(host, root, value);
        } else {
            self.launch_default = value.unwrap_or_default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LaunchDefault::{Ask, Shell};

    #[test]
    fn existing_settings_keep_the_picker_and_overrides_match_only_the_workspace() {
        let mut legacy = serde_json::to_value(Settings::default()).unwrap();
        let fields = legacy.as_object_mut().unwrap();
        fields.remove("launch_default");
        fields.remove("launch_overrides");
        let mut prefs: Settings = serde_json::from_value(legacy).unwrap();
        assert_eq!(
            prefs.launch_default(&Host::from_name("Ubuntu"), Some("/work")),
            Ask
        );
        prefs.set_launch_default(&Host::from_name("Ubuntu"), None, Some(Shell));
        prefs.set_launch_default(&Host::from_name("Ubuntu"), Some("/work/"), Some(Ask));
        assert_eq!(
            prefs.launch_default(&Host::from_name("Ubuntu"), Some("/work")),
            Ask
        );
        assert_eq!(
            prefs.launch_default(&Host::from_name("Ubuntu"), Some("/work/src")),
            Shell
        );
        assert_eq!(
            prefs.launch_default(&Host::from_name("Debian"), Some("/work")),
            Shell
        );
        assert_eq!(
            prefs.launch_default(&Host::from_name("Ubuntu"), None),
            Shell
        );
        prefs.set_launch_default(&Host::from_name("Ubuntu"), Some("/work"), None);
        assert_eq!(
            prefs.launch_default(&Host::from_name("Ubuntu"), Some("/work")),
            Shell
        );
        assert!(prefs.launch_overrides.is_empty());
    }
}
