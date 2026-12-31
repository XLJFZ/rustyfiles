//! Files opened from an archive and saved again (issue 6454): the program that opened one writes to its temp copy, and nothing
//! brought the change back, so it was lost without a word. While the copies are there their folders are watched; a copy that was
//! saved is asked about once ("Save the change in the archive too?"), and after a yes its later saves go into the archive as well.
//!
//! Not followed: a member of an archive inside an archive, a format that cannot be written (both are read only here), and a name
//! more than one member has (writing the one back would take the others out).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, SystemTime};

use futures::StreamExt as _;
use gpui::App;

use crate::t;

/// A pause this long after the last write counts as "saved": programs write in several steps, or write a new file and rename it.
const SAVED_AFTER: Duration = Duration::from_millis(800);

/// What tells one state of a file from another.
type Stamp = (Option<SystemTime>, u64);

/// A file taken out of an archive to be opened.
#[derive(Debug, Clone)]
pub(crate) struct Opened {
    copy: PathBuf,
    archive: PathBuf,
    /// The folder in the archive it came from.
    inner_dir: PathBuf,
    /// The member as it was taken out, or as it was last written back: a save goes to that one only, whatever is at its place by then.
    was: Arc<Mutex<rf_archive::Member>>,
    /// The copy as it was taken out, or as it last went into the archive.
    stamp: Stamp,
    /// Its changes go into the archive (asked once).
    agreed: bool,
}

fn stamp(copy: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(copy).ok().filter(|m| m.is_file())?;
    Some((m.modified().ok(), m.len()))
}

/// The files among `copies` (what `paths` were taken out as, in order) whose changes could be written back. Asks the disk.
pub(crate) fn opened(paths: &[PathBuf], copies: &[PathBuf]) -> Vec<Opened> {
    paths
        .iter()
        .zip(copies)
        .filter(|(path, copy)| path != copy)
        .filter_map(|(path, copy)| {
            let (archive, inner) = crate::archive_view::split(path)?;
            // (the copy is the member's: it has its name, or the one it gets where Windows cannot use that)
            let written = rf_archive::written_as(&inner.to_string_lossy())?;
            if written.file_name()? != copy.file_name()? || !rf_archive::is_editable(&archive) || crate::archive_view::nested_place(&archive, &inner) {
                return None;
            }
            let inner_dir = inner.parent().map(Path::to_path_buf).unwrap_or_default();
            let stamp = stamp(copy)?;
            let was = rf_archive::member(&archive, &inner.to_string_lossy(), &crate::archive_view::options(&archive))
                .map_err(|e| log::warn!("archive: the opened copy is not followed: {e:#}"))
                .ok()??;
            // (the archive was replaced between the two looks at it)
            if was.size() != stamp.1 {
                return None;
            }
            Some(Opened { copy: copy.clone(), archive, inner_dir, was: Arc::new(Mutex::new(was)), stamp, agreed: false })
        })
        .collect()
}

/// The places in `files` of the copies that are not as they were. A copy that is not there right now (a program writes the new
/// version beside it and renames) is no change.
fn changed(files: &[Opened], now: impl Fn(&Path) -> Option<Stamp>) -> Vec<usize> {
    files.iter().enumerate().filter(|(_, f)| now(&f.copy).is_some_and(|s| s != f.stamp)).map(|(i, _)| i).collect()
}

/// The one watch over the folder every copy is taken out into, and who is told of a change in it.
///
/// WHY one: each opened file had a watch of its own on its own folder, which is a thread each, and it lived until the folder was
/// cleaned away two days later: a day of opening files from archives left a hundred threads behind.
static WATCH: Mutex<Weak<rf_win::watch::DirWatch>> = Mutex::new(Weak::new());
static TOLD: Mutex<Vec<futures::channel::mpsc::UnboundedSender<()>>> = Mutex::new(Vec::new());

/// The shared watch (kept as long as somebody holds it) and what it tells. `None`: Windows refused it, look from time to time.
fn listen() -> (Option<Arc<rf_win::watch::DirWatch>>, futures::channel::mpsc::UnboundedReceiver<()>) {
    let (tx, rx) = futures::channel::mpsc::unbounded::<()>();
    TOLD.lock().unwrap_or_else(PoisonError::into_inner).push(tx);
    let mut kept = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(watch) = kept.upgrade() {
        return (Some(watch), rx);
    }
    let tell = || TOLD.lock().unwrap_or_else(PoisonError::into_inner).retain(|tx| tx.unbounded_send(()).is_ok());
    match rf_win::watch::watch_dir_tree(&crate::archive_view::temp_root(), SAVED_AFTER, tell) {
        Ok(watch) => {
            let watch = Arc::new(watch);
            *kept = Arc::downgrade(&watch);
            (Some(watch), rx)
        }
        Err(e) => {
            log::warn!("archive: the opened copies are not watched, they are looked at every few seconds: {e:#}");
            (None, rx)
        }
    }
}

/// Watches the copies `files` gives (sent once they are taken out) until their folders are cleaned away or nothing is left to ask.
pub(crate) fn follow(cx: &mut App, files: futures::channel::oneshot::Receiver<Vec<Opened>>) {
    cx.spawn(async move |cx| {
        let Ok(mut files) = files.await else { return };
        if files.is_empty() {
            return;
        }
        let mut dirs: Vec<PathBuf> = files.iter().filter_map(|f| f.copy.parent().map(Path::to_path_buf)).collect();
        dirs.sort();
        dirs.dedup();
        let (watch, mut rx) = cx.background_executor().spawn(async { listen() }).await;
        // (a program that saved before the watch stood told nobody: one look without being told)
        let mut first = true;
        loop {
            if std::mem::take(&mut first) {
                cx.background_executor().timer(SAVED_AFTER).await;
            } else if watch.is_none() {
                cx.background_executor().timer(Duration::from_secs(3)).await;
            } else if rx.next().await.is_none() {
                return;
            }
            let look = files.clone();
            let places = dirs.clone();
            let (changes, gone) = cx.background_executor().spawn(async move { (changed(&look, stamp), places.iter().all(|d| !d.exists())) }).await;
            if gone {
                return;
            }
            let mut refused = Vec::new();
            for i in changes {
                if !files[i].agreed {
                    match ask(&files[i], cx).await {
                        Some(true) => files[i].agreed = true,
                        Some(false) => {
                            refused.push(i);
                            continue;
                        }
                        // (no window to ask in: asked at the next save)
                        None => continue,
                    }
                }
                // (it may have been saved again while the question was open: what goes in now is the newest)
                let copy = files[i].copy.clone();
                let Some(now) = cx.background_executor().spawn(async move { stamp(&copy) }).await else { continue };
                files[i].stamp = now;
                let f = files[i].clone();
                cx.update(|cx| crate::archive_view::put_back(cx, f.archive, f.inner_dir, f.copy, f.was));
            }
            for i in refused.into_iter().rev() {
                files.remove(i);
            }
            if files.is_empty() {
                return;
            }
        }
    })
    .detach();
}

/// Asks in a main window whether the saved copy goes into the archive. `None`: there is no window to ask in.
async fn ask(f: &Opened, cx: &mut gpui::AsyncApp) -> Option<bool> {
    // (there is one dialog at a time: a new one would put away the question that is being answered)
    while cx.update(|cx| crate::prompt::is_open(cx)) {
        cx.background_executor().timer(Duration::from_millis(500)).await;
    }
    let archive = rf_core::history::display_name(&f.archive);
    let name = rf_core::history::display_name(&f.copy);
    let message = t!("“{name}” değiştirildi. Değişiklik “{archive}” arşivine de kaydedilsin mi? Bu dosyanın sonraki kayıtları da arşive yazılır.")
        .replace("{name}", &name)
        .replace("{archive}", &archive);
    let answer = cx.update(|cx| {
        let w = crate::status_center::main_window_in_front(cx)?;
        w.update(cx, |_, window, cx| crate::prompt::ask(archive, message, window, cx)).ok()
    })?;
    Some(answer.await.unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::{Opened, changed, opened, stamp};
    use std::path::{Path, PathBuf};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-archive-edits-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// `a.zip` in `d` with `notes.txt` ("one") in it.
    fn zip_of_notes(d: &Path) -> (PathBuf, PathBuf) {
        let file = d.join("notes.txt");
        std::fs::write(&file, "one").unwrap();
        let archive = d.join("a.zip");
        rf_archive::compress(&[file.clone()], &archive, rf_archive::Format::Zip, 5, &mut |_| {}, &|| false).unwrap();
        (file, archive)
    }

    #[test]
    fn a_saved_copy_is_a_change_and_one_that_is_away_is_not() {
        let d = dir("change");
        let (_, archive) = zip_of_notes(&d);
        let was = rf_archive::member(&archive, "notes.txt", &Default::default()).unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&d);
        let f = |copy: &str, len| Opened {
            copy: copy.into(),
            archive: "a.zip".into(),
            inner_dir: "".into(),
            was: std::sync::Arc::new(std::sync::Mutex::new(was.clone())),
            stamp: (None, len),
            agreed: false,
        };
        let files = [f("one", 1), f("two", 2), f("three", 3)];
        let now = |p: &Path| match p.to_str().unwrap() {
            "one" => Some((None, 1)),
            "two" => Some((None, 5)),
            _ => None,
        };
        assert_eq!(changed(&files, now), [1]);
    }

    #[test]
    fn only_a_member_that_can_be_written_back_is_followed() {
        let d = dir("followed");
        let (file, archive) = zip_of_notes(&d);
        let copy = d.join("out").join("notes.txt");
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        std::fs::write(&copy, "one").unwrap();
        let member = archive.join("notes.txt");
        let got = opened(&[member.clone(), file.clone()], &[copy.clone(), file.clone()]);
        assert_eq!(got.len(), 1, "a file that was on the disk already is not an archive's");
        assert_eq!((got[0].copy.as_path(), got[0].archive.as_path(), got[0].inner_dir.as_path()), (copy.as_path(), archive.as_path(), Path::new("")));
        assert!(changed(&got, stamp).is_empty());
        std::fs::write(&copy, "one and two").unwrap();
        assert_eq!(changed(&got, stamp), [0]);
        // under another name it is not the member's copy
        let other = d.join("out").join("notes_.txt");
        std::fs::write(&other, "one").unwrap();
        assert!(opened(&[member], &[other]).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The copy of `app 10:30.log` is called `app 10_30.log`: what is saved in it must be asked about as well.
    #[test]
    #[cfg(windows)]
    fn a_copy_windows_names_otherwise_is_followed() {
        use std::io::Write as _;
        let d = dir("renamed");
        let archive = d.join("a.zip");
        let mut w = rf_archive::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        w.start_file("app 10:30.log", rf_archive::SimpleFileOptions::default()).unwrap();
        w.write_all(b"one").unwrap();
        w.finish().unwrap();
        let member = archive.join("app 10:30.log");
        let copies = crate::archive_view::extract_items(std::slice::from_ref(&member), &|| false, &mut |_| {}).unwrap();
        let got = opened(&[member], &copies);
        assert_eq!(got.len(), 1);
        std::fs::write(&copies[0], "one and two").unwrap();
        assert_eq!(changed(&got, stamp), [0]);
        let _ = std::fs::remove_dir_all(copies[0].parent().unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }
}
