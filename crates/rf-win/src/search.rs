//! Recursive filename search ("in this folder and subfolders").
//!
//! Directories are walked in parallel on a dedicated rayon pool whose threads run in background
//! priority mode, so the search never competes with the user's foreground work. Results are
//! streamed in batches to the calling thread (which owns `on_batch` and `cancelled`).
//! Blocking: call off the UI thread.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crossbeam_channel::{RecvTimeoutError, Sender, unbounded};
use rf_core::{Entry, attrs};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, GetLastError};
use windows::Win32::Storage::FileSystem::{
    FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    WIN32_FIND_DATAW,
};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use windows::core::PCWSTR;

use crate::listing::to_entry;
use crate::wide::{from_wide, long_path};

const BATCH: usize = 200;

#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub root: PathBuf,
    /// Case-insensitive substring, or a glob when it contains `*` / `?` (matched against the whole name).
    pub pattern: String,
    pub include_hidden: bool,
    pub max_results: usize,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub path: PathBuf,
    pub entry: Entry,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SearchStats {
    pub dirs_scanned: usize,
    pub entries_scanned: usize,
    pub hits: usize,
    /// Directories that could not be read (access denied etc.).
    pub skipped_dirs: usize,
    /// Stopped because `max_results` was reached.
    pub truncated: bool,
    pub cancelled: bool,
}

// the matching itself is shared with the Linux build, which has no FindFirstFileExW to walk with
mod matcher;
pub use matcher::Matcher;

/// Match recent paths by the same filename rules as indexed results.
pub fn name_matcher(pattern: &str) -> impl Fn(&str) -> bool + use<> {
    let matcher = Matcher::new(pattern);
    move |name| matcher.is_match(name)
}
#[cfg(test)]
use matcher::{fold, glob_match};

/// Enumerates `dir`, calling `f` per raw find record (including "." and ".."). Err = Win32 error code.
pub(crate) fn for_each_raw(dir: &Path, mut f: impl FnMut(&WIN32_FIND_DATAW)) -> Result<(), u32> {
    for_each_raw_while(dir, |d| {
        f(d);
        ControlFlow::Continue(())
    })
}

/// Enumerates `dir` like [`for_each_raw`], stopping immediately and closing the find handle when
/// `f` returns [`ControlFlow::Break`].
fn for_each_raw_while(dir: &Path, mut f: impl FnMut(&WIN32_FIND_DATAW) -> ControlFlow<()>) -> Result<(), u32> {
    let mut pattern = long_path(dir);
    pattern.pop();
    if pattern.last() != Some(&(b'\\' as u16)) {
        pattern.push(b'\\' as u16);
    }
    pattern.push(b'*' as u16);
    pattern.push(0);
    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            &mut data as *mut _ as *mut _,
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    };
    let Ok(handle) = handle else {
        let e = unsafe { GetLastError() };
        return if e == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(e.0) };
    };
    let res = loop {
        if f(&data).is_break() {
            break Ok(());
        }
        if unsafe { FindNextFileW(handle, &mut data) }.is_err() {
            let e = unsafe { GetLastError() };
            break if e == ERROR_NO_MORE_FILES { Ok(()) } else { Err(e.0) };
        }
    };
    unsafe {
        let _ = FindClose(handle);
    }
    res
}

/// Whether a raw `WIN32_FIND_DATAW::cFileName` is "." or "..".
fn is_dot_dir(name: &[u16; 260]) -> bool {
    name[0] == b'.' as u16 && (name[1] == 0 || (name[1] == b'.' as u16 && name[2] == 0))
}

/// Cloud Files placeholder reparse tag (`IO_REPARSE_TAG_CLOUD` and its 16 subtypes), matching
/// `crate::listing::to_entry` so cloud-backed folders are walked while symlinks and junctions are not.
fn is_cloud_tag(tag: u32) -> bool {
    const IO_REPARSE_TAG_CLOUD: u32 = 0x9000_001A;
    const SUBTYPE_BITS: u32 = 0x0000_F000;
    tag & !SUBTYPE_BITS == IO_REPARSE_TAG_CLOUD
}

struct Shared<'a> {
    matcher: &'a Matcher,
    include_hidden: bool,
    max: usize,
    stop: &'a AtomicBool,
    reserved: &'a AtomicUsize,
    dirs: &'a AtomicUsize,
    entries: &'a AtomicUsize,
    skipped: &'a AtomicUsize,
    tx: &'a Sender<Vec<SearchHit>>,
}

fn walk<'s>(sc: &rayon::Scope<'s>, sh: &'s Shared<'s>, dir: PathBuf) {
    if sh.stop.load(Ordering::Relaxed) {
        return;
    }
    let mut batch: Vec<SearchHit> = Vec::new();
    let mut subdirs: Vec<PathBuf> = Vec::new();
    let mut count = 0usize;
    let mut ascii = [0u8; 260];
    let r = for_each_raw_while(&dir, |d| {
        if sh.stop.load(Ordering::Relaxed) {
            return ControlFlow::Break(());
        }
        if is_dot_dir(&d.cFileName) {
            return ControlFlow::Continue(());
        }
        count += 1;
        let raw_attrs = d.dwFileAttributes;
        if raw_attrs & attrs::HIDDEN != 0 && !sh.include_hidden {
            return ControlFlow::Continue(());
        }
        // Check the name before building an Entry (which allocates an Arc<str>, looks up
        // shared_ext, and converts both FILETIMEs). ASCII names decode into the stack buffer.
        let len = d.cFileName.iter().position(|&u| u == 0 || u > 0x7f).unwrap_or(d.cFileName.len());
        let decoded;
        let name = if d.cFileName.get(len).is_none_or(|&u| u == 0) {
            for (src, dst) in d.cFileName[..len].iter().zip(&mut ascii[..len]) {
                *dst = *src as u8;
            }
            std::str::from_utf8(&ascii[..len]).expect("ASCII file name")
        } else {
            decoded = from_wide(&d.cFileName);
            &decoded
        };
        if raw_attrs & attrs::DIRECTORY != 0 && (raw_attrs & attrs::REPARSE_POINT == 0 || is_cloud_tag(d.dwReserved0)) {
            subdirs.push(dir.join(name));
        }
        if sh.matcher.is_match(name) {
            if sh.reserved.fetch_add(1, Ordering::Relaxed) >= sh.max {
                sh.stop.store(true, Ordering::Relaxed);
                return ControlFlow::Break(());
            }
            if let Some(entry) = to_entry(d) {
                batch.push(SearchHit { path: dir.join(&*entry.name), entry });
                if batch.len() >= BATCH {
                    let _ = sh.tx.send(std::mem::take(&mut batch));
                }
            }
        }
        ControlFlow::Continue(())
    });
    sh.dirs.fetch_add(1, Ordering::Relaxed);
    sh.entries.fetch_add(count, Ordering::Relaxed);
    if let Err(code) = r {
        if code != ERROR_ACCESS_DENIED.0 {
            log::debug!("search: {} failed ({code})", dir.display());
        }
        sh.skipped.fetch_add(1, Ordering::Relaxed);
    }
    if !batch.is_empty() {
        let _ = sh.tx.send(batch);
    }
    if !sh.stop.load(Ordering::Relaxed) {
        for sub in subdirs {
            sc.spawn(move |sc| walk(sc, sh, sub));
        }
    }
}

/// Searches `q.root` recursively. `on_batch` receives ~200 hits at a time on the calling thread;
/// `cancelled` is polled there too (every few milliseconds). Hidden entries are skipped (and
/// hidden directories not entered) unless `include_hidden`; reparse points (junctions, symlinks)
/// are listed but never followed.
pub fn search(
    q: &SearchQuery,
    cancelled: &dyn Fn() -> bool,
    on_batch: &mut dyn FnMut(Vec<SearchHit>),
) -> anyhow::Result<SearchStats> {
    anyhow::ensure!(q.root.is_dir(), crate::tr::tr("Klasör bulunamadı: {path}").replace("{path}", &q.root.display().to_string()));
    let matcher = Matcher::new(&q.pattern);
    let max = q.max_results;
    let stop = AtomicBool::new(false);
    let reserved = AtomicUsize::new(0);
    let (dirs, entries, skipped) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let (tx, rx) = unbounded::<Vec<SearchHit>>();

    // as many as the folder size engine (measured there: 8 is the sweet spot on NVMe)
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(4, 8);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("rf-search-{i}"))
        .start_handler(|_| unsafe {
            // Below-normal CPU priority (the UI thread always wins). Not background mode: that
            // also drops the I/O priority to the floor, and the walk crawled at ~30 000
            // entries a second.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        })
        .build()?;

    let mut hits = 0usize;
    let mut was_cancelled = false;
    let mut emit = |mut b: Vec<SearchHit>, was_cancelled: bool| {
        if was_cancelled || hits >= max {
            return;
        }
        b.truncate(max - hits);
        hits += b.len();
        on_batch(b);
    };
    std::thread::scope(|ts| {
        let walker = ts.spawn(|| {
            // Move `tx` into the walker so dropping it on exit wakes `rx` immediately instead of
            // waiting for the next 10 ms `recv_timeout` tick.
            let tx = tx;
            if max > 0 {
                let shared = Shared {
                    matcher: &matcher,
                    include_hidden: q.include_hidden,
                    max,
                    stop: &stop,
                    reserved: &reserved,
                    dirs: &dirs,
                    entries: &entries,
                    skipped: &skipped,
                    tx: &tx,
                };
                pool.scope(|sc| walk(sc, &shared, q.root.clone()));
            }
        });
        loop {
            if !was_cancelled && cancelled() {
                was_cancelled = true;
                stop.store(true, Ordering::Relaxed);
            }
            match rx.recv_timeout(Duration::from_millis(10)) {
                Ok(b) => emit(b, was_cancelled),
                Err(RecvTimeoutError::Timeout) => {
                    if walker.is_finished() {
                        while let Ok(b) = rx.try_recv() {
                            emit(b, was_cancelled);
                        }
                        break;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        let _ = walker.join();
    });

    Ok(SearchStats {
        dirs_scanned: dirs.load(Ordering::Relaxed),
        entries_scanned: entries.load(Ordering::Relaxed),
        hits,
        skipped_dirs: skipped.load(Ordering::Relaxed),
        truncated: !was_cancelled && reserved.load(Ordering::Relaxed) > max,
        cancelled: was_cancelled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("rf-search-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b/c")).unwrap();
        std::fs::create_dir_all(root.join("d")).unwrap();
        for f in ["Report.TXT", "a/report2.txt", "a/b/c/deep_report.md", "a/b/notes.txt", "d/İstanbul.txt", "d/other.bin"] {
            std::fs::write(root.join(f), b"x").unwrap();
        }
        root
    }

    fn run(root: &Path, pat: &str, max: usize) -> (Vec<String>, SearchStats) {
        let q = SearchQuery { root: root.to_path_buf(), pattern: pat.into(), include_hidden: false, max_results: max };
        let mut names = Vec::new();
        let st = search(&q, &|| false, &mut |b| names.extend(b.into_iter().map(|h| h.entry.name.to_string()))).unwrap();
        names.sort();
        (names, st)
    }

    #[test]
    fn substring_case_insensitive_nested() {
        let root = tree("sub");
        let (n, st) = run(&root, "REPORT", 100);
        assert_eq!(n, vec!["Report.TXT", "deep_report.md", "report2.txt"]);
        assert_eq!(st.hits, 3);
        assert!(st.dirs_scanned >= 5 && !st.truncated && !st.cancelled);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn wildcards() {
        let root = tree("glob");
        assert_eq!(run(&root, "*.txt", 100).0, vec!["Report.TXT", "notes.txt", "report2.txt", "İstanbul.txt"]);
        assert_eq!(run(&root, "report?.txt", 100).0, vec!["report2.txt"]);
        assert_eq!(run(&root, "*", 100).0.len(), 6 + 4); // files + dirs a, b, c, d
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn turkish_case_folding() {
        let root = tree("tr");
        assert_eq!(run(&root, "istanbul", 100).0, vec!["İstanbul.txt"]);
        assert_eq!(run(&root, "İSTANBUL", 100).0, vec!["İstanbul.txt"]);
        std::fs::remove_dir_all(&root).unwrap();
        // typed without the Turkish letters, and the other way round
        assert!(Matcher::new("sarki").is_match("Şarkı listesi.mp3"));
        assert!(Matcher::new("ÖĞRENCİ").is_match("ogrenci.xlsx"));
        assert!(Matcher::new("*cocuk*").is_match("Çocuk.jpg"));
        assert!(!Matcher::new("sarki").is_match("saray.txt"));
    }

    #[test]
    fn arabic_names_are_found_without_hamza() {
        let root = tree("ar");
        for f in ["d/أحمد.txt", "d/تقرير ٢٠٢٦.txt"] {
            std::fs::write(root.join(f), b"x").unwrap();
        }
        assert_eq!(run(&root, "احمد", 100).0, vec!["أحمد.txt"]);
        assert_eq!(run(&root, "تقرير 2026", 100).0, vec!["تقرير ٢٠٢٦.txt"]);
        assert_eq!(run(&root, "اح*.txt", 100).0, vec!["أحمد.txt"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn persian_names_are_found_with_and_without_the_half_space() {
        let root = tree("fa");
        std::fs::write(root.join("d/می\u{200C}خواهم.txt"), b"x").unwrap();
        for typed in ["میخواهم", "می\u{200C}خواهم", "می*م.txt"] {
            assert_eq!(run(&root, typed, 100).0, vec!["می\u{200C}خواهم.txt"], "{typed}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn max_results_and_cancel() {
        let root = tree("max");
        let (n, st) = run(&root, "*.txt", 2);
        assert_eq!(n.len(), 2);
        assert!(st.truncated);
        let q = SearchQuery { root: root.clone(), pattern: "*".into(), include_hidden: false, max_results: 100 };
        let mut got = 0;
        let st = search(&q, &|| true, &mut |b| got += b.len()).unwrap();
        assert!(st.cancelled);
        assert_eq!(got, 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn streams_in_batches() {
        let root = std::env::temp_dir().join(format!("rf-search-big-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for i in 0..450 {
            std::fs::write(root.join(format!("f{i}.dat")), b"").unwrap();
        }
        let q = SearchQuery { root: root.clone(), pattern: ".dat".into(), include_hidden: false, max_results: 10_000 };
        let mut sizes = Vec::new();
        search(&q, &|| false, &mut |b| sizes.push(b.len())).unwrap();
        assert_eq!(sizes.iter().sum::<usize>(), 450);
        assert!(sizes.iter().all(|&s| s <= BATCH) && sizes.len() >= 3);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn arabic_and_plain_spellings_match() {
        assert!(Matcher::new("الكتاب").is_match("ٱلْكِتَاب.pdf"));
        assert!(Matcher::new("sarki").is_match("Şarkı.mp3"));
        assert!(Matcher::new("cafe").is_match("cafe\u{0301}.pdf"));
    }

    #[test]
    fn glob_edge_cases() {
        let g = |p: &str, n: &str| glob_match(&fold(p), &fold(n));
        assert!(g("a*b*c", "aXXbYYc"));
        assert!(!g("a*b*c", "aXXbYY"));
        assert!(g("*", ""));
        assert!(g("?", "x") && !g("?", ""));
    }

    #[test]
    fn early_exit_stops_directory_enumeration_on_max_results_and_cancel() {
        let root = std::env::temp_dir().join(format!("rf-search-early-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        for i in 0..200 {
            std::fs::write(root.join(format!("f{i:03}.txt")), b"").unwrap();
        }

        // `for_each_raw_while` breaks immediately instead of reading the rest of the directory.
        let mut seen = 0usize;
        for_each_raw_while(&root, |_| {
            seen += 1;
            if seen >= 5 { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
        })
        .unwrap();
        assert_eq!(seen, 5);

        // `max_results = 5` stops on the 6th matching file (5 kept + 1 to mark truncated),
        // without scanning the remaining 194 files in the folder.
        let (n, st) = run(&root, "*.txt", 5);
        assert_eq!(n.len(), 5);
        assert!(st.truncated);
        assert_eq!(st.entries_scanned, 6);

        // Exactly `max_results` matches is not truncated.
        let exact_dir = root.join("exact");
        std::fs::create_dir_all(&exact_dir).unwrap();
        for i in 0..5 {
            std::fs::write(exact_dir.join(format!("e{i}.txt")), b"").unwrap();
        }
        let (n, st) = run(&exact_dir, "*.txt", 5);
        assert_eq!(n.len(), 5);
        assert!(!st.truncated);
        assert_eq!(st.entries_scanned, 5);

        // Immediate cancel stops without returning hits.
        let q = SearchQuery { root: root.clone(), pattern: "*.txt".into(), include_hidden: false, max_results: 1000 };
        let mut got = 0usize;
        let st = search(&q, &|| true, &mut |b| got += b.len()).unwrap();
        assert!(st.cancelled);
        assert_eq!(got, 0);

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn hidden_entries_are_counted_but_skipped_unless_included() {
        use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, SetFileAttributesW};

        let root = std::env::temp_dir().join(format!("rf-search-hidden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let hidden_dir = root.join("hidden_dir");
        std::fs::create_dir_all(&hidden_dir).unwrap();
        let visible = root.join("visible.txt");
        let other = root.join("other.bin");
        let secret = root.join("secret_visible.txt");
        let nested = hidden_dir.join("nested_visible.txt");
        for p in [&visible, &other, &secret, &nested] {
            std::fs::write(p, b"x").unwrap();
        }
        for p in [&secret, &hidden_dir] {
            let w = crate::wide::wide(p);
            unsafe {
                SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_ATTRIBUTE_HIDDEN).unwrap();
            }
        }

        let run_hidden = |include_hidden: bool| {
            let q = SearchQuery { root: root.clone(), pattern: "visible".into(), include_hidden, max_results: 100 };
            let mut names = Vec::new();
            let st = search(&q, &|| false, &mut |b| names.extend(b.into_iter().map(|h| h.entry.name.to_string()))).unwrap();
            names.sort();
            (names, st)
        };

        let (names, st) = run_hidden(false);
        assert_eq!(names, vec!["visible.txt"]);
        assert_eq!(st.dirs_scanned, 1);
        assert_eq!(st.entries_scanned, 4);

        let (names, st) = run_hidden(true);
        assert_eq!(names, vec!["nested_visible.txt", "secret_visible.txt", "visible.txt"]);
        assert_eq!(st.dirs_scanned, 2);
        assert_eq!(st.entries_scanned, 5);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dot_dir_and_cloud_tag_helpers_preserve_walk_invariants() {
        let wide_buf = |s: &str| {
            let mut buf = [0u16; 260];
            for (dst, u) in buf.iter_mut().zip(s.encode_utf16()) {
                *dst = u;
            }
            buf
        };
        assert!(is_dot_dir(&wide_buf(".")));
        assert!(is_dot_dir(&wide_buf("..")));
        assert!(!is_dot_dir(&wide_buf("...")));
        assert!(!is_dot_dir(&wide_buf(".gitignore")));
        assert!(!is_dot_dir(&wide_buf("a.")));
        assert!(!is_dot_dir(&wide_buf("")));

        for tag in [0x9000_001A, 0x9000_401A, 0x9000_601A, 0x9000_F01A] {
            assert!(is_cloud_tag(tag), "{tag:#x}");
        }
        for tag in [0xA000_0003, 0xA000_000C, 0x8000_0013, 0] {
            assert!(!is_cloud_tag(tag), "{tag:#x}");
        }
    }
}
