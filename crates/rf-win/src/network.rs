//! Network locations: shares of a server (`\\server` is not listable with FindFirstFile) and the
//! user's network shortcuts. Blocking and potentially slow (SMB timeouts): off the UI thread.

use std::path::{Path, PathBuf};

use windows::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
use windows::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_PRINTQ, STYPE_SPECIAL};
use windows::core::PCWSTR;

use crate::wide::wide;

const MAX_PREFERRED_LENGTH: u32 = u32::MAX;
const ERROR_MORE_DATA: u32 = 234;

/// `\\server` or `\\server\` (no share part) → `Some("server")`.
pub fn server_root(path: &Path) -> Option<String> {
    let s = path.to_str()?;
    let rest = s.strip_prefix(r"\\")?;
    if rest.starts_with('?') || rest.starts_with('.') {
        return None;
    }
    let rest = rest.trim_end_matches('\\');
    (!rest.is_empty() && !rest.contains('\\')).then(|| rest.to_string())
}

/// `\\server\share` or `\\server\share\` (nothing under the share) → `Some("\\server\share")`.
pub fn share_root(path: &Path) -> Option<String> {
    let s = path.to_str()?;
    let rest = s.strip_prefix(r"\\")?.trim_end_matches('\\');
    if rest.starts_with('?') || rest.starts_with('.') {
        return None;
    }
    let (server, share) = rest.split_once('\\')?;
    (!server.is_empty() && !share.is_empty() && !share.contains('\\')).then(|| format!(r"\\{rest}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    pub name: String,
    pub remark: String,
    /// A shared printer (issue 2488), not a folder: it is connected, not entered.
    pub printer: bool,
}

/// Disk and printer shares of `server` (hidden `$` and admin shares excluded). A server that refuses the list to a stranger (a Synology NAS
/// without a session yet) gets one: a connection to its `IPC$` with the credentials Windows keeps for it, or Windows' own sign-in
/// window when it has none, and the list is asked for again. Discussion 737: `\\synology` failed until a share of it had been
/// opened, which made the session; File Explorer connects first the same way.
pub fn shares(server: &str) -> std::io::Result<Vec<Share>> {
    match list_shares(server) {
        Err(e) if connect_ipc(server) => list_shares(server).map_err(|_| e),
        r => r,
    }
}

/// A connection to `\\server\IPC$` (temporary, not remembered), asking for credentials only when Windows has none that work.
fn connect_ipc(server: &str) -> bool {
    use windows::Win32::NetworkManagement::WNet::{CONNECT_INTERACTIVE, CONNECT_TEMPORARY, NETRESOURCEW, RESOURCETYPE_ANY, WNetAddConnection2W};
    let mut remote = wide(format!(r"\\{server}\IPC$"));
    let res = NETRESOURCEW { dwType: RESOURCETYPE_ANY, lpRemoteName: windows::core::PWSTR(remote.as_mut_ptr()), ..Default::default() };
    let rc = unsafe { WNetAddConnection2W(&res, PCWSTR::null(), PCWSTR::null(), CONNECT_TEMPORARY | CONNECT_INTERACTIVE) };
    if rc.0 != 0 {
        log::info!("shares: connecting to {server} failed ({})", rc.0);
    }
    rc.0 == 0
}

/// `Some(is_printer)` for a share type worth listing (a disk or a print queue, not a special or IPC/device share), else `None`.
fn share_kind(ty: u32) -> Option<bool> {
    if ty & STYPE_SPECIAL.0 != 0 {
        return None;
    }
    match ty & !STYPE_SPECIAL.0 {
        t if t == STYPE_DISKTREE.0 => Some(false),
        t if t == STYPE_PRINTQ.0 => Some(true),
        _ => None,
    }
}

fn list_shares(server: &str) -> std::io::Result<Vec<Share>> {
    let w = wide(format!(r"\\{server}"));
    let mut out = Vec::new();
    let mut resume: u32 = 0;
    loop {
        let mut buf: *mut u8 = std::ptr::null_mut();
        let (mut read, mut total) = (0u32, 0u32);
        let rc = unsafe {
            NetShareEnum(PCWSTR(w.as_ptr()), 1, &mut buf, MAX_PREFERRED_LENGTH, &mut read, &mut total, Some(&mut resume))
        };
        if rc != 0 && rc != ERROR_MORE_DATA {
            if !buf.is_null() {
                unsafe { NetApiBufferFree(Some(buf as *const _)) };
            }
            return Err(std::io::Error::from_raw_os_error(rc as i32));
        }
        if !buf.is_null() {
            let items = unsafe { std::slice::from_raw_parts(buf as *const SHARE_INFO_1, read as usize) };
            for it in items {
                // (printer shares too: File Explorer lists them next to the folders, issue 2488)
                let Some(printer) = share_kind(it.shi1_type.0) else { continue };
                let name = unsafe { it.shi1_netname.to_string() }.unwrap_or_default();
                if name.is_empty() || name.ends_with('$') {
                    continue;
                }
                let remark = if it.shi1_remark.is_null() { String::new() } else { unsafe { it.shi1_remark.to_string() }.unwrap_or_default() };
                out.push(Share { name, remark, printer });
            }
            unsafe { NetApiBufferFree(Some(buf as *const _)) };
        }
        if rc != ERROR_MORE_DATA {
            break;
        }
    }
    out.sort_by(|a, b| rf_core::sort::natural_cmp(&a.name, &b.name));
    Ok(out)
}

/// Folders under `%APPDATA%\Microsoft\Windows\Network Shortcuts` ("Add a network location").
/// Each is a folder holding `target.lnk`; returns (display name, target).
pub fn network_shortcuts() -> Vec<(String, PathBuf)> {
    let Some(dir) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Network Shortcuts")) else {
        return Vec::new();
    };
    shortcuts_in(&dir)
}

fn shortcuts_in(dir: &std::path::Path) -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            let lnk = p.join("target.lnk");
            let mut target = crate::shortcut::resolve(&lnk).ok()?.target;
            if target.as_os_str().is_empty() {
                // an FTP site has no path, only an address: without this it was missing from the network locations
                target = crate::shortcut::ftp_address(&lnk)?;
            }
            Some((e.file_name().to_string_lossy().into_owned(), target))
        })
        .collect();
    out.sort_by(|a, b| rf_core::sort::natural_cmp(&a.0, &b.0));
    out
}

/// The network drives the user mapped to come back at every sign-in (`HKCU\Network\<letter>`) that are not connected now, connected
/// again with what Windows remembers for them (no window is shown: a drive whose server is away just stays away). Each letter with
/// the answer (0: connected). Blocks while a server is slow: call off the UI thread.
///
/// WHY (issue 751: with rustyfiles as the Windows shell, a VMware shared folder mapped as Z: was missing and its "network location"
/// led nowhere). Explorer connects them again at every sign-in ("Restoring network connections"); with rustyfiles as the shell,
/// Explorer does not start, so nothing did.
pub fn restore_remembered_drives() -> Vec<(char, u32)> {
    // (in mpr.dll but not in the SDK's import library: looked up at run time)
    type Restore = unsafe extern "system" fn(*mut std::ffi::c_void, *const u16, i32) -> u32;
    let restore: Option<Restore> = unsafe {
        crate::load_system_dll(windows::core::w!("mpr.dll"))
            .ok()
            .and_then(|m| windows::Win32::System::LibraryLoader::GetProcAddress(m, windows::core::s!("WNetRestoreSingleConnectionW")))
            .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Restore>(f))
    };
    let Some(restore) = restore else { return Vec::new() };
    let remembered: Vec<char> = windows_registry::CURRENT_USER
        .open("Network")
        .and_then(|k| k.keys().map(|it| it.filter_map(|n| drive_letter_key(&n)).collect()))
        .unwrap_or_default();
    let present = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
    remembered
        .into_iter()
        .filter(|l| present & (1 << (*l as u32 - 'A' as u32)) == 0)
        .map(|l| {
            let device = wide(format!("{l}:"));
            (l, unsafe { restore(std::ptr::null_mut(), device.as_ptr(), 0) })
        })
        .collect()
}

/// A key under `HKCU\Network` is a drive letter (`Z`); anything else is not a mapped drive.
fn drive_letter_key(name: &str) -> Option<char> {
    let mut chars = name.chars();
    let c = chars.next()?.to_ascii_uppercase();
    (chars.next().is_none() && c.is_ascii_uppercase()).then_some(c)
}

/// Where a folder that the network refused for lack of a sign-in can be signed in to: a mapped drive's letter, or a share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInPlace {
    /// `Z:`: the drive's remembered connection is made again, asking for the name and password.
    Drive(char),
    /// `\\server\share`: a connection to the share, asking for the name and password.
    Share(String),
}

/// The share (`\\server\share`) a UNC path is in, or the letter of a drive path (`Z:\a\b` -> `Z`).
pub fn sign_in_place(path: &Path) -> Option<SignInPlace> {
    let s = path.to_str()?;
    let s = s.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{r}")).unwrap_or_else(|| s.strip_prefix(r"\\?\").unwrap_or(s).to_string());
    if let Some(rest) = s.strip_prefix(r"\\") {
        let mut parts = rest.split('\\').filter(|p| !p.is_empty());
        let (server, share) = (parts.next()?, parts.next()?);
        if server == "?" || server == "." {
            return None;
        }
        return Some(SignInPlace::Share(format!(r"\\{server}\{share}")));
    }
    let b = s.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':').then(|| SignInPlace::Drive(b[0].to_ascii_uppercase() as char))
}

/// Whether a listing failed because the network wants a (another) sign-in: the logon failed (1326), the password is wrong (86) or
/// the connection has no credentials (1244). A drive of a domain whose remembered sign-in is not taken any more answers 1265 ("cannot
/// contact a domain controller"), and Explorer asks there too (issue 7713). `text` is the listing's error as shown
/// ([`crate::listing::ListError`]).
pub fn sign_in_error(text: &str) -> bool {
    [1326u32, 86, 1244, 1265].iter().any(|c| text == crate::listing::ListError::Os(*c).to_string())
}

/// Whether the folder at `path` should ask for a sign in after the listing error `text`.
/// The refusals above count. Access denied inside a hidden share such as `\\remotePC\c$` counts too.
/// An admin share belongs to the administrators of that PC. The current sign in is often refused there
/// while another name would be let in.
/// Explorer asks for that name (issue 2587). Access denied in an ordinary share stays a plain refusal.
pub fn sign_in_wanted(path: &Path, text: &str) -> bool {
    if sign_in_error(text) {
        return true;
    }
    // A remembered mapping that is not connected (its letter is not in the system yet) is connected on open, as Explorer does for
    // a drive with a red cross (issues 2294 and 5215): whatever the listing answered, the sign in below restores it.
    if let Some(SignInPlace::Drive(letter)) = sign_in_place(path) {
        if crate::drives::waiting_mapping(letter) {
            return true;
        }
    }
    if text != crate::listing::ListError::AccessDenied.to_string() {
        return false;
    }
    match sign_in_place(path) {
        Some(SignInPlace::Share(share)) => share.rsplit('\\').next().is_some_and(|name| name.ends_with('$')),
        _ => false,
    }
}

/// Windows' own sign-in window for the place a refused network folder is in, and the connection made with what is typed there. True
/// when it is connected now. Blocks until the window is answered: call it off the UI thread.
///
/// WHY (issue 2294: a network drive answered "Listing error (code 1326)" and nothing asked for a name and password; Explorer asks).
/// Only for a local drive letter that is a network drive: a share's own folder never needs it.
pub fn sign_in(place: &SignInPlace) -> bool {
    use windows::Win32::NetworkManagement::WNet::{CONNECT_INTERACTIVE, CONNECT_PROMPT, CONNECT_TEMPORARY, NETRESOURCEW, RESOURCETYPE_DISK, WNetAddConnection2W};
    match place {
        SignInPlace::Drive(letter) => {
            // (in mpr.dll but not in the SDK's import library: looked up at run time, as in `restore_remembered_drives`)
            type Restore = unsafe extern "system" fn(*mut std::ffi::c_void, *const u16, i32) -> u32;
            let restore: Option<Restore> = unsafe {
                crate::load_system_dll(windows::core::w!("mpr.dll"))
                    .ok()
                    .and_then(|m| windows::Win32::System::LibraryLoader::GetProcAddress(m, windows::core::s!("WNetRestoreSingleConnectionW")))
                    .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Restore>(f))
            };
            let Some(restore) = restore else { return false };
            let device = wide(format!("{letter}:"));
            // (TRUE: Windows may show its sign-in window)
            let rc = unsafe { restore(std::ptr::null_mut(), device.as_ptr(), 1) };
            log::info!("network: signing in to {letter}: answered {rc}");
            rc == 0
        }
        SignInPlace::Share(share) => {
            let mut remote = wide(share);
            let res = NETRESOURCEW { dwType: RESOURCETYPE_DISK, lpRemoteName: windows::core::PWSTR(remote.as_mut_ptr()), ..Default::default() };
            let rc = unsafe { WNetAddConnection2W(&res, PCWSTR::null(), PCWSTR::null(), CONNECT_TEMPORARY | CONNECT_INTERACTIVE | CONNECT_PROMPT) };
            log::info!("network: signing in to {share}: answered {}", rc.0);
            rc.0 == 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_folder_is_signed_in_at_its_share_or_its_drive() {
        assert_eq!(sign_in_place(Path::new(r"\\nas\media\films\2026")), Some(SignInPlace::Share(r"\\nas\media".into())));
        assert_eq!(sign_in_place(Path::new(r"\\?\UNC\nas\media\x")), Some(SignInPlace::Share(r"\\nas\media".into())));
        assert_eq!(sign_in_place(Path::new(r"\\nas")), None, "a server alone is no share");
        assert_eq!(sign_in_place(Path::new(r"z:\work")), Some(SignInPlace::Drive('Z')));
        assert_eq!(sign_in_place(Path::new(r"\\?\Z:\work")), Some(SignInPlace::Drive('Z')));
    }

    #[test]
    fn only_a_sign_in_refusal_asks_for_one() {
        use crate::listing::ListError;
        assert!(sign_in_error(&ListError::Os(1326).to_string()));
        assert!(sign_in_error(&ListError::Os(86).to_string()));
        assert!(sign_in_error(&ListError::Os(1244).to_string()));
        assert!(sign_in_error(&ListError::Os(1265).to_string())); // issue 7713
        assert!(!sign_in_error(&ListError::Os(87).to_string()));
        assert!(!sign_in_error(&ListError::AccessDenied.to_string()));
        assert!(!sign_in_error(&ListError::NetworkPath.to_string()));
    }

    #[test]
    fn access_denied_in_an_admin_share_asks_for_a_sign_in() {
        use crate::listing::ListError;
        let denied = ListError::AccessDenied.to_string();
        assert!(sign_in_wanted(Path::new(r"\\remotePC\c$"), &denied));
        assert!(sign_in_wanted(Path::new(r"\\remotePC\c$\Users"), &denied));
        assert!(!sign_in_wanted(Path::new(r"\\nas\media"), &denied));
        assert!(!sign_in_wanted(Path::new(r"C:\Users"), &denied));
        assert!(sign_in_wanted(Path::new(r"\\nas\media"), &ListError::Os(1326).to_string()));
    }

    #[test]
    fn server_root_parsing() {
        assert_eq!(server_root(Path::new(r"\\nas")), Some("nas".into()));
        assert_eq!(server_root(Path::new(r"\\nas\")), Some("nas".into()));
        assert_eq!(server_root(Path::new(r"\\nas\share")), None);
        assert_eq!(server_root(Path::new(r"\\?\C:\x")), None);
        assert_eq!(server_root(Path::new(r"C:\x")), None);
    }

    #[test]
    fn a_share_is_told_from_its_server_and_from_a_folder_in_it() {
        assert_eq!(share_root(Path::new(r"\\nas\media")).as_deref(), Some(r"\\nas\media"));
        assert_eq!(share_root(Path::new(r"\\192.0.2.7\my files\")).as_deref(), Some(r"\\192.0.2.7\my files"));
        for other in [r"\\nas", r"\\nas\", r"\\nas\media\films", r"\\?\C:\x", r"\\.\pipe\x", r"C:\", r"C:\x"] {
            assert_eq!(share_root(Path::new(other)), None, "{other}");
        }
    }

    #[test]
    fn an_ftp_site_added_in_windows_is_listed() {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
        use windows::Win32::UI::Shell::{ILFree, IShellLinkW, SHParseDisplayName, ShellLink};
        use windows::core::{Interface, PCWSTR, w};
        crate::shell::ensure_com();
        let dir = std::env::temp_dir().join(format!("rf-netloc-{}", std::process::id()));
        let place = dir.join("Phone");
        std::fs::create_dir_all(&place).unwrap();
        unsafe {
            let mut pidl = std::ptr::null_mut();
            SHParseDisplayName(w!("ftp://192.0.2.1/"), None, &mut pidl, 0, None).unwrap();
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetIDList(pidl).unwrap();
            ILFree(Some(pidl));
            let to = crate::wide::wide(place.join("target.lnk"));
            link.cast::<IPersistFile>().unwrap().Save(PCWSTR(to.as_ptr()), true).unwrap();
        }
        let plain = crate::shortcut::resolve(&place.join("target.lnk")).unwrap().target;
        let got = shortcuts_in(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        eprintln!("GetPath gave {plain:?}, listed {got:?}");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "Phone");
        assert!(got[0].1.to_string_lossy().trim_end_matches('/').eq_ignore_ascii_case("ftp://192.0.2.1"), "{got:?}");
    }

    #[test]
    fn local_shares() {
        // localhost always answers (may legitimately be empty without user shares)
        let r = shares("localhost");
        assert!(r.is_ok(), "{r:?}");
        eprintln!("{:?}", r.unwrap());
        eprintln!("{:?}", network_shortcuts());
    }
}

/// Windows' own "Map network drive" dialog (drive letter, folder, reconnect at sign-in,
/// other credentials). Modal to `owner`; returns when it closes.
pub fn map_drive_dialog(owner: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::NetworkManagement::WNet::{RESOURCETYPE_DISK, WNetConnectionDialog};
    // SAFETY: plain Win32 dialog call on a valid (or null) owner window
    unsafe {
        let _ = WNetConnectionDialog(HWND(owner as *mut _), RESOURCETYPE_DISK.0);
    }
}

/// The same dialog with `share` (`\\server\share`) already in its folder box: only the drive letter is left to choose (issue 1666,
/// where the address of a NAS had to be typed again for every drive).
pub fn map_share_dialog(owner: isize, share: &str) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::NetworkManagement::WNet::{CONNECTDLGSTRUCTW, NETRESOURCEW, RESOURCETYPE_DISK, WNetConnectionDialog1W};
    use windows::core::PWSTR;
    let mut remote = wide(share);
    let mut resource = NETRESOURCEW { dwType: RESOURCETYPE_DISK, lpRemoteName: PWSTR(remote.as_mut_ptr()), ..Default::default() };
    let mut dialog = CONNECTDLGSTRUCTW {
        cbStructure: size_of::<CONNECTDLGSTRUCTW>() as u32,
        hwndOwner: HWND(owner as *mut _),
        lpConnRes: &mut resource,
        ..Default::default()
    };
    // SAFETY: the structures and the name they point to outlive the call, which returns when the dialog closes
    unsafe {
        let _ = WNetConnectionDialog1W(&mut dialog);
    }
}

/// Windows' "Disconnect network drive" dialog.
pub fn disconnect_drive_dialog(owner: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::NetworkManagement::WNet::{RESOURCETYPE_DISK, WNetDisconnectDialog};
    // SAFETY: plain Win32 dialog call on a valid (or null) owner window
    unsafe {
        let _ = WNetDisconnectDialog(Some(HWND(owner as *mut _)), RESOURCETYPE_DISK.0);
    }
}


/// What a network link is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkType {
    Wifi,
    Ethernet,
    Other,
}

/// The link this machine reaches the network over: its kind and rate in Mbit/s (Wi-Fi's current transmit rate, Ethernet's link
/// speed). The interface is the routing table's best one toward an outside address; nothing is sent. None without a route or a rate.
pub fn lan_link() -> Option<(LinkType, u32)> {
    use windows::Win32::NetworkManagement::IpHelper::{GetBestInterface, GetIfEntry2, MIB_IF_ROW2};
    let mut index = 0u32;
    if unsafe { GetBestInterface(u32::from_ne_bytes([8, 8, 8, 8]), &mut index) } != 0 {
        return None;
    }
    let mut row = MIB_IF_ROW2 { InterfaceIndex: index, ..Default::default() };
    unsafe { GetIfEntry2(&mut row) }.ok().ok()?;
    // IF_TYPE_IEEE80211, IF_TYPE_ETHERNET_CSMACD
    let kind = match row.Type {
        71 => LinkType::Wifi,
        6 => LinkType::Ethernet,
        _ => LinkType::Other,
    };
    let bps = row.TransmitLinkSpeed;
    (bps != u64::MAX && bps >= 1_000_000).then(|| (kind, (bps / 1_000_000).min(u64::from(u32::MAX)) as u32))
}

#[cfg(test)]
mod remembered_tests {
    #[test]
    fn only_a_single_letter_key_is_a_mapped_drive() {
        assert_eq!(super::drive_letter_key("Z"), Some('Z'));
        assert_eq!(super::drive_letter_key("z"), Some('Z'));
        assert_eq!(super::drive_letter_key("ZZ"), None);
        assert_eq!(super::drive_letter_key(""), None);
        assert_eq!(super::drive_letter_key("1"), None);
    }

    /// Reads the user's real list and connects nothing that is already there (here: none or all present). Never panics.
    #[test]
    fn restoring_with_nothing_missing_does_nothing() {
        let present = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
        for (l, _) in super::restore_remembered_drives() {
            assert_eq!(present & (1 << (l as u32 - 'A' as u32)), 0, "{l}: was there already and was asked again");
        }
    }
}

#[cfg(test)]
mod share_tests {
    use super::*;

    #[test]
    fn disk_and_printer_shares_are_listed_others_not() {
        assert_eq!(share_kind(0), Some(false));
        assert_eq!(share_kind(1), Some(true));
        assert_eq!(share_kind(0x8000_0000), None); // special (admin) share
        assert_eq!(share_kind(0x8000_0001), None);
        assert_eq!(share_kind(2), None); // device
        assert_eq!(share_kind(3), None); // IPC
    }
}

/// The Windows windows the Network menu starts (a right click on Network in the sidebar).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetCmd {
    /// What File Explorer's Network > Properties opens.
    SharingCenter,
    /// The adapters list (Network Connections).
    Adapters,
    /// Settings > Network & internet.
    Settings,
    /// Settings > Advanced sharing settings (the `control.exe ... /page` form opens nothing on Windows 11).
    AdvancedSharing,
    /// The "Add a network location" wizard: where an FTP site is added.
    AddLocation,
}

/// The program and arguments that start `c`. Pure, so a test can hold the table.
pub fn net_command_line(c: NetCmd) -> (&'static str, &'static [&'static str]) {
    match c {
        NetCmd::SharingCenter => ("control.exe", &["/name", "Microsoft.NetworkAndSharingCenter"]),
        NetCmd::Adapters => ("control.exe", &["ncpa.cpl"]),
        NetCmd::Settings => ("explorer.exe", &["ms-settings:network"]),
        NetCmd::AdvancedSharing => ("explorer.exe", &["ms-settings:network-advancedsharing"]),
        NetCmd::AddLocation => ("rundll32.exe", &["shwebsvc.dll,AddNetPlaceRunDll"]),
    }
}

/// Starts `c` and returns at once: the program runs on its own, a thread only waits for it to end (so it is not left a zombie).
pub fn run_net_command(c: NetCmd) {
    let (program, args) = net_command_line(c);
    // (by its full path: by the name alone a program of that name beside ours would be started. Explorer is not in System32)
    let system = crate::dock::taskmgr::system_dir();
    let path = if program == "explorer.exe" { system.parent().unwrap_or(&system).join(program) } else { system.join(program) };
    std::thread::spawn(move || match std::process::Command::new(path).args(args).spawn() {
        Ok(mut child) => {
            let _ = child.wait();
        }
        Err(e) => log::warn!("network menu: {program} {args:?}: {e}"),
    });
}

#[cfg(test)]
mod net_command_tests {
    use super::*;

    #[test]
    fn every_network_command_has_its_own_line() {
        let all = [NetCmd::SharingCenter, NetCmd::Adapters, NetCmd::Settings, NetCmd::AdvancedSharing, NetCmd::AddLocation];
        let lines: Vec<_> = all.iter().map(|c| net_command_line(*c)).collect();
        for (i, a) in lines.iter().enumerate() {
            assert!(!a.0.is_empty());
            for b in &lines[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(net_command_line(NetCmd::SharingCenter), ("control.exe", &["/name", "Microsoft.NetworkAndSharingCenter"][..]));
        assert_eq!(net_command_line(NetCmd::AdvancedSharing).1, &["ms-settings:network-advancedsharing"]);
        assert_eq!(net_command_line(NetCmd::AddLocation).1, &["shwebsvc.dll,AddNetPlaceRunDll"]);
    }
}
