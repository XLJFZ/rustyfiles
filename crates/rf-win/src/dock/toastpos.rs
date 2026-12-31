//! Windows' notification banners sit right above the dock, not a hand's width above it.
//!
//! WHY: Windows places its banner
//! (ShellExperienceHost's window of class `Windows.UI.Core.CoreWindow`, "New notification") above ITS taskbar, with a margin of its
//! own: measured on a real PC, the window's bottom edge stood 56 px above the work area's (the taskbar's place, which the dock
//! takes), so the banner floated 71 px over the dock. Windows has no setting for it.
//!
//! WHAT IS DONE. While the dock runs, a WinEvent hook hears a window of that class being shown or moved. A banner (no wider than
//! `MAX_W`, no taller than `MAX_H`, and not reaching the screen's top edge: the notification centre is as high as the screen, which
//! on a low screen is less than `MAX_H`) whose bottom edge is a little above the
//! work area's bottom (between 1 and `MAX_LIFT` px) is moved down to it with `SetWindowPos`, without size, order or activation
//! changes. Its window carries a transparent shadow margin, so the banner then stands about 15 px above the dock, as on Windows' own
//! taskbar. Tried by hand with a test banner: moved by 56 px, it stood just above the dock. Nothing is done while
//! the work area is the whole screen (the dock reserves no space: the banner would cover it).
//!
//! A BANNER THAT HANGS BELOW (an Adobe Creative Cloud banner whose top stood 9 px above the
//! dock's band and whose rest was under the dock and off the screen). The banner's window opens as a sliver
//! and grows downward to its height. Moved while it was a sliver, its bottom was put on the work area's bottom, and what it grew
//! by afterwards hung below: the rule only ever moved a banner DOWN. Now a window lower than `MIN_H` is left alone (it is still
//! opening), and a banner whose bottom is below the work area's while its top is above it is moved UP to stand on it.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether banners are moved at all. Off while the desktop runs without the Dock (`desktop_only`): there is no dock for a banner
/// to stand above, and Windows' own placement over its taskbar is left alone.
static ENABLED: AtomicBool = AtomicBool::new(true);

/// Takes the gate over (the host, at its start and whenever the settings change).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetMessageW, GetWindowLongW, GetWindowRect, MSG,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WS_CHILD, WS_EX_TOPMOST,
};

/// A banner is narrower and lower than this (physical px). The notification centre is higher on a high screen only: see
/// `reaches_the_top`.
const MAX_W: i32 = 700;
const MAX_H: i32 = 900;
/// How far above the work area's bottom a banner may stand and still be moved (Windows' own margin was 56 px at 100 %).
const MAX_LIFT: i32 = 160;
/// A banner's window is at least this high (the lowest measured was 152 px); lower, it is still opening.
const MIN_H: i32 = 48;

fn banner_size(win: RECT) -> bool {
    (1..=MAX_W).contains(&(win.right - win.left)) && (MIN_H..=MAX_H).contains(&(win.bottom - win.top))
}

/// How far a banner window at `win` is moved for a work area that ends at `work_bottom` on a screen that ends at `screen_bottom`:
/// down (more than 0) when it stands a little above the work area's bottom, up (less than 0) when it hangs below it; 0: it is left
/// alone (not a banner, still opening, already in place, or no reserved band to stand on).
pub fn lift_for(win: RECT, work_bottom: i32, screen_bottom: i32) -> i32 {
    if work_bottom >= screen_bottom || !banner_size(win) {
        return 0;
    }
    let gap = work_bottom - win.bottom;
    if (1..=MAX_LIFT).contains(&gap) || (gap < 0 && win.top < work_bottom) { gap } else { 0 }
}

/// Whether a window at `win` reaches the top edge of a screen that starts at `screen_top`. The notification centre does: its
/// window has the banner's own styles and is as high as the screen (measured on Windows 11: 2110,0 - 2560,1440 on a 1440 screen),
/// so on a screen no higher than `MAX_H` only this tells it from a banner, which opens at the screen's bottom. Moved up like a
/// banner, its top would leave the screen.
pub fn reaches_the_top(win: RECT, screen_top: i32) -> bool {
    win.top <= screen_top
}

fn is_core_window_utf16(units: &[u16]) -> bool {
    const CORE: &[u8] = b"Windows.UI.Core.CoreWindow";
    units.len() == CORE.len() && units.iter().zip(CORE).all(|(&a, &b)| a == u16::from(b))
}

fn is_core_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    is_core_window_utf16(&buf[..n])
}

/// Whether the window belongs to ShellExperienceHost (the banners' host; the class alone is shared by every Store app).
fn is_shell_experience(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    static KNOWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if pid != 0 && KNOWN.load(std::sync::atomic::Ordering::Relaxed) == pid {
        return true;
    }
    let yes = crate::tasklist::process_exe_path(pid).and_then(|p| p.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("ShellExperienceHost.exe"))).unwrap_or(false);
    if yes {
        KNOWN.store(pid, std::sync::atomic::Ordering::Relaxed);
    }
    yes
}

/// Whether a `ShellExperienceHost` `CoreWindow` has the window styles of a floating toast notification banner rather than an
/// interactive dialog such as Bluetooth / Add a device (`DevicesFlowUI`, issue 1911).
///
/// Toast banners are top-level (`!WS_CHILD`) topmost overlays (`WS_EX_TOPMOST`), independent of Windows display language.
/// Interactive modals like `DevicesFlowUI` (initially `WS_POPUP` with `WS_EX_NOREDIRECTIONBITMAP` only, then `WS_CHILD` inside
/// `ApplicationFrameWindow`) lack that flag and must not be repositioned away from their modal frame.
///
/// `WS_EX_NOACTIVATE` is not asked for (issue 4468): a banner measured on Windows 11 (build 26300) has `WS_EX_TOPMOST` and
/// `WS_EX_NOREDIRECTIONBITMAP` only, was passed over, and stayed on the screen's bottom edge, over the dock.
pub fn is_toast_styles(style: u32, ex_style: u32) -> bool {
    (style & WS_CHILD.0) == 0 && (ex_style & WS_EX_TOPMOST.0) != 0
}

/// The banner and notification centre are both shell overlays. Neither needs a Dock button, but only the banner may be moved.
pub(crate) fn is_shell_overlay(hwnd: HWND, ex_style: u32) -> bool {
    if (ex_style & WS_EX_TOPMOST.0) == 0 || !is_core_window(hwnd) {
        return false;
    }
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    is_toast_styles(style, ex_style) && is_shell_experience(hwnd)
}

/// Returns whether to move a banner by `dy`. While a full-screen app covers that monitor, the Dock is hidden there and calling
/// `SetWindowPos` on a topmost overlay can break exclusive full screen or DirectFlip (issue 3850).
pub fn should_move_banner(dy: i32, fullscreen: bool) -> bool {
    dy != 0 && !fullscreen
}

fn place(hwnd: HWND) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    if !is_shell_overlay(hwnd, ex_style) {
        return;
    }
    let mut win = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut win) }.is_err() {
        return;
    }
    let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(mon, &mut info) }.as_bool() {
        return;
    }
    if reaches_the_top(win, info.rcMonitor.top) {
        return;
    }
    // Windows can show a banner without reporting a change to the notification folder, even when the banner needs no move.
    if banner_size(win) {
        crate::toasts::hint::banner_shown();
    }
    let dy = lift_for(win, info.rcWork.bottom, info.rcMonitor.bottom);
    if dy != 0 {
        let m = info.rcMonitor;
        let monitor = super::layout::Rect::new(m.left, m.top, m.right, m.bottom);
        if !should_move_banner(dy, super::fullscreen::on_monitor(monitor)) {
            return;
        }
        // (its own move comes back as a location change, which then finds it in place)
        let _ = unsafe { SetWindowPos(hwnd, None, win.left, win.top + dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        log::debug!("dock: Windows' notification banner moved {} px {}, to stand above the dock", dy.abs(), if dy > 0 { "down" } else { "up" });
    }
}

unsafe extern "system" fn on_event(_h: HWINEVENTHOOK, _event: u32, hwnd: HWND, id_object: i32, id_child: i32, _thread: u32, _time: u32) {
    // whole windows only (the caret and the pointer move all the time)
    if id_object == 0 && id_child == 0 && !hwnd.is_invalid() {
        place(hwnd);
    }
}

/// Starts keeping Windows' banners above the dock, for the life of the process (once; later calls do nothing).
pub fn start() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let spawned = std::thread::Builder::new().name("rf-dock-toasts".into()).spawn(|| unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let a = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_event), 0, 0, flags);
        let b = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_event), 0, 0, flags);
        if a.is_invalid() && b.is_invalid() {
            log::warn!("dock: cannot watch Windows' notification banners");
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    if let Err(e) = spawned {
        log::warn!("dock: cannot watch Windows' notification banners: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, rr: i32, b: i32) -> RECT {
        RECT { left: l, top: t, right: rr, bottom: b }
    }

    #[test]
    fn a_banner_above_the_reserved_band_comes_down_to_it() {
        // measured on a real PC: the banner's window 2164,1184 - 2560,1336, the work area ending at 1392 on a 1440 screen
        assert_eq!(lift_for(r(2164, 1184, 2560, 1336), 1392, 1440), 56);
        assert_eq!(lift_for(r(2164, 1240, 2560, 1392), 1392, 1440), 0, "already in place: its own move is not moved again");
        assert_eq!(lift_for(r(2164, 1184, 2560, 1336), 1440, 1440), 0, "no reserved band: the banner would cover the dock");
        assert_eq!(lift_for(r(1900, 300, 2560, 1380), 1392, 1440), 0, "the notification centre is no banner");
        assert_eq!(lift_for(r(2164, 600, 2560, 900), 1392, 1440), 0, "far above: not a banner Windows put there");
    }

    /// A real banner: the banner's top 9 px above the dock's band, the rest under the dock and off the screen.
    #[test]
    fn a_banner_that_hangs_below_the_work_area_comes_up_to_it() {
        // its window while it opens: a sliver, which is not moved (moving it is what left the grown banner hanging)
        assert_eq!(lift_for(r(2164, 1327, 2560, 1336), 1392, 1440), 0, "9 px high: still opening");
        // grown downward from where the sliver had been put: 250 px from 1383
        assert_eq!(lift_for(r(2164, 1383, 2560, 1633), 1392, 1440), -241, "back up, to stand on the work area's bottom");
        assert_eq!(lift_for(r(2164, 1142, 2560, 1392), 1392, 1440), 0, "and then it is in place");
        assert_eq!(lift_for(r(2164, 1300, 2560, 1420), 1392, 1440), -28, "hanging into the dock's band only");
        assert_eq!(lift_for(r(2164, 1400, 2560, 1500), 1392, 1440), 0, "wholly in the band and below: nothing Windows shows as a banner");
        assert_eq!(lift_for(r(2164, 1383, 2560, 1633), 1440, 1440), 0, "no reserved band: left alone, as before");
    }

    /// A banner on Windows 11 (build 26300) with no taskbar of Windows' own: it opens upward from the screen's bottom edge, over
    /// the dock (issue 4468).
    #[test]
    fn a_banner_on_the_screens_bottom_edge_comes_up_above_the_dock() {
        // measured on a real PC: the work area ending at 1356 on a 1440 screen, the banner's window 495 px wide
        assert_eq!(lift_for(r(2065, 1440, 2560, 1440), 1356, 1440), 0, "no banner showing: the window waits with no height");
        assert_eq!(lift_for(r(2065, 1387, 2560, 1440), 1356, 1440), 0, "still opening, and wholly in the dock's band");
        assert_eq!(lift_for(r(2065, 1227, 2560, 1440), 1356, 1440), -84, "open: up by the band's height");
        assert_eq!(lift_for(r(2065, 1143, 2560, 1356), 1356, 1440), 0, "and then it is in place");
    }

    /// The notification centre has the banner's styles and is as high as its screen: on a low screen its size is a banner's.
    #[test]
    fn a_window_that_reaches_the_screens_top_is_the_notification_centre_and_no_banner() {
        // measured on Windows 11, a 1440 screen: the centre, and the banner open on the screen's bottom edge
        assert!(reaches_the_top(r(2110, 0, 2560, 1440), 0));
        assert!(!reaches_the_top(r(2065, 1227, 2560, 1440), 0));
        // 1366x768 with a 48 px band: the centre's size alone would have it moved up, its top off the screen
        assert_eq!(lift_for(r(916, 0, 1366, 768), 720, 768), -48, "by its size it is a banner");
        assert!(reaches_the_top(r(916, 0, 1366, 768), 0), "its top edge is what tells it apart");
        // and a banner on that screen still moves
        assert!(!reaches_the_top(r(970, 616, 1366, 768), 0));
        assert_eq!(lift_for(r(970, 616, 1366, 768), 720, 768), -48);
        // a screen above the primary one starts above 0
        assert!(reaches_the_top(r(916, -768, 1366, 0), -768));
        assert!(!reaches_the_top(r(970, -152, 1366, 0), -768));
    }

    #[test]
    fn only_topmost_top_level_core_windows_are_treated_as_toasts() {
        // Measured live on Windows 10 for ShellExperienceHost's DevicesFlowUI ("Add Bluetooth or other device", issue 1911):
        // initially WS_POPUP with WS_EX_NOREDIRECTIONBITMAP only, then WS_CHILD inside ApplicationFrameWindow.
        assert!(!is_toast_styles(0x9400_0000, 0x0020_0000), "unparented DevicesFlowUI modal must be ignored");
        assert!(!is_toast_styles(0x5400_0000, 0x0028_0000), "parented DevicesFlowUI child CoreWindow must be ignored");
        assert!(!is_toast_styles(0x9400_0000 | WS_CHILD.0, 0x0820_0088), "child windows must be ignored");
        // Floating Windows toast banner: top-level WS_POPUP + WS_EX_NOACTIVATE | WS_EX_TOPMOST (plus WS_EX_TOOLWINDOW / NOREDIRECTIONBITMAP).
        assert!(is_toast_styles(0x9400_0000, 0x0820_0088));
        // The same banner measured live on Windows 11 (build 26300, issue 4468): WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, without
        // WS_EX_NOACTIVATE.
        assert!(is_toast_styles(0x9400_0000, 0x0020_0008));

        let core: Vec<u16> = "Windows.UI.Core.CoreWindow".encode_utf16().collect();
        let other: Vec<u16> = "Windows.UI.Core.CoreWindowX".encode_utf16().collect();
        assert!(is_core_window_utf16(&core));
        assert!(!is_core_window_utf16(&other));
        assert!(!is_core_window_utf16(&core[..10]));
    }

    #[test]
    fn banners_are_not_moved_over_a_fullscreen_app() {
        assert!(!should_move_banner(56, true), "a banner needing a downward move stays put over a full-screen app");
        assert!(!should_move_banner(-84, true), "a banner needing an upward move stays put over a full-screen app");
        assert!(!should_move_banner(0, true), "zero lift never moves a banner");
        assert!(!should_move_banner(0, false), "zero lift never moves a banner when no full-screen app runs");
        assert!(should_move_banner(56, false), "a banner still moves down when no full-screen app covers its monitor");
        assert!(should_move_banner(-84, false), "a banner still moves up when no full-screen app covers its monitor");
    }
}
