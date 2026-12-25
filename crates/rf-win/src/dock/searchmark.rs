//! Whether HyperSearch is open: what auto-hide asks when the dock is to come up with the search (issue 5321).
//!
//! The search belongs to the file manager's process and the dock is a process of its own. The search's window carries a property
//! ([`mark`]), as the desktop's cover windows do, and the dock looks for it on the window in front only: the search takes the keyboard
//! when it opens, so no walk over all windows is needed on every look at the pointer. A preview opened from the search is in front of
//! it then, so the window that was found is remembered until it is gone. The property goes with the window.

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HANDLE, HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetPropW, GetWindowRect, SetPropW};

const MARK: windows::core::PCWSTR = windows::core::w!("rustyfiles.HyperSearch");

fn hwnd_of(hwnd: isize) -> HWND {
    HWND(hwnd as *mut _)
}

/// Marks HyperSearch's window for the dock.
pub fn mark(hwnd: isize) {
    if let Err(e) = unsafe { SetPropW(hwnd_of(hwnd), MARK, Some(HANDLE(std::ptr::dangling_mut()))) } {
        log::warn!("quick search: its window could not be marked for the dock: {e}");
    }
}

/// Whether `hwnd` is an open HyperSearch window of any process. A window that is gone has no properties.
fn is_marked(hwnd: isize) -> bool {
    hwnd != 0 && !unsafe { GetPropW(hwnd_of(hwnd), MARK) }.is_invalid()
}

/// The search window: the one in `front`, or the one found before (`seen`) while it is still open. Pure.
fn pick(front: isize, seen: isize, open: impl Fn(isize) -> bool) -> isize {
    [front, seen].into_iter().find(|h| open(*h)).unwrap_or(0)
}

/// The middle of the open HyperSearch window in screen device px, so that the dock of that monitor comes up; `None`: it is not open.
pub fn open_at() -> Option<(i32, i32)> {
    static SEEN: AtomicIsize = AtomicIsize::new(0);
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    let found = pick(front, SEEN.load(Ordering::Relaxed), is_marked);
    SEEN.store(found, Ordering::Relaxed);
    if found == 0 {
        return None;
    }
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd_of(found), &mut r) }.ok()?;
    Some(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_is_followed_from_the_front_until_its_window_is_gone() {
        let open = |h: isize| h == 7;
        assert_eq!(pick(3, 0, open), 0, "another program is in front");
        assert_eq!(pick(7, 0, open), 7, "the search is in front");
        assert_eq!(pick(3, 7, open), 7, "its preview is in front of it");
        assert_eq!(pick(3, 7, |_| false), 0, "the search was closed");
        assert_eq!(pick(0, 0, is_marked), 0, "no window in front at all");
    }

    #[test]
    fn the_mark_is_on_the_window_and_goes_with_it() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_POPUP};
        // (never shown)
        let h = unsafe { CreateWindowExW(WS_EX_NOACTIVATE, windows::core::w!("STATIC"), None, WS_POPUP, 0, 0, 10, 10, None, None, None, None) }.unwrap();
        let id = h.0 as isize;
        assert!(!is_marked(id));
        mark(id);
        assert!(is_marked(id));
        unsafe { DestroyWindow(h) }.unwrap();
        assert!(!is_marked(id));
    }
}
