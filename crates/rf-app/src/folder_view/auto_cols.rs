//! Details columns that are as wide as what they show.
//!
//! WHY (the header of a list some 900 px wide looked uneven): every column had one width whatever stood in it, 150 px for a
//! date, 150 for the type, 130 for the tags, 100 for the size. So "Tür" was followed by a hole before the right-aligned size, the tag
//! column was a stretch of nothing in a folder without a tagged file, and the name, the one column that never has enough room, was
//! squeezed to pay for it.
//!
//! WHAT IS DONE. A column that nobody has dragged is AUTOMATIC: its width is its widest text in this listing (measured with the font
//! and size the list really uses), never less than its heading needs, plus the same air towards the next column for every column.
//! What the name column gets is everything that is left. And the tag column is shown only in a folder that has a tagged item, the
//! way the Git column is shown only inside a repository.
//!
//! WHICH COLUMN IS AUTOMATIC: one whose stored width is still the stock one ([`STOCK_W`], `ColumnPrefs::default()`'s). Dragging a
//! column's edge stores a width for THAT column alone and it stays that wide; a double click on the edge gives it back (the stock
//! width is stored again). No new setting and no new text: a settings file from an older version reads as "all automatic" unless
//! its owner had dragged something.
//!
//! WHAT IT COSTS: nothing per frame beyond comparing a key. The widths are measured again when the listing, the language, the date
//! or size style, the font or the repository's status changes. Dates and sizes are measured from the widest forms their formatters
//! can give, not from the entries; the type column looks at the extensions of at most [`SCAN`] entries; the tag column asks the tag
//! store for this folder's own items, and the Git column asks the status which states this folder's items have.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::*;
use rf_core::format;
use rf_ui::tokens::icon;

use super::FolderView;
use crate::icons;
use crate::t;

/// The width of a column until somebody drags it: modified, created, type, size, tags, git, sync, in the order of
/// `FolderView::col_widths`. They are `ColumnPrefs::default()`'s (a test holds the two together).
pub(super) const STOCK_W: [f32; 7] = [150., 150., 150., 100., 130., 120., 150.];
/// Minimum automatic widths for the columns shown in the Explorer look's Details layout.
const EXPLORER_MIN: [f32; 4] = [168., 168., 132., 90.];
/// The icons the sync column has room for: the state, and OneDrive's marks for a shared item and a shortcut. Always for all three,
/// because the marks come in after the rows are drawn and the column would grow under the pointer (issue 2198).
const SYNC_ICONS: f32 = 3.;

/// A cell's and a heading's own padding (`px_2` on both sides).
const PAD: f32 = 16.;
/// The air between a column's widest text and the next column. With the two paddings that meet there, 30 px from text to text.
const AIR: f32 = 14.;
/// A heading's sort arrow with its gap.
const ARROW: f32 = 16.;
const NARROWEST: f32 = 56.;
const WIDEST: f32 = 300.;
/// How many entries the type column looks at. Past that a rarer, longer type may be cut with an ellipsis; a folder that large is
/// not asked for one more pass over all of it.
const SCAN: usize = 20_000;
/// How many different extensions are measured one by one.
const KINDS: usize = 48;

/// The width of an automatic column: for its widest text and for its heading, whichever needs more. `air`: the room towards the
/// next column (none for a right-aligned column, whose text ends at the column's end). Pure.
pub(super) fn fit(content: f32, heading: f32, air: f32) -> f32 {
    ((content + air).max(heading + ARROW) + PAD).ceil().clamp(NARROWEST, WIDEST)
}

/// The width of the sync column: for its icons or for its heading, whichever needs more. The heading decides in most languages, so
/// what stands around it is counted as the header draws it: the padding (`px_2`) and the gap (`gap_1`) grow with the text size, and
/// the arrow has a `number` beside it once more than one column sorts (issue 2198). Pure.
fn fit_sync(heading: f32, number: f32, rem: f32) -> f32 {
    let icons = SYNC_ICONS * f32::from(icon::SM) + (SYNC_ICONS - 1.) * rem * 0.375;
    let sorted = heading + rem * 0.25 + f32::from(icon::XS) + number;
    ((icons + AIR).max(sorted) + rem).ceil().clamp(NARROWEST, WIDEST)
}

/// Whether the column at `ix` (of `FolderView::col_widths`) is automatic, from its stored width. Pure.
pub(super) fn automatic(ix: usize, stored: f32) -> bool {
    ix < STOCK_W.len() && stored == STOCK_W[ix]
}

/// The width to store for a column the user dragged to `width`: never the stock width itself, which means "automatic". Pure.
pub(super) fn kept(ix: usize, width: f32) -> u16 {
    let w = width.round();
    (if automatic(ix, w) { w + 1. } else { w }) as u16
}

/// What this listing's automatic columns measure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct AutoCols {
    /// The measured width per column (`None`: not measured, the stored width holds).
    pub w: [Option<f32>; 7],
    /// Some item of this folder has a tag: the tag column has something to show.
    pub tags_any: bool,
}

impl AutoCols {
    /// The stored widths with every automatic column at its measured width. Pure.
    pub(super) fn apply(&self, mut stored: [f32; 13]) -> [f32; 13] {
        for ix in 0..STOCK_W.len() {
            if let (true, Some(w)) = (automatic(ix, stored[ix]), self.w[ix]) {
                stored[ix] = w;
            }
        }
        stored
    }
}

/// The kinds of items a listing has, as far as the type column's width goes.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Kinds {
    pub dir: bool,
    /// The first [`KINDS`] different extensions ("" for a file without one).
    pub exts: Vec<Arc<str>>,
    /// The longest extension among those that came after: measured too, as the likeliest to be wider than the rest.
    pub longest_more: Option<Arc<str>>,
}

/// Looks at (is a folder, extension) of the entries. Pure.
pub(super) fn kinds<'a>(entries: impl Iterator<Item = (bool, &'a Arc<str>)>) -> Kinds {
    let mut k = Kinds::default();
    let mut seen: HashSet<&str> = HashSet::new();
    for (dir, ext) in entries {
        if dir {
            k.dir = true;
        } else if seen.contains(&**ext) {
        } else if seen.len() < KINDS {
            seen.insert(ext);
            k.exts.push(ext.clone());
        } else if k.longest_more.as_ref().is_none_or(|l| ext.chars().count() > l.chars().count()) {
            k.longest_more = Some(ext.clone());
        }
    }
    k
}

/// Fixed timestamp well in the past (2024-12-28 22:58:00 UTC) for the date probe in [`Key`] and the full-date sample.
/// Keeping it constant lets [`format::datetime`] hit its per-second cache on every frame instead of formatting a fresh
/// timestamp and evicting cached row dates, and stops [`Key`] from invalidating every minute when the clock ticks.
const PROBE_TIME_MS: i64 = 1_735_426_680_000;
const DAY: i64 = 86_400_000;

/// What the measurement depends on: it is done again when this changes.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Key {
    listing: u64,
    /// A fixed past date and a size as they are written now: they catch regional format, language and size-style changes.
    probes: [String; 2],
    /// The chosen date style: a past date reads the same in `Application` (relative) and `System` (local), so the style
    /// itself sits in the key for switching between them to measure again.
    date_format: crate::settings::DatePref,
    /// The interface language (a translated text's address: another language is another table).
    language: usize,
    explorer_look: bool,
    /// The one unit of the size column, when it has one (issue 5810).
    size_step: Option<usize>,
    /// "Calculate size" can stand in the size column.
    calc_link: bool,
    /// The repository's status (its address: a refreshed status is another one), 0 outside a repository.
    git: usize,
    font: SharedString,
    rem: u32,
    /// This folder's tagged items: how many and which tags (the tag store has no change counter).
    tags: (usize, u64),
}

/// The date and size probe texts held in [`Key`]. Pure (reads the current formatter settings).
fn probes() -> [String; 2] {
    [format::datetime(PROBE_TIME_MS), format::size(1023)]
}

/// The tagged items in `dir` when the tag column is enabled, skipping path normalization and the tree lookup when no items
/// are tagged. Pure.
fn folder_tagged<'a>(store: &'a rf_core::tags::TagStore, dir: Option<&std::path::Path>, tags_col: bool) -> Vec<&'a rf_core::tags::Tagged> {
    if !tags_col || store.items.is_empty() {
        return Vec::new();
    }
    match dir {
        Some(d) => store.tagged_in(d).collect(),
        None => Vec::new(),
    }
}

impl FolderView {
    /// Measures the automatic columns when something they depend on changed (see the module's text). Called at the start of a frame
    /// that draws the details list.
    pub(super) fn refresh_auto_cols(&mut self, window: &Window, cx: &App) {
        let prefs = cx.global::<crate::settings::Settings>();
        let explorer_look = prefs.windows_file_explorer_theme;
        let date_format = prefs.date_format;
        let style = window.text_style();
        let rem = f32::from(window.rem_size());
        let dir = if self.is_search() { None } else { self.location().path() };
        let store = &cx.global::<crate::tags::Tags>().0;
        let tagged = folder_tagged(store, dir, self.col_prefs(cx).tags);
        let tags_sig = tagged.iter().fold(0u64, |h, t| t.tags.iter().fold(h.rotate_left(7) ^ 0x9E37, |h, id| h.wrapping_mul(31).wrapping_add(u64::from(*id))));
        let key = Key {
            listing: self.entries_gen,
            probes: probes(),
            date_format,
            language: t!("Boyut").as_ptr() as usize,
            explorer_look,
            size_step: prefs.size_column_unit.step(),
            calc_link: !self.folder_sizes_here(cx),
            git: self.git.as_ref().map_or(0, |g| Arc::as_ptr(g) as usize),
            font: style.font_family.clone(),
            rem: rem.to_bits(),
            tags: (tagged.len(), tags_sig),
        };
        if self.auto_key.as_ref() == Some(&key) {
            return;
        }
        let (sm, xs) = (px(rem * 0.875), px(rem * 0.75));
        let font = style.font();
        let ts = window.text_system();
        let width = |s: &str, size: Pixels| -> f32 {
            if s.is_empty() {
                return 0.;
            }
            let run = TextRun { len: s.len(), font: font.clone(), color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
            f32::from(ts.layout_line(s, size, &[run], None).width)
        };
        let widest = |texts: &[String], size: Pixels| texts.iter().map(|s| width(s, size)).fold(0., f32::max);
        let heading = |label: &str| width(label, xs);

        // dates: the widest forms the formatter gives in the style that is set (a full date; the longest "… ago" forms)
        let now = chrono::Utc::now().timestamp_millis();
        let dates: Vec<String> = [PROBE_TIME_MS, now - 59 * 60_000, now - 23 * 3_600_000, now - 6 * DAY].into_iter().map(format::datetime).collect();
        let date_w = widest(&dates, sm);
        // sizes: four digits, three with a unit, a decimal point; and the "calculate" link of a folder, which is drawn smaller
        let sizes: Vec<String> = match key.size_step {
            None => [1023, 1023 << 10, 104_752_742, 10_726_932_152, 1023 << 30].iter().map(|b| format::size(*b)).collect(),
            // in one unit the biggest size is the widest; a folder's is not known yet, so there is room for one of 100 GB
            Some(_) => {
                let most = self.entries.iter().map(|e| if e.is_dir() { 100 << 30 } else { e.size }).max().unwrap_or(0);
                vec![format::size_in_step(most, key.size_step)]
            }
        };
        let size_w = widest(&sizes, sm).max(if key.calc_link { width(t!("Boyutu hesapla"), xs) } else { 0. });
        // types: what this listing has
        let k = kinds(self.entries.iter().take(SCAN).map(|e| (e.is_dir(), &e.ext)));
        let mut types: Vec<String> = k.exts.iter().chain(k.longest_more.iter()).map(|ext| icons::type_label_of(false, ext)).collect();
        if k.dir {
            types.push(icons::type_label_of(true, ""));
        }
        let parts: std::collections::BTreeSet<&str> = self.entries.iter().take(SCAN).filter_map(|e| icons::part_of_archive(e)).collect();
        types.extend(parts.into_iter().map(icons::part_label));
        let type_w = widest(&types, sm);
        // tags: the dots (8 px and a gap each) and the first tag's name
        let tag_w = tagged
            .iter()
            .map(|t| {
                let name = t.tags.first().and_then(|id| store.def(*id)).map(|d| width(&crate::i18n::td(&d.name), sm)).unwrap_or(0.);
                t.tags.len() as f32 * 12. + name
            })
            .fold(0., f32::max);
        // git: the states this folder's items have now (a new state is a new status, and the column is measured again)
        let git_w = match (&self.git, dir) {
            (Some(g), Some(d)) => rf_win::git::states_in(g, d).into_iter().map(|s| width(super::git_label(s), sm)).fold(0., f32::max),
            _ => 0.,
        };
        let sort_number = ["1", "2", "3"].iter().map(|n| width(n, px(10.))).fold(0., f32::max);
        let tags_any = dir.is_none() || !tagged.is_empty();

        let fit_explorer = |width: f32, minimum: f32| if explorer_look { width.max(minimum) } else { width };
        self.auto_cols = AutoCols {
            w: [
                Some(fit_explorer(fit(date_w, heading(t!("Değiştirme tarihi")), AIR), EXPLORER_MIN[0])),
                Some(fit_explorer(fit(date_w, heading(t!("Oluşturma tarihi")), AIR), EXPLORER_MIN[1])),
                (!types.is_empty()).then(|| fit_explorer(fit(type_w, heading(t!("Tür")), AIR), EXPLORER_MIN[2])),
                Some(fit_explorer(fit(size_w, heading(t!("Boyut")), 0.), EXPLORER_MIN[3])),
                (!tagged.is_empty()).then(|| fit(tag_w, heading(t!("Dosya etiketi")), AIR)),
                (key.git != 0).then(|| fit(git_w, heading(t!("Git durumu")), AIR)),
                Some(fit_sync(heading(t!("Eşitleme durumu")), sort_number, rem)),
            ],
            // (a place that is not a folder, and a search, keep the column as it was: its items are not "this folder's")
            tags_any,
        };
        self.auto_key = Some(key);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{AIR, ARROW, AutoCols, KINDS, Key, Kinds, NARROWEST, PAD, PROBE_TIME_MS, STOCK_W, WIDEST, automatic, fit, fit_sync, folder_tagged, kept, kinds, probes};

    fn sample_key(date_format: crate::settings::DatePref) -> Key {
        Key {
            listing: 1,
            probes: probes(),
            date_format,
            language: 0,
            explorer_look: false,
            size_step: None,
            calc_link: false,
            git: 0,
            font: gpui::SharedString::from("Segoe UI"),
            rem: 16.0f32.to_bits(),
            tags: (0, 0),
        }
    }

    #[test]
    fn the_stock_widths_are_the_settings_defaults() {
        let d = crate::settings::ColumnPrefs::default();
        let stored: Vec<f32> = d.widths.iter().chain(d.extra_widths.iter()).map(|w| f32::from(*w)).collect();
        assert_eq!(stored, STOCK_W, "a column is automatic while its stored width is the default one: the two lists must agree");
    }

    #[test]
    fn a_column_is_as_wide_as_its_text_or_its_heading() {
        // a date of 105 px under a heading of 96: the text decides, with the air and the padding
        assert_eq!(fit(105., 96., AIR), 105. + AIR + PAD);
        // a type of 40 px ("Dosya") under a wide heading: the heading and its arrow decide
        assert_eq!(fit(40., 90., AIR), 90. + ARROW + PAD);
        // the right-aligned size has no air of its own
        assert_eq!(fit(62., 34., 0.), 62. + PAD);
        // nothing to show: the narrowest; a text beyond all reason: the widest
        assert_eq!(fit(0., 0., AIR), NARROWEST);
        assert_eq!(fit(900., 40., AIR), WIDEST);
        assert_eq!(fit(100.2, 0., AIR), (100.2f32 + AIR + PAD).ceil(), "whole pixels");
    }

    /// Issue 2198: at a larger text size, or with a second sort column, the heading was cut ("Sync sta…").
    #[test]
    fn the_sync_column_has_room_for_its_icons_and_its_sorted_heading() {
        // a short heading: three icons of 14 px and two gaps of 6 decide
        assert_eq!(fit_sync(20., 6., 16.), 54. + AIR + 16.);
        // the heading, a gap of 4, the arrow of 12 and the sort number
        assert_eq!(fit_sync(60., 6., 16.), 60. + 4. + 12. + 6. + 16.);
        // the largest text size: the padding is 20 and the gap 5
        assert_eq!(fit_sync(75., 6., 20.), 75. + 5. + 12. + 6. + 20.);
        assert_eq!(fit_sync(900., 6., 16.), WIDEST);
    }

    #[test]
    fn a_dragged_column_keeps_its_width_and_only_the_stock_width_is_automatic() {
        let auto = AutoCols { w: [Some(135.), Some(135.), Some(112.), Some(98.), Some(90.), Some(110.), Some(77.)], tags_any: true };
        let mut stored = [150., 150., 150., 100., 130., 120., 150., 240., 130., 140., 90., 106., 90.];
        assert_eq!(auto.apply(stored), [135., 135., 112., 98., 90., 110., 77., 240., 130., 140., 90., 106., 90.], "commit, file age and duration columns keep their stored widths");
        stored[2] = 220.; // the user widened the type column
        assert_eq!(auto.apply(stored)[2], 220.);
        assert_eq!(auto.apply(stored)[0], 135., "the others stay automatic");
        // nothing measured (no listing yet): the stored widths
        assert_eq!(AutoCols::default().apply(stored), stored);
    }

    #[test]
    fn a_drag_that_ends_on_the_stock_width_is_still_a_width_of_the_users() {
        assert_eq!(kept(0, 150.), 151);
        assert_eq!(kept(3, 99.6), 101, "rounded first: 100 is the size column's stock width");
        assert_eq!(kept(0, 180.4), 180);
        assert_eq!(kept(6, 150.), 151);
        assert_eq!(kept(7, 240.), 240, "the commit columns are never automatic");
        assert!(automatic(2, 150.) && !automatic(2, 151.) && automatic(6, 150.) && !automatic(9, 140.));
    }

    #[test]
    fn the_kinds_of_a_listing() {
        let e = |s: &str| -> Arc<str> { Arc::from(s) };
        let items = [(true, e("")), (false, e("rs")), (false, e("rs")), (false, e("")), (false, e("toml")), (true, e("d"))];
        let k = kinds(items.iter().map(|(d, x)| (*d, x)));
        assert!(k.dir);
        assert_eq!(k.exts.iter().map(|x| &**x).collect::<Vec<_>>(), ["rs", "", "toml"], "each once, a folder's own extension not counted");
        assert_eq!(k.longest_more, None);
        assert_eq!(kinds(std::iter::empty()), Kinds::default());
    }

    #[test]
    fn past_the_measured_extensions_the_longest_is_kept() {
        let many: Vec<(bool, Arc<str>)> = (0..KINDS + 3).map(|i| (false, Arc::from(format!("e{i}{}", if i == KINDS + 1 { "-long-one" } else { "" })))).collect();
        let k = kinds(many.iter().map(|(d, x)| (*d, x)));
        assert_eq!(k.exts.len(), KINDS);
        assert_eq!(k.longest_more.as_deref(), Some(&*format!("e{}-long-one", KINDS + 1)));
        assert!(!k.dir);
    }

    static DATE_STYLE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn the_date_probe_is_fixed_and_key_stays_stable() {
        let _guard = DATE_STYLE_LOCK.lock().unwrap();
        let p1 = probes();
        let p2 = probes();
        assert!(!p1[0].is_empty(), "the fixed probe formats as a real date, never blank");
        assert_eq!(p1, p2);
        // The probe comes from a fixed past timestamp, not the wall clock, so the key does not change as time advances.
        let k1 = sample_key(crate::settings::DatePref::Application);
        let k2 = sample_key(crate::settings::DatePref::Application);
        assert_eq!(k1, k2);
        assert!(PROBE_TIME_MS > 0 && PROBE_TIME_MS < 1_750_000_000_000);
    }

    #[test]
    fn switching_between_relative_and_system_date_styles_invalidates_the_key() {
        use crate::settings::DatePref;
        use rf_core::format::{self, DateStyle};

        let _guard = DATE_STYLE_LOCK.lock().unwrap();
        format::set_date_style(DateStyle::Local);
        let k_local = sample_key(DatePref::System);
        format::set_date_style(DateStyle::Relative);
        let k_relative = sample_key(DatePref::Application);
        // The fixed past probe reads the same in Local and Relative, so `date_format` in Key is what invalidates it.
        assert_eq!(k_local.probes[0], k_relative.probes[0]);
        assert_ne!(k_local, k_relative);

        format::set_date_style(DateStyle::Universal);
        let k_universal = sample_key(DatePref::Universal);
        assert_ne!(k_local, k_universal);
        assert_ne!(k_relative, k_universal);

        format::set_date_style(DateStyle::Relative);
    }

    #[test]
    fn empty_tag_store_skips_lookup_and_populated_store_returns_folder_items() {
        use std::path::{Path, PathBuf};
        use rf_core::tags::TagStore;

        let mut store = TagStore::default();
        assert!(store.items.is_empty());
        assert!(folder_tagged(&store, Some(Path::new("work")), true).is_empty());
        assert!(folder_tagged(&store, None, true).is_empty());

        store.toggle(&[PathBuf::from("work/a.txt"), PathBuf::from("work/sub/b.txt"), PathBuf::from("workshop/c.txt")], 1);
        let in_work = folder_tagged(&store, Some(Path::new("work")), true);
        assert_eq!(in_work.len(), 1);
        assert_eq!(in_work[0].path, PathBuf::from("work/a.txt"));
        assert!(folder_tagged(&store, Some(Path::new("work")), false).is_empty(), "hidden tag column skips lookup");
        assert!(folder_tagged(&store, None, true).is_empty());
    }
}
