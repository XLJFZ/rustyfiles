//! Editing archives: [`add`] files / folders under an inner directory and [`delete`] entries.
//!
//! Every edit rewrites the archive into `<archive>.rustyfiles.part` next to it and atomically renames that
//! over the original on success. Errors and cancellation remove the `.part` file and leave the
//! original untouched.
//!
//! * zip: untouched entries are raw-copied (no recompression, encrypted entries stay as they
//!   are, no password needed); new entries are deflated, AES-256 encrypted when the archive
//!   already holds encrypted entries, which takes the archive's password.
//! * 7z: untouched blocks are copied as they are encoded (solid ones stay solid); a solid block
//!   that loses entries to a delete is encoded again with LZMA2, new entries too. An encrypted
//!   archive stays encrypted with the same password.
//! * tar, tar.gz, tar.zst, tar.xz: streamed through and re-compressed with the same codec.
//!
//! The password in [`Options`] is only used to *read* encrypted content and to keep an already
//! protected archive protected; an unprotected archive is never encrypted by an edit.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use anyhow::{Context, Result, bail};

use super::{
    Cancelled, CompressCtx, Item, Kind, Options, PasswordError, Progress, collect, kind_of, names,
    open_7z_archive, open_source, open_stream, sanitize, split_name, sz_content_methods, sz_content_methods_mt,
    sz_is_encrypted, sz_password, sz_put, tar_put, volume, zip_put, zstd_level, CHUNK,
};
use volume::ReadSeek;

/// What an edit did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditStats {
    /// Files added.
    pub added_files: u64,
    /// Folders added (including the ones inside added folders).
    pub added_dirs: u64,
    /// Added items that were auto-renamed (`name (2).ext`) because the name existed: top-level ones, and in a folder that went
    /// into one that is there, a file whose name a folder has or the other way round.
    pub renamed: u64,
    /// Archive entries removed (a deleted folder counts all of its entries).
    pub removed: u64,
    /// Size of the archive after the edit.
    pub archive_bytes: u64,
}

/// Whether [`add`] / [`delete`] can modify this archive: zip, 7z, tar, tar.gz, tar.zst, tar.xz
/// (not RAR, ISO, single-file gz / xz / zst, or split volumes).
pub fn is_editable(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if volume::split_number(&name).is_some() {
        return false;
    }
    matches!(kind_of(path), Some(Kind::Zip | Kind::SevenZ | Kind::Tar | Kind::TarGz | Kind::TarZst | Kind::TarXz | Kind::TarBz2))
}

/// Canonical form of an inner path: `/` separated, no empty / `.` components, no edge slashes.
fn norm(name: &str) -> String {
    name.replace('\\', "/").split('/').filter(|c| !c.is_empty() && *c != ".").collect::<Vec<_>>().join("/")
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
}

/// Adds files / folders from disk under `inner_dir` (`/` separated path inside the archive,
/// `""` = root). A top-level name that already exists inside `inner_dir` becomes `name (2).ext`
/// (folders: `name (2)`); the archive itself is never added to itself. Symlinks / junctions are
/// treated like in [`crate::compress`]. See the module docs for the per-format behaviour.
pub fn add(
    archive: &Path,
    sources: &[PathBuf],
    inner_dir: &str,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    add_with(archive, sources, inner_dir, opts, &|_| crate::Taken::KeepBoth, progress, cancelled)
}

// The question and the rewrite must pick the same member. An archive can hold Readme.txt and README.txt
// (#5103): prefer the exact name, and never remove both for one Replace. The parent is the folder being browsed.
#[derive(Default)]
struct AddTargets {
    exact: HashMap<String, crate::ArchiveEntry>,
    folded: HashMap<String, String>,
    /// Everything below those names: the path as stored, and whether it is a folder.
    below: Vec<(String, bool)>,
}

/// What the folders an added folder goes into hold already, by the path of each.
#[derive(Default)]
struct There {
    /// Whether it is a folder (one with no entry of its own too).
    dir: HashMap<String, bool>,
    /// The stored path by its folder's path and its own name in lower case.
    folded: HashMap<String, String>,
}

impl There {
    fn of(targets: &AddTargets) -> There {
        let mut there = There::default();
        for (path, is_dir) in &targets.below {
            there.put(path, *is_dir);
            let mut up = path.as_str();
            while let Some((dir, _)) = up.rsplit_once('/') {
                if there.dir.insert(dir.to_string(), true) == Some(true) {
                    break;
                }
                there.fold(dir);
                up = dir;
            }
        }
        there
    }

    fn put(&mut self, path: &str, is_dir: bool) {
        *self.dir.entry(path.to_string()).or_default() |= is_dir;
        self.fold(path);
    }

    fn fold(&mut self, path: &str) {
        self.folded.entry(folded_name(path)).or_insert_with(|| path.to_string());
    }

    /// What `path` would meet: the exact name first, then one that differs only in case (as [`AddTargets::get`]).
    fn get(&self, path: &str) -> Option<(&str, bool)> {
        let (path, is_dir) = self.dir.get_key_value(path).or_else(|| self.dir.get_key_value(self.folded.get(&folded_name(path))?))?;
        Some((path, *is_dir))
    }
}

/// `path` with its last name in lower case.
fn folded_name(path: &str) -> String {
    match path.rsplit_once('/') {
        Some((dir, name)) => format!("{dir}/{}", name.to_lowercase()),
        None => path.to_lowercase(),
    }
}

impl AddTargets {
    fn get(&self, top: &str) -> Option<&crate::ArchiveEntry> {
        self.exact.get(top).or_else(|| self.exact.get(self.folded.get(&top.to_lowercase())?))
    }
}

fn add_targets(archive: &Path, inner: &str, opts: &Options) -> Result<AddTargets> {
    let prefix = join(inner, "");
    let mut targets = AddTargets::default();
    for mut e in super::list_with(archive, opts)? {
        let n = norm(&e.path);
        let Some(rel) = n.strip_prefix(&prefix).filter(|r| !r.is_empty()) else { continue };
        let top = rel.split('/').next().unwrap();
        targets.folded.entry(top.to_lowercase()).or_insert_with(|| top.to_string());
        if rel == top {
            e.path = join(inner, top);
            targets.exact.insert(top.to_string(), e);
        } else {
            targets.exact.entry(top.to_string()).or_insert_with(|| crate::ArchiveEntry {
                path: join(inner, top), size: 0, packed: 0, is_dir: true, modified_ms: 0, encrypted: false, is_link: false,
            });
            targets.below.push((n, e.is_dir));
        }
    }
    Ok(targets)
}

/// What is already in `inner_dir` of the archive under the top-level names that adding `sources` there would use: per source whose
/// name is taken (case ignored), its name as added, and the entry that is there (an implied folder, with no entry of its own, is a
/// folder of size 0 and no date). For asking the user before [`add_with`].
pub fn add_clashes(archive: &Path, sources: &[PathBuf], inner_dir: &str, opts: &Options) -> Result<Vec<(String, crate::ArchiveEntry)>> {
    let targets = add_targets(archive, &norm(inner_dir), opts)?;
    let mut out = Vec::new();
    for src in sources {
        let Some(top) = src.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if let Some(e) = targets.get(&top) {
            out.push((top, e.clone()));
        }
    }
    Ok(out)
}

/// [`add`], with `taken` saying what becomes of an added item whose top-level name is already in `inner_dir` (given that name as
/// added): [`crate::Taken::Replace`] takes the old entry out, [`crate::Taken::Skip`] leaves the item out, [`crate::Taken::As`] adds
/// it under that name, [`crate::Taken::KeepBoth`] numbers it as [`add`] does. A folder that replaces a folder goes into it, as on a
/// disk: its files take the place of those of the same path, and what else the old one holds stays. A file never replaces a folder, or a
/// folder a file: both stay. (It took all of the old one out, and an archive has no Recycle Bin and no Undo.)
///
/// WHY (Discord thread 1584951157380485440): a file pasted into a .zip over one of the same name always came in as "name (2)", with
/// no way to replace the one inside, as Explorer's ZIP folder and a plain folder ask.
pub fn add_with(
    archive: &Path,
    sources: &[PathBuf],
    inner_dir: &str,
    opts: &Options,
    taken_as: &dyn Fn(&str) -> crate::Taken,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    ensure_editable(archive)?;
    let _editing = Editing::wait(archive, cancelled)?;
    add_waited(archive, sources, inner_dir, opts, taken_as, progress, cancelled)
}

/// A file in an archive, as a copy of it was taken out: its place, and what tells this version of it from another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// `/` separated, as stored.
    path: String,
    size: u64,
    modified_ms: i64,
}

impl Member {
    pub fn size(&self) -> u64 {
        self.size
    }
}

/// The one file at `inner` (letter case ignored, as everywhere here). `None` when nothing is there, when it is no plain file, and
/// when the name is not its alone (two members of one name, "a.txt" beside "A.TXT", a file and a folder): a save back must be
/// unambiguous.
fn member_among(entries: &[crate::ArchiveEntry], inner: &str) -> Option<Member> {
    let at = norm(inner).to_lowercase();
    let below = format!("{at}/");
    let mut found = None;
    for e in entries {
        let n = norm(&e.path).to_lowercase();
        if n.starts_with(&below) {
            return None;
        }
        if n == at {
            if found.is_some() || e.is_dir || e.is_link {
                return None;
            }
            found = Some(Member { path: norm(&e.path), size: e.size, modified_ms: e.modified_ms });
        }
    }
    found
}

/// [`Member`] of the file `inner` of `archive`, for [`put_back`].
pub fn member(archive: &Path, inner: &str, opts: &Options) -> Result<Option<Member>> {
    Ok(member_among(&super::list_with(archive, opts)?, inner))
}

/// The archive no longer holds the file a copy was taken from (see [`put_back`]). Nothing was written.
#[derive(Debug)]
pub struct MemberChanged;

impl std::fmt::Display for MemberChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the member is no longer the one the copy was taken from")
    }
}
impl std::error::Error for MemberChanged {}

/// Puts the changed `copy` of a member in its place. `was` is the member as it was taken out: when the archive holds another one
/// there by now (another archive put at the same path, the member replaced or gone, a second one of its name) nothing is written and
/// the error is [`MemberChanged`]. After a success `was` is the member just written, for the next save.
pub fn put_back(
    archive: &Path,
    copy: &Path,
    was: &std::sync::Mutex<Member>,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    ensure_editable(archive)?;
    // (looked at while no other edit of ours runs: the edit before this one may be the last save of the same copy)
    let _editing = Editing::wait(archive, cancelled)?;
    let mut was = was.lock().unwrap_or_else(|e| e.into_inner());
    if member_among(&super::list_with(archive, opts)?, &was.path).as_ref() != Some(&*was) {
        return Err(MemberChanged.into());
    }
    let dir = was.path.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
    let stats = add_waited(archive, &[copy.to_path_buf()], &dir, opts, &|_| crate::Taken::Replace, progress, cancelled)?;
    if let Some(now) = super::list_with(archive, opts).ok().and_then(|entries| member_among(&entries, &was.path)) {
        *was = now;
    }
    Ok(stats)
}

/// [`add_with`], with the archive already waited for.
fn add_waited(
    archive: &Path,
    sources: &[PathBuf],
    inner_dir: &str,
    opts: &Options,
    taken_as: &dyn Fn(&str) -> crate::Taken,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    if sources.is_empty() {
        bail!(crate::tr::tr("Eklenecek öğe yok"));
    }
    let inner = norm(inner_dir);
    if !inner.is_empty() {
        sanitize(&inner)?;
    }
    let part = crate::part_path(archive);
    let mut items = collect(sources, &[archive.to_path_buf(), part])?;

    let targets = add_targets(archive, &inner, opts)?;
    let mut taken: HashSet<String> = targets.folded.keys().cloned().collect();

    // Resolve top-level collisions, then move everything under `inner`.
    let mut tops: Vec<(String, String)> = Vec::new(); // (old top, new top)
    let mut renamed = 0u64;
    // the entries a replaced item takes the place of (as stored, under `inner`), and the items left out
    let mut replaced: Vec<String> = Vec::new();
    let mut skipped: HashSet<String> = HashSet::new();
    // the added folders that go into one that is there: where each of their folders goes
    let mut merged: HashMap<String, String> = HashMap::new();
    for it in &items {
        let top = it.name.split('/').next().unwrap_or("").to_string();
        if tops.iter().any(|(o, _)| *o == top) || skipped.contains(&top) {
            continue;
        }
        let is_dir = it.is_dir && !it.name.contains('/');
        let mut new = top.clone();
        if let Some(target) = targets.get(&top) {
            match taken_as(&top) {
                crate::Taken::Skip => {
                    skipped.insert(top);
                    continue;
                }
                crate::Taken::Replace if is_dir && target.is_dir => {
                    merged.insert(top.clone(), target.path.clone());
                    tops.push((top, new));
                    continue;
                }
                // (a file where a folder is, or the other way round: both stay, as on a disk)
                crate::Taken::Replace if is_dir != target.is_dir => {}
                crate::Taken::Replace => {
                    replaced.push(target.path.clone());
                    tops.push((top, new));
                    continue;
                }
                crate::Taken::As(name) if !name.is_empty() && valid_name(&name).is_ok() => new = name,
                _ => {}
            }
        }
        let base = new.clone();
        let mut n = 2;
        while taken.contains(&new.to_lowercase()) {
            let (stem, ext) = if is_dir { (base.as_str(), "") } else { split_name(&base) };
            new = format!("{stem} ({n}){ext}");
            n += 1;
        }
        if new != top {
            renamed += 1;
        }
        taken.insert(new.to_lowercase());
        tops.push((top, new));
    }
    items.retain(|it| !skipped.contains(it.name.split('/').next().unwrap_or("")));
    if items.is_empty() {
        return Ok(EditStats::default());
    }
    let mut replaced_files: HashSet<String> = HashSet::new();
    let mut there = if merged.is_empty() { There::default() } else { There::of(&targets) };
    // the names that come in: a number is free only when none of them has it either, before or after this one
    let coming: HashSet<String> = if merged.is_empty() { HashSet::new() } else { items.iter().map(|it| folded_name(&it.name)).collect() };
    items.retain_mut(|it| {
        if merged.contains_key(&it.name) {
            return false; // the folder that is there stays
        }
        // (a folder comes before what is in it)
        if let Some((dir, name)) = it.name.rsplit_once('/')
            && let Some(at) = merged.get(dir)
        {
            let mut new = join(at, name);
            match there.get(&new).map(|(path, is_dir)| (path.to_string(), is_dir)) {
                Some((path, true)) if it.is_dir => {
                    merged.insert(it.name.clone(), path);
                    return false;
                }
                Some((path, false)) if !it.is_dir => {
                    replaced_files.insert(path);
                }
                // a file where a folder is, or the other way round: both stay, as on a disk
                Some(_) => {
                    let (stem, ext) = if it.is_dir { (name, "") } else { split_name(name) };
                    let free = |name: &String| there.get(&join(at, name)).is_none() && !coming.contains(&folded_name(&format!("{dir}/{name}")));
                    new = join(at, &(2..).map(|n| format!("{stem} ({n}){ext}")).find(free).expect("a free number"));
                    there.put(&new, it.is_dir);
                    renamed += 1;
                }
                None => {}
            }
            if it.is_dir {
                merged.insert(it.name.clone(), new.clone());
            }
            it.name = new;
            return true;
        }
        let (top, rest) = match it.name.split_once('/') {
            Some((t, r)) => (t.to_string(), Some(r.to_string())),
            None => (it.name.clone(), None),
        };
        let new = &tops.iter().find(|(o, _)| *o == top).expect("top registered above").1;
        let name = match rest {
            Some(r) => format!("{new}/{r}"),
            None => new.clone(),
        };
        it.name = join(&inner, &name);
        true
    });
    if items.is_empty() {
        return Ok(EditStats::default());
    }

    let added_files = items.iter().filter(|i| !i.is_dir).count() as u64;
    let added_dirs = items.iter().filter(|i| i.is_dir).count() as u64;
    let below: Vec<String> = replaced.iter().map(|r| format!("{r}/")).collect();
    let removed = |name: &str| {
        let n = norm(name);
        replaced_files.contains(&n) || replaced.iter().zip(&below).any(|(r, b)| n == *r || n.starts_with(b.as_str()))
    };
    let info = rewrite(archive, opts, &removed, &|_| None, items, progress, cancelled)?;
    Ok(EditStats { added_files, added_dirs, renamed, removed: info.removed, archive_bytes: info.archive_bytes })
}

/// Removes entries from the archive. A folder path removes the folder entry and everything
/// below it. Paths use `/` and match exactly (case-sensitive, like the stored names). If nothing
/// matches, the archive is left untouched and `removed` is 0.
pub fn delete(
    archive: &Path,
    inner_paths: &[String],
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    ensure_editable(archive)?;
    let _editing = Editing::wait(archive, cancelled)?;
    let paths: Vec<String> = inner_paths.iter().map(|p| norm(p)).filter(|p| !p.is_empty()).collect();
    if paths.is_empty() {
        bail!(crate::tr::tr("Silinecek öğe yok"));
    }
    let prefixes: Vec<String> = paths.iter().map(|p| format!("{p}/")).collect();
    let removed = |name: &str| {
        let n = norm(name);
        paths.iter().zip(&prefixes).any(|(p, pre)| n == *p || n.starts_with(pre.as_str()))
    };
    let info = rewrite(archive, opts, &removed, &|_| None, Vec::new(), progress, cancelled)?;
    Ok(EditStats { removed: info.removed, archive_bytes: info.archive_bytes, ..Default::default() })
}

/// Validates a single path component typed by the user (rename / new folder).
fn valid_name(name: &str) -> Result<()> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        // (Windows drops dots and spaces at a name's end: ".. " would be "..", and no such member can be taken out again)
        || name.trim_end_matches(['.', ' ']).is_empty()
        || name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control());
    if bad {
        bail!(crate::tr::tr("Geçersiz ad"));
    }
    Ok(())
}

/// Every name that exists in the archive (lower-cased), including the folders entries imply.
fn existing_names(archive: &Path, opts: &Options) -> Result<(HashSet<String>, Vec<String>)> {
    let mut taken = HashSet::new();
    let mut raw = Vec::new();
    for e in super::list_with(archive, opts)? {
        let n = norm(&e.path);
        let mut acc = String::new();
        for comp in n.split('/') {
            acc = join(&acc, comp);
            taken.insert(acc.to_lowercase());
        }
        raw.push(n);
    }
    Ok((taken, raw))
}

/// Renames the file or folder `from` (`/` separated inner path) to `to_name` (new last
/// component only). A folder rename moves every entry below it. Errors: "Geçersiz ad",
/// "Öğe bulunamadı", "Bu adda bir öğe zaten var" (case-insensitive; a case-only change of the
/// same item is allowed). `EditStats::renamed` counts the renamed entries. Same formats and
/// encryption behaviour as [`add`] / [`delete`].
pub fn rename(
    archive: &Path,
    from: &str,
    to_name: &str,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    ensure_editable(archive)?;
    let _editing = Editing::wait(archive, cancelled)?;
    valid_name(to_name)?;
    let from = norm(from);
    if from.is_empty() {
        bail!(crate::tr::tr("Öğe bulunamadı"));
    }
    let (taken, raw) = existing_names(archive, opts)?;
    let exists = |path: &str| {
        let prefix = format!("{path}/");
        raw.iter().any(|n| n == path || n.starts_with(&prefix))
    };
    if !exists(&from) {
        bail!(crate::tr::tr("Öğe bulunamadı"));
    }
    let parent = from.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    let new_from = join(parent, to_name);
    if new_from == from {
        return Ok(EditStats { archive_bytes: fs::metadata(archive).map(|m| m.len()).unwrap_or(0), ..Default::default() });
    }
    // Docs and docs can both be there (#5103), even with no entries of their own.
    // A change of case must not merge one folder into the other.
    let key = new_from.to_lowercase();
    let occupied = if key == from.to_lowercase() { exists(&new_from) } else { taken.contains(&key) };
    if occupied {
        bail!(crate::tr::tr("Bu adda bir öğe zaten var"));
    }
    let prefix = format!("{from}/");
    let mapper = |name: &str| -> Option<String> {
        let n = norm(name);
        let slash = if name.ends_with('/') { "/" } else { "" };
        if n == from {
            Some(format!("{new_from}{slash}"))
        } else {
            n.strip_prefix(&prefix).map(|rest| format!("{new_from}/{rest}{slash}"))
        }
    };
    let info = rewrite(archive, opts, &|_| false, &mapper, Vec::new(), progress, cancelled)?;
    Ok(EditStats { renamed: info.mapped, archive_bytes: info.archive_bytes, ..Default::default() })
}

/// Adds an empty folder entry `inner_dir/name/`. Errors: "Geçersiz ad", "Bu adda bir öğe zaten
/// var" (case-insensitive). `EditStats::added_dirs` is 1 on success. Missing parent folders in
/// `inner_dir` are only implied (no extra entries are written).
pub fn create_dir(
    archive: &Path,
    inner_dir: &str,
    name: &str,
    opts: &Options,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<EditStats> {
    ensure_editable(archive)?;
    let _editing = Editing::wait(archive, cancelled)?;
    valid_name(name)?;
    let inner = norm(inner_dir);
    if !inner.is_empty() {
        sanitize(&inner)?;
    }
    let full = join(&inner, name);
    let (taken, _) = existing_names(archive, opts)?;
    if taken.contains(&full.to_lowercase()) {
        bail!(crate::tr::tr("Bu adda bir öğe zaten var"));
    }
    // The shared writers take an on-disk source for the metadata; use a scratch directory.
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let scratch = std::env::temp_dir().join(format!(
        "rf-archive-mkdir-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    fs::create_dir_all(&scratch)?;
    let mtime = fs::metadata(&scratch).and_then(|m| m.modified()).ok();
    let item = Item { path: scratch.clone(), name: full, is_dir: true, size: 0, mtime, mode: 0 };
    let res = rewrite(archive, opts, &|_| false, &|_| None, vec![item], progress, cancelled);
    let _ = fs::remove_dir(&scratch);
    let info = res?;
    Ok(EditStats { added_dirs: 1, archive_bytes: info.archive_bytes, ..Default::default() })
}

fn ensure_editable(archive: &Path) -> Result<()> {
    if !is_editable(archive) {
        bail!(crate::tr::tr("Bu arşiv biçimi düzenlenemez"));
    }
    Ok(())
}

/// One edit of an archive at a time (issue 5264). A second edit of the same archive waits until the first
/// one is done. Both edits would otherwise share the same `.part` file. The second edit would
/// remove the first edit part file as a stale leftover. The first edit would then rename the
/// half written second part file over the archive and report success. Each edit also has to
/// read the entries the edit before it left behind. Waiting edits keep the order they came in.
/// Each edit takes a ticket and only the first ticket for its archive may run. A rename from
/// one name to the next name then sees the name the edit before it made. A waiting edit can
/// still be cancelled and its ticket leaves the queue.
struct Editing(u64);

static EDITING: std::sync::Mutex<Vec<(PathBuf, u64)>> = std::sync::Mutex::new(Vec::new());
static NEXT_TICKET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Editing {
    fn wait(archive: &Path, cancelled: &dyn Fn() -> bool) -> Result<Editing> {
        let key = fs::canonicalize(archive).unwrap_or_else(|_| archive.to_path_buf());
        // Windows paths name the same file in any letter case.
        #[cfg(windows)]
        let key = PathBuf::from(key.to_string_lossy().to_lowercase());
        let ticket = NEXT_TICKET.fetch_add(1, Ordering::Relaxed);
        EDITING.lock().unwrap_or_else(|e| e.into_inner()).push((key.clone(), ticket));
        loop {
            {
                let queue = EDITING.lock().unwrap_or_else(|e| e.into_inner());
                let first = queue.iter().find(|(path, _)| *path == key).map(|(_, t)| *t);
                if first == Some(ticket) {
                    return Ok(Editing(ticket));
                }
            }
            if cancelled() {
                EDITING.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, t)| *t != ticket);
                return Err(Cancelled.into());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

impl Drop for Editing {
    fn drop(&mut self) {
        EDITING.lock().unwrap_or_else(|e| e.into_inner()).retain(|(_, t)| *t != self.0);
    }
}

struct Info {
    removed: u64,
    mapped: u64,
    archive_bytes: u64,
}

fn check(ctx: &mut CompressCtx) -> Result<()> {
    if (ctx.cancelled)() {
        ctx.was_cancelled = true;
        bail!("iptal");
    }
    Ok(())
}

/// Rewrites `archive` without the entries `removed` selects and with `items` appended.
fn rewrite(
    archive: &Path,
    opts: &Options,
    removed: &dyn Fn(&str) -> bool,
    mapper: &dyn Fn(&str) -> Option<String>,
    items: Vec<Item>,
    progress: &mut dyn FnMut(Progress),
    cancelled: &dyn Fn() -> bool,
) -> Result<Info> {
    let kind = kind_of(archive).context(crate::tr::tr("Desteklenmeyen arşiv türü"))?;
    // An archive opened through a link: the file the link leads to is the one to change. A rename over the link itself put a new
    // archive in the link's place and left the real one as it was.
    let real = match fs::symlink_metadata(archive) {
        Ok(m) if m.is_symlink() => fs::canonicalize(archive)?,
        _ => archive.to_path_buf(),
    };
    let part = crate::part_path(&real);
    let _ = fs::remove_file(&part); // stale leftover of a crashed edit
    let new_total: u64 = items.iter().map(|i| i.size).sum();
    let mut ctx = CompressCtx {
        progress,
        cancelled,
        done: 0,
        total: new_total,
        last_emit: 0,
        was_cancelled: false,
        current: String::new(),
    };
    // Counts the entries `mapper` actually renamed.
    let mapped = Cell::new(0u64);
    let map = |n: &str| {
        let r = mapper(n);
        if r.is_some() {
            mapped.set(mapped.get() + 1);
        }
        r
    };
    let res = match kind {
        Kind::Zip => rewrite_zip(archive, &part, opts, removed, &map, &items, &mut ctx),
        Kind::SevenZ => rewrite_7z(archive, &part, opts, removed, &map, &items, &mut ctx),
        _ => rewrite_tar(kind, archive, &part, removed, &map, &items, &mut ctx),
    };
    let archive = real.as_path();
    match res {
        Ok(n) if n == 0 && items.is_empty() && mapped.get() == 0 => {
            let _ = fs::remove_file(&part);
            Ok(Info { removed: 0, mapped: 0, archive_bytes: fs::metadata(archive).map(|m| m.len()).unwrap_or(0) })
        }
        Ok(n) => {
            // the changed archive takes the place of the old one, so who may read it stays as it was: a private one was open to all
            #[cfg(not(windows))]
            if let Ok(m) = fs::metadata(archive) {
                let _ = fs::set_permissions(&part, m.permissions());
            }
            // (a changed download is still one: what is extracted from it is marked by it)
            super::quarantine::path(&super::quarantine::of(archive), &part);
            if let Err(e) = fs::rename(&part, archive) {
                let _ = fs::remove_file(&part);
                return Err(anyhow::Error::new(e).context(crate::tr::tr("Arşiv güncellenemedi: {path}").replace("{path}", &archive.display().to_string())));
            }
            ctx.emit(true);
            Ok(Info { removed: n, mapped: mapped.get(), archive_bytes: fs::metadata(archive).map(|m| m.len()).unwrap_or(0) })
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            if ctx.was_cancelled || (ctx.cancelled)() { Err(Cancelled.into()) } else { Err(e) }
        }
    }
}

fn rewrite_zip(
    archive: &Path,
    part: &Path,
    opts: &Options,
    removed: &dyn Fn(&str) -> bool,
    map: &dyn Fn(&str) -> Option<String>,
    items: &[Item],
    ctx: &mut CompressCtx,
) -> Result<u64> {
    let mut za = zip::ZipArchive::new(BufReader::new(open_source(archive)?)).context(crate::tr::tr("Zip dosyası okunamadı"))?;
    let names = names::Names::of_zip(&mut za);
    let mut encrypted = false;
    let mut keep_bytes = 0u64;
    for i in 0..za.len() {
        let f = za.by_index_raw(i).context(crate::tr::tr("Zip girdisi okunamadı"))?;
        encrypted |= f.encrypted();
        let name = names.name(f.name_raw(), f.name().context(crate::tr::tr("Zip girdi adı çözülemedi"))?).into_owned();
        if !removed(&name) {
            keep_bytes = keep_bytes.saturating_add(f.compressed_size());
        }
    }
    ctx.total = ctx.total.saturating_add(keep_bytes);
    // A file added to a protected archive is protected too, with the password the archive has: without one it went in for anyone to
    // read, and with a mistyped one the archive ended up with two passwords (a private security report).
    if encrypted && items.iter().any(|i| !i.is_dir) {
        super::check_password(archive, opts)?;
    }
    // (the same bytes as the files that are there: a second reading of the password would be a second password)
    let pw = if encrypted { super::zip_password(&mut za, opts) } else { None };
    let mut zw = zip::ZipWriter::new(BufWriter::with_capacity(CHUNK, crate::create_part(part)?));
    let mut n_removed = 0u64;
    for i in 0..za.len() {
        check(ctx)?;
        let f = za.by_index_raw(i).context(crate::tr::tr("Zip girdisi okunamadı"))?;
        let name = names.name(f.name_raw(), f.name().context(crate::tr::tr("Zip girdi adı çözülemedi"))?).into_owned();
        if removed(&name) {
            n_removed += 1;
            continue;
        }
        let csize = f.compressed_size();
        match map(&name) {
            Some(new) => zw.raw_copy_file_rename(f, new.as_str()).context(crate::tr::tr("Zip girdisi kopyalanamadı"))?,
            // names whose code page was guessed are stored as UTF-8: the names left after the edit may be too few to guess from again
            None if names.guessed(f.name_raw(), &f.name().unwrap_or_default()) => {
                zw.raw_copy_file_rename(f, name.as_str()).context(crate::tr::tr("Zip girdisi kopyalanamadı"))?
            }
            None => zw.raw_copy_file(f).context(crate::tr::tr("Zip girdisi kopyalanamadı"))?,
        }
        ctx.current = name;
        ctx.done = ctx.done.saturating_add(csize);
        ctx.emit(false);
    }
    for item in items {
        zip_put(&mut zw, item, 5, pw.as_ref().map(|p| p.as_slice()), ctx)?;
    }
    // (the text a ZIP can carry for the whole archive)
    zw.set_raw_comment(za.comment().into())?;
    zw.finish()?.flush()?;
    Ok(n_removed)
}

/// The old archive for raw block copies: a seek to where it already is keeps the read buffer.
struct Packed {
    r: BufReader<Box<dyn ReadSeek>>,
    at: Option<u64>,
}

/// [`Packed`] reporting the bytes copied and honouring cancel.
struct Copying<'a, 'b> {
    src: &'a mut Packed,
    ctx: &'a mut CompressCtx<'b>,
}

impl Read for Copying<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if (self.ctx.cancelled)() {
            self.ctx.was_cancelled = true;
            return Err(io::Error::other("iptal"));
        }
        let n = self.src.r.read(buf)?;
        self.src.at = self.src.at.map(|p| p + n as u64);
        self.ctx.done += n as u64;
        self.ctx.emit(false);
        Ok(n)
    }
}

impl Seek for Copying<'_, '_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        if let SeekFrom::Start(p) = to {
            if self.src.at == Some(p) {
                return Ok(p);
            }
        }
        let p = self.src.r.seek(to)?;
        self.src.at = Some(p);
        Ok(p)
    }
}

/// What the thread decoding a block sends: one kept entry's data in pieces, then `End`.
enum Piece {
    Data(Vec<u8>),
    End,
    Failed(sevenz_rust2::Error),
}

/// One kept entry's data from the decoding thread, as the encoder reads it.
struct Piped<'a, 'b> {
    rx: &'a mpsc::Receiver<Piece>,
    ctx: &'a RefCell<&'a mut CompressCtx<'b>>,
    buf: Vec<u8>,
    at: usize,
    end: bool,
}

impl Read for Piped<'_, '_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.end {
            return Ok(0);
        }
        {
            let mut c = self.ctx.borrow_mut();
            if (c.cancelled)() {
                c.was_cancelled = true;
                return Err(io::Error::other("iptal"));
            }
        }
        if self.at == self.buf.len() {
            match self.rx.recv() {
                Ok(Piece::Data(v)) => (self.buf, self.at) = (v, 0),
                Ok(Piece::End) => {
                    self.end = true;
                    return Ok(0);
                }
                Ok(Piece::Failed(e)) => return Err(io::Error::other(e)),
                Err(_) => return Err(io::Error::other("7z block decoder stopped")),
            }
        }
        let n = out.len().min(self.buf.len() - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        let mut c = self.ctx.borrow_mut();
        c.done += n as u64;
        c.emit(false);
        Ok(n)
    }
}

/// The decoding thread's source: fails once the encoder no longer wants its data.
struct Stoppable<'a> {
    r: BufReader<Box<dyn ReadSeek>>,
    stop: &'a AtomicBool,
}

impl Read for Stoppable<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(io::Error::other("iptal"));
        }
        self.r.read(buf)
    }
}

impl Seek for Stoppable<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.r.seek(to)
    }
}

/// 7z has no password check value: the smallest encrypted entry with a CRC is decoded to test it.
fn sz_check_password(archive: &Path, ar: &sevenz_rust2::Archive, opts: &Options) -> Result<()> {
    let aes = |b: &sevenz_rust2::Block| b.coders.iter().any(|c| c.encoder_method_id() == sevenz_rust2::EncoderMethod::ID_AES256_SHA256);
    let pick = (0..ar.blocks.len())
        // (an empty block says nothing about the password)
        .filter(|&b| aes(&ar.blocks[b]) && ar.blocks[b].get_unpack_size() > 0)
        .map(|b| {
            let block = &ar.blocks[b];
            let first = ar.stream_map.block_first_file_index.get(b).copied();
            let first = first.filter(|&i| ar.stream_map.file_block_index.get(i) == Some(&Some(b))).and_then(|i| ar.files.get(i));
            match first {
                Some(e) if e.size > 0 && (e.has_crc || block.has_crc && e.size == block.get_unpack_size()) => (false, e.size, b),
                _ => (true, block.get_unpack_size(), b),
            }
        })
        .min();
    let Some((whole, _, b)) = pick else { return Ok(()) };
    let pw = sz_password(opts);
    let mut src = BufReader::with_capacity(CHUNK, open_source(archive)?);
    let (mut want, mut read) = (0u64, 0u64);
    sevenz_rust2::BlockDecoder::new(1, b, ar, &pw, &mut src)
        .for_each_entries(&mut |e, r| {
            want = want.saturating_add(e.size);
            read = read.saturating_add(io::copy(r, &mut io::sink())?);
            Ok(whole)
        })
        .map_err(|e| super::map_7z_pw(e, opts))?;
    if read != want {
        return Err(PasswordError::Wrong.into());
    }
    Ok(())
}

/// Encodes block `b` again without the removed entries, decoded on a helper thread.
#[allow(clippy::too_many_arguments)]
fn sz_reencode<W: Write + Seek>(
    sw: &mut sevenz_rust2::ArchiveWriter<W>,
    archive: &Path,
    ar: &sevenz_rust2::Archive,
    b: usize,
    removed: &dyn Fn(&str) -> bool,
    map: &dyn Fn(&str) -> Option<String>,
    opts: &Options,
    ctx: &mut CompressCtx,
) -> std::result::Result<(), sevenz_rust2::Error> {
    let first = ar.stream_map.block_first_file_index[b];
    let span = ar.stream_map.file_block_index[first..].iter().take_while(|x| **x == Some(b)).count();
    let members = &ar.files[first..first + span];
    let keep: Vec<bool> = members.iter().map(|e| e.has_stream && !removed(&e.name)).collect();
    let mut entries = Vec::new();
    for e in members.iter().zip(&keep).filter(|(_, k)| **k).map(|(e, _)| e) {
        let mut entry = e.clone();
        if let Some(new) = map(&e.name) {
            entry.name = new;
        }
        entries.push(entry);
    }
    let pw = sz_password(opts);
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        let (tx, rx) = mpsc::sync_channel::<Piece>(4);
        let stop = &stop;
        s.spawn(move || {
            let mut k = 0;
            let res = open_source(archive).map_err(sevenz_rust2::Error::from).and_then(|f| {
                let mut src = Stoppable { r: BufReader::with_capacity(CHUNK, f), stop };
                // one thread decodes far faster than the encoder takes it in, and spares its memory
                sevenz_rust2::BlockDecoder::new(1, b, ar, &pw, &mut src).for_each_entries(&mut |e, r| {
                    // the decoder hands over the block's entries in order, one call each
                    let i = k;
                    k += 1;
                    if members.get(i).is_none_or(|m| !std::ptr::eq(e, m)) {
                        return Err(sevenz_rust2::Error::Other("7z block entries out of order".into()));
                    }
                    if !keep[i] {
                        return Ok(true);
                    }
                    let mut left = e.size;
                    while left > 0 {
                        let mut buf = vec![0u8; left.min(CHUNK as u64) as usize];
                        let n = r.read(&mut buf)?;
                        if n == 0 {
                            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
                        }
                        buf.truncate(n);
                        left -= n as u64;
                        if tx.send(Piece::Data(buf)).is_err() {
                            return Ok(false);
                        }
                    }
                    Ok(tx.send(Piece::End).is_ok())
                })
            });
            if let Err(e) = res {
                let _ = tx.send(Piece::Failed(e));
            }
        });
        let cell = RefCell::new(&mut *ctx);
        let readers = (0..entries.len())
            .map(|_| sevenz_rust2::SourceReader::new(Piped { rx: &rx, ctx: &cell, buf: Vec::new(), at: 0, end: false }))
            .collect();
        let res = sw.push_archive_entries(entries, readers).map(|_| ());
        stop.store(true, Ordering::Relaxed);
        drop(rx);
        res
    })
}

/// Copies untouched blocks as they are, so a rename writes only a new header.
fn rewrite_7z(
    archive: &Path,
    part: &Path,
    opts: &Options,
    removed: &dyn Fn(&str) -> bool,
    map: &dyn Fn(&str) -> Option<String>,
    items: &[Item],
    ctx: &mut CompressCtx,
) -> Result<u64> {
    // Header-encrypted archives only open with the password; otherwise look at the coders.
    let (ar, header_encrypted) = match open_7z_archive(archive, &Options::default()) {
        Ok(a) => (a, false),
        Err(e) if e.downcast_ref::<PasswordError>() == Some(&PasswordError::Required) => {
            (open_7z_archive(archive, opts)?, true)
        }
        Err(e) => return Err(e),
    };
    let encrypted = header_encrypted || sz_is_encrypted(&ar);
    if encrypted && opts.pw().is_none() {
        return Err(PasswordError::Required.into());
    }
    // The new header is encrypted with this password, and copied blocks are never decoded.
    if encrypted && !header_encrypted {
        sz_check_password(archive, &ar, opts)?;
    }
    let pw = if encrypted { opts.pw() } else { None };

    let blocks = ar.blocks.len();
    let (mut files, mut gone, mut crcs, mut kept) = (vec![0usize; blocks], vec![0usize; blocks], vec![true; blocks], vec![0u64; blocks]);
    for (e, b) in ar.files.iter().zip(&ar.stream_map.file_block_index) {
        let Some(b) = b.filter(|_| e.has_stream) else { continue };
        files[b] += 1;
        crcs[b] &= e.has_crc;
        if removed(&e.name) {
            gone[b] += 1;
        } else {
            kept[b] = kept[b].saturating_add(e.size);
        }
    }
    // A raw copy needs every entry's CRC (a lone entry may keep it on the block).
    let raw: Vec<bool> = (0..blocks).map(|b| gone[b] == 0 && (crcs[b] || files[b] == 1 && ar.blocks[b].has_crc)).collect();
    let (firsts, sizes) = (ar.stream_map.block_first_pack_stream_index(), ar.pack_sizes());
    for b in (0..blocks).filter(|&b| files[b] > 0) {
        ctx.total = ctx.total.saturating_add(if raw[b] {
            let end = firsts.get(b + 1).copied().unwrap_or(sizes.len());
            sizes.get(firsts[b]..end).map_or(0, |s| s.iter().copied().fold(0u64, u64::saturating_add))
        } else {
            kept[b]
        });
    }

    let file = crate::create_part(part).with_context(|| crate::tr::tr("7z oluşturulamadı"))?;
    let mut sw = sevenz_rust2::ArchiveWriter::new(BufWriter::with_capacity(CHUNK, file))
        .map_err(|e| anyhow::Error::new(e).context(crate::tr::tr("7z oluşturulamadı")))?;
    sw.set_content_methods(sz_content_methods_mt(5, pw, true, None));
    let mut src = Packed { r: BufReader::with_capacity(CHUNK, open_source(archive)?), at: None };
    let mut n_removed = 0u64;
    let mut written = vec![false; blocks];
    for (e, b) in ar.files.iter().zip(&ar.stream_map.file_block_index) {
        if e.is_anti_item {
            continue;
        }
        if removed(&e.name) {
            n_removed += 1;
            continue;
        }
        check(ctx)?;
        let failed = |err: sevenz_rust2::Error| {
            anyhow::Error::new(err).context(crate::tr::tr("7z'ye yazılamadı: {name}").replace("{name}", &e.name))
        };
        let Some(b) = b.filter(|_| e.has_stream) else {
            let mut entry = e.clone();
            if let Some(new) = map(&e.name) {
                entry.name = new;
            }
            sw.push_archive_entry::<&[u8]>(entry, None).map_err(failed)?;
            continue;
        };
        // a block goes out whole, at its first kept entry
        if std::mem::replace(&mut written[b], true) {
            continue;
        }
        ctx.current = e.name.clone();
        if raw[b] {
            let mut from = Copying { src: &mut src, ctx: &mut *ctx };
            sw.push_raw_block(&ar, b, &mut from, |e| map(&e.name).unwrap_or_else(|| e.name.clone())).map_err(failed)?;
        } else {
            sz_reencode(&mut sw, archive, &ar, b, removed, map, opts, ctx).map_err(failed)?;
        }
    }
    sw.set_content_methods(sz_content_methods(5, pw));
    for item in items {
        sz_put(&mut sw, item, ctx)?;
    }
    sw.finish()?.flush()?;
    Ok(n_removed)
}

fn rewrite_tar(
    kind: Kind,
    archive: &Path,
    part: &Path,
    removed: &dyn Fn(&str) -> bool,
    map: &dyn Fn(&str) -> Option<String>,
    items: &[Item],
    ctx: &mut CompressCtx,
) -> Result<u64> {
    let old_len = super::source_len(archive)?;
    ctx.total = ctx.total.saturating_add(old_len);
    let counter = Rc::new(Cell::new(0u64));
    let mut ar = tar::Archive::new(open_stream(kind, archive, counter.clone())?);
    let out = BufWriter::with_capacity(CHUNK, crate::create_part(part)?);
    let n: u64;
    let finish: Box<dyn FnOnce() -> io::Result<()>>;
    match kind {
        Kind::Tar => {
            let (k, out) = tar_copy(out, &mut ar, &counter, old_len, removed, map, items, ctx)?;
            n = k;
            finish = Box::new(move || out.into_inner().map_err(|e| e.into_error())?.flush());
        }
        Kind::TarGz => {
            let enc = flate2::write::GzEncoder::new(out, flate2::Compression::new(6));
            let (k, enc) = tar_copy(enc, &mut ar, &counter, old_len, removed, map, items, ctx)?;
            n = k;
            finish = Box::new(move || enc.finish()?.flush());
        }
        Kind::TarZst => {
            let enc = zstd::Encoder::new(out, zstd_level(5))?;
            let (k, enc) = tar_copy(enc, &mut ar, &counter, old_len, removed, map, items, ctx)?;
            n = k;
            finish = Box::new(move || enc.finish()?.flush());
        }
        Kind::TarXz => {
            let enc = lzma_rust2::XzWriter::new(out, lzma_rust2::XzOptions::with_preset(5))?;
            let (k, enc) = tar_copy(enc, &mut ar, &counter, old_len, removed, map, items, ctx)?;
            n = k;
            finish = Box::new(move || enc.finish()?.flush());
        }
        Kind::TarBz2 => {
            let enc = bzip2::write::BzEncoder::new(out, bzip2::Compression::new(6));
            let (k, enc) = tar_copy(enc, &mut ar, &counter, old_len, removed, map, items, ctx)?;
            n = k;
            finish = Box::new(move || enc.finish()?.flush());
        }
        _ => bail!(crate::tr::tr("Bu arşiv biçimi düzenlenemez")),
    }
    finish().context(crate::tr::tr("Arşiv yazılamadı"))?;
    Ok(n)
}

/// Copies the old tar entries (minus the removed ones) into a new builder, then the new items.
fn tar_copy<W: Write, R: Read>(
    w: W,
    ar: &mut tar::Archive<R>,
    counter: &Rc<Cell<u64>>,
    old_len: u64,
    removed: &dyn Fn(&str) -> bool,
    map: &dyn Fn(&str) -> Option<String>,
    items: &[Item],
    ctx: &mut CompressCtx,
) -> Result<(u64, W)> {
    let mut tb = tar::Builder::new(w);
    let mut n_removed = 0u64;
    for e in ar.entries().context(crate::tr::tr("Tar okunamadı"))? {
        check(ctx)?;
        let mut e = e.and_then(crate::holes::Entry::new).context(crate::tr::tr("Tar girdisi okunamadı"))?;
        let t = e.header().entry_type();
        if !(t.is_file() || t.is_dir() || t.is_contiguous() || t.is_gnu_sparse() || t.is_symlink() || t.is_hard_link()) {
            continue; // pax / GNU metadata records are regenerated by the builder
        }
        let name = String::from_utf8_lossy(&e.path_bytes()).into_owned();
        if removed(&name) {
            n_removed += 1;
            continue;
        }
        let new_name = map(&name).unwrap_or_else(|| name.clone());
        let mut h = e.header().clone();
        if t.is_symlink() || t.is_hard_link() {
            let target = e.link_name().context(crate::tr::tr("Tar bağlantısı okunamadı"))?.map(|l| l.into_owned());
            match target {
                Some(l) => tb.append_link(&mut h, &new_name, l)?,
                None => continue,
            }
        } else {
            // the data is read whole, holes filled in, so the header has to say that size: the old one may hold another, or none
            // (a file over 8 GB has it in a record beside the header)
            if t.is_gnu_sparse() {
                h.set_entry_type(tar::EntryType::Regular);
                if let Some(g) = h.as_gnu_mut() {
                    g.sparse.iter_mut().for_each(|s| (s.offset, s.numbytes) = ([0; 12], [0; 12]));
                    (g.isextended, g.realsize) = ([0], [0; 12]);
                }
            }
            h.set_size(if t.is_dir() { 0 } else { e.size() });
            tb.append_data(&mut h, &new_name, &mut e).with_context(|| crate::tr::tr("Kopyalanamadı: {name}").replace("{name}", &name.to_string()))?;
        }
        ctx.current = name;
        ctx.done = counter.get();
        ctx.emit(false);
    }
    ctx.done = old_len;
    for item in items {
        tar_put(&mut tb, item, ctx)?;
    }
    Ok((n_removed, tb.into_inner()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use crate::{CompressOptions, Format, compress_with, extract_with, list_with, part_path};
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-edit2-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn opts(p: Option<&str>) -> Options {
        Options { password: p.map(|s| s.to_owned().into()), ..Default::default() }
    }

    /// proje/{a.txt, sub/b.txt, sub/deep/c.txt, empty/}
    fn build(format: Option<Format>, name: &str, pw: Option<&str>) -> (PathBuf, PathBuf) {
        let out = tmp("b");
        let root = out.join("proje");
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::create_dir_all(root.join("empty")).unwrap();
        fs::write(root.join("a.txt"), b"merhaba").unwrap();
        fs::write(root.join("sub/b.txt"), b"ikinci").unwrap();
        fs::write(root.join("sub/deep/c.txt"), b"ucuncu").unwrap();
        let arch = out.join(name);
        match format {
            Some(format) => {
                let co = CompressOptions { password: pw.map(String::from), ..Default::default() };
                compress_with(&[root], &arch, format, 5, &co, &mut |_| {}, &|| false).unwrap();
            }
            None => {
                // tar.gz has no writer in the public API; build it directly
                let enc = flate2::write::GzEncoder::new(File::create(&arch).unwrap(), flate2::Compression::new(6));
                let mut tb = tar::Builder::new(enc);
                tb.append_dir_all("proje", &root).unwrap();
                tb.into_inner().unwrap().finish().unwrap();
            }
        }
        (out, arch)
    }

    /// A saved copy takes the place of the member it was taken from, again and again, and of nothing else: not of a member of
    /// another archive at the same path, and not where two members share the name.
    #[test]
    fn a_copy_goes_back_only_to_its_own_member() {
        let (out, arch) = build(Some(Format::Zip), "a.zip", None);
        let copy = out.join("b.txt");
        fs::write(&copy, b"first save, longer").unwrap();
        let was = std::sync::Mutex::new(member(&arch, "proje/sub/b.txt", &opts(None)).unwrap().expect("one file is there"));
        let put = |was: &std::sync::Mutex<Member>| put_back(&arch, &copy, was, &opts(None), &mut |_| {}, &|| false);
        let before = names(&arch, &opts(None));
        put(&was).unwrap();
        assert_eq!(names(&arch, &opts(None)).len(), before.len());
        assert_eq!(member(&arch, "proje/sub/b.txt", &opts(None)).unwrap().unwrap().size(), 18);
        fs::write(&copy, b"second").unwrap();
        put(&was).expect("the member it wrote itself is known");
        // another archive takes the path
        let (out2, other) = build(Some(Format::Zip), "a.zip", None);
        fs::write(out2.join("proje/sub/b.txt"), b"someone else's report").unwrap();
        fs::remove_file(&other).unwrap();
        compress_with(&[out2.join("proje")], &other, Format::Zip, 5, &CompressOptions::default(), &mut |_| {}, &|| false).unwrap();
        fs::copy(&other, &arch).unwrap();
        let bytes = fs::read(&arch).unwrap();
        let e = put(&was).unwrap_err();
        assert!(e.downcast_ref::<MemberChanged>().is_some(), "{e:#}");
        assert_eq!(fs::read(&arch).unwrap(), bytes, "nothing was written");
        // names that are not one file's alone
        let entry = |path: &str, is_dir| crate::ArchiveEntry { path: path.into(), size: 1, packed: 1, is_dir, modified_ms: 0, encrypted: false, is_link: false };
        assert!(member_among(&[entry("note.txt", false), entry("x", false)], "note.txt").is_some());
        assert!(member_among(&[entry("note.txt", false), entry("NOTE.TXT", false)], "note.txt").is_none());
        assert!(member_among(&[entry("note.txt", false), entry("note.txt/a", false)], "note.txt").is_none());
        assert!(member_among(&[entry("note.txt", true)], "note.txt").is_none());
        assert!(member_among(&[], "note.txt").is_none());
        let _ = fs::remove_dir_all(&out);
        let _ = fs::remove_dir_all(&out2);
    }

    /// `work.zip.part` beside `work.zip` is somebody's (a browser names an unfinished download so): an edit that works and one that
    /// fails both leave it.
    #[test]
    fn a_part_file_of_someone_else_stays() {
        let (out, arch) = build(Some(Format::Zip), "work.zip", None);
        let theirs = out.join("work.zip.part");
        fs::write(&theirs, b"a download").unwrap();
        delete(&arch, &["proje/a.txt".to_string()], &opts(None), &mut |_| {}, &|| false).unwrap();
        assert_eq!(fs::read(&theirs).unwrap(), b"a download");
        fs::write(&arch, b"not an archive").unwrap();
        assert!(delete(&arch, &["proje/sub/b.txt".to_string()], &opts(None), &mut |_| {}, &|| false).is_err());
        assert_eq!(fs::read(&theirs).unwrap(), b"a download");
        assert_eq!(fs::read_dir(&out).unwrap().count(), 3, "nothing of ours is left");
        let _ = fs::remove_dir_all(&out);
    }

    fn names(arch: &Path, o: &Options) -> Vec<String> {
        let mut v: Vec<String> = list_with(arch, o).unwrap().iter().map(|e| norm(&e.path)).collect();
        v.sort();
        v
    }

    fn run_rename(arch: &Path, from: &str, to: &str, o: &Options) -> Result<EditStats> {
        rename(arch, from, to, o, &mut |_| {}, &|| false)
    }

    fn err(r: Result<EditStats>) -> String {
        format!("{:#}", r.unwrap_err())
    }

    /// A second edit of the same archive waits for the first. Cancelling it leaves what the
    /// first one wrote. The archive keeps its old entries and gains the first file.
    #[test]
    fn two_edits_of_one_archive_do_not_mix() {
        let (out, arch) = build(Some(Format::Zip), "two.zip", None);
        let part = part_path(&arch);
        // Each edit stops once after its part file exists until the test lets it go on.
        let edit = |name: &'static str, cancel: bool| {
            let file = out.join(name);
            fs::write(&file, vec![b'x'; 200_000]).unwrap();
            let (arch, part) = (arch.clone(), part.clone());
            let ((started, has_started), (go, may_go)) = (mpsc::channel(), mpsc::channel::<()>());
            let t = std::thread::spawn(move || {
                let stopped = Cell::new(false);
                add(&arch, &[file], "", &opts(None), &mut |_| {}, &|| {
                    if !stopped.get() && part.exists() {
                        stopped.set(true);
                        let _ = started.send(());
                        let _ = may_go.recv();
                    }
                    cancel && stopped.get()
                })
                .map(|_| ())
                .map_err(|e| format!("{e:#}"))
            });
            (has_started, go, t)
        };
        let (a_started, a_go, a) = edit("a.bin", false);
        a_started.recv().unwrap();
        let (b_started, b_go, b) = edit("b.bin", true);
        let _ = b_started.recv_timeout(std::time::Duration::from_secs(3));
        a_go.send(()).unwrap();
        let a = a.join().unwrap();
        let _ = b_go.send(());
        let b = b.join().unwrap();
        assert_eq!(a, Ok(()));
        assert!(b.is_err(), "{b:?}");
        let n = names(&arch, &opts(None));
        assert!(n.contains(&"a.bin".to_string()), "{n:?}");
        assert!(n.contains(&"proje/a.txt".to_string()), "{n:?}");
        assert!(!n.contains(&"b.bin".to_string()), "{n:?}");
        let _ = fs::remove_dir_all(&out);
    }

    /// Waiting edits of one archive run in the order they came in. The third edit must not
    /// pass the second edit. A cancelled waiting edit leaves the queue and frees the next edit.
    #[test]
    fn waiting_edits_of_one_archive_keep_their_order() {
        let out = tmp("order");
        let arch = out.join("order.zip");
        fs::write(&arch, b"zip").unwrap();
        let key = fs::canonicalize(&arch).unwrap();
        #[cfg(windows)]
        let key = PathBuf::from(key.to_string_lossy().to_lowercase());
        let queued = |want: usize| {
            for _ in 0..200 {
                let queue = EDITING.lock().unwrap_or_else(|e| e.into_inner());
                let count = queue.iter().filter(|(path, _)| *path == key).count();
                drop(queue);
                if count == want {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("queue did not reach {want}");
        };
        let holder = Editing::wait(&arch, &|| false).unwrap();
        let (order_tx, order_rx) = mpsc::channel::<&'static str>();
        let waiter = |name: &'static str, cancel: std::sync::Arc<AtomicBool>| {
            let arch = arch.clone();
            let order_tx = order_tx.clone();
            std::thread::spawn(move || {
                let edit = Editing::wait(&arch, &move || cancel.load(Ordering::Relaxed));
                if edit.is_ok() {
                    let _ = order_tx.send(name);
                }
                edit.map(|_| ()).map_err(|e| format!("{e:#}"))
            })
        };
        let never = || std::sync::Arc::new(AtomicBool::new(false));
        let second = waiter("second", never());
        queued(2);
        let third = waiter("third", never());
        queued(3);
        drop(holder);
        assert_eq!(order_rx.recv().unwrap(), "second");
        assert_eq!(order_rx.recv().unwrap(), "third");
        assert_eq!(second.join().unwrap(), Ok(()));
        assert_eq!(third.join().unwrap(), Ok(()));

        let holder = Editing::wait(&arch, &|| false).unwrap();
        let cancel = never();
        let cancelled = waiter("cancelled", cancel.clone());
        queued(2);
        let next = waiter("next", never());
        queued(3);
        cancel.store(true, Ordering::Relaxed);
        queued(2);
        drop(holder);
        assert_eq!(order_rx.recv().unwrap(), "next");
        assert!(cancelled.join().unwrap().is_err());
        assert_eq!(next.join().unwrap(), Ok(()));
        let _ = fs::remove_dir_all(&out);
    }

    fn check_format(format: Option<Format>, name: &str) {
        let (out, arch) = build(format, name, None);
        let o = opts(None);
        // file
        let st = run_rename(&arch, "proje/a.txt", "z.txt", &o).unwrap();
        assert_eq!(st.renamed, 1);
        let n = names(&arch, &o);
        assert!(n.contains(&"proje/z.txt".to_string()) && !n.contains(&"proje/a.txt".to_string()), "{n:?}");
        // folder (with explicit dir entry and children)
        let st = run_rename(&arch, "proje/sub", "yeni", &o).unwrap();
        assert!(st.renamed >= 3, "{st:?}");
        let n = names(&arch, &o);
        assert!(n.contains(&"proje/yeni/deep/c.txt".to_string()), "{n:?}");
        assert!(!n.iter().any(|x| x.starts_with("proje/sub")), "{n:?}");
        // content intact after extraction
        let dest = out.join("x");
        extract_with(&arch, &dest, &o, &mut |_| {}, &|| false).unwrap();
        assert_eq!(fs::read(dest.join("proje/yeni/deep/c.txt")).unwrap(), b"ucuncu");
        assert_eq!(fs::read(dest.join("proje/z.txt")).unwrap(), b"merhaba");
        // errors
        assert!(err(run_rename(&arch, "proje/z.txt", "YENI", &o)).contains("zaten var"));
        assert!(err(run_rename(&arch, "proje/yok.txt", "q", &o)).contains("Öğe bulunamadı"));
        for bad in ["", ".", "..", "a/b", r"a\b", "a:b", "a*", "a?", "a\"", "a<", "a>", "a|"] {
            assert!(err(run_rename(&arch, "proje/z.txt", bad, &o)).contains("Geçersiz ad"), "{bad}");
        }
        // case-only change is allowed
        run_rename(&arch, "proje/z.txt", "Z.txt", &o).unwrap();
        assert!(names(&arch, &o).contains(&"proje/Z.txt".to_string()));
        assert!(!part_path(&arch).exists());

        // create_dir
        create_dir(&arch, "proje", "klasor", &o, &mut |_| {}, &|| false).unwrap();
        create_dir(&arch, "proje/klasor", "ic", &o, &mut |_| {}, &|| false).unwrap();
        let n = names(&arch, &o);
        assert!(n.contains(&"proje/klasor".to_string()) && n.contains(&"proje/klasor/ic".to_string()), "{n:?}");
        let e = err(create_dir(&arch, "proje", "KLASOR", &o, &mut |_| {}, &|| false));
        assert!(e.contains("zaten var"), "{e}");
        let e = err(create_dir(&arch, "proje", "a/b", &o, &mut |_| {}, &|| false));
        assert!(e.contains("Geçersiz ad"), "{e}");
        let dest = out.join("y");
        extract_with(&arch, &dest, &o, &mut |_| {}, &|| false).unwrap();
        assert!(dest.join("proje/klasor/ic").is_dir());
        let _ = fs::remove_dir_all(&out);
    }

    /// The comment of a ZIP is not part of any entry: every edit dropped it.
    #[test]
    fn an_edit_keeps_the_comment_of_a_zip() {
        let (out, arch) = build(None, "c.tar.gz", None);
        fs::remove_file(&arch).unwrap();
        let arch = out.join("c.zip");
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        for name in ["a.txt", "b.txt"] {
            zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(b"x").unwrap();
        }
        zw.set_comment("Licence: see a.txt").unwrap();
        zw.finish().unwrap();
        let comment = || zip::ZipArchive::new(File::open(&arch).unwrap()).unwrap().comment().to_vec();
        run_rename(&arch, "a.txt", "c.txt", &opts(None)).unwrap();
        assert_eq!(comment(), b"Licence: see a.txt");
        delete(&arch, &["b.txt".to_string()], &opts(None), &mut |_| {}, &|| false).unwrap();
        assert_eq!(comment(), b"Licence: see a.txt");
        assert_eq!(names(&arch, &opts(None)), ["c.txt"]);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn replace_keeps_archive_members_that_differ_only_in_case() {
        let out = tmp("replace-case");
        let arch = out.join("both.zip");
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        for (name, data) in [("README.txt", "first"), ("Readme.txt", "replace"), ("docs/old", "keep"), ("Docs/old", "stays"), ("docs/fresh", "keep too"), ("Docs/fresh", "replace")] {
            zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(data.as_bytes()).unwrap();
        }
        zw.finish().unwrap();
        let sources = [out.join("Readme.txt"), out.join("Docs")];
        fs::write(&sources[0], b"new").unwrap();
        fs::create_dir(&sources[1]).unwrap();
        fs::write(sources[1].join("fresh"), b"added").unwrap();
        let o = opts(None);
        let clashes = add_clashes(&arch, &sources, "", &o).unwrap();
        assert_eq!(clashes[0].1.size, 7, "the exact file is shown in the question");
        assert_eq!(clashes[1].1.path, "Docs");
        let st = add_with(&arch, &sources, "", &o, &|_| crate::Taken::Replace, &mut |_| {}, &|| false).unwrap();
        assert_eq!(st.removed, 2);
        let mut za = zip::ZipArchive::new(File::open(&arch).unwrap()).unwrap();
        for (name, data) in [("README.txt", "first"), ("Readme.txt", "new"), ("docs/old", "keep"), ("Docs/old", "stays"), ("docs/fresh", "keep too"), ("Docs/fresh", "added")] {
            let mut text = String::new();
            za.by_name(name).unwrap().read_to_string(&mut text).unwrap();
            assert_eq!(text, data, "{name}");
        }
        drop(za);
        let _ = fs::remove_dir_all(&out);
    }

    /// "Replace" for a folder took everything out of the archive that the old folder held.
    #[test]
    fn a_folder_that_replaces_one_in_an_archive_goes_into_it() {
        for ext in ["zip", "7z", "tar", "tar.gz"] {
            let out = tmp(&format!("replace-folder-{}", ext.replace('.', "-")));
            let arch = out.join(format!("backup.{ext}"));
            let write = |rel: &str, text: &str| {
                let p = out.join(rel);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, text).unwrap();
            };
            let o = opts(None);
            let read = || -> Vec<(String, String)> {
                let dest = tmp("replace-folder-out");
                extract_with(&arch, &dest, &o, &mut |_| {}, &|| false).unwrap();
                let mut all: Vec<_> = collect(&[dest.join("Photos")], &[]).unwrap().into_iter()
                    .filter(|i| !i.is_dir)
                    .map(|i| (i.name.strip_prefix("Photos/").unwrap().to_string(), fs::read_to_string(&i.path).unwrap()))
                    .collect();
                all.sort();
                let _ = fs::remove_dir_all(&dest);
                all
            };
            let is = |want: &[(&str, &str)]| {
                let want: Vec<(String, String)> = want.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect();
                assert_eq!(read(), want, "{ext}");
            };
            // what the archive has: "note" is a file there, "pic.txt" and "thing" are folders
            for (rel, text) in [("1.jpg", "old"), ("2.jpg", "old"), ("Edited/1.jpg", "old"), ("Edited/3.jpg", "old"), ("note", "old"), ("pic.txt/x", "old"), ("thing/x", "old")] {
                write(&format!("old/Photos/{rel}"), text);
            }
            if let Some(tar) = ext.strip_prefix("tar") {
                // (folders with no entries of their own, as many programs write them)
                let f = File::create(&arch).unwrap();
                let w: Box<dyn Write> = if tar.is_empty() { Box::new(f) } else { Box::new(flate2::write::GzEncoder::new(f, flate2::Compression::new(3))) };
                let mut tb = tar::Builder::new(w);
                for i in collect(&[out.join("old/Photos")], &[]).unwrap().iter().filter(|i| !i.is_dir) {
                    tb.append_path_with_name(&i.path, &i.name).unwrap();
                }
                tb.into_inner().unwrap().flush().unwrap();
            } else {
                let format = if ext == "7z" { Format::SevenZ } else { Format::Zip };
                crate::compress(&[out.join("old/Photos")], &arch, format, 5, &mut |_| {}, &|| false).unwrap();
            }
            for (rel, text) in [("2.JPG", "new"), ("4.jpg", "new"), ("EDITED/3.jpg", "new"), ("EDITED/More/5.jpg", "new"), ("note/y", "new"), ("pic.txt", "new"), ("thing", "new")] {
                write(&format!("new/Photos/{rel}"), text);
            }
            // the first free number is the name of another added one, which comes later ("thing") or came before ("pic.txt")
            for rel in ["note (2)/z", "pic (2).txt", "thing (2)"] {
                write(&format!("new/Photos/{rel}"), "new 2");
            }
            let src = [out.join("new/Photos")];
            let put = |taken: crate::Taken, stop_at: u32| {
                let asked = Cell::new(0);
                add_with(&arch, &src, "", &o, &|_| taken.clone(), &mut |_| {}, &|| asked.replace(asked.get() + 1) >= stop_at)
            };
            let before = fs::read(&arch).unwrap();
            // skipped, or stopped on the way: the archive stays as it was
            put(crate::Taken::Skip, u32::MAX).unwrap();
            assert!(put(crate::Taken::Replace, 4).unwrap_err().is::<Cancelled>());
            assert_eq!(fs::read(&arch).unwrap(), before, "{ext}");
            let st = put(crate::Taken::Replace, u32::MAX).unwrap();
            assert_eq!((st.removed, st.renamed), (2, 3), "{ext}: {st:?}");
            is(&[
                ("1.jpg", "old"), ("2.JPG", "new"), ("4.jpg", "new"), ("Edited/1.jpg", "old"), ("Edited/3.jpg", "new"), ("Edited/More/5.jpg", "new"),
                ("note", "old"), ("note (2)/z", "new 2"), ("note (3)/y", "new"), ("pic (2).txt", "new 2"), ("pic (3).txt", "new"), ("pic.txt/x", "old"),
                ("thing (2)", "new 2"), ("thing (3)", "new"), ("thing/x", "old"),
            ]);
            // an archive's own spelling of a folder is kept, so there are not two of them
            assert!(list_with(&arch, &o).unwrap().iter().all(|e| !e.path.contains("EDITED")), "{ext}");
            // both kept: beside it, as before
            assert_eq!(put(crate::Taken::KeepBoth, u32::MAX).unwrap().renamed, 1);
            assert_eq!(read().len(), 15, "{ext}");
            assert!(list_with(&arch, &o).unwrap().iter().any(|e| norm(&e.path) == "Photos (2)/EDITED/3.jpg"), "{ext}");
            // a file never takes a folder's place, nor a folder a file's
            write("list", "old");
            write("odd/Photos", "new");
            write("odd/list/z", "new");
            add(&arch, &[out.join("list")], "", &o, &mut |_| {}, &|| false).unwrap();
            let odd = [out.join("odd/Photos"), out.join("odd/list")];
            let st = add_with(&arch, &odd, "", &o, &|_| crate::Taken::Replace, &mut |_| {}, &|| false).unwrap();
            assert_eq!((st.removed, st.renamed), (0, 2), "{ext}: {st:?}");
            assert_eq!(read().len(), 15, "{ext}");
            let now: Vec<String> = list_with(&arch, &o).unwrap().iter().map(|e| norm(&e.path)).collect();
            assert!(["Photos (3)", "list", "list (2)/z"].iter().all(|p| now.iter().any(|n| n == p)), "{ext}: {now:?}");
            let _ = fs::remove_dir_all(&out);
        }
    }

    #[test]
    fn edit_zip() {
        check_format(Some(Format::Zip), "t.zip");
    }
    /// The archive is written anew by every edit: one only its owner could read was readable by everyone after the first.
    #[cfg(unix)]
    #[test]
    fn an_edit_keeps_who_may_read_the_archive() {
        use std::os::unix::fs::PermissionsExt;
        for (format, name) in [(Format::Zip, "p.zip"), (Format::SevenZ, "p.7z"), (Format::TarZst, "p.tar.zst")] {
            let (out, arch) = build(Some(format), name, None);
            for mode in [0o600, 0o640] {
                fs::set_permissions(&arch, fs::Permissions::from_mode(mode)).unwrap();
                create_dir(&arch, "", &format!("new{mode}"), &opts(None), &mut |_| {}, &|| false).unwrap();
                assert_eq!(fs::metadata(&arch).unwrap().permissions().mode() & 0o777, mode, "{name}");
            }
            let _ = fs::remove_dir_all(&out);
        }
    }

    #[test]
    fn edit_7z() {
        check_format(Some(Format::SevenZ), "t.7z");
    }
    /// `link.zip` on the desktop leads to an archive elsewhere: the edit changes that archive, and the link stays one.
    #[cfg(unix)]
    #[test]
    fn an_edit_through_a_link_changes_the_real_archive() {
        let (out, arch) = build(Some(Format::Zip), "real.zip", None);
        fs::create_dir(out.join("desk")).unwrap();
        let link = out.join("desk/link.zip");
        std::os::unix::fs::symlink("../real.zip", &link).unwrap();
        run_rename(&link, "proje/a.txt", "z.txt", &opts(None)).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(names(&arch, &opts(None)).contains(&"proje/z.txt".to_string()));
        assert_eq!(names(&link, &opts(None)), names(&arch, &opts(None)));
        assert!(!part_path(&arch).exists() && !part_path(&link).exists());
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn edit_tar_zst() {
        check_format(Some(Format::TarZst), "t.tar.zst");
    }
    #[test]
    fn edit_tar_gz() {
        check_format(None, "t.tar.gz");
    }

    fn check_encrypted(format: Option<Format>, name: &str) {
        let (out, arch) = build(format, name, Some("gizli"));
        let o = opts(Some("gizli"));
        run_rename(&arch, "proje/sub", "yeni", &o).unwrap();
        create_dir(&arch, "proje", "kl", &o, &mut |_| {}, &|| false).unwrap();
        assert!(crate::needs_password(&arch).unwrap());
        let dest = out.join("d");
        let e = extract_with(&arch, &dest, &opts(None), &mut |_| {}, &|| false).unwrap_err();
        assert_eq!(e.downcast_ref::<PasswordError>(), Some(&PasswordError::Required), "{e:?}");
        extract_with(&arch, &dest, &o, &mut |_| {}, &|| false).unwrap();
        assert_eq!(fs::read(dest.join("proje/yeni/b.txt")).unwrap(), b"ikinci");
        assert!(dest.join("proje/kl").is_dir());
        let _ = fs::remove_dir_all(&out);
    }

    /// A private security report: into a protected zip a file went unprotected without the password, and with another password when
    /// a wrong one was given. A folder has nothing to protect.
    #[test]
    fn a_file_goes_into_a_protected_zip_with_its_password_only() {
        let (out, arch) = build(Some(Format::Zip), "locked.zip", Some("gizli"));
        let new = out.join("yeni.txt");
        fs::write(&new, b"yeni").unwrap();
        let before = fs::read(&arch).unwrap();
        for (pw, want) in [(None, PasswordError::Required), (Some(""), PasswordError::Required), (Some("baska"), PasswordError::Wrong)] {
            let e = add(&arch, &[new.clone()], "", &opts(pw), &mut |_| {}, &|| false).unwrap_err();
            assert_eq!(e.downcast_ref::<PasswordError>(), Some(&want), "{pw:?}: {e:#}");
        }
        assert_eq!(fs::read(&arch).unwrap(), before, "a refused add leaves the archive as it was");
        create_dir(&arch, "", "bos", &opts(None), &mut |_| {}, &|| false).unwrap();
        add(&arch, &[new], "", &opts(Some("gizli")), &mut |_| {}, &|| false).unwrap();
        let list = crate::list_with(&arch, &opts(None)).unwrap();
        assert!(list.iter().any(|e| e.path == "yeni.txt" && e.encrypted), "{list:?}");
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_name_of_dots_and_spaces_is_refused() {
        for bad in ["", ".", "..", ".. ", ". ", "...", " "] {
            assert!(valid_name(bad).is_err(), "{bad:?}");
        }
        for ok in ["a", ".git", "..a", "a b"] {
            assert!(valid_name(ok).is_ok(), "{ok:?}");
        }
    }

    /// Issue 6454: the saved copy of a file opened from a protected archive takes its place there, still protected.
    #[test]
    fn a_saved_file_takes_its_place_in_a_protected_archive() {
        for (format, name) in [(Format::Zip, "p.zip"), (Format::SevenZ, "p.7z")] {
            let (out, arch) = build(Some(format), name, Some("gizli"));
            let o = opts(Some("gizli"));
            let before = names(&arch, &o);
            let copy = out.join("copy").join("b.txt");
            fs::create_dir_all(copy.parent().unwrap()).unwrap();
            fs::write(&copy, b"degisti").unwrap();
            add_with(&arch, &[copy], "proje/sub", &o, &|_| crate::Taken::Replace, &mut |_| {}, &|| false).unwrap();
            let sorted = |mut v: Vec<String>| { v.sort(); v };
            assert_eq!(sorted(names(&arch, &o)), sorted(before), "{name}");
            let to = out.join("to");
            extract_with(&arch, &to, &o, &mut |_| {}, &|| false).unwrap();
            assert_eq!(fs::read(to.join("proje/sub/b.txt")).unwrap(), b"degisti");
            assert_eq!(fs::read(to.join("proje/a.txt")).unwrap(), b"merhaba");
            assert!(extract_with(&arch, &out.join("no"), &opts(None), &mut |_| {}, &|| false).is_err(), "{name} is still protected");
            let _ = fs::remove_dir_all(&out);
        }
    }

    #[test]
    fn changing_case_inside_a_zip_does_not_merge_two_folders() {
        let out = tmp("case");
        let arch = out.join("case.zip");
        let mut zw = zip::ZipWriter::new(File::create(&arch).unwrap());
        for name in ["Docs/a", "docs/b", "Readme", "README"] {
            zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zw.write_all(name.as_bytes()).unwrap();
        }
        zw.finish().unwrap();
        let o = opts(None);
        let before = fs::read(&arch).unwrap();
        for (from, to) in [("Docs", "docs"), ("Readme", "README")] {
            assert!(err(run_rename(&arch, from, to, &o)).contains("zaten var"));
            assert_eq!(fs::read(&arch).unwrap(), before);
        }
        run_rename(&arch, "Docs", "DOCS", &o).unwrap();
        assert_eq!(names(&arch, &o), ["DOCS/a", "README", "Readme", "docs/b"]);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn rename_keeps_zip_encryption() {
        check_encrypted(Some(Format::Zip), "e.zip");
    }
    #[test]
    fn rename_keeps_7z_encryption() {
        check_encrypted(Some(Format::SevenZ), "e.7z");
    }

    #[test]
    fn cancel_keeps_original() {
        let (out, arch) = build(Some(Format::Zip), "c.zip", None);
        let before = fs::read(&arch).unwrap();
        let e = rename(&arch, "proje/a.txt", "q.txt", &opts(None), &mut |_| {}, &|| true).unwrap_err();
        assert!(e.downcast_ref::<Cancelled>().is_some());
        assert_eq!(fs::read(&arch).unwrap(), before);
        assert!(!part_path(&arch).exists());
        let _ = fs::remove_dir_all(&out);
    }

    use sevenz_rust2::{ArchiveEntry as SzEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, SourceReader};
    use std::collections::BTreeMap;

    #[derive(Clone, Copy, Debug)]
    enum Blocks {
        Solid,
        NonSolid,
        /// a.txt + sub/b.txt, then sub/deep/c.txt
        Two,
    }

    const SZ_FILES: [(&str, &str); 3] = [("a.txt", "merhaba "), ("sub/b.txt", "ikinci "), ("sub/deep/c.txt", "ucuncu ")];

    /// A `proje` tree in LZMA + BCJ (or AES + LZMA) blocks: coders an edit never writes itself.
    fn build_7z(blocks: Blocks, pw: Option<&str>, encrypt_header: bool) -> (PathBuf, PathBuf) {
        let out = tmp("sz");
        let root = out.join("proje");
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::create_dir_all(root.join("empty")).unwrap();
        for (n, text) in SZ_FILES {
            fs::write(root.join(n), text.repeat(300)).unwrap();
        }
        fs::write(root.join("bos.txt"), b"").unwrap();
        let arch = out.join("t.7z");
        let mut w = ArchiveWriter::create(&arch).unwrap();
        w.set_content_methods(match pw {
            Some(p) => vec![sevenz_rust2::encoder_options::AesEncoderOptions::new(p.into()).into(), EncoderConfiguration::new(EncoderMethod::LZMA)],
            None => vec![EncoderConfiguration::new(EncoderMethod::LZMA), EncoderConfiguration::new(EncoderMethod::BCJ_X86_FILTER)],
        });
        w.set_encrypt_header(encrypt_header);
        for n in ["", "/sub", "/sub/deep", "/empty", "/bos.txt"] {
            w.push_archive_entry::<&[u8]>(SzEntry::from_path(out.join(format!("proje{n}")), format!("proje{n}")), None).unwrap();
        }
        let entry = |n: &str| SzEntry::from_path(root.join(n), format!("proje/{n}"));
        let group = |r: std::ops::Range<usize>| -> (Vec<SzEntry>, Vec<SourceReader<File>>) {
            SZ_FILES[r].iter().map(|(n, _)| (entry(n), SourceReader::new(File::open(root.join(n)).unwrap()))).unzip()
        };
        match blocks {
            Blocks::Solid => {
                let (e, r) = group(0..3);
                w.push_archive_entries(e, r).unwrap();
            }
            Blocks::Two => {
                for range in [0..2, 2..3] {
                    let (e, r) = group(range);
                    w.push_archive_entries(e, r).unwrap();
                }
            }
            Blocks::NonSolid => {
                for (n, _) in SZ_FILES {
                    w.push_archive_entry(entry(n), Some(File::open(root.join(n)).unwrap())).unwrap();
                }
            }
        }
        w.finish().unwrap();
        (out, arch)
    }

    fn sz_read(arch: &Path, pw: Option<&str>) -> sevenz_rust2::Archive {
        let pass = pw.map(sevenz_rust2::Password::from).unwrap_or_else(sevenz_rust2::Password::empty);
        sevenz_rust2::Archive::read(&mut BufReader::new(File::open(arch).unwrap()), &pass).unwrap()
    }

    /// Each block's coders and packed bytes.
    fn blocks_of(arch: &Path, pw: Option<&str>) -> Vec<(Vec<Vec<u8>>, Vec<u8>)> {
        let ar = sz_read(arch, pw);
        let bytes = fs::read(arch).unwrap();
        let (firsts, sizes) = (ar.stream_map.block_first_pack_stream_index(), ar.pack_sizes());
        (0..ar.blocks.len())
            .map(|b| {
                let mut packed = Vec::new();
                for s in firsts[b]..firsts.get(b + 1).copied().unwrap_or(sizes.len()) {
                    let at = (32 + ar.pack_pos() + ar.stream_map.pack_stream_offsets()[s]) as usize;
                    packed.extend_from_slice(&bytes[at..at + sizes[s] as usize]);
                }
                (ar.blocks[b].coders.iter().map(|c| c.encoder_method_id().to_vec()).collect(), packed)
            })
            .collect()
    }

    /// Every entry's metadata but the packed size.
    fn metas(arch: &Path, pw: Option<&str>) -> BTreeMap<String, String> {
        let t = |has: bool, v: sevenz_rust2::NtTime| has.then(|| u64::from(v));
        sz_read(arch, pw)
            .files
            .iter()
            .map(|e| {
                let crc = e.has_crc.then_some(e.crc);
                let attrs = e.has_windows_attributes.then_some(e.windows_attributes);
                let times = (t(e.has_last_modified_date, e.last_modified_date), t(e.has_creation_date, e.creation_date), t(e.has_access_date, e.access_date));
                (e.name.clone(), format!("data {} dir {} size {} crc {crc:?} attrs {attrs:?} times {times:?}", e.has_stream, e.is_directory, e.size))
            })
            .collect()
    }

    /// The files' contents through sevenz-rust2 and through rarchive; both must agree.
    fn contents(arch: &Path, pw: Option<&str>) -> BTreeMap<String, Vec<u8>> {
        let pass = pw.map(sevenz_rust2::Password::from).unwrap_or_else(sevenz_rust2::Password::empty);
        let mut sz = BTreeMap::new();
        let mut r = sevenz_rust2::ArchiveReader::new(File::open(arch).unwrap(), pass).unwrap();
        r.for_each_entries(|e, rd| {
            if !e.is_directory {
                let mut v = Vec::new();
                rd.read_to_end(&mut v)?;
                sz.insert(e.name.clone(), v);
            }
            Ok(true)
        })
        .unwrap();
        let dest = tmp("szx");
        extract_with(arch, &dest, &opts(pw), &mut |_| {}, &|| false).unwrap();
        fn walk(d: &Path, base: &Path, m: &mut BTreeMap<String, Vec<u8>>) {
            for e in fs::read_dir(d).unwrap().flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), base, m);
                } else {
                    m.insert(e.path().strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"), fs::read(e.path()).unwrap());
                }
            }
        }
        let mut app = BTreeMap::new();
        walk(&dest, &dest, &mut app);
        assert!(dest.join("proje/empty").is_dir(), "empty folder extracted");
        let _ = fs::remove_dir_all(&dest);
        assert_eq!(sz, app, "sevenz-rust2 and the app's reader agree");
        sz
    }

    fn renamed_keys<V: Clone>(m: &BTreeMap<String, V>, from: &str, to: &str) -> BTreeMap<String, V> {
        m.iter()
            .map(|(k, v)| match k.strip_prefix(from).filter(|r| r.is_empty() || r.starts_with('/')) {
                Some(rest) => (format!("{to}{rest}"), v.clone()),
                None => (k.clone(), v.clone()),
            })
            .collect()
    }

    #[test]
    fn sz_rename_copies_every_block_as_it_is() {
        for blocks in [Blocks::Solid, Blocks::NonSolid, Blocks::Two] {
            let (out, arch) = build_7z(blocks, None, false);
            let (before, meta, data) = (blocks_of(&arch, None), metas(&arch, None), contents(&arch, None));
            let st = run_rename(&arch, "proje/sub", "yeni", &opts(None)).unwrap();
            assert_eq!(st.renamed, 4, "{blocks:?}");
            assert_eq!(blocks_of(&arch, None), before, "{blocks:?}: blocks copied byte for byte, coders kept");
            assert_eq!(metas(&arch, None), renamed_keys(&meta, "proje/sub", "proje/yeni"), "{blocks:?}");
            assert_eq!(contents(&arch, None), renamed_keys(&data, "proje/sub", "proje/yeni"), "{blocks:?}");
            assert_eq!(data["proje/bos.txt"], b"");
            let _ = fs::remove_dir_all(&out);
        }
    }

    #[test]
    fn sz_delete_encodes_again_only_the_blocks_it_cuts() {
        let lzma2 = vec![EncoderMethod::ID_LZMA2.to_vec()];
        let del = |arch: &Path, p: &[&str]| delete(arch, &p.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &opts(None), &mut |_| {}, &|| false).unwrap();
        for (blocks, gone, kept_blocks) in [
            // one block per file: the file's block goes, the others are copied
            (Blocks::NonSolid, vec!["proje/sub/b.txt"], vec![0, 2]),
            // a.txt + b.txt lose b.txt and are encoded again; c.txt's block is copied
            (Blocks::Two, vec!["proje/sub/b.txt"], vec![1]),
            // a whole block's entries: the block goes, nothing is encoded again
            (Blocks::Two, vec!["proje/a.txt", "proje/sub/b.txt"], vec![1]),
            (Blocks::Solid, vec!["proje/sub/deep/c.txt"], vec![]),
        ] {
            let (out, arch) = build_7z(blocks, None, false);
            let (before, mut meta, mut data) = (blocks_of(&arch, None), metas(&arch, None), contents(&arch, None));
            let st = del(&arch, &gone);
            assert_eq!(st.removed, gone.len() as u64);
            for g in &gone {
                meta.remove(*g);
                data.remove(*g);
            }
            let after = blocks_of(&arch, None);
            let copied: Vec<_> = after.iter().filter(|b| b.0 != lzma2).cloned().collect();
            assert_eq!(copied, kept_blocks.iter().map(|&i| before[i].clone()).collect::<Vec<_>>(), "{blocks:?} {gone:?}");
            let encoded = after.len() - copied.len();
            assert_eq!(encoded, matches!((blocks, gone.len()), (Blocks::Two, 1) | (Blocks::Solid, _)) as usize, "{blocks:?} {gone:?}");
            assert_eq!(metas(&arch, None), meta, "{blocks:?} {gone:?}");
            assert_eq!(contents(&arch, None), data, "{blocks:?} {gone:?}");
            let _ = fs::remove_dir_all(&out);
        }
        // the app's own solid archive stays one solid block
        let (out, arch) = build(Some(Format::SevenZ), "s.7z", None);
        del(&arch, &["proje/a.txt"]);
        let ar = sz_read(&arch, None);
        assert!(ar.blocks.len() == 1 && ar.is_solid, "{} blocks", ar.blocks.len());
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn sz_add_appends_blocks_after_the_copied_ones() {
        for blocks in [Blocks::Solid, Blocks::NonSolid] {
            let (out, arch) = build_7z(blocks, None, false);
            let (before, meta, mut data) = (blocks_of(&arch, None), metas(&arch, None), contents(&arch, None));
            let src = out.join("src");
            fs::create_dir_all(src.join("klasor")).unwrap();
            fs::write(src.join("yeni.txt"), b"yeni dosya").unwrap();
            fs::write(src.join("klasor/bos"), b"").unwrap();
            let st = add(&arch, &[src.join("yeni.txt"), src.join("klasor")], "proje/sub", &opts(None), &mut |_| {}, &|| false).unwrap();
            assert_eq!((st.added_files, st.added_dirs), (2, 1));
            let after = blocks_of(&arch, None);
            assert_eq!(after[..before.len()], before[..], "{blocks:?}: old blocks copied first");
            let meta_after = metas(&arch, None);
            assert!(meta.iter().all(|(k, v)| meta_after.get(k) == Some(v)), "{blocks:?}");
            data.insert("proje/sub/yeni.txt".into(), b"yeni dosya".to_vec());
            data.insert("proje/sub/klasor/bos".into(), Vec::new());
            assert_eq!(contents(&arch, None), data, "{blocks:?}");
            let _ = fs::remove_dir_all(&out);
        }
    }

    #[test]
    fn sz_edits_keep_the_password() {
        let aes = EncoderMethod::ID_AES256_SHA256.to_vec();
        // hidden names (the app's own), then names in the clear (7-Zip's default)
        for (blocks, header) in [(Blocks::Solid, true), (Blocks::Two, false)] {
            let (out, arch) = build_7z(blocks, Some("gizli"), header);
            let o = opts(Some("gizli"));
            let bytes = fs::read(&arch).unwrap();
            let e = run_rename(&arch, "proje/a.txt", "z.txt", &opts(Some("yanlis"))).unwrap_err();
            assert_eq!(e.downcast_ref::<PasswordError>(), Some(&PasswordError::Wrong), "{blocks:?}: {e:#}");
            assert_eq!(fs::read(&arch).unwrap(), bytes);
            assert!(!part_path(&arch).exists());

            let (before, mut data) = (blocks_of(&arch, Some("gizli")), contents(&arch, Some("gizli")));
            run_rename(&arch, "proje/a.txt", "z.txt", &o).unwrap();
            assert_eq!(blocks_of(&arch, Some("gizli")), before, "{blocks:?}");
            let e = list_with(&arch, &opts(None)).unwrap_err();
            assert_eq!(e.downcast_ref::<PasswordError>(), Some(&PasswordError::Required), "{blocks:?}: {e:#}");
            data = renamed_keys(&data, "proje/a.txt", "proje/z.txt");
            assert_eq!(contents(&arch, Some("gizli")), data, "{blocks:?}");

            // a cut block is encoded again, encrypted
            delete(&arch, &["proje/sub/b.txt".to_string()], &o, &mut |_| {}, &|| false).unwrap();
            data.remove("proje/sub/b.txt");
            assert!(blocks_of(&arch, Some("gizli")).iter().all(|b| b.0.contains(&aes)), "{blocks:?}");
            assert_eq!(contents(&arch, Some("gizli")), data, "{blocks:?}");
            assert!(crate::needs_password(&arch).unwrap());
            let _ = fs::remove_dir_all(&out);
        }
    }

    #[test]
    fn sz_cancel_keeps_original() {
        let (out, arch) = build_7z(Blocks::Two, None, false);
        let before = fs::read(&arch).unwrap();
        let e = rename(&arch, "proje/a.txt", "q.txt", &opts(None), &mut |_| {}, &|| true).unwrap_err();
        assert!(e.downcast_ref::<Cancelled>().is_some());
        let e = delete(&arch, &["proje/a.txt".to_string()], &opts(None), &mut |_| {}, &|| true).unwrap_err();
        assert!(e.downcast_ref::<Cancelled>().is_some());
        assert_eq!(fs::read(&arch).unwrap(), before);
        assert!(!part_path(&arch).exists());
        let _ = fs::remove_dir_all(&out);
    }
}
