//! Theme inheritance follows the starting directory in each WSL distribution.
use super::Theme;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// Preserve root and treat backslashes as ordinary Linux filename characters.
fn key(path: &str) -> &str {
    let name = path.trim_end_matches('/');
    if name.is_empty() && !path.is_empty() {
        "/"
    } else {
        name
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(transparent)]
pub(crate) struct DirectoryThemes(BTreeMap<String, BTreeMap<String, Option<Theme>>>);

impl DirectoryThemes {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    // Apply only paths edited by this window, including the first and last
    // override for a distribution. Changes in other windows stay intact.
    pub(crate) fn merge(&mut self, previous: &Self, next: &Self) {
        if previous == next {
            return;
        }
        for (distro, paths) in &previous.0 {
            for path in paths.keys() {
                if next.get(distro, path).is_none() {
                    self.set(distro, path, None);
                }
            }
        }
        for (distro, paths) in &next.0 {
            for (path, &rule) in paths {
                if previous.get(distro, path) != Some(rule) {
                    self.set(distro, path, Some(rule));
                }
            }
        }
    }

    pub(crate) fn resolve(&self, global: Theme, distro: &str, directory: &str) -> Theme {
        let Some(entries) = self.0.get(distro) else {
            return global;
        };
        let mut path = key(directory);
        loop {
            if let Some(theme) = entries.get(path) {
                return theme.unwrap_or(global);
            }
            if path == "/" {
                return global;
            }
            let Some((parent, _)) = path.rsplit_once('/') else {
                return global;
            };
            path = if parent.is_empty() { "/" } else { key(parent) };
        }
    }

    /// A missing key inherits from the parent. An explicit null selects the global theme.
    pub(crate) fn get(&self, distro: &str, directory: &str) -> Option<Option<Theme>> {
        self.0.get(distro)?.get(key(directory)).copied()
    }

    pub(crate) fn set(&mut self, distro: &str, directory: &str, value: Option<Option<Theme>>) {
        let path = key(directory);
        if let Some(theme) = value {
            self.0
                .entry(distro.into())
                .or_default()
                .insert(path.into(), theme);
        } else if let Some(entries) = self.0.get_mut(distro) {
            entries.remove(path);
            if entries.is_empty() {
                self.0.remove(distro);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_parent_respects_components_case_and_linux_names() {
        let mut prefs = DirectoryThemes::default();
        prefs.set("Ubuntu", "/", Some(Some(Theme::Light)));
        prefs.set("Ubuntu", "/dev/", Some(Some(Theme::KimbieDark)));
        prefs.set("Ubuntu", "/dev/项目", Some(Some(Theme::DarkPlus)));
        assert_eq!(prefs.get("Ubuntu", "/dev"), Some(Some(Theme::KimbieDark)));
        assert_eq!(prefs.get("Ubuntu", "/dev/项目/src"), None);
        assert_eq!(
            prefs.resolve(Theme::Dark, "Ubuntu", "/dev/项目/src/"),
            Theme::DarkPlus
        );
        assert_eq!(
            prefs.resolve(Theme::Dark, "Ubuntu", r"/dev/项目\src"),
            Theme::KimbieDark
        );
        assert_eq!(
            prefs.resolve(Theme::Dark, "Ubuntu", "/developer"),
            Theme::Light
        );
        assert_eq!(prefs.resolve(Theme::Dark, "Ubuntu", "/Dev"), Theme::Light);
        assert_eq!(prefs.resolve(Theme::Dark, "Ubuntu", "/"), Theme::Light);
        assert_eq!(
            prefs.resolve(Theme::Dark, "Debian", "/dev/项目"),
            Theme::Dark
        );
        assert_eq!(prefs.resolve(Theme::Dark, "Ubuntu", ""), Theme::Dark);
    }

    #[test]
    fn explicit_global_survives_round_trip_until_inheritance_is_restored() {
        let mut prefs = DirectoryThemes::default();
        prefs.set("Ubuntu", "/code", Some(Some(Theme::LightModern)));
        prefs.set("Ubuntu", "/code/a", Some(None));
        let json = serde_json::to_vec(&prefs).unwrap();
        let mut prefs: DirectoryThemes = serde_json::from_slice(&json).unwrap();
        assert_eq!(prefs.get("Ubuntu", "/code/a/"), Some(None));
        assert_eq!(
            prefs.resolve(Theme::System, "Ubuntu", "/code/a/test"),
            Theme::System
        );
        prefs.set("Ubuntu", "/code/a", None);
        assert_eq!(
            prefs.resolve(Theme::Dark, "Ubuntu", "/code/a/test"),
            Theme::LightModern
        );
        prefs.set("Ubuntu", "/code", None);
        assert!(prefs.is_empty());
    }
}
