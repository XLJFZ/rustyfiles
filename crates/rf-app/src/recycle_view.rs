//! Recycle Bin page: list deleted items, restore, empty. All shell work off the UI thread.
//! The list sorts by any column (a click on its header; again for the other direction) and
//! filters by a text typed in the search box (name or original location).
//! "Kalıcı olarak sil" removes the selected items from the bin for good (Delete or Shift+Delete, the
//! menu, the button) after a confirmation of ours; the bin's own settings open as a small dialog
//! (`recycle_settings_view`). Right click opens our menu.

use crate::t;
use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use futures::{SinkExt, StreamExt};
use rf_ui::input::{InputEvent, InputState};
use rf_ui::scrollbar::Scrollbar;
use rf_ui::{Icon, IconName as L, tokens::icon};
use gpui::*;
use rf_core::format;
use rf_ui::{FluentBuilder as _, h_flex, v_flex};
use rf_win::recycle::RecycleItem;

use crate::actions::{CutItems, DeleteItems, DeletePermanently, ExtendFirst, ExtendLast, ExtendLeft, ExtendNext, ExtendPageDown, ExtendPageUp, ExtendPrev, ExtendRight, InvertSelection, PageDown, PageUp, SelectAll, SelectFirst, SelectLast, SelectLeft, SelectNext, SelectPrev, SelectRight};
use crate::fluent_menu::{self, Item, Menu, MenuIcon};
use crate::folder_view::GroupBy;
use crate::image_cache::ImageCache;
use crate::recycle_groups::{self, Groups, Line};
use crate::recycle_settings_view::{BinDialogEvent, BinSettingsDialog, Store};
use crate::recycle_text;
use crate::theme::{self, Palette};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Col {
    Name,
    Location,
    Deleted,
    Size,
}

const MIN_NAME_WIDTH: f32 = 120.;

struct ResizeColumn {
    column: Col,
    start_x: Pixels,
    width: f32,
    name_width: f32,
}

/// The state the command bar over the page is drawn from, read off the page in one go.
pub(crate) struct BinBar {
    /// A shown row is selected (the same rule the commands act by).
    pub has_sel: bool,
    pub busy: bool,
    /// The bin is still being read: the count so far is not all of it yet.
    pub loading: bool,
    /// The bin listed nothing.
    pub empty: bool,
    /// All the items the bin listed, and the rows the search lets through.
    pub count: usize,
    pub shown: usize,
    pub total: u64,
    /// What the last command did, and whether it is a problem.
    pub status: Option<(String, bool)>,
}

struct ResizeGhost;

impl Render for ResizeGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn name_cell(cell: Div, width: Option<f32>) -> Div {
    match width {
        Some(width) => cell.w(px(width)).flex_shrink_0(),
        None => cell.flex_1().min_w(px(MIN_NAME_WIDTH)),
    }
}

/// A selection box: where the press was and where the pointer is, in the list's content coordinates (scrolled with the rows), and the
/// selection it adds to.
struct Band {
    start: Point<Pixels>,
    cur: Point<Pixels>,
    base: HashSet<usize>,
}

pub struct RecycleView {
    /// Shared with the background task that puts the rows in order (the search box asks for it at every key, and a bin of 130,000
    /// items takes a moment to filter and sort: that must not hold the interface thread).
    items: Rows,
    /// The rows shown: indices into `items`, filtered and in sort order; in groups, those of the open groups one after another.
    order: Vec<usize>,
    /// What the list is grouped by, and the groups (empty while the bin is still being read: they come with the order).
    group: GroupBy,
    groups: Groups,
    /// Indices into `items`.
    selected: HashSet<usize>,
    /// The row a Shift+click counts from (the last row clicked plainly or with Ctrl).
    anchor: Option<usize>,
    /// The row the keyboard is on (issue 4440): the last row clicked or landed on by an arrow key. A Shift+arrow counts
    /// its step from here while the anchor stays where the run began.
    cursor: Option<usize>,
    /// A plain press on a row, while the button is held: the place in `order` it was on. Moving over other rows selects the run
    /// between (`rf_core::recycle_bin::sweep_selection`).
    sweep: Option<usize>,
    /// A plain press on a row that was already selected, while the button is held: that row and where the press was. Moving the
    /// pointer a few pixels drags the selection out of the bin (issue 1817); let go without that, the row alone is selected.
    drag_from: Option<(usize, Point<Pixels>)>,
    /// A selection box drawn from the list's empty space (issue 200), while the button is held.
    band: Option<Band>,
    /// Where the pointer reaches in the list while a box is drawn or rows are swept (`sweep`), and how far it is past the list's top
    /// (negative) or bottom edge, which scrolls the list (issue 8384: the drag ended at the edge, so a long bin could not be selected).
    band_at: Point<Pixels>,
    band_over: f32,
    /// The list is being scrolled under the drag (`band_scroll_step`).
    band_scrolling: bool,
    /// A row took the press now being handled (the list under it does not start a box then).
    row_hit: bool,
    scroll: UniformListScrollHandle,
    sort: (Col, bool),
    name_width: Option<f32>,
    location_width: f32,
    deleted_width: f32,
    size_width: f32,
    column_scroll: ScrollHandle,
    column_resize: Option<ResizeColumn>,
    /// The search box (made at the first draw: it needs the window).
    search: Option<Entity<InputState>>,
    _search_sub: Option<Subscription>,
    activity: Activity,
    incomplete: bool,
    sort_lock: Arc<futures::lock::Mutex<()>>,
    _task: Option<Task<()>>,
    /// Tells the reading of the bin that is still going to stop (a new `reload` replaces it).
    cancel: Option<Arc<AtomicBool>>,
    /// Counts the readings of the bin, so that what an older one sends is not taken for the newer one's.
    load_gen: u64,
    /// Rejects obsolete search results, including those waiting for the previous sort to finish.
    arrange_gen: Arc<AtomicU64>,
    /// The view takes the keyboard once, so Delete and Shift+Delete reach it (and not the folder list behind it).
    focus: FocusHandle,
    took_focus: bool,
    /// What the last command did, under the title; `true` = it is a problem.
    status: Option<(String, bool)>,
    /// The bin's settings dialog, while it is open.
    settings: Option<Entity<BinSettingsDialog>>,
    _settings_sub: Option<Subscription>,
    /// The shared cache of the shell's own icons: a row asks it for the picture of the item's stored copy.
    images: Entity<ImageCache>,
    _images_sub: Subscription,
    /// Watches on the bin's folders while this page lives, so that a bin emptied or filled from anywhere (the Dock's menu, the desktop
    /// icon, Explorer, another program) shows here at once (issue 3193).
    _bin_watches: Vec<rf_win::watch::DirWatch>,
    _bin_task: Option<Task<()>>,
}

/// The rows to show: those matching `query` (name or original location, case-insensitive), by
/// `col` (`desc` = the other way round; names break ties).
fn arrange(items: &Rows, query: &str, col: Col, desc: bool) -> Vec<usize> {
    let q = rf_core::entry::fold_case(query.trim());
    let mut v: Vec<usize> = (0..items.len()).filter(|&i| matches(&items[i], &q)).collect();
    v.sort_by(|&a, &b| {
        let (x, y) = (&items[a], &items[b]);
        let o = match col {
            Col::Name => std::cmp::Ordering::Equal,
            Col::Location => rf_core::sort::natural_cmp(&x.original_location, &y.original_location),
            Col::Deleted => x.deleted_ms.cmp(&y.deleted_ms),
            Col::Size => x.size.cmp(&y.size),
        }
        .then_with(|| rf_core::sort::natural_cmp(&x.name, &y.name));
        if desc { o.reverse() } else { o }
    });
    v
}

/// The rows of `order` in groups, see [`crate::folder_view::groups_of`].
fn arrange_groups(items: &Rows, order: &[usize], group: GroupBy) -> Vec<(String, Vec<usize>)> {
    if group == GroupBy::None {
        return Vec::new();
    }
    let entries: Vec<rf_core::Entry> = order
        .iter()
        .map(|&i| {
            let it = &items[i];
            let kind = if it.is_dir { rf_core::EntryKind::Dir } else { rf_core::EntryKind::File };
            rf_core::Entry::new(&it.name, kind, it.size, it.deleted_ms, 0, 0)
        })
        .collect();
    let mut groups = crate::folder_view::groups_of(&entries, group);
    for (_, rows) in &mut groups {
        rows.iter_mut().for_each(|at| *at = order[*at]);
    }
    groups
}

/// Where the bin's grouping is remembered, beside the folders' own layouts.
const BIN_LAYOUT: &str = "::recycle-bin";

/// Whether the search box's text `q` (already folded and trimmed) lets the row of `it` through.
fn matches(it: &RecycleItem, q: &str) -> bool {
    q.is_empty() || rf_core::entry::fold_case(&it.name).contains(q) || rf_core::entry::fold_case(&it.original_location).contains(q)
}

/// How many items the reading of the bin hands to the page at a time.
const BATCH: usize = 1000;

/// Up to this many rows are put in the chosen order as they arrive; a bigger bin is ordered once, when it has all been read
/// (sorting it again at every batch would hold the interface thread).
const SORT_AS_READ: usize = 5 * BATCH;

/// While the bin is being read the rows shown stand in the chosen column's order, not as the disk gave them (issue 5185: a
/// sorted bin that was read again after a delete lost its order until the reading was over). Not while an ordering is on its
/// way: that one counts on rows only being added at the end (`apply_order`). `true` = the rows moved.
fn order_as_read(items: &Rows, query: &str, sort: (Col, bool), arranging: bool, shown: &mut Vec<usize>) -> bool {
    if arranging || items.len() > SORT_AS_READ {
        return false;
    }
    *shown = arrange(items, query, sort.0, sort.1);
    true
}

#[derive(Default)]
struct Activity {
    loading: bool,
    busy: bool,
    arranging: bool,
}

impl Activity {
    fn begin_load(&mut self) {
        self.loading = true;
        self.arranging = false;
    }

    fn blocked(&self) -> bool {
        self.busy || self.arranging
    }
}

/// A search snapshot shares immutable batches with the list (issue 2113). Any batch can be short: each drive's bin is read by itself, and
/// ends with what is left over.
#[derive(Clone, Default)]
struct Rows {
    batches: Vec<Arc<[RecycleItem]>>,
    /// The row each batch begins at.
    starts: Vec<usize>,
    len: usize,
    total: u64,
}

impl Rows {
    fn push(&mut self, batch: Vec<RecycleItem>) {
        // (two batches that begin at one row could not be told apart)
        if batch.is_empty() {
            return;
        }
        self.starts.push(self.len);
        self.len += batch.len();
        self.total = batch.iter().fold(self.total, |sum, item| sum.saturating_add(item.size));
        self.batches.push(batch.into());
    }

    fn append_visible(&mut self, batch: Vec<RecycleItem>, query: &str, shown: &mut Vec<usize>) {
        let q = rf_core::entry::fold_case(query.trim());
        let from = self.len;
        self.push(batch);
        shown.extend((from..self.len).filter(|&i| matches(&self[i], &q)));
    }

    fn len(&self) -> usize { self.len }
    fn is_empty(&self) -> bool { self.len == 0 }

    /// The batch row `i` is in, and its place there.
    fn place(&self, i: usize) -> Option<(usize, usize)> {
        let at = self.starts.partition_point(|&start| start <= i).checked_sub(1)?;
        (i < self.len).then(|| (at, i - self.starts[at]))
    }

    fn get(&self, i: usize) -> Option<&RecycleItem> {
        let (batch, at) = self.place(i)?;
        self.batches[batch].get(at)
    }
}

impl std::ops::Index<usize> for Rows {
    type Output = RecycleItem;
    fn index(&self, i: usize) -> &Self::Output {
        self.get(i).expect("a row of the list")
    }
}

/// Batches appended since the snapshot already used this query. An older request may never publish its rows.
fn apply_order(current: u64, turn: u64, shown: &mut Vec<usize>, previous_len: usize, mut order: Vec<usize>) -> bool {
    if current != turn {
        return false;
    }
    order.extend_from_slice(&shown[previous_len..]);
    *shown = order;
    true
}

impl RecycleView {
    pub fn new(images: Entity<ImageCache>, cx: &mut Context<Self>) -> Self {
        // (an icon arrives later than the row: the page draws again when the cache has news)
        let _images_sub = cx.observe(&images, |_, _, cx| cx.notify());
        let mut this = Self {
            items: Rows::default(),
            order: Vec::new(),
            group: crate::layouts::get(std::path::Path::new(BIN_LAYOUT), cx).map(|l| GroupBy::from_index(l.group)).filter(|g| recycle_groups::KEYS.contains(g)).unwrap_or(GroupBy::None),
            groups: Groups::default(),
            selected: HashSet::new(),
            anchor: None,
            cursor: None,
            sweep: None,
            drag_from: None,
            band: None,
            band_at: Point::default(),
            band_over: 0.,
            band_scrolling: false,
            row_hit: false,
            scroll: UniformListScrollHandle::new(),
            // newest deleted first, as before
            sort: (Col::Deleted, true),
            name_width: None,
            location_width: 260.,
            deleted_width: 130.,
            size_width: 90.,
            column_scroll: ScrollHandle::new(),
            column_resize: None,
            search: None,
            _search_sub: None,
            activity: Activity::default(),
            incomplete: false,
            sort_lock: Arc::new(futures::lock::Mutex::new(())),
            _task: None,
            cancel: None,
            load_gen: 0,
            arrange_gen: Arc::new(AtomicU64::new(0)),
            focus: cx.focus_handle(),
            took_focus: false,
            status: None,
            settings: None,
            _settings_sub: None,
            images,
            _images_sub,
            _bin_watches: Vec::new(),
            _bin_task: None,
        };
        this.reload(cx);
        this.watch_bin(cx);
        this
    }

    /// Reads the bin again whenever its folders change (issue 3193: after the Recycle Bin was emptied from the Dock or the desktop
    /// icon, the page that was already open kept listing the old items; only our own buttons and a tab switch read the bin again, and
    /// the bin sends no notice we listen to). The folders are those the Dock and the desktop icon watch (`existing_bin_dirs`); a drive
    /// whose bin folder does not exist yet has nothing to show.
    fn watch_bin(&mut self, cx: &mut Context<Self>) {
        let (tx, mut pokes) = futures::channel::mpsc::unbounded::<()>();
        self._bin_task = Some(cx.spawn(async move |this, cx| {
            // (looking at the drives is not for the interface thread)
            let dirs = cx.background_spawn(async { rf_win::desktop::binwatch::existing_bin_dirs() }).await;
            let watches: Vec<rf_win::watch::DirWatch> = dirs
                .iter()
                .filter_map(|dir| {
                    let poke = tx.clone();
                    rf_win::watch::watch_dir(dir, std::time::Duration::from_millis(400), move || {
                        let _ = poke.unbounded_send(());
                    })
                    .map_err(|e| log::warn!("recycle bin: {} not watched: {e}", dir.display()))
                    .ok()
                })
                .collect();
            drop(tx);
            if this.update(cx, |v, _| v._bin_watches = watches).is_err() {
                return;
            }
            while pokes.next().await.is_some() {
                // (a command of this page reads the bin again itself when it is done)
                if this.update(cx, |v, cx| if !v.activity.busy { v.reload(cx) }).is_err() {
                    return;
                }
            }
        }));
    }

    /// Reads the bin again, off the UI thread and a batch at a time (issue 2113): the rows of what has been read so far are shown while the
    /// rest is still coming (the shell's own listing of a bin of 125,000 items took half an hour, and nothing was drawn until it
    /// was over). The order the rows are shown in is made off the UI thread too, once the reading is over.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.cancel.take() {
            old.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(Arc::clone(&cancel));
        self.load_gen += 1;
        let reading = self.load_gen;
        // (an ordering still on its way is for rows that are gone now)
        self.arrange_gen.fetch_add(1, Ordering::Relaxed);
        self.activity.begin_load();
        self.incomplete = false;
        self.items = Rows::default();
        self.order.clear();
        self.groups.set(Vec::new());
        self.selected.clear();
        self.reset_gesture();
        // Bound the queue when disk reads run ahead of painting. Closing the receiver releases a blocked send.
        let (mut tx, mut rx) = futures::channel::mpsc::channel(3);
        let work = cx.background_spawn(async move {
            rf_win::recycle::load_records(BATCH, &|| cancel.load(Ordering::Relaxed), &mut |batch| {
                if futures::executor::block_on(tx.send(batch)).is_err() {
                    cancel.store(true, Ordering::Relaxed);
                }
            })
        });
        // a read that takes this long says in the log where it stands: "Loading..." alone told nobody anything (issue 4962)
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(10)).await;
            let _ = this.update(cx, |v, _| {
                if v.load_gen == reading && v.activity.loading {
                    log::warn!("recycle bin: still reading after 10 s, {} items so far, at: {}", v.items.len(), rf_win::recycle::reading_now());
                }
            });
        })
        .detach();
        self._task = Some(cx.spawn(async move |this, cx| {
            while let Some(batch) = rx.next().await {
                if this.update(cx, |v, cx| {
                    if v.load_gen == reading {
                        v.push_batch(batch, cx);
                    }
                }).is_err() {
                    return;
                }
            }
            let result = work.await;
            let _ = this.update(cx, |v, cx| {
                if v.load_gen != reading {
                    return;
                }
                v.activity.loading = false;
                // A command may have started while the first rows were visible. Only its completion clears busy.
                let complete = match result {
                    Ok(report) => {
                        if report.skipped + report.errors > 0 {
                            log::warn!("recycle bin: {} invalid pairs, {} read errors", report.skipped, report.errors);
                        }
                        report.errors == 0
                    }
                    Err(e) => {
                        log::warn!("recycle bin: {e:#}");
                        false
                    }
                };
                if complete || !v.items.is_empty() {
                    crate::workspace::set_recycle_full(!v.items.is_empty(), cx);
                }
                v.incomplete = !complete;
                v.rearrange(false, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn reset_gesture(&mut self) {
        self.anchor = None;
        self.cursor = None;
        self.sweep = None;
        self.drag_from = None;
        self.band = None;
    }

    fn query(&self, cx: &App) -> String {
        self.search.as_ref().map(|s| s.read(cx).value().to_string()).unwrap_or_default()
    }

    fn push_batch(&mut self, batch: Vec<RecycleItem>, cx: &mut Context<Self>) {
        // (new rows have no group yet: the ordering at the end of the reading makes them all)
        self.ungroup();
        let query = self.query(cx);
        self.items.append_visible(batch, &query, &mut self.order);
        if order_as_read(&self.items, &query, self.sort, self.activity.arranging, &mut self.order) {
            // (places in the list mean other rows now)
            self.sweep = None;
            self.band = None;
        }
        cx.notify();
    }

    fn display_status(&self) -> Option<(String, bool)> {
        self.status.clone().or_else(|| self.incomplete.then(|| (t!("Geri Dönüşüm Kutusu'nun tamamı okunamadı").to_string(), true)))
    }

    // Issue 2113: re-filter the existing rows even during loading. Do not act on an old selection
    // while the query is changing. A final pass sorts the whole list after the last batch.
    fn rearrange(&mut self, typing: bool, cx: &mut Context<Self>) {
        let turn = self.arrange_gen.fetch_add(1, Ordering::Relaxed) + 1;
        self.activity.arranging = true;
        self.reset_gesture();
        if typing {
            self.order.clear();
            self.groups.set(Vec::new());
            self.selected.clear();
        }
        let previous_len = self.order.len();
        let items = self.items.clone();
        let (query, sort, group) = (self.query(cx), self.sort, self.group);
        let newest = Arc::clone(&self.arrange_gen);
        let lock = Arc::clone(&self.sort_lock);
        cx.spawn(async move |this, cx| {
            if typing {
                cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
            }
            if newest.load(Ordering::Relaxed) != turn {
                return;
            }
            let order = cx.background_spawn(async move {
                // At most one full sort per view. Waiting requests check their generation again.
                let _guard = lock.lock().await;
                (newest.load(Ordering::Relaxed) == turn).then(|| {
                    let order = arrange(&items, &query, sort.0, sort.1);
                    let groups = arrange_groups(&items, &order, group);
                    (order, groups)
                })
            }).await;
            let Some((order, groups)) = order else { return };
            let _ = this.update(cx, |v, cx| {
                let arranged = order.len();
                if apply_order(v.arrange_gen.load(Ordering::Relaxed), turn, &mut v.order, previous_len, order) {
                    // (rows that arrived meanwhile are in none of these groups)
                    if v.order.len() == arranged && !groups.is_empty() {
                        v.groups.set(groups);
                        v.show_groups();
                    } else {
                        v.groups.set(Vec::new());
                    }
                    v.activity.arranging = false;
                    v.reset_gesture();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The rows of the open groups become the rows shown. What a folded group hides leaves the selection: a command never touches a
    /// row that is not seen.
    fn show_groups(&mut self) {
        self.order = self.groups.shown();
        let shown: HashSet<usize> = self.order.iter().copied().collect();
        self.selected.retain(|i| shown.contains(i));
    }

    /// A plain list again, with the rows the folded groups had hidden, until the next ordering.
    fn ungroup(&mut self) {
        if self.groups.on() {
            self.order = self.groups.dissolve();
        }
    }

    /// How many items the search lets through, in folded groups too.
    fn matching(&self) -> usize {
        if self.groups.on() { self.groups.count() } else { self.order.len() }
    }

    /// Groups the list, or takes the groups away; remembered as a folder's grouping is.
    fn set_group(&mut self, group: GroupBy, cx: &mut Context<Self>) {
        if self.group == group {
            return;
        }
        self.group = group;
        self.ungroup();
        self.groups.reset();
        let layout = crate::layouts::FolderLayout {
            view: 0,
            sort: rf_core::SortKey::Name,
            desc: false,
            dirs_first: true,
            files_first: false,
            row_size: 1,
            grid_size: 2,
            group: group.index(),
            then: Default::default(),
            sort_property: None,
            group_property: None,
            photo_group_off: false,
            pinned: false,
        };
        crate::layouts::set(std::path::Path::new(BIN_LAYOUT), layout, cx);
        self.rearrange(false, cx);
        cx.notify();
    }

    fn fold_group(&mut self, n: usize, fold: bool, cx: &mut Context<Self>) {
        // (an ordering on its way counts on the rows staying as they are)
        if self.activity.blocked() {
            return;
        }
        self.groups.fold(n, fold);
        self.show_groups();
        cx.notify();
    }

    /// A click on a group's heading selects the group, and opens it when it is folded, as in a folder.
    fn select_group(&mut self, n: usize, cx: &mut Context<Self>) {
        if self.activity.blocked() {
            return;
        }
        self.groups.fold(n, false);
        self.show_groups();
        self.selected = self.groups.items(n).iter().copied().collect();
        self.anchor = self.groups.items(n).first().copied();
        self.cursor = self.groups.items(n).last().copied();
        cx.notify();
    }

    /// The choices of the "Group by" menu (the command bar's, the page's own header's and the right click's).
    fn group_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        recycle_groups::KEYS
            .into_iter()
            .map(|g| {
                let label = match g {
                    GroupBy::Type => t!("Tür"),
                    GroupBy::Modified => t!("Silinme tarihi"),
                    GroupBy::Size => t!("Boyut"),
                    _ => t!("Yok"),
                };
                let me = cx.entity().downgrade();
                Item::action(label, MenuIcon::None, move |_, cx| {
                    let _ = me.update(cx, |v, cx| v.set_group(g, cx));
                })
                .checked(self.group == g)
            })
            .collect()
    }

    pub(crate) fn group_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.group_items(cx);
        fluent_menu::show(Menu { quick: Vec::new(), items }, at, window, cx);
    }

    fn render_heading(&self, n: usize, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (label, count, folded) = self.groups.heading(n)?;
        Some(
            rf_ui::a11y::tree_item(h_flex().id(("rb-group", n)), crate::i18n::td(label), false, Some(!folded))
                .w_full()
                // (every line of the list has the same height)
                .h(theme::ROW_H)
                .px_2()
                .pt_2()
                .gap_2()
                .items_center()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.text_secondary)
                .cursor_pointer()
                .hover(|s| s.text_color(p.text))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.select_group(n, cx);
                }))
                .child(
                    rf_ui::a11y::toggle_button(div().id(("rb-fold", n)), crate::i18n::td(label), !folded)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.fold_group(n, !folded, cx);
                        }))
                        .child(Icon::new(if folded { L::ChevronRight } else { L::ChevronDown }).size(icon::XS)),
                )
                .child(crate::i18n::td(label))
                .child(div().text_color(p.text_tertiary).child(count.to_string()))
                .child(div().flex_1().h(px(1.)).bg(p.divider))
                .into_any_element(),
        )
    }

    /// The search box over the list, made at the first ask (it needs the window): by the page, or by the command bar over it, which is
    /// drawn before the page.
    pub(crate) fn search_box(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        match &self.search {
            Some(s) => s.clone(),
            None => {
                let s = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Kutuda ara")));
                self._search_sub = Some(cx.subscribe(&s, |this, _, ev: &InputEvent, cx| {
                    if let InputEvent::Change = ev {
                        this.rearrange(true, cx);
                        cx.notify();
                    }
                }));
                self.search = Some(s.clone());
                s
            }
        }
    }

    /// What the command bar over the page shows: while that bar is up the page keeps no header of its own (the bar carries the page's
    /// commands, its search box, its count and the last command's answer).
    pub(crate) fn bar(&self) -> BinBar {
        BinBar {
            has_sel: !self.selected.is_empty(),
            busy: self.activity.blocked(),
            loading: self.activity.loading,
            empty: self.items.is_empty(),
            count: self.items.len(),
            shown: self.matching(),
            total: self.items.total,
            status: self.display_status(),
        }
    }

    /// An arrow key on this page (issue 4440): the selection moves over the shown rows and the row it lands on is
    /// brought into view. The folder list behind the page has the same actions for its own rows; the page is asked
    /// first through `FolderView::bin_key_move` and through its own handlers below, whichever of the two has the
    /// keyboard.
    pub(crate) fn key_move(&mut self, delta: isize, extend: bool, cx: &mut Context<Self>) {
        if self.activity.blocked() {
            return;
        }
        if let Some((selected, anchor, cursor, place)) = rf_core::recycle_bin::key_selection(&self.order, &self.selected, self.anchor, self.cursor, delta, extend) {
            self.selected = selected;
            self.anchor = anchor;
            self.cursor = Some(cursor);
            self.scroll.scroll_to_item(self.groups.line_of(place), ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    /// The keyboard came to the list with Tab (issue 4440, as in a folder): the row it is on is brought into view and
    /// with nothing picked the first row is selected so the move of the keyboard can be seen.
    pub(crate) fn keyboard_entered(&mut self, cx: &mut Context<Self>) {
        if self.order.is_empty() {
            return;
        }
        let place = self.cursor.and_then(|row| self.order.iter().position(|r| *r == row)).or_else(|| self.anchor.and_then(|row| self.order.iter().position(|r| *r == row))).or_else(|| self.order.iter().position(|r| self.selected.contains(r)));
        let place = match place {
            Some(place) => place,
            None => {
                let row = self.order[0];
                self.selected = HashSet::from([row]);
                self.anchor = Some(row);
                self.cursor = Some(row);
                0
            }
        };
        self.scroll.scroll_to_item(self.groups.line_of(place), ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Ctrl+A on this page: every row that is shown (what the search box hides is left alone).
    pub(crate) fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.activity.blocked() {
            return;
        }
        self.selected = self.order.iter().copied().collect();
        cx.notify();
    }

    /// Invert selection on this page: every shown row that is not selected.
    pub(crate) fn invert_selection(&mut self, cx: &mut Context<Self>) {
        if self.activity.blocked() {
            return;
        }
        self.selected = rf_core::recycle_bin::inverted(&self.order, &self.selected);
        cx.notify();
    }

    /// A click on a column's header: sorts by it; again for the other direction (dates and
    /// sizes start with the newest / biggest).
    fn sort_by(&mut self, col: Col, cx: &mut Context<Self>) {
        self.sort = if self.sort.0 == col { (col, !self.sort.1) } else { (col, matches!(col, Col::Deleted | Col::Size)) };
        self.rearrange(false, cx);
        cx.notify();
    }

    /// `f` gives back the folders it restored: their pins come back too.
    fn run(&mut self, cx: &mut Context<Self>, f: impl FnOnce() -> anyhow::Result<Vec<std::path::PathBuf>> + Send + 'static) {
        self.activity.busy = true;
        let work = cx.background_spawn(async move {
            rf_win::shell::ensure_com();
            f()
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |v, cx| {
                match result {
                    Ok(folders) => crate::places::pins_return(cx, &folders),
                    Err(e) => {
                        log::warn!("recycle: {e:#}");
                        v.status = Some((e.to_string(), true));
                    }
                }
                v.activity.busy = false;
                v.reload(cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn restore_selected(&mut self, cx: &mut Context<Self>) {
        if self.activity.blocked() {
            return;
        }
        // (only rows that are shown: the same rule as the deletion's)
        let items: Vec<RecycleItem> = rf_core::recycle_bin::command_targets(&self.order, &self.selected).into_iter().filter_map(|i| self.items.get(i).cloned()).collect();
        if !items.is_empty() {
            self.status = None;
            self.run(cx, move || rf_win::recycle::restore(&items).map(|()| crate::places::back_from_bin(&items)));
        }
    }

    /// Drags the selected rows out of the bin, as File Explorer does (issue 1817): let go over a folder (ours or Explorer's), they are
    /// restored there under their own names. The bin is read again when the drag is over, and once more a moment later (a drop on one
    /// of our windows restores on the shell's thread after the drag has ended).
    fn drag_rows_out(&mut self, cx: &mut Context<Self>) {
        if self.activity.blocked() {
            return;
        }
        let keys: Vec<String> = rf_core::recycle_bin::command_targets(&self.order, &self.selected)
            .into_iter()
            .filter_map(|i| self.items.get(i))
            .map(|it| it.parsing_path.clone())
            .collect();
        if keys.is_empty() {
            return;
        }
        #[cfg(windows)]
        let ui_thread = unsafe {
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
            tid
        };
        #[cfg(not(windows))]
        let ui_thread = 0u32;
        self.activity.busy = true;
        cx.notify();
        rf_win::dnd::drag_asked();
        let (tx, rx) = futures::channel::oneshot::channel::<()>();
        rf_win::sta::run_drag(move |owner| {
            if let Err(e) = rf_win::recycle::drag_out(owner, ui_thread, &keys) {
                log::warn!("recycle bin: drag: {e:#}");
            }
            let _ = tx.send(());
        });
        cx.spawn(async move |this, cx| {
            let completed = rx.await.is_ok();
            let Ok(reading) = this.update(cx, |v, cx| {
                v.activity.busy = false;
                v.reload(cx);
                v.load_gen
            }) else { return };
            if completed {
                cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
                let _ = this.update(cx, |v, cx| {
                    if v.load_gen == reading && !v.activity.busy {
                        v.reload(cx);
                    }
                });
            }
        })
        .detach();
    }

    /// Ctrl+X: the selected items go to the clipboard to be pasted into another folder (`rf_win::recycle::cut`).
    fn cut_selected(&mut self, cx: &mut Context<Self>) {
        if self.activity.blocked() {
            return;
        }
        let items: Vec<RecycleItem> = rf_core::recycle_bin::command_targets(&self.order, &self.selected).into_iter().filter_map(|i| self.items.get(i).cloned()).collect();
        if items.is_empty() {
            return;
        }
        self.status = None;
        self.activity.busy = true;
        let (tx, rx) = futures::channel::oneshot::channel();
        rf_win::sta::run(move |_| {
            let _ = tx.send(rf_win::recycle::cut(&items));
        });
        cx.spawn(async move |this, cx| {
            let result = rx.await;
            let _ = this.update(cx, |v, cx| {
                v.activity.busy = false;
                if let Ok(Err(e)) = result {
                    v.status = Some((e.to_string(), true));
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    /// Asks with our own dialog (issue 870: Windows' own question and progress window froze, empty, over the glass), then empties.
    pub(crate) fn empty_bin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.items.is_empty() || self.activity.blocked() {
            return;
        }
        let me = cx.entity().downgrade();
        confirm_empty(window, cx, move |cx| {
            let _ = me.update(cx, |v, cx| {
                if v.activity.blocked() {
                    return;
                }
                // (issue 6976: busy only greys the buttons, so say what is happening until the report replaces it)
                v.status = Some((t!("Geri Dönüşüm Kutusu boşaltılıyor…").to_string(), false));
                v.activity.busy = true;
                // (asked already: no Windows dialog, no progress window; verify counts before/after off the UI thread, issue 5160)
                let work = cx.background_spawn(async move {
                    rf_win::shell::ensure_com();
                    rf_win::recycle::empty_verified(false)
                });
                let me = cx.entity().downgrade();
                cx.spawn(async move |_, cx| {
                    let report = work.await;
                    if !report.all_done() {
                        log::warn!("recycle empty: before {}, deleted {}, left {}, unknown {}, error {:?}", report.before, report.deleted, report.left, report.unknown, report.error);
                    }
                    let _ = me.update(cx, |v, cx| {
                        v.activity.busy = false;
                        v.status = recycle_text::empty_status(&report);
                        crate::undo::forget_emptied(cx);
                        v.reload(cx);
                    });
                })
                .detach();
                cx.notify();
            });
        });
    }

    /// Delete, Shift+Delete and Ctrl+D reach the page also while the search box has the keyboard (the box does not take the
    /// two last ones); typing there is not a command on the rows, so it is ignored then.
    fn delete_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // (the action is handled here either way, so that it does not travel on to the folder list behind the page)
        cx.stop_propagation();
        if self.search.as_ref().is_some_and(|s| s.read(cx).focus_handle(cx).is_focused(window)) {
            return;
        }
        self.delete_selected(window, cx);
    }

    /// "Kalıcı olarak sil": asks (our dialog: how many items, that it cannot be undone), then deletes exactly the selected, shown items.
    pub fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.activity.blocked() || self.settings.is_some() {
            return;
        }
        let rows = rf_core::recycle_bin::command_targets(&self.order, &self.selected);
        if rows.is_empty() {
            return;
        }
        let facts = rf_core::recycle_bin::delete_facts(rows.iter().map(|&i| (self.items[i].is_dir, self.items[i].size)));
        let name = (rows.len() == 1).then(|| self.items[rows[0]].name.clone());
        let keys: Vec<String> = rows.iter().map(|&i| self.items[i].parsing_path.clone()).collect();
        let reading = self.load_gen;
        let query = self.query(cx);
        let me = cx.entity().downgrade();
        crate::prompt::show(
            recycle_text::delete_title(),
            Some(recycle_text::delete_message(facts, name.as_deref())),
            None,
            vec![
                crate::prompt::Button::new(t!("Kalıcı olarak sil"), crate::prompt::Kind::Danger, move |_, _, cx| {
                    // Sorting the last batch may have completed while the prompt was open. The same
                    // query and listing still identify the confirmed paths, even in a different order.
                    me.update(cx, |v, cx| {
                        if v.activity.busy || v.load_gen != reading || v.query(cx) != query {
                            return Err(t!("Liste değişti. Öğeleri yeniden seçin.").to_string());
                        }
                        v.delete_now(keys.clone(), cx);
                        Ok(())
                    }).unwrap_or(Ok(()))
                }),
                crate::prompt::Button::cancel(),
            ],
            window,
            cx,
        );
    }

    /// The deletion itself, off the UI thread; the list is read again and the status line says what happened (counted from the
    /// bin's listing before and after, not from the shell's answer alone).
    fn delete_now(&mut self, keys: Vec<String>, cx: &mut Context<Self>) {
        self.activity.busy = true;
        // Issue 5976: the shell's engine shows no window here (issue 870), and tens of thousands of items take minutes: the page says
        // that it is at work, until the answer takes this line's place.
        self.status = Some((format!("{} {}", t!("Kalıcı olarak siliniyor:"), crate::i18n::items(keys.len())), false));
        let work = cx.background_spawn(async move { rf_win::recycle::delete_verified(&keys) });
        cx.spawn(async move |this, cx| {
            let report = work.await;
            if report.error.is_some() || report.collateral > 0 {
                log::warn!("recycle delete: requested {}, deleted {}, left {}, collateral {}, error {:?}", report.requested, report.deleted, report.left, report.collateral, report.error);
            }
            let _ = this.update(cx, |v, cx| {
                v.activity.busy = false;
                v.status = Some(recycle_text::delete_status(&report));
                crate::undo::forget_emptied(cx);
                v.reload(cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn settings_dialog(&self) -> Option<Entity<BinSettingsDialog>> {
        self.settings.clone()
    }

    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return;
        }
        let store: Store = std::sync::Arc::new(rf_win::recycle_settings::SystemBinSettings);
        let restore = window.focused(cx);
        let dlg = cx.new(|cx| BinSettingsDialog::new(store, window, cx));
        self._settings_sub = Some(cx.subscribe_in(&dlg, window, move |this, _, ev: &BinDialogEvent, window, cx| {
            let BinDialogEvent::Closed(saved) = ev;
            this.settings = None;
            this.status = match saved {
                Some(rf_core::recycle_bin::SaveOutcome::Saved { .. }) => Some((t!("Geri Dönüşüm Kutusu ayarları kaydedildi").to_string(), false)),
                Some(rf_core::recycle_bin::SaveOutcome::Unchanged) => Some((t!("Ayarlarda değişiklik yok").to_string(), false)),
                None => this.status.take(),
            };
            // A save can finish after another program opened a tab in front of this one.
            if this.focus.is_rendered(window) {
                window.focus(restore.as_ref().filter(|h| h.is_rendered(window)).unwrap_or(&this.focus), cx);
            }
            cx.notify();
        }));
        self.settings = Some(dlg);
        cx.notify();
    }

    /// Our menu: on a row, for the rows selected; on the background, the bin's own commands.
    fn context_menu(&mut self, row: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return;
        }
        if let Some(i) = row {
            if !self.selected.contains(&i) {
                self.selected.clear();
                self.selected.insert(i);
            }
            cx.notify();
        }
        let has_sel = !self.selected.is_empty() && !self.activity.blocked();
        let me = cx.entity().downgrade();
        let mut items = Vec::new();
        {
            let me = me.clone();
            items.push(
                Item::action(t!("Geri yükle"), MenuIcon::Lucide(L::Undo2), move |_, cx| {
                    let _ = me.update(cx, |v, cx| v.restore_selected(cx));
                })
                .enabled(has_sel),
            );
        }
        {
            let me = me.clone();
            items.push(
                Item::action(t!("Kes"), MenuIcon::Lucide(L::Scissors), move |_, cx| {
                    let _ = me.update(cx, |v, cx| v.cut_selected(cx));
                })
                .hint("Ctrl+X")
                .enabled(has_sel),
            );
        }
        {
            let me = me.clone();
            items.push(
                Item::action(t!("Kalıcı olarak sil"), MenuIcon::Lucide(L::TrashOff), move |window, cx| {
                    let _ = me.update(cx, |v, cx| v.delete_selected(window, cx));
                })
                .hint("Shift+Del")
                .enabled(has_sel),
            );
        }
        items.push(Item::Separator);
        items.push(Item::sub(t!("Gruplandır"), MenuIcon::Lucide(L::ListTree), self.group_items(cx)));
        items.push(Item::action(t!("Geri Dönüşüm Kutusu ayarları…"), MenuIcon::Lucide(L::Settings), move |window, cx| {
            let _ = me.update(cx, |v, cx| v.open_settings(window, cx));
        }));
        fluent_menu::show(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
    }
}

fn button(id: &'static str, icon: L, label: &'static str, enabled: bool, p: &Palette) -> Stateful<Div> {
    rf_ui::a11y::menu_button(h_flex().id(id), label, enabled)
        .h(px(30.))
        .px_3()
        .gap_2()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .bg(p.hover)
        .when(enabled, |d| d.hover(|s| s.bg(p.pressed)).cursor_pointer())
        .when(!enabled, |d| d.opacity(0.5))
        .child(Icon::new(icon).size(icon::SM))
        .child(label)
}

/// The kind of a row by its name, for the glyph drawn until the shell's own icon has arrived (or when it cannot be had): a folder only
/// for a real folder, otherwise the file's own kind (a zip is an archive, not a folder).
fn row_category(it: &RecycleItem) -> crate::icons::Category {
    if it.is_dir {
        return crate::icons::Category::Folder;
    }
    let ext = it.name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    crate::icons::category_for_ext(&ext)
}

fn row_icon(it: &RecycleItem) -> L {
    crate::icons::icon_for(row_category(it))
}

/// The shell's own icon for an item, asked of the shared cache for the item's stored copy in the bin (`$R...`, which keeps the
/// extension, so a zip gets the zip icon). `None` while it is being made, or when the item has no stored path.
fn bin_icon(images: &Entity<ImageCache>, it: &RecycleItem, cx: &mut Context<RecycleView>) -> Option<std::sync::Arc<RenderImage>> {
    let path = std::path::Path::new(&it.parsing_path);
    let (dir, name) = (path.parent()?, path.file_name()?.to_str()?);
    let kind = if it.is_dir { rf_core::EntryKind::Dir } else { rf_core::EntryKind::File };
    let entry = rf_core::Entry::new(name, kind, 0, 0, 0, 0);
    images.update(cx, |c, cx| c.icon(dir, &entry, cx))
}

/// The side of a row's picture or icon slot: a little larger than an icon, so that a deleted photo's thumbnail can be told (discussion
/// 1249: "a small thumbnail so they can see how the graphic looks before restoring"), and the same for every row, so the names line up.
const ROW_PICTURE: f32 = 24.;

/// A deleted picture's or video's own small thumbnail for its row, from its stored copy (`$R...`) through the shared cache; `None` for
/// other items, while it is being made, and with thumbnails switched off.
fn bin_thumb(images: &Entity<ImageCache>, it: &RecycleItem, cx: &mut Context<RecycleView>) -> Option<std::sync::Arc<RenderImage>> {
    use crate::icons::Category;
    if it.is_dir || !matches!(row_category(it), Category::Image | Category::Video) || !cx.global::<crate::settings::Settings>().show_thumbnails {
        return None;
    }
    let path = std::path::Path::new(&it.parsing_path);
    let (dir, name) = (path.parent()?, path.file_name()?.to_str()?);
    let entry = rf_core::Entry::new(name, rf_core::EntryKind::File, 0, 0, 0, 0);
    // (twice the slot: sharp on a high-DPI screen)
    images.update(cx, |c, cx| c.thumbnail(dir, &entry, (ROW_PICTURE * 2.) as u32, cx))
}

/// The picture of a deleted picture or video, under the pointer on its row (discussion 1235: a name alone does not tell which photo it
/// was). Made from the item's stored copy in the bin (`$R...`) by the shared cache; the tip draws again when the picture arrives.
struct BinPictureTip {
    images: Entity<ImageCache>,
    dir: std::path::PathBuf,
    entry: rf_core::Entry,
    name: SharedString,
}

/// The picture's longest side in the tip.
const TIP_PICTURE: u32 = 192;

impl Render for BinPictureTip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use rf_ui::tokens::{space, typography};
        let picture = self.images.update(cx, |c, cx| c.thumbnail(&self.dir, &self.entry, TIP_PICTURE, cx));
        typography::CAPTION.apply(rf_ui::tooltip::card(cx))
            .flex()
            .flex_col()
            .py(space::SM)
            .gap(space::XS)
            .max_w(px(TIP_PICTURE as f32) + space::SM.to_pixels(window.rem_size()) * 2.)
            .text_color(cx.global::<rf_ui::Theme>().text_secondary)
            .child(match picture {
                Some(im) => img(im).max_w(px(TIP_PICTURE as f32)).max_h(px(TIP_PICTURE as f32)).object_fit(ObjectFit::Contain).into_any_element(),
                None => div().size(px(TIP_PICTURE as f32 / 2.)).into_any_element(),
            })
            .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().child(self.name.clone()))
    }
}

/// The tip for a row, when its item is a picture or a video with a stored copy and thumbnails are on.
fn picture_tip(images: &Entity<ImageCache>, rows: &Rows, i: usize, cx: &App) -> Option<impl Fn(&mut Window, &mut App) -> AnyView + 'static> {
    use crate::icons::Category;
    let it = &rows[i];
    if it.is_dir || !matches!(row_category(it), Category::Image | Category::Video) || !cx.global::<crate::settings::Settings>().show_thumbnails {
        return None;
    }
    // The immutable batch keeps the right item through a sort. Build the cache key only on hover.
    let (batch, at) = rows.place(i)?;
    let batch = rows.batches[batch].clone();
    let images = images.clone();
    Some(move |_: &mut Window, cx: &mut App| -> AnyView {
        let item = &batch[at];
        let path = std::path::Path::new(&item.parsing_path);
        let (Some(dir), Some(file)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
            return cx.new(|_| gpui::EmptyView).into();
        };
        let entry = rf_core::Entry::new(file, rf_core::EntryKind::File, 0, 0, 0, 0);
        cx.new(|cx| {
            cx.observe(&images, |_, _, cx| cx.notify()).detach();
            BinPictureTip { images: images.clone(), dir: dir.to_path_buf(), entry, name: SharedString::from(&item.name) }
        })
        .into()
    })
}

impl RecycleView {
    /// The selection box of item `i` (issue 3096): ticked while it is selected and shown while the pointer is over its row.
    /// A press on it adds the item to the selection or takes it out. The bin has its own list so it never drew this box.
    fn selection_check(&self, i: usize, selected: bool, name: &str, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        rf_ui::a11y::checkbox(div().id(("rb-chk", i)), name.to_string(), selected)
            .size(px(16.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .border_1()
            .when(selected, |d| d.bg(p.accent).border_color(p.accent))
            .when(!selected, |d| d.bg(p.card_bg).border_color(p.text_tertiary).invisible().group_hover("rbrow", |s| s.visible()))
            .when(selected, |d| d.child(Icon::new(L::Check).size(px(11.)).text_color(p.accent_text)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.row_hit = true;
                    if !this.selected.remove(&i) {
                        this.selected.insert(i);
                    }
                    this.anchor = Some(i);
                    this.drag_from = None;
                    this.sweep = None;
                    cx.notify();
                }),
            )
            .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    /// Opens DirectLook on the one selected item's stored copy (`$R...`), or closes the DirectLook that is open. False when there was
    /// nothing to do (no single item, a folder, DirectLook switched off).
    fn look_selected(&mut self, cx: &mut Context<Self>) -> bool {
        use std::sync::atomic::Ordering;
        if !cx.global::<crate::settings::Settings>().directlook_enabled {
            return false;
        }
        if crate::folder_view::QUICK_LOOK_OPEN.load(Ordering::Relaxed) {
            crate::look::ipc::send(crate::look::ipc::Msg::Close, false);
            crate::folder_view::QUICK_LOOK_OPEN.store(false, Ordering::Relaxed);
            return true;
        }
        let mut sel = self.selected.iter().copied();
        let (Some(i), None) = (sel.next(), sel.next()) else { return false };
        let Some(it) = self.items.get(i).filter(|it| !it.is_dir && !it.parsing_path.is_empty()) else { return false };
        crate::archive_view::look_send(std::path::PathBuf::from(&it.parsing_path), it.size, false);
        crate::folder_view::QUICK_LOOK_OPEN.store(true, Ordering::Relaxed);
        true
    }

    /// Window position -> the list's content coordinates (the rows scroll under it).
    fn content_point(&self, pos: Point<Pixels>) -> Point<Pixels> {
        let st = self.scroll.0.borrow();
        let b = st.base_handle.bounds();
        let off = st.base_handle.offset();
        point(pos.x - b.origin.x - off.x, pos.y - b.origin.y - off.y)
    }

    fn band_moved(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.band.is_none() && self.sweep.is_none() {
            return;
        }
        if ev.pressed_button != Some(MouseButton::Left) {
            // the button came up where this view did not hear it
            self.band = None;
            self.sweep = None;
            cx.notify();
            return;
        }
        let area = self.scroll.0.borrow().base_handle.bounds();
        let (l, t) = (f32::from(area.origin.x), f32::from(area.origin.y));
        let (r, b) = (l + f32::from(area.size.width), t + f32::from(area.size.height));
        let ((x, y), over) = crate::folder_view::marquee_reach((f32::from(ev.position.x), f32::from(ev.position.y)), (l, t, r, b));
        self.band_at = point(px(x), px(y));
        self.band_over = over;
        self.update_drag(cx);
        if over != 0. && !self.band_scrolling {
            self.band_scrolling = true;
            const STEP: std::time::Duration = std::time::Duration::from_millis(16);
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(STEP).await;
                    if !this.update(cx, |v, cx| v.band_scroll_step(STEP.as_secs_f32(), cx)).unwrap_or(false) {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    /// One step of the scroll under a drag whose pointer is past the list's top or bottom edge, as in a folder
    /// (`FolderView::marquee_scroll_step`). `false`: it is over.
    fn band_scroll_step(&mut self, secs: f32, cx: &mut Context<Self>) -> bool {
        if (self.band.is_none() && self.sweep.is_none()) || self.band_over == 0. {
            self.band_scrolling = false;
            return false;
        }
        let base = self.scroll.0.borrow().base_handle.clone();
        let mut o = base.offset();
        let y = (o.y - px(crate::folder_view::marquee_scroll_speed(self.band_over) * secs)).clamp(-base.max_offset().y, px(0.));
        if y != o.y {
            o.y = y;
            base.set_offset(o);
            self.update_drag(cx);
        }
        true
    }

    /// The box or the sweep reaches to `band_at`: the rows under a box join the selection it started from, a sweep selects the run from
    /// the row of the press.
    fn update_drag(&mut self, cx: &mut Context<Self>) {
        let cur = self.content_point(self.band_at);
        if let Some(from) = self.sweep {
            let line = ((f32::from(cur.y) - f32::from(LIST_PAD)) / f32::from(theme::ROW_H)).max(0.) as usize;
            // (over a group's heading the run stays as it is)
            let row = if self.groups.on() { self.groups.row_at(line) } else { Some(line) };
            let Some(row) = row else { return };
            let now = rf_core::recycle_bin::sweep_selection(&self.order, from, row);
            if now != self.selected {
                self.selected = now;
                cx.notify();
            }
            return;
        }
        let Some(b) = self.band.as_mut() else { return };
        b.cur = cur;
        // (the rows start under the list's padding)
        let pad = f32::from(LIST_PAD);
        let (top, bottom, row_h) = (f32::from(b.start.y) - pad, f32::from(cur.y) - pad, f32::from(theme::ROW_H));
        let now = if self.groups.on() {
            b.base.iter().copied().chain(self.groups.band(top, bottom, row_h).into_iter().map(|place| self.order[place])).collect()
        } else {
            rf_core::recycle_bin::band_selection(&self.order, &b.base, top, bottom, row_h)
        };
        self.selected = now;
        cx.notify();
    }

    fn end_press(&mut self, cx: &mut Context<Self>) {
        self.sweep = None;
        // a press on a selected row that never became a drag: a plain click, the row alone
        if let Some((i, _)) = self.drag_from.take() {
            (self.selected, self.anchor) = rf_core::recycle_bin::click_selection(&self.order, &self.selected, self.anchor, i, false, false);
            self.cursor = Some(i);
            cx.notify();
        }
        if self.band.take().is_some() {
            cx.notify();
        }
    }

    fn render_band(&self, p: &Palette) -> Option<AnyElement> {
        let b = self.band.as_ref()?;
        let off = self.scroll.0.borrow().base_handle.offset();
        let (w, h) = ((b.start.x - b.cur.x).abs(), (b.start.y - b.cur.y).abs());
        if w < px(3.) && h < px(3.) {
            return None;
        }
        Some(
            div()
                .absolute()
                .left(b.start.x.min(b.cur.x) + off.x)
                .top(b.start.y.min(b.cur.y) + off.y)
                .w(w)
                .h(h)
                .bg(crate::theme::selection_box(p))
                .border_1()
                .border_color(p.selection_border)
                .into_any_element(),
        )
    }
}

/// The list's padding (`p_1p5`): the first row's top edge is this far under the list's.
const LIST_PAD: Pixels = px(6.);

impl Render for RecycleView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.row_hit = false;
        let p = Palette::for_window(window);
        let total: u64 = self.items.total;
        let has_sel = !self.selected.is_empty();
        let search = self.search_box(window, cx);
        let matching = self.matching();
        let filtered = matching != self.items.len();
        let checkboxes = cx.global::<crate::settings::Settings>().show_checkboxes;
        let (sort_col, sort_desc) = self.sort;
        let name_width = Rc::new(Cell::new(self.name_width.unwrap_or(MIN_NAME_WIDTH)));
        let measure_name = Rc::clone(&name_width);
        let col_head = |id: &'static str, label: &'static str, col: Col, width: Option<f32>, cx: &mut Context<Self>| {
            let name_width = Rc::clone(&name_width);
            let resize = crate::rtl::at_trailing_edge(div().id(("rb-column-resize", col as usize)), gpui::layout_rtl())
                .absolute()
                .top_0()
                .w(px(8.))
                .h_full()
                .flex()
                .justify_end()
                .cursor_col_resize()
                .child(div().w(px(1.)).h_full().bg(p.divider))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let name_width = name_width.get();
                    this.column_resize = Some(ResizeColumn { column: col, start_x: ev.position.x, width: width.unwrap_or(name_width), name_width });
                }))
                .on_drag(col, |_, _, _, cx| cx.new(|_| ResizeGhost));
            let label = rf_ui::a11y::toggle_button(h_flex().id(id), label, sort_col == col)
                .size_full()
                .pr(px(8.))
                .gap_1()
                .items_center()
                .when(col == Col::Size, |d| d.justify_end())
                .cursor_pointer()
                .hover(|s| s.text_color(p.text))
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
                .when(sort_col == col, |d| d.child(Icon::new(if sort_desc { L::ChevronDown } else { L::ChevronUp }).size(icon::XS)))
                .on_click(cx.listener(move |this, _, _, cx| this.sort_by(col, cx)));
            let cell = div().relative().h_full().child(label).child(resize);
            if col == Col::Name {
                name_cell(cell, width)
            } else {
                cell.w(px(width.unwrap_or_default())).flex_shrink_0()
            }
        };
        let columns = h_flex()
            .h(px(30.))
            .flex_shrink_0()
            .mx_1p5()
            .px_3()
            .gap_2()
            .items_center()
            .text_xs()
            .text_color(p.text_secondary)
            .border_b_1()
            .border_color(p.divider)
            .when(checkboxes, |d| d.child(div().w(px(16.)).flex_shrink_0()))
            .child(div().w(px(ROW_PICTURE)).flex_shrink_0())
            .child(col_head("rb-h-name", t!("Ad"), Col::Name, self.name_width, cx).child(
                canvas(move |bounds, _, _| measure_name.set(f32::from(bounds.size.width)), |_, _, _, _| {}).absolute().inset_0(),
            ))
            .child(col_head("rb-h-loc", t!("Özgün konum"), Col::Location, Some(self.location_width), cx))
            .child(col_head("rb-h-del", t!("Silinme tarihi"), Col::Deleted, Some(self.deleted_width), cx))
            .child(col_head("rb-h-size", t!("Boyut"), Col::Size, Some(self.size_width), cx));
        // (while the command bar over the page is up it carries these, and the page keeps nothing above its columns, so that a folder's
        // list and the bin's start at the same place)
        let header = (!cx.global::<crate::settings::Settings>().show_toolbar).then(|| h_flex()
            .px_4()
            .py_3()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(p.divider)
            .child(Icon::new(L::Trash).size(icon::LG).text_color(p.text_secondary))
            .child(
                v_flex()
                    .flex_1()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(t!("Geri Dönüşüm Kutusu")))
                    .child(div().text_xs().text_color(p.text_secondary).child(if self.activity.loading {
                        // (the bin is still being read: what it says is what has been read so far)
                        format!("{} · {}", t!("Yükleniyor…"), crate::i18n::items(self.items.len()))
                    } else if filtered {
                        format!("{} / {} · {}", matching, crate::i18n::items(self.items.len()), format::size(total))
                    } else {
                        format!("{} · {}", crate::i18n::items(self.items.len()), format::size(total))
                    }))
                    .children(self.display_status().as_ref().map(|(s, problem)| {
                        div().text_xs().text_color(if *problem { p.danger } else { p.text_secondary }).child(s.clone())
                    })),
            )
            .child(crate::text_menu::bin_search(&search, &p))
            .child(
                button("rb-restore", L::Undo2, t!("Geri yükle"), has_sel && !self.activity.blocked(), &p)
                    .when(has_sel && !self.activity.blocked(), |b| b.on_click(cx.listener(|this, _, _, cx| this.restore_selected(cx)))),
            )
            .child(
                button("rb-delete", L::TrashOff, t!("Kalıcı olarak sil"), has_sel && !self.activity.blocked(), &p)
                    .when(has_sel && !self.activity.blocked(), |b| b.on_click(cx.listener(|this, _, window, cx| this.delete_selected(window, cx)))),
            )
            .child(
                // (a greyed button takes no click: an empty bin asked whether to empty it, issue 409)
                button("rb-empty", L::Trash, t!("Kutuyu boşalt"), !self.items.is_empty() && !self.activity.blocked(), &p)
                    .when(!self.items.is_empty() && !self.activity.blocked(), |b| b.on_click(cx.listener(|this, _, window, cx| this.empty_bin(window, cx)))),
            )
            .child(
                button("rb-group", L::ListTree, t!("Gruplandır"), true, &p).on_click(cx.listener(|this, ev: &ClickEvent, window, cx| this.group_menu(ev.position(), window, cx))),
            )
            .child(
                button("rb-settings", L::Settings, t!("Ayarlar"), true, &p).on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
            ));

        let body: AnyElement = if (self.activity.loading && self.items.is_empty()) || (self.activity.arranging && matching == 0) {
            div().p_6().text_sm().text_color(p.text_secondary).child(t!("Yükleniyor…")).into_any_element()
        } else if self.items.is_empty() && self.incomplete {
            div().p_6().text_sm().text_color(p.text_secondary).child(t!("Geri Dönüşüm Kutusu'nun tamamı okunamadı")).into_any_element()
        } else if self.items.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(L::Trash).size(px(40.)).text_color(p.text_tertiary))
                .child(div().text_color(p.text_secondary).child(t!("Geri dönüşüm kutusu boş")))
                .into_any_element()
        } else if matching == 0 {
            div().p_6().text_sm().text_color(p.text_secondary).child(t!("Eşleşen öğe yok")).into_any_element()
        } else {
            let n = if self.groups.on() { self.groups.lines().len() } else { self.order.len() };
            let images = self.images.clone();
            let list = uniform_list(
                "recycle-rows",
                n,
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    let p = Palette::for_window(window);
                    range
                        .filter_map(|line| {
                            let row = match this.groups.lines().get(line) {
                                Some(Line::Heading(n)) => return this.render_heading(*n, &p, cx),
                                Some(Line::Row(row)) => *row,
                                None => line,
                            };
                            let i = *this.order.get(row)?;
                            let it = &this.items[i];
                            let sel = this.selected.contains(&i);
                            // (the selected rows right above and below in the drawn order: the fill joins them into one block)
                            let sel_above = sel && row > 0 && this.order.get(row - 1).is_some_and(|j| this.selected.contains(j));
                            let sel_below = sel && this.order.get(row + 1).is_some_and(|j| this.selected.contains(j));
                            let shell_icon = bin_icon(&images, it, cx);
                            let thumb = bin_thumb(&images, it, cx);
                            let tip = picture_tip(&images, &this.items, i, cx);
                            let row = rf_ui::a11y::list_item(h_flex().id(("rb", i)), it.name.clone(), sel)
                                .group("rbrow")
                                .relative()
                                .when_some(tip, |d, tip| d.tooltip(tip))
                                .w_full()
                                .h(theme::ROW_H)
                                .px_3()
                                .gap_2()
                                .items_center()
                                .when(!sel || !sel_above, |d| d.rounded_tl(theme::RADIUS_SM).rounded_tr(theme::RADIUS_SM))
                                .when(!sel || !sel_below, |d| d.rounded_bl(theme::RADIUS_SM).rounded_br(theme::RADIUS_SM))
                                .text_sm()
                                .when(sel, |d| d.bg(theme::selected_item(&p, cx)).child(theme::selection_pill_joined(&p, sel_above, sel_below)))
                                .when(!sel, |d| d.hover(|s| s.bg(p.hover)))
                                .when(checkboxes, |d| d.child(this.selection_check(i, sel, &it.name, &p, cx)))
                                .child(
                                    div().size(px(ROW_PICTURE)).flex_shrink_0().flex().items_center().justify_center().child(match (thumb, shell_icon) {
                                        (Some(im), _) => img(im)
                                            .max_w(px(ROW_PICTURE))
                                            .max_h(px(ROW_PICTURE))
                                            .object_fit(ObjectFit::Contain)
                                            .rounded(px(3.))
                                            .into_any_element(),
                                        (None, Some(im)) => img(im).size(px(16.)).flex_shrink_0().into_any_element(),
                                        (None, None) => {
                                            Icon::new(row_icon(it)).size(icon::MD).text_color(theme::kind_color(row_category(it), p.dark)).into_any_element()
                                        }
                                    }),
                                )
                                .child(name_cell(crate::rtl::cut_name(div().overflow_hidden().whitespace_nowrap(), crate::rtl::display_text(&it.name)), this.name_width))
                                .child(
                                    div()
                                        .w(px(this.location_width))
                                        .flex_shrink_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_color(p.text_secondary)
                                        .child(crate::rtl::display_path(&it.original_location)),
                                )
                                .child(div().w(px(this.deleted_width)).flex_shrink_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(p.text_secondary).child(format::datetime(it.deleted_ms)))
                                .child(
                                    div()
                                        .w(px(this.size_width))
                                        .pr(px(8.))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .flex_shrink_0()
                                        .flex()
                                        .justify_end()
                                        .text_color(p.text_secondary)
                                        .child(format::size(it.size)),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                        // the page's own right click (the background menu) must not open a second menu over this one
                                        cx.stop_propagation();
                                        window.focus(&this.focus, cx);
                                        this.context_menu(Some(i), window, cx);
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                        this.row_hit = true;
                                        window.focus(&this.focus, cx);
                                        // a plain press on a selected row may begin a drag of the selection (issue 1817): it is kept until the
                                        // pointer moves or the button is let go (`drag_rows_out`, `end_press`)
                                        let plain = !ev.modifiers.control && !ev.modifiers.shift;
                                        if plain && this.selected.contains(&i) {
                                            this.drag_from = Some((i, ev.position));
                                            this.sweep = None;
                                            return;
                                        }
                                        // plain, Ctrl (one more or one less) and Shift (the run from the last clicked row), as in the folder list
                                        let (selected, anchor) = rf_core::recycle_bin::click_selection(&this.order, &this.selected, this.anchor, i, ev.modifiers.control, ev.modifiers.shift);
                                        (this.selected, this.anchor) = (selected, anchor);
                                        this.cursor = Some(i);
                                        this.sweep = (!ev.modifiers.control && !ev.modifiers.shift).then_some(row);
                                        cx.notify();
                                    }),
                                )
                                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                                    if let Some((_, at)) = this.drag_from {
                                        if ev.pressed_button != Some(MouseButton::Left) {
                                            this.drag_from = None;
                                        } else if (ev.position.x - at.x).abs() > px(4.) || (ev.position.y - at.y).abs() > px(4.) {
                                            this.drag_from = None;
                                            this.drag_rows_out(cx);
                                        }
                                        return;
                                    }
                                }))
                                .into_any_element();
                            Some(row)
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .p_1p5();
            div()
                .id("recycle-list")
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                // a press on the empty space under the rows starts a selection box (a press on a row is the row's: `row_hit`)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        if std::mem::take(&mut this.row_hit) {
                            return;
                        }
                        window.focus(&this.focus, cx);
                        let at = this.content_point(ev.position);
                        let base = if ev.modifiers.control || ev.modifiers.shift { this.selected.clone() } else { HashSet::new() };
                        this.selected = base.clone();
                        this.band = Some(Band { start: at, cur: at, base });
                        cx.notify();
                    }),
                )
                .child(list)
                .children(self.render_band(&p))
                .into_any_element()
        };
        if !self.took_focus {
            // once, when the view first shows: the keys of this page are its own
            self.took_focus = true;
            window.focus(&self.focus, cx);
        }
        v_flex()
            .id("recycle-view")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            // Space: DirectLook on the selected item's stored copy, as in a folder (a request in issue 1192's thread: "I have to restore
            // files back to see what they are"); Space again closes it. The file list's own Space does not see the bin's selection.
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let m = &ev.keystroke.modifiers;
                if ev.keystroke.key != "space" || m.control || m.alt || m.shift || m.platform || ev.is_held {
                    return;
                }
                if this.look_selected(cx) {
                    cx.stop_propagation();
                }
            }))
            // the folder list's own Delete / Shift+Delete bindings reach here first, because the view has the focus
            .on_action(cx.listener(|this, _: &DeleteItems, window, cx| this.delete_key(window, cx)))
            .on_action(cx.listener(|this, _: &CutItems, _, cx| this.cut_selected(cx)))
            .on_action(cx.listener(|this, _: &DeletePermanently, window, cx| this.delete_key(window, cx)))
            // Ctrl+A and "invert selection": every row that is shown (what the search box hides is left alone)
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &InvertSelection, _, cx| this.invert_selection(cx)))
            // The arrow keys move this page's own selection (issue 4440). The list is one column so Left and Right step
            // through it as Up and Down do. A page step is the folder list's twenty rows.
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.key_move(1, false, cx)))
            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.key_move(-1, false, cx)))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| this.key_move(1, false, cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| this.key_move(-1, false, cx)))
            .on_action(cx.listener(|this, _: &ExtendNext, _, cx| this.key_move(1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendPrev, _, cx| this.key_move(-1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendRight, _, cx| this.key_move(1, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendLeft, _, cx| this.key_move(-1, true, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.key_move(20, false, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.key_move(-20, false, cx)))
            .on_action(cx.listener(|this, _: &ExtendPageDown, _, cx| this.key_move(20, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendPageUp, _, cx| this.key_move(-20, true, cx)))
            .on_action(cx.listener(|this, _: &SelectFirst, _, cx| this.key_move(isize::MIN / 2, false, cx)))
            .on_action(cx.listener(|this, _: &SelectLast, _, cx| this.key_move(isize::MAX / 2, false, cx)))
            .on_action(cx.listener(|this, _: &ExtendFirst, _, cx| this.key_move(isize::MIN / 2, true, cx)))
            .on_action(cx.listener(|this, _: &ExtendLast, _, cx| this.key_move(isize::MAX / 2, true, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.context_menu(None, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.band_moved(ev, cx)))
            // While a selection box is drawn or rows are swept it follows the pointer anywhere in the window, as a folder's does: the list's own
            // listener only heard moves over the list, so the box stopped at its edge and jumped when the pointer came back (issue 556).
            .when(self.band.is_some() || self.sweep.is_some(), |d| {
                let me = cx.entity().downgrade();
                d.child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let view = me.clone();
                            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                                // (over the list its own listener hears the move again: the same point twice changes nothing)
                                if phase == gpui::DispatchPhase::Capture {
                                    let _ = view.update(cx, |v, cx| v.band_moved(ev, cx));
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.end_press(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| this.end_press(cx)))
            .on_drag_move(cx.listener(|this, ev: &DragMoveEvent<Col>, _, cx| {
                let Some(drag) = &this.column_resize else { return };
                let width = drag.width + crate::rtl::widened(f32::from(drag.start_x), f32::from(ev.event.position.x), gpui::layout_rtl());
                // Keep the Name width at the start of the drag so growing a column moves the columns after it.
                this.name_width.get_or_insert(drag.name_width);
                match drag.column {
                    Col::Name => this.name_width = Some(width.clamp(MIN_NAME_WIDTH, 4000.).round()),
                    Col::Location => this.location_width = width.clamp(70., 1000.).round(),
                    Col::Deleted => this.deleted_width = width.clamp(70., 1000.).round(),
                    Col::Size => this.size_width = width.clamp(70., 1000.).round(),
                }
                cx.notify();
            }))
            .children(header)
            .child(if self.items.is_empty() {
                body
            } else {
                // Scroll the headers and rows together so widening a column keeps later columns reachable.
                // (the wheel stays on its own axis: a plain wheel turned the rows AND moved the columns sideways, which GPUI does for a box
                // that scrolls only sideways)
                let width = self.name_width.unwrap_or(MIN_NAME_WIDTH) + self.location_width + self.deleted_width + self.size_width;
                let show_rows = cx.global::<crate::settings::Settings>().show_scrollbar;
                let mode = crate::folder_view::scrollbar_mode();
                let columns_bar = Scrollbar::horizontal("recycle-column-scrollbar", &self.column_scroll, mode);
                let padding = 2. * (6. + 12.) + 4. * 8. + ROW_PICTURE + if checkboxes { 16. + 8. } else { 0. };
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div().id("recycle-column-scroll").size_full().overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&self.column_scroll).child(
                            v_flex().size_full().min_w(px(width + padding)).child(columns).child(body),
                        ),
                    )
                    .child(if show_rows { columns_bar.beside_rows(&self.scroll) } else { columns_bar })
                    // The rows are as wide as all the columns. Keep their bar on the visible edge (issue 1442).
                    .when(show_rows, |d| {
                        d.child(Scrollbar::list("recycle-scrollbar", &self.scroll, mode).within_columns(&self.column_scroll))
                    })
                    .into_any_element()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Col, arrange};
    use rf_win::recycle::RecycleItem;

    fn item(name: &str, from: &str, deleted_ms: i64, size: u64) -> RecycleItem {
        RecycleItem { name: name.into(), original_location: from.into(), deleted_ms, size, parsing_path: String::new(), is_dir: false }
    }

    #[test]
    fn a_new_query_excludes_old_rows_and_keeps_matches_arriving_during_the_search() {
        use super::{BATCH, Rows, apply_order};
        let mut items = Rows::default();
        let mut shown = Vec::new();
        let mut batch = vec![item("old.log", "", 0, 3); BATCH];
        batch[5].name = "old.txt".to_string();
        items.append_visible(batch, "", &mut shown);
        let snapshot = items.clone();
        let previous_len = shown.len();
        items.append_visible(vec![item("new.txt", "", 1, 5), item("new.log", "", 2, 4)], "txt", &mut shown);
        assert_eq!(items.total, 3 * BATCH as u64 + 9);
        assert_eq!(snapshot.len(), BATCH);
        assert!(apply_order(2, 2, &mut shown, previous_len, arrange(&snapshot, "txt", Col::Name, false)));
        let selected = shown.iter().copied().collect();
        assert_eq!(rf_core::recycle_bin::command_targets(&shown, &selected), [5, BATCH]);
        assert!(!apply_order(2, 1, &mut shown, previous_len, vec![0]));
        assert_eq!(shown, [5, BATCH]);
        assert_eq!(arrange(&items, "txt", Col::Name, false), [BATCH, 5]);
    }

    #[test]
    fn rows_arriving_stand_in_the_chosen_order() {
        use super::{Rows, SORT_AS_READ, order_as_read};
        let mut items = Rows::default();
        let mut shown = Vec::new();
        items.append_visible(vec![item("b.txt", "", 1, 1), item("a.txt", "", 2, 9)], "", &mut shown);
        assert!(order_as_read(&items, "", (Col::Name, false), false, &mut shown));
        assert_eq!(shown, [1, 0]);
        items.append_visible(vec![item("c.txt", "", 3, 5)], "", &mut shown);
        assert!(order_as_read(&items, "", (Col::Size, true), false, &mut shown));
        assert_eq!(shown, [1, 2, 0]);
        // an ordering on its way, or a big bin: the rows stay as they are
        assert!(!order_as_read(&items, "", (Col::Name, false), true, &mut shown));
        items.append_visible(vec![item("d.txt", "", 4, 1); SORT_AS_READ], "", &mut shown);
        assert!(!order_as_read(&items, "", (Col::Name, false), false, &mut shown));
        assert_eq!(shown[..3], [1, 2, 0]);
    }

    /// Each drive ends with a short batch, so the rows of the next one do not begin at a multiple of the batch size (the page closed
    /// the window of 1.3.6-beta.1 as soon as two drives had something in their bins).
    #[test]
    fn the_bins_of_several_drives_make_one_list() {
        use super::{BATCH, Rows};
        let mut items = Rows::default();
        let mut shown = Vec::new();
        items.append_visible(vec![item("c.txt", "", 1, 1)], "", &mut shown);
        items.append_visible(Vec::new(), "", &mut shown);
        items.append_visible(vec![item("d.txt", "", 2, 2); BATCH], "", &mut shown);
        items.append_visible(vec![item("d last.txt", "", 3, 4)], "", &mut shown);
        items.append_visible(vec![item("e.txt", "", 4, 8), item("f.txt", "", 5, 16)], "", &mut shown);
        assert_eq!(items.len(), BATCH + 4);
        assert_eq!(shown, (0..BATCH + 4).collect::<Vec<_>>());
        let name = |i: usize| items[i].name.as_str();
        assert_eq!([name(0), name(1), name(BATCH), name(BATCH + 1), name(BATCH + 2), name(BATCH + 3)], ["c.txt", "d.txt", "d.txt", "d last.txt", "e.txt", "f.txt"]);
        assert!(items.get(BATCH + 4).is_none() && Rows::default().get(0).is_none());
        assert_eq!(arrange(&items, "", Col::Deleted, true)[..3], [BATCH + 3, BATCH + 2, BATCH + 1]);
        assert_eq!(items.total, 1 + 2 * BATCH as u64 + 4 + 8 + 16);
    }

    #[test]
    fn a_large_listing_can_be_filtered_and_cleared_across_batch_boundaries() {
        use super::{BATCH, Rows, apply_order};
        let mut items = Rows::default();
        let mut shown = Vec::new();
        let count = 132_609;
        for start in (0..count).step_by(BATCH) {
            let batch = (start..(start + BATCH).min(count)).map(|i| {
                item(if i % BATCH == 0 { "match.txt" } else { "other.log" }, "", i as i64, 7)
            }).collect();
            items.append_visible(batch, "txt", &mut shown);
        }
        assert_eq!(shown.len(), 133);
        assert_eq!(items.total, count as u64 * 7);
        assert_eq!(items[count - 1].deleted_ms, (count - 1) as i64);
        let previous_len = shown.len();
        assert!(apply_order(3, 3, &mut shown, previous_len, arrange(&items, "", Col::Deleted, true)));
        assert_eq!(shown.len(), count);
        assert_eq!(shown[0], count - 1);
    }

    #[test]
    fn a_reload_and_late_sort_cannot_release_an_active_command() {
        let mut activity = super::Activity::default();
        activity.begin_load();
        assert!(!activity.blocked());
        activity.busy = true;
        activity.begin_load();
        activity.loading = false;
        assert!(activity.blocked());
        activity.arranging = true;
        activity.busy = false;
        assert!(activity.blocked());
        activity.arranging = false;
        assert!(!activity.blocked());
        let mut shown = Vec::new();
        assert!(!super::apply_order(9, 8, &mut shown, 100, vec![99]));
        assert!(shown.is_empty());
    }

    #[test]
    fn a_zip_in_the_bin_is_drawn_as_an_archive_and_a_folder_as_a_folder() {
        use super::row_icon;
        use rf_ui::IconName as L;
        let mut z = item("belgeler.zip", r"C:\x", 1, 1);
        assert!(matches!(row_icon(&z), L::FileArchive));
        z.name = "foto.JPG".into();
        assert!(matches!(row_icon(&z), L::FileImage));
        z.name = "README".into();
        assert!(matches!(row_icon(&z), L::File));
        z.name = "klasör".into();
        z.is_dir = true;
        assert!(matches!(row_icon(&z), L::Folder));
    }

    #[test]
    fn the_list_sorts_by_a_column_and_filters_by_name_or_location() {
        let mut items = super::Rows::default();
        items.push(vec![item("rapor 10.pdf", r"C:\Belgeler", 300, 5), item("Rapor 2.pdf", r"D:\İş", 100, 50), item("foto.jpg", r"C:\Resimler", 200, 500)]);
        assert_eq!(arrange(&items, "", Col::Deleted, true), vec![0, 2, 1]);
        assert_eq!(arrange(&items, "", Col::Size, false), vec![0, 1, 2]);
        // names the natural way: 2 before 10, whatever the case
        assert_eq!(arrange(&items, "", Col::Name, false), vec![2, 1, 0]);
        assert_eq!(arrange(&items, "", Col::Location, false), vec![0, 2, 1]);
        assert_eq!(arrange(&items, "RAPOR", Col::Name, false), vec![1, 0]);
        // (the Turkish dotted İ of the location)
        assert_eq!(arrange(&items, "iş", Col::Name, false), vec![1]);
        assert!(arrange(&items, "yok", Col::Name, false).is_empty());
    }

    /// Issue 5520: the bin in groups, each in the list's own order.
    #[test]
    fn the_list_is_grouped_by_type_by_the_day_of_deletion_and_by_size() {
        use super::{GroupBy, arrange_groups};
        let now = chrono::Local::now().timestamp_millis();
        let mut folder = item("eski", r"C:\", 1, 0);
        folder.is_dir = true;
        let mut items = super::Rows::default();
        items.push(vec![item("b.pdf", r"C:\", now, 5), folder, item("a.pdf", r"C:\", 1, 20 << 20), item("c.txt", r"C:\", now, 7)]);
        let order = arrange(&items, "", Col::Name, false);
        let rows = |group| arrange_groups(&items, &order, group).into_iter().map(|(_, rows)| rows).collect::<Vec<_>>();
        assert!(rows(GroupBy::None).is_empty());
        let by_type = rows(GroupBy::Type);
        assert_eq!(by_type[0], [1], "folders first");
        assert!(by_type.contains(&vec![2, 0]) && by_type.contains(&vec![3]) && by_type.len() == 3);
        assert_eq!(rows(GroupBy::Modified), [vec![0, 3], vec![2, 1]], "today, then long ago");
        assert_eq!(rows(GroupBy::Size), [vec![1], vec![0, 3], vec![2]]);
        // only what the search lets through
        let found = arrange(&items, "pdf", Col::Name, false);
        assert_eq!(arrange_groups(&items, &found, GroupBy::Type).len(), 1);
    }
}

/// "Empty the Recycle Bin?": our dialog, so the bin's button, the sidebar menu and the Desktop's icon ask the same way and none of them
/// shows Windows' progress window (issue 870). `on_yes` runs when the user agrees.
pub(crate) fn confirm_empty(window: &mut Window, cx: &mut App, on_yes: impl Fn(&mut App) + 'static) {
    let on_yes = std::rc::Rc::new(on_yes);
    crate::prompt::show(
        t!("Geri Dönüşüm Kutusu boşaltılsın mı?"),
        Some(t!("Kutudaki tüm öğeler kalıcı olarak silinecek. Bu geri alınamaz.").to_string()),
        None,
        vec![
            crate::prompt::Button::new(t!("Boşalt"), crate::prompt::Kind::Danger, move |_, _, cx| {
                on_yes(cx);
                Ok(())
            }),
            crate::prompt::Button::cancel(),
        ],
        window,
        cx,
    );
}
