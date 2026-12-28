//! Which windows are asking for attention: the dock puts a dot on their app's icon until they are switched to.
//!
//! WHY (on the rustyfiles Discord: "it's hard to see when I get a notification. I'd love it if (1) or a dot could appear over the
//! application itself, so if I get a DM from discord I can see it"). A program that wants the user (Discord on a direct message, a
//! chat, a finished download) calls `FlashWindowEx`, and Windows' taskbar lights the program's button until the window is used. The
//! dock did not hear it.
//!
//! HOW. Windows tells every window registered with `RegisterShellHookWindow` (the message `RegisterWindowMessage("SHELLHOOK")`) about
//! it: `wParam = HSHELL_FLASH` with the window in `lParam`, and `HSHELL_WINDOWACTIVATED` / `HSHELL_RUDEAPPACTIVATED` when a window
//! comes to the front, `HSHELL_WINDOWDESTROYED` when it is gone. This works beside Explorer (it is told the same; nothing is taken from
//! it). A hidden window on a thread of its own listens for the life of the process and keeps the set of windows that flashed and have
//! not been brought forward since.
//!
//! THE TASKBAR THE DOCK HIDES. While Explorer's taskbar is hidden (`shell_hide_taskbar`), the place Windows would fly a minimized
//! window to is the button's, which is not on screen. For that time this hook answers `HSHELL_GETMINRECT` itself ([`set_min_flight`]):
//! with the window's own icon in the dock (issue 6635: an app that is not pinned flew to the far left of the dock), or, with the
//! flight turned off in the settings, with TRUE and an empty 16-bit rectangle (`[0; 4]`): an empty rectangle makes Windows drop the
//! flight so the window fades, on every monitor (including monitors at negative coordinates). It is not done while another shell owns
//! the shell window, and it is put back when Explorer's taskbar returns.
//!
//! NOT HEARD: the number badge Discord sets on its taskbar button (`ITaskbarList3::SetOverlayIcon`) goes to Explorer's taskbar alone.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::shellhost::appcmd::{Shell, shell_now};

const HSHELL_WINDOWDESTROYED: usize = 2;
const HSHELL_WINDOWACTIVATED: usize = 4;
const HSHELL_GETMINRECT: usize = 5;
/// A window's title or icon changed.
const HSHELL_REDRAW: usize = 6;
const HSHELL_RUDEAPPACTIVATED: usize = 0x8004;
const HSHELL_FLASH: usize = 0x8006;

/// How long a request holds an auto-hidden dock up: as long as the icon's bounce goes on (`ATTENTION_MS` in rf-app's `dock/feedback.rs`).
/// The dot stays after that.
const RAISE_FOR: Duration = Duration::from_secs(10);

/// When a window asked for attention.
pub struct Asked {
    /// The start of the request the dock is raised for.
    since: Instant,
    /// Its latest flash. One request is many flashes, and some programs never stop flashing.
    last: Instant,
}

static WANTING: Mutex<Option<HashMap<isize, Asked>>> = Mutex::new(None);
static STARTED: OnceLock<()> = OnceLock::new();
static NOTIFY: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
/// Where a minimized window flies to beside Explorer (see [`set_min_flight`]), a [`MinFlight`] as a number.
static MIN_FLIGHT: AtomicU8 = AtomicU8::new(MinFlight::Explorers as u8);

/// Who says where a minimized window flies to, beside Explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MinFlight {
    /// Explorer: its taskbar is on screen.
    Explorers,
    /// Nowhere: the window fades.
    Dropped,
    /// Its icon in the dock (`shellhook::set_min_targets`); Explorer's answer for a window the dock does not show.
    ToIcon,
}

/// `hidden`: the dock hides Explorer's taskbar. `flight`: `Settings::dock_minimize_flight`. Pure.
pub fn min_flight(hidden: bool, flight: bool) -> MinFlight {
    match (hidden, flight) {
        (false, _) => MinFlight::Explorers,
        (true, false) => MinFlight::Dropped,
        (true, true) => MinFlight::ToIcon,
    }
}

/// The user wants none of this shown ([`set_ignored`]).
static IGNORED: AtomicBool = AtomicBool::new(false);

/// `Settings::dock_ignore_attention` (issue 4937): no dot, no bounce, and an auto-hidden dock stays away. Those that are there go.
pub fn set_ignored(on: bool) {
    if IGNORED.swap(on, Ordering::Relaxed) == on || !on {
        return;
    }
    let had_some = WANTING.lock().unwrap_or_else(|e| e.into_inner()).take().is_some_and(|s| !s.is_empty());
    if had_some && let Some(f) = NOTIFY.get() {
        f();
    }
}

/// Whether a flash counts. `windows` is Windows' own "Show flashing on taskbar apps" (Settings › Personalization › Taskbar):
/// `TaskbarFlashing`, 0 when it is off, missing where it was never touched and on Windows 10. WHY it is asked: Windows tells a
/// shell hook about the flash all the same, and its own taskbar leaves the button dark; the dock showed its dot (issue 4937).
fn flash_counts(ignored: bool, windows: Option<u32>) -> bool {
    !ignored && windows != Some(0)
}

/// [`flash_counts`] now. The registry is read at each flash: a few a second at most, on the listener's own thread, and a change in
/// Windows' settings holds from the next one.
fn counts_now() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;
    let (mut value, mut len) = (0u32, 4u32);
    // SAFETY: a plain read of one number into `value`, whose size is given
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            w!("TaskbarFlashing"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut len),
        )
    };
    flash_counts(IGNORED.load(Ordering::Relaxed), read.is_ok().then_some(value))
}

/// What one shell message does to the set of windows that want attention; `true` when the set changed. `foreground` is the window in
/// front when the message came: a window that flashes while it is in front is already seen. A flash after a pause of [`RAISE_FOR`] is a
/// new request (the next message in a chat still unread) and raises the dock again; one within it only goes on with the last.
pub fn apply(set: &mut HashMap<isize, Asked>, code: usize, hwnd: isize, foreground: isize, now: Instant) -> bool {
    match code {
        HSHELL_FLASH if hwnd != 0 && hwnd != foreground => {
            let new = !set.contains_key(&hwnd);
            let asked = set.entry(hwnd).or_insert(Asked { since: now, last: now });
            if now.duration_since(asked.last) >= RAISE_FOR {
                asked.since = now;
            }
            asked.last = now;
            new
        }
        HSHELL_WINDOWACTIVATED | HSHELL_RUDEAPPACTIVATED | HSHELL_WINDOWDESTROYED => set.remove(&hwnd).is_some(),
        _ => false,
    }
}

/// Does window `hwnd` want attention?
pub fn wants(hwnd: isize) -> bool {
    WANTING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.contains_key(&hwnd))
}

/// Does any still-live background window hold an auto-hidden dock up, having asked for attention in the last [`RAISE_FOR`]?
/// Prunes destroyed windows and the current foreground window so a missed shell-hook message
/// cannot keep an auto-hidden dock pinned up.
///
/// Only a window the user can see raises the dock: one that flashed and was then hidden (a chat app closed to its tray icon
/// after a message) or cloaked (moved to another virtual desktop, a suspended app) keeps its dot but does not hold the dock up,
/// as Windows' taskbar shows no button for it (issues 4809 and 4796: the auto-hidden dock stayed up with the pointer away).
/// And only for a while: a chat left unread in the back kept the dock up until it was opened.
pub fn any_wanting() -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, IsWindowVisible};
    let mut guard = WANTING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(set) = guard.as_mut() else { return false };
    if set.is_empty() {
        return false;
    }
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    set.retain(|&h, _| h != front && unsafe { IsWindow(Some(HWND(h as *mut _))) }.as_bool());
    set.iter().any(|(&h, asked)| {
        let hwnd = HWND(h as *mut _);
        let mut cloaked: u32 = 0;
        // SAFETY: plain reads of a window that may be gone already (then they fail and the window does not count)
        let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        let is_cloaked = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4) }.is_ok() && cloaked != 0;
        raises_dock(visible, is_cloaked, asked.since.elapsed())
    })
}

/// Whether a window that wants attention holds an auto-hidden dock up: only while the user could see it, and not for longer than
/// [`RAISE_FOR`] ([`any_wanting`]).
fn raises_dock(visible: bool, cloaked: bool, asked_for: Duration) -> bool {
    visible && !cloaked && asked_for < RAISE_FOR
}

/// Says how this hook answers `HSHELL_GETMINRECT` from now on.
pub fn set_min_flight(how: MinFlight) {
    MIN_FLIGHT.store(how as u8, Ordering::Relaxed);
}

/// Starts listening (once per process; later calls do nothing). `changed` is called on the listener's thread whenever a window starts
/// or stops wanting attention.
pub fn start(changed: impl Fn() + Send + Sync + 'static) {
    if STARTED.set(()).is_err() {
        return;
    }
    let _ = NOTIFY.set(Box::new(changed));
    if let Err(e) = std::thread::Builder::new().name("rf-dock-attention".into()).spawn(run) {
        log::warn!("dock: cannot listen for windows that ask for attention: {e}");
    }
}

fn message_id() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe { windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(windows::core::w!("SHELLHOOK")) })
}

fn run() {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, MSG, RegisterClassExW, RegisterShellHookWindow, TranslateMessage, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::w;
    let _ = message_id();
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let class = w!("RustyfilesDockAttention");
        let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassExW(&wc);
        let hwnd = match CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None) {
            Ok(h) => h,
            Err(e) => {
                log::warn!("dock: the attention window: {e}");
                return;
            }
        };
        if !RegisterShellHookWindow(hwnd).as_bool() {
            log::warn!("dock: RegisterShellHookWindow failed; no dots for windows that ask for attention");
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: windows::Win32::Foundation::HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, GetForegroundWindow};
    if msg != message_id() {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    let flight = MIN_FLIGHT.load(Ordering::Relaxed);
    if wp.0 == HSHELL_GETMINRECT && flight == MinFlight::ToIcon as u8 && shell_now() == Shell::Explorer {
        // SAFETY: Windows passes the buffer this message is defined with.
        return LRESULT(isize::from(unsafe { crate::shellhost::shellhook::answer_min_rect(lp.0) }));
    }
    if wp.0 == HSHELL_GETMINRECT && flight == MinFlight::Dropped as u8 && shell_now() == Shell::Explorer {
        // Explorer's taskbar is hidden: the rectangle Windows would use is the hidden button's place. Writing an empty
        // 16-bit rectangle (`SMALL_RECT`, not a 32-bit `RECT` — see `shellhook::ShellHookMinRect`) and returning TRUE
        // makes Windows drop the flight cleanly on every monitor instead of flying to the hidden button or, at negative X
        // coordinates, to the top edge of the screen.
        unsafe {
            crate::shellhost::shellhook::write_min_rect(lp.0, [0; 4]);
        }
        return LRESULT(1);
    }
    if wp.0 == HSHELL_REDRAW {
        super::iconwatch::redrawn(lp.0);
        return LRESULT(0);
    }
    if wp.0 == HSHELL_WINDOWDESTROYED {
        super::iconwatch::destroyed(lp.0);
    }
    if wp.0 == HSHELL_FLASH && !counts_now() {
        return LRESULT(0);
    }
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    let changed = {
        let mut guard = WANTING.lock().unwrap_or_else(|e| e.into_inner());
        apply(guard.get_or_insert_with(HashMap::new), wp.0, lp.0, front, Instant::now())
    };
    if changed {
        if wp.0 == HSHELL_FLASH {
            log::debug!("dock: window {:#x} asks for attention", lp.0);
        }
        if let Some(f) = NOTIFY.get() {
            f();
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue 6635: beside Explorer with its taskbar hidden, a window flies to its icon in the dock.
    #[test]
    fn explorer_says_where_a_window_flies_only_while_its_taskbar_is_there() {
        assert_eq!(min_flight(false, true), MinFlight::Explorers);
        assert_eq!(min_flight(false, false), MinFlight::Explorers);
        assert_eq!(min_flight(true, true), MinFlight::ToIcon);
        assert_eq!(min_flight(true, false), MinFlight::Dropped);
    }

    /// Issue 4937: neither the user's own switch nor Windows' setting lets a flash through to the dock.
    #[test]
    fn a_flash_counts_unless_windows_or_the_user_turned_flashing_off() {
        assert!(flash_counts(false, None), "never touched, or Windows 10");
        assert!(flash_counts(false, Some(1)));
        assert!(!flash_counts(false, Some(0)), "Windows' own switch is off");
        assert!(!flash_counts(true, None) && !flash_counts(true, Some(1)));
    }

    /// Issues 4809 and 4796: a window that flashed and then went to its tray icon, or to another desktop, kept an auto-hidden dock
    /// up for good. Only a window the user can see holds it up.
    #[test]
    fn only_a_window_the_user_can_see_holds_the_dock_up() {
        assert!(raises_dock(true, false, Duration::ZERO));
        assert!(!raises_dock(false, false, Duration::ZERO), "hidden to its tray icon");
        assert!(!raises_dock(true, true, Duration::ZERO), "cloaked: another virtual desktop, a suspended app");
    }

    /// A chat that flashed and was left unread kept an auto-hidden dock up until it was opened.
    #[test]
    fn a_request_raises_the_dock_for_a_while_and_the_next_one_raises_it_again() {
        assert!(raises_dock(true, false, RAISE_FOR - Duration::from_millis(1)));
        assert!(!raises_dock(true, false, RAISE_FOR));

        let t = Instant::now();
        let mut s = HashMap::new();
        for sec in 0..30 {
            apply(&mut s, HSHELL_FLASH, 10, 99, t + Duration::from_secs(sec));
        }
        assert_eq!(s[&10].since, t, "a window that never stops flashing is one request");
        let later = t + Duration::from_secs(29) + RAISE_FOR;
        assert!(!apply(&mut s, HSHELL_FLASH, 10, 99, later), "the dot was there already");
        assert_eq!(s[&10].since, later, "a flash after a pause is a new request");
    }

    #[test]
    fn a_window_wants_attention_from_its_flash_until_it_comes_to_the_front_or_goes() {
        let t = Instant::now();
        let mut s = HashMap::new();
        assert!(apply(&mut s, HSHELL_FLASH, 10, 99, t), "a window in the back flashes");
        assert!(!apply(&mut s, HSHELL_FLASH, 10, 99, t), "it flashes again: nothing new");
        assert!(!apply(&mut s, HSHELL_FLASH, 20, 20, t), "one that flashes while in front is already seen");
        assert!(!apply(&mut s, 6, 10, 99, t), "a plain redraw changes nothing");
        assert!(s.contains_key(&10) && !s.contains_key(&20));
        assert!(!apply(&mut s, HSHELL_WINDOWACTIVATED, 30, 30, t), "another window to the front");
        assert!(apply(&mut s, HSHELL_RUDEAPPACTIVATED, 10, 10, t), "the user switched to it");
        assert!(s.is_empty());
        apply(&mut s, HSHELL_FLASH, 11, 99, t);
        assert!(apply(&mut s, HSHELL_WINDOWDESTROYED, 11, 99, t), "a closed window wants nothing");
        assert!(!apply(&mut s, HSHELL_FLASH, 0, 99, t), "no window, no dot");
    }
}
