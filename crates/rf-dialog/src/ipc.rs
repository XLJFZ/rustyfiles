//! Inside the calling app: hand the request to rustyfiles and wait for the answer without
//! freezing the app (its messages keep being pumped while the user picks).

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE, HMODULE, HWND, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW};
use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcessId, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ASFW_ANY, DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostQuitMessage, QS_ALLINPUT,
    TranslateMessage, WM_PAINT, WM_QUIT,
};
use windows::core::{HSTRING, PCWSTR};

use crate::proto::{Request, Response};

/// How long rustyfiles may take to pick up the request (a cold start is well under a second).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// A client that is gone again this soon after it connected, without an answer, was not the picker (see [`converse`]).
const LEFT_AT_ONCE: Duration = Duration::from_secs(1);

/// How long the picker may still take after such a client: Windows' own dialog must not be held back for the whole [`CONNECT_TIMEOUT`]
/// when it was rustyfiles after all, and broke off.
const AFTER_ONE_LEFT: Duration = Duration::from_secs(5);

/// The folder this DLL was loaded from (rustyfiles.exe sits next to it).
fn own_dir() -> Option<PathBuf> {
    unsafe {
        let mut m = HMODULE::default();
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(own_dir as *const c_void as *const u16),
            &mut m,
        )
        .ok()?;
        let mut buf = vec![0u16; 32768];
        let n = GetModuleFileNameW(Some(m), &mut buf) as usize;
        if n == 0 {
            return None;
        }
        PathBuf::from(String::from_utf16_lossy(&buf[..n])).parent().map(|p| p.to_path_buf())
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Waits for `event` while dispatching the thread's messages. `false` on timeout or WM_QUIT.
fn pump_until(event: HANDLE, timeout: Option<Duration>) -> bool {
    let start = Instant::now();
    loop {
        let left = timeout.map(|t| t.saturating_sub(start.elapsed()));
        if left == Some(Duration::ZERO) {
            return false;
        }
        let ms = left.map_or(u32::MAX, |l| l.as_millis().min(u32::MAX as u128 - 1) as u32);
        let r = unsafe { MsgWaitForMultipleObjectsEx(Some(&[event]), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        if r == WAIT_OBJECT_0 {
            return true;
        }
        if r.0 == WAIT_OBJECT_0.0 + 1 {
            let mut msg = MSG::default();
            let mut last_paint = None;
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        // the app is quitting: give the message back and stop waiting
                        PostQuitMessage(msg.wParam.0 as i32);
                        return false;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    // In Concat, winit asks for another paint until Show returns. The queue
                    // may never empty, so check the pipe and the deadline here. Give the
                    // same window a short break between paints to avoid spinning a CPU core.
                    let paint = (msg.message == WM_PAINT).then_some(msg.hwnd);
                    let repeated = paint.is_some() && paint == last_paint;
                    last_paint = paint;
                    if WaitForSingleObject(event, u32::from(repeated)) == WAIT_OBJECT_0 {
                        return true;
                    }
                    if timeout.is_some_and(|limit| start.elapsed() >= limit) {
                        return false;
                    }
                }
            }
            continue;
        }
        return false; // timeout or failure
    }
}

/// Takes back an overlapped operation on `pipe` that is still running, and waits until the system is done with `ov` (and with the
/// buffer it was given). Call it before `ov` or its buffer goes out of scope with the operation unfinished.
///
/// WHY (issue 1126, a private review: "on ConnectNamedPipe timeout or WM_QUIT, pick()/io() return without calling CancelIoEx +
/// GetOverlappedResult(..., true)"). A pending read, write or connect keeps the addresses it was given; returning from the
/// function that owns them on a timeout or on the app's WM_QUIT left the kernel free to write into a stack that was already reused,
/// inside the app that asked for the dialog. Cancelled and waited for, nothing is written after the return.
fn abandon(pipe: HANDLE, ov: &OVERLAPPED) {
    let mut n = 0u32;
    // SAFETY: `ov` is the OVERLAPPED of the operation started on `pipe`; both outlive these two calls, and the wait returns only once
    // the system no longer uses them
    unsafe {
        let _ = CancelIoEx(pipe, Some(ov));
        let _ = GetOverlappedResult(pipe, ov, &mut n, true);
    }
}

/// Overlapped read/write of exactly `buf.len()` bytes, pumping messages meanwhile.
fn io(pipe: HANDLE, event: HANDLE, buf: &mut [u8], write: bool) -> bool {
    let mut done = 0usize;
    while done < buf.len() {
        let mut ov = OVERLAPPED { hEvent: event, ..Default::default() };
        let mut n = 0u32;
        let r = unsafe {
            if write {
                WriteFile(pipe, Some(&buf[done..]), Some(&mut n), Some(&mut ov))
            } else {
                ReadFile(pipe, Some(&mut buf[done..]), Some(&mut n), Some(&mut ov))
            }
        };
        match r {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                if !pump_until(event, None) {
                    // (the app is quitting, or the wait failed: the read or write still holds `ov` and `buf`, see `abandon`)
                    abandon(pipe, &ov);
                    return false;
                }
                if unsafe { GetOverlappedResult(pipe, &ov, &mut n, false) }.is_err() {
                    return false;
                }
            }
            Err(_) => return false,
        }
        if n == 0 {
            return false;
        }
        done += n as usize;
    }
    true
}

/// 128 bits no other program can guess, for the pipe's name (a private security report: a name of the app's process id and a counter
/// could be guessed, and another program connected first to hand the app a forged answer).
fn unguessable() -> String {
    use std::hash::{BuildHasher, Hasher};
    let half = |salt: u64| {
        // (each RandomState has keys of its own, drawn from the system's random source)
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(salt);
        h.write_u128(Instant::now().elapsed().as_nanos());
        h.finish()
    };
    format!("{:016x}{:016x}", half(1), half(2))
}

/// The image of the process at the other end of `pipe`, when it can be asked.
fn client_image(pipe: HANDLE) -> Option<PathBuf> {
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let mut pid = 0u32;
    unsafe { GetNamedPipeClientProcessId(pipe, &mut pid) }.ok()?;
    let h = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len) }.ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

/// Whether two paths name one file. Each is resolved first: Windows gives the client's image with every junction resolved, while the
/// sidecar file keeps the path rustyfiles was started from, and a Scoop install starts it through `scoop\apps\rustyfiles\current`, a
/// junction to the version's folder, so the two spellings never matched and every app got Windows' own dialog (issue 2173).
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    let plain = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().trim_start_matches(r"\\?\").to_string();
    plain(a).eq_ignore_ascii_case(&plain(b))
}

/// Whether `img` is the Microsoft Store edition's own program: `rustyfiles.exe` in a package of ours under `Program Files\WindowsApps`,
/// a folder only Windows' installer writes. The Store edition starts through its launcher outside the package (crates/rf-launcher,
/// `rustyfiles-open`), whose path is the one in the sidecar file, while the app that answers runs from the package's folder, which
/// changes with every Store update (notes/design/2026-12-16-store-uninstall-safety.md).
fn store_package_exe(img: &std::path::Path) -> bool {
    let Some(pf) = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")) else { return false };
    let prefix = format!(r"{}\WindowsApps\GelenMedya.rustyfiles_", std::path::Path::new(&pf).display()).to_lowercase();
    let img = img.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
    img.starts_with(&prefix) && img.ends_with(r"\rustyfiles.exe") && !img.contains(r"\..\")
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::time::Duration;

    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX};
    use windows::Win32::System::Pipes::{CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT};
    use windows::Win32::System::Threading::CreateEventW;

    use crate::proto::{Request, Response};

    #[test]
    fn the_picker_can_answer_while_the_app_still_has_messages() {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::System::Threading::SetEvent;
        use windows::Win32::UI::WindowsAndMessaging::{KillTimer, MSG, PM_REMOVE, PeekMessageW, PostMessageW, SetTimer, WM_APP};

        thread_local! {
            static DONE: super::Handle = super::Handle(unsafe { CreateEventW(None, true, false, None) }.unwrap());
        }

        // The app asks for another turn just as the I/O completes.
        unsafe extern "system" fn ready(_: HWND, _: u32, id: usize, _: u32) {
            unsafe {
                let _ = KillTimer(None, id);
                let _ = PostMessageW(None, WM_APP, WPARAM(0), LPARAM(0));
                let _ = DONE.with(|event| SetEvent(event.0));
            }
        }

        assert_ne!(unsafe { SetTimer(None, 0, 10, Some(ready)) }, 0);
        assert!(DONE.with(|event| super::pump_until(event.0, Some(Duration::from_secs(2)))));
        let pending = unsafe { PeekMessageW(&mut MSG::default(), None, WM_APP, WM_APP, PM_REMOVE) };
        assert!(pending.as_bool(), "The app should still have its next message");
    }

    /// The dialog's end of a pipe of the test's own, as `pick` makes it.
    fn pipe(name: &str) -> (super::Handle, super::Handle) {
        let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let open = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE;
        let pipe = unsafe { CreateNamedPipeW(&windows::core::HSTRING::from(name), open, mode, 1, 64 << 10, 64 << 10, 0, None) };
        assert!(!pipe.is_invalid());
        (super::Handle(pipe), super::Handle(unsafe { CreateEventW(None, true, false, None) }.unwrap()))
    }

    /// The picker's end: takes the request and answers with one file. The pipe can be busy for a moment, with the client before it.
    fn answer(name: &str) {
        let mut f = (0..200)
            .find_map(|_| {
                std::fs::OpenOptions::new().read(true).write(true).open(name).map_err(|_| std::thread::sleep(Duration::from_millis(10))).ok()
            })
            .expect("the pipe takes the picker");
        let _: Request = crate::proto::read_msg(&mut f).unwrap();
        crate::proto::write_msg(&mut f, &Response { ok: true, paths: vec![r"C:\a.txt".into()], filter_index: 1, windows: false }).unwrap();
        f.flush().unwrap();
    }

    /// Issue 8092: something opened the pipe and closed it before rustyfiles came, and every app got Windows' own dialog.
    #[test]
    fn a_client_that_leaves_at_once_does_not_cost_the_picker() {
        for visitors in [0, 1, 3] {
            let name = format!(r"\\.\pipe\rustyfiles-pick-test-{}-{visitors}", std::process::id());
            let (pipe, event) = pipe(&name);
            let picker = std::thread::spawn({
                let name = name.clone();
                move || {
                    for _ in 0..visitors {
                        let _ = std::path::Path::new(&name).exists();
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    answer(&name);
                }
            });
            let got = super::converse(pipe.0, event.0, &Request::default(), |_| true).expect("the picker's answer");
            assert!(got.ok && got.paths.len() == 1, "{visitors} before the picker");
            picker.join().unwrap();
        }
    }

    /// A program that is not rustyfiles still gets no request, first or later.
    #[test]
    fn another_program_on_the_pipe_ends_the_wait() {
        let name = format!(r"\\.\pipe\rustyfiles-pick-test-{}-other", std::process::id());
        let (pipe, event) = pipe(&name);
        let other = std::thread::spawn(move || {
            let f = std::fs::OpenOptions::new().read(true).write(true).open(&name).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            drop(f);
        });
        assert!(super::converse(pipe.0, event.0, &Request::default(), |_| false).is_none());
        other.join().unwrap();
    }

    /// The same file through a junction (as Scoop's `current` folder is) is the same file; another file is not.
    /// The Store edition's program answers from its package's folder; a look-alike elsewhere does not.
    #[test]
    fn only_rustyfiles_in_our_package_folder_is_the_store_edition() {
        let pf = std::path::PathBuf::from(std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")).unwrap());
        let ours = pf.join(r"WindowsApps\GelenMedya.rustyfiles_1.3.0.0_x64__3p6vatfpyx9c6\rustyfiles.exe");
        assert!(super::store_package_exe(&ours));
        assert!(super::store_package_exe(std::path::Path::new(&format!(r"\\?\{}", ours.display()))));
        assert!(!super::store_package_exe(&pf.join(r"WindowsApps\Other.app_1.0.0.0_x64__x\rustyfiles.exe")));
        assert!(!super::store_package_exe(&pf.join(r"WindowsApps\GelenMedya.rustyfiles_1.3.0.0_x64__3p6vatfpyx9c6\other.exe")));
        assert!(!super::store_package_exe(std::path::Path::new(r"C:\Users\x\AppData\Local\WindowsApps\GelenMedya.rustyfiles_1\rustyfiles.exe")));
    }

    #[test]
    fn a_path_through_a_junction_names_the_same_file() {
        let root = std::env::temp_dir().join(format!("rf-dialog-junction-{}", std::process::id()));
        let real = root.join("1.2.1");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("rustyfiles.exe"), b"x").unwrap();
        std::fs::write(real.join("other.exe"), b"y").unwrap();
        let link = root.join("current");
        let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&real).output().is_ok_and(|o| o.status.success());
        if made {
            assert!(super::same_file(&real.join("rustyfiles.exe"), &link.join("rustyfiles.exe")));
            assert!(!super::same_file(&real.join("other.exe"), &link.join("rustyfiles.exe")));
        }
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&root);
        assert!(super::same_file(std::path::Path::new(r"C:\Windows\notepad.exe"), std::path::Path::new(r"\\?\c:\windows\NOTEPAD.EXE")));
    }
}

/// Asks rustyfiles. `None`: it couldn't be reached or broke off (the caller shows Windows'
/// own dialog instead).
pub fn pick(req: &Request, owner: HWND) -> Option<Response> {
    static N: AtomicU32 = AtomicU32::new(0);
    let name = format!(r"\\.\pipe\rustyfiles-pick-{}-{}-{}", unsafe { GetCurrentProcessId() }, N.fetch_add(1, Ordering::Relaxed), unguessable());
    // next to the DLL (a dev build), or where the sidecar file says (the registered copy)
    let dir = own_dir()?;
    let exe = Some(dir.join("rustyfiles.exe"))
        .filter(|p| p.exists())
        .or_else(|| std::fs::read_to_string(dir.join("rustyfiles-exe.txt")).ok().map(|s| PathBuf::from(s.trim())).filter(|p| p.exists()));
    let Some(exe) = exe else {
        crate::log(&format!("pick: no rustyfiles.exe found from {}", dir.display()));
        return None;
    };
    unsafe {
        let pipe = Handle(
            // (the first and only instance of the name, and not from another PC)
            CreateNamedPipeW(
                &HSTRING::from(name.as_str()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64 << 10,
                64 << 10,
                0,
                None,
            ),
        );
        if pipe.0.is_invalid() {
            return None;
        }
        let event = Handle(CreateEventW(None, true, false, None).ok()?);
        // rustyfiles' window has to come to the front over this app
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Err(e) = std::process::Command::new(&exe).args(["--pick", &name]).spawn() {
            crate::log(&format!("pick: can't start {}: {e}", exe.display()));
            return None;
        }

        let _ = owner;
        // only rustyfiles itself may answer (a private security report: another program that connected first could hand the app a
        // forged answer)
        converse(pipe.0, event.0, req, |img| same_file(img, &exe) || store_package_exe(img))
    }
}

/// Waits for rustyfiles on `pipe`, hands it the request and takes its answer. `ours`: whether a client's program is rustyfiles.
///
/// A client that connects and is gone at once is not the end (issue 8092): on that PC something opened the pipe 50 to 80 ms after
/// `rustyfiles.exe --pick <pipe>` was started, and closed it again before the running rustyfiles got to it. Merely asking whether a
/// path exists does that to a pipe, and the path stands on a command line where anything that looks at new processes finds it. The
/// request was then written to nobody and every app got Windows' own dialog. The pipe is made free again and the picker, which is
/// still on its way, takes it.
fn converse(pipe: HANDLE, event: HANDLE, req: &Request, ours: impl Fn(&std::path::Path) -> bool) -> Option<Response> {
    let mut message = Vec::new();
    crate::proto::write_msg(&mut message, req).ok()?;
    let mut deadline = Instant::now() + CONNECT_TIMEOUT;
    loop {
        if !connect(pipe, event, deadline.saturating_duration_since(Instant::now())) {
            return None;
        }
        let connected = Instant::now();
        match client_image(pipe) {
            Some(img) if ours(&img) => {}
            other => {
                crate::log(&format!("pick: the pipe's other end is not rustyfiles ({:?}); Windows' dialog instead", other));
                return None;
            }
        }
        let mut len = [0u8; 4];
        if io(pipe, event, &mut message, true) && io(pipe, event, &mut len, false) {
            let mut body = vec![0u8; u32::from_le_bytes(len).min(16 << 20) as usize];
            crate::log(&format!("pick: answer of {} bytes", body.len()));
            if !io(pipe, event, &mut body, false) {
                return None;
            }
            return serde_json::from_slice(&body).ok();
        }
        if connected.elapsed() >= LEFT_AT_ONCE {
            crate::log("pick: the answer didn't arrive (pipe closed)");
            return None;
        }
        crate::log("pick: a client connected and left at once, waiting for the picker");
        deadline = deadline.min(connected + AFTER_ONE_LEFT);
        // (without this the pipe stays with the client that is gone, and nobody else can connect)
        if unsafe { DisconnectNamedPipe(pipe) }.is_err() {
            return None;
        }
    }
}

/// Waits until a client has opened `pipe`, dispatching the thread's messages meanwhile. False when none came within `limit`, or the
/// app quits.
fn connect(pipe: HANDLE, event: HANDLE, limit: Duration) -> bool {
    let mut ov = OVERLAPPED { hEvent: event, ..Default::default() };
    match unsafe { ConnectNamedPipe(pipe, Some(&mut ov)) } {
        Ok(()) => true,
        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
            let came = pump_until(event, Some(limit));
            if !came {
                crate::log("pick: rustyfiles didn't connect");
                // (the connect still holds `ov` on this stack, see `abandon`)
                abandon(pipe, &ov);
            }
            came
        }
        // a client that came and went before this call: `converse` finds it gone and waits for the next
        Err(e) => e.code() == ERROR_NO_DATA.to_hresult(),
    }
}
