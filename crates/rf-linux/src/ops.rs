//! Copy, move and permanent delete on Linux, behind `fileops`, `fastcopy` and `fastdelete` (issue 2: they were stubs that
//! failed with "not implemented"). Plain `std::fs` plus `renameat2`: there is no shell engine to hand the work to, so this is
//! the whole engine. It keeps the contract the app relies on with the Windows engine: undo pairs in `tracker.results`,
//! progress through `on_progress` and `bytes`, `Ok(false)` when the user cancelled, pause and the speed limit honoured,
//! and the conflicts asked in one list through `tracker.ask`.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::fastcopy::{Conflict, Resolve};
use crate::fileops::{Tracker, Transfer};

// ---------------------------------------------------------------------------------------------------------------------
// Copy and move
// ---------------------------------------------------------------------------------------------------------------------

/// What the walk found: files (and links) to count, bytes to show.
#[derive(Default)]
struct Totals {
    items: u32,
    bytes: u64,
}

fn measure(p: &Path, t: &mut Totals) {
    let Ok(md) = std::fs::symlink_metadata(p) else { return };
    if md.is_dir() {
        t.items += 1;
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                measure(&e.path(), t);
            }
        }
    } else {
        t.items += 1;
        t.bytes += md.len();
    }
}

/// Whether `dir` is `folder` or somewhere in it, also when a link on the way hides that. (A link is no folder: it can go anywhere.)
fn is_inside(dir: &Path, folder: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    dir.starts_with(folder) || (!folder.is_symlink() && real(dir).zip(real(folder)).is_some_and(|(d, f)| d.starts_with(f)))
}

struct Run<'a> {
    tracker: &'a Tracker,
    done_items: u32,
    total_items: u32,
    done_bytes: u64,
    total_bytes: u64,
    last_report: Option<std::time::Instant>,
    errors: Vec<String>,
}

impl Run<'_> {
    fn cancelled(&self) -> bool {
        // a paused operation waits here (the Status Center's pause button)
        while self.tracker.paused.load(Ordering::Relaxed) && !self.tracker.cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        self.tracker.cancel.load(Ordering::Relaxed)
    }
    fn step(&mut self, name: &Path) {
        self.done_items = (self.done_items + 1).min(self.total_items.max(1));
        self.last_report = Some(std::time::Instant::now());
        let label = name.file_name().map(|n| n.to_string_lossy().into_owned());
        (self.tracker.on_progress)(self.total_items.max(1), self.done_items, label);
    }
    fn add_bytes(&mut self, n: u64) {
        self.done_bytes += n;
        self.tracker.bytes.set(self.done_bytes, self.total_bytes);
    }
    /// Records a copied chunk and emits a throttled progress report (at most every 50 ms,
    /// matching Windows' `fastcopy`) so a single large file keeps updating speed, ETA and the
    /// current filename while it copies instead of stalling until the file finishes.
    fn add_chunk(&mut self, n: u64, name: &Path) {
        self.add_bytes(n);
        if self.last_report.is_none_or(|t| t.elapsed() >= Duration::from_millis(50)) {
            self.last_report = Some(std::time::Instant::now());
            let label = name.file_name().map(|n| n.to_string_lossy().into_owned());
            (self.tracker.on_progress)(self.total_items.max(1), self.done_items, label);
        }
    }
    /// Bytes that will not go through the engine after all (an item renamed instead of copied):
    /// they leave the total, so the bar stays right without the speed meter seeing them arrive at
    /// once (issue 1292: the "1.29GB/s" of a move inside one file system).
    fn drop_bytes(&mut self, n: u64) {
        self.total_bytes = self.total_bytes.saturating_sub(n).max(self.done_bytes);
        self.tracker.bytes.set(self.done_bytes, self.total_bytes);
    }
    fn fail(&mut self, p: &Path, e: &std::io::Error) {
        self.tracker.failures.lock().unwrap().push((e.raw_os_error().unwrap_or(-1), Some(p.to_path_buf())));
        self.errors.push(format!("{}: {e}", p.display()));
    }
}

/// `name (2).ext`, `name (3).ext`… the first one free in `dir`.
fn keep_both_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    free_name(dir, name, is_dir, &HashSet::new())
}

/// The same, also skipping the names `taken` already has: a plan can send several sources of one
/// name to one folder before any of them is on disk (issue 2536).
fn free_name(dir: &Path, name: &str, is_dir: bool, taken: &HashSet<&Path>) -> PathBuf {
    let (stem, ext) = if is_dir { (name, "") } else { split_ext(name) };
    for n in 2..100_000 {
        let end = if ext.is_empty() { format!(" ({n})") } else { format!(" ({n}).{ext}") };
        // (a name takes 255 bytes at most: one that leaves no room for the number is made shorter)
        let mut cut = stem.len().min(255usize.saturating_sub(end.len()));
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        let p = dir.join(format!("{}{end}", &stem[..cut]));
        if std::fs::symlink_metadata(&p).is_err() && !taken.contains(p.as_path()) {
            return p;
        }
    }
    dir.join(name)
}

fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i + 1..]),
        _ => (name, ""),
    }
}

fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

// A path that was free when we asked about conflicts can name an earlier arrival
// by the time we use it (Note.txt and note.txt on exFAT, issue 5633). Let the
// destination filesystem decide which names alias. Only Replace may reuse the
// original entry, and only while it is still the one we agreed to replace.
fn check_arrival(src: &Path, dst: &mut PathBuf, replace: Option<(u64, u64)>) -> std::io::Result<()> {
    let md = match std::fs::symlink_metadata(&*dst) {
        Ok(md) => md,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if replace == Some((md.dev(), md.ino())) {
        return Ok(());
    }
    let name = dst.file_name().unwrap_or_default().to_string_lossy();
    let next = keep_both_name(dst.parent().unwrap_or(Path::new(".")), &name, src.is_dir());
    // The numbering helper returns the original name if every suffix was taken.
    if next == *dst {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    *dst = next;
    Ok(())
}

/// A part left by an unplug or in use by another copy must survive a retry (issue 5632).
/// Claim the name and create the private file in one step. Leave room for the number within 255 bytes.
fn create_part(dst: &Path) -> std::io::Result<(PathBuf, std::fs::File)> {
    let name = dst.file_name().unwrap_or_default().to_string_lossy();
    let mut end = name.len().min(240);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let stem = &name[..end];
    for n in 0..1000 {
        let part = if n == 0 { format!(".{stem}.rf-part") } else { format!(".{stem}.{n}.rf-part") };
        let path = dst.with_file_name(part);
        match std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// What asking for a file's bytes to be on the disk came to. A file system that has no such call (some network and FUSE ones) says so;
/// every other error is a copy that did not arrive.
fn reached_the_disk(synced: std::io::Result<()>) -> std::io::Result<()> {
    match synced {
        Err(e) if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP)) => Ok(()),
        other => other,
    }
}

/// Copies one file's bytes, permissions and times; a link as a link.
fn copy_file(src: &Path, dst: &Path, run: &mut Run) -> std::io::Result<bool> {
    let md = std::fs::symlink_metadata(src)?;
    if md.file_type().is_symlink() {
        let target = std::fs::read_link(src)?;
        if exists(dst) {
            std::fs::remove_file(dst)?;
        }
        std::os::unix::fs::symlink(target, dst)?;
        return Ok(true);
    }
    // (opening a pipe waits for a program to write to it, and a device may never end)
    if !md.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "a pipe, socket or device cannot be copied"));
    }
    let from = std::fs::File::open(src)?;
    let (tmp, to) = create_part(dst)?;
    let result = write_part(src, from, to, &md, run).and_then(|finished| {
        if finished {
            std::fs::rename(&tmp, dst)?;
        }
        Ok(finished)
    });
    if !matches!(result, Ok(true)) {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn write_part(src: &Path, mut from: std::fs::File, mut to: std::fs::File, md: &std::fs::Metadata, run: &mut Run) -> std::io::Result<bool> {
    let mut buf = vec![0u8; 1 << 20];
    let limit = run.tracker.limit.load(Ordering::Relaxed);
    let started = std::time::Instant::now();
    let mut copied: u64 = 0;
    loop {
        if run.cancelled() {
            return Ok(false);
        }
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n])?;
        copied += n as u64;
        run.add_chunk(n as u64, src);
        // the speed limit from Settings (bytes per second, 0 = none)
        if limit > 0 {
            let should = Duration::from_secs_f64(copied as f64 / limit as f64);
            if let Some(wait) = should.checked_sub(started.elapsed()) {
                std::thread::sleep(wait);
            }
        }
    }
    to.set_permissions(std::fs::Permissions::from_mode(md.mode() & 0o7777))?;
    if let (Ok(a), Ok(m)) = (md.accessed(), md.modified()) {
        let _ = to.set_times(std::fs::FileTimes::new().set_accessed(a).set_modified(m));
    }
    // (a full or failing disk can tell of it only here, and a move removes the original once this has succeeded)
    reached_the_disk(to.sync_all())?;
    Ok(true)
}

// A move to another drive (or a folder merge) copies first. Remember what was
// copied, children before parents. Walking the source again to delete it also
// deleted files saved there while the copy was running.
#[derive(PartialEq)]
struct SourceVersion {
    dev: u64,
    ino: u64,
    // Removing children changes a folder's size and time. Only remove it if empty.
    file: Option<(u64, i64, i64)>,
}

impl SourceVersion {
    fn of(md: &std::fs::Metadata) -> Self {
        Self {
            dev: md.dev(),
            ino: md.ino(),
            file: (!md.is_dir()).then(|| (md.len(), md.mtime(), md.mtime_nsec())),
        }
    }

    fn remove(&self, path: &Path) -> std::io::Result<()> {
        if *self != Self::of(&std::fs::symlink_metadata(path)?) {
            return Err(std::io::Error::other("the source changed during the move"));
        }
        if self.file.is_some() { std::fs::remove_file(path) } else { std::fs::remove_dir(path) }
    }
}

/// Copies `src` (file or folder) to `dst`, merging into a folder that is there. `Ok(false)`: cancelled.
fn copy_tree(src: &Path, dst: &Path, run: &mut Run, mut copied: Option<&mut Vec<(PathBuf, SourceVersion)>>) -> bool {
    if run.cancelled() {
        return false;
    }
    let md = match std::fs::symlink_metadata(src) {
        Ok(m) => m,
        Err(e) => {
            run.fail(src, &e);
            return true;
        }
    };
    if md.is_dir() {
        let merging = dst.is_dir();
        if !merging {
            if exists(dst) {
                if let Err(e) = std::fs::remove_file(dst) {
                    run.fail(dst, &e);
                    return true;
                }
            }
            // (as closed as the source from the start, open to its owner so that it can be filled)
            if let Err(e) = std::fs::DirBuilder::new().mode(md.mode() & 0o777 | 0o700).create(dst) {
                run.fail(dst, &e);
                return true;
            }
        }
        run.step(src);
        // In a merge only children that were already here may be replaced. Take
        // their identities before the first sibling arrives (issue 5633).
        let mut entries = Vec::new();
        match std::fs::read_dir(src) {
            Ok(rd) => for e in rd {
                // (an item that could not be read is one that did not arrive: a move must not remove the folder then)
                let e = match e {
                    Ok(e) => e,
                    Err(e) => {
                        run.fail(src, &e);
                        continue;
                    }
                };
                let target = dst.join(e.file_name());
                let old = if merging {
                    std::fs::symlink_metadata(&target).ok().map(|md| (md.dev(), md.ino()))
                } else { None };
                entries.push((e.path(), target, old));
            },
            Err(e) => {
                run.fail(src, &e);
                return true;
            }
        }
        for (child, mut target, old) in entries {
            if let Err(e) = check_arrival(&child, &mut target, old) {
                run.fail(&target, &e);
                continue;
            }
            if !copy_tree(&child, &target, run, copied.as_deref_mut()) {
                return false;
            }
        }
        // The folder's date, as its files keep theirs; last, since every item put in changes it. One that was there already has its own.
        if !merging && let (Ok(a), Ok(m)) = (md.accessed(), md.modified()) {
            let times = std::fs::FileTimes::new().set_accessed(a).set_modified(m);
            let _ = std::fs::File::open(dst).and_then(|f| f.set_times(times));
        }
        let _ = std::fs::set_permissions(dst, std::fs::Permissions::from_mode(md.mode() & 0o7777));
    } else {
        if dst.is_dir() && !md.file_type().is_symlink() {
            if let Err(e) = std::fs::remove_dir_all(dst) {
                run.fail(dst, &e);
                return true;
            }
        }
        match copy_file(src, dst, run) {
            Ok(true) => run.step(src),
            Ok(false) => return false,
            Err(e) => {
                run.fail(src, &e);
                return true;
            }
        }
    }
    if let Some(copied) = copied {
        copied.push((src.to_owned(), SourceVersion::of(&md)));
    }
    true
}

fn remove_any(p: &Path) -> std::io::Result<()> {
    let md = std::fs::symlink_metadata(p)?;
    if md.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }
}

/// Whether `a` and `b` are one item: the same name in the same folder, which a link to that folder (or a second mount of it) gives
/// another path.
fn same_place(a: &Path, b: &Path) -> bool {
    let folder = |p: &Path| p.parent().and_then(|d| std::fs::metadata(d).ok()).map(|m| (m.dev(), m.ino()));
    a == b || (a.file_name() == b.file_name() && folder(a).is_some_and(|f| folder(b) == Some(f)))
}

// The temporary file was synced before the rename. On exFAT the new directory entry
// can still be lost on unplug (issue 5632). Flush the volume holding the destination
// and check that the final name is still reachable before giving up the source.
fn check_move_destination(dir: &std::fs::File, dst: &Path) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    const EXFAT_SUPER_MAGIC: u32 = 0x2011bab0;
    let mut fs = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the directory stays open and fstatfs initializes fs on success.
    unsafe {
        if libc::fstatfs(dir.as_raw_fd(), fs.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if fs.assume_init().f_type as u32 == EXFAT_SUPER_MAGIC {
            if libc::syncfs(dir.as_raw_fd()) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // exFAT's directory fsync also requests a device flush. With syncfs alone
            // an unplug still left just the part on disk after a successful rename (issue 5632).
            dir.sync_all()?;
        }
    }
    std::fs::symlink_metadata(dst)?;
    Ok(())
}

/// Copy or move `sources` into `dest_dir`. Returns like `fileops::transfer_tracked`.
pub fn transfer(kind: Transfer, sources: &[PathBuf], dest_dir: &Path, tracker: &Tracker) -> anyhow::Result<bool> {
    std::fs::create_dir_all(dest_dir)?;
    // A source inside another source (a folder and something in it, from a search result or on
    // the shelf) is moved with it: left in the list, its turn comes after the folder has taken it
    // away and the move fails with "path not found" (issue 2498).
    let kept;
    let sources = if kind == Transfer::Move {
        // Only an ancestor of this path can cover it (issues 2498 and 5636). Check those few
        // components in the selection instead of visiting every other item.
        let selected: HashSet<&Path> = sources.iter().map(PathBuf::as_path).collect();
        kept = sources.iter().filter(|s| !s.ancestors().skip(1).any(|p| selected.contains(p)))
            .cloned().collect::<Vec<_>>();
        kept.as_slice()
    } else {
        sources
    };
    // what goes where; a copy into its own folder keeps both without asking (Explorer's "- Copy")
    let mut replacements = std::collections::HashMap::new();
    let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut conflict_indices = Vec::new();
    let mut conflicts: Vec<Conflict> = Vec::new();
    for src in sources {
        let Some(name) = tracker.arriving_name(src) else { continue };
        let dst = dest_dir.join(&name);
        // (a folder merged into itself, then removed as moved, would be gone)
        if same_place(src, &dst) {
            if kind == Transfer::Move {
                continue;
            }
            let is_dir = src.is_dir();
            plan.push((src.clone(), keep_both_name(dest_dir, &name.to_string_lossy(), is_dir)));
            continue;
        }
        if is_inside(dest_dir, src) {
            anyhow::bail!("cannot put a folder inside itself: {}", src.display());
        }
        if exists(&dst) {
            conflict_indices.push(plan.len());
            let (sm, dm) = (std::fs::symlink_metadata(src).ok(), std::fs::symlink_metadata(&dst).ok());
            if let Some(md) = &dm {
                replacements.insert((src.clone(), dst.clone()), (md.dev(), md.ino()));
            }
            conflicts.push(Conflict {
                src: src.clone(),
                dst: dst.clone(),
                src_dir: sm.as_ref().is_some_and(|m| m.is_dir()),
                dst_dir: dm.as_ref().is_some_and(|m| m.is_dir()),
                src_size: sm.as_ref().map_or(0, |m| m.len()),
                dst_size: dm.as_ref().map_or(0, |m| m.len()),
                src_time: sm.and_then(|m| m.modified().ok()),
                dst_time: dm.and_then(|m| m.modified().ok()),
            });
        }
        plan.push((src.clone(), dst));
    }
    // the conflicts in one question (no question asked: the existing items are replaced, as the shell would after asking)
    if !conflicts.is_empty() {
        let answers = match &tracker.ask {
            Some(ask) => match ask(&conflicts) {
                Some(a) => a,
                None => return Ok(false),
            },
            None => vec![Resolve::Replace; conflicts.len()],
        };
        // A conflict points at its original slot (issue 5636). Discard skipped slots only once
        // all the answers are applied so the remaining indices stay valid.
        let mut skip = vec![false; plan.len()];
        for ((c, r), i) in conflicts.iter().zip(answers).zip(conflict_indices) {
            match r {
                Resolve::Replace => {
                    // A folder over a folder merges. Before removing an item of a different
                    // kind, check that it is still the one the user agreed to replace.
                    if c.src_dir != c.dst_dir {
                        let replace = replacements.remove(&plan[i]);
                        let (src, dst) = &mut plan[i];
                        check_arrival(src, dst, replace)?;
                        if *dst == c.dst && exists(dst) {
                            remove_any(dst)?;
                        }
                    }
                }
                Resolve::Skip => {
                    skip[i] = true;
                }
                Resolve::KeepBoth => {
                    replacements.remove(&plan[i]);
                    let name = c.dst.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    plan[i].1 = keep_both_name(dest_dir, &name, c.src_dir);
                }
                Resolve::As(name) => {
                    replacements.remove(&plan[i]);
                    plan[i].1 = dest_dir.join(name);
                }
            }
        }
        let mut skipped = skip.into_iter();
        plan.retain(|_| !skipped.next().unwrap());
    }

    // Two sources of one name must not end at one path: the second copy would write over the
    // first, and a move then deletes both sources (issue 2536). The first keeps the name; the
    // others are kept beside it, as "Keep both" does.
    // Borrow the final paths from the plan (issue 5636). A scan here did nearly 50 million
    // path comparisons before the first of 10,000 distinct files could be copied.
    let mut taken = HashSet::with_capacity(plan.len());
    for (src, dst) in plan.iter_mut() {
        if taken.contains(dst.as_path()) {
            let name = dst.file_name().unwrap_or_default().to_string_lossy().into_owned();
            *dst = free_name(dest_dir, &name, src.is_dir(), &taken);
        }
        taken.insert(dst.as_path());
    }
    drop(taken);

    let mut totals = Totals::default();
    for (src, _) in &plan {
        measure(src, &mut totals);
    }
    let mut run = Run { tracker, done_items: 0, total_items: totals.items, done_bytes: 0, total_bytes: totals.bytes, last_report: None, errors: Vec::new() };
    tracker.bytes.set(0, totals.bytes);
    (tracker.on_progress)(totals.items.max(1), 0, None);

    'items: for item in &mut plan {
        if run.cancelled() {
            return Ok(false);
        }
        let replace = replacements.remove(item);
        if let Err(e) = check_arrival(&item.0, &mut item.1, replace) {
            run.fail(&item.1, &e);
            continue;
        }
        let (src, dst) = &*item;
        if kind == Transfer::Move {
            // the same file system: a rename, at once (into an existing folder of the same name: merged below)
            if !dst.is_dir() || !src.is_dir() {
                // A file renamed over a file replaces it in one step on Linux, so a rename that
                // fails leaves the old file as it was; only a folder where a file goes (or the
                // other way) has to go first, or the rename cannot work at all.
                if exists(dst) && dst.is_dir() != src.is_dir() {
                    if let Err(e) = remove_any(dst) {
                        run.fail(dst, &e);
                        continue;
                    }
                }
                match std::fs::rename(src, dst) {
                    Ok(()) => {
                        let mut t = Totals::default();
                        measure(dst, &mut t);
                        run.drop_bytes(t.bytes);
                        run.done_items = run.done_items.saturating_add(t.items.saturating_sub(1));
                        run.step(dst);
                        tracker.results.lock().unwrap().push((src.clone(), dst.clone()));
                        continue;
                    }
                    Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {}
                    Err(e) => {
                        run.fail(src, &e);
                        continue;
                    }
                }
            }
        }
        // Open before writing so syncfs can report writeback errors from this copy.
        let move_dir = if kind == Transfer::Move {
            match std::fs::File::open(dest_dir) {
                Ok(dir) => Some(dir),
                Err(e) => {
                    run.fail(dest_dir, &e);
                    continue;
                }
            }
        } else {
            None
        };
        let before = run.errors.len();
        let mut copied = Vec::new();
        if !copy_tree(src, dst, &mut run, move_dir.is_some().then_some(&mut copied)) {
            return Ok(false);
        }
        if run.errors.len() != before {
            continue;
        }
        if let Some(dir) = move_dir {
            if let Err(e) = check_move_destination(&dir, dst) {
                run.fail(dst, &e);
                continue;
            }
            for (path, version) in copied {
                if run.cancelled() {
                    return Ok(false);
                }
                if let Err(e) = version.remove(&path) {
                    run.fail(&path, &e);
                    continue 'items;
                }
            }
        }
        tracker.results.lock().unwrap().push((src.clone(), dst.clone()));
    }
    if !run.errors.is_empty() {
        anyhow::bail!("{} item(s) failed:\n{}", run.errors.len(), run.errors.join("\n"));
    }
    Ok(true)
}

// ---------------------------------------------------------------------------------------------------------------------
// Delete and trash
// ---------------------------------------------------------------------------------------------------------------------

fn delete_tree(p: &Path, run: &mut Run) -> bool {
    if run.cancelled() {
        return false;
    }
    let md = match std::fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                run.fail(p, &e);
            }
            return true;
        }
    };
    if md.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            for e in rd.flatten() {
                if !delete_tree(&e.path(), run) {
                    return false;
                }
            }
        }
        if let Err(e) = std::fs::remove_dir(p) {
            run.fail(p, &e);
        }
    } else if let Err(e) = std::fs::remove_file(p) {
        run.fail(p, &e);
    } else {
        run.add_bytes(md.len());
    }
    run.step(p);
    true
}

pub fn delete_permanent(paths: &[PathBuf], tracker: &Tracker) -> anyhow::Result<bool> {
    let mut totals = Totals::default();
    for p in paths {
        measure(p, &mut totals);
    }
    let mut run = Run { tracker, done_items: 0, total_items: totals.items, done_bytes: 0, total_bytes: totals.bytes, last_report: None, errors: Vec::new() };
    for p in paths {
        if !delete_tree(p, &mut run) {
            return Ok(false);
        }
    }
    if !run.errors.is_empty() {
        anyhow::bail!("{} item(s) could not be deleted:\n{}", run.errors.len(), run.errors.join("\n"));
    }
    Ok(true)
}

/// Moves `paths` into `trash` (rf-core's freedesktop implementation), reporting each one like
/// [`delete_permanent`] does and remembering where each went in `tracker.results` (the undo record).
fn trash_into(trash: &rf_core::freedesktop_trash::Trash, paths: &[PathBuf], tracker: &Tracker) -> anyhow::Result<bool> {
    let mut totals = Totals::default();
    for p in paths {
        measure(p, &mut totals);
    }
    let mut run = Run { tracker, done_items: 0, total_items: totals.items, done_bytes: 0, total_bytes: totals.bytes, last_report: None, errors: Vec::new() };
    tracker.bytes.set(0, totals.bytes);
    (tracker.on_progress)(totals.items.max(1), 0, None);
    for p in paths {
        if run.cancelled() {
            return Ok(false);
        }
        let mut one = Totals::default();
        measure(p, &mut one);
        // one path at a time: the operation can be cancelled between two of them
        match trash.trash(std::slice::from_ref(p)).pop() {
            Some((_, Ok(dest))) => {
                tracker.results.lock().unwrap().push((p.clone(), dest));
                run.done_items = run.done_items.saturating_add(one.items.saturating_sub(1));
                run.add_bytes(one.bytes);
                run.step(p);
            }
            Some((_, Err(e))) => {
                run.fail(p, &e);
                run.step(p);
            }
            None => {}
        }
    }
    if !run.errors.is_empty() {
        anyhow::bail!("{} item(s) could not be moved to the trash:\n{}", run.errors.len(), run.errors.join("\n"));
    }
    Ok(true)
}

pub fn delete_tracked(paths: &[PathBuf], permanent: bool, tracker: &Tracker) -> anyhow::Result<bool> {
    if permanent {
        return delete_permanent(paths, tracker);
    }
    let Some(trash) = rf_core::freedesktop_trash::Trash::from_env() else {
        anyhow::bail!("no home folder: the trash cannot be found");
    };
    trash_into(&trash, paths, tracker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn tracker() -> Tracker {
        Tracker::new(Box::new(|_, _, _| {}), Arc::new(Default::default()))
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-linux-ops-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn copy_into_same_folder_keeps_both() {
        let d = scratch("same");
        std::fs::write(d.join("a.txt"), b"x").unwrap();
        let t = tracker();
        assert!(transfer(Transfer::Copy, &[d.join("a.txt")], &d, &t).unwrap());
        assert_eq!(std::fs::read(d.join("a (2).txt")).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Issue 5266: Undo of a move that kept both gives the item its own name back.
    #[test]
    fn an_item_arrives_under_the_name_asked_for() {
        let d = scratch("names5266");
        std::fs::create_dir(d.join("out")).unwrap();
        std::fs::write(d.join("photo (2).jpg"), b"mine").unwrap();
        let t = tracker();
        t.names.lock().unwrap().insert(d.join("photo (2).jpg"), "photo.jpg".into());
        assert!(transfer(Transfer::Move, &[d.join("photo (2).jpg")], &d.join("out"), &t).unwrap());
        assert_eq!(std::fs::read(d.join("out/photo.jpg")).unwrap(), b"mine");
        assert!(!d.join("photo (2).jpg").exists() && !d.join("out/photo (2).jpg").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn copy_and_move_a_tree_with_a_link() {
        let d = scratch("tree");
        std::fs::create_dir_all(d.join("src/inner")).unwrap();
        std::fs::write(d.join("src/inner/f"), b"hello").unwrap();
        std::os::unix::fs::symlink("inner/f", d.join("src/link")).unwrap();
        std::fs::create_dir(d.join("out")).unwrap();
        let t = tracker();
        assert!(transfer(Transfer::Copy, &[d.join("src")], &d.join("out"), &t).unwrap());
        assert_eq!(std::fs::read(d.join("out/src/inner/f")).unwrap(), b"hello");
        assert_eq!(std::fs::read_link(d.join("out/src/link")).unwrap(), PathBuf::from("inner/f"));
        assert_eq!(t.results.lock().unwrap().len(), 1);
        std::fs::create_dir(d.join("moved")).unwrap();
        assert!(transfer(Transfer::Move, &[d.join("src")], &d.join("moved"), &tracker()).unwrap());
        assert!(!d.join("src").exists());
        assert!(d.join("moved/src/inner/f").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Issue 1292: a move inside one file system is a rename, so no byte goes through the engine.
    /// Counting them as done at once makes the speed read as gigabytes a second.
    #[test]
    fn a_move_by_rename_reports_no_bytes_arriving_at_once() {
        let d = scratch("rename-bytes");
        std::fs::create_dir(d.join("out")).unwrap();
        std::fs::write(d.join("big.bin"), vec![0u8; 2 * 1024 * 1024]).unwrap();
        let t = tracker();
        assert!(transfer(Transfer::Move, &[d.join("big.bin")], &d.join("out"), &t).unwrap());
        assert!(d.join("out/big.bin").exists());
        let (done, total) = t.bytes.get();
        assert_eq!((done, total), (0, 0), "a rename writes nothing: neither the speed nor the bytes left may count it");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The destination is a link to the folder the items are in already.
    #[test]
    fn a_folder_moved_to_where_it_is_through_a_link_stays() {
        let d = scratch("through-link");
        std::fs::create_dir_all(d.join("docs/work")).unwrap();
        std::fs::write(d.join("docs/work/a.txt"), b"mine").unwrap();
        std::os::unix::fs::symlink(d.join("docs"), d.join("link")).unwrap();
        assert!(transfer(Transfer::Move, &[d.join("docs/work")], &d.join("link"), &tracker()).unwrap());
        assert_eq!(std::fs::read(d.join("docs/work/a.txt")).unwrap(), b"mine");
        // a copy keeps both, as it does in the folder itself
        assert!(transfer(Transfer::Copy, &[d.join("docs/work")], &d.join("link"), &tracker()).unwrap());
        assert_eq!(std::fs::read(d.join("docs/work (2)/a.txt")).unwrap(), b"mine");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn conflicts_are_asked_and_skip_is_kept() {
        let d = scratch("conflict");
        std::fs::create_dir(d.join("out")).unwrap();
        std::fs::write(d.join("a"), b"new").unwrap();
        std::fs::write(d.join("out/a"), b"old").unwrap();
        let mut t = tracker();
        t.ask = Some(Box::new(|c| {
            assert_eq!(c.len(), 1);
            Some(vec![Resolve::Skip])
        }));
        assert!(transfer(Transfer::Copy, &[d.join("a")], &d.join("out"), &t).unwrap());
        assert_eq!(std::fs::read(d.join("out/a")).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_is_not_copied_into_itself_through_a_link() {
        let d = scratch("into-itself");
        std::fs::create_dir_all(d.join("docs/sub")).unwrap();
        std::os::unix::fs::symlink(d.join("docs/sub"), d.join("link")).unwrap();
        assert!(transfer(Transfer::Copy, &[d.join("docs")], &d.join("link"), &tracker()).is_err());
        assert_eq!(std::fs::read_dir(d.join("docs/sub")).unwrap().count(), 0, "nothing was copied");
        // the link itself is a small file: it may go into the folder it leads to
        assert!(transfer(Transfer::Copy, &[d.join("link")], &d.join("docs/sub"), &tracker()).unwrap());
        assert!(d.join("docs/sub/link").is_symlink());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_conflict_kept_under_a_typed_name_leaves_the_old_file() {
        let d = scratch("as");
        std::fs::create_dir(d.join("out")).unwrap();
        std::fs::write(d.join("a"), b"new").unwrap();
        std::fs::write(d.join("out/a"), b"old").unwrap();
        let mut t = tracker();
        t.ask = Some(Box::new(|_| Some(vec![Resolve::As("b".into())])));
        assert!(transfer(Transfer::Move, &[d.join("a")], &d.join("out"), &t).unwrap());
        assert_eq!(std::fs::read(d.join("out/a")).unwrap(), b"old");
        assert_eq!(std::fs::read(d.join("out/b")).unwrap(), b"new");
        assert!(!d.join("a").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A generated name can itself be the name of a selected file (issue 2536).
    #[test]
    fn keep_both_respects_a_suffix_reserved_earlier_in_the_plan() {
        let d = scratch("planned-suffix");
        for dir in ["left", "right", "out"] {
            std::fs::create_dir(d.join(dir)).unwrap();
        }
        let files = [d.join("left/a.txt"), d.join("left/a (2).txt"), d.join("right/a.txt")];
        for (i, path) in files.iter().enumerate() {
            std::fs::write(path, [i as u8]).unwrap();
        }
        let t = tracker();
        assert!(transfer(Transfer::Copy, &files, &d.join("out"), &t).unwrap());
        for (i, name) in ["a.txt", "a (2).txt", "a (3).txt"].iter().enumerate() {
            assert_eq!(std::fs::read(d.join("out").join(name)).unwrap(), [i as u8]);
        }
        assert_eq!(t.results.lock().unwrap().len(), files.len());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_file_with_a_very_long_name_is_copied() {
        let d = scratch("long");
        std::fs::create_dir(d.join("out")).unwrap();
        for name in ["a".repeat(255), format!("{}.txt", "文".repeat(83))] {
            std::fs::write(d.join(&name), b"x").unwrap();
            transfer(Transfer::Copy, &[d.join(&name)], &d.join("out"), &tracker()).unwrap();
            assert_eq!(std::fs::read(d.join("out").join(&name)).unwrap(), b"x");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A directory merge takes the copy-and-remove path even on one filesystem.
    #[test]
    fn a_move_keeps_the_source_if_the_destination_disappears_after_copying() {
        let d = scratch("lost-destination");
        let src = d.join("folder");
        let dst = d.join("out/folder");
        std::fs::create_dir(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(src.join("a"), b"original").unwrap();
        let t = Tracker::new(Box::new(move |total, done, _| {
            if done == total {
                std::fs::remove_dir_all(&dst).unwrap();
            }
        }), Arc::new(Default::default()));
        assert!(transfer(Transfer::Move, std::slice::from_ref(&src), &d.join("out"), &t).is_err());
        assert_eq!(std::fs::read(src.join("a")).unwrap(), b"original");
        assert!(t.results.lock().unwrap().is_empty());
        assert_eq!(t.failures.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// An unplug can leave a part behind. Another copy can also be using one (issue 5632).
    #[test]
    fn retrying_a_copy_preserves_occupied_part_names() {
        let d = scratch("retry-part");
        let out = d.join("out");
        std::fs::create_dir(&out).unwrap();
        let src = d.join("a");
        std::fs::write(&src, b"new").unwrap();
        std::fs::write(out.join(".a.rf-part"), b"interrupted").unwrap();
        std::fs::write(out.join(".a.1.rf-part"), b"busy").unwrap();
        let t = tracker();
        assert!(transfer(Transfer::Copy, std::slice::from_ref(&src), &out, &t).unwrap());
        assert_eq!(std::fs::read(out.join("a")).unwrap(), b"new");
        assert_eq!(std::fs::read(out.join(".a.rf-part")).unwrap(), b"interrupted");
        assert_eq!(std::fs::read(out.join(".a.1.rf-part")).unwrap(), b"busy");
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 3);
        assert_eq!(*t.results.lock().unwrap(), [(src, out.join("a"))]);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cancelling_a_retry_removes_only_its_own_part() {
        let d = scratch("cancel-retry");
        let out = d.join("out");
        std::fs::create_dir(&out).unwrap();
        let src = d.join("a");
        std::fs::write(&src, b"new").unwrap();
        std::fs::write(out.join("a"), b"previous").unwrap();
        std::os::unix::fs::symlink("a", out.join(".a.rf-part")).unwrap();
        let mut t = tracker();
        let cancel = t.cancel.clone();
        t.on_progress = Box::new(move |_, _, name| {
            if name.is_some() {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(!transfer(Transfer::Copy, std::slice::from_ref(&src), &out, &t).unwrap());
        assert_eq!(std::fs::read(src).unwrap(), b"new");
        assert_eq!(std::fs::read(out.join("a")).unwrap(), b"previous");
        assert_eq!(std::fs::read_link(out.join(".a.rf-part")).unwrap(), Path::new("a"));
        assert_eq!(std::fs::read_dir(out).unwrap().count(), 2);
        assert!(t.results.lock().unwrap().is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    /// A copy that stops half way left its hidden ".rf-part" file behind, which nobody saw taking up the room.
    #[test]
    fn a_copy_that_fails_leaves_no_hidden_file() {
        let d = scratch("leftover");
        std::fs::create_dir(d.join("out")).unwrap();
        // (a file that can be opened, but gives an error when it is read from its start)
        let t = tracker();
        assert!(transfer(Transfer::Copy, &[PathBuf::from("/proc/self/mem")], &d.join("out"), &t).is_err());
        assert_eq!(std::fs::read_dir(d.join("out")).unwrap().count(), 0);
        assert!(t.results.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A move to another disk removes the original after the copy, so a write that failed at the end must not pass for one that worked.
    #[test]
    fn only_a_missing_sync_call_is_let_pass() {
        let says = |code| reached_the_disk(Err(std::io::Error::from_raw_os_error(code)));
        for full_or_broken in [libc::EIO, libc::ENOSPC, libc::EDQUOT] {
            assert_eq!(says(full_or_broken).unwrap_err().raw_os_error(), Some(full_or_broken));
        }
        for no_such_call in [libc::EINVAL, libc::ENOSYS, libc::EOPNOTSUPP] {
            assert!(says(no_such_call).is_ok());
        }
        assert!(reached_the_disk(Ok(())).is_ok());
    }

    #[test]
    fn moving_siblings_with_a_common_prefix_keeps_both() {
        let d = scratch("move-prefix");
        std::fs::create_dir_all(d.join("a/inner")).unwrap();
        std::fs::write(d.join("ab"), b"neighbour").unwrap();
        std::fs::write(d.join("a/inner/item"), b"inside").unwrap();
        let items = [d.join("a/inner/item"), d.join("ab"), d.join("a")];
        let t = tracker();
        assert!(transfer(Transfer::Move, &items, &d.join("out"), &t).unwrap());
        assert_eq!(std::fs::read(d.join("out/ab")).unwrap(), b"neighbour");
        assert_eq!(std::fs::read(d.join("out/a/inner/item")).unwrap(), b"inside");
        assert_eq!(t.results.lock().unwrap().len(), 2);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_private_item_is_private_while_it_is_copied() {
        let d = scratch("private");
        std::fs::create_dir_all(d.join("secret")).unwrap();
        std::fs::create_dir(d.join("out")).unwrap();
        std::fs::write(d.join("secret/key"), vec![1u8; 2 << 20]).unwrap();
        std::fs::set_permissions(d.join("secret/key"), std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::set_permissions(d.join("secret"), std::fs::Permissions::from_mode(0o700)).unwrap();
        // the permissions of the folder and of the file being written, as each report finds them
        let seen = Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new()));
        let (modes, out) = (seen.clone(), d.join("out/secret"));
        let t = Tracker::new(
            Box::new(move |_, _, _| {
                for p in [out.clone(), out.join(".key.rf-part")] {
                    if let Ok(m) = std::fs::metadata(&p) {
                        modes.lock().unwrap().insert((m.is_dir(), m.mode() & 0o777));
                    }
                }
            }),
            Arc::new(Default::default()),
        );
        // (slow enough that the second piece of the file is reported on its own)
        t.limit.store(8 << 20, Ordering::Relaxed);
        assert!(transfer(Transfer::Copy, &[d.join("secret")], &d.join("out"), &t).unwrap());
        assert_eq!(seen.lock().unwrap().iter().copied().collect::<Vec<_>>(), [(false, 0o600), (true, 0o700)]);
        assert_eq!(std::fs::metadata(d.join("out/secret/key")).unwrap().mode() & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn conflict_choices_stay_with_their_files_when_a_row_is_skipped() {
        let d = scratch("mixed-conflicts");
        let out = d.join("out");
        std::fs::create_dir(&out).unwrap();
        let paths: Vec<_> = ["a", "b", "c", "d", "e"].iter().map(|p| d.join(p)).collect();
        for p in &paths { std::fs::write(p, p.file_name().unwrap().as_encoded_bytes()).unwrap(); }
        for name in ["a", "c", "d", "e"] { std::fs::write(out.join(name), b"old").unwrap(); }
        let mut t = tracker();
        t.ask = Some(Box::new(|cs| {
            assert_eq!(cs.len(), 4);
            Some(vec![Resolve::Skip, Resolve::KeepBoth, Resolve::As("renamed".into()), Resolve::Replace])
        }));
        assert!(transfer(Transfer::Copy, &paths, &out, &t).unwrap());
        for name in ["a", "c", "d"] { assert_eq!(std::fs::read(out.join(name)).unwrap(), b"old"); }
        for (name, text) in [("b", "b"), ("c (2)", "c"), ("renamed", "d"), ("e", "e")] {
            assert_eq!(std::fs::read(out.join(name)).unwrap(), text.as_bytes());
        }
        assert_eq!(t.results.lock().unwrap().len(), 4);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_pipe_in_a_folder_does_not_hold_the_copy_up() {
        use std::os::unix::ffi::OsStrExt;
        let d = scratch("pipe");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir(d.join("out")).unwrap();
        std::fs::write(d.join("src/a.txt"), b"x").unwrap();
        let pipe = std::ffi::CString::new(d.join("src/pipe").as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        let (src, out) = (d.join("src"), d.join("out"));
        std::thread::spawn(move || tx.send(transfer(Transfer::Move, &[src], &out, &tracker()).map_err(|e| e.to_string())));
        // (a move inside one file system is a rename, and takes the pipe along)
        assert_eq!(rx.recv_timeout(Duration::from_secs(20)), Ok(Ok(true)));
        let (tx, rx) = std::sync::mpsc::channel();
        let (src, out) = (d.join("out/src"), d.join("copy"));
        std::thread::spawn(move || tx.send(transfer(Transfer::Copy, &[src], &out, &tracker()).map_err(|e| e.to_string())));
        let said = rx.recv_timeout(Duration::from_secs(20)).expect("the copy waits on the pipe").unwrap_err();
        assert!(said.contains("pipe"), "{said}");
        assert_eq!(std::fs::read(d.join("copy/src/a.txt")).unwrap(), b"x", "the rest is copied");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A copied folder got the day it was copied on, though the files in it kept theirs; so did one moved to another drive.
    #[test]
    fn a_copied_folder_keeps_its_date() {
        let d = scratch("folder-date");
        std::fs::create_dir_all(d.join("a/sub")).unwrap();
        std::fs::create_dir_all(d.join("out")).unwrap();
        std::fs::write(d.join("a/sub/f"), b"x").unwrap();
        let old = std::time::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
        let date = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        for p in ["a/sub", "a"] {
            std::fs::File::open(d.join(p)).unwrap().set_modified(old).unwrap();
        }
        assert!(transfer(Transfer::Copy, &[d.join("a")], &d.join("out"), &tracker()).unwrap());
        assert_eq!((date(&d.join("out/a")), date(&d.join("out/a/sub"))), (old, old));
        // merged into a folder that is there: that one is not given another's date
        std::fs::write(d.join("a/new"), b"x").unwrap();
        std::fs::File::open(d.join("a")).unwrap().set_modified(old).unwrap();
        assert!(transfer(Transfer::Copy, &[d.join("a")], &d.join("out"), &tracker()).unwrap());
        assert!(date(&d.join("out/a")) > old);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn delete_permanent_removes_a_tree() {
        let d = scratch("del");
        std::fs::create_dir_all(d.join("x/y")).unwrap();
        std::fs::write(d.join("x/y/z"), b"1").unwrap();
        assert!(delete_permanent(&[d.join("x")], &tracker()).unwrap());
        assert!(!d.join("x").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn both_are_kept_when_the_name_has_no_room_for_a_number() {
        let d = scratch("long-both");
        for (name, second) in [("a".repeat(240) + ".txt", "a".repeat(240) + " (2).txt"), ("ğ".repeat(125) + ".txt", "ğ".repeat(123) + " (2).txt")] {
            std::fs::write(d.join(&name), b"x").unwrap();
            assert_eq!(keep_both_name(&d, &name, false), d.join(second));
        }
        let long = "b".repeat(255);
        std::fs::create_dir(d.join(&long)).unwrap();
        transfer(Transfer::Copy, &[d.join(&long)], &d, &tracker()).unwrap();
        assert!(d.join("b".repeat(251) + " (2)").is_dir());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Simulate a name becoming occupied after planning, even on a case-sensitive
    /// test filesystem. The real exFAT lookup returns the earlier file via either spelling.
    #[test]
    fn a_late_arrival_is_kept_and_undo_records_the_actual_name() {
        let d = scratch("late-arrival");
        for (kind, name) in [(Transfer::Copy, "copy"), (Transfer::Move, "move")] {
            let out = d.join(name);
            let src = d.join("note.txt");
            std::fs::write(&src, b"second").unwrap();
            let first = out.join("note.txt");
            let t = Tracker::new(Box::new(move |_, done, _| {
                if done == 0 {
                    std::fs::write(&first, b"first").unwrap();
                }
            }), Arc::new(Default::default()));
            assert!(transfer(kind, std::slice::from_ref(&src), &out, &t).unwrap());
            assert_eq!(std::fs::read(out.join("note.txt")).unwrap(), b"first");
            assert_eq!(std::fs::read(out.join("note (2).txt")).unwrap(), b"second");
            assert_eq!(src.exists(), kind == Transfer::Copy);
            assert_eq!(*t.results.lock().unwrap(), vec![(src, out.join("note (2).txt"))]);
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_replace_answer_does_not_apply_to_a_new_occupant() {
        let d = scratch("changed-replacement");
        let out = d.join("out");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(d.join("a"), b"mine").unwrap();
        std::fs::write(out.join("a"), b"old").unwrap();
        let path = out.clone();
        let mut t = tracker();
        t.ask = Some(Box::new(move |_| {
            std::fs::rename(path.join("a"), path.join("saved")).unwrap();
            std::fs::write(path.join("a"), b"other").unwrap();
            Some(vec![Resolve::Replace])
        }));
        assert!(transfer(Transfer::Move, &[d.join("a")], &out, &t).unwrap());
        assert_eq!(std::fs::read(out.join("saved")).unwrap(), b"old");
        assert_eq!(std::fs::read(out.join("a")).unwrap(), b"other");
        assert_eq!(std::fs::read(out.join("a (2)")).unwrap(), b"mine");
        std::fs::remove_dir_all(d).unwrap();
    }

    // Merging into an existing folder takes the same copy-and-remove path as a move to another drive.
    #[test]
    fn a_move_leaves_files_added_after_the_folder_was_read() {
        let d = scratch("move-new-file");
        let src = d.join("src");
        let dst = d.join("out/src");
        std::fs::create_dir_all(src.join("inner")).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(src.join("inner/item"), b"copied").unwrap();
        let late = src.join("inner/new");
        let mut t = tracker();
        t.on_progress = Box::new(move |total, done, _| {
            if done == total {
                std::fs::write(&late, b"new work").unwrap();
            }
        });
        let result = transfer(Transfer::Move, std::slice::from_ref(&src), &d.join("out"), &t);
        assert_eq!(std::fs::read(dst.join("inner/item")).unwrap(), b"copied");
        assert_eq!(std::fs::read(src.join("inner/new")).unwrap(), b"new work");
        assert!(result.is_err());
        assert!(t.results.lock().unwrap().is_empty());
        assert_eq!(t.failures.lock().unwrap().len(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_move_keeps_a_file_saved_again_under_the_same_name() {
        let d = scratch("move-saved");
        let src = d.join("src");
        let dst = d.join("out/src");
        std::fs::create_dir(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(src.join("item"), b"old").unwrap();
        let item = src.join("item");
        let saved = d.join("saved");
        std::fs::write(&saved, b"new").unwrap();
        let mut t = tracker();
        t.on_progress = Box::new(move |total, done, _| {
            if done == total {
                std::fs::rename(&saved, &item).unwrap();
            }
        });
        let result = transfer(Transfer::Move, std::slice::from_ref(&src), &d.join("out"), &t);
        assert_eq!(std::fs::read(dst.join("item")).unwrap(), b"old");
        assert_eq!(std::fs::read(src.join("item")).unwrap(), b"new");
        assert!(result.is_err());
        assert!(t.results.lock().unwrap().is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_move_removes_copied_links_and_empty_folders_from_the_source() {
        let d = scratch("move-links");
        let src = d.join("src");
        let dst = d.join("out/src");
        std::fs::create_dir_all(src.join("inner/empty")).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(src.join("inner/a"), b"data").unwrap();
        std::fs::hard_link(src.join("inner/a"), src.join("b")).unwrap();
        std::os::unix::fs::symlink("inner/a", src.join("link")).unwrap();
        let t = tracker();
        assert!(transfer(Transfer::Move, std::slice::from_ref(&src), &d.join("out"), &t).unwrap());
        assert!(!src.exists());
        assert!(dst.join("inner/empty").is_dir());
        assert_eq!(std::fs::read(dst.join("b")).unwrap(), b"data");
        assert_eq!(std::fs::read_link(dst.join("link")).unwrap(), Path::new("inner/a"));
        assert_eq!(*t.results.lock().unwrap(), [(src, dst)]);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_folder_merge_still_replaces_existing_children_and_keeps_unrelated_files() {
        let d = scratch("merge-alias");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::create_dir_all(d.join("out/src")).unwrap();
        std::fs::write(d.join("src/a"), b"new").unwrap();
        std::fs::write(d.join("out/src/a"), b"old").unwrap();
        std::fs::write(d.join("out/src/b"), b"other").unwrap();
        assert!(transfer(Transfer::Move, &[d.join("src")], &d.join("out"), &tracker()).unwrap());
        assert_eq!(std::fs::read(d.join("out/src/a")).unwrap(), b"new");
        assert_eq!(std::fs::read(d.join("out/src/b")).unwrap(), b"other");
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Issue 2536: two sources of one name must not end at one path. Without a
    /// clash question the second copy wrote over the first.
    #[test]
    fn two_sources_of_one_name_both_arrive() {
        let d = scratch("twice");
        for sub in ["a", "b", "out"] {
            std::fs::create_dir(d.join(sub)).unwrap();
        }
        std::fs::write(d.join("a/report.txt"), b"first").unwrap();
        std::fs::write(d.join("b/report.txt"), b"second").unwrap();
        let sources = [d.join("a/report.txt"), d.join("b/report.txt")];
        assert!(transfer(Transfer::Copy, &sources, &d.join("out"), &tracker()).unwrap());
        assert_eq!(std::fs::read(d.join("out/report.txt")).unwrap(), b"first");
        assert_eq!(std::fs::read(d.join("out/report (2).txt")).unwrap(), b"second");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Issue 2536: "Replace" answered for both sources of one name wrote both to
    /// one path, and the move then deleted both sources: one file was lost.
    #[test]
    fn replacing_twice_keeps_the_second_file_beside_the_first() {
        let d = scratch("twice-replace");
        for sub in ["a", "b", "out"] {
            std::fs::create_dir(d.join(sub)).unwrap();
        }
        std::fs::write(d.join("a/report.txt"), b"first").unwrap();
        std::fs::write(d.join("b/report.txt"), b"second").unwrap();
        std::fs::write(d.join("out/report.txt"), b"old").unwrap();
        let mut t = tracker();
        t.ask = Some(Box::new(|c| {
            assert_eq!(c.len(), 2, "one clash for each source");
            Some(vec![Resolve::Replace; c.len()])
        }));
        let sources = [d.join("a/report.txt"), d.join("b/report.txt")];
        assert!(transfer(Transfer::Move, &sources, &d.join("out"), &t).unwrap());
        assert_eq!(std::fs::read(d.join("out/report.txt")).unwrap(), b"first");
        assert_eq!(std::fs::read(d.join("out/report (2).txt")).unwrap(), b"second");
        assert!(!d.join("a/report.txt").exists() && !d.join("b/report.txt").exists(), "both sources moved");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A deleted file goes to the freedesktop trash, not away for good, and where it went is
    /// remembered for the undo record (the same as the Recycle Bin on Windows).
    #[test]
    fn trashing_a_file_moves_it_to_the_trash_and_records_it() {
        let d = scratch("trash");
        let trash = rf_core::freedesktop_trash::Trash::new(d.join("Trash"));
        let f = d.join("notes.txt");
        std::fs::write(&f, b"hello").unwrap();
        let t = tracker();
        assert!(trash_into(&trash, &[f.clone()], &t).unwrap());
        assert!(!f.exists(), "the deleted file left its folder");
        let items = trash.list().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].original_path, f);
        assert_eq!(items[0].deletion_date.len(), 19, "YYYY-MM-DDTHH:MM:SS");
        let results = t.results.lock().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], (f, items[0].trashed_path.clone()));
        assert!(t.failures.lock().unwrap().is_empty());
        drop(results);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// One path that cannot go does not stop the rest: the failure is recorded in the tracker and
    /// said in the error the app shows, and the file after it is still trashed.
    #[test]
    fn a_file_that_cannot_be_trashed_is_reported_and_the_rest_goes() {
        let d = scratch("trash-fail");
        let trash = rf_core::freedesktop_trash::Trash::new(d.join("Trash"));
        let ok = d.join("ok.txt");
        std::fs::write(&ok, b"x").unwrap();
        let missing = d.join("gone.txt");
        let t = tracker();
        let err = trash_into(&trash, &[missing.clone(), ok.clone()], &t).unwrap_err();
        assert!(err.to_string().contains("gone.txt"), "{err}");
        assert!(!ok.exists());
        assert_eq!(t.results.lock().unwrap().len(), 1);
        assert_eq!(t.failures.lock().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Issue 2498: a folder and something inside it (both rows of a search result, or on the
    /// shelf) are moved once. The child goes with its folder; left in the list its turn comes
    /// after the folder has taken it away and the move fails with "path not found".
    #[test]
    fn a_folder_and_a_file_inside_it_are_moved_once() {
        let d = scratch("nested");
        std::fs::create_dir_all(d.join("src/sub")).unwrap();
        std::fs::write(d.join("src/sub/f.txt"), b"x").unwrap();
        std::fs::create_dir(d.join("out")).unwrap();
        // the file first and the folder first: either order is one move
        for sources in [[d.join("src/sub/f.txt"), d.join("src")], [d.join("src"), d.join("src/sub/f.txt")]] {
            assert!(transfer(Transfer::Move, &sources, &d.join("out"), &tracker()).unwrap(), "{sources:?}");
            assert_eq!(std::fs::read(d.join("out/src/sub/f.txt")).unwrap(), b"x");
            std::fs::rename(d.join("out/src"), d.join("src")).unwrap();
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A move that fails must not take the file it would have replaced: a file renamed over a
    /// file replaces it in one step on Linux, so the destination is only removed first when it is
    /// of another kind (a folder where a file goes, or the other way).
    #[test]
    fn a_failed_move_keeps_the_file_it_would_have_replaced() {
        let d = scratch("move-fails");
        std::fs::create_dir(d.join("out")).unwrap();
        std::fs::write(d.join("a"), b"new").unwrap();
        std::fs::write(d.join("out/a"), b"old").unwrap();
        let src = d.join("a");
        let vanish = src.clone();
        let mut t = tracker();
        // the source is gone by the time the move runs, as when another program deletes it
        t.ask = Some(Box::new(move |_| {
            std::fs::remove_file(&vanish).unwrap();
            Some(vec![Resolve::Replace])
        }));
        assert!(transfer(Transfer::Move, &[src], &d.join("out"), &t).is_err());
        assert_eq!(std::fs::read(d.join("out/a")).unwrap(), b"old", "a failed move leaves the destination as it was");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn progress_reports_total_before_done_and_emits_mid_file_chunks() {
        let d = scratch("progress-order");
        std::fs::create_dir(d.join("out")).unwrap();
        std::fs::write(d.join("a"), b"1").unwrap();
        std::fs::write(d.join("b"), b"2").unwrap();
        let reports = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(u32, u32)>::new()));
        let seen = reports.clone();
        let t = Tracker::new(
            Box::new(move |total, done, _| {
                seen.lock().unwrap().push((total, done));
            }),
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        assert!(transfer(Transfer::Copy, &[d.join("a"), d.join("b")], &d.join("out"), &t).unwrap());
        let reports = reports.lock().unwrap();
        assert_eq!(reports.first().copied(), Some((2, 0)));
        assert_eq!(reports.last().copied(), Some((2, 2)));
        assert!(reports.iter().all(|&(total, done)| total == 2 && done <= total), "{reports:?}");
        drop(reports);

        // A single multi-chunk file must also emit mid-file progress with partial bytes so the
        // speed meter and ETA keep updating while it copies.
        let big = d.join("big.bin");
        let size = (2 << 20) as u64;
        std::fs::write(&big, vec![0xAB; size as usize]).unwrap();
        let bytes = Arc::new(crate::fileops::ByteProgress::default());
        let chunk_reports = Arc::new(std::sync::Mutex::new(Vec::<(u32, u32, Option<String>, (u64, u64))>::new()));
        let seen_chunks = chunk_reports.clone();
        let bytes_read = bytes.clone();
        let mut t2 = Tracker::new(
            Box::new(move |total, done, name| {
                seen_chunks.lock().unwrap().push((total, done, name, bytes_read.get()));
            }),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        t2.bytes = bytes;
        assert!(transfer(Transfer::Copy, &[big], &d.join("out"), &t2).unwrap());
        let chunk_reports = chunk_reports.lock().unwrap();
        assert!(
            chunk_reports.iter().any(|(total, done, name, (bd, bt))| {
                *total == 1 && *done == 0 && name.as_deref() == Some("big.bin") && *bd > 0 && *bd < *bt
            }),
            "expected a mid-file progress report with partial bytes: {chunk_reports:?}"
        );
        assert_eq!(chunk_reports.last().map(|(total, done, _, b)| (*total, *done, *b)), Some((1, 1, (size, size))));
        let _ = std::fs::remove_dir_all(&d);
    }
}
