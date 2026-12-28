//! Another program's window shown inside DirectLook: it is started hidden, loses its frame, and from then on lies over a part of
//! DirectLook's window and goes where that goes (the 3D models' viewer, F3D).
//!
//! WHY IT IS NEITHER A CHILD NOR OWNED. Windows ties the input of two threads together when one's window belongs to the other's: a
//! click in the guest would take the keyboard from DirectLook, so Space and Esc would no longer close it, and a guest that hangs would
//! hang the file manager. So it is a window of its own that never takes the activation, and a thread here keeps it in its place, right
//! above DirectLook and under everything that lies over it.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

/// How often the guest is put where it belongs.
const FOLLOW: Duration = Duration::from_millis(12);
/// A program that has not shown a window by then never will.
const OPENS_WITHIN: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Shared {
    /// Where in the host's client area (pixels: left, top, width, height).
    area: Mutex<Option<[i32; 4]>>,
    stop: AtomicBool,
    shown: AtomicBool,
    ended: AtomicBool,
}

/// The guest; the program ends when this is let go.
pub struct Guest(Arc<Shared>);

impl Guest {
    /// Starts `exe` over the window `host`. `class`: the class of the window to take, as a program can have hidden ones too.
    pub fn open(host: isize, exe: &Path, args: &[std::ffi::OsString], class: &'static str) -> Guest {
        let shared = Arc::new(Shared::default());
        let (mine, mut command) = (shared.clone(), hidden(exe));
        command.args(args);
        let started = std::thread::Builder::new().name("rf-look-guest".into()).spawn(move || {
            if let Err(e) = run(host, command, class, &mine) {
                log::info!("look guest: {e}");
            }
            mine.shown.store(false, Ordering::Relaxed);
            mine.ended.store(true, Ordering::Relaxed);
        });
        if started.is_err() {
            shared.ended.store(true, Ordering::Relaxed);
        }
        Guest(shared)
    }

    pub fn set_area(&self, area: [i32; 4]) {
        *self.0.area.lock().unwrap_or_else(|e| e.into_inner()) = Some(area);
    }

    pub fn is_shown(&self) -> bool {
        self.0.shown.load(Ordering::Relaxed)
    }

    /// The program ended by itself or could not be started.
    pub fn has_ended(&self) -> bool {
        self.0.ended.load(Ordering::Relaxed)
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

fn hidden(exe: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = Command::new(exe);
    // (hidden: it is seen for the first time in its place, and takes no activation when it starts)
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).show_window(SW_HIDE.0 as u16);
    // (F3D keeps one processor core busy for as long as it is open, even with nothing moving: it gives way to everything else)
    c.creation_flags(windows::Win32::System::Threading::BELOW_NORMAL_PRIORITY_CLASS.0);
    c
}

/// Ends the program with whatever ends the thread.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(host: isize, mut command: Command, class: &str, shared: &Shared) -> std::io::Result<()> {
    let mut child = Running(command.spawn()?);
    // (it ends with the file manager too, however that ends)
    let _job = crate::helper::private_job(&child.0);
    let host = HWND(host as *mut _);
    let mut until = Instant::now() + OPENS_WITHIN;
    let mut guest: Option<HWND> = None;
    while !shared.stop.load(Ordering::Relaxed) && child.0.try_wait()?.is_none() && unsafe { IsWindow(Some(host)) }.as_bool() {
        // (a program can try its graphics in a first window and make another one for the file: the one held can go away)
        if guest.is_some_and(|w| !unsafe { IsWindow(Some(w)) }.as_bool()) {
            guest = None;
            until = Instant::now() + OPENS_WITHIN;
        }
        if guest.is_none() {
            guest = window_of(child.0.id(), class).filter(|w| answers(*w));
            if guest.is_none() && Instant::now() > until {
                break;
            }
        }
        let area = *shared.area.lock().unwrap_or_else(|e| e.into_inner());
        let shown = guest.zip(area).is_some_and(|(guest, area)| follow(host, guest, area));
        shared.shown.store(shown, Ordering::Relaxed);
        std::thread::sleep(FOLLOW);
    }
    Ok(())
}

/// The window of the process `pid` with the class `class`.
fn window_of(pid: u32, class: &str) -> Option<HWND> {
    struct Search<'a> {
        pid: u32,
        class: &'a str,
        found: Option<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, search: LPARAM) -> BOOL {
        // SAFETY: the pointer is the `Search` below, which outlives the call of EnumWindows.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let mut pid = 0;
        let mut name = [0u16; 128];
        let n = unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            GetClassNameW(hwnd, &mut name)
        };
        if pid == search.pid && String::from_utf16_lossy(&name[..n.max(0) as usize]) == search.class {
            search.found = Some(hwnd);
        }
        search.found.is_none().into()
    }
    let mut search = Search { pid, class, found: None };
    // (an enumeration stopped early is reported as an error)
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut search as *mut _ as isize)) };
    search.found
}

/// Whether the window takes messages: not while its file is still being read.
fn answers(hwnd: HWND) -> bool {
    unsafe { SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 50, None).0 != 0 }
}

/// Takes the window's frame, its taskbar button and its activation, where it has them (again).
fn bare(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == 0 && ex & WS_EX_NOACTIVATE.0 != 0 {
            return;
        }
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_CLIPSIBLINGS | WS_CLIPCHILDREN).0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 as isize);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS);
    }
}

/// Puts the guest over `area` of the host, right above it. Whether it can be seen.
fn follow(host: HWND, guest: HWND, area: [i32; 4]) -> bool {
    unsafe {
        if IsIconic(host).as_bool() || !IsWindowVisible(host).as_bool() {
            let _ = ShowWindowAsync(guest, SW_HIDE);
            return false;
        }
        bare(guest);
        let mut origin = POINT::default();
        let _ = ClientToScreen(host, &mut origin);
        let [left, top, width, height] = [origin.x + area[0], origin.y + area[1], area[2].max(1), area[3].max(1)];
        let mut now = RECT::default();
        let _ = GetWindowRect(guest, &mut now);
        let placed = [now.left, now.top, now.right - now.left, now.bottom - now.top] == [left, top, width, height];
        let above = GetWindow(host, GW_HWNDPREV).ok().filter(|w| !w.0.is_null());
        let in_order = above == Some(guest);
        if placed && in_order && IsWindowVisible(guest).as_bool() {
            return true;
        }
        let mut flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS;
        if in_order {
            flags |= SWP_NOZORDER;
        }
        let topmost = |w: HWND| GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        let put = |behind: HWND| {
            let _ = SetWindowPos(guest, Some(behind), left, top, width, height, flags);
        };
        match above {
            _ if in_order => put(HWND_TOP),
            Some(w) if topmost(host) || !topmost(w) => put(w),
            _ if topmost(host) => put(HWND_TOPMOST),
            // The host is the first of the ordinary windows. Behind the topmost one above it the guest would become topmost itself, and
            // "to the top" does nothing for a program without the foreground: in and out of the topmost ones (see `raise_without_focus`).
            _ => {
                put(HWND_TOPMOST);
                put(HWND_NOTOPMOST);
            }
        }
        true
    }
}
