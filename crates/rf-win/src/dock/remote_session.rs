//! Detecting an active incoming remote-desktop session on this PC so the Dock can drop capture-excluded glass while the screen
//! is being streamed (#1046, #2124, #2609, #5901).
//!
//! WHY. Where Windows cannot give HyperGlass a border-free `Windows.Graphics.Capture` session with its own window exclusion list
//! (Windows 10, Windows 11 before 24H2, or when `graphicsCaptureWithoutBorder` is off or the session falls back), `rf-glass` uses
//! DXGI Desktop Duplication (`CaptureMode::Affinity`) and marks every glass window `WDA_EXCLUDEFROMCAPTURE`. Remote-desktop hosts
//! capture the desktop through the same Windows screen-capture paths and obey that flag, so the Dock and its panels disappear from
//! the stream while non-glass windows stay visible.
//!
//! IDLE SERVICES MUST NOT TRIGGER THIS. Many remote-desktop programs keep a background service or tray helper running 24/7 when
//! nobody is connected (`remoting_host.exe`, `TeamViewer_Service.exe`, `rustdesk.exe --service` / `--tray`, `AnyDesk.exe --service` /
//! `--control`). Matching those would turn the Dock's glass off permanently on the local monitor. Only signals that exist strictly
//! during an active incoming session count:
//! * Windows Remote Desktop (`GetSystemMetrics(SM_REMOTESESSION) != 0`).
//! * Session-only worker programs spawned when a remote client connects and ended on disconnect:
//!   Chrome Remote Desktop (`remoting_desktop.exe`, `remoting_peer_connection.exe`, `remote_assistance_host.exe`,
//!   `remote_assistance_host_uiaccess.exe`), TeamViewer (`teamviewer_desktop.exe`), and Windows Quick Assist / Remote Assistance
//!   (`quickassist.exe`, `msra.exe`).
//! * Multi-process service hosts (`rustdesk.exe`, `anydesk.exe`) that keep one service in session 0 and at most one tray/UI process
//!   parented in the user's session while idle, and spawn extra worker processes from their session-0 service into the user's
//!   session (`--server` + `--cm`, `--backend`) while an incoming session is active.
//!
//! Everything that touches Win32 process snapshots or WinRT capability checks runs on a background thread.

use crate::glass::CaptureMode;

/// Windows 11 24H2: the first build offering `IDisplayGraphicsCaptureSession::SetWindowExclusionList`.
const WIN11_24H2_BUILD: u32 = 26_100;

/// One running process from a snapshot, kept pure for the session rules and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcEntry {
    pub pid: u32,
    pub ppid: u32,
    pub session: u32,
    /// Lower-case executable file name (for example `"remoting_desktop.exe"`).
    pub exe: String,
}

/// Worker executables that run regardless of session ID only while a Chrome Remote Desktop session is active.
const ANY_SESSION_WORKERS: &[&str] = &[
    "remoting_desktop.exe",
    "remoting_peer_connection.exe",
    "remote_assistance_host.exe",
    "remote_assistance_host_uiaccess.exe",
];

/// Worker executables that run inside the interactive user session only while an incoming remote session is active.
const USER_SESSION_WORKERS: &[&str] = &[
    "teamviewer_desktop.exe",
    "quickassist.exe",
    "msra.exe",
];

/// Service-based remote hosts whose session-0 daemon spawns two or more workers into the active user session (or three or more
/// same-session instances in portable mode) during an incoming connection.
const MULTI_WORKER_HOSTS: &[&str] = &[
    "rustdesk.exe",
    "anydesk.exe",
];

fn normalize_exe(name: &str) -> String {
    name.rsplit(['\\', '/']).next().unwrap_or(name).trim().to_ascii_lowercase()
}

/// Pure decision: whether an incoming remote-desktop host session is actively streaming this user session right now.
pub fn has_active_remote_host(sm_remote_session: bool, our_session: u32, procs: &[ProcEntry]) -> bool {
    if sm_remote_session {
        return true;
    }
    for p in procs {
        if ANY_SESSION_WORKERS.contains(&p.exe.as_str()) {
            return true;
        }
        if p.session == our_session && USER_SESSION_WORKERS.contains(&p.exe.as_str()) {
            return true;
        }
    }
    for &host in MULTI_WORKER_HOSTS {
        let service_pids: Vec<u32> = procs
            .iter()
            .filter(|p| p.session == 0 && p.exe == host)
            .map(|p| p.pid)
            .collect();
        let spawned_by_service = procs
            .iter()
            .filter(|p| p.session == our_session && p.exe == host && service_pids.contains(&p.ppid))
            .count();
        if spawned_by_service >= 2 {
            return true;
        }
        let in_our_session = procs.iter().filter(|p| p.session == our_session && p.exe == host).count();
        if service_pids.is_empty() && in_our_session >= 3 {
            return true;
        }
    }
    false
}

/// Remembers whether HyperGlass fell back to `CaptureMode::Affinity` during the current remote session so detaching the Dock's
/// glass (which moves `rf-glass` to `CaptureMode::Off` once no glass window remains) does not oscillate between glass and solid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RemoteCaptureGuard {
    affinity_latched: bool,
}

impl RemoteCaptureGuard {
    pub const fn new() -> Self {
        Self { affinity_latched: false }
    }

    /// Whether the Dock should temporarily switch to its solid fill so it is not hidden by `WDA_EXCLUDEFROMCAPTURE`.
    pub fn force_plain(&mut self, active_remote: bool, session_exclusion_possible: bool, mode: CaptureMode) -> bool {
        if !active_remote {
            self.affinity_latched = false;
            return false;
        }
        if mode == CaptureMode::Session {
            self.affinity_latched = false;
            return false;
        }
        if mode == CaptureMode::Affinity {
            self.affinity_latched = true;
        }
        !session_exclusion_possible || self.affinity_latched
    }
}

/// Whether this Windows system can keep glass windows out of `rf-glass`'s own capture without `WDA_EXCLUDEFROMCAPTURE`:
/// Windows 11 24H2 or newer with `graphicsCaptureWithoutBorder` allowed. Call off the UI thread.
pub fn session_exclusion_possible() -> bool {
    if crate::osver::build() < WIN11_24H2_BUILD {
        return false;
    }
    use windows::Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus};
    use windows::core::HSTRING;
    matches!(
        AppCapability::Create(&HSTRING::from("graphicsCaptureWithoutBorder")).and_then(|c| c.CheckAccess()),
        Ok(AppCapabilityAccessStatus::Allowed)
    )
}

fn current_session_id() -> u32 {
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    use windows::Win32::System::Threading::GetCurrentProcessId;
    let mut sid = 0u32;
    let _ = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) };
    sid
}

fn is_remote_host_exe(exe: &str) -> bool {
    ANY_SESSION_WORKERS.contains(&exe) || USER_SESSION_WORKERS.contains(&exe) || MULTI_WORKER_HOSTS.contains(&exe)
}

/// The parent of every process. The whole list is asked for only while a program of [`MULTI_WORKER_HOSTS`] runs: it takes the kernel
/// long on a PC with many processes (issue 8499), but it also knows the parent of a service's worker, which cannot be opened from here.
fn parents() -> std::collections::HashMap<u32, u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut out = std::collections::HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        while more {
            out.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            more = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn snapshot_processes() -> Vec<ProcEntry> {
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;

    let hosts: Vec<(u32, String)> = super::identity::process_names()
        .into_iter()
        .map(|(pid, name)| (pid, normalize_exe(&name)))
        .filter(|(_, exe)| is_remote_host_exe(exe))
        .collect();
    let parents = if hosts.iter().any(|(_, exe)| MULTI_WORKER_HOSTS.contains(&exe.as_str())) { parents() } else { Default::default() };
    hosts
        .into_iter()
        .map(|(pid, exe)| {
            let mut session = 0u32;
            let _ = unsafe { ProcessIdToSessionId(pid, &mut session) };
            ProcEntry { pid, ppid: parents.get(&pid).copied().unwrap_or(0), session, exe }
        })
        .collect()
}

/// Checks live system state on a worker thread and returns whether the Dock should force solid fill right now.
pub fn poll(guard: &mut RemoteCaptureGuard) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
    // The capture session with its own exclusion list hides no window from a remote program, whoever is connected: the list of every
    // process on the PC is not worth reading every two seconds then.
    let mode = crate::glass::capture_mode();
    if mode == CaptureMode::Session {
        return guard.force_plain(false, true, mode);
    }
    let sm_remote = unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0;
    let active = if sm_remote {
        true
    } else {
        let our_session = current_session_id();
        let procs = snapshot_processes();
        has_active_remote_host(false, our_session, &procs)
    };
    let exclusion_ok = if active { session_exclusion_possible() } else { false };
    guard.force_plain(active, exclusion_ok, mode)
}

#[cfg(test)]
mod tests {
    use super::{ProcEntry, RemoteCaptureGuard, has_active_remote_host};
    use crate::glass::CaptureMode;

    fn proc(pid: u32, ppid: u32, session: u32, exe: &str) -> ProcEntry {
        ProcEntry { pid, ppid, session, exe: exe.to_ascii_lowercase() }
    }

    #[test]
    fn idle_chrome_remote_desktop_daemons_do_not_trigger_until_a_client_connects() {
        let idle = vec![
            proc(4428, 700, 0, "remoting_host.exe"),
            proc(6640, 4428, 0, "remoting_network.exe"),
            proc(6288, 4428, 0, "remoting_crashpad_handler.exe"),
            proc(17716, 9100, 1, "remoting_native_messaging_host.exe"),
            proc(32752, 17716, 1, "remoting_crashpad_handler.exe"),
        ];
        assert!(!has_active_remote_host(false, 1, &idle), "idle CRD host daemons must leave local glass alone");

        let mut connected = idle.clone();
        connected.push(proc(40120, 4428, 1, "remoting_desktop.exe"));
        assert!(has_active_remote_host(false, 1, &connected), "remoting_desktop.exe marks an active CRD session");

        let mut support = idle;
        support.push(proc(40200, 9100, 1, "remote_assistance_host.exe"));
        assert!(has_active_remote_host(false, 1, &support));
    }

    #[test]
    fn rdp_and_teamviewer_and_quick_assist_count_only_when_active_in_our_session() {
        assert!(has_active_remote_host(true, 1, &[]));

        let tv_idle = vec![
            proc(1200, 700, 0, "teamviewer_service.exe"),
            proc(5400, 3000, 1, "teamviewer.exe"),
        ];
        assert!(!has_active_remote_host(false, 1, &tv_idle));

        let mut tv_other_user = tv_idle.clone();
        tv_other_user.push(proc(8800, 1200, 2, "teamviewer_desktop.exe"));
        assert!(!has_active_remote_host(false, 1, &tv_other_user), "another Windows user session must not touch ours");

        let mut tv_connected = tv_idle;
        tv_connected.push(proc(8801, 1200, 1, "teamviewer_desktop.exe"));
        assert!(has_active_remote_host(false, 1, &tv_connected));

        assert!(has_active_remote_host(false, 1, &[proc(9001, 3000, 1, "quickassist.exe")]));
    }

    #[test]
    fn rustdesk_and_anydesk_ignore_idle_service_and_local_window_but_catch_incoming_workers() {
        // Service + tray + user opening the local RustDesk main window from Explorer (parent 3000 in session 1).
        let rd_local_ui = vec![
            proc(1100, 700, 0, "rustdesk.exe"),
            proc(4100, 1100, 1, "rustdesk.exe"),
            proc(4200, 3000, 1, "rustdesk.exe"),
        ];
        assert!(!has_active_remote_host(false, 1, &rd_local_ui));

        // Incoming connection: session-0 service spawns `--server` and `--cm` into session 1.
        let mut rd_incoming = rd_local_ui;
        rd_incoming.push(proc(4300, 1100, 1, "rustdesk.exe"));
        assert!(has_active_remote_host(false, 1, &rd_incoming));

        // AnyDesk idle service + tray vs incoming `--backend` spawned by session-0 service.
        let ad_idle = vec![
            proc(1500, 700, 0, "anydesk.exe"),
            proc(5100, 1500, 1, "anydesk.exe"),
        ];
        assert!(!has_active_remote_host(false, 1, &ad_idle));
        let mut ad_incoming = ad_idle;
        ad_incoming.push(proc(5200, 1500, 1, "anydesk.exe"));
        assert!(has_active_remote_host(false, 1, &ad_incoming));
    }

    #[test]
    fn guard_avoids_oscillation_when_detaching_glass_turns_capture_mode_off() {
        let mut g = RemoteCaptureGuard::new();

        // Windows 10 / pre-24H2 (no session exclusion): always plain while remote is active, even when mode is Off.
        assert!(!g.force_plain(false, false, CaptureMode::Affinity));
        assert!(g.force_plain(true, false, CaptureMode::Affinity));
        assert!(g.force_plain(true, false, CaptureMode::Off), "must stay plain after glass detaches");
        assert!(!g.force_plain(false, false, CaptureMode::Off), "restores glass on disconnect");

        // Windows 11 24H2+ with healthy WGC session: keeps live glass because WDA_EXCLUDEFROMCAPTURE is not set.
        assert!(!g.force_plain(true, true, CaptureMode::Session));

        // Windows 11 24H2+ that fell back to Affinity (#2609, #5901): latches plain for the whole remote session.
        assert!(g.force_plain(true, true, CaptureMode::Affinity));
        assert!(g.force_plain(true, true, CaptureMode::Off), "latched affinity prevents re-attach loop while remote stays up");
        assert!(!g.force_plain(false, true, CaptureMode::Off), "clears latch once remote disconnects");
        assert!(!g.force_plain(true, true, CaptureMode::Session));
    }

    #[test]
    fn parent_pid_lookup_returns_live_parent_and_filters_host_names() {
        assert!(super::is_remote_host_exe("rustdesk.exe"));
        assert!(super::is_remote_host_exe("remoting_desktop.exe"));
        assert!(!super::is_remote_host_exe("explorer.exe"));
        assert_ne!(super::parents().get(&std::process::id()).copied().unwrap_or(0), 0);
    }
}
