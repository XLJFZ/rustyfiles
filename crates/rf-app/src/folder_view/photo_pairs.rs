//! Read-only RAW/JPEG pairs for a complete directory listing.

use std::collections::{HashMap, HashSet};

use rf_core::{Entry, entry::Filter};

#[derive(Default)]
struct Matches {
    raw: Option<u32>,
    jpeg: Option<u32>,
    ambiguous: bool,
}

#[derive(Default)]
pub(super) struct Folded {
    pub raws: HashSet<u32>,
    pub jpegs: HashSet<u32>,
}

/// Identifies the members of unique pairs from the visible (entry, group) indices.
pub(super) fn fold(entries: &[Entry], filter: &Filter, visible: impl IntoIterator<Item = (u32, u32)>) -> Folded {
    let mut stems: HashMap<String, Matches> = HashMap::new();
    for (i, entry) in entries.iter().enumerate() {
        let raw = rf_convert::is_camera_raw(&entry.ext);
        if !raw && !matches!(&*entry.ext, "jpg" | "jpeg") {
            continue;
        }
        // Count hidden files and links too: a second file makes the match ambiguous even when
        // it would be unsafe to fold or is outside the visible list.
        let stem = rf_core::panecompare::name_key(&entry.name[..entry.stem_len()]);
        let pair = stems.entry(stem).or_default();
        let slot = if raw { &mut pair.raw } else { &mut pair.jpeg };
        pair.ambiguous |= slot.replace(i as u32).is_some();
    }

    // Both files must survive filtering and share a group, so collapsing one group
    // cannot hide the other group's only representative of the pair.
    let shown: HashMap<u32, u32> = visible.into_iter().collect();
    let group_of = |i: u32| {
        let e = &entries[i as usize];
        if e.link || e.is_symlink() || e.cloud || e.is_cloud_placeholder() || !filter.accepts(e) {
            return None;
        }
        shown.get(&i).copied()
    };
    let mut folded = Folded::default();
    for pair in stems.into_values() {
        if let (Some(raw), Some(jpeg)) = (pair.raw, pair.jpeg)
            && !pair.ambiguous && let Some(group) = group_of(raw) && group_of(jpeg) == Some(group)
        {
            folded.raws.insert(raw);
            folded.jpegs.insert(jpeg);
        }
    }
    folded
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_core::EntryKind;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 0, 0, 0, 0)
    }

    fn fold_ungrouped(entries: &[Entry], visible: &mut Vec<u32>) -> Folded {
        let folded = fold(entries, &Filter::default(), visible.iter().map(|&i| (i, 0)));
        visible.retain(|i| !folded.jpegs.contains(i));
        folded
    }

    #[test]
    fn folds_only_unique_pairs_without_changing_the_listing_or_order() {
        let entries = [
            file("A.01.NEF"), file("a.01.JpEg"), file("a.01.xmp"), file("x.JPG"),
            file("x.nEf"), file("x.arw"), file("two.nef"), file("TWO.jpeg"), file("two.jpg"),
        ];
        let mut visible: Vec<u32> = (0..entries.len() as u32).rev().collect();
        let folded = fold_ungrouped(&entries, &mut visible);
        assert_eq!(folded.raws, HashSet::from([0]));
        assert_eq!(folded.jpegs, HashSet::from([1]));
        assert_eq!(visible, [8, 7, 6, 5, 4, 3, 2, 0]);
        assert_eq!(&*entries[1].name, "a.01.JpEg");
    }

    #[test]
    fn only_folds_when_both_members_are_visible() {
        let entries = [file("a.nef"), file("a.jpg")];
        for member in [0, 1] {
            let mut visible = vec![member];
            let folded = fold_ungrouped(&entries, &mut visible);
            assert!(folded.raws.is_empty() && folded.jpegs.is_empty());
            assert_eq!(visible, [member]);
        }
    }

    #[test]
    fn hidden_and_unavailable_members_are_not_folded() {
        let mut entries = [file("a.nef"), file("a.JPG"), file("A.JPEG"), file("b.nef"), file("b.jpg"), file("c.nef"), file("c.jpg")];
        entries[2].attrs = rf_core::entry::attrs::HIDDEN;
        entries[4].link = true;
        entries[5].attrs = rf_core::entry::attrs::HIDDEN;
        let mut visible = vec![0, 1, 3, 4, 6];
        let folded = fold_ungrouped(&entries, &mut visible);
        assert!(folded.raws.is_empty());
        assert!(folded.jpegs.is_empty());
        assert_eq!(visible, [0, 1, 3, 4, 6]);
    }
}
