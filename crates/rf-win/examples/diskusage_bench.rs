//! Disk usage scan methods side by side: time and what each one finds.
//! `cargo run --release -p rf-win --example diskusage_bench -- <root> [--rounds N] <method>...`
//! Methods: `tree` (the real DiskTree::build), `ff` (FindFirstFileExW, the call the tree used before issue 1155 and still falls
//! back to), `ff-small` (without FIND_FIRST_EX_LARGE_FETCH), `gfi4k` / `gfi64k` / `gfi256k`
//! (GetFileInformationByHandleEx(FileFullDirectoryInfo) with that buffer), `mft` (the whole volume's MFT, then the root's subtree
//! totalled; needs administrator rights). Reads, changes nothing. Even rounds run the methods in reverse order, so the first
//! method does not always warm the cache for the others; the cache is never emptied, so the times are warm-cache times after the
//! first round.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use rf_win::diskusage::{DiskTree, Progress};
use windows::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_FILES, GetLastError, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FIND_FIRST_EX_FLAGS, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW,
    FindNextFileW, FileFullDirectoryInfo, GetFileInformationByHandleEx, OPEN_EXISTING, WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

const DIRECTORY: u32 = 0x10;
const REPARSE: u32 = 0x400;

#[derive(Default)]
struct Totals {
    entries: AtomicU64,
    files: AtomicU64,
    dirs: AtomicU64,
    bytes: AtomicU64,
    alloc: AtomicU64,
    skipped: AtomicU64,
}

/// One entry of a listing: name, attributes, size, size on disk (0 when the call does not tell).
type Item = (String, u32, u64, u64);

fn wide(p: &Path) -> Vec<u16> {
    let s = p.as_os_str().to_string_lossy();
    let s = if s.starts_with(r"\\") { s.into_owned() } else { format!(r"\\?\{s}") };
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn list_ff(dir: &Path, large: bool, out: &mut Vec<Item>) -> bool {
    let pattern = wide(&dir.join("*"));
    let mut d = WIN32_FIND_DATAW::default();
    let flags = if large { FIND_FIRST_EX_LARGE_FETCH } else { FIND_FIRST_EX_FLAGS(0) };
    let Ok(h) = (unsafe {
        FindFirstFileExW(PCWSTR(pattern.as_ptr()), FindExInfoBasic, &mut d as *mut _ as *mut _, FindExSearchNameMatch, None, flags)
    }) else {
        return false;
    };
    loop {
        let len = d.cFileName.iter().position(|&c| c == 0).unwrap_or(d.cFileName.len());
        let name = String::from_utf16_lossy(&d.cFileName[..len]);
        let size = ((d.nFileSizeHigh as u64) << 32) | d.nFileSizeLow as u64;
        out.push((name, d.dwFileAttributes, size, 0));
        if unsafe { FindNextFileW(h, &mut d) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = FindClose(h);
    }
    true
}

fn list_gfi(dir: &Path, buf: &mut [u64], out: &mut Vec<Item>) -> bool {
    let path = wide(dir);
    let Ok(h) = (unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }) else {
        return false;
    };
    let bytes = std::mem::size_of_val(buf) as u32;
    let ok = loop {
        if unsafe { GetFileInformationByHandleEx(h, FileFullDirectoryInfo, buf.as_mut_ptr().cast(), bytes) }.is_err() {
            break unsafe { GetLastError() } == ERROR_NO_MORE_FILES;
        }
        // FILE_FULL_DIR_INFO: NextEntryOffset @0, EndOfFile @40, AllocationSize @48, FileAttributes @56,
        // FileNameLength @60 (bytes), FileName @68
        let b: &[u8] = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast(), bytes as usize) };
        let mut at = 0usize;
        loop {
            let u32_at = |o: usize| u32::from_le_bytes(b[at + o..at + o + 4].try_into().unwrap());
            let u64_at = |o: usize| u64::from_le_bytes(b[at + o..at + o + 8].try_into().unwrap());
            let next = u32_at(0) as usize;
            let name_len = u32_at(60) as usize;
            let name: Vec<u16> =
                b[at + 68..at + 68 + name_len].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
            out.push((String::from_utf16_lossy(&name), u32_at(56), u64_at(40), u64_at(48)));
            if next == 0 {
                break;
            }
            at += next;
        }
    };
    unsafe {
        let _ = CloseHandle(h);
    }
    ok
}

#[derive(Clone, Copy)]
enum Lister {
    Ff { large: bool },
    Gfi { kb: usize },
}

fn walk<'s>(sc: &rayon::Scope<'s>, t: &'s Totals, how: Lister, dir: PathBuf) {
    let mut items = Vec::new();
    let ok = match how {
        Lister::Ff { large } => list_ff(&dir, large, &mut items),
        Lister::Gfi { kb } => {
            let mut buf = vec![0u64; kb * 1024 / 8];
            list_gfi(&dir, &mut buf, &mut items)
        }
    };
    if !ok {
        t.skipped.fetch_add(1, Ordering::Relaxed);
    }
    for (name, attrs, size, alloc) in items {
        if name == "." || name == ".." || attrs & REPARSE != 0 {
            continue;
        }
        t.entries.fetch_add(1, Ordering::Relaxed);
        if attrs & DIRECTORY != 0 {
            t.dirs.fetch_add(1, Ordering::Relaxed);
            let sub = dir.join(&name);
            sc.spawn(move |sc| walk(sc, t, how, sub));
        } else {
            t.files.fetch_add(1, Ordering::Relaxed);
            t.bytes.fetch_add(size, Ordering::Relaxed);
            t.alloc.fetch_add(alloc, Ordering::Relaxed);
        }
    }
}

/// The same pool as the disk usage engine: 4 to 8 threads, below normal priority.
fn pool() -> rayon::ThreadPool {
    rayon::ThreadPoolBuilder::new()
        .num_threads(std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(4, 8))
        .start_handler(|_| unsafe {
            use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        })
        .build()
        .unwrap()
}

/// The root's subtree out of the MFT: links grouped by parent record, then walked from the root's record, reparse points left out
/// as the walk does. Hard links count once per link, as `ff` and `gfi` do (`tree` counts them once).
fn mft(root: &Path, t: &Totals) -> anyhow::Result<(f64, f64)> {
    use std::os::windows::fs::OpenOptionsExt as _;
    let volume = match root.components().next() {
        Some(std::path::Component::Prefix(p)) => match p.kind() {
            std::path::Prefix::Disk(d) | std::path::Prefix::VerbatimDisk(d) => format!("{}:", d as char),
            _ => anyhow::bail!("the MFT is read from a drive letter, not from {}", root.display()),
        },
        _ => anyhow::bail!("the MFT is read from a drive letter, not from {}", root.display()),
    };
    let t0 = Instant::now();
    let table = rf_win::mft::read_volume(&volume, &AtomicBool::new(false))?;
    let read = t0.elapsed().as_secs_f64();
    let t1 = Instant::now();
    // record number of the root: the volume root is record 5; a folder's file id holds its record number in the low 48 bits
    let root_rec = if root.parent().is_none() {
        5u32
    } else {
        let f = std::fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(root)?;
        file_id(&f)? as u32
    };
    let n = table.entries.len();
    let mut start = vec![0u32; n + 1];
    for l in &table.links {
        start[l.parent as usize + 1] += 1;
    }
    for i in 0..n {
        start[i + 1] += start[i];
    }
    let mut fill = start.clone();
    let mut kids = vec![0u32; table.links.len()];
    for l in &table.links {
        let p = l.parent as usize;
        kids[fill[p] as usize] = l.record;
        fill[p] += 1;
    }
    let mut stack = vec![root_rec];
    while let Some(d) = stack.pop() {
        for &k in &kids[start[d as usize] as usize..start[d as usize + 1] as usize] {
            let e = &table.entries[k as usize];
            if !e.used() || k == d || e.attrs & REPARSE != 0 {
                continue;
            }
            t.entries.fetch_add(1, Ordering::Relaxed);
            if e.dir() {
                t.dirs.fetch_add(1, Ordering::Relaxed);
                stack.push(k);
            } else {
                t.files.fetch_add(1, Ordering::Relaxed);
                t.bytes.fetch_add(e.size, Ordering::Relaxed);
            }
        }
    }
    Ok((read, t1.elapsed().as_secs_f64()))
}

fn file_id(f: &std::fs::File) -> anyhow::Result<u64> {
    use std::os::windows::io::AsRawHandle as _;
    use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i)? };
    Ok((((i.nFileIndexHigh as u64) << 32) | i.nFileIndexLow as u64) & rf_win::mft::REF_MASK)
}

fn main() -> anyhow::Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(args.remove(0));
    let rounds = args.iter().position(|a| a == "--rounds").and_then(|i| args.get(i + 1)).map_or(1, |n| n.parse().unwrap_or(1));
    let methods: Vec<&String> = args.iter().filter(|a| !a.starts_with("--") && a.parse::<u32>().is_err()).collect();
    let pool = pool();
    for round in 1..=rounds {
        let order: Vec<&&String> = if round % 2 == 0 { methods.iter().rev().collect() } else { methods.iter().collect() };
        for m in order {
            let t = Totals::default();
            let t0 = Instant::now();
            let extra = match m.as_str() {
                "tree" => {
                    let tree = DiskTree::build(&root, &AtomicBool::new(false), &Progress::default());
                    t.entries.store(tree.len() as u64 - 1, Ordering::Relaxed);
                    t.files.store(tree.files(0) as u64, Ordering::Relaxed);
                    t.bytes.store(tree.size(0), Ordering::Relaxed);
                    t.alloc.store(tree.allocated(0), Ordering::Relaxed);
                    t.skipped.store(tree.skipped() as u64, Ordering::Relaxed);
                    String::new()
                }
                "ff" | "ff-small" => {
                    let how = Lister::Ff { large: m.as_str() == "ff" };
                    pool.scope(|sc| walk(sc, &t, how, root.clone()));
                    String::new()
                }
                g if g.starts_with("gfi") => {
                    let kb = g.trim_start_matches("gfi").trim_end_matches('k').parse().unwrap_or(64);
                    pool.scope(|sc| walk(sc, &t, Lister::Gfi { kb }, root.clone()));
                    String::new()
                }
                "mft" => match mft(&root, &t) {
                    Ok((read, sum)) => format!(" (MFT read {read:.2} s, subtree {sum:.2} s)"),
                    Err(e) => {
                        println!("mft: {e}");
                        continue;
                    }
                },
                other => {
                    println!("unknown method {other}");
                    continue;
                }
            };
            let secs = t0.elapsed().as_secs_f64();
            println!(
                "round {round} {m:>8}: {secs:7.2} s  {:>9} entries {:>9} files {:>8} dirs {:>9.2} GB  on disk {:>9.2} GB  unreadable {}{extra}",
                t.entries.load(Ordering::Relaxed),
                t.files.load(Ordering::Relaxed),
                t.dirs.load(Ordering::Relaxed),
                t.bytes.load(Ordering::Relaxed) as f64 / 1e9,
                t.alloc.load(Ordering::Relaxed) as f64 / 1e9,
                t.skipped.load(Ordering::Relaxed),
            );
        }
    }
    Ok(())
}
