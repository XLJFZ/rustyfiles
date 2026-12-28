//! Which groups of a grouped list were folded in the folders left lately, so a Back or an Up finds them folded again (issue 4828:
//! "all previously collapsed groups automatically reset and re-expand"). One memory per tab, as `scroll_memory` keeps the place
//! the list stood at.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::GroupBy;

/// How many folders are remembered; the oldest goes first.
const KEPT: usize = 64;

/// The folded groups of the folders left lately, newest last.
#[derive(Default)]
pub(super) struct FoldMemory(Vec<(PathBuf, GroupBy, HashSet<String>)>);

impl FoldMemory {
    /// The folder `path`, grouped by `group`, is being left with `folded` groups folded. With none folded, what was kept for it is
    /// forgotten: it is all open again.
    pub(super) fn keep(&mut self, path: &Path, group: GroupBy, folded: &HashSet<String>) {
        self.0.retain(|(p, ..)| p != path);
        if folded.is_empty() {
            return;
        }
        self.0.push((path.to_path_buf(), group, folded.clone()));
        if self.0.len() > KEPT {
            self.0.remove(0);
        }
    }

    /// The groups that were folded in `path`, with the grouping they belong to: they mean nothing under another one.
    pub(super) fn of(&self, path: &Path) -> Option<(GroupBy, HashSet<String>)> {
        self.0.iter().find(|(p, ..)| p == path).map(|(_, group, folded)| (*group, folded.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folded(labels: &[&str]) -> HashSet<String> {
        labels.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_folded_groups_of_a_folder_come_back_with_their_grouping() {
        let mut m = FoldMemory::default();
        let dir = Path::new(r"C:\a");
        m.keep(dir, GroupBy::Modified, &folded(&["Last week", "Earlier this month"]));
        assert_eq!(m.of(dir), Some((GroupBy::Modified, folded(&["Last week", "Earlier this month"]))));
        assert_eq!(m.of(Path::new(r"C:\b")), None);
    }

    #[test]
    fn a_folder_left_all_open_is_forgotten() {
        let mut m = FoldMemory::default();
        let dir = Path::new(r"C:\a");
        m.keep(dir, GroupBy::Modified, &folded(&["Today"]));
        m.keep(dir, GroupBy::Modified, &HashSet::new());
        assert_eq!(m.of(dir), None);
    }

    #[test]
    fn leaving_a_folder_again_replaces_what_was_kept_and_the_oldest_folder_goes_first() {
        let mut m = FoldMemory::default();
        let dir = Path::new(r"C:\a");
        m.keep(dir, GroupBy::Modified, &folded(&["Today"]));
        m.keep(dir, GroupBy::Modified, &folded(&["Yesterday"]));
        assert_eq!(m.of(dir), Some((GroupBy::Modified, folded(&["Yesterday"]))));
        for i in 0..KEPT {
            m.keep(&PathBuf::from(format!(r"C:\f{i}")), GroupBy::Modified, &folded(&["Today"]));
        }
        assert_eq!(m.of(dir), None, "older than the {KEPT} folders left after it");
        assert!(m.of(Path::new(r"C:\f0")).is_some());
    }
}
