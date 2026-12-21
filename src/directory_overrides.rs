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
pub(crate) struct DirectoryOverrides<T>(BTreeMap<String, BTreeMap<String, T>>);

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
        let mut path = key(directory);
        loop {
            if let Some(value) = entries.get(path) {
                return Some(*value);
            }
            if path == "/" {
                return None;
            }
            let (parent, _) = path.rsplit_once('/')?;
            path = if parent.is_empty() { "/" } else { key(parent) };
        }
    }

    pub(crate) fn get(&self, host: &str, directory: &str) -> Option<T> {
        self.0.get(host)?.get(key(directory)).copied()
    }

    pub(crate) fn set(&mut self, host: &str, directory: &str, value: Option<T>) {
        let path = key(directory);
        if let Some(rule) = value {
            self.0
                .entry(host.into())
                .or_default()
                .insert(path.into(), rule);
        } else if let Some(entries) = self.0.get_mut(host) {
            entries.remove(path);
            if entries.is_empty() {
                self.0.remove(host);
            }
        }
    }
}
