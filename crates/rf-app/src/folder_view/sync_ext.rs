//! The sync status of a cloud folder's items (the Status column, and the mark beside the name while the column is off), as File
//! Explorer shows it: icons, with their text in the tooltip.
//!
//! The entry's attributes give a first answer at once; Windows' own (`rf_win::syncstatus`) replaces it when it is in. Only the rows
//! drawn are asked, off this thread, the last ones drawn first: an item takes about 10 ms with OneDrive.
//!
//! The end of an upload changes nothing on the disk that the folder watcher could see (measured with OneDrive: an edited file has the
//! same attributes and times before and after it), so an item that is pending, syncing or in error is asked again every
//! [`ASK_AGAIN`] for as long as it is drawn.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rf_core::syncstate::{SyncState, SyncStatus};

use super::*;
use rf_ui::tokens::icon;

const ASK_AGAIN: Duration = Duration::from_secs(2);
/// After a change on the disk: several come together.
const CHANGE_SETTLES: Duration = Duration::from_millis(300);
const BATCH: usize = 16;
/// How often in a row an item that was pending may stay without an answer before its attributes speak for it again.
const MISSES: u8 = 5;

#[derive(Default)]
pub(super) struct SyncExt {
    known: HashMap<Arc<str>, SyncStatus>,
    asked: HashSet<Arc<str>>,
    want: Vec<Arc<str>>,
    /// Answered with a state that ends by itself, and not asked since: what the timer asks again.
    retry: HashSet<Arc<str>>,
    misses: HashMap<Arc<str>, u8>,
    cancel: Arc<AtomicBool>,
    _task: Option<Task<()>>,
    changed: Option<Task<()>>,
    again: Option<Task<()>>,
    /// The icon under the pointer (row, place in the row): its own tooltip is due, so the row's details card stays away.
    pointed: Option<(usize, usize)>,
}

impl Drop for SyncExt {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl SyncExt {
    /// Queues `name` unless it was asked already. Returns whether it was queued.
    fn ask(&mut self, name: &Arc<str>) -> bool {
        let new = self.asked.insert(name.clone());
        if new {
            self.want.push(name.clone());
        }
        new
    }

    fn next_batch(&mut self) -> Vec<Arc<str>> {
        self.want.split_off(self.want.len().saturating_sub(BATCH))
    }

    fn ask_all_anew(&mut self) {
        self.asked.clear();
        self.want.clear();
        self.retry.clear();
    }

    /// Takes the answers for `names` in: what they say replaces what was known of these items. One without an answer goes back to its
    /// attributes, but one that was pending keeps its state for [`MISSES`] tries: a read that failed once must not end an upload's
    /// marks with a green tick. Returns whether anything shown changed.
    fn take_in(&mut self, names: &[Arc<str>], got: Vec<(String, SyncStatus)>) -> bool {
        let mut got: HashMap<String, SyncStatus> = got.into_iter().collect();
        let mut changed = false;
        for name in names {
            let again = match got.remove(&**name) {
                Some(status) => {
                    self.misses.remove(name);
                    let passing = status.state.is_some_and(SyncState::passing);
                    if self.known.get(name) != Some(&status) {
                        self.known.insert(name.clone(), status);
                        changed = true;
                    }
                    passing
                }
                None if self.passing(name) && self.missed(name) < MISSES => true,
                None => {
                    self.misses.remove(name);
                    changed |= self.known.remove(name).is_some();
                    false
                }
            };
            // (a refresh may have come while this answer was on its way: the item is asked anew then, and a second time in the queue
            // it would take its own answer away)
            if again && self.asked.contains(name) && !self.want.contains(name) {
                self.retry.insert(name.clone());
            }
        }
        changed
    }

    fn passing(&self, name: &Arc<str>) -> bool {
        self.known.get(name).and_then(|s| s.state).is_some_and(SyncState::passing)
    }

    fn missed(&mut self, name: &Arc<str>) -> u8 {
        let n = self.misses.entry(name.clone()).or_default();
        *n += 1;
        *n
    }

    /// What is shown for `name`: Windows' answer, and until it is in what the attributes say.
    fn shown(&self, name: &Arc<str>, by_attributes: SyncState) -> SyncStatus {
        let known = self.known.get(name);
        SyncStatus {
            state: known.and_then(|s| s.state).or(Some(by_attributes)),
            marks: known.map(|s| s.marks.clone()).unwrap_or_default(),
        }
    }

    /// The items of `retry` are asked again when they are drawn.
    fn retry_due(&mut self) {
        for name in self.retry.drain() {
            self.asked.remove(&name);
        }
    }
}

/// Whether Windows is asked for an item in folder `parent` while the view shows `shown`. A search also shows other folders' items, and
/// a tag, a library or a search from Home has no folder of its own: those keep the state their attributes give. (The columns beside the
/// current one are asked folder by folder: see `side_sync_icon`.)
fn asks_windows(parent: Option<&Path>, shown: Option<&Path>) -> bool {
    shown.is_some() && parent == shown
}

/// The id of an icon of item `name`. The toolkit keeps an open tooltip for as long as the id is the same, so the id changes with what
/// the icon says (`what`) and with the item.
fn icon_id(name: &str, what: &str) -> SharedString {
    format!("sync-{what}-{name}").into()
}

/// The icon of a state, its colour and its text. `tick`: an item that is simply up to date has its grey tick too.
fn state_look(status: &SyncStatus, tick: bool, p: &Palette) -> Option<(L, Hsla, &'static str)> {
    // (Explorer's own colours: with a red accent colour, an accent coloured "Syncing" reads as an error)
    let (green, blue): (Hsla, Hsla) = (gpui::rgb(0x2EA043).into(), gpui::rgb(0x0A84FF).into());
    match status.state? {
        SyncState::OnlineOnly => Some((L::Cloud, blue, t!("Yalnızca çevrimiçi"))),
        SyncState::AlwaysHere => Some((L::CircleCheck, green, t!("Her zaman bu cihazda"))),
        SyncState::Available => tick.then(|| (L::CircleCheck, p.text_tertiary, t!("Bu cihazda kullanılabilir"))),
        SyncState::Pending => Some((L::RefreshCw, blue, t!("Eşitleme bekliyor"))),
        SyncState::Syncing => Some((L::RefreshCw, blue, t!("Eşitleniyor"))),
        SyncState::Error => Some((L::CircleX, p.danger, t!("Eşitleme hatası"))),
        SyncState::Warning => Some((L::TriangleAlert, gpui::rgb(0xFF9F0A).into(), t!("Eşitleme uyarısı"))),
        // (OneDrive marks these with an icon of its own)
        SyncState::Excluded => status.marks.is_empty().then(|| (L::CircleSlash, p.text_tertiary, t!("Eşitlenmiyor"))),
    }
}

impl FolderView {
    /// Another folder is being opened: nothing of the last one's stays.
    pub(super) fn sync_forget(&mut self) {
        self.sync_ext = SyncExt::default();
    }

    /// Every item is asked again when it is drawn; what is shown stays until its new answer is in. The other columns' too: a file that
    /// is uploaded in this folder makes the folders it is in pending as well.
    pub(super) fn sync_refresh(&mut self, cx: &mut Context<Self>) {
        self.sync_ext.ask_all_anew();
        for ext in self.side_sync.values_mut() {
            ext.ask_all_anew();
        }
        cx.notify();
    }

    pub(super) fn sync_refresh_soon(&mut self, cx: &mut Context<Self>) {
        if self.sync_ext.changed.is_some() || (self.sync_ext.asked.is_empty() && self.side_sync.is_empty()) {
            return;
        }
        self.sync_ext.changed = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHANGE_SETTLES).await;
            let _ = this.update(cx, |v, cx| {
                v.sync_ext.changed = None;
                v.sync_refresh(cx);
            });
        }));
    }

    fn sync_status_of(&mut self, ei: u32, cx: &mut Context<Self>) -> Option<SyncStatus> {
        let e = self.entries.get(ei as usize)?;
        let by_attributes = SyncState::of_entry(e)?;
        let name = e.name.clone();
        if !asks_windows(self.parent_of(ei), self.location().path()) {
            return Some(SyncStatus { state: Some(by_attributes), marks: Vec::new() });
        }
        if self.sync_ext.ask(&name) {
            self.ask_sync(None, cx);
        }
        Some(self.sync_ext.shown(&name, by_attributes))
    }

    /// The icon beside the name of item `e` in a column next to the current one, whose folder is `dir` (issue 2198).
    pub(super) fn side_sync_icon(&mut self, dir: &Path, e: &Entry, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let by_attributes = SyncState::of_entry(e)?;
        if !self.side_sync.contains_key(dir) {
            self.side_sync.insert(dir.to_path_buf(), SyncExt::default());
        }
        let ext = self.side_sync.get_mut(dir)?;
        let new = ext.ask(&e.name);
        let status = ext.shown(&e.name, by_attributes);
        if new {
            self.ask_sync(Some(dir), cx);
        }
        let (ic, color, tip) = state_look(&status, true, p)?;
        Some(
            div()
                .id(icon_id(&e.name, tip))
                .flex_shrink_0()
                .child(Icon::new(ic).size(icon::SM).text_color(color))
                .tooltip(move |_, cx| rf_ui::tooltip::label(tip, cx))
                .into_any_element(),
        )
    }

    /// The columns beside the current one show these folders now: what is known of the others goes, and their questions stop.
    pub(super) fn keep_side_sync(&mut self, shown: impl Fn(&Path) -> bool) {
        self.side_sync.retain(|dir, _| shown(dir));
    }

    /// The column of `dir` was listed anew: its items are asked again when they are drawn.
    pub(super) fn side_sync_refresh(&mut self, dir: &Path) {
        if let Some(ext) = self.side_sync.get_mut(dir) {
            ext.ask_all_anew();
        }
    }

    /// What is known of the current folder's items, or of those in the column of `side`.
    fn sync_in(&mut self, side: Option<&Path>) -> Option<&mut SyncExt> {
        match side {
            Some(dir) => self.side_sync.get_mut(dir),
            None => Some(&mut self.sync_ext),
        }
    }

    fn ask_sync(&mut self, side: Option<&Path>, cx: &mut Context<Self>) {
        let side = side.map(Path::to_path_buf);
        let Some(ext) = self.sync_in(side.as_deref()).filter(|ext| ext._task.is_none()) else { return };
        ext._task = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(Some((dir, names, cancel))) = this.update(cx, |v, _| {
                    let dir = side.as_deref().or(v.location().path())?.to_path_buf();
                    let ext = v.sync_in(side.as_deref())?;
                    let names = ext.next_batch();
                    (!names.is_empty()).then(|| (dir, names, ext.cancel.clone()))
                }) else {
                    break;
                };
                let strings: Vec<String> = names.iter().map(|n| n.to_string()).collect();
                let stop = cancel.clone();
                let got = cx.background_spawn(async move { rf_win::syncstatus::read(&dir, strings, stop) }).await;
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let _ = this.update(cx, |v, cx| {
                    let Some(ext) = v.sync_in(side.as_deref()) else { return };
                    let changed = ext.take_in(&names, got);
                    let again = !ext.retry.is_empty();
                    if changed {
                        cx.notify();
                    }
                    if again {
                        v.ask_passing_again(side.as_deref(), cx);
                    }
                });
            }
            let _ = this.update(cx, |v, _| {
                if let Some(ext) = v.sync_in(side.as_deref()) {
                    ext._task = None;
                }
            });
        }));
    }

    /// The items whose state ends by itself are asked again in a while. Only a drawn row asks, so nothing goes on for a folder that
    /// is scrolled away or in a tab behind.
    fn ask_passing_again(&mut self, side: Option<&Path>, cx: &mut Context<Self>) {
        let side = side.map(Path::to_path_buf);
        let Some(ext) = self.sync_in(side.as_deref()).filter(|ext| ext.again.is_none()) else { return };
        ext.again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ASK_AGAIN).await;
            let _ = this.update(cx, |v, cx| {
                let Some(ext) = v.sync_in(side.as_deref()) else { return };
                ext.again = None;
                ext.retry_due();
                cx.notify();
            });
        }));
    }

    /// The pointer rests on one of row `vi`'s icons.
    pub(super) fn sync_icon_pointed(&self, vi: usize) -> bool {
        self.sync_ext.pointed.is_some_and(|(row, _)| row == vi)
    }

    /// The pointer left row `vi`, its icons with it (an icon that went away under the pointer does not say so itself).
    pub(super) fn sync_row_left(&mut self, vi: usize) {
        if self.sync_icon_pointed(vi) {
            self.sync_ext.pointed = None;
        }
    }

    /// The pointer came onto (or left) icon `n` of row `vi`. The row's details card waits as long as the icon's tooltip does, and the
    /// two opened over each other.
    fn sync_icon_hover(&mut self, vi: usize, n: usize, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if on {
            self.sync_ext.pointed = Some((vi, n));
            crate::hover_tip::hover(None, cx);
        } else if self.sync_ext.pointed == Some((vi, n)) {
            self.sync_ext.pointed = None;
            // still on the row: the card waits anew
            let path = self.visible.get(vi).and_then(|&ei| self.path_of(ei));
            if path.is_some() && self.hover_detail_target.as_ref().map(|(target, _)| target) == path.as_ref() {
                self.item_hover(vi, true, window, cx);
            }
        }
    }

    /// The icons of item `ei`'s sync status, each with its text in a tooltip. `column`: for the Status column, else for the place
    /// beside the name. `tick`: an item that is simply up to date has its grey tick beside the name too, as Explorer's views do; the
    /// column always has it, and the Details name and the photos leave it out (issue 2198).
    pub(super) fn sync_icons(&mut self, ei: u32, vi: usize, column: bool, tick: bool, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(status) = self.sync_status_of(ei, cx) else { return Vec::new() };
        let name = self.entries[ei as usize].name.clone();
        // (in the column an icon takes the item for a drag, as the text of the other cells does: see `text_hit`)
        let held = |d: Stateful<Div>, cx: &Context<Self>| {
            d.when(column, |d| d.on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, _, _| this.text_hit = true)))
        };
        let mut out: Vec<AnyElement> = Vec::new();
        if let Some((ic, color, tip)) = state_look(&status, column || tick, p) {
            out.push(
                held(div().id(icon_id(&name, tip)), cx)
                    .flex_shrink_0()
                    .child(Icon::new(ic).size(icon::SM).text_color(color))
                    .on_hover(cx.listener(move |this, on: &bool, window, cx| this.sync_icon_hover(vi, 0, *on, window, cx)))
                    .tooltip(move |_, cx| rf_ui::tooltip::label(tip, cx))
                    .into_any_element(),
            );
        }
        if column {
            for (i, mark) in status.marks.into_iter().enumerate() {
                let Some(picture) = self.images.update(cx, |c, cx| c.sync_mark(&mark, 32, cx)) else { continue };
                let tip: SharedString = mark.label.into();
                out.push(
                    held(div().id(icon_id(&name, &format!("mark-{i}-{tip}"))), cx)
                        .flex_shrink_0()
                        .child(img(picture).size(icon::SM))
                        .on_hover(cx.listener(move |this, on: &bool, window, cx| this.sync_icon_hover(vi, i + 1, *on, window, cx)))
                        .tooltip(move |_, cx| rf_ui::tooltip::text(tip.clone(), cx))
                        .into_any_element(),
                );
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use rf_core::syncstate::{SyncState, SyncStatus};

    use super::{BATCH, MISSES, SyncExt, asks_windows, icon_id};

    fn status(state: SyncState) -> SyncStatus {
        SyncStatus { state: Some(state), marks: Vec::new() }
    }

    fn names(n: usize) -> Vec<Arc<str>> {
        (0..n).map(|i| format!("f{i}").into()).collect()
    }

    fn all(names: &[Arc<str>], state: SyncState) -> Vec<(String, SyncStatus)> {
        names.iter().map(|n| (n.to_string(), status(state))).collect()
    }

    fn draw(s: &mut SyncExt, rows: &[Arc<str>]) {
        for n in rows {
            s.ask(n);
        }
    }

    /// Asks for `rows` and takes in the same answer for each, until none is left to ask.
    fn answer(s: &mut SyncExt, rows: &[Arc<str>], state: SyncState) {
        draw(s, rows);
        loop {
            let batch = s.next_batch();
            if batch.is_empty() {
                break;
            }
            s.take_in(&batch, all(&batch, state));
        }
    }

    /// Issue 2198: an upload ends without a change on the disk, so a pending item is asked again until it is up to date.
    #[test]
    fn a_pending_item_is_asked_again_until_it_is_up_to_date() {
        let rows = names(2);
        let mut s = SyncExt::default();
        draw(&mut s, &rows);
        let batch = s.next_batch();
        assert!(s.take_in(&batch, vec![("f0".into(), status(SyncState::Pending)), ("f1".into(), status(SyncState::Available))]));
        s.retry_due();
        draw(&mut s, &rows);
        let batch = s.next_batch();
        assert_eq!(batch, [rows[0].clone()]);
        // the same answer again draws nothing anew
        assert!(!s.take_in(&batch, all(&batch, SyncState::Pending)));
        s.retry_due();
        draw(&mut s, &rows);
        let batch = s.next_batch();
        assert!(s.take_in(&batch, all(&batch, SyncState::AlwaysHere)));
        s.retry_due();
        draw(&mut s, &rows);
        assert!(s.next_batch().is_empty());
        assert_eq!(s.known[&rows[0]], status(SyncState::AlwaysHere));
    }

    /// The timer came due while a refresh had more pending items queued than one batch takes: those were queued a second time, and
    /// the second of the two took the answer of the first away.
    #[test]
    fn the_timer_leaves_items_that_still_wait_for_their_answer() {
        let rows = names(BATCH + 4);
        let mut s = SyncExt::default();
        answer(&mut s, &rows, SyncState::Pending);
        s.ask_all_anew();
        draw(&mut s, &rows);
        let first = s.next_batch();
        s.retry_due();
        draw(&mut s, &rows);
        assert_eq!(s.want.len(), 4);
        s.take_in(&first, all(&first, SyncState::Pending));
        answer(&mut s, &rows, SyncState::Pending);
        assert!(rows.iter().all(|n| s.known.get(n) == Some(&status(SyncState::Pending))));
        s.retry_due();
        assert!(s.asked.is_empty());
    }

    /// An answer that was on its way when a refresh came must not make its item due while that is queued anew.
    #[test]
    fn a_late_answer_does_not_queue_its_item_twice() {
        let rows = names(1);
        for drawn_before_the_answer in [true, false] {
            let mut s = SyncExt::default();
            draw(&mut s, &rows);
            let late = s.next_batch();
            s.ask_all_anew();
            if drawn_before_the_answer {
                draw(&mut s, &rows);
            }
            s.take_in(&late, all(&late, SyncState::Pending));
            draw(&mut s, &rows);
            s.retry_due();
            draw(&mut s, &rows);
            assert_eq!(s.next_batch(), rows);
        }
    }

    #[test]
    fn a_pending_item_outlives_a_read_that_failed() {
        let rows = names(1);
        let mut s = SyncExt::default();
        answer(&mut s, &rows, SyncState::Syncing);
        for _ in 1..MISSES {
            s.retry_due();
            draw(&mut s, &rows);
            assert_eq!(s.next_batch(), rows);
            assert!(!s.take_in(&rows, Vec::new()));
            assert_eq!(s.known[&rows[0]], status(SyncState::Syncing));
        }
        // an answer starts the count anew
        s.retry_due();
        answer(&mut s, &rows, SyncState::Error);
        assert!(s.misses.is_empty());
        assert_eq!(s.known[&rows[0]], status(SyncState::Error));
    }

    #[test]
    fn an_item_without_an_answer_goes_back_to_its_attributes() {
        let rows = names(1);
        let mut s = SyncExt::default();
        answer(&mut s, &rows, SyncState::Available);
        assert!(s.take_in(&rows, Vec::new()));
        assert!(s.known.is_empty() && s.retry.is_empty());
        // one that was pending does so after a few tries, and is left alone then
        s.ask_all_anew();
        answer(&mut s, &rows, SyncState::Syncing);
        let tries = (1..=20).find(|_| s.take_in(&rows, Vec::new()));
        assert_eq!(tries, Some(MISSES as usize));
        s.retry_due();
        s.ask_all_anew();
        draw(&mut s, &rows);
        assert!(!s.take_in(&rows, Vec::new()));
        assert!(s.known.is_empty() && s.retry.is_empty() && s.misses.is_empty());
    }

    /// A tag, a library or a search from Home shows items of many folders and has none itself: their badge went missing.
    #[test]
    fn only_the_shown_folders_own_items_are_asked_of_windows() {
        let (a, b) = (Path::new("a"), Path::new("b"));
        assert!(asks_windows(Some(a), Some(a)));
        assert!(!asks_windows(Some(b), Some(a)));
        assert!(!asks_windows(Some(a), None));
        assert!(!asks_windows(None, Some(a)));
        assert!(!asks_windows(None, None));
    }

    #[test]
    fn an_icons_id_changes_with_its_text_and_its_item() {
        assert_eq!(icon_id("a.txt", "Syncing"), icon_id("a.txt", "Syncing"));
        assert_ne!(icon_id("a.txt", "Syncing"), icon_id("a.txt", "Available"));
        assert_ne!(icon_id("a.txt", "Syncing"), icon_id("b.txt", "Syncing"));
    }
}
