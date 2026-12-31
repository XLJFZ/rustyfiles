//! Fitting the maximized windows of a monitor to a work area that was set without the change broadcast.
//!
//! While the host keeps Explorer's taskbar hidden it sets the monitor's work area WITHOUT `SPIF_SENDCHANGE` (with the broadcast
//! Explorer takes the rectangle back within 290 ms: `rf_shellguard::win::workarea::hold_work_area` has the measurement). The
//! price, also measured: without the broadcast the system leaves maximized windows at their old size. So the host moves them: each
//! edge keeps its overhang (`rf_shellguard::tbmodel::refit_maximized`, pure and tested).
//!
//! This is the host's work and lives in the host's crate. The guard crate (`rf-shellguard`) changes one kind of window in one place
//! only, Explorer's taskbar, and its sources are scanned for that (`tests/tb_static.rs`): the fitting stood there for a day and
//! that scan failed in CI, rightly.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, IsZoomed, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowPos,
};
use windows::core::BOOL;

struct Fit {
    from: [i32; 4],
    to: [i32; 4],
    monitor: HMONITOR,
    monitor_rect: [i32; 4],
    own: u32,
}

/// Asks every visible maximized window of the monitor that holds `to` (not this process's own) to take the place it has in the work
/// area `to`, given that the monitor's work area was `from`. Queued (a program that hangs does not hold the caller); a window of a
/// higher integrity level refuses and stays as it is. Call it on a per-monitor DPI aware thread: the rectangles are physical pixels.
pub fn maximized_windows(from: [i32; 4], to: [i32; 4]) {
    let [left, top, right, bottom] = to;
    let mut fit = Fit { from, to, monitor: HMONITOR::default(), monitor_rect: [0; 4], own: std::process::id() };
    // SAFETY: plain queries; `fit` outlives EnumWindows, which calls back on this thread.
    unsafe {
        fit.monitor = MonitorFromRect(&RECT { left, top, right, bottom }, MONITOR_DEFAULTTONULL);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if fit.monitor.is_invalid() || !GetMonitorInfoW(fit.monitor, &mut mi).as_bool() {
            return;
        }
        fit.monitor_rect = [mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom];
        let _ = EnumWindows(Some(each), LPARAM(&mut fit as *mut Fit as isize));
    }
}

unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the address of the `Fit` on the caller's stack, alive during EnumWindows; the calls read, and the one
    // SetWindowPos is queued to the window's own thread.
    unsafe {
        let fit = &*(lparam.0 as *const Fit);
        if !IsWindowVisible(hwnd).as_bool() || !IsZoomed(hwnd).as_bool() || MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) != fit.monitor {
            return true.into();
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut r = RECT::default();
        if pid == fit.own || GetWindowRect(hwnd, &mut r).is_err() {
            return true.into();
        }
        let win = [r.left, r.top, r.right, r.bottom];
        let target = if win == fit.monitor_rect {
            // Some ordinary maximized apps open exactly at monitor size after the band is lost.
            // The native sizing frame distinguishes them from borderless full-screen apps.
            let ordinary = crate::dock::fullscreen::window_info(hwnd).is_some_and(|w| w.maximized_frame && !w.shell && !w.own);
            (ordinary && win != fit.to).then_some(fit.to)
        } else {
            rf_shellguard::tbmodel::refit_maximized(win, fit.monitor_rect, fit.from, fit.to)
        };
        if let Some([l, t, rr, b]) = target {
            let _ = SetWindowPos(HWND(hwnd.0 as *mut c_void), None, l, t, rr - l, b - t, SWP_ASYNCWINDOWPOS | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE);
        }
        true.into()
    }
}

/// The windows [`fit_once`] has moved, the newest last, and whether each was in front then: moved once behind and once in front at
/// most, so a program that insists on its place is left alone.
static MOVED: std::sync::Mutex<Vec<(isize, bool)>> = std::sync::Mutex::new(Vec::new());

/// Fits the window in front into its monitor's work area, once, when it is an ordinary maximized window that reaches past it.
///
/// WHY (issue 8273): AutoCAD and Advance Steel, closed while maximized, open over the whole height of the monitor although the
/// Dock's room is reserved all along (recorded in the issue: the work area never changed, so nothing else here moved them), and the
/// strip behind the Dock stays blank until the window is restored and maximized again. Called twice a second by the Dock's
/// system thread; for any other window it is two or three quick queries.
pub fn front_window() {
    // SAFETY: a plain query.
    fit_once(unsafe { GetForegroundWindow() }, true);
}

/// The same for the windows behind the one in front: a program that opened while another window was in use kept the blank strip until
/// it was clicked (issue 8273, seen with Advance Steel). Every few seconds is enough for them.
pub fn windows_behind() {
    unsafe extern "system" fn each(hwnd: HWND, front: LPARAM) -> BOOL {
        if hwnd.0 as isize != front.0 {
            fit_once(hwnd, false);
        }
        true.into()
    }
    // SAFETY: the callback runs on this thread, during the call.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(GetForegroundWindow().0 as isize));
    }
}

fn fit_once(hwnd: HWND, in_front: bool) {
    // SAFETY: plain queries, and one SetWindowPos queued to the window's own thread.
    unsafe {
        if hwnd.is_invalid() || !IsZoomed(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut r = RECT::default();
        if !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL), &mut mi).as_bool() || GetWindowRect(hwnd, &mut r).is_err() {
            return;
        }
        let sides = |r: RECT| [r.left, r.top, r.right, r.bottom];
        let Some([l, t, rr, b]) = past_the_work_area(sides(r), sides(mi.rcMonitor), sides(mi.rcWork)) else { return };
        // (a borderless full-screen program that calls itself maximized has no sizing frame)
        if !crate::dock::fullscreen::window_info(hwnd).is_some_and(|w| w.maximized_frame && !w.shell && !w.own) {
            return;
        }
        let mut moved = MOVED.lock().unwrap_or_else(|p| p.into_inner());
        if moved.contains(&(hwnd.0 as isize, in_front)) {
            return;
        }
        if moved.len() >= 32 {
            moved.remove(0);
        }
        moved.push((hwnd.0 as isize, in_front));
        drop(moved);
        log::info!("a maximized window reached past the work area: fitted once");
        let _ = SetWindowPos(hwnd, None, l, t, rr - l, b - t, SWP_ASYNCWINDOWPOS | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE);
    }
}

/// Where a maximized window that ends below, or right of, its work area by more than a frame belongs; `None` when it does not, or
/// when it is exactly the monitor (full screen). Pure.
fn past_the_work_area(win: [i32; 4], monitor: [i32; 4], work: [i32; 4]) -> Option<[i32; 4]> {
    const FRAME: i32 = 32;
    if win[3] - work[3] <= FRAME && win[2] - work[2] <= FRAME {
        return None;
    }
    rf_shellguard::tbmodel::refit_maximized(win, monitor, work, work)
}

#[cfg(test)]
mod tests {
    use super::past_the_work_area;

    #[test]
    fn only_a_window_that_opened_under_the_dock_is_fitted() {
        // the numbers recorded in issue 8273 (3840 x 2400, 200 %)
        let (monitor, work) = ([0, 0, 3840, 2400], [0, 0, 3840, 2290]);
        assert_eq!(past_the_work_area([-16, -16, 3840, 2416], monitor, work), Some([-16, -16, 3856, 2306]));
        // maximized properly, with and without a frame
        assert_eq!(past_the_work_area([-16, -16, 3856, 2306], monitor, work), None);
        assert_eq!(past_the_work_area([0, 0, 3840, 2290], monitor, work), None);
        // full screen, and a monitor with nothing reserved
        assert_eq!(past_the_work_area(monitor, monitor, work), None);
        assert_eq!(past_the_work_area([-16, -16, 3856, 2416], monitor, monitor), None);
        // a Dock on the right edge
        assert_eq!(past_the_work_area([-8, -8, 1928, 1088], [0, 0, 1920, 1080], [0, 0, 1840, 1080]), Some([-8, -8, 1848, 1088]));
    }
}
