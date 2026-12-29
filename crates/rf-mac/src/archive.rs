//! Archives opened like folders (ZIP, 7z, RAR, the tar family, ISO), through rf-archive.
//!
//! An archive is listed once; each folder inside it becomes a [`Folder`] the table shows like
//! any other. Files are written out only when they are needed (opened, previewed, copied or
//! extracted), and only those files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rf_core::entry::{Entry, EntryKind, attrs};

use crate::{Folder, SortColumn};

#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi::export(Display)]
pub enum ArchiveError {
    /// The archive is encrypted and no password (or a wrong one) was given.
    #[error("{}", rf_archive::PasswordError::Required)]
    PasswordNeeded,
    #[error("{message}")]
    Failed { message: String },
}

impl ArchiveError {
    fn from_anyhow(e: anyhow::Error) -> Self {
        if e.downcast_ref::<rf_archive::PasswordError>().is_some() {
            ArchiveError::PasswordNeeded
        } else {
            ArchiveError::Failed { message: format!("{e:#}") }
        }
    }
}

/// Told how many links an extraction left out, which nothing else shows. Implemented in Swift, called from the thread that extracts.
#[uniffi::export(with_foreign)]
pub trait LeftOutListener: Send + Sync {
    /// `place`: the name of the archive, or of the folder its files were brought to.
    fn links_left_out(&self, place: String, count: u64);
}

/// Follows an archive while it is made or extracted: its card's progress and its Stop. Implemented in
/// Swift, called from the thread that does the work (and, for `stopped`, the ones that help it).
#[uniffi::export(with_foreign)]
pub trait ArchiveWatch: Send + Sync {
    fn progress(&self, done: u64, total: u64);
    /// Asked all the time; once it is true the work ends with an error.
    fn stopped(&self) -> bool;
}

static LEFT_OUT: std::sync::RwLock<Option<Arc<dyn LeftOutListener>>> = std::sync::RwLock::new(None);

#[uniffi::export]
pub fn set_left_out_listener(listener: Arc<dyn LeftOutListener>) {
    *LEFT_OUT.write().unwrap() = Some(listener);
}

fn left_out(place: &Path, count: u64) {
    let listener = LEFT_OUT.read().unwrap().clone();
    if let Some(l) = listener.filter(|_| count > 0) {
        l.links_left_out(place.file_name().unwrap_or_default().to_string_lossy().into_owned(), count);
    }
}

/// Whether rustyfiles can open `path` as a folder (by its name).
#[uniffi::export]
pub fn is_archive(path: String) -> bool {
    rf_archive::is_supported(Path::new(&path))
}

/// A listed archive.
#[derive(uniffi::Object)]
pub struct Archive {
    path: PathBuf,
    password: Option<rf_archive::Password>,
    /// Every folder inside the archive (by its path, "" for the top) and what is directly in it.
    /// Folders the archive implies without storing them ("a/b/c.txt" alone) are made up here.
    tree: BTreeMap<String, Vec<Entry>>,
}

fn norm(p: &str) -> String {
    p.replace('\\', "/").trim_matches('/').to_string()
}

#[uniffi::export]
impl Archive {
    /// Lists `path`. Blocks on the disk (and, for tar streams, decompression): call it off the
    /// main thread.
    #[uniffi::constructor]
    pub fn open(path: String, password: Option<String>) -> Result<Arc<Self>, ArchiveError> {
        let p = PathBuf::from(&path);
        let opts = rf_archive::Options { password: password.map(Into::into), ..Default::default() };
        let entries = rf_archive::list_with(&p, &opts).map_err(ArchiveError::from_anyhow)?;
        let mut tree: BTreeMap<String, BTreeMap<String, Entry>> = BTreeMap::new();
        tree.entry(String::new()).or_default();
        for e in &entries {
            let full = norm(&e.path);
            if full.is_empty() {
                continue;
            }
            let parts: Vec<&str> = full.split('/').filter(|s| !s.is_empty() && *s != "." && *s != "..").collect();
            // every folder on the way, made up when the archive does not store it
            for depth in 0..parts.len() {
                let parent = parts[..depth].join("/");
                let name = parts[depth];
                let last = depth + 1 == parts.len();
                let children = tree.entry(parent).or_default();
                if last && !e.is_dir {
                    let mut entry = Entry::new(name, EntryKind::File, e.size, e.modified_ms, 0, 0);
                    if name.starts_with('.') {
                        entry.attrs |= attrs::HIDDEN;
                    }
                    children.insert(name.to_string(), entry);
                } else {
                    let ms = if last { e.modified_ms } else { 0 };
                    let dir = children
                        .entry(name.to_string())
                        .or_insert_with(|| Entry::new(name, EntryKind::Dir, 0, ms, 0, attrs::DIRECTORY));
                    if last && ms != 0 {
                        dir.modified_ms = ms;
                    }
                    tree.entry(parts[..=depth].join("/")).or_default();
                }
            }
        }
        let tree = tree.into_iter().map(|(k, v)| (k, v.into_values().collect())).collect();
        Ok(Arc::new(Archive { path: p, password: opts.password, tree }))
    }

    /// Whether `inner` ("" for the top, "a/b") is a folder in the archive.
    pub fn has_folder(&self, inner: String) -> bool {
        self.tree.contains_key(&norm(&inner))
    }

    /// The folder `inner` as a listing (its rows' paths are `<archive>/<inner>/<name>`).
    pub fn folder(&self, inner: String, column: SortColumn, ascending: bool, folders_first: bool, show_hidden: bool) -> Option<Arc<Folder>> {
        let inner = norm(&inner);
        let entries = self.tree.get(&inner)?.clone();
        let path = if inner.is_empty() { self.path.clone() } else { self.path.join(&inner) };
        let folder = Folder::from_entries(path, entries);
        folder.arrange(column, ascending, folders_first, show_hidden, String::new(), None, true);
        Some(Arc::new(folder))
    }

    /// Writes the members at `inner_paths` (a folder brings everything under it) into `dest`,
    /// keeping their paths inside the archive. Returns how many files were written.
    pub fn extract(&self, inner_paths: Vec<String>, dest: String) -> Result<u64, ArchiveError> {
        self.extract_max(inner_paths, dest, None)
    }

    /// [`Self::extract`] for a copy nobody asked for (Quick Look of the selection): it stops
    /// with an error past 1 GiB + 64 MiB written, as Windows' automatic copies do, so a small
    /// crafted archive cannot fill the disk by being selected.
    pub fn extract_for_preview(&self, inner_paths: Vec<String>, dest: String) -> Result<u64, ArchiveError> {
        self.extract_max(inner_paths, dest, Some((1 << 30) + (64 << 20)))
    }

    /// [`Self::extract`] (everything when `inner_paths` is empty), followed by `watch`. Stopped, what is
    /// whole by then stays, as on Windows; a file cut short does not.
    pub fn extract_watched(&self, inner_paths: Vec<String>, dest: String, watch: Arc<dyn ArchiveWatch>) -> Result<u64, ArchiveError> {
        self.extract_into(inner_paths, dest, None, &mut |p| watch.progress(p.done_bytes, p.total_bytes), &|| watch.stopped())
    }

    /// Everything into `dest` (created if missing).
    pub fn extract_all(&self, dest: String) -> Result<u64, ArchiveError> {
        self.extract(Vec::new(), dest)
    }

    pub fn needs_password(&self) -> bool {
        self.password.is_none() && rf_archive::needs_password(&self.path).unwrap_or(false)
    }

    /// Whether files can be added, deleted and renamed inside it: ZIP, 7z and the tar family,
    /// not RAR, ISO or split archives (rf_archive::edit).
    pub fn is_editable(&self) -> bool {
        rf_archive::is_editable(&self.path)
    }

    /// Adds files and folders from the disk into the folder `inner_dir` ("" for the top); a
    /// name that is taken there becomes "name (2)". Rewrites the archive: blocks, call it off
    /// the main thread. Returns how many files went in.
    pub fn add(&self, sources: Vec<String>, inner_dir: String) -> Result<u64, ArchiveError> {
        let sources: Vec<PathBuf> = sources.into_iter().map(PathBuf::from).collect();
        let stats = rf_archive::add(&self.path, &sources, &norm(&inner_dir), &self.options(), &mut |_| {}, &|| false)
            .map_err(ArchiveError::from_anyhow)?;
        Ok(stats.added_files)
    }

    /// Takes these members out (a folder takes everything under it). Blocks.
    pub fn delete(&self, inner_paths: Vec<String>) -> Result<u64, ArchiveError> {
        let stats = rf_archive::delete(&self.path, &inner_paths, &self.options(), &mut |_| {}, &|| false)
            .map_err(ArchiveError::from_anyhow)?;
        Ok(stats.removed)
    }

    /// Gives the member at `from` the name `to_name` (its last part only). Blocks.
    pub fn rename(&self, from: String, to_name: String) -> Result<(), ArchiveError> {
        rf_archive::rename(&self.path, &from, &to_name, &self.options(), &mut |_| {}, &|| false)
            .map(|_| ())
            .map_err(ArchiveError::from_anyhow)
    }
}

impl Archive {
    fn extract_max(&self, inner_paths: Vec<String>, dest: String, max_bytes: Option<u64>) -> Result<u64, ArchiveError> {
        self.extract_into(inner_paths, dest, max_bytes, &mut |_| {}, &|| false)
    }

    fn extract_into(
        &self, inner_paths: Vec<String>, dest: String, max_bytes: Option<u64>, progress: &mut dyn FnMut(rf_archive::Progress), stopped: &dyn Fn() -> bool,
    ) -> Result<u64, ArchiveError> {
        let only = inner_paths.iter().map(|p| norm(p)).collect();
        let opts = rf_archive::Options { password: self.password.clone(), only, max_bytes, ..Default::default() };
        let stats = rf_archive::extract_with(&self.path, Path::new(&dest), &opts, progress, stopped)
            .map_err(ArchiveError::from_anyhow)?;
        // (without an error, opening or copying the selection would do nothing and not say so)
        if !opts.only.is_empty() && stats.files + stats.dirs == 0 {
            return Err(ArchiveError::Failed { message: rf_archive::tr::tr("Öğe bulunamadı").into() });
        }
        // (not for a copy nobody asked for: see `extract_for_preview`)
        if max_bytes.is_none() {
            left_out(&self.path, stats.skipped);
        }
        Ok(stats.files)
    }

    fn options(&self) -> rf_archive::Options {
        rf_archive::Options { password: self.password.clone(), ..Default::default() }
    }
}

/// Where "Extract here" writes for `archive` inside `into`, as on Windows: an archive whose
/// members are all under one folder is written as is, anything else into a new folder named
/// after the archive. Returns (where to extract, the folder that then holds the result).
#[uniffi::export]
pub fn smart_extract_target(archive: String, into: String) -> Vec<String> {
    let a = Path::new(&archive);
    let entries = rf_archive::list(a).unwrap_or_default();
    let (dest, shown) = rf_archive::smart_dest(a, Path::new(&into), &entries);
    vec![dest.display().to_string(), shown.display().to_string()]
}

/// Looks again at the links among `items`, which were extracted elsewhere and are now in the folder `dest`: a link that was in `dest`
/// before can be on the way of one of them, and lead it outside. Those are deleted, nothing else. Returns how many.
#[uniffi::export]
pub fn recheck_links(dest: String, items: Vec<String>) -> u64 {
    let items: Vec<PathBuf> = items.into_iter().map(PathBuf::from).collect();
    let gone = rf_archive::recheck_links(Path::new(&dest), &items);
    left_out(Path::new(&dest), gone);
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn links_that_are_left_out_are_told_but_not_for_a_preview() {
        struct Told(std::sync::Mutex<Vec<(String, u64)>>);
        impl LeftOutListener for Told {
            fn links_left_out(&self, place: String, count: u64) {
                self.0.lock().unwrap().push((place, count));
            }
        }
        let d = std::env::temp_dir().join(format!("rf-mac-left-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("there")).unwrap();
        let path = d.join("left-out.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("p/a.txt", o).unwrap();
        z.write_all(b"a").unwrap();
        for (name, to) in [("p/in", "a.txt"), ("p/out", "/etc/hosts"), ("p/up", "../../x"), ("p/via", "../own/x")] {
            z.add_symlink(name, to, o).unwrap();
        }
        z.finish().unwrap();
        let told = Arc::new(Told(Default::default()));
        set_left_out_listener(told.clone());
        // (the other tests extract at the same time: only what is about these files counts)
        let take = || -> Vec<(String, u64)> {
            told.0.lock().unwrap().extract_if(.., |t| ["left-out.zip", "there"].contains(&t.0.as_str())).collect()
        };
        let a = Archive::open(path.display().to_string(), None).unwrap();
        let to = |name: &str| d.join(name).display().to_string();
        a.extract_all(to("all")).unwrap();
        assert_eq!(take(), [("left-out.zip".to_string(), 2)]);
        a.extract(vec!["p/a.txt".into()], to("one")).unwrap();
        a.extract_for_preview(vec!["p".into()], to("preview")).unwrap();
        assert_eq!(take(), []);
        // brought to a folder with a link of its own
        std::os::unix::fs::symlink("/etc", d.join("there/own")).unwrap();
        std::fs::rename(d.join("all/p"), d.join("there/p")).unwrap();
        assert_eq!(recheck_links(to("there"), vec![to("there/p")]), 1);
        assert_eq!(take(), [("there".to_string(), 1)]);
        assert_eq!(recheck_links(to("there"), vec![to("there/p")]), 0);
        assert_eq!(take(), []);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn files_are_added_renamed_and_deleted_inside_a_zip() {
        let d = std::env::temp_dir().join(format!("rf-mac-zip-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let zip_path = d.join("e.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
            z.start_file("keep.txt", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"keep").unwrap();
            z.finish().unwrap();
        }
        let new = d.join("new.txt");
        std::fs::write(&new, b"new").unwrap();
        let names = |a: &Archive, dir: &str| -> Vec<String> {
            let f = a.folder(dir.into(), SortColumn::Name, true, true, false).unwrap();
            (0..f.count()).map(|r| f.item(r).unwrap().name).collect()
        };
        let a = Archive::open(zip_path.display().to_string(), None).unwrap();
        assert!(a.is_editable());
        assert_eq!(a.add(vec![new.display().to_string()], "docs".into()).unwrap(), 1);
        let a = Archive::open(zip_path.display().to_string(), None).unwrap();
        assert_eq!(names(&a, "docs"), ["new.txt"]);
        a.rename("docs/new.txt".into(), "renamed.txt".into()).unwrap();
        let a = Archive::open(zip_path.display().to_string(), None).unwrap();
        assert_eq!(names(&a, "docs"), ["renamed.txt"]);
        assert!(a.delete(vec!["keep.txt".into()]).unwrap() >= 1);
        let a = Archive::open(zip_path.display().to_string(), None).unwrap();
        assert_eq!(names(&a, ""), ["docs"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A downloaded app keeps its execute permission, so it has to keep the mark of the download too: Gatekeeper checks only what has it.
    #[test]
    fn an_app_out_of_a_downloaded_zip_is_marked_like_the_zip() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("rf-mac-zip-marked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let run = |tool: &str, args: &[&str]| {
            let o = std::process::Command::new(tool).args(args).current_dir(&d).output().unwrap();
            (o.status.success(), String::from_utf8(o.stdout).unwrap().trim_end().to_string())
        };
        std::fs::create_dir_all(d.join("Some.app/Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", d.join("Some.app/Contents/MacOS/Some")).unwrap();
        assert!(run("/usr/bin/zip", &["-qry", "dl.zip", "Some.app"]).0);
        let mark = "0081;00000000;Safari;";
        assert!(run("/usr/bin/xattr", &["-w", "com.apple.quarantine", mark, "dl.zip"]).0);
        let a = Archive::open(d.join("dl.zip").display().to_string(), None).unwrap();
        let app = || vec!["Some.app".to_string()];
        for (to, r) in [
            ("all", a.extract_all(d.join("all").display().to_string())),
            ("selected", a.extract(app(), d.join("selected").display().to_string())),
            ("preview", a.extract_for_preview(app(), d.join("preview").display().to_string())),
        ] {
            assert_eq!(r.unwrap(), 1, "{to}");
            for part in ["Some.app", "Some.app/Contents", "Some.app/Contents/MacOS", "Some.app/Contents/MacOS/Some"] {
                let at = format!("{to}/{part}");
                assert_eq!(run("/usr/bin/xattr", &["-p", "com.apple.quarantine", &at]).1, mark, "{at}");
            }
            let mode = std::fs::metadata(d.join(to).join("Some.app/Contents/MacOS/Some")).unwrap().permissions().mode();
            assert_eq!(mode & 0o100, 0o100, "{to}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_selection_that_writes_nothing_is_an_error() {
        let d = std::env::temp_dir().join(format!("rf-mac-zip-nothing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let zip_path = d.join("e.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        z.add_directory("empty", zip::write::SimpleFileOptions::default()).unwrap();
        z.finish().unwrap();
        let a = Archive::open(zip_path.display().to_string(), None).unwrap();
        let out = d.join("out").display().to_string();
        assert!(matches!(a.extract(vec!["gone.txt".into()], out.clone()), Err(ArchiveError::Failed { .. })));
        // (an empty folder is written, though it holds no file)
        assert_eq!(a.extract(vec!["empty".into()], out).unwrap(), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_zip_is_browsed_like_folders() {
        let d = std::env::temp_dir().join(format!("rf-mac-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let zip_path = d.join("t.zip");
        {
            let f = std::fs::File::create(&zip_path).unwrap();
            let mut z = zip::ZipWriter::new(f);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("top.txt", o).unwrap();
            z.write_all(b"hello").unwrap();
            // a folder the archive only implies
            z.start_file("photos/2024/a.jpg", o).unwrap();
            z.write_all(b"12345678").unwrap();
            z.finish().unwrap();
        }
        let a = Archive::open(zip_path.display().to_string(), None).unwrap();
        let top = a.folder(String::new(), SortColumn::Name, true, true, false).unwrap();
        let names: Vec<String> = (0..top.count()).map(|r| top.item(r).unwrap().name).collect();
        assert_eq!(names, ["photos", "top.txt"]);
        assert!(a.has_folder("photos/2024".into()));
        let inner = a.folder("photos/2024".into(), SortColumn::Name, true, true, false).unwrap();
        assert_eq!(inner.item(0).unwrap().size, 8);
        assert!(inner.child_path(0).unwrap().ends_with("t.zip/photos/2024/a.jpg"));
        let out = d.join("out");
        assert_eq!(a.extract(vec!["photos/2024/a.jpg".into()], out.display().to_string()).unwrap(), 1);
        assert_eq!(std::fs::read(out.join("photos/2024/a.jpg")).unwrap(), b"12345678");
        assert!(!out.join("top.txt").exists());
        // and back: what came out packs into a 7z that lists the same file
        let packed = d.join("again.7z");
        compress(vec![out.join("photos").display().to_string()], packed.display().to_string(), ArchiveFormat::SevenZ).unwrap();
        let again = Archive::open(packed.display().to_string(), None).unwrap();
        assert!(again.has_folder("photos/2024".into()));
        std::fs::remove_dir_all(&d).unwrap();
    }
}

/// What "Compress to" makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ArchiveFormat {
    Zip,
    SevenZ,
    Rar,
    TarZst,
    TarGz,
    Tar,
}

impl ArchiveFormat {
    fn core(self) -> Option<rf_archive::Format> {
        match self {
            ArchiveFormat::Zip => Some(rf_archive::Format::Zip),
            ArchiveFormat::SevenZ => Some(rf_archive::Format::SevenZ),
            ArchiveFormat::TarZst => Some(rf_archive::Format::TarZst),
            ArchiveFormat::TarGz => Some(rf_archive::Format::TarGz),
            ArchiveFormat::Tar => Some(rf_archive::Format::Tar),
            ArchiveFormat::Rar => None,
        }
    }
}

/// The file extension an archive of this format gets ("zip", "tar.zst"…).
#[uniffi::export]
pub fn archive_extension(format: ArchiveFormat) -> String {
    format.core().map_or("rar", |f| f.extension()).to_string()
}

/// Whether the format can carry a password (zip and 7z with AES-256, RAR).
#[uniffi::export]
pub fn archive_encrypts(format: ArchiveFormat) -> bool {
    format.core().is_none_or(|f| f.encrypts())
}

/// "Create archive…" (ctx_menu.rs `create_archive_dialog`): any format at `level` 0-9, with a
/// password (zip, 7z, RAR), split into parts of `volume_size` bytes (not RAR), and 7z's
/// dictionary size. Returns the path made (the name may have been taken). Blocks. `watch` follows
/// it; stopped, it leaves nothing behind.
#[uniffi::export]
#[allow(clippy::too_many_arguments)]
pub fn compress_archive(
    sources: Vec<String>,
    dest: String,
    format: ArchiveFormat,
    level: u32,
    password: Option<String>,
    volume_size: Option<u64>,
    dict_size: Option<u64>,
    watch: Option<Arc<dyn ArchiveWatch>>,
) -> Result<String, ArchiveError> {
    let sources: Vec<PathBuf> = sources.into_iter().map(PathBuf::from).collect();
    let dest = Path::new(&dest);
    let progress = &mut |p: rf_archive::Progress| {
        if let Some(w) = &watch {
            w.progress(p.done_bytes, p.total_bytes)
        }
    };
    let stopped = &|| watch.as_ref().is_some_and(|w| w.stopped());
    let result = match format.core() {
        Some(f) => {
            let opts = rf_archive::CompressOptions { password, dict_size, volume_size };
            rf_archive::compress_with(&sources, dest, f, level, &opts, progress, stopped)
        }
        None => rf_archive::compress_rar(&sources, dest, level, password.as_deref(), progress, stopped),
    };
    result.map(|s| s.path.display().to_string()).map_err(ArchiveError::from_anyhow)
}

/// Packs `sources` into the archive `dest` (which must not exist), at the normal level as the
/// Windows app's "Compress to ZIP / 7z / RAR" does. RAR needs RARLAB's `rar` ([`can_make_rar`]).
/// Blocks: call it off the main thread.
#[uniffi::export]
pub fn compress(sources: Vec<String>, dest: String, format: ArchiveFormat) -> Result<(), ArchiveError> {
    let sources: Vec<PathBuf> = sources.into_iter().map(PathBuf::from).collect();
    let dest = Path::new(&dest);
    // "Normal" in the Windows app's level choice (None / Fast / Normal / Maximum)
    let level = 5;
    let result = match format.core() {
        Some(f) => rf_archive::compress(&sources, dest, f, level, &mut |_| {}, &|| false),
        None => rf_archive::compress_rar(&sources, dest, level, None, &mut |_| {}, &|| false),
    };
    result.map(|_| ()).map_err(ArchiveError::from_anyhow)
}

/// Whether RAR archives can be made here (RARLAB's `rar` is installed).
#[uniffi::export]
pub fn can_make_rar() -> bool {
    rf_archive::rar_exe().is_some()
}

#[cfg(test)]
mod create_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    /// Says stop once more than `limit` bytes are done.
    struct Watch {
        limit: u64,
        done: AtomicU64,
    }
    impl ArchiveWatch for Watch {
        fn progress(&self, done: u64, _total: u64) {
            self.done.fetch_max(done, Relaxed);
        }
        fn stopped(&self) -> bool {
            self.done.load(Relaxed) > self.limit
        }
    }

    #[test]
    fn a_watched_archive_tells_its_progress_and_stops() {
        const SIZE: usize = 3_000_000;
        let d = std::env::temp_dir().join(format!("rf-mac-watched-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        for i in 0..12 {
            std::fs::write(d.join(format!("src/{i}.bin")), vec![i as u8; SIZE]).unwrap();
        }
        let src = vec![d.join("src").display().to_string()];
        let to = |n: &str| d.join(n).display().to_string();
        let watch = |limit| Arc::new(Watch { limit, done: AtomicU64::new(0) });
        let pack = |n: &str, f, w: Arc<Watch>| compress_archive(src.clone(), to(n), f, 5, None, None, None, Some(w));
        let all = 12 * SIZE as u64;

        let w = watch(u64::MAX);
        let zip = pack("x.zip", ArchiveFormat::Zip, w.clone()).unwrap();
        assert_eq!(w.done.load(Relaxed), all);
        for (name, f) in [("s.zip", ArchiveFormat::Zip), ("s.7z", ArchiveFormat::SevenZ), ("s.tar.zst", ArchiveFormat::TarZst)] {
            assert!(pack(name, f, watch(SIZE as u64)).is_err(), "{name} stops");
        }
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name()).filter(|n| n != "src" && n != "x.zip").collect();
        assert!(left.is_empty(), "a stopped archive leaves nothing: {left:?}");

        let a = Archive::open(zip, None).unwrap();
        let w = watch(u64::MAX);
        assert_eq!(a.extract_watched(Vec::new(), to("whole"), w.clone()).unwrap(), 12);
        assert_eq!(w.done.load(Relaxed), all);
        // (a tar is read in one pass, so it is always stopped at the same place; a small ZIP may be out before Stop is asked about)
        let tar = Archive::open(pack("x.tar", ArchiveFormat::Tar, watch(u64::MAX)).unwrap(), None).unwrap();
        assert!(tar.extract_watched(Vec::new(), to("part"), watch(2 * SIZE as u64)).is_err());
        let sizes: Vec<u64> = std::fs::read_dir(d.join("part/src")).unwrap().flatten().map(|e| e.metadata().unwrap().len()).collect();
        assert!((1..12).contains(&sizes.len()) && sizes.iter().all(|s| *s == SIZE as u64), "only whole files stay: {sizes:?}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn create_archive_makes_tar_zst_and_a_locked_zip() {
        let d = std::env::temp_dir().join(format!("rf-mac-create-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.txt"), b"hello").unwrap();
        let src = vec![d.join("src").display().to_string()];
        assert_eq!(archive_extension(ArchiveFormat::TarZst), "tar.zst");
        let made = compress_archive(src.clone(), d.join("x.tar.zst").display().to_string(), ArchiveFormat::TarZst, 9, None, None, None, None).unwrap();
        assert!(Archive::open(made, None).unwrap().has_folder("src".into()));
        let locked = compress_archive(src, d.join("l.zip").display().to_string(), ArchiveFormat::Zip, 5, Some("pw".into()), None, None, None).unwrap();
        let a = Archive::open(locked, Some("pw".into())).unwrap();
        let out = d.join("out");
        assert_eq!(a.extract(vec!["src/a.txt".into()], out.display().to_string()).unwrap(), 1);
        assert_eq!(std::fs::read(out.join("src/a.txt")).unwrap(), b"hello");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
