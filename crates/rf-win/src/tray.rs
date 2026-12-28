//! Notification-area (tray) icon and notifications, like Files' "keep running in the
//! background": the icon stays while no window is open; clicking it opens a window, its menu
//! offers New window / Quit. Notifications use the icon's balloon, which Windows 10/11 show as
//! a regular toast — no packaging / AppUserModelID registration needed.
//!
//! Everything runs on its own thread with a hidden window; the public functions only post to it.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::OnceLock;

use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW, GetCursorPos,
    GetMessageW, GetSystemMetrics, HICON, HWND_NOTOPMOST, HWND_TOPMOST, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
    MF_SEPARATOR, MF_STRING, MSG, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
    TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CONTEXTMENU,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    /// Click on the icon, a notification balloon, or "Open" in its menu.
    Open,
    NewWindow,
    /// "Settings" in its menu.
    Settings,
    Quit,
}

/// Menu labels (the app's language).
#[derive(Clone)]
pub struct Labels {
    pub tooltip: String,
    pub open: String,
    pub new_window: String,
    /// Empty: no such item.
    pub settings: String,
    pub quit: String,
}

enum Cmd {
    Show(Labels),
    Hide,
    Notify { title: String, body: String },
    /// The icon file changed ([`set_icon_file`]).
    Icon,
}

struct Tray {
    hwnd: isize,
    queue: Mutex<VecDeque<Cmd>>,
    on_event: Mutex<Option<Box<dyn Fn(TrayEvent) + Send>>>,
}

static TRAY: OnceLock<Tray> = OnceLock::new();
/// The icon the user chose for rustyfiles (Settings > Appearance > App icon, issue 1721); empty: the program's own.
static ICON_FILE: Mutex<String> = Mutex::new(String::new());
/// The program's icon resource the tray shows when no icon file is set: 1 is rustyfiles', 2 DirectLook's (rf-app rustyfiles.rc).
static ICON_RESOURCE: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(1);

/// Which of the program's icon resources the tray shows (DirectLook, which runs in rustyfiles.exe, shows its own: 2).
pub fn set_icon_resource(id: u16) {
    ICON_RESOURCE.store(id, std::sync::atomic::Ordering::Relaxed);
}
const WM_CMD: u32 = WM_APP + 21;
const WM_TRAY: u32 = WM_APP + 22;
const ICON_ID: u32 = 1;

thread_local! {
    /// Thread-side state: whether the icon is shown on request (vs. only for a notification).
    static STATE: std::cell::RefCell<(Option<Labels>, bool)> = const { std::cell::RefCell::new((None, false)) };
}

fn tray() -> &'static Tray {
    TRAY.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<isize>();
        std::thread::Builder::new()
            .name("rf-tray".into())
            .spawn(move || unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                let class = w!("rustyfiles.Tray");
                let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None)
                    .unwrap_or_default();
                let _ = tx.send(hwnd.0 as isize);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .expect("spawn tray thread");
        let hwnd = rx.recv().unwrap_or(0);
        Tray { hwnd, queue: Mutex::new(VecDeque::new()), on_event: Mutex::new(None) }
    })
}

fn post(cmd: Cmd) {
    let t = tray();
    t.queue.lock().push_back(cmd);
    unsafe {
        let _ = PostMessageW(Some(HWND(t.hwnd as *mut _)), WM_CMD, WPARAM(0), LPARAM(0));
    }
}

/// Where tray clicks / menu choices go (set once; later calls replace it).
pub fn set_handler(f: impl Fn(TrayEvent) + Send + 'static) {
    *tray().on_event.lock() = Some(Box::new(f));
}

/// Shows (or updates) the icon.
pub fn show(labels: Labels) {
    post(Cmd::Show(labels));
}

/// Removes the icon (a notification still adds it for a moment).
pub fn hide() {
    post(Cmd::Hide);
}

/// Set by [`leave`]: no icon is added any more.
static LEAVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The process is about to end: the icon is taken away here and now, not by the tray's thread, which may not get to it any more.
/// Windows' own notification area keeps the icon of a program that ended until the pointer passes over it, so after a restart or an
/// update two icons stood there, the old one and the new process's (issue 5951).
pub fn leave() {
    LEAVING.store(true, std::sync::atomic::Ordering::SeqCst);
    let Some(t) = TRAY.get().filter(|t| t.hwnd != 0) else { return };
    let nid = base(HWND(t.hwnd as *mut _));
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// The icon the user chose for rustyfiles (`None`: the program's own): on the icon now if it is shown, and whenever it is added
/// later. Before the tray has been used nothing is started for it, and the same icon again changes nothing (it comes with every
/// change of the settings).
pub fn set_icon_file(file: Option<&str>) {
    let file = file.map(str::trim).unwrap_or_default().to_string();
    if std::mem::replace(&mut *ICON_FILE.lock(), file.clone()) == file {
        return;
    }
    if TRAY.get().is_some() {
        post(Cmd::Icon);
    }
}

/// A notification (toast) from rustyfiles. Respects Focus Assist / quiet hours.
pub fn notify(title: &str, body: &str) {
    post(Cmd::Notify { title: title.to_string(), body: body.to_string() });
}

fn copy_into(dst: &mut [u16], s: &str) {
    let v: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..v.len()].copy_from_slice(&v);
    dst[v.len()] = 0;
}

fn app_icon() -> HICON {
    unsafe {
        let file = ICON_FILE.lock().clone();
        // (one that cannot be read: the program's own)
        if let Some(icon) = (!file.is_empty()).then(|| crate::app_icon::load_window_icon(Some(&file), GetSystemMetrics(SM_CXSMICON))).flatten() {
            return icon;
        }
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        // resource id 1 = the app icon, 2 = DirectLook's (rustyfiles.rc; see `set_icon_resource`)
        let id = ICON_RESOURCE.load(std::sync::atomic::Ordering::Relaxed) as usize;
        LoadImageW(Some(hinst.into()), PCWSTR(id as *const u16), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

fn base(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

/// Adds the icon if it is not there yet. Returns whether it was added now.
fn ensure_icon(hwnd: HWND, tooltip: &str) -> bool {
    if STATE.with(|s| s.borrow().1) || LEAVING.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    let mut nid = base(hwnd);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = app_icon();
    copy_into(&mut nid.szTip, tooltip);
    unsafe {
        if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
            STATE.with(|s| s.borrow_mut().1 = true);
            return true;
        }
    }
    false
}

fn remove_icon(hwnd: HWND) {
    let nid = base(hwnd);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
    STATE.with(|s| s.borrow_mut().1 = false);
}

fn run_commands(hwnd: HWND) {
    let Some(t) = TRAY.get() else { return };
    loop {
        let cmd = t.queue.lock().pop_front();
        let Some(cmd) = cmd else { break };
        match cmd {
            Cmd::Show(l) => {
                let tip = l.tooltip.clone();
                STATE.with(|s| s.borrow_mut().0 = Some(l));
                if !ensure_icon(hwnd, &tip) {
                    let mut nid = base(hwnd);
                    nid.uFlags = NIF_TIP | NIF_SHOWTIP;
                    copy_into(&mut nid.szTip, &tip);
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                    }
                }
            }
            Cmd::Hide => {
                STATE.with(|s| s.borrow_mut().0 = None);
                remove_icon(hwnd);
            }
            Cmd::Icon => {
                if STATE.with(|s| s.borrow().1) {
                    let mut nid = base(hwnd);
                    nid.uFlags = NIF_ICON;
                    nid.hIcon = app_icon();
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                    }
                }
            }
            Cmd::Notify { title, body } => {
                let temporary = ensure_icon(hwnd, "rustyfiles") && STATE.with(|s| s.borrow().0.is_none());
                let mut nid = base(hwnd);
                nid.uFlags = NIF_INFO;
                nid.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
                copy_into(&mut nid.szInfoTitle, &title);
                copy_into(&mut nid.szInfo, &body);
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                }
                if temporary {
                    // the toast stays in the notification center; the icon goes after a while
                    let h = hwnd.0 as isize;
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(8));
                        unsafe {
                            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_CMD, WPARAM(1), LPARAM(0));
                        }
                    });
                }
            }
        }
    }
}

/// The time after an "open" message in which further ones belong to the same click, beyond the system's double-click time.
const GESTURE_SLACK_MS: u64 = 250;

/// Whether an "open" message of the icon starts a gesture of the user's, or is one more message of the gesture before it.
///
/// WHY (issue 33: "Double-clicking the system tray ... opens the Settings window multiple times (up to 5)"). The icon acts on
/// three messages, because which of them a tray sends depends on the tray and on the icon's version: the button-up, `NIN_SELECT`
/// and the double click. Windows' own tray sends a version 4 icon ALL of them: a click is the button-up and then `NIN_SELECT`
/// (two), a double click those two, the double click, and the two again (five). Each was taken as "open", and with no window open
/// yet each opened one. One gesture is one "open": a message that comes within the double-click time (and a little) of the last
/// one is the same gesture. `since_last_ms`: how long ago the last such message came (`None`: never).
pub fn starts_gesture(since_last_ms: Option<u64>, double_click_ms: u64) -> bool {
    since_last_ms.is_none_or(|ms| ms > double_click_ms + GESTURE_SLACK_MS)
}

thread_local! {
    /// When the icon's last "open" message came (the tray thread's own).
    static LAST_OPEN: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

fn first_of_gesture() -> bool {
    let double_click = u64::from(unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() });
    LAST_OPEN.with(|last| {
        let now = std::time::Instant::now();
        let first = starts_gesture(last.get().map(|t| now.duration_since(t).as_millis() as u64), double_click);
        // (every message moves the mark: a double click's five are each within reach of the one before)
        last.set(Some(now));
        first
    })
}

fn fire(e: TrayEvent) {
    if let Some(t) = TRAY.get() {
        if let Some(f) = t.on_event.lock().as_ref() {
            f(e);
        }
    }
}

fn menu(hwnd: HWND) {
    let Some(l) = STATE.with(|s| s.borrow().0.clone()) else { return };
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let ws = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
        let (a, b, c, d) = (ws(&l.open), ws(&l.new_window), ws(&l.quit), ws(&l.settings));
        let _ = AppendMenuW(m, MF_STRING, 1, PCWSTR(a.as_ptr()));
        // boş etiket: öğe yok (DirectLook'un menüsünde "Yeni pencere" yok)
        if !l.new_window.is_empty() {
            let _ = AppendMenuW(m, MF_STRING, 2, PCWSTR(b.as_ptr()));
        }
        if !l.settings.is_empty() {
            let _ = AppendMenuW(m, MF_STRING, 4, PCWSTR(d.as_ptr()));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, 3, PCWSTR(c.as_ptr()));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // required so the menu closes when clicking elsewhere
        let _ = SetForegroundWindow(hwnd);
        // dark or light as the app is, like its other Windows menus (the tray icon's menu was always light: Discord, 2026-11-23,
        // "when i right click its light, not dark - despite me having darkmode in win11 and same in rustyfiles")
        crate::menu_theme::apply();
        // The Dock strip is topmost and this hidden owner is not. A menu opened from a plain owner can land under
        // that strip with its last item covered. Raise the owner while the menu stands and put it back after.
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, Some(0), hwnd, None);
        let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        let _ = DestroyMenu(m);
        match id.0 {
            1 => fire(TrayEvent::Open),
            2 => fire(TrayEvent::NewWindow),
            3 => fire(TrayEvent::Quit),
            4 => fire(TrayEvent::Settings),
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayAction {
    Open,
    Menu,
    Ignore,
}

/// What a `WM_TRAY` callback event (`LOWORD(lParam)`) should do.
///
/// Clicking a notification balloon (`NIN_BALLOONUSERCLICK`) brings rustyfiles forward even when the icon was only added
/// temporarily to post that notification (`icon_shown == false`), whereas clicks on the icon itself still require a
/// requested tray icon.
fn tray_action(event: u32, icon_shown: bool) -> TrayAction {
    match event {
        x if x == WM_LBUTTONUP || x == NIN_SELECT || x == WM_LBUTTONDBLCLK => {
            if icon_shown { TrayAction::Open } else { TrayAction::Ignore }
        }
        x if x == NIN_BALLOONUSERCLICK => TrayAction::Open,
        x if x == WM_CONTEXTMENU => TrayAction::Menu,
        _ => TrayAction::Ignore,
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
    let taskbar_created = *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    match msg {
        WM_CMD => {
            if wp.0 == 1 {
                // end of a temporary (notification-only) icon
                if STATE.with(|s| s.borrow().0.is_none()) {
                    remove_icon(hwnd);
                }
            } else {
                run_commands(hwnd);
            }
            LRESULT(0)
        }
        WM_TRAY => {
            // NOTIFYICON_VERSION_4: the event is in LOWORD(lParam)
            match tray_action((lp.0 as u32) & 0xFFFF, STATE.with(|s| s.borrow().0.is_some())) {
                TrayAction::Open => {
                    if first_of_gesture() {
                        fire(TrayEvent::Open);
                    }
                }
                TrayAction::Menu => menu(hwnd),
                TrayAction::Ignore => {}
            }
            LRESULT(0)
        }
        m if m == taskbar_created && taskbar_created != 0 => {
            // Explorer restarted: the icon is gone, add it back if it should be there
            STATE.with(|s| s.borrow_mut().1 = false);
            if let Some(l) = STATE.with(|s| s.borrow().0.clone()) {
                ensure_icon(hwnd, &l.tooltip);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    /// Live (issue 5951): the notification area knows the icon while it is shown and not after [`super::leave`], and a later "show"
    /// does not bring it back. Puts an icon into this PC's notification area for a moment.
    #[test]
    #[ignore = "shows an icon in the notification area"]
    fn live_leaving_takes_the_icon_away() {
        use windows::Win32::UI::Shell::{NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect};
        let there = || {
            let id = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: windows::Win32::Foundation::HWND(super::tray().hwnd as *mut _),
                uID: super::ICON_ID,
                ..Default::default()
            };
            unsafe { Shell_NotifyIconGetRect(&id) }.is_ok()
        };
        let text = |s: &str| s.to_string();
        let labels = || super::Labels { tooltip: text("test"), open: text("a"), new_window: text("b"), settings: text(""), quit: text("c") };
        let wait = || std::thread::sleep(std::time::Duration::from_millis(1500));
        super::show(labels());
        wait();
        assert!(there(), "shown");
        super::leave();
        wait();
        assert!(!there(), "gone with the window still there");
        super::show(labels());
        wait();
        assert!(!there(), "and it stays away");
    }

    /// A click on the icon is two messages from Windows' tray and a double click five: one "open" each.
    #[test]
    fn the_messages_of_one_click_are_one_open() {
        assert!(super::starts_gesture(None, 500), "the first ever");
        for after in [0, 10, 120, 500, 750] {
            assert!(!super::starts_gesture(Some(after), 500), "{after} ms after the last one: the same gesture");
        }
        assert!(super::starts_gesture(Some(751), 500));
        assert!(super::starts_gesture(Some(60_000), 500));
        // a system set to a long double-click time waits that long
        assert!(!super::starts_gesture(Some(1000), 900) && super::starts_gesture(Some(1200), 900));
    }

    #[test]
    fn clicking_a_notification_balloon_opens_with_or_without_a_permanent_icon() {
        use super::{TrayAction, tray_action};
        use windows::Win32::UI::Shell::{NIN_BALLOONSHOW, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK, NIN_SELECT};
        use windows::Win32::UI::WindowsAndMessaging::{WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP};

        assert_eq!(tray_action(NIN_BALLOONUSERCLICK, true), TrayAction::Open);
        assert_eq!(tray_action(NIN_BALLOONUSERCLICK, false), TrayAction::Open);

        for ev in [WM_LBUTTONUP, NIN_SELECT, WM_LBUTTONDBLCLK] {
            assert_eq!(tray_action(ev, true), TrayAction::Open);
            assert_eq!(tray_action(ev, false), TrayAction::Ignore);
        }
        assert_eq!(tray_action(WM_CONTEXTMENU, true), TrayAction::Menu);
        assert_eq!(tray_action(NIN_BALLOONSHOW, true), TrayAction::Ignore);
        assert_eq!(tray_action(NIN_BALLOONTIMEOUT, true), TrayAction::Ignore);
    }
}
