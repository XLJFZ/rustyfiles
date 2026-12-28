//! Only the Photos listing changes. The original entries and their file attributes
//! stay available for other layouts and for an explicit sidecar search.
use rf_core::Entry;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct Group {
    xmp: bool,
    acr: bool,
    raw: bool,
    ambiguous: bool,
}

fn sidecar(e: &Entry) -> bool {
    matches!(&*e.ext, "xmp" | "acr")
}

pub(super) fn fold(entries: &[Entry], visible: &mut Vec<u32>) -> HashSet<u32> {
    // A RAW may own both files. Repeated sidecars or links leave the whole group visible.
    let mut groups = HashMap::<String, Group>::new();
    for e in entries.iter().filter(|e| sidecar(e)) {
        let stem = &e.name[..e.stem_len()];
        if !stem.is_empty() {
            let group = groups.entry(stem.to_lowercase()).or_default();
            let seen = if &*e.ext == "xmp" { &mut group.xmp } else { &mut group.acr };
            group.ambiguous |= *seen || e.link || e.is_symlink();
            *seen = true;
        }
    }
    if groups.is_empty() {
        return HashSet::new();
    }
    // Path-based tag filters have already run and cannot be inferred from an entry alone.
    let mut shown = vec![false; entries.len()];
    for &i in visible.iter() {
        shown[i as usize] = true;
    }
    // Even a hidden second RAW or a same-name JPEG could own the sidecars.
    for (i, e) in entries.iter().enumerate().filter(|(_, e)| !e.is_dir() && !sidecar(e)) {
        let stem = &e.name[..e.stem_len()];
        if let Some(group) = groups.get_mut(&stem.to_lowercase()) {
            group.ambiguous |= group.raw || !rf_convert::is_camera_raw(&e.ext) || e.link || e.is_symlink() || !shown[i];
            group.raw = true;
        }
    }
    let mut folded = HashSet::new();
    visible.retain(|&i| {
        let e = &entries[i as usize];
        let paired = sidecar(e) && groups.get(&e.name[..e.stem_len()].to_lowercase()).is_some_and(|g| g.raw && !g.ambiguous);
        if paired {
            folded.insert(i);
        }
        !paired
    });
    folded
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_core::EntryKind;

    fn shown(names: &[&str]) -> Vec<u32> {
        let entries: Vec<_> = names.iter().map(|name| Entry::new(name, EntryKind::File, 0, 0, 0, 0)).collect();
        let mut visible = (0..entries.len() as u32).rev().collect();
        fold(&entries, &mut visible);
        visible
    }

    #[test]
    fn path_filter_excluding_raw_keeps_matching_sidecars() {
        let entries = ["a.xmp", "a.nef", "a.acr"].map(|name| Entry::new(name, EntryKind::File, 0, 0, 0, 0));
        let mut visible = vec![2, 0];
        assert!(fold(&entries, &mut visible).is_empty());
        assert_eq!(visible, [2, 0]);
    }

    #[test]
    fn folds_matching_sidecars_without_changing_order() {
        assert_eq!(shown(&["山.01.XMP", "山.01.NEF", "AB.cr3", "ab.xmp", "test.arw", "test.XMP"]), [4, 2, 1]);
    }

    #[test]
    fn one_raw_can_own_an_acr_with_or_without_an_xmp() {
        assert_eq!(shown(&["山.01.ACR", "山.01.NEF", "AB.cr3", "ab.xmp", "ab.Acr"]), [2, 1]);
        assert_eq!(shown(&["a.acr", "b.xmp", "b.acr", "c.acr", "c.ACR", "c.arw", "c.xmp"]), [6, 5, 4, 3, 2, 1, 0]);
        assert_eq!(shown(&["a.nef", "a.jpg", "a.xmp", "a.acr"]), [3, 2, 1, 0]);
    }

    #[test]
    fn linked_acr_keeps_both_sidecars_visible() {
        let mut entries = ["a.arw", "a.xmp", "a.acr"].map(|name| Entry::new(name, EntryKind::File, 0, 0, 0, 0));
        entries[2].attrs = rf_core::attrs::REPARSE_POINT;
        let mut visible = vec![0, 1, 2];
        fold(&entries, &mut visible);
        assert_eq!(visible, [0, 1, 2]);
    }

    #[test]
    fn leaves_orphans_and_ambiguous_matches_visible() {
        assert_eq!(shown(&["a.xmp", "b.jpg", "b.xmp", "c.xmp", "c.nef", "c.cr3"]), [5, 4, 3, 2, 1, 0]);
        assert_eq!(shown(&["a.xmp", "a.nef", "a.jpg", "b.xmp", "B.XMP", "b.dng"]), [5, 4, 3, 2, 1, 0]);
    }

    #[test]
    fn a_hidden_or_linked_raw_does_not_hide_the_sidecar() {
        let mut entries = [Entry::new("a.xmp", EntryKind::File, 0, 0, 0, 0), Entry::new("a.arw", EntryKind::File, 0, 0, 0, rf_core::attrs::HIDDEN)];
        let mut visible = vec![0];
        fold(&entries, &mut visible);
        assert_eq!(visible, [0]);
        entries[1].attrs = 0;
        entries[1].link = true;
        visible.push(1);
        fold(&entries, &mut visible);
        assert_eq!(visible, [0, 1]);
    }
}
