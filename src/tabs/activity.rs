//! A single priority order for workspace badges, the activity panel and navigation.
use super::{Status, Tab};
use Status::*;

pub(crate) const PRIORITY: [Status; 5] = [Waiting, Failed, Running, Done, Idle];

pub(crate) fn live(tabs: &[Tab]) -> impl Iterator<Item = &Tab> + Clone {
    tabs.iter().filter(|t| t.has_activity() && !t.idle.sleeping)
}

pub(crate) fn summary(tabs: &[Tab]) -> Option<Status> {
    PRIORITY
        .into_iter()
        .find(|&status| live(tabs).any(|t| t.status == status))
}

pub(crate) fn ordered(tabs: &[Tab], status: Status) -> Vec<&Tab> {
    let mut group: Vec<_> = live(tabs).filter(|t| t.status == status).collect();
    match status {
        Waiting => group.sort_by_key(|t| (t.status_since, t.id)),
        Done => group.sort_by_key(|t| (std::cmp::Reverse(t.status_since), t.id)),
        _ => {}
    }
    group
}

pub(crate) fn next_task(tabs: &[Tab], active: Option<usize>, status: Status) -> Option<usize> {
    next_other(ordered(tabs, status).into_iter().map(|t| t.id), active)
}

fn next_other(mut ids: impl Iterator<Item = usize>, active: Option<usize>) -> Option<usize> {
    let first = ids.next()?;
    if active == Some(first) {
        return ids.next();
    }
    if let Some(id) = active
        && ids.any(|other| other == id)
        && let Some(next) = ids.next()
    {
        return Some(next);
    }
    Some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_cycle_excludes_the_current_terminal() {
        let cycle = |active| next_other([5, 1, 8].into_iter(), active);
        assert_eq!(cycle(None), Some(5));
        assert_eq!(cycle(Some(3)), Some(5));
        assert_eq!(cycle(Some(5)), Some(1));
        assert_eq!(cycle(Some(1)), Some(8));
        assert_eq!(cycle(Some(8)), Some(5));
        assert_eq!(next_other([5].into_iter(), Some(5)), None);
        assert_eq!(next_other(std::iter::empty(), None), None);
    }
}
