use rf_core::{Entry, EntryKind, entry::Filter, loose::Loose, sortkeys::rank_paths};
use rf_core::propcols::{PropCell, PropKind, PropValue, group_keys};
use std::time::Instant;

#[test]
#[ignore]
fn view_cost_search_and_group_100000_entries() {
    let entries: Vec<_> = (0..100_000).map(|i| {
        let name = if i % 2 == 0 { format!("Proje Raporu {i}.pdf") } else { format!("Çalışma {i}.txt") };
        Entry::new(&name, EntryKind::File, 0, 0, 0, 0)
    }).collect();
    let plan = Filter { patterns: "*.PDF;*.md".into(), ..Default::default() };
    let prepared = plan.prepare();
    let near = Loose::new("projrap").unwrap();
    let folders: Vec<_> = (0..100).map(|i| format!("C:/Docs/Folder {i}")).collect();
    let cells: Vec<_> = (0..100_000).map(|i| PropCell::new(&(i % 100).to_string(), PropValue::Int(i % 100))).collect();
    let t = Instant::now();
    assert_eq!(entries.iter().filter(|e| prepared.accepts(e)).count(), 50_000);
    println!("probe patterns {:?}", t.elapsed());
    let t = Instant::now();
    assert_eq!(entries.iter().filter(|e| near.rank(&e.name).is_some()).count(), 50_000);
    println!("probe loose {:?}", t.elapsed());
    let t = Instant::now();
    let ranks = rank_paths(folders.iter().map(String::as_str).cycle().take(entries.len()));
    println!("probe paths {:?}", t.elapsed());
    assert!(ranks.iter().enumerate().all(|(i, &r)| r == (i % 100) as u32));
    let t = Instant::now();
    let groups = group_keys(&cells, PropKind::Number, &|_| unreachable!());
    println!("probe groups {:?}", t.elapsed());
    assert!(groups.iter().enumerate().all(|(i, g)| g.0 == (i % 100 / 10) as u32));
}
