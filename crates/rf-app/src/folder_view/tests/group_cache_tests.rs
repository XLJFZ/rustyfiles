use super::{Filter, GroupBy, Row, SortSpec, SortThen, compute_view, name_initial, view_from_sorted};
use crate::t;
use rf_core::entry::{Entry, EntryKind};
use std::collections::HashSet;
use std::sync::Arc;

fn file(name: &str) -> Entry {
    Entry::new(name, EntryKind::File, 1, 1, 0, 0)
}

fn dir(name: &str) -> Entry {
    Entry::new(name, EntryKind::Dir, 0, 1, 0, 0)
}

fn shown_filter() -> Filter {
    Filter { show_hidden: true, show_system: true, ..Filter::default() }
}

fn headers(v: &super::View) -> Vec<(String, usize)> {
    v.rows
        .iter()
        .filter_map(|r| match r {
            Row::Header(label, n) => Some((label.to_string(), *n)),
            Row::Item(_) => None,
        })
        .collect()
}

/// Every entry's row sits under the header of the group the entry alone gives, each group once.
fn check_rows_match_headers(v: &super::View, entries: &[Entry], expected_label: impl Fn(&Entry) -> String) {
    let mut label = None;
    let mut seen_in_group = 0usize;
    let mut counts = std::collections::HashMap::new();
    for row in &v.rows {
        match row {
            Row::Header(l, n) => {
                if let Some(old) = label.replace(l.to_string()) {
                    assert_eq!(seen_in_group, counts[&old] as usize);
                }
                assert!(counts.insert(l.to_string(), *n).is_none(), "duplicate header {l}");
                seen_in_group = 0;
            }
            Row::Item(vi) => {
                let e = &entries[v.visible[*vi] as usize];
                let want = expected_label(e);
                assert_eq!(label.as_deref(), Some(want.as_str()));
                seen_in_group += 1;
            }
        }
    }
    if let Some(old) = label {
        assert_eq!(seen_in_group, counts[&old] as usize);
    }
    assert_eq!(counts.values().map(|&n| n).sum::<usize>(), entries.len());
    assert!(counts.values().all(|&n| n > 0));
}

#[test]
fn grouping_by_type_keeps_one_header_per_type() {
    let entries = vec![
        dir("folder"),
        file("a.txt"),
        file("B.TXT"),
        file("c.rs"),
        file("D.RS"),
        file("e.zip"),
        file("f.ZIP"),
        file("g.zip.001"),
        file("h.zip.002"),
        file("i.rar.001"),
        file("noext"),
    ];
    let v = compute_view(&entries, &shown_filter(), SortSpec::default(), SortThen::NONE, GroupBy::Type, None);
    check_rows_match_headers(&v, &entries, |e| {
        if e.is_dir() { t!("Klasörler").to_string() } else { crate::icons::type_label(e) }
    });
    let hs = headers(&v);
    assert_eq!(hs.len(), 7, "folder, txt, rs, zip, zip part, rar part, no extension: {hs:?}");
    assert_ne!(crate::icons::type_label(&entries[5]), crate::icons::type_label(&entries[7]));
}

#[test]
fn grouping_by_name_keeps_one_header_per_letter() {
    let entries = vec![
        file("alpha.txt"),
        file("Apple.txt"),
        file("banana.txt"),
        file("BANANA2.txt"),
        file("zebra.txt"),
        file("Zebra2.txt"),
        file("0zero.txt"),
        file("_under.txt"),
        file("istanbul.txt"),
        file("Istanbul.txt"),
        file("\u{130}zmir.txt"),
    ];
    let v = compute_view(&entries, &shown_filter(), SortSpec::default(), SortThen::NONE, GroupBy::Name, None);
    check_rows_match_headers(&v, &entries, |e| {
        let c = e.name.chars().next().unwrap_or('#');
        if c.is_alphabetic() { name_initial(c, crate::i18n::is_tr()) } else { "#".into() }
    });
    let label_of = |name: &str| {
        let i = entries.iter().position(|e| &*e.name == name).unwrap();
        let vi = v.visible.iter().position(|&x| x as usize == i).unwrap();
        let mut label = None;
        for row in &v.rows {
            match row {
                Row::Header(l, _) => label = Some(l.to_string()),
                Row::Item(at) if *at as usize == vi => return label.expect("header above item"),
                Row::Item(_) => {}
            }
        }
        panic!("no row for {name}");
    };
    assert_eq!(label_of("alpha.txt"), label_of("Apple.txt"));
    assert_eq!(label_of("banana.txt"), label_of("BANANA2.txt"));
    assert_eq!(label_of("zebra.txt"), label_of("Zebra2.txt"));
    assert_eq!(label_of("0zero.txt"), label_of("_under.txt"));
    assert_eq!(label_of("istanbul.txt"), name_initial('i', crate::i18n::is_tr()));
    assert_eq!(label_of("Istanbul.txt"), name_initial('I', crate::i18n::is_tr()));
}

#[test]
fn grouping_by_folder_keeps_every_parent_together() {
    let entries: Vec<Entry> = (0..300).map(|i| file(&format!("file-{i}.txt"))).collect();
    let all: Arc<Vec<u32>> = Arc::new((0..entries.len() as u32).collect());
    let parents: Vec<String> = (0..entries.len()).map(|i| format!("C:\\folder{}", (i * 37) % 120)).collect();
    let mut expected = std::collections::HashMap::<String, usize>::new();
    for p in &parents {
        *expected.entry(p.clone()).or_default() += 1;
    }
    let extra = |i: u32| -> (u32, String) { (0, parents[i as usize].clone()) };
    let v = view_from_sorted(&entries, all, &shown_filter(), SortSpec::default(), SortThen::NONE, GroupBy::Folder, Some(&extra), false);
    let hs = headers(&v);
    let mut want: Vec<(String, usize)> = expected.into_iter().collect();
    want.sort();
    assert_eq!(hs, want);
    assert!(hs.windows(2).all(|w| w[0].0 < w[1].0));
    assert_eq!(hs.iter().map(|(_, n)| *n).sum::<usize>(), entries.len());
    assert_eq!(hs.iter().map(|(l, _)| l.as_str()).collect::<HashSet<_>>().len(), 120);
}

#[test]
fn tagged_rows_follow_the_visible_photo_indices() {
    let entries = [file("a.jpg"), file("b.jpg"), file("c.jpg")];
    let sorted = Arc::new(vec![0, 1, 2]);
    let view = super::view_of_kept(&entries, sorted, Some(&|i| i == 1), &shown_filter(), SortSpec::default(), SortThen::NONE, GroupBy::Folder, Some(&|_| (0, String::from("album"))), true);
    assert_eq!(view.visible, [1]);
    assert_eq!(view.rows.len(), 2);
    assert_eq!(view.row_of_vi, [1]);
}
