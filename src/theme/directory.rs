//! Theme inheritance follows the starting directory on each host.
use super::Theme;
use crate::directory_overrides::DirectoryOverrides;
use zoneterm_engine::host::Host;

/// A missing key inherits from the parent. An explicit null selects the global theme.
pub(crate) type DirectoryThemes = DirectoryOverrides<Option<Theme>>;

impl DirectoryThemes {
    pub(crate) fn resolve(&self, global: Theme, host: &Host, directory: &str) -> Theme {
        self.nearest(host, directory).flatten().unwrap_or(global)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_parent_respects_components_case_and_linux_names() {
        let mut prefs = DirectoryThemes::default();
        prefs.set(&Host::from_name("Ubuntu"), "/", Some(Some(Theme::Light)));
        prefs.set(
            &Host::from_name("Ubuntu"),
            "/dev/",
            Some(Some(Theme::KimbieDark)),
        );
        prefs.set(
            &Host::from_name("Ubuntu"),
            "/dev/项目",
            Some(Some(Theme::DarkPlus)),
        );
        assert_eq!(
            prefs.get(&Host::from_name("Ubuntu"), "/dev"),
            Some(Some(Theme::KimbieDark))
        );
        assert_eq!(prefs.get(&Host::from_name("Ubuntu"), "/dev/项目/src"), None);
        assert_eq!(
            prefs.resolve(Theme::Dark, &Host::from_name("Ubuntu"), "/dev/项目/src/"),
            Theme::DarkPlus
        );
        assert_eq!(
            prefs.resolve(Theme::Dark, &Host::from_name("Ubuntu"), r"/dev/项目\src"),
            Theme::KimbieDark
        );
        assert_eq!(
            prefs.resolve(Theme::Dark, &Host::from_name("Ubuntu"), "/developer"),
            Theme::Light
        );
        assert_eq!(
            prefs.resolve(Theme::Dark, &Host::from_name("Ubuntu"), "/Dev"),
            Theme::Light
        );
        assert_eq!(
            prefs.resolve(Theme::Dark, &Host::from_name("Ubuntu"), "/"),
            Theme::Light
        );
        assert_eq!(
            prefs.resolve(Theme::Dark, &Host::from_name("Debian"), "/dev/项目"),
            Theme::Dark
        );
        assert_eq!(
            prefs.resolve(Theme::Dark, &Host::from_name("Ubuntu"), ""),
            Theme::Dark
        );
    }

    #[test]
    fn explicit_global_survives_round_trip_until_inheritance_is_restored() {
        let mut prefs = DirectoryThemes::default();
        prefs.set(
            &Host::from_name("Ubuntu"),
            "/code",
            Some(Some(Theme::LightModern)),
        );
        prefs.set(&Host::from_name("Ubuntu"), "/code/a", Some(None));
        let json = serde_json::to_vec(&prefs).unwrap();
        let mut prefs: DirectoryThemes = serde_json::from_slice(&json).unwrap();
        assert_eq!(
            prefs.get(&Host::from_name("Ubuntu"), "/code/a/"),
            Some(None)
        );
        assert_eq!(
            prefs.resolve(Theme::System, &Host::from_name("Ubuntu"), "/code/a/test"),
            Theme::System
        );
        prefs.set(&Host::from_name("Ubuntu"), "/code/a", None);
        assert_eq!(
            prefs.resolve(Theme::Dark, &Host::from_name("Ubuntu"), "/code/a/test"),
            Theme::LightModern
        );
        prefs.set(&Host::from_name("Ubuntu"), "/code", None);
        assert!(prefs.is_empty());
    }
}
