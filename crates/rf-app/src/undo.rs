//! Undo (Ctrl+Z) and redo (Ctrl+Y) for operations done in rustyfiles. The shell's own undo
//! stack is not scriptable, so we record what each operation did and run the inverse.

use crate::t;
use crate::status_center::DeleteHistory;
use std::path::PathBuf;

use gpui::*;
use parking_lot::Mutex;
use rf_win::fileops::{Names, Transfer};

#[derive(Debug, Clone)]
pub enum UndoOp {
    Renamed { from: PathBuf, to: PathBuf },
    /// Several items of `dir` renamed by one command, as (old, new) names. One record: undone one by one, a new name could still be
    /// taken by the next item, and a large batch pushed everything else off the stack (issue 5265).
    RenamedAll { dir: PathBuf, pairs: Vec<(String, String)> },
    Created { path: PathBuf },
    /// Several items made by one command (the shortcuts of "Paste shortcut" or "Create shortcut"): one Ctrl+Z takes them all away.
    CreatedAll { paths: Vec<PathBuf> },
    /// (source, result) pairs reported by the shell.
    Transferred { kind: Transfer, pairs: Vec<(PathBuf, PathBuf)> },
    /// (original path, path inside the Recycle Bin)
    Recycled { pairs: Vec<(PathBuf, PathBuf)> },
    /// "Flatten folder" on `dir`.
    Flattened { dir: PathBuf, rec: crate::ops::Flattened },
    /// One run of the folder organizer (all its moves, renames and recycled files).
    Organized { rec: crate::organizer::Record },
}

static HISTORY: Mutex<History> = Mutex::new(History { undo: Vec::new(), redo: Vec::new(), pending: None });
const MAX: usize = 50;

#[derive(Default)]
struct History {
    undo: Vec<UndoOp>,
    redo: Vec<UndoOp>,
    pending: Option<Replay>,
}

#[derive(Clone, Copy)]
enum Replay {
    Undo,
    Redo,
    Superseded,
}

impl History {
    fn push_undo(&mut self, op: UndoOp) {
        self.undo.push(op);
        if self.undo.len() > MAX {
            self.undo.remove(0);
        }
    }

    fn push(&mut self, op: UndoOp) {
        self.redo.clear();
        // An undo finishing later must not bring back redo after a new edit.
        if matches!(self.pending, Some(Replay::Undo)) {
            self.pending = Some(Replay::Superseded);
        }
        self.push_undo(op);
    }

    fn begin(&mut self, action: Replay) -> Option<UndoOp> {
        if self.pending.is_some() {
            return None;
        }
        let op = match action {
            Replay::Undo => self.undo.pop()?,
            Replay::Redo => self.redo.pop()?,
            Replay::Superseded => return None,
        };
        if matches!(op, UndoOp::Recycled { .. } | UndoOp::Renamed { .. } | UndoOp::RenamedAll { .. }) {
            self.pending = Some(action);
        } else if matches!(action, Replay::Redo) {
            self.push_undo(op.clone());
        } else if !matches!(op, UndoOp::Created { .. } | UndoOp::CreatedAll { .. }) {
            self.redo.push(op.clone());
        }
        Some(op)
    }

    fn finish(&mut self, pairs: Vec<(PathBuf, PathBuf)>) {
        self.publish((!pairs.is_empty()).then_some(UndoOp::Recycled { pairs }));
    }

    fn publish(&mut self, op: Option<UndoOp>) {
        let action = self.pending.take();
        let Some(mut op) = op else { return };
        match action {
            Some(Replay::Undo) => {
                // Renames report the direction they ran. Redo needs the opposite direction,
                // and only for the names Undo really restored (issue 5265).
                match &mut op {
                    UndoOp::Renamed { from, to } => std::mem::swap(from, to),
                    UndoOp::RenamedAll { pairs, .. } => {
                        for (from, to) in pairs {
                            std::mem::swap(from, to);
                        }
                    }
                    _ => {}
                }
                self.redo.push(op);
            }
            Some(Replay::Redo) => self.push_undo(op),
            _ => {}
        }
    }
}

// The worker can return early or be dropped before it starts. Either way, release
// the history and publish only the items it actually moved.
#[derive(Default)]
pub(crate) struct RecycleReplay {
    pairs: Vec<(PathBuf, PathBuf)>,
}

impl RecycleReplay {
    pub(crate) fn moved(&mut self, pairs: Vec<(PathBuf, PathBuf)>) {
        self.pairs = pairs;
    }
}

impl Drop for RecycleReplay {
    fn drop(&mut self) {
        HISTORY.lock().finish(std::mem::take(&mut self.pairs));
    }
}

#[derive(Default)]
struct RenameReplay(Option<UndoOp>);

impl RenameReplay {
    fn renamed(&mut self, op: UndoOp) {
        self.0 = Some(op);
    }
}

impl Drop for RenameReplay {
    fn drop(&mut self) {
        HISTORY.lock().publish(self.0.take());
    }
}

pub fn push(op: UndoOp) {
    HISTORY.lock().push(op);
}

/// A short name for what an operation did, for a menu entry that says what it would undo ("Geri al: Silme").
fn label(op: &UndoOp) -> &'static str {
    match op {
        UndoOp::Renamed { .. } | UndoOp::RenamedAll { .. } => t!("Yeniden adlandırma"),
        UndoOp::Created { .. } | UndoOp::CreatedAll { .. } => t!("Oluşturma"),
        UndoOp::Transferred { kind: Transfer::Copy, .. } => t!("Kopyalama"),
        UndoOp::Transferred { kind: Transfer::Move, .. } => t!("Taşıma"),
        UndoOp::Recycled { .. } => t!("Silme"),
        UndoOp::Flattened { .. } => t!("Klasörü düzleştirme"),
        UndoOp::Organized { .. } => t!("Düzenleme"),
    }
}

/// What Ctrl+Z would undo now and what Ctrl+Y would redo (`None`: nothing).
pub fn next_labels() -> (Option<&'static str>, Option<&'static str>) {
    let h = HISTORY.lock();
    if h.pending.is_some() { return (None, None); }
    (h.undo.last().map(label), h.redo.last().map(label))
}

/// Reverses the most recent operation (in the background, through the Status Center).
pub fn undo(cx: &mut App) {
    let Some(op) = HISTORY.lock().begin(Replay::Undo) else { return };
    undo_op(op, cx);
}

/// Whether the most recent operation is a copy, move or recycle that made `path` (a copy or
/// move's new item, or the item's place in the Recycle Bin). The cards that offer "Geri al" ask
/// this: the button undoes the top of the stack, so it must be their own operation's record.
pub fn last_made(path: &std::path::Path) -> bool {
    let h = HISTORY.lock();
    h.pending.is_none() && top_made(&h.undo, path)
}

fn top_made(stack: &[UndoOp], path: &std::path::Path) -> bool {
    match stack.last() {
        Some(UndoOp::Transferred { pairs, .. } | UndoOp::Recycled { pairs }) => pairs.iter().any(|(_, made)| made == path),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    // (not `use super::*`: the toolkit's glob brings an attribute named `test` that shadows the real one)
    use super::{History, PathBuf, Replay, Transfer, UndoOp, by_folder, top_made};

    fn recycled(name: &str, bin: &str) -> (PathBuf, PathBuf) {
        (name.into(), bin.into())
    }

    #[test]
    fn a_second_undo_uses_the_new_bin_entry_and_only_items_actually_moved() {
        let mut h = History::default();
        let a = recycled("one", "$RA");
        let b = recycled("two", "$RB");
        let c = recycled("one", "$RC");
        h.push(UndoOp::Recycled { pairs: vec![a.clone(), b] });
        h.begin(Replay::Undo).unwrap();
        assert!(h.begin(Replay::Redo).is_none());
        // The second path was occupied. The shell cannot tell us where it went.
        h.finish(vec![a.clone()]);
        let Some(UndoOp::Recycled { pairs }) = h.begin(Replay::Redo) else { panic!() };
        assert_eq!(pairs, vec![a]);
        assert!(h.begin(Replay::Undo).is_none());
        h.finish(vec![c.clone()]);
        let Some(UndoOp::Recycled { pairs }) = h.begin(Replay::Undo) else { panic!() };
        assert_eq!(pairs, vec![c]);
        h.finish(Vec::new());
        assert!(h.begin(Replay::Redo).is_none(), "a failed restore cannot delete a replacement");
    }

    #[test]
    fn a_failed_redelete_does_not_undo_a_consumed_bin_entry() {
        let mut h = History::default();
        let a = recycled("one", "$RA");
        h.push(UndoOp::Recycled { pairs: vec![a.clone()] });
        h.begin(Replay::Undo).unwrap();
        h.finish(vec![a]);
        h.begin(Replay::Redo).unwrap();
        h.finish(Vec::new());
        assert!(h.begin(Replay::Undo).is_none());
    }

    #[test]
    fn a_new_edit_during_restore_still_clears_redo() {
        let mut h = History::default();
        let a = recycled("one", "$RA");
        h.push(UndoOp::Recycled { pairs: vec![a.clone()] });
        h.begin(Replay::Undo).unwrap();
        h.push(UndoOp::Created { path: "another".into() });
        h.finish(vec![a]);
        assert!(h.begin(Replay::Redo).is_none());
        assert!(matches!(h.begin(Replay::Undo), Some(UndoOp::Created { .. })));
    }

    #[test]
    fn redo_leaves_a_replacement_alone_after_a_partial_rename_undo() {
        let mut h = History::default();
        let batch = |pairs| UndoOp::RenamedAll { dir: "folder".into(), pairs };
        let a = ("a.txt".to_string(), "1.txt".to_string());
        let b = ("b.txt".to_string(), "2.txt".to_string());
        h.push(batch(vec![a.clone(), b]));
        h.begin(Replay::Undo).unwrap();
        assert!(h.begin(Replay::Redo).is_none());
        // 2.txt was moved elsewhere and a different file now has the name b.txt.
        h.publish(Some(batch(vec![("1.txt".into(), "a.txt".into())])));
        let Some(UndoOp::RenamedAll { pairs, .. }) = h.begin(Replay::Redo) else { panic!() };
        assert_eq!(pairs, vec![a.clone()]);
        h.publish(Some(batch(pairs)));
        let Some(UndoOp::RenamedAll { pairs, .. }) = h.begin(Replay::Undo) else { panic!() };
        assert_eq!(pairs, vec![a]);
        h.publish(None);
        assert!(h.begin(Replay::Redo).is_none());
    }

    #[test]
    fn a_failed_single_rename_does_not_offer_the_inverse() {
        let mut h = History::default();
        h.push(UndoOp::Renamed { from: "a".into(), to: "b".into() });
        h.begin(Replay::Undo).unwrap();
        h.publish(Some(UndoOp::Renamed { from: "b".into(), to: "a".into() }));
        let Some(UndoOp::Renamed { from, to }) = h.begin(Replay::Redo) else { panic!() };
        assert_eq!((from, to), ("a".into(), "b".into()));
        h.publish(None);
        assert!(h.begin(Replay::Undo).is_none());
    }

    #[test]
    fn a_moved_item_goes_back_under_its_own_name() {
        let p = |s: &str| PathBuf::from(s);
        let pairs = [("a/photo.jpg", "b/photo (2).jpg"), ("a/kept.jpg", "b/kept.jpg"), ("c/note.txt", "b/note as asked.txt"), ("::{phone}/id1", "b/IMG.jpg")];
        let groups = by_folder(pairs.iter().map(|(was, is)| (p(is), p(was))));
        let (items, names) = &groups[&p("a")];
        assert_eq!(*items, vec![p("b/photo (2).jpg"), p("b/kept.jpg")]);
        assert_eq!(names.len(), 1, "only an item whose name changed gets one");
        assert_eq!(names[&p("b/photo (2).jpg")], "photo.jpg");
        assert_eq!(groups[&p("c")].1[&p("b/note as asked.txt")], "note.txt");
        assert!(groups[&p("::{phone}")].1.is_empty(), "a phone's id is not a name");
        // and Redo takes it to the name it was given there
        let again = by_folder(pairs.iter().map(|(was, is)| (p(was), p(is))));
        assert_eq!(again[&p("b")].1[&p("a/photo.jpg")], "photo (2).jpg");
        assert_eq!(again[&p("b")].1.len(), 2);
    }

    #[test]
    fn only_items_that_moved_take_their_tags_along() {
        let dir = std::env::temp_dir().join(format!("rf-undo-arrived-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pair = |a: &str, b: &str| (dir.join(a), dir.join(b));
        for name in ["moved to", "stayed", "taken", "taken to"] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        let pairs = vec![pair("moved", "moved to"), pair("stayed", "stayed to"), pair("taken", "taken to"), pair("gone", "gone to")];
        assert_eq!(super::arrived(pairs), [pair("moved", "moved to")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_undo_button_of_a_card_needs_its_own_record_on_top_of_the_stack() {
        let made = PathBuf::from(r"C:\rf-test-card\made.bin");
        let copy = UndoOp::Transferred { kind: Transfer::Copy, pairs: vec![(PathBuf::from(r"C:\rf-test-card\src.bin"), made.clone())] };
        let bin = UndoOp::Recycled { pairs: vec![(PathBuf::from(r"C:\rf-test-card\gone.bin"), PathBuf::from(r"C:\$Recycle.Bin\S-1\$R123.bin"))] };
        assert!(!top_made(&[], &made), "an empty stack");
        assert!(top_made(&[copy.clone()], &made));
        assert!(!top_made(&[copy.clone()], std::path::Path::new(r"C:\rf-test-card\src.bin")), "the source is not what the copy made");
        assert!(top_made(std::slice::from_ref(&bin), std::path::Path::new(r"C:\$Recycle.Bin\S-1\$R123.bin")));
        // a newer operation on top: the button would undo that one instead
        assert!(!top_made(&[copy.clone(), UndoOp::Created { path: PathBuf::from(r"C:\rf-test-card\other") }], &made));
        assert!(top_made(&[bin, copy], &made));
    }
}

/// Takes one folder organizer run off the undo stack (the "Geri al" button of its Status Center row
/// undoes it itself) and keeps it for Ctrl+Y. False when it is not on the stack: it ran by itself, or
/// 50 newer operations have pushed it off, or it was undone already.
pub fn forget_organized(token: u64) -> bool {
    let mut h = HISTORY.lock();
    let Some(i) = h.undo.iter().rposition(|op| matches!(op, UndoOp::Organized { rec } if rec.token == token)) else { return false };
    let op = h.undo.remove(i);
    h.redo.push(op);
    true
}

/// (where an item is, where it goes) pairs by the folder they go to, with the new name of each item that does not go there under
/// the one it has now. WHY (issue 5266): "Keep both" and "Copy as…" name the arriving item, and a transfer told only the folder
/// left that name on it.
fn by_folder(pairs: impl Iterator<Item = (PathBuf, PathBuf)>) -> std::collections::BTreeMap<PathBuf, (Vec<PathBuf>, Names)> {
    let mut groups: std::collections::BTreeMap<PathBuf, (Vec<PathBuf>, Names)> = Default::default();
    for (now, to) in pairs {
        let Some(parent) = to.parent() else { continue };
        let (items, names) = groups.entry(parent.to_path_buf()).or_default();
        // (a phone's paths end in an id, not in a name)
        if to.file_name() != now.file_name() && !crate::status_center::is_shell_name(&now) && !crate::status_center::is_shell_name(&to) {
            if let Some(name) = to.file_name() {
                names.insert(now.clone(), name.into());
            }
        }
        items.push(now);
    }
    groups
}

/// The renames that take a batch back.
pub(crate) fn reversed(pairs: &[(String, String)]) -> Vec<(String, String)> {
    pairs.iter().map(|(old, new)| (new.clone(), old.clone())).collect()
}

fn rename_batch(title: &str, dir: PathBuf, pairs: Vec<(String, String)>, cx: &mut App) {
    let mut replay = RenameReplay::default();
    start_rename(cx, format!("{title} {}", crate::i18n::items(pairs.len())), move |_| {
        let (done, errors) = crate::bulk_rename::rename_all(&dir, &pairs);
        let r = if errors.is_empty() { Ok(true) } else { Err(anyhow::anyhow!(errors.join("\n"))) };
        let paths = crate::bulk_rename::in_folder(&dir, &done);
        if !done.is_empty() {
            replay.renamed(UndoOp::RenamedAll { dir, pairs: done });
        }
        (paths, r)
    });
}

/// The pairs whose item is at its new place on the disk and no longer at its old one: what an Undo or a Redo that skips some of its
/// items did move.
pub(crate) fn arrived(pairs: Vec<(PathBuf, PathBuf)>) -> Vec<(PathBuf, PathBuf)> {
    let there = |p: &PathBuf| std::fs::symlink_metadata(rf_win::wide::exact(p)).is_ok();
    pairs.into_iter().filter(|(from, to)| there(to) && !there(from)).collect()
}

/// Runs renames and moves, the first time or by an Undo or a Redo. `work` gives back the (old, new) paths of what it renamed or moved:
/// the tags follow those.
pub(crate) fn start_rename(cx: &mut App, title: String, work: impl FnOnce(&rf_win::fileops::Tracker) -> (Vec<(PathBuf, PathBuf)>, anyhow::Result<bool>) + Send + 'static) {
    let renamed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let done = renamed.clone();
    crate::status_center::start_with(
        cx,
        title,
        move |t| {
            let (pairs, r) = work(&t);
            *done.lock().unwrap() = pairs;
            r
        },
        Some(Box::new(move |_, cx| {
            let pairs = renamed.lock().unwrap();
            crate::tags::renamed(cx, &pairs);
            crate::places::pins_follow_batch(cx, &pairs);
        })),
    );
}

fn rename_one(title: &str, from: PathBuf, to: PathBuf, cx: &mut App) {
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut replay = RenameReplay::default();
    start_rename(cx, format!("{title} {name}"), move |_| {
        let r = rf_win::fileops::rename_back(&from, &name);
        if matches!(r, Ok(true)) {
            replay.renamed(UndoOp::Renamed { from: from.clone(), to: to.clone() });
            (vec![(from, to)], r)
        } else {
            (Vec::new(), r)
        }
    });
}

fn undo_op(op: UndoOp, cx: &mut App) {
    match op {
        UndoOp::RenamedAll { dir, pairs } => rename_batch(t!("Geri alınıyor: yeniden adlandırma →"), dir, reversed(&pairs), cx),
        UndoOp::Renamed { from, to } => rename_one(t!("Geri alınıyor: yeniden adlandırma →"), to, from, cx),
        UndoOp::Created { path } => crate::status_center::delete_ex(cx, vec![path], false, DeleteHistory::Ignore),
        UndoOp::CreatedAll { paths } => crate::status_center::delete_ex(cx, paths, false, DeleteHistory::Ignore),
        UndoOp::Transferred { kind: Transfer::Copy, pairs } => {
            crate::status_center::delete_ex(cx, pairs.into_iter().map(|(_, dst)| dst).collect(), false, DeleteHistory::Ignore)
        }
        UndoOp::Transferred { kind: Transfer::Move, pairs } => {
            // Move everything back, grouped by original folder.
            for (dir, (items, names)) in by_folder(pairs.into_iter().map(|(src, dst)| (dst, src))) {
                crate::status_center::transfer_replayed(cx, Transfer::Move, items, dir, names);
            }
        }
        UndoOp::Recycled { pairs } => {
            let mut replay = RecycleReplay::default();
            let n = pairs.len();
            let back = std::sync::Arc::new(Mutex::new(Vec::<PathBuf>::new()));
            let came = back.clone();
            crate::status_center::start_with(cx, format!("{} {}", t!("Geri dönüşüm kutusundan geri yükleniyor:"), crate::i18n::items(n)), move |t| {
                // each item moved back by us, one at a time and cancellable (issue 571: the shell's verb could wait for ever)
                let cancel = t.cancel.clone();
                let r = rf_win::recycle::restore_moved(&pairs, &|| cancel.load(std::sync::atomic::Ordering::Relaxed));
                // The shell can skip or rename a conflict without reporting the destination.
                // Never redo a delete against the unrelated file occupying its old name.
                let restored = !r.done.is_empty();
                *came.lock() = r.done.iter().map(|(orig, _)| orig.clone()).collect();
                replay.moved(r.done);
                // an item whose old place is taken goes to the shell's restore, which asks what to do
                if !r.taken.is_empty() {
                    let wanted: Vec<String> = r.taken.iter().map(|(_, bin)| bin.to_string_lossy().into_owned()).collect();
                    // (the items are found from the paths themselves; listing the whole bin asked the file system for every item, issue 2113)
                    let items = rf_win::recycle::items_by_keys(&wanted)?;
                    anyhow::ensure!(items.len() == wanted.len(), t!("öğeler geri dönüşüm kutusunda bulunamadı"));
                    rf_win::recycle::restore(&items)?;
                    came.lock().extend(crate::places::back_from_bin(&items));
                }
                anyhow::ensure!(restored || !r.taken.is_empty() || r.gone == 0, t!("öğeler geri dönüşüm kutusunda bulunamadı"));
                Ok(true)
            }, Some(Box::new(move |_, cx| crate::places::pins_return(cx, &back.lock()))));
        }
        UndoOp::Flattened { dir, rec } => {
            let name = rf_core::history::display_name(&dir);
            start_rename(cx, format!("{} {name}", t!("Geri alınıyor: düzleştirme →")), move |_| {
                let r = crate::ops::unflatten(&rec);
                (arrived(rec.moves.into_iter().map(|(old, new)| (new, old)).collect()), r)
            });
        }
        UndoOp::Organized { rec } => crate::organizer::undo_run(rec, None, cx),
    }
}

/// Repeats the last undone operation.
pub fn redo(cx: &mut App) {
    let Some(op) = HISTORY.lock().begin(Replay::Redo) else { return };
    match op {
        UndoOp::RenamedAll { dir, pairs } => rename_batch(t!("Yineleniyor: yeniden adlandırma →"), dir, pairs, cx),
        UndoOp::Renamed { from, to } => rename_one(t!("Yineleniyor: yeniden adlandırma →"), from, to, cx),
        UndoOp::Created { .. } | UndoOp::CreatedAll { .. } => {}
        UndoOp::Transferred { kind, pairs } => {
            // (under the names they had there: asked again, another answer would leave this record naming an item that is not there)
            for (dir, (items, names)) in by_folder(pairs.into_iter()) {
                crate::status_center::transfer_replayed(cx, kind, items, dir, names);
            }
        }
        UndoOp::Recycled { pairs } => {
            crate::status_center::delete_ex(cx, pairs.into_iter().map(|(orig, _)| orig).collect(), false, DeleteHistory::Redo(RecycleReplay::default()))
        }
        UndoOp::Flattened { dir, rec } => {
            let name = rf_core::history::display_name(&dir);
            start_rename(cx, format!("{} {name}", t!("Yineleniyor: düzleştirme →")), move |_| {
                let r = crate::ops::reflatten(&rec);
                (arrived(rec.moves), r)
            });
        }
        UndoOp::Organized { rec } => crate::organizer::redo_run(rec, cx),
    }
}
