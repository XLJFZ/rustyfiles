use super::*;
use std::collections::BTreeMap;

type Values = [String; 6];

#[derive(Default)]
pub(super) struct PhotoFilters {
    open: bool,
    scan: Option<Task<()>>,
    rows: HashMap<Arc<str>, Values>,
    counts: [BTreeMap<String, usize>; 6],
    selected: [HashSet<String>; 6],
    expanded: [bool; 6],
}

impl PhotoFilters {
    pub(super) fn active(&self) -> bool {
        self.selected.iter().any(|s| !s.is_empty())
    }

    pub(super) fn accepts(&self, name: &str) -> bool {
        self.rows.get(name).is_some_and(|row| {
            self.selected.iter().zip(row).all(|(s, value)| s.is_empty() || s.contains(value))
        })
    }
}

impl FolderView {
    pub(super) fn scan_photos(&mut self, cx: &mut Context<Self>) {
        if !self.photo_filters.open { return; }
        let Location::Path(dir) = self.location() else { return };
        let dir = dir.clone();
        let names: Vec<_> = self.entries.iter()
            .filter(|e| !e.is_dir() && !e.is_cloud_placeholder() && !e.link && !e.is_hidden() && !e.is_system()
                && (matches!(icons::category(e), Category::Image) || rf_convert::is_camera_raw(&e.ext)))
            .map(|e| e.name.clone()).collect();
        let executor = cx.background_executor().clone();
        let task = cx.background_spawn(async move {
            let mut rows = HashMap::new();
            let mut counts: [BTreeMap<String, usize>; 6] = Default::default();
            for name in names {
                #[cfg(not(windows))]
                let values: Values = Default::default();
                #[cfg(windows)]
                let values = photo_metadata::read(&dir.join(name.as_ref()));
                for (map, value) in counts.iter_mut().zip(&values) {
                    *map.entry(value.clone()).or_default() += 1;
                }
                rows.insert(name, values);
                // Give a cancelled scan a chance to stop between property handlers.
                if rows.len() % 16 == 0 { executor.timer(Duration::from_millis(1)).await; }
            }
            (rows, counts)
        });
        self.photo_filters.scan = Some(cx.spawn(async move |this, cx| {
            let (rows, counts) = task.await;
            let _ = this.update(cx, |v, cx| {
                let filters = &mut v.photo_filters;
                filters.rows = rows;
                filters.counts = counts;
                filters.scan = None;
                if filters.active() { v.rebuild_visible(); }
                cx.notify();
            });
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
            .on_click(cx.listener(|v, _, _, cx| {
                if v.photo_filters.open {
                    v.photo_filters = Default::default();
                    v.rebuild_visible();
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
                    v.rebuild_visible();
                    cx.notify();
                })));
        }
        if filters.scan.is_some() { return panel.child(t!("Okunuyor…")); }
        if filters.rows.is_empty() { return panel.child(t!("Eşleşen öğe yok")); }
        let mut id = 2;
        for (i, title) in [t!("Kamera / Drone"), t!("Lens"), t!("Diyafram"), t!("ISO"), t!("Enstantane"), t!("Derecelendirme")].into_iter().enumerate() {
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
    use super::PhotoFilters;

    #[test]
    fn either_camera_but_only_the_selected_rating() {
        let mut f = PhotoFilters::default();
        f.rows.insert("a".into(), ["Nikon", "", "", "", "", "4"].map(String::from));
        f.rows.insert("b".into(), ["DJI", "", "", "", "", "5"].map(String::from));
        f.selected[0].extend(["Nikon".into(), "DJI".into()]);
        assert!(f.accepts("a") && f.accepts("b"));
        f.selected[5].insert("5".into());
        assert!(!f.accepts("a") && f.accepts("b") && !f.accepts("missing"));
    }
}
