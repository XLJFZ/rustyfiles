//! Tells when a file type's default app (and with it the type's icon) changed: a thread with a hidden message-only window that the
//! shell notifies with `SHCNE_ASSOCCHANGED`. The thread never touches the interface: it calls a callback.
//!
//! WHY (issue 1715): a type's icon is asked of Windows once and shared by all files of the type, so a new default app chosen while
//! the program ran left the old app's icon until a restart.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    SHCNE_ASSOCCHANGED, SHCNRF_NewDelivery, SHCNRF_ShellLevel, SHCNRF_SOURCE, SHChangeNotification_Lock, SHChangeNotification_Unlock, SHChangeNotifyEntry,
    SHChangeNotifyRegister,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, KillTimer, MSG, RegisterClassExW, SetTimer, WM_APP,
    WM_TIMER, WNDCLASSEXW,
};
use windows::core::w;

/// The message the shell sends our window.
const WM_NOTICE: u32 = WM_APP + 1;
const TIMER: usize = 1;
/// Windows sends the notice many times while it changes one default: the callback runs once, this long after the last of them.
const SETTLE: Duration = Duration::from_millis(300);
/// Notices that keep coming (an installer registering many types) do not put the callback off for longer than this.
const LONGEST: Duration = Duration::from_secs(2);

/// How long to wait for more notices when the first of the burst came `since_first` ago.
fn wait_for_more(since_first: Duration) -> Duration {
    SETTLE.min(LONGEST.saturating_sub(since_first))
}

struct State {
    on_change: Box<dyn Fn()>,
    /// When the first notice of the burst came (`None`: no burst going on).
    first: Option<Instant>,
}

thread_local! {
    static STATE: std::cell::RefCell<Option<State>> = const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NOTICE => {
            // (only association changes are registered for: which one it is does not matter, but the shell's copy of the notice is
            // freed by locking and unlocking it)
            unsafe {
                let mut items = std::ptr::null_mut();
                let mut event = 0i32;
                let lock = SHChangeNotification_Lock(HANDLE(wp.0 as *mut _), lp.0 as u32, Some(&mut items), Some(&mut event));
                if !lock.is_invalid() {
                    let _ = SHChangeNotification_Unlock(lock);
                }
            }
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    let wait = wait_for_more(st.first.get_or_insert_with(Instant::now).elapsed());
                    // (the same timer set again starts over)
                    unsafe { SetTimer(Some(hwnd), TIMER, wait.as_millis() as u32, None) };
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER);
            }
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.first = None;
                    (st.on_change)();
                }
            });
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Starts the thread, which runs until the program ends. `on_change` is called on it, once for each burst of notices.
pub fn start(on_change: impl Fn() + Send + 'static) {
    let spawned = std::thread::Builder::new().name("rf-assocwatch".into()).spawn(move || unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("RustyFilesAssocWatch");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: class,
            ..Default::default()
        };
        // (a second start finds the class registered already: that is fine)
        RegisterClassExW(&wc);
        let hwnd = match CreateWindowExW(Default::default(), class, w!(""), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hinst.into()), None) {
            Ok(h) => h,
            Err(e) => {
                log::warn!("file type changes are not followed: the listener window: {e}");
                return;
            }
        };
        STATE.with(|s| *s.borrow_mut() = Some(State { on_change: Box::new(on_change), first: None }));
        // (no item: association changes belong to no folder)
        let everywhere = SHChangeNotifyEntry { pidl: std::ptr::null_mut(), fRecursive: true.into() };
        let sources = SHCNRF_SOURCE(SHCNRF_ShellLevel.0 | SHCNRF_NewDelivery.0);
        if SHChangeNotifyRegister(hwnd, sources, SHCNE_ASSOCCHANGED.0 as i32, WM_NOTICE, 1, &everywhere) == 0 {
            log::warn!("file type changes are not followed: SHChangeNotifyRegister failed");
            let _ = DestroyWindow(hwnd);
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    });
    if let Err(e) = spawned {
        log::warn!("file type changes are not followed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_is_waited_out_but_not_for_ever() {
        assert_eq!(wait_for_more(Duration::ZERO), SETTLE);
        assert_eq!(wait_for_more(Duration::from_millis(1_000)), SETTLE);
        assert_eq!(wait_for_more(Duration::from_millis(1_900)), Duration::from_millis(100), "the rest of the longest wait");
        assert_eq!(wait_for_more(Duration::from_secs(10)), Duration::ZERO);
    }

    /// Sends the real notice, which every program that listens gets (File Explorer reads its icons again): run by hand.
    #[test]
    #[ignore = "sends a system-wide notice"]
    fn many_notices_in_a_row_call_back_once() {
        use windows::Win32::UI::Shell::{SHCNF_IDLIST, SHChangeNotify};
        let (tx, rx) = std::sync::mpsc::channel();
        start(move || {
            let _ = tx.send(());
        });
        std::thread::sleep(Duration::from_millis(500));
        for _ in 0..10 {
            unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(rx.recv_timeout(Duration::from_secs(5)).is_ok(), "the change is told");
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_err(), "and told once");
    }
}
