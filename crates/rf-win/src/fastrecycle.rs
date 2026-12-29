//! Sending items to the Recycle Bin in one rename each, the way the bin stores them, instead of through the shell's engine.
//!
//! WHY: Windows' engine handles a folder file by file (it measures, checks and notes every one), so 20,000 files took 47 s in
//! File Explorer and in rustyfiles alike, where another file manager (Arke) takes 0.2 s. On an NTFS drive the bin is a folder,
//! `X:\$Recycle.Bin\<user's SID>`: a recycled item is the item itself renamed to `$R<6 characters><extension>` there, next to a
//! small `$I<same>` file that says where it came from, when, and how big it is. A rename within the drive is one step for a whole
//! folder. The items are then the bin's like any other: Explorer lists them, restores them, and empties them, and our own undo
//! finds them by that `$R` path (`undo.rs`).
//!
//! Taken only where nothing can go differently than with the shell's engine; everything else is left to it (the caller passes
//! what is returned): a fixed NTFS drive, a bin folder that Windows has already made for this user, the bin switched on, and room
//! for the items in the bin's maximum size (when it would overflow, Windows decides what to drop, as it always does). An item that
//! cannot be renamed (a file in use) is left to the engine too, which says why. An item whose content lives only in
//! the cloud is left to it too: renaming it out of its sync folder would fetch the whole content first (issue 2833).
//!
//! The `$I` format (version 2, Windows 10 and later): 8 bytes version (2), 8 bytes size in bytes, 8 bytes deletion time (FILETIME,
//! UTC), 4 bytes the path's length in UTF-16 units with its ending NUL, then the path in UTF-16 with that NUL.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Storage::FileSystem::{GetVolumeInformationW, MOVE_FILE_FLAGS, MoveFileExW};
use windows::core::PCWSTR;

use crate::fileops::Tracker;
use crate::wide::{exact, long_path, wide};

/// The `$I` file's content for an item of `size` bytes that came from `original`, recycled at `deleted` (FILETIME).
pub fn info_bytes(size: u64, deleted: u64, original: &str) -> Vec<u8> {
    let path: Vec<u16> = original.encode_utf16().chain(std::iter::once(0)).collect();
    let mut b = Vec::with_capacity(28 + path.len() * 2);
    b.extend_from_slice(&2u64.to_le_bytes());
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&deleted.to_le_bytes());
    b.extend_from_slice(&(path.len() as u32).to_le_bytes());
    for u in path {
        b.extend_from_slice(&u.to_le_bytes());
    }
    b
}

/// The name an item gets in the bin, from six characters: `$R` + them + the item's extension (as Windows names them; a folder
/// with a dot in its name keeps that "extension" too). A dot or a space at the end stays out of them: the bin's items are looked up
/// by plain paths, which lose it, and then an item recycled as `$RABC123.` was not found again (Ctrl+Z said it was not in the bin).
pub fn bin_names(item: &Path, six: &str) -> (String, String) {
    let ext = item.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let ext = ext.trim_end_matches(['.', ' ']);
    (format!("$R{six}{ext}"), format!("$I{six}{ext}"))
}

/// Six characters of the bin's alphabet (A-Z, 0-9) from a number.
fn six_of(mut n: u64) -> String {
    const A: &[u8; 36] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    (0..6)
        .map(|_| {
            let c = A[(n % 36) as usize] as char;
            n /= 36;
            c
        })
        .collect()
}

/// Whether the attributes say the content lives only in the cloud (OneDrive and the like). Moving such an item out of
/// its sync folder makes Windows fetch the whole content first (issue 2833).
fn online_only(attrs: u32) -> bool {
    // FILE_ATTRIBUTE_OFFLINE and FILE_ATTRIBUTE_RECALL_ON_OPEN and FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
    attrs & (0x1000 | 0x40000 | 0x400000) != 0
}

fn attrs_of(m: &std::fs::Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    m.file_attributes()
}

/// Bytes in a file or a folder and everything under it (links and junctions are not followed: their targets are not moved).
/// The second answer says whether the item or anything under it lives only in the cloud. Such a folder is not entered.
fn size_of(p: &Path) -> (u64, bool) {
    let Ok(m) = std::fs::symlink_metadata(exact(p)) else { return (0, false) };
    let cloud = online_only(attrs_of(&m));
    if !m.is_dir() || cloud {
        return (m.len(), cloud);
    }
    let mut total = 0;
    let mut cloud = false;
    let mut stack = vec![p.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(exact(&dir)) else { continue };
        for e in rd.flatten() {
            // (on Windows the entry's metadata comes from the directory listing itself: no extra call per file)
            let Ok(m) = e.metadata() else { continue };
            let entry_cloud = online_only(attrs_of(&m));
            cloud |= entry_cloud;
            if m.is_dir() && !m.file_type().is_symlink() && !entry_cloud {
                stack.push(dir.join(e.file_name()));
            } else {
                total += m.len();
            }
        }
    }
    (total, cloud)
}

/// [`size_of`] with a folder's subfolders shared among a few threads (20 subfolders of 1,000 files: 4.5 ms on one thread, 2.1 ms
/// on eight).
pub(crate) fn size_of_parallel(p: &Path) -> (u64, bool) {
    let Ok(m) = std::fs::symlink_metadata(exact(p)) else { return (0, false) };
    let cloud = online_only(attrs_of(&m));
    if !m.is_dir() || cloud {
        return (m.len(), cloud);
    }
    let Ok(rd) = std::fs::read_dir(exact(p)) else { return (0, false) };
    let mut total = 0;
    let mut cloud = false;
    let mut dirs = Vec::new();
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        let entry_cloud = online_only(attrs_of(&m));
        cloud |= entry_cloud;
        if m.is_dir() && !m.file_type().is_symlink() && !entry_cloud {
            dirs.push(p.join(e.file_name()));
        } else {
            total += m.len();
        }
    }
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8).min(dirs.len());
    if threads <= 1 {
        let (bytes, inner_cloud) = dirs.iter().map(|d| size_of(d)).fold((0, false), |(b, c), (db, dc)| (b + db, c || dc));
        return (total + bytes, cloud || inner_cloud);
    }
    let groups: Vec<&[PathBuf]> = dirs.chunks(dirs.len().div_ceil(threads)).collect();
    let (bytes, inner_cloud) = std::thread::scope(|s| {
        let handles: Vec<_> = groups
            .into_iter()
            .map(|g| s.spawn(move || g.iter().map(|d| size_of(d)).fold((0, false), |(b, c), (db, dc)| (b + db, c || dc))))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or((0, false))).fold((0, false), |(b, c), (db, dc)| (b + db, c || dc))
    });
    (total + bytes, cloud || inner_cloud)
}

/// `X:\` of a plain drive-letter path, `None` for anything else (a share, a device path).
fn drive_root(p: &Path) -> Option<String> {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let b = s.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then(|| format!("{}:\\", (b[0] as char).to_ascii_uppercase()))
}

fn is_ntfs(root: &str) -> bool {
    let w = wide(root);
    let mut fs = [0u16; 32];
    unsafe { GetVolumeInformationW(PCWSTR(w.as_ptr()), None, None, None, None, Some(&mut fs)) }.is_ok()
        && String::from_utf16_lossy(&fs[..fs.iter().position(|&c| c == 0).unwrap_or(0)]).eq_ignore_ascii_case("NTFS")
}

/// The size an `$I` record gives at byte 8, or `None` when it can't be read.
fn record_size(path: &Path) -> Option<u64> {
    use std::io::Read;
    let mut head = [0u8; 16];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).ok()?;
    Some(u64::from_le_bytes(head[8..16].try_into().unwrap()))
}

/// Bytes in the bin folder `bin` (this user's on one drive): each `$R` item's size. A `$R` file is the item itself, so its size
/// comes from the directory listing; only a `$R` folder's record is read (`$I`, at byte 8). On a bin of 90,000 files that was
/// 9,000 reads instead of all 90,000 (the old way opened every `$I` record: 54 s on a slow D: here). A `$R` folder without a
/// record is walked. A loose `$I` describes an item that is gone (issue 3183). Its old size could fill an empty bin.
fn held_in(bin: &Path) -> Option<u64> {
    let rd = std::fs::read_dir(bin).ok()?;
    let mut records: HashMap<String, PathBuf> = HashMap::new();
    let mut items: Vec<(String, PathBuf, bool, u64)> = Vec::new();
    for e in rd {
        let e = e.ok()?;
        let name = e.file_name();
        let name = name.to_string_lossy();
        if let Some(key) = name.strip_prefix("$I") {
            records.insert(key.to_string(), e.path());
        } else if let Some(key) = name.strip_prefix("$R") {
            let m = e.metadata().ok()?;
            items.push((key.to_string(), e.path(), m.is_dir(), m.len()));
        }
    }
    let (mut files, mut folders) = (0u64, Vec::new());
    let mut walked = Vec::new();
    for (key, path, is_dir, len) in items {
        match records.remove(&key) {
            Some(record) if is_dir => folders.push(record),
            Some(_) => files += len,
            None if is_dir => walked.push(path),
            None => files += len,
        }
    }
    let mut total = files;
    if !folders.is_empty() {
        use rayon::prelude::*;
        total += folders.par_iter().filter_map(|p| record_size(p)).sum::<u64>();
    }
    for dir in walked {
        total += size_of(&dir).0;
    }
    Some(total)
}

/// The app's file for the bin sizes across runs, set at startup (`recycle-bins.tsv` in its data folder); without it the sizes
/// are kept in memory for this process only (tests, other callers).
static CACHE_FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
/// bin folder path (lowercase) -> (its modified time in ns since 1970, bytes in it).
static BIN_SIZES: OnceLock<Mutex<HashMap<String, (u128, u64)>>> = OnceLock::new();

pub fn set_cache_file(path: PathBuf) {
    let _ = CACHE_FILE.set(Some(path));
}

// Old totals include loose records and can outlive an update without the bin's time changing.
const CACHE_HEADER: &str = "v2";

fn load_cache(path: &Path) -> HashMap<String, (u128, u64)> {
    let mut map = HashMap::new();
    let Ok(text) = std::fs::read_to_string(path) else { return map };
    let mut lines = text.lines();
    if lines.next() != Some(CACHE_HEADER) {
        return map;
    }
    for line in lines {
        let mut fields = line.split('\t');
        let (Some(key), Some(stamp), Some(bytes), None) = (fields.next(), fields.next(), fields.next(), fields.next()) else { continue };
        if let (Ok(stamp), Ok(bytes)) = (stamp.parse::<u128>(), bytes.parse::<u64>()) {
            map.insert(key.to_string(), (stamp, bytes));
        }
    }
    map
}

fn save_cache(path: &Path, map: &HashMap<String, (u128, u64)>) {
    let mut text = format!("{CACHE_HEADER}\n");
    for (key, (stamp, bytes)) in map {
        text.push_str(&format!("{key}\t{stamp}\t{bytes}\n"));
    }
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn cache_map() -> &'static Mutex<HashMap<String, (u128, u64)>> {
    BIN_SIZES.get_or_init(|| {
        let map = CACHE_FILE.get().and_then(|p| p.as_deref()).map(load_cache).unwrap_or_default();
        Mutex::new(map)
    })
}

fn bin_stamp(bin: &Path) -> Option<u128> {
    let t = std::fs::metadata(bin).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos())
}

fn cached_size(key: &str, stamp: u128) -> Option<u64> {
    let map = cache_map().lock().unwrap_or_else(|e| e.into_inner());
    map.get(key).filter(|(s, _)| *s == stamp).map(|(_, b)| *b)
}

fn remember_size(key: &str, stamp: u128, bytes: u64) {
    let mut map = cache_map().lock().unwrap_or_else(|e| e.into_inner());
    map.insert(key.to_string(), (stamp, bytes));
    if let Some(path) = CACHE_FILE.get().and_then(|p| p.as_deref()) {
        save_cache(path, &map);
    }
}

/// Bytes in `bin`, from the cache while the bin folder's modified time is the one the size was measured at, else measured from
/// the bin itself and remembered. WHY: with tens of thousands of items a measurement takes seconds to minutes on a slow disk,
/// and a delete has to know the bin's size before it renames anything.
fn bin_held(bin: &Path) -> Option<u64> {
    let key = bin.to_string_lossy().to_lowercase();
    let stamp = bin_stamp(bin);
    if let Some(stamp) = stamp
        && let Some(bytes) = cached_size(&key, stamp)
    {
        return Some(bytes);
    }
    let bytes = held_in(bin)?;
    if let Some(stamp) = stamp
        && bin_stamp(bin) == Some(stamp)
    {
        remember_size(&key, stamp, bytes);
    }
    Some(bytes)
}

/// Remembers what the bin holds after our renames added `bytes` to `already`. Also for items of no size (an empty file or folder):
/// they change the bin folder's time too, and without this the next delete would measure the whole bin again.
fn remember_added(bin: &Path, already: u64, bytes: u64) {
    if let Some(stamp) = bin_stamp(bin) {
        remember_size(&bin.to_string_lossy().to_lowercase(), stamp, already + bytes);
    }
}

/// Bytes already in the bin of the drive `root`.
fn bin_size(root: &str) -> Option<u64> {
    use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
    let w = wide(root);
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR(w.as_ptr()), &mut info) }.ok()?;
    Some(info.i64Size.max(0) as u64)
}

fn now_filetime() -> u64 {
    let f = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

/// Whether `p` is a link or junction (a reparse point), not a plain folder.
fn is_reparse(p: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    std::fs::symlink_metadata(p).map_or(true, |m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

/// Whether a bin folder's owner (`owner`, a SID string) is the user it belongs to (`user`), the system or the Administrators group:
/// what Windows sets. An unknown owner is refused.
fn owned_by_user_or_system(owner: Option<&str>, user: &str) -> bool {
    matches!(owner, Some(o) if o.eq_ignore_ascii_case(user) || o == "S-1-5-18" || o == "S-1-5-32-544")
}

/// How long a delete may take before the log says where the time went.
const SLOW: std::time::Duration = std::time::Duration::from_secs(2);

/// Sends what it can of `paths` to the Recycle Bin by renaming (see the module notes) and returns the rest, for the shell's engine.
/// Each item done is added to `tracker.results` as (original, its `$R` path), as the engine does. Nothing at all is done (all of
/// `paths` come back) when the drive or the bin is not one this way is sure for.
pub fn recycle(paths: &[PathBuf], tracker: &Arc<Tracker>) -> Vec<PathBuf> {
    let all = || paths.to_vec();
    let Some(root) = paths.first().and_then(|p| drive_root(p)) else { return all() };
    if paths.iter().any(|p| drive_root(p).as_deref() != Some(root.as_str())) || !crate::organize::on_fixed_drive(Path::new(&root)) || !is_ntfs(&root) {
        return all();
    }
    let Some(sid) = crate::dock::startuser::current_sid() else { return all() };
    let bin = PathBuf::from(format!(r"{root}$Recycle.Bin\{sid}"));
    if !bin.is_dir() {
        // (Windows makes it, with its own permissions, the first time something is recycled: that time the engine does it)
        return all();
    }
    // The bin must be the one Windows made for this user: neither it nor `$Recycle.Bin` a link to elsewhere, and owned by this user
    // (or the system). A private security report: another local user who made or replaced that folder first
    // would have had the recycled items renamed into a folder they control. Otherwise everything goes the shell's way.
    let top = PathBuf::from(format!(r"{root}$Recycle.Bin"));
    if is_reparse(&top) || is_reparse(&bin) || !owned_by_user_or_system(crate::security::owner_sid(&bin).as_deref(), &sid) {
        log::warn!("recycle: the Recycle Bin folder of {root} is not the one Windows makes; the shell's engine recycles");
        return all();
    }
    let bin_lower = PathBuf::from(format!(r"{root}$recycle.bin")).to_string_lossy().to_lowercase();
    // (the same place, however it is written: `\\?\` in front or `/` between the names)
    let in_bin = |p: &Path| {
        let p = p.to_string_lossy().to_lowercase().replace('/', "\\");
        p.strip_prefix(r"\\?\").unwrap_or(&p).starts_with(&bin_lower)
    };
    if paths.iter().any(|p| in_bin(p) || p.parent().is_none()) {
        return all();
    }
    // The items' sizes (a walk of every file under them, on a few threads) and what the bin already holds, from the bin's own
    // listing (a bin of tens of thousands of items made Windows' count, SHQueryRecycleBinW, take 96 s here, and every record's
    // read 54 s: what is remembered from the last time and checked against the bin folder's modified time is read at once)
    let started = std::time::Instant::now();
    let sizes: Vec<(u64, bool)> = paths.iter().map(|p| size_of_parallel(p)).collect();
    let sized = started.elapsed();
    let settings = crate::organize::bin_settings(Path::new(&root));
    let Some(already) = bin_held(&bin).or_else(|| bin_size(&root)) else { return all() };
    let measured = started.elapsed();
    if !crate::organize::bin_accepts(settings, already + sizes.iter().filter(|(_, cloud)| !cloud).map(|(size, _)| size).sum::<u64>()) {
        return all();
    }

    let mut rest = Vec::new();
    let mut added = 0u64;
    let deleted = now_filetime();
    let mut seed = deleted ^ (std::process::id() as u64).rotate_left(32);
    for (i, (p, &(size, cloud))) in paths.iter().zip(&sizes).enumerate() {
        if tracker.stopped() {
            rest.extend_from_slice(&paths[i..]);
            break;
        }
        (tracker.on_progress)(paths.len() as u32, i as u32, p.file_name().map(|n| n.to_string_lossy().into_owned()));
        if cloud {
            // The Windows engine takes it: renaming it into the bin would fetch its whole content first (issue 2833).
            rest.push(p.clone());
            continue;
        }
        let original = p.to_string_lossy();
        let original = original.strip_prefix(r"\\?\").unwrap_or(&original).to_string();
        match recycle_one(p, &original, size, deleted, &bin, &mut seed) {
            Some(r) => {
                notify_gone(p, r.is_dir);
                tracker.results.lock().unwrap().push((p.clone(), r.path));
                added += size;
            }
            None => rest.push(p.clone()),
        }
    }
    (tracker.on_progress)(paths.len() as u32, (paths.len() - rest.len()) as u32, None);
    // (a delete of a few files that takes seconds: only the step says why, reported on Discord on 2026-12-29)
    let moved = started.elapsed();
    if moved >= SLOW {
        log::warn!(
            "recycle: {} item(s) took {} ms: {} ms for their sizes, {} ms for what the bin holds, {} ms to move them; {} left to Windows",
            paths.len(),
            moved.as_millis(),
            sized.as_millis(),
            (measured - sized).as_millis(),
            (moved - measured).as_millis(),
            rest.len()
        );
    }
    if rest.len() < paths.len() {
        notify_bin();
        remember_added(&bin, already, added);
    }
    rest
}

/// Whether Windows is sure not to put an item of `size` bytes in the Recycle Bin, with the drive's bin `settings` and
/// whether the drive is a fixed one: the bin is switched off, the item is bigger than the bin's set maximum, or the drive
/// has no bin (a network or removable drive). Windows then asks to delete it permanently. Only what is sure: a drive
/// without a set maximum says nothing (issue 1442).
pub fn bin_refuses(settings: crate::organize::BinSettings, fixed: bool, size: u64) -> bool {
    !fixed || settings.disabled || settings.max_bytes.is_some_and(|max| size > max)
}

/// Whether Windows will not recycle at least one of `paths` (see [`bin_refuses`]). Reads the items' sizes: not for the
/// interface thread.
pub fn bin_refuses_any(paths: &[PathBuf]) -> bool {
    paths.iter().any(|p| {
        let fixed = crate::organize::on_fixed_drive(p);
        if !fixed {
            return true;
        }
        let settings = crate::organize::bin_settings(p);
        settings.disabled || settings.max_bytes.is_some_and(|_| bin_refuses(settings, true, size_of(p).0))
    })
}

struct Done {
    path: PathBuf,
    is_dir: bool,
}

/// One item: its `$I` written first, then the item renamed to its `$R` name; when the rename fails the `$I` goes again and
/// `None` says the engine is to try.
fn recycle_one(p: &Path, original: &str, size: u64, deleted: u64, bin: &Path, seed: &mut u64) -> Option<Done> {
    let is_dir = std::fs::symlink_metadata(exact(p)).ok()?.is_dir();
    for _ in 0..20 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let (r, i) = bin_names(p, &six_of(*seed >> 16));
        let (r, i) = (bin.join(r), bin.join(i));
        if r.exists() || i.exists() {
            continue;
        }
        // (create_new: never over another item's record)
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&i).ok()?;
        if std::io::Write::write_all(&mut f, &info_bytes(size, deleted, original)).is_err() {
            drop(f);
            let _ = std::fs::remove_file(&i);
            return None;
        }
        drop(f);
        let (from, to) = (long_path(p), long_path(&r));
        // (no flags: a rename on the same drive, never over something, never a copy)
        if unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVE_FILE_FLAGS(0)) }.is_ok() {
            return Some(Done { path: r, is_dir });
        }
        let _ = std::fs::remove_file(&i);
        return None;
    }
    None
}

/// `SHUpdateRecycleBinIcon`: Windows looks at the bins again and sets the bin's full / empty state, which the desktop's icon and
/// the bin's "Empty Recycle Bin" command read. The shell's own recycle calls it. shell32.dll exports it by name, but neither the
/// `windows` crate nor the SDK's shell32.lib has it, so it is looked up at run time.
fn update_bin_icon() {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::core::{s, w};
    unsafe {
        let module = GetModuleHandleW(w!("shell32.dll")).or_else(|_| LoadLibraryW(w!("shell32.dll")));
        let Ok(module) = module else { return };
        if let Some(f) = GetProcAddress(module, s!("SHUpdateRecycleBinIcon")) {
            let f: unsafe extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

/// Tells the Recycle Bin's views and its icon (desktop, sidebar) that items came in or went out. Without the icon update File
/// Explorer kept showing an empty bin, with "Empty Recycle Bin" greyed out, after items had come in our way while it was empty
/// (Reddit, 2026-11-30: the change notifications alone did not do it).
pub(crate) fn notify_bin() {
    update_bin_icon();
    use windows::Win32::UI::Shell::{FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM, SHCNF_IDLIST, SHChangeNotify, SHGetKnownFolderIDList};
    if let Ok(pidl) = unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT.0 as u32, None) } {
        unsafe {
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_IDLIST, Some(pidl as *const _), None);
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_IDLIST, Some(pidl as *const _), None);
            windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const _));
        }
    }
}

/// Tells open folder windows (Explorer's, the desktop) that the item is gone, as the engine does.
fn notify_gone(p: &Path, is_dir: bool) {
    use windows::Win32::UI::Shell::{SHCNE_DELETE, SHCNE_RMDIR, SHCNF_PATHW, SHChangeNotify};
    // (the shell would take the item beside it off its lists: it reads the folder again instead)
    if matches!(exact(p), std::borrow::Cow::Owned(_)) {
        return p.parent().map(crate::shell::notify_updated).unwrap_or_default();
    }
    let w = wide(p);
    unsafe { SHChangeNotify(if is_dir { SHCNE_RMDIR } else { SHCNE_DELETE }, SHCNF_PATHW, Some(w.as_ptr().cast()), None) };
}

#[cfg(test)]
mod tests {
    /// Arke's Recycle Bin race (2026-12-08): what the bin holds is measured from the disk, and a folder's size is walked on
    /// several threads; both give what the slower ways gave. A file's size comes from the listing (its $R entry is the item
    /// itself); only a folder's record is read.
    #[test]
    fn the_bin_and_the_items_are_measured_from_the_disk() {
        let dir = std::env::temp_dir().join(format!("rf-bin-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("$IABC123.txt"), super::info_bytes(1000, 0, r"C:\a.txt")).unwrap();
        std::fs::write(dir.join("$RABC123.txt"), vec![0u8; 1000]).unwrap();
        std::fs::create_dir_all(dir.join("$RDEF456")).unwrap();
        std::fs::write(dir.join("$RDEF456").join("inside.bin"), [0u8; 3]).unwrap();
        std::fs::write(dir.join("$IDEF456"), super::info_bytes(2500, 0, r"C:\b")).unwrap();
        std::fs::write(dir.join("$IGHI789"), super::info_bytes(300, 0, r"C:\c")).unwrap();
        assert_eq!(super::held_in(&dir), Some(3500), "only the two items still there count");
        std::fs::create_dir(dir.join("$RJKL012")).unwrap();
        std::fs::write(dir.join("$RJKL012").join("inside.bin"), [0u8; 17]).unwrap();
        assert_eq!(super::held_in(&dir), Some(3517), "a folder without a record still takes space");
        assert!(dir.join("$IGHI789").exists(), "measuring leaves loose records alone");
        let tree = dir.join("tree");
        for f in 0..5 {
            let d = tree.join(format!("part {f}"));
            std::fs::create_dir_all(d.join("deeper")).unwrap();
            std::fs::write(d.join("a.bin"), vec![1u8; 100 + f]).unwrap();
            std::fs::write(d.join("deeper").join("b.bin"), vec![1u8; 10]).unwrap();
        }
        std::fs::write(tree.join("top.bin"), [1u8; 7]).unwrap();
        assert_eq!(super::size_of_parallel(&tree), super::size_of(&tree));
        assert_eq!(super::size_of(&tree), (7 + (100 + 101 + 102 + 103 + 104) + 5 * 10, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The remembered bin sizes survive a restart in the app's data folder; a bad file gives no sizes rather than a wrong one.
    #[test]
    fn the_bin_size_cache_round_trips_and_ignores_bad_lines() {
        let path = std::env::temp_dir().join(format!("rf-bin-sizes-{}.tsv", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut map = HashMap::new();
        map.insert(r"d:\$recycle.bin\sid".to_string(), (123456789u128, 42u64));
        map.insert(r"c:\$recycle.bin\sid".to_string(), (987u128, 7u64));
        super::save_cache(&path, &map);
        assert!(!path.with_extension("tmp").exists(), "no temporary file left behind");
        assert_eq!(super::load_cache(&path), map);
        std::fs::write(&path, "d:\\$recycle.bin\\sid\t123456789\t42\n").unwrap();
        assert!(super::load_cache(&path).is_empty(), "recalculate totals from before the update");
        std::fs::write(&path, format!("{}\nbad line without fields\nd:\\$recycle.bin\\sid\tnotanumber\t5\n", super::CACHE_HEADER)).unwrap();
        assert!(super::load_cache(&path).is_empty(), "bad lines are skipped");
        let _ = std::fs::remove_file(&path);
    }

    /// A bin's size is taken from memory only while nothing else changed the bin, and an item of no size keeps it.
    #[test]
    fn a_remembered_bin_size_holds_until_the_bin_changes() {
        let bin = std::env::temp_dir().join(format!("rf-bin-memory-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bin);
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("$RAAA111.bin"), [0u8; 500]).unwrap();
        assert_eq!(super::bin_held(&bin), Some(500));
        // (our own delete of an empty file, told with no bytes: a size no listing gives shows that it comes from memory)
        std::fs::write(bin.join("$RBBB222.txt"), []).unwrap();
        super::remember_added(&bin, 501, 0);
        assert_eq!(super::bin_held(&bin), Some(501), "remembered, not measured again");
        // someone else's change: the folder's time is another one
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(bin.join("$RCCC333.bin"), [0u8; 40]).unwrap();
        assert_eq!(super::bin_held(&bin), Some(540), "measured again");
        let _ = std::fs::remove_dir_all(&bin);
    }

    /// Issue 2833: an online only file was downloaded before it reached the bin.
    #[test]
    fn online_only_attributes_are_known() {
        assert!(super::online_only(0x400000));
        assert!(super::online_only(0x40000 | 0x20));
        assert!(super::online_only(0x1000));
        assert!(!super::online_only(0x20));
        assert!(!super::online_only(0));
    }

    /// Issue 1442: the card said "moving to the Recycle Bin" while Windows asked to delete an item permanently.
    #[test]
    fn bin_refuses_only_when_sure() {
        use super::bin_refuses;
        use crate::organize::BinSettings;
        let gb = 1024 * 1024 * 1024;
        let set = BinSettings { disabled: false, max_bytes: Some(10 * gb), drive_bytes: 500 * gb };
        assert!(!bin_refuses(set, true, 2 * gb));
        assert!(bin_refuses(set, true, 11 * gb));
        assert!(bin_refuses(BinSettings { disabled: true, ..set }, true, 1));
        // no bin on a network or removable drive
        assert!(bin_refuses(set, false, 1));
        // no set maximum: not sure, so nothing is said
        assert!(!bin_refuses(BinSettings { max_bytes: None, ..set }, true, 400 * gb));
    }

    /// Reddit, 2026-11-30: after the icon update the bin's state in the registry (which the desktop icon and "Empty Recycle Bin"
    /// follow) is what Windows' own count says: full when it holds something, empty when not.
    #[test]
    fn the_bins_icon_state_follows_its_content_after_an_update() {
        use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
        super::update_bin_icon();
        let mut q = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        unsafe { SHQueryRecycleBinW(windows::core::PCWSTR::null(), &mut q) }.unwrap();
        let key = windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Explorer\CLSID\{645FF040-5081-101B-9F08-00AA002F954E}\DefaultIcon")
            .unwrap();
        let (now, full, empty) = (key.get_string("").unwrap(), key.get_string("full").unwrap(), key.get_string("empty").unwrap());
        assert_eq!(now.to_lowercase(), if q.i64NumItems > 0 { full } else { empty }.to_lowercase(), "{} items", q.i64NumItems);
    }

    /// a private security report: only a bin owned by its user (or the system) is used directly.
    #[test]
    fn only_a_bin_of_the_user_or_the_system_is_used() {
        let me = "S-1-5-21-1-2-3-1001";
        assert!(super::owned_by_user_or_system(Some(me), me));
        assert!(super::owned_by_user_or_system(Some("S-1-5-18"), me));
        assert!(super::owned_by_user_or_system(Some("S-1-5-32-544"), me));
        assert!(!super::owned_by_user_or_system(Some("S-1-5-21-1-2-3-1002"), me), "another user's folder");
        assert!(!super::owned_by_user_or_system(None, me), "an owner that cannot be read");
    }

    /// This user's own bin on the system drive passes the checks (when it exists).
    #[test]
    fn this_users_own_bin_passes() {
        let Some(sid) = crate::dock::startuser::current_sid() else { return };
        let bin = std::path::PathBuf::from(format!(r"C:\$Recycle.Bin\{sid}"));
        if !bin.is_dir() {
            return;
        }
        assert!(!super::is_reparse(&bin) && !super::is_reparse(std::path::Path::new(r"C:\$Recycle.Bin")));
        assert!(super::owned_by_user_or_system(crate::security::owner_sid(&bin).as_deref(), &sid), "{:?}", crate::security::owner_sid(&bin));
    }

    use super::*;

    /// The record as Windows writes it: version 2, the size, the time, the length with the NUL, the path with the NUL.
    #[test]
    fn the_record_is_windows_own_format() {
        let b = info_bytes(1234, 0x01DB_0000_0000_0001, r"C:\a\ğ.txt");
        assert_eq!(&b[0..8], &2u64.to_le_bytes());
        assert_eq!(&b[8..16], &1234u64.to_le_bytes());
        assert_eq!(&b[16..24], &0x01DB_0000_0000_0001u64.to_le_bytes());
        let n = u32::from_le_bytes(b[24..28].try_into().unwrap()) as usize;
        assert_eq!(n, r"C:\a\ğ.txt".encode_utf16().count() + 1);
        assert_eq!(b.len(), 28 + n * 2);
        let units: Vec<u16> = b[28..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(String::from_utf16(&units[..n - 1]).unwrap(), r"C:\a\ğ.txt");
        assert_eq!(units[n - 1], 0);
    }

    #[test]
    fn names_keep_the_extension() {
        assert_eq!(bin_names(Path::new(r"C:\x\a.tar.gz"), "ABC123"), ("$RABC123.gz".into(), "$IABC123.gz".into()));
        assert_eq!(bin_names(Path::new(r"C:\x\folder"), "ABC123"), ("$RABC123".into(), "$IABC123".into()));
        let s = six_of(u64::MAX);
        assert_eq!(s.len(), 6);
        assert!(s.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
    }

    #[test]
    fn only_drive_letter_paths() {
        assert_eq!(drive_root(Path::new(r"c:\a")), Some(r"C:\".into()));
        assert_eq!(drive_root(Path::new(r"\\?\D:\a")), Some(r"D:\".into()));
        assert_eq!(drive_root(Path::new(r"\\server\share\a")), None);
    }

    /// A folder of files goes to the real bin and comes back with Windows' own restore. Changes the user's Recycle Bin (one
    /// test folder in, then out again): run by hand,
    /// `cargo test -p rf-win --lib fastrecycle::tests::round_trip -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn round_trip() {
        let dir = std::env::current_dir().unwrap().join("target").join(format!("rf-fastrecycle-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        for i in 0..2000 {
            std::fs::write(dir.join("inner").join(format!("f{i}.txt")), format!("file {i}")).unwrap();
        }
        let tracker = Arc::new(Tracker::new(Box::new(|_, _, _| {}), Default::default()));
        let t = std::time::Instant::now();
        let rest = recycle(std::slice::from_ref(&dir), &tracker);
        eprintln!("2000 files recycled in {:?}, left to the engine: {rest:?}", t.elapsed());
        assert!(rest.is_empty(), "the drive of target\\ should take the fast way");
        assert!(!dir.exists());
        let bin_path = tracker.results.lock().unwrap()[0].1.clone();
        let item = crate::recycle::list().unwrap().into_iter().find(|it| it.parsing_path.eq_ignore_ascii_case(&bin_path.to_string_lossy()));
        let item = item.expect("Windows lists the item");
        eprintln!("listed by Windows: {} from {} ({} bytes)", item.name, item.original_location, item.size);
        crate::recycle::restore(&[item]).unwrap();
        assert!(dir.join("inner").join("f1999.txt").is_file(), "restored by Windows");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
