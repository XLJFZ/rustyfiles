//! Asks for the overlays of lately changed items again (`rf_win::overlays`), until their marks stay the same.
//!
//! A sync program changes a file's mark when its upload is done, and nothing says so: with Google Drive the end of an upload gave no
//! change on the disk that the folder watcher hears and no shell notification, so the upload mark stayed until the folder was opened
//! again (measured, issue 5871). Every question goes through all overlay handlers of the PC, so only the items whose file changed
//! lately are asked, only when drawn, at growing pauses and with an end. A folder without new files costs nothing.

use std::collections::HashMap;
use std::time::Duration;

use super::*;

/// The pauses between two questions about an item; the last one repeats.
const PAUSES: [Duration; 4] = [Duration::from_secs(3), Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(30)];
/// A file changed longer ago than this is not followed.
const NEW: Duration = Duration::from_secs(5 * 60);
/// A mark that stayed the same for this long is taken as final. (Nothing tells an upload mark from any other, so an upload that takes
/// longer keeps its mark until the next refresh.)
const SETTLED: Duration = Duration::from_secs(10 * 60);

struct Watched {
    /// When its mark last changed, or the item came to be followed.
    since: Instant,
    /// Which of [`PAUSES`] comes next.
    pause: usize,
    /// When to ask again (`None`: a question is on its way, or waits for the item to be drawn).
    due: Option<Instant>,
}

impl Watched {
    fn new(now: Instant) -> Self {
        Self { since: now, pause: 0, due: None }
    }
}

#[derive(Default)]
pub(super) struct OverlayAgain {
    items: HashMap<Arc<str>, Watched>,
    /// When the folder was last listed again because too much had changed to name it.
    unnamed: Option<Instant>,
    timer: Option<Task<()>>,
    /// The window the list was last drawn in.
    pub(super) hwnd: isize,
}

impl OverlayAgain {
    /// Another folder is being opened, or this one has no overlays.
    pub(super) fn forget(&mut self) {
        self.items.clear();
        self.unnamed = None;
        self.timer = None;
    }

    /// Every item is about to be asked anew: a pause that ended while that question is on its way would ask it twice.
    pub(super) fn asking_all(&mut self) {
        for item in self.items.values_mut() {
            item.due = None;
        }
    }

    /// The folder watcher saw changes without their names (more than it lists): any item may be a new one. The times do not tell,
    /// an extracted file has both of its times from the archive.
    pub(super) fn files_changed_unnamed(&mut self, now: Instant) {
        self.items.clear();
        self.unnamed = Some(now);
    }

    /// The folder watcher reported this item. (Its times do not tell: a copy keeps the old "modified".)
    pub(super) fn file_changed(&mut self, name: Arc<str>, now: Instant) {
        self.items.insert(name, Watched::new(now));
    }

    /// The item is about to be asked: it is followed too when its file is new.
    pub(super) fn asking(&mut self, e: &Entry, now: Instant, now_ms: i64) {
        let unnamed = self.unnamed.is_some_and(|at| now.duration_since(at) < NEW);
        if (unnamed || changed_lately(e, now_ms)) && !self.items.contains_key(&e.name) {
            self.items.insert(e.name.clone(), Watched::new(now));
        }
    }

    /// The answers for `names` are in; `changed` tells whether an item's mark is another one than before.
    fn answered(&mut self, names: &[Arc<str>], changed: impl Fn(&str) -> bool, now: Instant) {
        for name in names {
            let Some(item) = self.items.get_mut(name) else { continue };
            if changed(name) {
                *item = Watched::new(now);
            } else if now.duration_since(item.since) >= SETTLED {
                self.items.remove(name);
                continue;
            }
            item.due = Some(now + PAUSES[item.pause]);
            item.pause = (item.pause + 1).min(PAUSES.len() - 1);
        }
    }

    /// Lets go of the items that wait to be drawn for too long (scrolled away, or not in the folder any more).
    fn drop_old(&mut self, now: Instant) {
        self.items.retain(|_, i| i.due.is_some() || now.duration_since(i.since) < SETTLED);
    }

    fn next_due(&self) -> Option<Instant> {
        self.items.values().filter_map(|i| i.due).min()
    }

    /// The items whose pause is over.
    fn take_due(&mut self, now: Instant) -> Vec<Arc<str>> {
        let mut due = Vec::new();
        for (name, item) in &mut self.items {
            if item.due.is_some_and(|at| at <= now) {
                item.due = None;
                due.push(name.clone());
            }
        }
        due
    }
}

fn changed_lately(e: &Entry, now_ms: i64) -> bool {
    (0..NEW.as_millis() as i64).contains(&(now_ms - e.modified_ms.max(e.created_ms)))
}

impl FolderView {
    /// The overlays of `names` were read; `before` are the marks shown until now.
    pub(super) fn overlays_answered(&mut self, names: &[Arc<str>], before: Option<&HashMap<Arc<str>, i32>>, cx: &mut Context<Self>) {
        let now = Instant::now();
        let after = self.overlays.as_deref();
        self.overlay_again.answered(names, |n| before.and_then(|m| m.get(n)) != after.and_then(|m| m.get(n)), now);
        self.overlay_timer(now, cx);
    }

    /// Waits for the next pause to end. The items are only marked as not asked then: the rows drawn ask themselves (`overlay_of`). An
    /// item that is scrolled away or in a tab behind is not asked, and has no pause after that one until it is drawn again.
    fn overlay_timer(&mut self, now: Instant, cx: &mut Context<Self>) {
        self.overlay_again.drop_old(now);
        self.overlay_again.timer = self.overlay_again.next_due().map(|at| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(at.saturating_duration_since(now)).await;
                let _ = this.update(cx, |v, cx| {
                    let now = Instant::now();
                    for name in v.overlay_again.take_due(now) {
                        v.overlay_asked.remove(&name);
                    }
                    // (a minimized window is drawn, and asks, when it comes back)
                    if !rf_win::window::is_minimized(v.overlay_again.hwnd) {
                        cx.notify();
                    }
                    v.overlay_timer(now, cx);
                });
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use rf_core::entry::{Entry, EntryKind};

    use super::{NEW, OverlayAgain, PAUSES, SETTLED, changed_lately};

    const S: Duration = Duration::from_secs(1);

    fn names(n: &str) -> Vec<Arc<str>> {
        vec![n.into()]
    }

    #[test]
    fn the_pauses_grow_and_end_when_the_mark_stays() {
        let start = Instant::now();
        let (mut a, name) = (OverlayAgain::default(), names("a.bin"));
        a.file_changed(name[0].clone(), start);
        let (mut now, mut pauses) = (start, Vec::new());
        loop {
            a.answered(&name, |_| false, now);
            let Some(due) = a.next_due() else { break };
            pauses.push(due.duration_since(now).as_secs());
            assert!(a.take_due(due - S).is_empty());
            assert_eq!(a.take_due(due), name);
            now = due;
        }
        assert_eq!(pauses[..6], [3, 5, 10, 30, 30, 30]);
        assert!(now.duration_since(start) >= SETTLED && now.duration_since(start) < SETTLED + PAUSES[3]);
        assert!(a.items.is_empty());
    }

    #[test]
    fn a_new_mark_starts_the_pauses_again() {
        let start = Instant::now();
        let (mut a, name) = (OverlayAgain::default(), names("a.bin"));
        a.file_changed(name[0].clone(), start);
        a.answered(&name, |_| false, start);
        a.answered(&name, |_| false, start + S * 3);
        assert_eq!(a.next_due(), Some(start + S * 8));
        // the upload ended after a long time: the new mark is followed as well
        let late = start + SETTLED + S;
        a.answered(&name, |_| true, late);
        assert_eq!(a.next_due(), Some(late + S * 3));
    }

    #[test]
    fn an_item_that_did_not_change_is_not_asked_again() {
        let now = Instant::now();
        let mut a = OverlayAgain::default();
        a.answered(&names("old.txt"), |_| true, now);
        assert_eq!(a.next_due(), None);
    }

    #[test]
    fn a_refresh_does_not_ask_twice() {
        let start = Instant::now();
        let (mut a, name) = (OverlayAgain::default(), names("a.bin"));
        a.file_changed(name[0].clone(), start);
        a.answered(&name, |_| false, start);
        a.asking_all();
        assert!(a.take_due(start + S * 3).is_empty());
        // its answer goes on with the next pause
        a.answered(&name, |_| false, start + S * 3);
        assert_eq!(a.next_due(), Some(start + S * 8));
    }

    #[test]
    fn an_item_that_is_not_drawn_is_let_go() {
        let start = Instant::now();
        let mut a = OverlayAgain::default();
        for n in ["never drawn", "scrolled away", "drawn"] {
            a.file_changed(n.into(), start);
        }
        a.answered(&names("scrolled away"), |_| false, start);
        assert_eq!(a.take_due(start + S * 3), names("scrolled away"));
        a.answered(&names("drawn"), |_| false, start + SETTLED - S);
        a.drop_old(start + SETTLED - S);
        assert_eq!(a.items.len(), 3);
        a.drop_old(start + SETTLED);
        assert_eq!(a.items.keys().cloned().collect::<Vec<_>>(), names("drawn"));
    }

    #[test]
    fn after_too_many_changes_every_item_asked_counts_as_new() {
        let (start, now_ms) = (Instant::now(), 1_000_000_000);
        let old = |n| Entry::new(n, EntryKind::File, 1, 1, 1, 0);
        let mut a = OverlayAgain::default();
        a.asking(&old("before"), start, now_ms);
        assert!(a.items.is_empty());
        a.files_changed_unnamed(start);
        a.asking(&old("extracted"), start + S, now_ms);
        a.asking(&old("much later"), start + NEW, now_ms);
        assert_eq!(a.items.keys().cloned().collect::<Vec<_>>(), names("extracted"));
    }

    #[test]
    fn a_copy_with_an_old_modified_time_is_new() {
        let (now, minute) = (1_000_000_000, 60_000);
        let e = |modified, created| Entry::new("a.bin", EntryKind::File, 1, modified, created, 0);
        assert!(changed_lately(&e(now - 500 * minute, now - minute), now));
        assert!(changed_lately(&e(now - minute, now - 500 * minute), now));
        assert!(!changed_lately(&e(now - 500 * minute, now - 6 * minute), now));
        // (a clock that is ahead must not make a file new for ever)
        assert!(!changed_lately(&e(now + 500 * minute, 0), now));
    }
}
