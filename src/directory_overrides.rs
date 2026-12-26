use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::BTreeMap;
use zoneterm_engine::host::windows;

// Preserve root and treat backslashes as ordinary Linux filename characters.
fn trim(path: &str) -> &str {
    let name = path.trim_end_matches('/');
    if name.is_empty() && !path.is_empty() {
        "/"
    } else {
        name
    }
}

fn key<'a>(host: &str, directory: &'a str) -> Cow<'a, str> {
    let path = trim(directory);
    if host == windows::NAME {
        Cow::Owned(path.to_lowercase())
    } else {
        Cow::Borrowed(path)
    }
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(transparent)]
pub(crate) struct DirectoryOverrides<T>(BTreeMap<String, BTreeMap<String, T>>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for DirectoryOverrides<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut hosts = BTreeMap::<String, BTreeMap<String, T>>::deserialize(deserializer)?;
        if let Some(paths) = hosts.get_mut(windows::NAME) {
            // Old settings may have several spellings. Resolve them in sorted key order.
            for (path, rule) in std::mem::take(paths) {
                paths.insert(key(windows::NAME, &path).into_owned(), rule);
            }
        }
        Ok(Self(hosts))
    }
}

impl<T: Copy + PartialEq> DirectoryOverrides<T> {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    // Apply only paths edited by this window, including the first and last
    // override for a distribution. Changes in other windows stay intact.
    pub(crate) fn merge(&mut self, previous: &Self, next: &Self) {
        if previous == next {
            return;
        }
        for (host, paths) in &previous.0 {
            for path in paths.keys() {
                if next.get(host, path).is_none() {
                    self.set(host, path, None);
                }
            }
        }
        for (host, paths) in &next.0 {
            for (path, &rule) in paths {
                if previous.get(host, path) != Some(rule) {
                    self.set(host, path, Some(rule));
                }
            }
        }
    }

    pub(crate) fn nearest(&self, host: &str, directory: &str) -> Option<T> {
        let entries = self.0.get(host)?;
        let directory = key(host, directory);
        let mut path = directory.as_ref();
        loop {
            if let Some(value) = entries.get(path) {
                return Some(*value);
            }
            if path == "/" {
                return None;
            }
            let (parent, _) = path.rsplit_once('/')?;
            path = if parent.is_empty() { "/" } else { trim(parent) };
        }
    }

    pub(crate) fn get(&self, host: &str, directory: &str) -> Option<T> {
        self.0
            .get(host)?
            .get(key(host, directory).as_ref())
            .copied()
    }

    pub(crate) fn set(&mut self, host: &str, directory: &str, value: Option<T>) {
        let path = key(host, directory);
        if let Some(rule) = value {
            self.0
                .entry(host.into())
                .or_default()
                .insert(path.into(), rule);
        } else if let Some(entries) = self.0.get_mut(host) {
            entries.remove(path.as_ref());
            if entries.is_empty() {
                self.0.remove(host);
            }
        }
    }
}

#[test]
fn windows_overrides_follow_the_folder_across_case_changes() {
    let host = windows::NAME;
    let mut prefs: DirectoryOverrides<u8> =
        serde_json::from_str(r#"{"windows:local":{"/D:/Work/Ä":1}}"#).unwrap();
    assert_eq!(prefs.get(host, "/D:/work/ä"), Some(1));
    assert_eq!(prefs.nearest(host, "/D:/WORK/ä/src"), Some(1));
    let previous = prefs.clone();
    let mut edits = prefs.clone();
    edits.set(host, "/D:/work/ä", Some(2));
    prefs.merge(&previous, &edits);
    assert_eq!(prefs.get(host, "/D:/Work/Ä"), Some(2));
    prefs.set(host, "/D:/WORK/Ä", None);
    assert!(prefs.is_empty());
}

#[test]
fn old_windows_duplicates_resolve_to_one_setting() {
    let host = windows::NAME;
    let prefs: DirectoryOverrides<u8> =
        serde_json::from_str(r#"{"windows:local":{"/D:/Work":1,"/D:/work":2}}"#).unwrap();
    assert_eq!(prefs.get(host, "/D:/Work"), prefs.get(host, "/D:/work"));
    assert_eq!(prefs.0[host].len(), 1);
}
