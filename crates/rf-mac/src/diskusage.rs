//! Disk usage for the Mac app (the Windows app's `rf_win::diskusage` + disk_usage.rs): where
//! the space under a folder goes. The walk counts the blocks each file takes on disk, stays on
//! the folder's own disk and does not follow links. The tree is kept here and fills while the
//! walk runs; the app asks for a folder's children (biggest first) and for treemap rectangles
//! (`rf_core::treemap`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::{OsStr, c_int, c_void};
use std::os::fd::AsRawFd;
use std::os::macos::fs::MetadataExt as _;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rayon::prelude::*;
use rf_core::treemap::{self, Rect};

/// Files kept by name per folder; the smaller rest of a folder's files become one item.
const FILES_KEPT: usize = 300;

/// A folder of the tree. Its totals grow while the walk runs; its items are set once, when it
/// has been listed, and never reordered: an item's index is its id for the app.
struct Dir {
    name: String,
    size: AtomicU64,
    files: AtomicU64,
    items: OnceLock<Vec<Item>>,
}

enum Item {
    Dir(Arc<Dir>),
    File { name: String, size: u64 },
    /// The smaller files of a folder, counted together.
    Rest { files: u64, size: u64 },
}

impl Dir {
    fn new(name: String) -> Arc<Dir> {
        Arc::new(Dir { name, size: AtomicU64::new(0), files: AtomicU64::new(0), items: OnceLock::new() })
    }

    fn items(&self) -> &[Item] {
        self.items.get().map_or(&[], |v| v)
    }
}

/// The item at an id: a folder, or one of a folder's other items.
enum Found<'a> {
    Dir(&'a Dir),
    Item(&'a Item),
}

/// One item of the tree as the app sees it.
#[derive(Debug, Clone, uniffi::Record)]
pub struct DiskItem {
    /// Where it is in the tree: the indices from the root down (empty: the root).
    pub id: Vec<u32>,
    pub name: String,
    pub path: String,
    /// Bytes on disk.
    pub size: u64,
    /// Files inside (1 for a file).
    pub files: u64,
    pub is_dir: bool,
    /// The smaller files of a folder, counted together.
    pub is_rest: bool,
    pub has_children: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct DiskRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A disk usage walk; dropped or cancelled, it stops.
#[derive(uniffi::Object)]
pub struct DiskScan {
    root: PathBuf,
    tree: Mutex<Arc<Dir>>,
    done: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    entries: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
    unreadable: Arc<AtomicU64>,
    folders: Arc<AtomicU64>,
}

#[uniffi::export]
impl DiskScan {
    #[uniffi::constructor]
    pub fn start(root: String) -> Arc<Self> {
        let path = PathBuf::from(&root);
        let name = path.file_name().map_or_else(|| root.clone(), |n| n.to_string_lossy().into_owned());
        let top = Dir::new(name);
        let scan = Arc::new(DiskScan {
            root: path.clone(),
            tree: Mutex::new(top.clone()),
            done: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            entries: Arc::new(AtomicU64::new(0)),
            bytes: Arc::new(AtomicU64::new(0)),
            unreadable: Arc::new(AtomicU64::new(0)),
            folders: Arc::new(AtomicU64::new(0)),
        });
        let (done, cancelled, entries, bytes, unreadable) =
            (scan.done.clone(), scan.cancelled.clone(), scan.entries.clone(), scan.bytes.clone(), scan.unreadable.clone());
        let folders = scan.folders.clone();
        if std::thread::Builder::new()
            .name("rf-diskusage".into())
            .spawn(move || {
                let dev = std::fs::metadata(&path).map(|m| m.dev()).unwrap_or(0);
                let firmlinks = std::fs::read_to_string("/usr/share/firmlinks").unwrap_or_default();
                let skip = data_copies(&firmlinks, &path);
                let w = Walk { dev, skip, cancelled, entries, bytes, unreadable, folders, linked: Mutex::new(HashSet::new()) };
                // the walk's threads wait on the disk more than they compute, and it must not
                // take the threads the rest of the app uses
                match rayon::ThreadPoolBuilder::new().num_threads(THREADS).thread_name(|i| format!("rf-diskusage-{i}")).build() {
                    Ok(pool) => pool.install(|| w.dir(&path, &top, None)),
                    Err(_) => w.dir(&path, &top, None),
                }
                done.store(true, Ordering::Release);
            })
            .is_err()
        {
            scan.done.store(true, Ordering::Release);
        }
        scan
    }

    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// Items and bytes counted so far.
    pub fn entries(&self) -> u64 {
        self.entries.load(Ordering::Relaxed)
    }

    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// Files and folders met so far: what the progress bar compares with the number there
    /// are to meet.
    pub fn counted(&self) -> u64 {
        self.entries.load(Ordering::Relaxed) + self.folders.load(Ordering::Relaxed)
    }

    /// Folders the walk could not read (no permission: Full Disk Access is off for the app),
    /// so the sizes above them are short by what they hold.
    pub fn unreadable(&self) -> u64 {
        self.unreadable.load(Ordering::Relaxed)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// The item at `id`, with what has been counted of it so far.
    pub fn item(&self, id: Vec<u32>) -> Option<DiskItem> {
        let tree = self.tree.lock().unwrap().clone();
        let (found, path) = find(&tree, &self.root, &id)?;
        Some(match found {
            Found::Dir(d) => describe_dir(d, id, path),
            Found::Item(i) => describe(i, id, path),
        })
    }

    /// The children of the item at `id`, biggest first (as counted so far).
    pub fn children(&self, id: Vec<u32>) -> Vec<DiskItem> {
        let tree = self.tree.lock().unwrap().clone();
        let Some((Found::Dir(dir), path)) = find(&tree, &self.root, &id) else { return Vec::new() };
        let mut out: Vec<DiskItem> = dir
            .items()
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let mut cid = id.clone();
                cid.push(i as u32);
                let path = match item {
                    Item::Dir(d) => path.join(&d.name),
                    Item::File { name, .. } => path.join(name),
                    Item::Rest { .. } => path.clone(),
                };
                describe(item, cid, path)
            })
            .collect();
        out.sort_by(|a, b| b.size.cmp(&a.size));
        out
    }
}

impl Drop for DiskScan {
    fn drop(&mut self) {
        self.cancel();
        // A large tree takes a while to free; don't do that on the UI thread.
        if let Ok(tree) = self.tree.get_mut() {
            let tree = std::mem::replace(tree, Dir::new(String::new()));
            let _ = std::thread::Builder::new()
                .name("rf-diskusage-cleanup".into())
                .spawn(move || drop(tree));
        }
    }
}

/// Squarified treemap rectangles for `weights` (biggest first) in a `w` × `h` box.
#[uniffi::export]
pub fn treemap_layout(weights: Vec<u64>, w: f64, h: f64) -> Vec<DiskRect> {
    treemap::squarify(&weights, Rect { x: 0., y: 0., w: w as f32, h: h as f32 })
        .into_iter()
        .map(|r| DiskRect { x: r.x as f64, y: r.y as f64, w: r.w as f64, h: r.h as f64 })
        .collect()
}

fn describe_dir(d: &Dir, id: Vec<u32>, path: PathBuf) -> DiskItem {
    DiskItem {
        id,
        name: d.name.clone(),
        path: path.display().to_string(),
        size: d.size.load(Ordering::Relaxed),
        files: d.files.load(Ordering::Relaxed),
        is_dir: true,
        is_rest: false,
        // a folder not listed yet can be entered; it fills while it is shown
        has_children: d.items.get().is_none_or(|v| !v.is_empty()),
    }
}

fn describe(item: &Item, id: Vec<u32>, path: PathBuf) -> DiskItem {
    let file = |name: String, size, files, is_rest| DiskItem {
        id: id.clone(),
        name,
        path: path.display().to_string(),
        size,
        files,
        is_dir: false,
        is_rest,
        has_children: false,
    };
    match item {
        Item::Dir(d) => describe_dir(d, id, path),
        Item::File { name, size } => file(name.clone(), *size, 1, false),
        Item::Rest { files, size } => file(format!("{files} smaller files"), *size, *files, true),
    }
}

fn find<'a>(root: &'a Dir, root_path: &Path, id: &[u32]) -> Option<(Found<'a>, PathBuf)> {
    let mut found = Found::Dir(root);
    let mut path = root_path.to_path_buf();
    for &i in id {
        let Found::Dir(dir) = found else { return None };
        let item = dir.items().get(i as usize)?;
        found = match item {
            Item::Dir(d) => {
                path.push(&d.name);
                Found::Dir(d)
            }
            Item::File { name, .. } => {
                path.push(name);
                Found::Item(item)
            }
            Item::Rest { .. } => Found::Item(item),
        };
    }
    Some((found, path))
}

/// The Data volume's own paths to folders the walk already reaches under `root` through a
/// firmlink: /Users is /System/Volumes/Data/Users, and counting both doubled the disk.
/// `firmlinks` is /usr/share/firmlinks, "path<TAB>path on the Data volume" per line.
fn data_copies(firmlinks: &str, root: &Path) -> HashSet<PathBuf> {
    firmlinks
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(link, _)| Path::new(link).starts_with(root))
        .map(|(_, target)| Path::new("/System/Volumes/Data").join(target))
        .collect()
}

/// Threads of the walk.
const THREADS: usize = 12;

struct Walk {
    dev: u64,
    /// Folders not walked: the second paths of firmlinked folders (`data_copies`).
    skip: HashSet<PathBuf>,
    cancelled: Arc<AtomicBool>,
    entries: Arc<AtomicU64>,
    bytes: Arc<AtomicU64>,
    unreadable: Arc<AtomicU64>,
    /// Files with more than one hard link already counted, by inode: Time Machine, Homebrew
    /// and Xcode keep one file under several names, and each name counted its blocks again.
    linked: Mutex<HashSet<u64>>,
    folders: Arc<AtomicU64>,
}

/// A file or folder whose contents are still in the cloud (iCloud Drive, Google Drive and
/// the other File Providers): reading such a folder makes macOS download it.
const SF_DATALESS: u32 = 0x4000_0000;

/// A folder and the ones above it, so that what is counted in it shows in them at once.
struct Chain<'a> {
    dir: &'a Dir,
    up: Option<&'a Chain<'a>>,
}

/// What a folder's listing found.
#[derive(Default)]
struct Listing {
    dirs: Vec<String>,
    files: Vec<(String, u64)>,
}

impl Walk {
    fn dir(&self, path: &Path, dir: &Dir, up: Option<&Chain>) {
        if self.cancelled.load(Ordering::Relaxed) {
            return;
        }
        let listing = match self.list(path) {
            Ok(l) => l,
            Err(e) => {
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    self.unreadable.fetch_add(1, Ordering::Relaxed);
                }
                let _ = dir.items.set(Vec::new());
                return;
            }
        };
        let Listing { dirs, mut files } = listing;
        let size: u64 = files.iter().map(|f| f.1).sum();
        let count = files.len() as u64;
        self.entries.fetch_add(count, Ordering::Relaxed);
        self.folders.fetch_add(dirs.len() as u64, Ordering::Relaxed);
        self.bytes.fetch_add(size, Ordering::Relaxed);

        let subs: Vec<(PathBuf, Arc<Dir>)> = dirs.into_iter().map(|n| (path.join(&n), Dir::new(n))).collect();
        let mut rest = None;
        if files.len() > FILES_KEPT {
            files.sort_by(|a, b| b.1.cmp(&a.1));
            let small = files.split_off(FILES_KEPT);
            rest = Some(Item::Rest { files: small.len() as u64, size: small.iter().map(|f| f.1).sum() });
        }
        let mut items: Vec<Item> = subs.iter().map(|(_, d)| Item::Dir(d.clone())).collect();
        items.extend(files.into_iter().map(|(name, size)| Item::File { name, size }));
        items.extend(rest);
        let _ = dir.items.set(items);

        let here = Chain { dir, up };
        let mut link = Some(&here);
        while let Some(c) = link {
            c.dir.size.fetch_add(size, Ordering::Relaxed);
            c.dir.files.fetch_add(count, Ordering::Relaxed);
            link = c.up;
        }
        subs.par_iter().for_each(|(p, d)| self.dir(p, d, Some(&here)));
    }

    /// The folders and files directly in `path`. One `getattrlistbulk` call gives the names
    /// and sizes of a few hundred items, where `lstat` needs a call for each; a disk that does
    /// not support it is read the slow way.
    fn list(&self, path: &Path) -> std::io::Result<Listing> {
        match self.list_bulk(path) {
            Err(e) if matches!(e.raw_os_error(), Some(ENOTSUP | EINVAL)) => self.list_each(path),
            other => other,
        }
    }

    /// Whether the folder at `path` is one to walk (its contents here, not counted elsewhere).
    fn walks(&self, path: &Path, flags: u32) -> bool {
        flags & SF_DATALESS == 0 && !self.skip.contains(path)
    }

    fn file_size(&self, links: u32, inode: u64, allocated: u64) -> u64 {
        if links > 1 && !self.linked.lock().unwrap().insert(inode) { 0 } else { allocated }
    }

    fn list_each(&self, path: &Path) -> std::io::Result<Listing> {
        let mut out = Listing::default();
        for e in std::fs::read_dir(path)?.flatten() {
            if self.cancelled.load(Ordering::Relaxed) {
                break;
            }
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            let n = e.file_name().to_string_lossy().into_owned();
            if m.is_dir() {
                // a folder still in the cloud is not walked: that would download it
                if m.dev() == self.dev && self.walks(&e.path(), m.st_flags()) {
                    out.dirs.push(n);
                }
            } else {
                out.files.push((n, self.file_size(m.nlink() as u32, m.ino(), m.blocks() * 512)));
            }
        }
        Ok(out)
    }

    fn list_bulk(&self, path: &Path) -> std::io::Result<Listing> {
        thread_local! {
            // u64s: the records are 8-byte aligned
            static BUF: RefCell<Vec<u64>> = RefCell::new(vec![0; 16 * 1024]);
        }
        let folder = std::fs::File::open(path)?;
        let mut want = AttrList {
            bitmapcount: 5,
            reserved: 0,
            commonattr: CMN_RETURNED_ATTRS | CMN_ERROR | CMN_NAME | CMN_OBJTYPE | CMN_FLAGS | CMN_FILEID,
            volattr: 0,
            dirattr: DIR_MOUNTSTATUS,
            fileattr: FILE_LINKCOUNT | FILE_ALLOCSIZE,
            forkattr: 0,
        };
        let mut out = Listing::default();
        BUF.with_borrow_mut(|buf| {
            while !self.cancelled.load(Ordering::Relaxed) {
                let len = std::mem::size_of_val(buf.as_slice());
                // SAFETY: `want` and `buf` are valid for the sizes given, `folder` is open
                let n = unsafe { getattrlistbulk(folder.as_raw_fd(), (&raw mut want).cast(), buf.as_mut_ptr().cast(), len, 0) };
                if n < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if n == 0 {
                    break;
                }
                // SAFETY: the same memory, read as bytes
                let mut bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), len) };
                for _ in 0..n {
                    let Some(entry) = parse(bytes) else { break };
                    bytes = &bytes[entry.length..];
                    self.take(path, entry, &mut out);
                }
            }
            Ok(())
        })?;
        Ok(out)
    }

    fn take(&self, parent: &Path, e: Entry, out: &mut Listing) {
        if e.error != 0 || e.name.is_empty() {
            return;
        }
        let name = OsStr::from_bytes(e.name);
        if e.kind == VDIR {
            let path = parent.join(name);
            // a mount point's attributes are those of the folder under it: ask for its disk
            let here = e.mount_status & MNTSTATUS_MNTPOINT == 0 || std::fs::symlink_metadata(&path).is_ok_and(|m| m.dev() == self.dev);
            if here && self.walks(&path, e.flags) {
                out.dirs.push(name.to_string_lossy().into_owned());
            }
        } else {
            out.files.push((name.to_string_lossy().into_owned(), self.file_size(e.links, e.inode, e.allocated)));
        }
    }
}

// getattrlistbulk(2) and <sys/attr.h>
#[repr(C)]
pub(crate) struct AttrList {
    pub(crate) bitmapcount: u16,
    pub(crate) reserved: u16,
    pub(crate) commonattr: u32,
    pub(crate) volattr: u32,
    pub(crate) dirattr: u32,
    pub(crate) fileattr: u32,
    pub(crate) forkattr: u32,
}

unsafe extern "C" {
    fn getattrlistbulk(dirfd: c_int, list: *mut c_void, buf: *mut c_void, size: usize, options: u64) -> c_int;
}

const CMN_NAME: u32 = 0x0000_0001;
const CMN_OBJTYPE: u32 = 0x0000_0008;
const CMN_FLAGS: u32 = 0x0004_0000;
const CMN_FILEID: u32 = 0x0200_0000;
const CMN_ERROR: u32 = 0x2000_0000;
pub(crate) const CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
const DIR_MOUNTSTATUS: u32 = 0x0000_0004;
const FILE_LINKCOUNT: u32 = 0x0000_0001;
const FILE_ALLOCSIZE: u32 = 0x0000_0004;
const MNTSTATUS_MNTPOINT: u32 = 0x0000_0001;
const VDIR: u32 = 2;
pub(crate) const EINVAL: i32 = 22;
pub(crate) const ENOTSUP: i32 = 45;

/// One record of a bulk listing.
#[derive(Default)]
struct Entry<'a> {
    length: usize,
    error: u32,
    name: &'a [u8],
    kind: u32,
    flags: u32,
    inode: u64,
    mount_status: u32,
    links: u32,
    allocated: u64,
}

/// Reads the record at the start of `b`: its length, the bits of what it holds, then those
/// attributes in the order of their bits (the error first), packed at 4 bytes.
fn parse(b: &[u8]) -> Option<Entry<'_>> {
    let u32_at = |at: usize| Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let u64_at = |at: usize| Some(u64::from_ne_bytes(b.get(at..at + 8)?.try_into().ok()?));
    let mut e = Entry { length: u32_at(0)? as usize, ..Entry::default() };
    if e.length < 24 || e.length > b.len() {
        return None;
    }
    let (common, dir, file) = (u32_at(4)?, u32_at(12)?, u32_at(16)?);
    let mut at = 24;
    let mut next = |size: usize| {
        let here = at;
        at += size;
        here
    };
    if common & CMN_ERROR != 0 {
        e.error = u32_at(next(4))?;
    }
    if common & CMN_NAME != 0 {
        let reference = next(8);
        let start = reference.checked_add_signed(u32_at(reference)? as i32 as isize)?;
        let len = u32_at(reference + 4)? as usize;
        // the length counts the NUL at the end
        e.name = b.get(start..start + len.saturating_sub(1))?;
    }
    if common & CMN_OBJTYPE != 0 {
        e.kind = u32_at(next(4))?;
    }
    if common & CMN_FLAGS != 0 {
        e.flags = u32_at(next(4))?;
    }
    if common & CMN_FILEID != 0 {
        e.inode = u64_at(next(8))?;
    }
    if dir & DIR_MOUNTSTATUS != 0 {
        e.mount_status = u32_at(next(4))?;
    }
    if file & FILE_LINKCOUNT != 0 {
        e.links = u32_at(next(4))?;
    }
    if file & FILE_ALLOCSIZE != 0 {
        e.allocated = u64_at(next(8))?;
    }
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_a_scan_stops_the_worker_and_keeps_what_it_counted() {
        let d = std::env::temp_dir().join(format!("rf-mac-du-cancel-{}", std::process::id()));
        std::fs::create_dir(&d).unwrap();
        for n in 0..2_000 {
            std::fs::write(d.join(n.to_string()), b"x").unwrap();
        }
        let scan = DiskScan::start(d.display().to_string());
        scan.cancel();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !scan.is_done() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(scan.is_done());
        assert!(scan.is_cancelled());
        // what the app still shows after Stop: a tree whose totals match its items
        let root = scan.item(vec![]).unwrap();
        assert_eq!(root.size, scan.children(vec![]).iter().map(|c| c.size).sum::<u64>());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn sizes_add_up_and_children_come_biggest_first() {
        let d = std::env::temp_dir().join(format!("rf-mac-du-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("big")).unwrap();
        std::fs::write(d.join("big/a.bin"), vec![1u8; 200_000]).unwrap();
        std::fs::write(d.join("small.txt"), b"hi").unwrap();
        let s = DiskScan::start(d.display().to_string());
        while !s.is_done() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(s.counted(), 3);
        let root = s.item(vec![]).unwrap();
        let kids = s.children(vec![]);
        assert_eq!(kids[0].name, "big");
        assert!(kids[0].is_dir && kids[0].has_children);
        assert_eq!(root.size, kids.iter().map(|k| k.size).sum::<u64>());
        assert_eq!(root.files, 2);
        assert!(s.children(kids[0].id.clone())[0].path.ends_with("big/a.bin"));
        let rects = treemap_layout(kids.iter().map(|k| k.size).collect(), 100., 50.);
        assert_eq!(rects.len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_with_two_hard_links_counts_once_and_unreadable_folders_are_counted() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("rf-mac-du-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a")).unwrap();
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::create_dir_all(d.join("locked")).unwrap();
        std::fs::write(d.join("a/one.bin"), vec![1u8; 200_000]).unwrap();
        std::fs::hard_link(d.join("a/one.bin"), d.join("b/same.bin")).unwrap();
        std::fs::set_permissions(d.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let single = std::fs::metadata(d.join("a/one.bin")).unwrap().blocks() * 512;
        let s = DiskScan::start(d.display().to_string());
        while !s.is_done() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let root = s.item(vec![]).unwrap();
        std::fs::set_permissions(d.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(root.size, single);
        assert_eq!(s.unreadable(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_data_volume_is_not_counted_twice() {
        let links = "/Users\tUsers\n/usr/local\tusr/local\n";
        let skipped = |root: &str| {
            let mut v: Vec<String> = data_copies(links, Path::new(root)).iter().map(|p| p.display().to_string()).collect();
            v.sort();
            v
        };
        assert_eq!(skipped("/"), ["/System/Volumes/Data/Users", "/System/Volumes/Data/usr/local"]);
        assert_eq!(skipped("/usr"), ["/System/Volumes/Data/usr/local"]);
        assert!(skipped("/System").is_empty());
        assert!(skipped("/System/Volumes/Data").is_empty());
    }

    #[test]
    fn the_bulk_listing_matches_lstat() {
        let d = std::env::temp_dir().join(format!("rf-mac-du-bulk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        // enough names for more than one call
        for n in 0..3_000 {
            std::fs::write(d.join(format!("a rather long file name, number {n}")), vec![1u8; n % 7 * 1000]).unwrap();
        }
        // a second fork takes blocks too
        std::fs::write(d.join("forked"), b"x").unwrap();
        std::fs::write(d.join("forked/..namedfork/rsrc"), vec![2u8; 100_000]).unwrap();
        std::os::unix::fs::symlink("/usr", d.join("link")).unwrap();
        let w = Walk {
            dev: std::fs::metadata(&d).unwrap().dev(),
            skip: HashSet::new(),
            cancelled: Default::default(),
            entries: Default::default(),
            bytes: Default::default(),
            unreadable: Default::default(),
            linked: Default::default(),
            folders: Default::default(),
        };
        let sorted = |mut l: Listing| {
            l.dirs.sort();
            l.files.sort();
            (l.dirs, l.files)
        };
        assert_eq!(sorted(w.list_bulk(&d).unwrap()), sorted(w.list_each(&d).unwrap()));
        let _ = std::fs::remove_dir_all(&d);
    }
}
