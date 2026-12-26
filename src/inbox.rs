use crate::{Agent, Status, Tab};
use std::collections::{BTreeSet, VecDeque};
use zoneterm_engine::host::Host;

const LIMIT: usize = 100;

pub(crate) struct Notice {
    pub serial: usize,
    pub tab_id: usize,
    pub agent: Agent,
    pub name: String,
    pub directory: String,
    pub status: Status,
    pub unread: bool,
}

#[derive(Default)]
pub(crate) struct Inbox {
    entries: VecDeque<Notice>,
    serial: usize,
}

impl Inbox {
    // Call only on status changes. Muting suppresses system alerts but keeps events in the inbox.
    pub fn record(
        &mut self,
        tab: &Tab,
        background: bool,
        host: &Host,
        muted: &BTreeSet<(String, String)>,
    ) -> bool {
        let Some(agent) = tab.agent else {
            return false;
        };
        if !matches!(tab.status, Status::Waiting | Status::Done | Status::Failed) {
            return false;
        }
        self.push(Notice {
            serial: self.serial,
            tab_id: tab.id,
            agent,
            name: tab.display_name(),
            directory: tab.directory.clone(),
            status: tab.status,
            unread: background,
        });
        background && !is_muted(muted, host, crate::root::path(&tab.directory))
    }

    fn push(&mut self, notice: Notice) {
        self.serial += 1;
        if self.entries.len() == LIMIT {
            self.entries.pop_back();
        }
        self.entries.push_front(notice);
    }

    pub fn entries(&self) -> impl Iterator<Item = &Notice> {
        self.entries.iter()
    }

    pub fn unread(&self) -> usize {
        self.entries().filter(|n| n.unread).count()
    }

    pub fn mark_read(&mut self, tab_id: usize) {
        for notice in &mut self.entries {
            if notice.tab_id == tab_id {
                notice.unread = false;
            }
        }
    }

    pub fn mark_all_read(&mut self) {
        for notice in &mut self.entries {
            notice.unread = false;
        }
    }
}

fn is_muted(muted: &BTreeSet<(String, String)>, host: &Host, dir: &str) -> bool {
    !muted.is_empty() && muted.contains(&(host.name().into_owned(), dir.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(inbox: &mut Inbox, tab_id: usize) {
        inbox.push(Notice {
            serial: inbox.serial,
            tab_id,
            agent: Agent::Codex,
            name: "终端 1".into(),
            directory: "/tmp".into(),
            status: Status::Done,
            unread: true,
        });
    }

    #[test]
    fn read_by_tab_id_preserves_order_and_same_named_tabs() {
        let mut inbox = Inbox::default();
        for id in [7, 8, 7] {
            add(&mut inbox, id);
        }
        inbox.mark_read(7);
        assert_eq!(inbox.unread(), 1);
        let rows: Vec<_> = inbox.entries().map(|n| (n.serial, n.unread)).collect();
        assert_eq!(rows, [(2, false), (1, true), (0, false)]);
        inbox.mark_all_read();
        assert_eq!(inbox.unread(), 0);
    }

    #[test]
    fn mute_is_scoped_to_one_distro_and_directory() {
        let muted = BTreeSet::from([("Ubuntu".into(), "/tmp".into())]);
        assert!(is_muted(&muted, &Host::Wsl("Ubuntu".into()), "/tmp"));
        assert!(!is_muted(&muted, &Host::Wsl("Debian".into()), "/tmp"));
        assert!(!is_muted(&muted, &Host::Wsl("Ubuntu".into()), "/tmp/other"));
    }

    #[test]
    fn drops_oldest_and_retains_stable_row_ids() {
        let mut inbox = Inbox::default();
        for _ in 0..LIMIT + 2 {
            add(&mut inbox, 7);
        }
        assert_eq!(inbox.unread(), LIMIT);
        assert_eq!(inbox.entries().last().unwrap().serial, 2);
        assert_eq!(inbox.entries().next().unwrap().serial, LIMIT + 1);
    }
}
