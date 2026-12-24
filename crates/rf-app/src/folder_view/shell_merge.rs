//! A phone's folder (a shell folder of Windows' portable devices) read again without starting over.
//!
//! WHY: in a phone's folder with its pictures shown, deleting one photo read the whole folder again from
//! nothing: the list went empty, every item came back over USB, and every picture was asked of the phone again, so the user waited
//! for the whole folder once more. Now:
//!
//! * an operation of ours that knows what it changed (a delete) takes the items out of the list as it stands ([`FolderView::
//!   remove_shell_items`]); nothing is read again;
//! * anything else (F5, the shell's own menu, a drop or a paste onto the phone) reads the folder in the background while the list
//!   stays on the screen, and only the differences are put in, in one step ([`merge_shell_listing`]); several asks within
//!   [`MERGE_WAIT`] are one reading;
//! * coming back to a phone's folder shows its last listing at once while it is read again (`Msg::ShellKept`, as Network does);
//! * the pictures are kept by a key that holds the item's object id, size and time (`image_cache::device_thumb_key`), so the
//!   unchanged items keep theirs; the ones that failed are asked again after a reading.
//!
//! Folders on a disk are not changed by any of this: their watcher already patches the list by name.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::*;
use rf_core::Entry;
use rf_core::history::Location;
use rf_win::shellfolder::ShellChild;

use super::FolderView;

/// How long the asks to read a phone's folder again are gathered before one reading (a burst of operations is one).
pub(super) const MERGE_WAIT: Duration = Duration::from_millis(400);

/// How many shell folders' last listings are kept in memory for coming back to them.
const KEPT_FOLDERS: usize = 24;

/// The last listing of each shell folder read in this process, by its parsing name, most recent last.
static KEPT: Mutex<Vec<(String, Arc<Vec<ShellChild>>)>> = Mutex::new(Vec::new());

/// Keeps `items` as the last listing of the shell folder `parsing` (the oldest one goes beyond [`KEPT_FOLDERS`]).
pub(super) fn remember_listing(parsing: &str, items: &[ShellChild]) {
    let Ok(mut kept) = KEPT.lock() else { return };
    kept.retain(|(p, _)| !p.eq_ignore_ascii_case(parsing));
    kept.push((parsing.to_string(), Arc::new(items.to_vec())));
    let over = kept.len().saturating_sub(KEPT_FOLDERS);
    kept.drain(..over);
}

/// The last listing of the shell folder `parsing`, when it was read in this process.
pub(super) fn kept_listing(parsing: &str) -> Option<Arc<Vec<ShellChild>>> {
    KEPT.lock().ok()?.iter().rev().find(|(p, _)| p.eq_ignore_ascii_case(parsing)).map(|(_, l)| l.clone())
}

/// The list entry of a shell item, as the listing makes it.
pub(super) fn entry_of(c: &ShellChild) -> Entry {
    let kind = if c.is_folder { rf_core::EntryKind::Dir } else { rf_core::EntryKind::File };
    Entry::new(&c.name, kind, c.size.unwrap_or(0), c.modified_ms.unwrap_or(0), c.created_ms.unwrap_or(0), 0)
}

/// Whether a shell item is still the same item as far as the list shows it (its name, size, times and kind).
fn same_item(a: &ShellChild, b: &ShellChild) -> bool {
    a.name == b.name && a.size == b.size && a.modified_ms == b.modified_ms && a.created_ms == b.created_ms && a.is_folder == b.is_folder && a.fs_path == b.fs_path
}

/// What a new reading of a shell folder changes in the list: the items in their new order, and for each one the index of the old
/// item it is (`Some`, kept as it was) or `None` (new or changed: made again). Counted for the log.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Merge {
    pub items: Vec<ShellChild>,
    pub from_old: Vec<Option<usize>>,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub kept: usize,
}

impl Merge {
    /// Nothing changed: the list stays as it is.
    pub fn is_same(&self) -> bool {
        self.added == 0 && self.removed == 0 && self.changed == 0
    }
}

/// Puts a new reading `found` of a shell folder against the items shown, `old`, by parsing name (a phone's object id, which stays the
/// same while the object is there). The old items keep their places; the gone ones leave; new ones come after them, in the order
/// the shell gave. An item found twice (a shell that repeats one) is taken once. Pure.
pub(super) fn merge_shell_listing(old: &[ShellChild], found: Vec<ShellChild>) -> Merge {
    let mut fresh: HashMap<&str, usize> = HashMap::with_capacity(found.len());
    for (i, c) in found.iter().enumerate() {
        fresh.entry(c.parsing.as_str()).or_insert(i);
    }
    let mut m = Merge::default();
    let mut taken: HashSet<usize> = HashSet::with_capacity(found.len());
    for (oi, o) in old.iter().enumerate() {
        match fresh.get(o.parsing.as_str()) {
            Some(&ni) if taken.insert(ni) => {
                let n = &found[ni];
                if same_item(o, n) {
                    m.items.push(o.clone());
                    m.from_old.push(Some(oi));
                    m.kept += 1;
                } else {
                    m.items.push(n.clone());
                    m.from_old.push(None);
                    m.changed += 1;
                }
            }
            _ => m.removed += 1,
        }
    }
    let mut seen: HashSet<&str> = old.iter().map(|o| o.parsing.as_str()).collect();
    for c in &found {
        if seen.insert(c.parsing.as_str()) {
            m.items.push(c.clone());
            m.from_old.push(None);
            m.added += 1;
        }
    }
    m
}

impl FolderView {
    /// A shell folder that is listed and on screen, read again by a merge instead of from nothing (see the module's text).
    pub(super) fn shell_merge_applies(&self) -> bool {
        matches!(self.location(), Location::Shell { parsing, .. } if !parsing.is_empty()) && self.error.is_none() && (!self.loading || !self.entries.is_empty())
    }

    /// Asks for the shell folder to be read again in the background in a moment; asks within [`MERGE_WAIT`] are one reading.
    pub(super) fn shell_merge_soon(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation;
        self.shell_merge_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MERGE_WAIT).await;
            let _ = this.update(cx, |v, cx| {
                v.shell_merge_wait = None;
                if v.generation == generation {
                    v.shell_merge_now(cx);
                }
            });
        }));
    }

    /// Reads the shell folder on a thread of its own while the list stays as it is, then puts the differences in.
    fn shell_merge_now(&mut self, cx: &mut Context<Self>) {
        let Location::Shell { parsing, .. } = self.location().clone() else { return };
        // (a listing is running: what it brings is new; once it has ended the folder is read again, as an operation may have
        // changed it after that listing read it)
        if self.loading {
            self.shell_merge_soon(cx);
            return;
        }
        let generation = self.generation;
        let cancel = self.cancel.clone();
        let asked_before = crate::image_cache::DEVICE_THUMB_REQUESTS.load(Ordering::Relaxed);
        let started = Instant::now();
        log::debug!("shell merge: reading {parsing} again in the background ({} items shown)", self.shell_items.len());
        let (tx, rx) = futures::channel::oneshot::channel::<anyhow::Result<Vec<ShellChild>>>();
        let p = parsing.clone();
        let spawned = std::thread::Builder::new().name("rf-shell-merge".into()).spawn(move || {
            let mut found = Vec::new();
            let r = rf_win::shellfolder::list(&p, &|| cancel.load(Ordering::Relaxed), &mut |batch| found.extend(batch)).map(|_| found);
            let _ = tx.send(r);
        });
        if spawned.is_err() {
            return;
        }
        self.shell_merge_task = Some(cx.spawn(async move |this, cx| {
            let Ok(found) = rx.await else { return };
            let _ = this.update(cx, |v, cx| {
                v.shell_merge_task = None;
                if v.generation != generation {
                    return;
                }
                match found {
                    Ok(found) => v.apply_shell_merge(&parsing, found, started, asked_before, cx),
                    // (the phone was unplugged or locked meanwhile: the list stays as it is, F5 can try again)
                    Err(e) => log::info!("shell merge: {parsing} could not be read again: {e:#}"),
                }
            });
        }));
    }

    fn apply_shell_merge(&mut self, parsing: &str, found: Vec<ShellChild>, started: Instant, asked_before: u64, cx: &mut Context<Self>) {
        let m = merge_shell_listing(&self.shell_items, found);
        // the pictures that failed are asked again when they are drawn; the made ones stay
        let retried = self.images.update(cx, |c, _| c.retry_failed_device_thumbs());
        self.shell_merges += 1;
        log::debug!(
            "shell merge: {parsing}: {} kept, {} added, {} changed, {} removed, {retried} failed pictures to ask again, in {} ms ({} pictures asked meanwhile)",
            m.kept,
            m.added,
            m.changed,
            m.removed,
            started.elapsed().as_millis(),
            crate::image_cache::DEVICE_THUMB_REQUESTS.load(Ordering::Relaxed).saturating_sub(asked_before)
        );
        if m.is_same() {
            remember_listing(parsing, &self.shell_items);
            if retried > 0 {
                cx.notify();
            }
            return;
        }
        let entries: Vec<Entry> = m
            .items
            .iter()
            .zip(&m.from_old)
            .map(|(c, from)| from.and_then(|i| self.entries.get(i).cloned()).unwrap_or_else(|| entry_of(c)))
            .collect();
        remember_listing(parsing, &m.items);
        self.shell_items = m.items;
        self.soft_started = started;
        self.swap_in(entries, None, None, None, cx);
    }

    /// Our own delete of a shell folder's items is over and went well: they leave the list as it stands, with the selection (less
    /// them), the cursor's place and the scrolling kept, and nothing is read again. `parsings` names them as the delete did.
    pub(crate) fn remove_shell_items(&mut self, parsings: &HashSet<String>, cx: &mut Context<Self>) {
        if !matches!(self.location(), Location::Shell { .. }) || self.shell_items.len() != self.entries.len() {
            self.refresh(cx);
            return;
        }
        // (the delete names an item by its path when it has one, else by its parsing name)
        let gone = |c: &ShellChild| parsings.contains(&c.parsing) || c.fs_path.as_ref().is_some_and(|p| parsings.contains(&*p.to_string_lossy()));
        let keep: Vec<bool> = self.shell_items.iter().map(|c| !gone(c)).collect();
        let removed = keep.iter().filter(|k| !**k).count();
        if removed == 0 {
            // (none of them is in the list: what it shows is not known, so it is read again and merged)
            self.refresh(cx);
            return;
        }
        log::debug!("shell merge: {removed} deleted items taken out of the list, nothing read again");
        let entries: Vec<Entry> = self.entries.iter().zip(&keep).filter(|(_, k)| **k).map(|(e, _)| e.clone()).collect();
        let mut k = keep.iter();
        self.shell_items.retain(|_| *k.next().unwrap_or(&true));
        if let Location::Shell { parsing, .. } = self.location().clone() {
            remember_listing(&parsing, &self.shell_items);
        }
        self.soft_started = Instant::now();
        self.swap_in(entries, None, None, None, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{kept_listing, merge_shell_listing, remember_listing};
    use rf_win::shellfolder::ShellChild;

    fn item(id: u32, name: &str, size: u64, t: i64) -> ShellChild {
        ShellChild {
            name: name.into(),
            parsing: format!(r"::{{20D04FE0-3AEA-1069-A2D8-08002B30309D}}\\\?\usb#phone\SID-{{10001,,1}}\{{{id:08X}-0000-0000-0000-000000000000}}"),
            is_folder: false,
            fs_path: None,
            size: Some(size),
            modified_ms: Some(t),
            created_ms: Some(t),
        }
    }

    #[test]
    fn a_new_reading_keeps_the_unchanged_items_and_puts_in_only_the_differences() {
        let old = vec![item(1, "a.jpg", 10, 1), item(2, "b.jpg", 20, 2), item(3, "c.jpg", 30, 3)];
        // b deleted, c changed (another size), d new; the shell gives them in another order
        let found = vec![item(4, "d.jpg", 40, 4), item(3, "c.jpg", 31, 5), item(1, "a.jpg", 10, 1)];
        let m = merge_shell_listing(&old, found);
        assert_eq!((m.kept, m.changed, m.added, m.removed), (1, 1, 1, 1));
        let names: Vec<&str> = m.items.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["a.jpg", "c.jpg", "d.jpg"], "the old items keep their places, the new ones come after them");
        assert_eq!(m.from_old, [Some(0), None, None], "only the unchanged one is taken over as it was");
        assert_eq!(m.items[1].size, Some(31), "a changed item is the new reading's");
        assert!(!m.is_same());
    }

    #[test]
    fn the_same_folder_read_again_changes_nothing() {
        let old = vec![item(1, "a.jpg", 10, 1), item(2, "b.jpg", 20, 2)];
        let m = merge_shell_listing(&old, old.iter().rev().cloned().collect());
        assert!(m.is_same());
        assert_eq!(m.from_old, [Some(0), Some(1)]);
        // an item the shell gives twice is one
        let m = merge_shell_listing(&old, vec![item(1, "a.jpg", 10, 1), item(1, "a.jpg", 10, 1), item(2, "b.jpg", 20, 2)]);
        assert!(m.is_same(), "{m:?}");
        assert_eq!(m.items.len(), 2);
        // an empty folder read again, and everything gone
        assert!(merge_shell_listing(&[], Vec::new()).is_same());
        let gone = merge_shell_listing(&old, Vec::new());
        assert_eq!((gone.removed, gone.items.len()), (2, 0));
    }

    #[test]
    fn a_folder_left_and_come_back_to_shows_its_last_listing() {
        let a = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#phone-test-kept\SID-1\{0009}";
        assert!(kept_listing(a).is_none());
        remember_listing(a, &[item(1, "a.jpg", 10, 1)]);
        remember_listing(a, &[item(1, "a.jpg", 10, 1), item(2, "b.jpg", 20, 2)]);
        let kept = kept_listing(&a.to_uppercase()).expect("kept, found without regard to case");
        assert_eq!(kept.len(), 2, "the last one");
        for i in 0..super::KEPT_FOLDERS {
            remember_listing(&format!("{a}-other-{i}"), &[]);
        }
        assert!(kept_listing(a).is_none(), "the oldest goes beyond the limit");
    }
}
