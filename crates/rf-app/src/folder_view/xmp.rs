//! Only the Photos listing changes. The original entries and their file attributes
//! stay available for other layouts and for an explicit XMP search.
use rf_core::{Entry, entry::Filter};
use std::collections::HashMap;

pub(super) fn fold(entries: &[Entry], filter: &Filter, visible: &mut Vec<u32>) {
    // Index only sidecars. Folders without any don't need a map of every picture.
    let mut pairs = HashMap::new();
    for e in entries.iter().filter(|e| &*e.ext == "xmp") {
        let stem = &e.name[..e.stem_len()];
        if !stem.is_empty() {
            let pair = pairs.entry(stem.to_lowercase()).or_insert((0usize, false));
            pair.0 += 1;
        }
    }
    if pairs.is_empty() {
        return;
    }
    // A hidden second RAW or another same-name image can also own the XMP.
    // Count all of them, but fold only when the unique RAW is itself shown.
    for e in entries.iter().filter(|e| !e.is_dir() && &*e.ext != "xmp") {
        let stem = &e.name[..e.stem_len()];
        if let Some(pair) = pairs.get_mut(&stem.to_lowercase()) {
            pair.0 += 1;
            pair.1 = rf_convert::is_camera_raw(&e.ext) && !e.link && filter.accepts(e);
        }
    }
    visible.retain(|&i| {
        let e = &entries[i as usize];
        &*e.ext != "xmp" || e.link || pairs.get(&e.name[..e.stem_len()].to_lowercase()) != Some(&(2, true))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_core::EntryKind;

    fn shown(names: &[&str]) -> Vec<u32> {
        let entries: Vec<_> = names.iter().map(|name| Entry::new(name, EntryKind::File, 0, 0, 0, 0)).collect();
        let mut visible = (0..entries.len() as u32).rev().collect();
        fold(&entries, &Filter::default(), &mut visible);
        visible
    }

    #[test]
    fn folds_matching_sidecars_without_changing_order() {
        assert_eq!(shown(&["山.01.XMP", "山.01.NEF", "AB.cr3", "ab.xmp", "test.arw", "test.XMP"]), [4, 2, 1]);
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
        fold(&entries, &Filter::default(), &mut visible);
        assert_eq!(visible, [0]);
        entries[1].attrs = 0;
        entries[1].link = true;
        visible.push(1);
        fold(&entries, &Filter::default(), &mut visible);
        assert_eq!(visible, [0, 1]);
    }
}
