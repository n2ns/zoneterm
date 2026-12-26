//! Navigation and insertion order for workspaces and terminals.

pub fn cycle_index(index: usize, count: usize, forward: bool) -> Option<usize> {
    if count < 2 || index >= count {
        return None;
    }
    Some(if forward {
        (index + 1) % count
    } else {
        index.checked_sub(1).unwrap_or(count - 1)
    })
}

// Fill gaps only in ascending terminal order. Preserve manual and restored custom orders.
fn ordered_slot(entries: impl Iterator<Item = (usize, usize)>, number: usize, end: usize) -> usize {
    let mut slot = end;
    let mut previous = 0;
    for (index, n) in entries {
        if n < previous {
            return end;
        }
        if previous < number && n > number {
            slot = index;
        }
        previous = n;
    }
    slot
}

pub fn tab_insert_index<'a>(
    tabs: impl ExactSizeIterator<Item = (&'a str, usize)> + Clone,
    directory: &str,
    number: usize,
) -> usize {
    let len = tabs.len();
    let group = tabs
        .enumerate()
        .filter_map(|(i, (dir, n))| (dir == directory).then_some((i, n)));
    let end = group.clone().last().map_or(len, |(i, _)| i + 1);
    ordered_slot(group, number, end)
}

pub fn pane_insert_index(
    members: &[usize],
    peers: impl Iterator<Item = (usize, usize)> + Clone,
    number: usize,
) -> usize {
    if !peers.clone().any(|(_, n)| n > number) {
        return members.len();
    }
    let numbers: std::collections::HashMap<_, _> = peers.collect();
    let group = members
        .iter()
        .enumerate()
        .filter_map(|(i, id)| numbers.get(id).map(|&n| (i, n)));
    ordered_slot(group, number, members.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_wraps_only_with_multiple_items() {
        assert_eq!(cycle_index(0, 0, true), None);
        assert_eq!(cycle_index(0, 1, false), None);
        assert_eq!(cycle_index(1, 3, false), Some(0));
        assert_eq!(cycle_index(1, 3, true), Some(2));
        assert_eq!(cycle_index(0, 3, false), Some(2));
        assert_eq!(cycle_index(2, 3, true), Some(0));
    }

    #[test]
    fn reused_number_fills_gap_only_in_its_launch_directory() {
        let tabs = [("/a", 1), ("/b", 3), ("/b", 5), ("/b", 7), ("/c", 9)];
        let index = |dir, number| tab_insert_index(tabs.into_iter(), dir, number);
        assert_eq!(index("/b", 2), 1);
        assert_eq!(index("/b", 6), 3);
        assert_eq!(index("/b", 8), 4);
        assert_eq!(index("/new", 4), tabs.len());
    }

    #[test]
    fn reused_number_appends_to_manually_ordered_directory() {
        let tabs = [("/a", 1), ("/a", 7), ("/a", 3), ("/b", 4)];
        assert_eq!(tab_insert_index(tabs.into_iter(), "/a", 2), 3);
    }

    #[test]
    fn pane_gap_skips_pins_other_directories_and_split_panes() {
        // ID 10 is pinned, 20 belongs to another directory and 50 is in another pane.
        // IDs 30 and 40 correspond to terminals 5 and 7.
        let peers = [(30, 5), (40, 7), (50, 4)];
        let slot = |members: &[usize]| pane_insert_index(members, peers.into_iter(), 6);
        assert_eq!(slot(&[10, 30, 20, 40]), 3);
        assert_eq!(slot(&[10, 40, 20, 30]), 4);
        assert_eq!(slot(&[10, 20]), 2);
    }
}
