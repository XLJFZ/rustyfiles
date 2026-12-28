//! Keep the shell visible during desktop Peek and during a virtual desktop slide (#2675).
//! Windows omits Peek-excluded windows from the slide, so lift the exclusion only
//! while Explorer is building or showing its animation. No keyboard hook is needed.

use std::sync::{Once, atomic::{AtomicBool, Ordering}};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXCLUDED_FROM_PEEK, DwmSetWindowAttribute};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PCWSTR, w};

const MARK: PCWSTR = w!("Rustyfiles.DesktopPeek");
const SLIDE: PCWSTR = w!("VirtualDesktopHotkeySwitcher");
static SLIDING: AtomicBool = AtomicBool::new(false);

pub(crate) fn track(h: HWND) {
    static START: Once = Once::new();
    START.call_once(|| {
        if let Err(e) = std::thread::Builder::new().name("desktop-peek".into()).spawn(watch) {
            log::warn!("desktop Peek: {e}");
        }
    });
    // The mark belongs to this window, so reusing its handle cannot enroll a different window.
    unsafe { let _ = SetPropW(h, MARK, Some(HANDLE(std::ptr::dangling_mut()))); }
    apply(h);
}

fn apply(h: HWND) {
    let excluded = u32::from(!SLIDING.load(Ordering::SeqCst));
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &excluded as *const _ as _, size_of::<u32>() as u32);
    }
}

unsafe extern "system" fn visit(h: HWND, _: LPARAM) -> BOOL {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() && !GetPropW(h, MARK).is_invalid() {
            apply(h);
        }
    }
    BOOL(1)
}

fn slide(active: bool) {
    if SLIDING.swap(active, Ordering::SeqCst) != active {
        unsafe { let _ = EnumWindows(Some(visit), LPARAM(0)); }
    }
}

fn is_switcher(name: &[u16]) -> bool {
    name.iter().copied().eq("VirtualDesktopHotkeySwitcher".encode_utf16())
}

// Only this worker receives these callbacks. A destroy event can arrive too late
// to read the class, so check for the last animation window on a short-lived timer.
thread_local! { static TIMER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

unsafe extern "system" fn event(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object != 0 || child != 0 || h.is_invalid() {
        return;
    }
    let mut name = [0; 64];
    let n = unsafe { GetClassNameW(h, &mut name) };
    if is_switcher(&name[..n as usize]) {
        if TIMER.get() == 0 {
            TIMER.set(unsafe { SetTimer(None, 0, 80, None) });
        }
        if TIMER.get() != 0 {
            slide(true);
        }
    }
}

fn watch() {
    unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let hooks = [EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW].map(|e| SetWinEventHook(e, e, None, Some(event), 0, 0, flags));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER && msg.wParam.0 == TIMER.get() {
                if !FindWindowW(SLIDE, None).is_ok_and(|h| IsWindowVisible(h).as_bool()) {
                    let _ = KillTimer(None, TIMER.replace(0));
                    slide(false);
                }
            } else {
                DispatchMessageW(&msg);
            }
        }
        for hook in hooks {
            let _ = UnhookWinEvent(hook);
        }
        slide(false);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_desktop_slide_lifts_peek_exclusion() {
        let matches = |name: &str| super::is_switcher(&name.encode_utf16().collect::<Vec<_>>());
        assert!(matches("VirtualDesktopHotkeySwitcher"));
        assert!(!matches("VirtualDesktopHotkeySwitcherPreview"));
        assert!(!matches("MultitaskingViewFrame"));
        assert!(!matches(""));
    }
}
