use super::*;
use std::collections::BTreeMap;

const FIELDS: usize = 12;
const MAKE: usize = 11;
const LABEL: usize = 10;
const EDIT: usize = 9;
const RATING: usize = 5;
const STARS: [&str; 5] = ["1", "2", "3", "4", "5"];
type Values = [String; FIELDS];
type FileStamp = (u64, i64);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    photo: FileStamp,
    sidecar: Option<(FileStamp, bool)>,
}

#[derive(Default)]
struct Group {
    file: Option<FileStamp>,
    raw: bool,
    jpeg: bool,
    acr: bool,
    ambiguous: bool,
}

// Use the whole listing, including hidden siblings. A JPEG needs a matching
// crs:RawFileName in the packet, so its arrival also invalidates a cached row.
fn sidecars(entries: &[Entry]) -> HashMap<String, Group> {
    let mut groups = HashMap::<String, Group>::new();
    for e in entries.iter().filter(|e| &*e.ext == "xmp" && !e.is_dir()) {
        let group = groups.entry(e.name[..e.stem_len()].to_lowercase()).or_default();
        group.ambiguous |= group.file.is_some() || e.link || e.is_symlink() || e.is_cloud_placeholder();
        group.file = Some((e.size, e.modified_ms));
    }
    if groups.is_empty() { return groups; }
    for e in entries.iter().filter(|e| &*e.ext != "xmp" && !e.is_dir()) {
        let Some(group) = groups.get_mut(&e.name[..e.stem_len()].to_lowercase()) else { continue };
        let seen = match &*e.ext {
            "acr" => &mut group.acr,
            "jpg" | "jpeg" => &mut group.jpeg,
            ext if rf_convert::is_camera_raw(ext) => &mut group.raw,
            _ => { group.ambiguous = true; continue; }
        };
        group.ambiguous |= *seen || e.link || e.is_symlink();
        *seen = true;
    }
    groups.retain(|_, g| g.raw && !g.ambiguous);
    groups
}

fn stamp(e: &Entry, sidecars: &HashMap<String, Group>) -> Stamp {
    let sidecar = if !sidecars.is_empty() && rf_convert::is_camera_raw(&e.ext) {
        sidecars.get(&e.name[..e.stem_len()].to_lowercase()).and_then(|g| Some((g.file?, g.jpeg)))
    } else {
        None
    };
    Stamp { photo: (e.size, e.modified_ms), sidecar }
}

#[derive(Default)]
pub(super) struct PhotoFilters {
    open: bool,
    // Only this tab owns the token. Dropping the task alone cannot stop
    // a synchronous batch that is already running on the worker.
    scan: Option<(Arc<()>, Task<()>)>,
    rows: HashMap<Arc<str>, (Stamp, Values)>,
    // F5 and sidecar saves must not empty a filtered view and lose its cursor between batches (#3908).
    // Keep only membership while rechecking, never stale badges or counts.
    rechecking: HashMap<Arc<str>, Stamp>,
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

fn range_selected(selected: &HashSet<String>, range: &[&str]) -> bool {
    selected.len() == range.len() && range.iter().all(|s| selected.contains(*s))
}

impl PhotoFilters {
    // Select the entire range even if some ratings have not been scanned yet.
    // Exact checkboxes can then refine it without a separate filter state.
    fn toggle_minimum(&mut self, range: &[&str]) {
        self.rechecking.clear();
        let selected = &mut self.selected[RATING];
        let clear = range_selected(selected, range);
        selected.clear();
        if !clear {
            selected.extend(range.iter().map(|s| (*s).to_owned()));
        }
    }

    fn minimum_count(&self, range: &[&str]) -> usize {
        range.iter().filter_map(|s| self.counts[RATING].get(*s)).sum()
    }

    // Overwriting an export or changing a single star can preserve both size and time (#4192).
    // Cancel the old batch before it can put an invalidated row back during a relist.
    pub(super) fn invalidate_photos(&mut self, found: Option<&[(String, Option<Entry>)]>) {
        self.scan = None;
        if self.rows.is_empty() { return; }
        let Some(found) = found else {
            if self.active() {
                for (name, (key, row)) in self.rows.drain() {
                    if self.selected.iter().zip(&row).all(|(s, value)| s.is_empty() || s.contains(value)) {
                        self.rechecking.insert(name, key);
                    }
                }
            } else {
                self.rows.clear();
            }
            self.reset_counts();
            return;
        };
        let mut sidecars = HashSet::new();
        let mut photos = HashSet::new();
        for (name, _) in found {
            let Some((stem, ext)) = name.rsplit_once('.') else { continue };
            if ext.eq_ignore_ascii_case("xmp") {
                sidecars.insert(stem.to_lowercase());
            } else if self.rows.remove(name.as_str()).is_none() {
                // Most notifications spell the name exactly as listed. Only walk the
                // cache for a possible case mismatch or a sidecar with a different suffix.
                let ext = ext.to_ascii_lowercase();
                if matches!(icons::category_for_ext(&ext), Category::Image) || rf_convert::is_camera_raw(&ext) {
                    photos.insert(name.to_lowercase());
                }
            }
        }
        if photos.is_empty() && sidecars.is_empty() { return; }
        let active = self.active();
        self.rows.retain(|name, (key, row)| {
            if !photos.is_empty() && photos.contains(&name.to_lowercase()) { return false; }
            let changed = !sidecars.is_empty() && name.rsplit_once('.').is_some_and(|(stem, ext)| {
                rf_convert::is_camera_raw(&ext.to_ascii_lowercase()) && sidecars.contains(&stem.to_lowercase())
            });
            if changed && active && self.selected.iter().zip(row.iter()).all(|(s, value)| s.is_empty() || s.contains(value)) {
                self.rechecking.insert(name.clone(), *key);
            }
            !changed
        });
    }

    fn keep_pending(&mut self, pending: &[(usize, Arc<str>, Stamp)]) {
        if self.rechecking.is_empty() { return; }
        // Saving or removing an XMP changes its stamp. Only the photo itself must still match.
        self.rechecking = pending.iter().filter(|(_, name, stamp)| self.rechecking.get(name).is_some_and(|old| old.photo == stamp.photo))
            .map(|(_, name, stamp)| (name.clone(), *stamp)).collect();
    }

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

    // Photos draws only what the sidebar has already read. Unknown and
    // cleared ratings leave the picture unobstructed unless it has edits.
    pub(super) fn photo_badge(&self, name: &str) -> Option<(i8, bool)> {
        let (_, values) = self.rows.get(name)?;
        let stars = values[RATING].parse::<i8>().ok().filter(|n| (-1..=5).contains(n)).unwrap_or(0);
        let adjusted = values[EDIT] == "1";
        (stars != 0 || adjusted).then_some((stars, adjusted))
    }

    pub(super) fn accepts(&self, name: &str) -> bool {
        self.rows.get(name).map_or_else(|| self.rechecking.contains_key(name), |(_, row)| {
            self.selected.iter().zip(row).all(|(s, value)| s.is_empty() || s.contains(value))
        })
    }

    fn reset_counts(&mut self) {
        // Keep checked values even after the last matching file disappears.
        self.counts = std::array::from_fn(|i| self.selected[i].iter().map(|v| (v.clone(), 0)).collect());
    }

    pub(super) fn recount(&mut self, entries: &[Entry], filter: &Filter) {
        if self.rows.is_empty() && !self.active() {
            self.counts = Default::default();
            return;
        }
        self.reset_counts();
        for entry in entries {
            if let Some((_, row)) = self.rows.get(&entry.name) && filter.accepts(entry) {
                count(row, &self.selected, &mut self.counts);
            }
        }
    }
}

impl FolderView {
    pub(super) fn scan_photos(&mut self, cx: &mut Context<Self>) {
        let selected = self.cursor.and_then(|i| self.visible.get(i))
            .and_then(|&i| self.entries.get(i as usize)).map(|e| e.name.clone());
        self.scan_photos_for(selected.as_deref(), cx);
    }

    pub(super) fn scan_photos_for(&mut self, selected: Option<&str>, cx: &mut Context<Self>) {
        if !cx.global::<crate::settings::Settings>().sidebar_photo_filters { return; }
        if !self.photo_filters.open && !self.photo_filters.active() { return; }
        let Location::Path(dir) = self.location() else { return };
        if rf_win::ftp::is_remote(dir) || crate::archive_view::is_browsable_path(dir) { return; }
        #[cfg(windows)]
        let dir = dir.clone();
        // Replacing the task drops its receiver before a watcher update can reuse an index.
        let filters = &mut self.photo_filters;
        filters.scan = None;
        let sidecars = sidecars(&self.entries);
        // A watcher refresh normally changes only one picture. Count hits
        // in place instead of moving every cached row into a new hash table.
        let eligible = |e: &Entry| !e.is_dir() && !e.is_cloud_placeholder() && !e.link && !e.is_hidden() && !e.is_system()
            && (matches!(icons::category(e), Category::Image) || rf_convert::is_camera_raw(&e.ext));
        filters.reset_counts();
        let mut hits = 0;
        let mut pending = Vec::new();
        for (index, e) in self.entries.iter().enumerate() {
            if !eligible(e) { continue; }
            let key = stamp(e, &sidecars);
            if let Some((cached, values)) = filters.rows.get(&e.name) && *cached == key {
                hits += 1;
                if self.filter.accepts(e) {
                    count(values, &filters.selected, &mut filters.counts);
                }
            } else {
                filters.rows.remove(&e.name);
                pending.push((index, e.name.clone(), key));
            }
        }
        // Only a removed or newly ineligible entry can still be in the cache.
        if hits < filters.rows.len() {
            let live: HashSet<_> = self.entries.iter().filter(|e| eligible(e)).map(|e| e.name.as_ref()).collect();
            filters.rows.retain(|name, _| live.contains(name.as_ref()));
        }
        filters.keep_pending(&pending);
        if pending.is_empty() { return; }
        // Show the selected photograph's metadata in the first batch.
        if let Some(selected) = selected
            && let Some(at) = pending.iter().position(|(_, name, _)| name.as_ref() == selected)
        {
            pending.swap(0, at);
        }
        let mut pending = pending.into_iter();
        let token = Arc::new(());
        let scan = Arc::downgrade(&token);
        let task = cx.spawn(async move |this, cx| {
            loop {
                #[cfg(windows)]
                let folder = dir.clone();
                let worker = scan.clone();
                let (rest, batch) = cx.background_spawn(async move {
                    let started = Instant::now();
                    let mut batch = Vec::new();
                    for (index, name, key) in pending.by_ref() {
                        if worker.strong_count() == 0 { break; }
                        #[cfg(not(windows))]
                        let values: Values = Default::default();
                        #[cfg(windows)]
                        let values = photo_metadata::read(&folder.join(name.as_ref()), key.sidecar.map(|(_, jpeg)| jpeg),
                            || worker.strong_count() != 0);
                        batch.push((index, name, key, values));
                        if batch.len() == 128 || started.elapsed() >= Duration::from_millis(100) { break; }
                    }
                    (pending, batch)
                }).await;
                if scan.strong_count() == 0 { break; }
                pending = rest;
                let done = pending.len() == 0;
                if this.update(cx, |v, cx| {
                    let filters = &mut v.photo_filters;
                    for (index, name, key, values) in batch {
                        let Some(entry) = v.entries.get(index).filter(|e| e.name == name) else { continue };
                        if v.filter.accepts(entry) {
                            count(&values, &filters.selected, &mut filters.counts);
                        }
                        filters.rechecking.remove(&name);
                        filters.rows.insert(name, (key, values));
                    }
                    if done {
                        filters.scan = None;
                        filters.rechecking = Default::default();
                    }
                    if filters.active() { v.rebuild_visible(); }
                    cx.notify();
                }).is_err() || done { break; }
            }
        });
        filters.scan = Some((token, task));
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
                    v.photo_filters.rechecking.clear();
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
        for (i, title) in [
            (RATING, t!("Derecelendirme")), (EDIT, t!("XMP ayarları")), (LABEL, t!("XMP etiketi")),
            (MAKE, t!("Marka")), (0, t!("Kamera / Drone")), (1, t!("Lens")),
            (6, t!("Odak uzaklığı")), (2, t!("Diyafram")), (4, t!("Enstantane")), (3, t!("ISO")),
            (7, t!("Çekim tarihi")), (8, t!("Dosya biçimi")),
        ] {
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
            if i == RATING {
                // Five stars already has an exact checkbox.
                for first in (0..STARS.len() - 1).rev() {
                    let range = &STARS[first..];
                    let active = range_selected(chosen, range);
                    let label = format!("{} {}  ({})", t!("En az"), "★".repeat(first + 1), filters.minimum_count(range));
                    panel = panel.child(row(id, label).pl_6()
                        .when(active, |d| d.text_color(p.accent))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.photo_filters.toggle_minimum(&STARS[first..]);
                            v.photo_filters.recount(&v.entries, &v.filter);
                            v.rebuild_visible();
                            cx.notify();
                        })));
                    id += 1;
                }
            }
            for (value, count) in &filters.counts[i] {
                let label = match (i, value.as_str()) {
                    (_, "") => t!("Bilinmiyor").to_owned(),
                    (EDIT, "1") => t!("Ayarlanmış").to_owned(),
                    (EDIT, "0") => t!("Ayar yok").to_owned(),
                    (RATING, "-1") => t!("Reddedildi").to_owned(),
                    (RATING, "0") => t!("Derecelendirilmedi").to_owned(),
                    (RATING, n) => "★".repeat(n.parse::<usize>().unwrap_or(0).min(5)),
                    _ => value.clone(),
                };
                let check = if chosen.contains(value) { "☑" } else { "☐" };
                let value = value.clone();
                panel = panel.child(row(id, format!("{check}  {label}  ({count})")).pl_6()
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.photo_filters.rechecking.clear();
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
    use super::{PhotoFilters, Stamp, Values, stamp, STARS, RATING, range_selected};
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
    fn path_tags_and_ratings_intersect_before_grouping() {
        use super::super::{view_of_kept, GroupBy, SortSpec, SortThen};
        let entries = [entry("a.jpg"), entry("b.jpg"), entry("c.jpg")];
        let mut f = PhotoFilters::default();
        for (name, rating) in [("a.jpg", "4"), ("b.jpg", "3"), ("c.jpg", "4")] {
            insert(&mut f, name, "Nikon", rating);
        }
        f.selected[RATING].insert("4".into());
        for (without_tagged, expected) in [(false, 0), (true, 2)] {
            let keep = |i: u32| (i < 2) != without_tagged;
            let view = view_of_kept(&entries, super::Arc::new(vec![0, 1, 2]), Some(&keep), &Filter::default(),
                SortSpec::default(), SortThen::NONE, GroupBy::Folder, Some(&|_| (0, String::from("album"))), Some(&f));
            assert_eq!(view.visible, [expected]);
            assert_eq!(view.row_of_vi, [1]);
            assert_eq!(view.rows.len(), 2);
        }
    }

    #[test]
    fn one_make_can_include_several_models_and_still_filter_by_rating() {
        let mut f = PhotoFilters::default();
        for (name, make, model, rating) in [
            ("a", "DJI", "FC9113", "4"), ("b", "DJI", "FC9184", "5"),
            ("c", "Other", "FC9184", "5"), ("d", "", "FC9184", "5"),
        ] {
            insert(&mut f, name, model, rating);
            f.rows.get_mut(name).unwrap().1[super::MAKE] = make.into();
        }
        f.selected[super::MAKE].insert("DJI".into());
        assert!(f.accepts("a") && f.accepts("b"));
        assert!(!f.accepts("c") && !f.accepts("d"));
        f.selected[0].insert("FC9184".into());
        assert!(!f.accepts("a") && f.accepts("b"));
        f.selected[RATING].insert("4".into());
        assert!(!f.accepts("b"));
    }

    #[test]
    fn minimum_stars_excludes_unknown_unrated_and_rejected() {
        let mut f = PhotoFilters::default();
        let ratings = ["", "-1", "0", "1", "2", "3", "4", "5"];
        for rating in ratings { insert(&mut f, rating, "Nikon", rating); }
        f.selected[RATING].insert("-1".into());
        for first in 0..4 {
            let range = &STARS[first..];
            f.toggle_minimum(range);
            assert!(range_selected(&f.selected[RATING], range));
            for rating in ratings {
                assert_eq!(f.accepts(rating), range.contains(&rating));
            }
            f.toggle_minimum(range);
            assert!(!f.active());
        }
    }

    #[test]
    fn a_later_five_star_photo_counts_only_for_the_selected_camera() {
        let mut f = PhotoFilters::default();
        insert(&mut f, "a", "Nikon", "4");
        insert(&mut f, "b", "DJI", "5");
        f.selected[0].insert("Nikon".into());
        let range = &STARS[3..];
        f.toggle_minimum(range);
        f.recount(&[entry("a"), entry("b")], &Filter::default());
        assert_eq!(f.minimum_count(range), 1);
        insert(&mut f, "c", "Nikon", "5");
        f.recount(&[entry("a"), entry("b"), entry("c")], &Filter::default());
        assert!(f.accepts("a") && !f.accepts("b") && f.accepts("c"));
        assert_eq!(f.minimum_count(range), 2);
        f.selected[RATING].remove("4");
        assert!(!range_selected(&f.selected[RATING], range));
        assert!(!f.accepts("a") && f.accepts("c"));
        f.toggle_minimum(range);
        f.toggle_minimum(range);
        assert!(f.active() && !f.accepts("b"));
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
    fn closing_the_sidebar_only_keeps_a_scan_needed_by_an_active_filter() {
        let mut f = PhotoFilters::default();
        let start = |f: &mut PhotoFilters| {
            let token = super::Arc::new(());
            let worker = super::Arc::downgrade(&token);
            f.scan = Some((token, super::Task::ready(())));
            worker
        };
        let previous = start(&mut f);
        let current = start(&mut f);
        assert_eq!(previous.strong_count(), 0);
        f.selected[RATING].insert("4".into());
        f.collapse();
        assert_eq!(current.strong_count(), 1);
        f.disable();
        assert_eq!(current.strong_count(), 0);
        let idle = start(&mut f);
        f.collapse();
        assert_eq!(idle.strong_count(), 0);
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
        let sidecars = super::sidecars(&[entry("Photo.NEF"), entry("photo.xmp")]);
        for (name, changes) in [("Photo.NEF", true), ("Photo.jpg", false)] {
            let file = entry(name);
            let before = stamp(&file, &Default::default());
            let after = stamp(&file, &sidecars);
            assert_eq!(before != after, changes);
        }
    }

    #[test]
    fn only_one_raw_and_optional_jpeg_and_acr_can_use_an_xmp() {
        let raw = entry("a.b.NEF");
        let check = |names: &[&str]| {
            let files: Vec<_> = names.iter().map(|n| entry(n)).collect();
            stamp(&raw, &super::sidecars(&files)).sidecar.map(|(_, jpeg)| jpeg)
        };
        assert_eq!(check(&["a.b.NEF", "A.b.XMP", "a.b.acr"]), Some(false));
        assert_eq!(check(&["a.b.NEF", "a.b.xmp", "a.b.jpg"]), Some(true));
        for other in ["a.b.cr3", "a.b.tif", "A.B.XMP", "a.b.jpeg"] {
            assert_eq!(check(&["a.b.NEF", "a.b.xmp", "a.b.jpg", other]), None);
        }
    }

    #[test]
    fn saving_a_sidecar_keeps_filtered_selection_without_showing_stale_stars() {
        for sidecar in [None, Some(((100, 10), false)), Some(((101, 11), true))] {
            let mut f = PhotoFilters::default();
            f.selected[RATING].insert("5".into());
            for name in ["a.NEF", "a.jpg", "b.NEF"] { insert(&mut f, name, "Nikon", "5"); }
            insert(&mut f, "c.NEF", "Nikon", "2");
            f.rows.get_mut("a.NEF").unwrap().0.sidecar = Some(((100, 10), false));
            f.invalidate_photos(Some(&[("A.xmp".into(), None), ("c.xmp".into(), None)]));
            let next = Stamp { photo: (123, 1000), sidecar };
            f.keep_pending(&[(0, "a.NEF".into(), next), (3, "c.NEF".into(), next)]);
            assert!(f.accepts("a.NEF") && f.accepts("b.NEF"));
            assert!(!f.accepts("c.NEF"));
            assert_eq!(f.photo_badge("a.NEF"), None);
            assert_eq!(f.photo_badge("a.jpg"), Some((5, false)));
            f.rechecking.remove("a.NEF");
            insert(&mut f, "a.NEF", "Nikon", "3");
            assert!(!f.accepts("a.NEF"));
        }
    }


    #[test]
    fn an_xmp_event_evicts_only_its_raw_even_with_an_unchanged_stamp() {
        let mut f = PhotoFilters::default();
        for name in ["a.b.NEF", "a.b.jpg", "other.NEF"] { insert(&mut f, name, "Nikon", "3"); }
        f.invalidate_photos(Some(&[("A.b.XMP".into(), Some(entry("A.b.XMP")))]));
        assert!(!f.rows.contains_key("a.b.NEF"));
        assert!(f.rows.contains_key("a.b.jpg") && f.rows.contains_key("other.NEF"));
    }

    #[test]
    fn exported_rating_changes_without_a_new_stamp() {
        let mut f = PhotoFilters::default();
        for name in ["Ä.b.JPG", "Ä.b.NEF", "other.tif"] { insert(&mut f, name, "Nikon", "3"); }
        f.invalidate_photos(Some(&[("ä.B.jpg".into(), Some(entry("Ä.b.JPG")))]));
        assert_eq!(f.photo_badge("Ä.b.JPG"), None);
        assert_eq!(f.rows.len(), 2);
        f.invalidate_photos(Some(&[("other.tif".into(), None), ("unrelated.txt".into(), None)]));
        assert_eq!(f.photo_badge("Ä.b.NEF"), Some((3, false)));
        assert_eq!(f.rows.len(), 1);
    }

    #[test]
    fn a_refresh_drops_old_badges_and_pending_work_but_keeps_checked_stars() {
        let mut f = PhotoFilters::default();
        insert(&mut f, "a.jpg", "Nikon", "3");
        f.selected[RATING].insert("5".into());
        f.recount(&[entry("a.jpg")], &Filter::default());
        let token = super::Arc::new(());
        let worker = super::Arc::downgrade(&token);
        f.scan = Some((token, super::Task::ready(())));
        f.invalidate_photos(None);
        assert_eq!(worker.strong_count(), 0);
        assert_eq!(f.photo_badge("a.jpg"), None);
        assert_eq!(f.counts[RATING]["5"], 0);
        assert!(!f.counts[RATING].contains_key("3"));
        insert(&mut f, "a.jpg", "Nikon", "5");
        f.recount(&[entry("a.jpg")], &Filter::default());
        assert!(f.active() && f.accepts("a.jpg"));
        assert_eq!(f.counts[RATING]["5"], 1);
        assert_eq!(f.photo_badge("a.jpg"), Some((5, false)));
    }

    #[test]
    fn refresh_keeps_only_unchanged_matches_until_their_new_rating_arrives() {
        let mut f = PhotoFilters::default();
        f.selected[RATING].insert("5".into());
        for name in ["same.jpg", "changed.jpg", "gone.jpg"] { insert(&mut f, name, "Nikon", "5"); }
        insert(&mut f, "other.jpg", "Nikon", "3");
        f.invalidate_photos(None);
        let key = stamp(&entry("same.jpg"), &Default::default());
        let changed = Stamp { photo: (124, 1000), ..key };
        f.keep_pending(&[(0, "same.jpg".into(), key), (1, "changed.jpg".into(), changed), (2, "other.jpg".into(), key)]);
        assert!(f.accepts("same.jpg"));
        assert_eq!(f.photo_badge("same.jpg"), None);
        for name in ["gone.jpg", "changed.jpg", "other.jpg"] { assert!(!f.accepts(name)); }
        insert(&mut f, "same.jpg", "Nikon", "3");
        assert!(!f.accepts("same.jpg"));
        f.toggle_minimum(&STARS[3..]);
        assert!(f.rechecking.is_empty());
    }

    #[test]
    fn badges_follow_the_cached_row_and_disappear_when_disabled() {
        let mut f = PhotoFilters::default();
        assert_eq!(f.photo_badge("raw.nef"), None);
        for (rating, edit, want) in [
            ("0", "0", None), ("", "", None), ("6", "", None), ("-1", "", Some((-1, false))),
            ("4", "0", Some((4, false))), ("", "1", Some((0, true))), ("5", "1", Some((5, true))),
        ] {
            insert(&mut f, "raw.nef", "Nikon", rating);
            f.rows.get_mut("raw.nef").unwrap().1[super::EDIT] = edit.into();
            assert_eq!(f.photo_badge("raw.nef"), want);
        }
        f.invalidate_photos(Some(&[("raw.xmp".into(), None)]));
        assert_eq!(f.photo_badge("raw.nef"), None);
        insert(&mut f, "raw.nef", "Nikon", "2");
        f.disable();
        assert_eq!(f.photo_badge("raw.nef"), None);
    }

    #[test]
    fn xmp_labels_combine_with_stars_and_adjustments() {
        let mut f = PhotoFilters::default();
        for (name, label, stars, edit) in [
            ("a", "Red", "4", "1"), ("b", "选择", "4", "1"),
            ("c", "Red", "3", "1"), ("d", "Red", "4", "0"), ("e", "", "4", "1"),
        ] {
            insert(&mut f, name, "Canon", stars);
            let row = &mut f.rows.get_mut(name).unwrap().1;
            row[super::LABEL] = label.into();
            row[super::EDIT] = edit.into();
        }
        f.selected[super::LABEL].extend(["Red".into(), "选择".into()]);
        f.selected[RATING].insert("4".into());
        f.selected[super::EDIT].insert("1".into());
        assert!(f.accepts("a") && f.accepts("b"));
        assert!(!f.accepts("c") && !f.accepts("d") && !f.accepts("e"));
    }

    #[test]
    fn missing_settings_are_not_an_explicit_negative() {
        let mut f = PhotoFilters::default();
        for (name, value) in [("yes", "1"), ("no", "0"), ("unknown", "")] {
            insert(&mut f, name, "Nikon", "3");
            f.rows.get_mut(name).unwrap().1[super::EDIT] = value.into();
        }
        f.selected[super::EDIT].insert("0".into());
        assert!(f.accepts("no") && !f.accepts("unknown") && !f.accepts("yes"));
    }
}
