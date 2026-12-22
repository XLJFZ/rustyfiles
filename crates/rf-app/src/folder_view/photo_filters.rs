use super::*;
use std::collections::BTreeMap;

const FIELDS: usize = 9;
type Values = [String; FIELDS];
type FileStamp = (u64, i64);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    photo: FileStamp,
    sidecar: Option<FileStamp>,
}

fn stamp(e: &Entry, sidecars: &HashMap<String, FileStamp>) -> Stamp {
    let sidecar = if rf_convert::is_camera_raw(&e.ext) {
        sidecars.get(&e.name[..e.stem_len()].to_lowercase()).copied()
    } else {
        None
    };
    Stamp { photo: (e.size, e.modified_ms), sidecar }
}

#[derive(Default)]
pub(super) struct PhotoFilters {
    open: bool,
    scan: Option<Task<()>>,
    rows: HashMap<Arc<str>, (Stamp, Values)>,
    counts: [BTreeMap<String, usize>; FIELDS],
    selected: [HashSet<String>; FIELDS],
    expanded: [bool; FIELDS],
}

// Each facet counts the choices still available under all *other* selections.
// A row missing one condition contributes only to that field, never to the others.
fn count(row: &Values, selected: &[HashSet<String>; FIELDS], counts: &mut [BTreeMap<String, usize>; FIELDS]) {
    let mut missing = None;
    for (i, (set, value)) in selected.iter().zip(row).enumerate() {
        if !set.is_empty() && !set.contains(value) && missing.replace(i).is_some() {
            return;
        }
    }
    for (i, (map, value)) in counts.iter_mut().zip(row).enumerate() {
        if missing.is_none_or(|index| index == i) {
            if let Some(n) = map.get_mut(value) {
                *n += 1;
            } else {
                map.insert(value.clone(), 1);
            }
        }
    }
}

impl PhotoFilters {
    // Hiding the controls must never leave a tab silently filtered.
    pub(super) fn disable(&mut self) -> bool {
        let active = self.active();
        if self.open || active || self.scan.is_some() || !self.rows.is_empty() {
            *self = Self::default();
        }
        active
    }

    fn collapse(&mut self) {
        self.open = false;
        if !self.active() {
            self.scan = None;
            self.rows = Default::default();
            self.counts = Default::default();
        }
    }

    pub(super) fn active(&self) -> bool {
        self.selected.iter().any(|s| !s.is_empty())
    }

    pub(super) fn accepts(&self, name: &str) -> bool {
        self.rows.get(name).is_some_and(|(_, row)| {
            self.selected.iter().zip(row).all(|(s, value)| s.is_empty() || s.contains(value))
        })
    }

    pub(super) fn recount(&mut self, entries: &[Entry], filter: &Filter) {
        if self.rows.is_empty() && !self.active() {
            self.counts = Default::default();
            return;
        }
        // Keep checked values even after the last matching file disappears.
        self.counts = std::array::from_fn(|i| self.selected[i].iter().map(|v| (v.clone(), 0)).collect());
        for entry in entries {
            if let Some((_, row)) = self.rows.get(&entry.name) && filter.accepts(entry) {
                count(row, &self.selected, &mut self.counts);
            }
        }
    }
}

impl FolderView {
    pub(super) fn scan_photos(&mut self, cx: &mut Context<Self>) {
        if !cx.global::<crate::settings::Settings>().sidebar_photo_filters { return; }
        if !self.photo_filters.open && !self.photo_filters.active() { return; }
        let Location::Path(dir) = self.location() else { return };
        if rf_win::ftp::is_remote(dir) || crate::archive_view::is_browsable_path(dir) { return; }
        #[cfg(windows)]
        let dir = dir.clone();
        // Replacing the task drops its receiver before a watcher update can reuse an index.
        let filters = &mut self.photo_filters;
        filters.scan = None;
        let sidecars: HashMap<_, _> = self.entries.iter()
            .filter(|e| &*e.ext == "xmp" && !e.is_dir())
            .map(|e| (e.name[..e.stem_len()].to_lowercase(), (e.size, e.modified_ms))).collect();
        let mut old = std::mem::take(&mut filters.rows);
        let mut pending = Vec::new();
        for (index, e) in self.entries.iter().enumerate() {
            if e.is_dir() || e.is_cloud_placeholder() || e.link || e.is_hidden() || e.is_system()
                || !(matches!(icons::category(e), Category::Image) || rf_convert::is_camera_raw(&e.ext))
            {
                continue;
            }
            let key = stamp(e, &sidecars);
            if let Some(cached) = old.remove(&e.name) && cached.0 == key {
                filters.rows.insert(e.name.clone(), cached);
            } else {
                pending.push((index, e.name.clone(), key));
            }
        }
        filters.recount(&self.entries, &self.filter);
        if pending.is_empty() { return; }
        // Show the selected photograph's metadata in the first batch.
        if let Some(selected) = self.cursor.and_then(|i| self.visible.get(i))
            && let Some(at) = pending.iter().position(|(index, _, _)| *index == *selected as usize)
        {
            pending.swap(0, at);
        }
        let mut pending = pending.into_iter();
        filters.scan = Some(cx.spawn(async move |this, cx| {
            loop {
                #[cfg(windows)]
                let folder = dir.clone();
                let (rest, batch) = cx.background_spawn(async move {
                    let started = Instant::now();
                    let mut batch = Vec::new();
                    for (index, name, key) in pending.by_ref() {
                        #[cfg(not(windows))]
                        let values: Values = Default::default();
                        #[cfg(windows)]
                        let values = photo_metadata::read(&folder.join(name.as_ref()));
                        batch.push((index, name, key, values));
                        if batch.len() == 128 || started.elapsed() >= Duration::from_millis(100) { break; }
                    }
                    (pending, batch)
                }).await;
                pending = rest;
                let done = pending.len() == 0;
                if this.update(cx, |v, cx| {
                    let filters = &mut v.photo_filters;
                    for (index, name, key, values) in batch {
                        let Some(entry) = v.entries.get(index).filter(|e| e.name == name) else { continue };
                        if v.filter.accepts(entry) {
                            count(&values, &filters.selected, &mut filters.counts);
                        }
                        filters.rows.insert(name, (key, values));
                    }
                    if done { filters.scan = None; }
                    if filters.active() { v.rebuild_visible(); }
                    cx.notify();
                }).is_err() || done { break; }
            }
        }));
    }

    pub(crate) fn photo_sidebar(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let filters = &self.photo_filters;
        let mut panel = v_flex().w_full().flex_shrink_0().text_sm().text_color(p.text);
        let hover = p.text_secondary.opacity(0.1);
        let row = |id: usize, label: String| div().id(("photo-filter", id)).role(Role::Button)
            .aria_label(label.clone()).px_2().py_1().rounded_md().cursor_pointer().truncate()
            .hover(move |s| s.bg(hover)).child(label);
        let arrow = |open| if open { "▾" } else { "▸" };
        panel = panel.child(row(0, format!("{}  {}", arrow(filters.open), t!("Fotoğraf filtreleri")))
            .when(filters.active(), |d| d.text_color(p.accent))
            .on_click(cx.listener(|v, _, _, cx| {
                if v.photo_filters.open {
                    v.photo_filters.collapse();
                } else {
                    v.photo_filters.open = true;
                    v.scan_photos(cx);
                }
                cx.notify();
            })));
        if !filters.open { return panel; }
        if filters.active() {
            panel = panel.child(row(1, t!("Filtreleri temizle").to_owned()).text_color(p.accent)
                .on_click(cx.listener(|v, _, _, cx| {
                    v.photo_filters.selected = Default::default();
                    v.photo_filters.recount(&v.entries, &v.filter);
                    v.rebuild_visible();
                    cx.notify();
                })));
        }
        if filters.scan.is_some() {
            panel = panel.child(t!("Okunuyor…"));
        } else if filters.rows.is_empty() && !filters.active() {
            return panel.child(t!("Eşleşen öğe yok"));
        }
        let mut id = 2;
        for (i, title) in [t!("Kamera / Drone"), t!("Lens"), t!("Diyafram"), t!("ISO"), t!("Enstantane"), t!("Derecelendirme"),
            t!("Odak uzaklığı"), t!("Çekim tarihi"), t!("Dosya biçimi")].into_iter().enumerate() {
            let open = filters.expanded[i];
            let chosen = &filters.selected[i];
            panel = panel.child(row(id, format!("{}  {title}", arrow(open))).pl_4()
                .when(!chosen.is_empty(), |d| d.text_color(p.accent))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.photo_filters.expanded[i] = !open;
                    cx.notify();
                })));
            id += 1;
            if !open { continue; }
            for (value, count) in &filters.counts[i] {
                let label = match (i, value.as_str()) {
                    (_, "") => t!("Bilinmiyor").to_owned(),
                    (5, "-1") => t!("Reddedildi").to_owned(),
                    (5, "0") => t!("Derecelendirilmedi").to_owned(),
                    (5, n) => "★".repeat(n.parse::<usize>().unwrap_or(0).min(5)),
                    _ => value.clone(),
                };
                let check = if chosen.contains(value) { "☑" } else { "☐" };
                let value = value.clone();
                panel = panel.child(row(id, format!("{check}  {label}  ({count})")).pl_6()
                    .on_click(cx.listener(move |v, _, _, cx| {
                        let selected = &mut v.photo_filters.selected[i];
                        if !selected.remove(&value) { selected.insert(value.clone()); }
                        v.photo_filters.recount(&v.entries, &v.filter);
                        v.rebuild_visible();
                        cx.notify();
                    })));
                id += 1;
            }
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{PhotoFilters, Stamp, Values, stamp};
    use rf_core::{Entry, entry::{EntryKind, Filter}};

    fn entry(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 123, 1000, 1000, 0)
    }

    fn insert(f: &mut PhotoFilters, name: &str, camera: &str, rating: &str) {
        let mut values: Values = Default::default();
        values[0] = camera.into();
        values[5] = rating.into();
        f.rows.insert(name.into(), (Stamp { photo: (123, 1000), sidecar: None }, values));
    }

    #[test]
    fn hiding_photo_filters_clears_even_a_collapsed_selection() {
        let mut f = PhotoFilters::default();
        insert(&mut f, "a", "Nikon", "4");
        f.selected[5].insert("4".into());
        f.collapse();
        assert!(f.disable());
        assert!(!f.active() && !f.open && f.rows.is_empty());
        assert!(!f.disable());
    }

    #[test]
    fn collapse_releases_only_unused_metadata() {
        let mut f = PhotoFilters::default();
        insert(&mut f, "a", "Nikon", "4");
        f.selected[5].insert("4".into());
        f.recount(&[entry("a")], &Filter::default());
        f.open = true;
        f.collapse();
        assert!(!f.open && f.accepts("a"));
        assert_eq!(f.counts[0]["Nikon"], 1);
        f.open = true;
        f.selected[5].clear();
        f.collapse();
        assert_eq!(f.rows.capacity(), 0);
        assert!(f.counts.iter().all(|map| map.is_empty()));
    }

    #[test]
    fn either_camera_but_only_the_selected_rating() {
        let mut f = PhotoFilters::default();
        insert(&mut f, "a", "Nikon", "4");
        insert(&mut f, "b", "DJI", "5");
        f.selected[0].extend(["Nikon".into(), "DJI".into()]);
        assert!(f.accepts("a") && f.accepts("b"));
        f.selected[5].insert("5".into());
        assert!(!f.accepts("a") && f.accepts("b") && !f.accepts("missing"));
    }

    #[test]
    fn counts_ignore_their_own_field_and_keep_empty_selections() {
        let mut f = PhotoFilters::default();
        insert(&mut f, "a", "Nikon", "4");
        insert(&mut f, "b", "DJI", "5");
        insert(&mut f, "c", "Nikon", "5");
        insert(&mut f, "d", "DJI", "4");
        f.selected[0].insert("Nikon".into());
        f.selected[5].insert("5".into());
        let entries = ["a", "b", "c", "d"].map(entry);
        f.recount(&entries, &Filter::default());
        assert_eq!(f.counts[0]["DJI"], 1);
        assert_eq!(f.counts[5]["4"], 1);
        assert_eq!(f.counts[5]["5"], 1);
        f.recount(&entries, &Filter { query: "a".into(), ..Default::default() });
        assert_eq!(f.counts[5]["5"], 0);
        assert_eq!(f.counts[0]["Nikon"], 0);
        assert_eq!(f.counts[5]["4"], 1);
        f.recount(&[], &Filter::default());
        assert_eq!(f.counts[5]["5"], 0);
    }

    #[test]
    fn a_sidecar_change_invalidates_the_raw_only() {
        let sidecars = std::collections::HashMap::from([("photo".to_owned(), (32, 1))]);
        for (name, changes) in [("Photo.NEF", true), ("Photo.jpg", false)] {
            let file = entry(name);
            let before = stamp(&file, &Default::default());
            let after = stamp(&file, &sidecars);
            assert_eq!(before != after, changes);
        }
    }
}
