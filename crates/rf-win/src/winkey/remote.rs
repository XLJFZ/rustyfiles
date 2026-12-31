//! Whether the window in front is a remote-desktop client (issue 4182).
//!
//! Alt+Tab and the Windows key typed into such a window are meant for the REMOTE computer. Explorer leaves them to Windows, which
//! lets the client's own keyboard hook pass them on; our low-level hook sits in front of that and would take them on the local PC.
//! So while this says yes, the layer passes both keys (the same way it does for an exclusive full-screen program).
//!
//! HOW SURE EACH SIGNAL IS
//! * `mstsc.exe` (Remote Desktop Connection), `msrdc.exe` and `msrdcw.exe` (the Microsoft Remote Desktop / RDP client of Windows 11
//!   and the store), and virtual machine clients (`vmware.exe`, `vmplayer.exe`, `vmware-vmrc.exe`, `vmware-view.exe`, `vmware-kvm.exe`,
//!   `vmware-remotemks.exe`, `mkssandbox.exe`, `virtualboxvm.exe`, `vmconnect.exe`): the program's file name. Reliable, nothing else
//!   runs under those names, and their own keyboard hooks/capture handle Alt+Tab and the Windows key while in front.
//! * Chrome Remote Desktop has no window of its own on the controlling PC: the session is a tab of the browser (or its installed
//!   app window), and the window's title is the tab's title, which Chrome Remote Desktop sets to "<computer> - Chrome Remote
//!   Desktop". So the signal is a browser program plus that title. Good while the tab is the active one (which is exactly when keys
//!   reach it); it also matches the service's own page before a connection is made, where leaving Alt+Tab to Windows is harmless.
//!   Not seen on a live session here: the title comes from the service's page and the reporter's report, not from a capture.
//! * RustDesk, AnyDesk, TeamViewer and UltraViewer (issue 8709) show the remote computer, their own address book and, on the
//!   controlled PC, a "you are being controlled" window from one and the same program. Only a window over the whole monitor is surely
//!   the remote computer (issue 7598), so in a smaller window the keys stay ours. Not tried on a live session here.
//! * `remoting_*` / `remote_assistance_host*` programs (the host side of Chrome Remote Desktop, when it is used on the same PC).

use std::sync::Mutex;

/// The browsers Chrome Remote Desktop can run in.
const BROWSERS: &[&str] = &["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe", "chromium.exe"];

/// Remote-desktop and virtual-machine clients known by their program's file name alone.
const CLIENTS: &[&str] = &[
    "mstsc.exe",
    "msrdc.exe",
    "msrdcw.exe",
    "vmware.exe",
    "vmplayer.exe",
    "vmware-vmrc.exe",
    "vmware-view.exe",
    "vmware-kvm.exe",
    "vmware-remotemks.exe",
    "mkssandbox.exe",
    "virtualboxvm.exe",
    "vmconnect.exe",
];

/// Remote-desktop programs whose window is the remote computer for sure only when it covers the monitor (see above).
const FULL_SCREEN_CLIENTS: &[&str] = &["rustdesk.exe", "anydesk.exe", "teamviewer.exe", "ultraviewer_desktop.exe"];

/// The part of a tab's title that marks a Chrome Remote Desktop session or its page.
const CRD_TITLE: &str = "chrome remote desktop";

/// What kind of program owns a foreground window, cached per `(hwnd, pid)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExeKind {
    RemoteClient,
    FullScreenClient,
    Browser,
    Other,
}

fn classify_exe(exe: &str) -> ExeKind {
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe).trim().to_ascii_lowercase();
    if file.is_empty() {
        return ExeKind::Other;
    }
    if CLIENTS.contains(&file.as_str()) || file.starts_with("remoting_") || file.starts_with("remote_assistance_host") {
        return ExeKind::RemoteClient;
    }
    if FULL_SCREEN_CLIENTS.contains(&file.as_str()) {
        return ExeKind::FullScreenClient;
    }
    if BROWSERS.contains(&file.as_str()) {
        return ExeKind::Browser;
    }
    ExeKind::Other
}

fn title_is_crd(title: &str) -> bool {
    title.to_ascii_lowercase().contains(CRD_TITLE)
}

/// Pure decision: is the window of program `exe` (file name or full path) with window title `title`, over the whole monitor or not,
/// a remote-desktop client?
pub fn is_remote_client(exe: &str, title: &str, full_screen: bool) -> bool {
    match classify_exe(exe) {
        ExeKind::RemoteClient => true,
        ExeKind::FullScreenClient => full_screen,
        ExeKind::Browser => title_is_crd(title),
        ExeKind::Other => false,
    }
}

/// Caches the foreground window's `(hwnd, pid) -> ExeKind` across heartbeat ticks so unchanged focus skips `OpenProcess` and
/// `QueryFullProcessImageNameW`. Browser windows still re-read their title on every tick so Chrome Remote Desktop tab switches are
/// noticed right away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ForegroundCache {
    entry: Option<(usize, u32, ExeKind)>,
}

impl ForegroundCache {
    fn cached(&self, hwnd: usize, pid: u32) -> Option<ExeKind> {
        match self.entry {
            Some((h, p, kind)) if h == hwnd && p == pid => Some(kind),
            _ => None,
        }
    }

    fn store(&mut self, hwnd: usize, pid: u32, kind: ExeKind) {
        self.entry = Some((hwnd, pid, kind));
    }

    fn clear(&mut self) {
        self.entry = None;
    }

    #[cfg(test)]
    fn resolve(
        &mut self,
        hwnd: usize,
        pid: u32,
        read_exe: impl FnOnce() -> Option<String>,
        read_title: impl FnOnce() -> String,
    ) -> bool {
        if hwnd == 0 || pid == 0 {
            self.clear();
            return false;
        }
        let kind = match self.cached(hwnd, pid) {
            Some(kind) => kind,
            None => {
                let kind = read_exe().as_deref().map_or(ExeKind::Other, classify_exe);
                self.store(hwnd, pid, kind);
                kind
            }
        };
        match kind {
            ExeKind::RemoteClient => true,
            ExeKind::FullScreenClient => false,
            ExeKind::Browser => title_is_crd(&read_title()),
            ExeKind::Other => false,
        }
    }
}

static FOREGROUND_CACHE: Mutex<ForegroundCache> = Mutex::new(ForegroundCache { entry: None });

fn read_process_kind(pid: u32) -> ExeKind {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return ExeKind::Other };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if !ok {
            return ExeKind::Other;
        }
        let exe = String::from_utf16_lossy(&buf[..n as usize]);
        classify_exe(&exe)
    }
}

/// Reads the window in front and answers [`is_remote_client`] for it. False when there is none or it cannot be read. Caches
/// `(hwnd, pid)` across heartbeat ticks so an unchanged foreground window does not reopen the process every 250 ms; browser
/// windows still re-read their title so Chrome Remote Desktop tab switches take effect right away.
pub fn foreground_is_remote_client() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() {
            FOREGROUND_CACHE.lock().unwrap_or_else(|e| e.into_inner()).clear();
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 {
            FOREGROUND_CACHE.lock().unwrap_or_else(|e| e.into_inner()).clear();
            return false;
        }
        let hwnd = h.0 as usize;
        let cached = FOREGROUND_CACHE.lock().unwrap_or_else(|e| e.into_inner()).cached(hwnd, pid);
        let kind = match cached {
            Some(kind) => kind,
            None => {
                let kind = read_process_kind(pid);
                FOREGROUND_CACHE.lock().unwrap_or_else(|e| e.into_inner()).store(hwnd, pid, kind);
                kind
            }
        };
        match kind {
            ExeKind::RemoteClient => true,
            // (asked at every tick: the same window goes in and out of full screen)
            ExeKind::FullScreenClient => crate::dock::fullscreen::foreground_is_fullscreen(),
            ExeKind::Browser => {
                let mut t = [0u16; 256];
                let len = GetWindowTextW(h, &mut t);
                let title = String::from_utf16_lossy(&t[..len.max(0) as usize]);
                title_is_crd(&title)
            }
            ExeKind::Other => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ForegroundCache, is_remote_client};

    #[test]
    fn the_windows_remote_desktop_clients_are_known_by_their_program() {
        assert!(is_remote_client(r"C:\Windows\System32\mstsc.exe", "", false));
        assert!(is_remote_client(r"C:\Program Files\Remote Desktop\msrdc.exe", "PC - Remote Desktop", false));
        assert!(is_remote_client("MSRDCW.EXE", "", false));
    }

    #[test]
    fn virtual_machine_clients_are_known_by_their_program() {
        for exe in [
            r"C:\Program Files (x86)\VMware\VMware Workstation\vmware.exe",
            r"C:\Program Files (x86)\VMware\VMware Workstation\vmplayer.exe",
            r"C:\Program Files (x86)\VMware\VMware Workstation\vmware-kvm.exe",
            r"C:\Program Files (x86)\VMware\VMware Workstation\vmware-remotemks.exe",
            r"C:\Program Files (x86)\VMware\VMware Workstation\x64\mksSandbox.exe",
            "vmware-vmrc.exe",
            "VMWARE-VIEW.EXE",
            r"C:\Program Files\Oracle\VirtualBox\VirtualBoxVM.exe",
            r"C:\Windows\System32\vmconnect.exe",
        ] {
            assert!(is_remote_client(exe, "", false), "{exe}");
        }
        assert!(!is_remote_client(r"C:\Program Files\Oracle\VirtualBox\VirtualBox.exe", "", true), "manager UI is not a VM console");
    }

    #[test]
    fn chrome_remote_desktop_is_a_browser_window_with_its_title() {
        assert!(is_remote_client(r"C:\Program Files\Google\Chrome\Application\chrome.exe", "OFFICE-PC - Chrome Remote Desktop", false));
        assert!(is_remote_client("msedge.exe", "chrome remote desktop", false));
        assert!(!is_remote_client("chrome.exe", "Wikipedia - Google Chrome", false), "an ordinary tab keeps Alt+Tab ours");
        assert!(!is_remote_client("notepad.exe", "Chrome Remote Desktop notes.txt", false), "the title alone is not enough");
    }

    #[test]
    fn the_host_side_programs_of_chrome_remote_desktop_count() {
        assert!(is_remote_client(r"C:\Program Files (x86)\Google\Chrome Remote Desktop\130.0\remoting_desktop.exe", "", false));
        assert!(is_remote_client("remote_assistance_host_uiaccess.exe", "", false));
    }

    #[test]
    fn a_program_that_is_more_than_the_remote_computer_counts_only_over_the_whole_monitor() {
        for exe in [r"C:\Program Files\RustDesk\rustdesk.exe", "AnyDesk.exe", "TeamViewer.exe"] {
            assert!(is_remote_client(exe, "", true), "{exe}");
            assert!(!is_remote_client(exe, "", false), "{exe}: its address book leaves the Windows key ours");
        }
        assert!(!is_remote_client("game.exe", "", true), "any other full-screen program keeps our Start");
    }

    #[test]
    fn other_programs_and_empty_names_are_not_remote_clients() {
        assert!(!is_remote_client("", "Chrome Remote Desktop", false));
        assert!(!is_remote_client(r"C:\Windows\explorer.exe", "", false));
        assert!(!is_remote_client("rustyfiles.exe", "Remote Desktop", false));
    }

    #[test]
    fn foreground_cache_reuses_same_hwnd_and_pid_and_still_rereads_browser_title() {
        let mut cache = ForegroundCache::default();
        let mut exe_reads = 0u32;
        let mut title_reads = 0u32;

        // First lookup of an ordinary app reads exe once and never reads title.
        assert!(!cache.resolve(0x100, 10, || { exe_reads += 1; Some(r"C:\Windows\notepad.exe".into()) }, || { title_reads += 1; String::new() }));
        assert_eq!((exe_reads, title_reads), (1, 0));

        // Same (hwnd, pid) hits the cache without calling read_exe or read_title.
        assert!(!cache.resolve(0x100, 10, || { exe_reads += 1; Some(r"C:\Windows\mstsc.exe".into()) }, || { title_reads += 1; String::new() }));
        assert_eq!((exe_reads, title_reads), (1, 0));

        // Switching to a browser window misses cache, classifies as Browser, and reads the title on every tick.
        assert!(!cache.resolve(0x200, 20, || { exe_reads += 1; Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe".into()) }, || { title_reads += 1; "Docs - Google Chrome".into() }));
        assert_eq!((exe_reads, title_reads), (2, 1));
        assert!(cache.resolve(0x200, 20, || { exe_reads += 1; None }, || { title_reads += 1; "OFFICE-PC - Chrome Remote Desktop".into() }));
        assert_eq!((exe_reads, title_reads), (2, 2), "browser cache hit still re-checks the tab title");
        assert!(!cache.resolve(0x200, 20, || { exe_reads += 1; None }, || { title_reads += 1; "Inbox - Google Chrome".into() }));
        assert_eq!((exe_reads, title_reads), (2, 3));
    }

    #[test]
    fn foreground_cache_invalidates_on_new_hwnd_recycled_pid_or_missing_window() {
        let mut cache = ForegroundCache::default();
        let mut exe_reads = 0u32;
        let mut title_reads = 0u32;

        // Direct remote client caches as RemoteClient and never reads title.
        assert!(cache.resolve(0x300, 30, || { exe_reads += 1; Some(r"C:\Windows\System32\mstsc.exe".into()) }, || { title_reads += 1; String::new() }));
        assert!(cache.resolve(0x300, 30, || { exe_reads += 1; None }, || { title_reads += 1; String::new() }));
        assert_eq!((exe_reads, title_reads), (1, 0));

        // Same hwnd with a recycled/different pid invalidates the cache.
        assert!(!cache.resolve(0x300, 31, || { exe_reads += 1; Some("notepad.exe".into()) }, || { title_reads += 1; String::new() }));
        assert_eq!(exe_reads, 2);

        // Same pid with a new hwnd invalidates the cache.
        assert!(cache.resolve(0x301, 31, || { exe_reads += 1; Some("msrdc.exe".into()) }, || { title_reads += 1; String::new() }));
        assert_eq!(exe_reads, 3);

        // Null hwnd or zero pid clears the cache so returning to the previous (hwnd, pid) re-reads.
        assert!(!cache.resolve(0, 31, || { exe_reads += 1; Some("mstsc.exe".into()) }, || String::new()));
        assert!(!cache.resolve(0x301, 31, || { exe_reads += 1; Some("notepad.exe".into()) }, || String::new()));
        assert_eq!(exe_reads, 4);
    }
}
