//! Which programs hold a file open: Windows' Restart Manager, the same service installers ask before they replace a file. It needs
//! no administrator rights and sees the programs of every user that hold one of the files (a Discord request, 2026-11-28: "see what's
//! locking your files or folders").
//!
//! A folder is asked about through the files in it (Restart Manager knows files, not folders): the first [`MAX_FILES`] of them, a
//! few levels deep, which is where the file a program has open usually is.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_READ, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};
use windows_core::BOOL;
use windows::Win32::System::RestartManager::{CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources, RmStartSession};
use windows::core::{PCWSTR, PWSTR};

use crate::wide::wide;

/// At most this many files of a folder are asked about.
pub const MAX_FILES: usize = 2000;
/// ... found no deeper than this under the folder.
const MAX_DEPTH: usize = 4;
/// At most this many held files are matched to their programs one by one: a browser holding hundreds of files in a folder would
/// otherwise keep the "in use" window waiting.
const MAX_DETAIL_FILES: usize = 64;

/// A program that holds one of the files open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locker {
    pub pid: u32,
    /// The program's name as Windows tells it ("Microsoft Word", "notepad.exe").
    pub name: String,
}

/// A file Windows says is held open, and the programs holding that file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldFile {
    pub path: PathBuf,
    pub lockers: Vec<Locker>,
}

/// What [`holdings`] found: exact files with their programs, programs known only for a folder as a whole, and whether the scan
/// left something out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Holdings {
    /// Held files, each with the programs Windows identified for that file, sorted by path.
    pub files: Vec<HeldFile>,
    /// Programs that hold a target as a whole without a file we could name: working in a folder ([`working_in`]), or named by
    /// Windows for the folder when no scanned file was matched to them.
    pub folder_lockers: Vec<Locker>,
    /// The scan hit [`MAX_FILES`], [`MAX_DEPTH`] or [`MAX_DETAIL_FILES`]: there may be more blocking items than those listed.
    pub partial: bool,
}

/// The programs that hold `paths` (files, or folders through their files) open, and for folders also the programs working in them
/// ([`working_in`]). Blocking: off the UI thread.
pub fn who_holds(paths: &[PathBuf]) -> anyhow::Result<Vec<Locker>> {
    let dirs: Vec<PathBuf> = paths.iter().filter(|p| p.is_dir()).cloned().collect();
    let mut out = holding_files(paths)?;
    for l in working_in(&dirs) {
        if !out.iter().any(|o| o.pid == l.pid) {
            out.push(l);
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

/// Like [`who_holds`], but keeps which held file belongs to which program (Discussion 3029: a program holding several files of a
/// folder did not say which one to close). Restart Manager only names the programs for the files registered in one session, so the
/// folder is asked once for the holders, each file that is really open is found without Restart Manager (an exclusive open fails on
/// a file somebody else has open), and only those few files are asked about one by one. Blocking: off the UI thread.
pub fn holdings(paths: &[PathBuf]) -> anyhow::Result<Holdings> {
    let mut out = Holdings::default();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for p in paths {
        if !p.is_dir() {
            let lockers = query(std::slice::from_ref(p))?;
            if !lockers.is_empty() {
                out.files.push(HeldFile { path: p.clone(), lockers });
            }
            continue;
        }
        dirs.push(p.clone());
        let scan = scan_folder(p);
        // a failed stat or listing is marked partial by the walk; the flag is also set when a candidate is dropped
        let mut partial = scan.partial;
        if scan.files.is_empty() {
            out.partial |= partial;
            continue;
        }
        let overall = query(&scan.files)?;
        if !overall.is_empty() {
            let mut candidates: Vec<PathBuf> = scan.files.iter().filter(|f| held_open(f)).cloned().collect();
            if candidates.len() > MAX_DETAIL_FILES {
                candidates.truncate(MAX_DETAIL_FILES);
                partial = true;
            }
            for f in candidates {
                match query(std::slice::from_ref(&f)) {
                    Ok(lockers) if !lockers.is_empty() => out.files.push(HeldFile { path: f, lockers }),
                    Ok(_) => {}
                    Err(e) => log::warn!("lockers: could not ask about {}: {e:#}", f.display()),
                }
            }
            // programs Windows named for the folder whose file was not matched (the file changed meanwhile, or lay outside the
            // scan): keep them, as folder-level holders, instead of losing them
            let named = |pid: u32| out.files.iter().any(|f| f.lockers.iter().any(|l| l.pid == pid));
            for l in overall {
                if !named(l.pid) {
                    push_locker(&mut out.folder_lockers, l);
                }
            }
        }
        out.partial |= partial;
    }
    for l in working_in(&dirs) {
        if !out.files.iter().any(|f| f.lockers.iter().any(|x| x.pid == l.pid)) {
            push_locker(&mut out.folder_lockers, l);
        }
    }
    out.files.sort_by(|a, b| a.path.to_string_lossy().to_lowercase().cmp(&b.path.to_string_lossy().to_lowercase()));
    out.folder_lockers.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

fn push_locker(list: &mut Vec<Locker>, l: Locker) {
    if !list.iter().any(|x| x.pid == l.pid) {
        list.push(l);
    }
}

/// Whether another open handle on `file` stops it being opened with no sharing. Access denied counts as open: Restart Manager
/// then says whether a program really holds it. A missing file does not.
fn held_open(file: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_FLAG_OPEN_NO_RECALL: a cloud file kept online only (OneDrive and the like) must not be downloaded just to be asked
    // about; reading access is needed for the sharing check, and without this flag opening it can start its download.
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
    match std::fs::OpenOptions::new().read(true).share_mode(0).custom_flags(FILE_FLAG_OPEN_NO_RECALL).open(file) {
        Ok(_) => false,
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

fn holding_files(paths: &[PathBuf]) -> anyhow::Result<Vec<Locker>> {
    query(&files_of(paths))
}

/// Asks Windows' Restart Manager which programs hold `files`.
fn query(files: &[PathBuf]) -> anyhow::Result<Vec<Locker>> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    holders_with(&files, std::time::Instant::now() + ONE_BY_ONE, &in_session)
}

/// For how long, and for how many files, the files are asked about one at a time when Restart Manager refuses them together.
const ONE_BY_ONE: std::time::Duration = std::time::Duration::from_millis(1500);
const ONE_BY_ONE_FILES: usize = 64;

/// The programs holding `files`, as `ask` tells for a set of files. When it refuses the whole set, the files are asked about one by
/// one (the first [`ONE_BY_ONE_FILES`], until `until`) and what can be told is told; the first refusal is the answer only when no
/// file could be told at all.
///
/// WHY (measured 2026-12-17 on the 39 files of `%TEMP%` that programs held open): for 10 of them Restart Manager gives no list
/// ("6", an invalid handle: files a protected system program holds), and one such file in the set made the whole question fail,
/// so the "in use" window named no program although Chrome held 29 of the files.
fn holders_with(files: &[PathBuf], until: std::time::Instant, ask: &dyn Fn(&[PathBuf]) -> anyhow::Result<Vec<Locker>>) -> anyhow::Result<Vec<Locker>> {
    let refused = match ask(files) {
        Ok(found) => return Ok(found),
        Err(e) if files.len() < 2 => return Err(e),
        Err(e) => e,
    };
    let mut out: Vec<Locker> = Vec::new();
    let mut told = false;
    for f in files.iter().take(ONE_BY_ONE_FILES) {
        if std::time::Instant::now() >= until {
            break;
        }
        if let Ok(found) = ask(std::slice::from_ref(f)) {
            told = true;
            for l in found {
                if !out.iter().any(|o| o.pid == l.pid) {
                    out.push(l);
                }
            }
        }
    }
    if told { Ok(out) } else { Err(refused) }
}

/// [`who_holds`], waited for no longer than `limit`: what is known by then, or nothing. Blocking for at most `limit`: off the UI
/// thread.
///
/// WHY (Discord, 2026-12-17, 1.2.2: a permanent delete of 47 files in `%TEMP%` stood at "100%, In use" for 205 s and no window
/// ever came). The "in use" window is shown after this question is answered, and the question had no limit: a Restart Manager that
/// does not answer (it asks every program that holds one of the files) kept the window away for good, with the operation waiting
/// for an answer nobody could give. The window matters more than the names in it.
pub fn who_holds_within(paths: &[PathBuf], limit: std::time::Duration) -> Vec<Locker> {
    let owned = paths.to_vec();
    match within(limit, move || who_holds(&owned)) {
        Some(Ok(found)) => found,
        Some(Err(e)) => {
            log::info!("in use: the programs holding {} item(s) could not be told: {e:#}", paths.len());
            Vec::new()
        }
        None => {
            log::warn!("in use: Windows did not name the programs holding {} item(s) within {limit:?}; asking without the list", paths.len());
            Vec::new()
        }
    }
}

/// [`holdings`], waited for no longer than `limit`: what is known by then, or nothing (the caller then asks without the list).
pub fn holdings_within(paths: &[PathBuf], limit: std::time::Duration) -> Holdings {
    let owned = paths.to_vec();
    match within(limit, move || holdings(&owned)) {
        Some(Ok(found)) => found,
        Some(Err(e)) => {
            log::info!("in use: the programs holding {} item(s) could not be told: {e:#}", paths.len());
            Holdings::default()
        }
        None => {
            log::warn!("in use: Windows did not name the programs holding {} item(s) within {limit:?}; asking without the list", paths.len());
            Holdings::default()
        }
    }
}

/// Runs `job` on a thread of its own and gives its result if it comes within `limit` (the thread is left to end by itself).
fn within<T: Send + 'static>(limit: std::time::Duration, job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("rf-lockers".into())
        .spawn(move || {
            let _ = tx.send(job());
        })
        .ok()?;
    rx.recv_timeout(limit).ok()
}

/// One Restart Manager session for `files`.
fn in_session(files: &[PathBuf]) -> anyhow::Result<Vec<Locker>> {
    let mut session = 0u32;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let r = unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) };
    anyhow::ensure!(r == ERROR_SUCCESS, "Restart Manager did not start: {}", r.0);
    let out = list(session, files);
    unsafe {
        let _ = RmEndSession(session);
    }
    out
}

fn list(session: u32, files: &[PathBuf]) -> anyhow::Result<Vec<Locker>> {
    let wides: Vec<Vec<u16>> = files.iter().map(|f| wide(f)).collect();
    let names: Vec<PCWSTR> = wides.iter().map(|w| PCWSTR(w.as_ptr())).collect();
    // (registered in parts: one call with thousands of names is refused on some systems)
    for part in names.chunks(256) {
        let r = unsafe { RmRegisterResources(session, Some(part), None, None) };
        anyhow::ensure!(r == ERROR_SUCCESS, "Restart Manager did not take the files: {}", r.0);
    }
    let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
    for _ in 0..4 {
        let (mut needed, mut count, mut reasons) = (0u32, infos.len() as u32, 0u32);
        let ptr = if infos.is_empty() { None } else { Some(infos.as_mut_ptr()) };
        let r = unsafe { RmGetList(session, &mut needed, &mut count, ptr, &mut reasons) };
        if r == ERROR_SUCCESS {
            infos.truncate(count as usize);
            return Ok(lockers_of(&infos));
        }
        anyhow::ensure!(r == ERROR_MORE_DATA, "Restart Manager gave no list: {}", r.0);
        // (programs may open the files meanwhile: room for a few more)
        infos = vec![RM_PROCESS_INFO::default(); needed as usize + 4];
    }
    anyhow::bail!("the list of programs kept changing")
}

fn lockers_of(infos: &[RM_PROCESS_INFO]) -> Vec<Locker> {
    let mut out: Vec<Locker> = Vec::new();
    for i in infos {
        let n = i.strAppName.iter().position(|&c| c == 0).unwrap_or(i.strAppName.len());
        let name = String::from_utf16_lossy(&i.strAppName[..n]);
        let pid = i.Process.dwProcessId;
        if !out.iter().any(|l| l.pid == pid) {
            out.push(Locker { pid, name });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// The files to ask about: each file as it is, a folder's files (see the module).
fn files_of(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            out.extend(scan_folder(p).files);
        } else {
            out.push(p.clone());
        }
        if out.len() >= MAX_FILES {
            out.truncate(MAX_FILES);
            break;
        }
    }
    out
}

struct Scan {
    files: Vec<PathBuf>,
    partial: bool,
}

/// A folder's files to ask about, and whether [`MAX_FILES`] or [`MAX_DEPTH`] left anything out.
fn scan_folder(dir: &Path) -> Scan {
    let mut files = Vec::new();
    let mut partial = false;
    walk(dir, 0, MAX_FILES, MAX_DEPTH, &mut files, &mut partial);
    Scan { files, partial }
}

fn walk(dir: &Path, depth: usize, max_files: usize, max_depth: usize, out: &mut Vec<PathBuf>, partial: &mut bool) {
    if out.len() >= max_files {
        *partial = true;
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        *partial = true;
        return;
    };
    let mut sub = Vec::new();
    for e in rd.flatten() {
        let Ok(t) = e.file_type() else {
            *partial = true;
            continue;
        };
        if t.is_dir() {
            // (not into links: a junction can lead anywhere, even back up)
            if !t.is_symlink() {
                if depth < max_depth {
                    sub.push(e.path());
                } else {
                    // a subfolder the scan does not reach could be the one holding the blocker
                    *partial = true;
                }
            }
        } else if out.len() < max_files {
            out.push(e.path());
        } else {
            *partial = true;
            return;
        }
    }
    for d in sub {
        if out.len() >= max_files {
            *partial = true;
            return;
        }
        walk(&d, depth + 1, max_files, max_depth, out, partial);
    }
}

// (from ntdll: the documented way to find a process's PEB, where its working folder is kept)
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(process: HANDLE, class: u32, info: *mut core::ffi::c_void, len: u32, ret: *mut u32) -> i32;
}

/// The programs whose working folder is one of `dirs` or inside one (a terminal or an editor opened there): Windows won't rename,
/// move or delete such a folder ("Folder In Use"), and Restart Manager, which knows open files, doesn't see it. Read from each
/// process's own block of parameters; the processes this user can't read (other users', the system's) are left out.
pub fn working_in(dirs: &[PathBuf]) -> Vec<Locker> {
    let mut out = Vec::new();
    if dirs.is_empty() {
        return out;
    }
    let dirs: Vec<String> = dirs.iter().map(|d| d.to_string_lossy().trim_end_matches('\\').to_lowercase()).collect();
    for (pid, name) in processes() {
        if pid <= 4 {
            continue;
        }
        if let Some(cwd) = working_folder(pid) {
            if dirs.iter().any(|d| inside(&cwd, d)) {
                out.push(Locker { pid, name });
            }
        }
    }
    out
}

/// Whether the folder `cwd` is `dir` (lower case, no trailing backslash) or inside it.
fn inside(cwd: &str, dir: &str) -> bool {
    let cwd = cwd.trim_end_matches('\\').to_lowercase();
    cwd == dir || cwd.strip_prefix(dir).is_some_and(|rest| rest.starts_with('\\'))
}

/// Every process with its program's file name.
fn processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    // SAFETY: the snapshot handle is used and closed here; `dwSize` is set as the API asks.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// A 64-bit process's working folder: PEB, then its parameters, then `CurrentDirectory.DosPath` (offsets of 64-bit Windows,
/// unchanged since Vista). `None` when the process can't be read.
fn working_folder(pid: u32) -> Option<String> {
    #[repr(C)]
    #[derive(Default)]
    struct Basic {
        exit_status: isize,
        peb: usize,
        affinity: usize,
        priority: isize,
        pid: usize,
        parent: usize,
    }
    // SAFETY: plain reads of another process's memory into buffers of the given sizes; the handle is closed here.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let read = |at: usize, buf: *mut core::ffi::c_void, len: usize| {
            let mut got = 0usize;
            ReadProcessMemory(h, at as *const _, buf, len, Some(&mut got)).is_ok() && got == len
        };
        let r = (|| {
            let mut b = Basic::default();
            let mut ret = 0u32;
            if NtQueryInformationProcess(h, 0, &mut b as *mut _ as *mut _, std::mem::size_of::<Basic>() as u32, &mut ret) != 0 || b.peb == 0 {
                return None;
            }
            let mut params = 0usize;
            if !read(b.peb + 0x20, &mut params as *mut _ as *mut _, 8) || params == 0 {
                return None;
            }
            let (mut len, mut buf) = (0u16, 0usize);
            if !read(params + 0x38, &mut len as *mut _ as *mut _, 2) || !read(params + 0x40, &mut buf as *mut _ as *mut _, 8) || len == 0 || len % 2 != 0 || buf == 0 {
                return None;
            }
            let mut text = vec![0u16; (len / 2) as usize];
            read(buf, text.as_mut_ptr() as *mut _, len as usize).then(|| String::from_utf16_lossy(&text))
        })();
        let _ = CloseHandle(h);
        r
    }
}

/// Whether the app offers to close `l`: not this program, not Windows' own shell (closing explorer.exe takes the taskbar and the
/// desktop with it), not the system's processes.
pub fn can_close(l: &Locker) -> bool {
    const NEVER: [&str; 10] =
        ["explorer.exe", "windows explorer", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "svchost.exe", "dwm.exe", "system"];
    l.pid != std::process::id() && l.pid > 4 && !NEVER.contains(&l.name.to_lowercase().as_str())
}

/// Asks the program to close as its own close button would: `WM_CLOSE` to each of its visible top-level windows (it may still ask
/// to save). Returns how many windows were asked; 0 when it has none of its own (a shell inside a terminal, a background program).
pub fn ask_to_close(pid: u32) -> usize {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: `lp` points at the (pid, count) pair below for the length of EnumWindows.
        unsafe {
            let st = &mut *(lp.0 as *mut (u32, usize));
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            // (a window owned by a hidden one counts as the program's own: a Windows Forms dialog's owner is a hidden "parking"
            // window, so the form people see has an owner)
            let free = GetWindow(h, GW_OWNER).map_or(true, |o| o.is_invalid() || !IsWindowVisible(o).as_bool());
            if pid == st.0 && IsWindowVisible(h).as_bool() && free {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                st.1 += 1;
            }
        }
        BOOL(1)
    }
    let mut st = (pid, 0usize);
    // SAFETY: the callback only reads windows and posts a message.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut st as *mut _ as isize));
    }
    st.1
}

/// Ends the program at once (unsaved work in it is lost): only on the user's explicit "Force close".
pub fn end(pid: u32) -> anyhow::Result<()> {
    // SAFETY: the handle is closed here.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, false, pid)?;
        let r = TerminateProcess(h, 1);
        let _ = CloseHandle(h);
        r?;
    }
    Ok(())
}

/// Whether the process with this number began after `when`: then it is not the one that was found holding a file at that time.
/// Windows gives the number of a program that ended to the next one, and a question can stand open for a long time. False when it
/// cannot be told (another user's program: ending it is refused as well).
pub fn began_after(pid: u32, when: std::time::SystemTime) -> bool {
    use windows::Win32::Foundation::FILETIME;
    // SAFETY: the handle is closed here.
    let made = unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let (mut made, mut b, mut c, mut d) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
        let ok = windows::Win32::System::Threading::GetProcessTimes(h, &mut made, &mut b, &mut c, &mut d).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return false;
        }
        ((made.dwHighDateTime as u64) << 32) | made.dwLowDateTime as u64
    };
    // (FILETIME counts tenths of a microsecond from 1601)
    let Ok(since) = when.duration_since(std::time::UNIX_EPOCH) else { return false };
    made > 116_444_736_000_000_000 + (since.as_nanos() / 100) as u64
}

/// Whether the process is still running.
pub fn running(pid: u32) -> bool {
    // SAFETY: the handle is closed here.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0u32;
        let alive = GetExitCodeProcess(h, &mut code).is_ok() && code == 259;
        let _ = CloseHandle(h);
        alive
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    #[test]
    fn a_program_that_began_later_is_told_from_the_one_that_was_found() {
        let now = std::time::SystemTime::now();
        assert!(!super::began_after(std::process::id(), now));
        assert!(super::began_after(std::process::id(), now - std::time::Duration::from_secs(30 * 24 * 3600)));
    }

    /// A file this test holds open is reported with this process; once closed, nothing holds it.
    #[test]
    fn a_file_held_open_names_the_program_that_holds_it() {
        let dir = std::env::temp_dir().join(format!("rf-lockers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("held.txt");
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(b"x").unwrap();
        let held = super::who_holds(&[path.clone()]).unwrap();
        assert!(held.iter().any(|l| l.pid == std::process::id()), "{held:?}");
        drop(f);
        let free = super::who_holds(&[path.clone()]).unwrap();
        assert!(!free.iter().any(|l| l.pid == std::process::id()), "{free:?}");
        // a folder is asked about through its files
        let f2 = std::fs::File::open(&path).unwrap();
        let by_folder = super::who_holds(&[dir.clone()]).unwrap();
        assert!(by_folder.iter().any(|l| l.pid == std::process::id()), "{by_folder:?}");
        drop(f2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A program whose working folder is inside a folder holds the folder: it is named for the folder and for its parent, not
    /// for a folder beside it.
    #[test]
    fn a_program_working_in_a_folder_is_named_for_it() {
        use std::os::windows::process::CommandExt;
        let base = std::env::temp_dir().join(format!("rf-lockers-cwd-{}", std::process::id()));
        let inner = base.join("work").join("deeper");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir_all(base.join("worker")).unwrap();
        // (a program that waits in the folder; CREATE_NO_WINDOW)
        let mut child = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", "Start-Sleep 20"])
            .current_dir(&inner)
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        let pid = child.id();
        let held = |d: &std::path::Path| super::working_in(&[d.to_path_buf()]).iter().any(|l| l.pid == pid);
        let seen = (0..100).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(50));
            held(&inner)
        });
        let (parent, beside) = (held(&base.join("work")), held(&base.join("worker")));
        // the same program seen through `holdings` is kept as a folder-level holder, with no invented file
        let h = super::holdings(&[base.clone()]).unwrap();
        let folder_level = h.folder_lockers.iter().any(|l| l.pid == pid);
        let files = h.files.len();
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&base);
        assert!(seen, "the child's own folder");
        assert!(parent, "the folder around it");
        assert!(!beside, "a folder whose name only starts the same");
        assert!(folder_level, "folder-level holder: {:?}", h.folder_lockers);
        assert_eq!(files, 0, "no held files were invented");
    }

    /// The cheap probe tells a file somebody else has open from a free or missing one.
    #[test]
    fn an_open_file_is_found_without_restart_manager() {
        let dir = std::env::temp_dir().join(format!("rf-lockers-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (held, free) = (dir.join("held.txt"), dir.join("free.txt"));
        let f = std::fs::File::create(&held).unwrap();
        std::fs::write(&free, b"x").unwrap();
        assert!(super::held_open(&held), "somebody has it open");
        assert!(!super::held_open(&free), "nobody has it open");
        assert!(!super::held_open(&dir.join("missing.txt")), "a missing file is not held");
        drop(f);
        assert!(!super::held_open(&held), "closed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder scan says when the file or depth limit left something out, and not when it saw everything (Discussion 3029:
    /// the dialog has to say the results may be partial).
    #[test]
    fn a_folder_scan_says_when_it_stopped_early() {
        let dir = std::env::temp_dir().join(format!("rf-lockers-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for name in ["a.txt", "b.txt", "c.txt", "sub/inner.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let scan = |max_files, max_depth| {
            let mut files = Vec::new();
            let mut partial = false;
            super::walk(&dir, 0, max_files, max_depth, &mut files, &mut partial);
            (files.len(), partial)
        };
        assert_eq!(scan(10, 4), (4, false), "everything fits");
        assert_eq!(scan(4, 4), (4, false), "exactly the limit is not partial");
        assert_eq!(scan(3, 4), (3, true), "one file over the limit");
        assert_eq!(scan(10, 0), (3, true), "a subfolder beyond the depth limit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two files held by this process in one folder come back as two items, each with the process holding it (Discussion 3029).
    #[test]
    fn each_held_file_is_named_with_its_own_program() {
        let dir = std::env::temp_dir().join(format!("rf-lockers-items-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        let log = dir.join("logs").join("latest.log");
        let doc = dir.join("docs").join("notes.docx");
        std::fs::write(&log, b"x").unwrap();
        std::fs::write(&doc, b"x").unwrap();
        std::fs::write(dir.join("free.txt"), b"x").unwrap();
        let held_log = std::fs::File::create(&log).unwrap();
        let held_doc = std::fs::File::create(&doc).unwrap();
        let h = super::holdings(&[dir.clone()]).unwrap();
        drop(held_log);
        drop(held_doc);
        let rel: Vec<String> = h
            .files
            .iter()
            .map(|f| f.path.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(rel, ["docs/notes.docx", "logs/latest.log"]);
        for f in &h.files {
            assert!(f.lockers.iter().any(|l| l.pid == std::process::id()), "{f:?}");
        }
        assert!(h.folder_lockers.is_empty(), "every holder was matched to its file: {:?}", h.folder_lockers);
        assert!(!h.partial, "a small folder is not partial");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inside_is_the_folder_or_below_it() {
        assert!(super::inside(r"C:\A\b\", r"c:\a\b"));
        assert!(super::inside(r"C:\A\b\c", r"c:\a\b"));
        assert!(!super::inside(r"C:\A\bc", r"c:\a\b"));
    }

    /// Windows' own shell and this program are never offered for closing.
    #[test]
    fn the_shell_and_this_program_are_not_closed() {
        use super::{Locker, can_close};
        assert!(!can_close(&Locker { pid: 1234, name: "explorer.exe".into() }));
        assert!(!can_close(&Locker { pid: std::process::id(), name: "rustyfiles.exe".into() }));
        assert!(can_close(&Locker { pid: 1234, name: "Code.exe".into() }));
    }
    /// One file Restart Manager refuses must not hide the programs that hold the others.
    #[test]
    fn a_refused_file_does_not_hide_the_holders_of_the_others() {
        use std::path::PathBuf;
        use std::time::{Duration, Instant};
        let files: Vec<PathBuf> = ["a.tmp", "bad.tmp", "b.tmp"].iter().map(PathBuf::from).collect();
        let ask = |set: &[PathBuf]| -> anyhow::Result<Vec<super::Locker>> {
            anyhow::ensure!(!set.iter().any(|f| f.ends_with("bad.tmp")), "gave no list: 6");
            Ok(vec![super::Locker { pid: 7, name: "Chrome".into() }])
        };
        let far = Instant::now() + Duration::from_secs(60);
        let found = super::holders_with(&files, far, &ask).unwrap();
        assert_eq!(found, vec![super::Locker { pid: 7, name: "Chrome".into() }], "told once, though two files name it");
        // nothing can be told: the refusal is the answer; and a single refused file is not asked twice
        let bad = vec![PathBuf::from("bad.tmp"), PathBuf::from("x/bad.tmp")];
        assert!(super::holders_with(&bad, far, &ask).is_err());
        assert!(super::holders_with(&bad[..1], far, &ask).is_err());
        // the time is up before the first file: nothing was told
        assert!(super::holders_with(&files, Instant::now() - Duration::from_millis(1), &ask).is_err());
        // a set that is taken whole is asked once
        assert_eq!(super::holders_with(&files[..1], far, &ask).unwrap().len(), 1);
    }

    /// The wait for the holders' names has an end: a question that does not come back gives nothing, one that does gives its answer.
    #[test]
    fn the_wait_for_an_answer_has_an_end() {
        use std::time::{Duration, Instant};
        let t = Instant::now();
        assert_eq!(super::within(Duration::from_millis(50), || { std::thread::sleep(Duration::from_secs(3)); 1 }), None);
        assert!(t.elapsed() < Duration::from_secs(2), "the caller went on without the answer");
        assert_eq!(super::within(Duration::from_secs(5), || 2), Some(2));
    }
}
