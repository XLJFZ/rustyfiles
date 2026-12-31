//! Running a clicked toast notification's own activation (issues 6479, 6481).
//!
//! WinRT's `UserNotificationListener` exposes only a toast's visible `ToastGeneric` text elements, not its `<toast launch="..."
//! activationType="...">` attributes or the sender's COM `CustomActivator`. Clicking a toast used to ignore its payload and simply
//! focus or start the app without arguments, which opened Snipping Tool blank (#6479, whose toast uses `activationType="protocol"`
//! with `ms-screensketch:edit?...`) and did nothing for system cloud-download toasts (#6481, `Windows.System.AppInitiatedDownload`,
//! which has no window or AppsFolder entry and relies on its registered `CustomActivator` COM handler).
//!
//! When the user clicks a notification (never during polling, avoiding issue 824), this module reads that single toast's XML payload
//! from Windows' notification database (`%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`) in read-only mode via
//! Windows' built-in `winsqlite3.dll`, then dispatches:
//! 1. `activationType="protocol"` with a safe protocol URI -> opens the URI through `ShellExecuteExW` on the STA shell thread.
//! 2. Sender's registered `CustomActivator` (`INotificationActivationCallback::Activate`) for non-protocol toasts.
//!    It is looked up in the registry and, for programs that name it there only, on their Start menu shortcut.
//! 3. Packaged app with non-empty foreground `launch` arguments -> `IApplicationActivationManager::ActivateApplication`.
//!
//! PRIVACY: A toast's XML and `launch` string belong to the user and are never logged.

use std::ffi::{CString, c_char, c_int, c_void};
use std::fmt;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetProcAddress;
use windows::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, PCSTR, PCWSTR, s, w};

use super::hint::notifications_dir;
use crate::wide::wide;

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_DONE: c_int = 101;
const SQLITE_OPEN_READONLY: c_int = 1;
const BUSY_TIMEOUT_MS: c_int = 200;

/// How a toast asks Windows to activate it when clicked (`<toast activationType="...">`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationType {
    /// Default activation: activates the app or its registered `CustomActivator` in the foreground.
    Foreground,
    /// Launches the `launch` attribute as a protocol URI (e.g. `ms-screensketch:edit?...`).
    Protocol,
    /// Background task or `CustomActivator` activation.
    Background,
    /// System-handled activation (`snooze` / `dismiss`).
    System,
    /// Any other unrecognised value.
    Other,
}

/// Parsed `<toast>` activation attributes from Windows' notification database.
#[derive(Clone, PartialEq, Eq)]
pub struct ToastLaunch {
    pub launch: String,
    pub activation_type: ActivationType,
}

impl fmt::Debug for ToastLaunch {
    /// Never prints the user's launch payload so it cannot leak into logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ToastLaunch {{ activation_type: {:?}, launch_len: {} }}", self.activation_type, self.launch.len())
    }
}

/// The XML text of a payload as `wpndatabase.db` stores it, `None` when it is empty or not UTF-8.
pub(super) fn toast_xml(payload: &[u8]) -> Option<&str> {
    let end = payload.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let text = std::str::from_utf8(&payload[..end]).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    (!text.is_empty()).then_some(text)
}

/// Extracts `launch` and `activationType` from a raw UTF-8 toast XML payload stored in `wpndatabase.db`.
pub fn parse_toast_xml(payload: &[u8]) -> Option<ToastLaunch> {
    let doc = roxmltree::Document::parse(toast_xml(payload)?).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name("toast") {
        return None;
    }
    let launch = root.attribute("launch").unwrap_or_default().to_string();
    let activation_type = match root.attribute("activationType").map(str::trim) {
        None | Some("") => ActivationType::Foreground,
        Some(s) if s.eq_ignore_ascii_case("foreground") => ActivationType::Foreground,
        Some(s) if s.eq_ignore_ascii_case("protocol") => ActivationType::Protocol,
        Some(s) if s.eq_ignore_ascii_case("background") => ActivationType::Background,
        Some(s) if s.eq_ignore_ascii_case("system") => ActivationType::System,
        Some(_) => ActivationType::Other,
    };
    Some(ToastLaunch { launch, activation_type })
}

/// Validates that `uri` is a safe protocol URI suitable for `ShellExecuteExW` (rejects drive paths, UNC paths,
/// control/whitespace characters, and local/dangerous schemes such as `file:` or `ms-msdt:`).
pub fn is_safe_protocol_uri(uri: &str) -> bool {
    if uri.is_empty() || uri.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let Some(colon) = uri.find(':') else { return false };
    let scheme = &uri[..colon];
    // Require at least 2 characters so Windows drive paths (`C:\...`, `C:/...`) are always rejected.
    if scheme.len() < 2 {
        return false;
    }
    let mut bytes = scheme.bytes();
    if !bytes.next().is_some_and(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    if !bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
        return false;
    }
    !matches!(
        scheme.to_ascii_lowercase().as_str(),
        "file"
            | "ms-msdt"
            | "search-ms"
            | "search"
            | "shell"
            | "javascript"
            | "vbscript"
            | "data"
            | "ms-its"
            | "its"
            | "mk"
            | "mhtml"
            | "res"
            | "hcp"
            | "ms-cxh"
    )
}

/// Parses a Windows GUID string in `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}` or bare hyphenated form.
pub fn parse_guid(text: &str) -> Option<GUID> {
    let s = text.trim();
    let s = if let Some(inner) = s.strip_prefix('{') {
        inner.strip_suffix('}')?
    } else {
        s
    };
    let b = s.as_bytes();
    // (cut by bytes below: a letter of more than one, in a broken registration, would end the program)
    if !s.is_ascii() || b.len() != 36 || b[8] != b'-' || b[13] != b'-' || b[18] != b'-' || b[23] != b'-' {
        return None;
    }
    let data1 = u32::from_str_radix(&s[0..8], 16).ok()?;
    let data2 = u16::from_str_radix(&s[9..13], 16).ok()?;
    let data3 = u16::from_str_radix(&s[14..18], 16).ok()?;
    let mut data4 = [0u8; 8];
    data4[0] = u8::from_str_radix(&s[19..21], 16).ok()?;
    data4[1] = u8::from_str_radix(&s[21..23], 16).ok()?;
    for i in 0..6 {
        let start = 24 + i * 2;
        data4[2 + i] = u8::from_str_radix(&s[start..start + 2], 16).ok()?;
    }
    Some(GUID::from_values(data1, data2, data3, data4))
}

// ------------------------------------------------------------------ winsqlite3.dll (read-only: the lookup on click, and the list in `store`)

type FnOpenV2 = unsafe extern "system" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type FnClose = unsafe extern "system" fn(*mut c_void) -> c_int;
type FnBusyTimeout = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;
type FnPrepareV2 = unsafe extern "system" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int;
type FnBindInt64 = unsafe extern "system" fn(*mut c_void, c_int, i64) -> c_int;
type FnStep = unsafe extern "system" fn(*mut c_void) -> c_int;
type FnColumnBlob = unsafe extern "system" fn(*mut c_void, c_int) -> *const c_void;
type FnColumnBytes = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;
type FnColumnInt64 = unsafe extern "system" fn(*mut c_void, c_int) -> i64;
type FnColumnText = unsafe extern "system" fn(*mut c_void, c_int) -> *const u8;
type FnFinalize = unsafe extern "system" fn(*mut c_void) -> c_int;

struct SqliteApi {
    open_v2: FnOpenV2,
    close: FnClose,
    busy_timeout: FnBusyTimeout,
    prepare_v2: FnPrepareV2,
    bind_int64: FnBindInt64,
    step: FnStep,
    column_blob: FnColumnBlob,
    column_bytes: FnColumnBytes,
    column_int64: FnColumnInt64,
    column_text: FnColumnText,
    finalize: FnFinalize,
}

/// Loads Windows' built-in `winsqlite3.dll` from System32 once and resolves the read-only query entry points.
fn sqlite_api() -> Option<&'static SqliteApi> {
    static API: OnceLock<Option<SqliteApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let dll = crate::load_system_dll(w!("winsqlite3.dll")).ok()?;
        let sym = |name: PCSTR| GetProcAddress(dll, name);
        let api = (|| {
            Some(SqliteApi {
                open_v2: std::mem::transmute::<_, FnOpenV2>(sym(s!("sqlite3_open_v2"))?),
                close: std::mem::transmute::<_, FnClose>(sym(s!("sqlite3_close_v2")).or_else(|| sym(s!("sqlite3_close")))?),
                busy_timeout: std::mem::transmute::<_, FnBusyTimeout>(sym(s!("sqlite3_busy_timeout"))?),
                prepare_v2: std::mem::transmute::<_, FnPrepareV2>(sym(s!("sqlite3_prepare_v2"))?),
                bind_int64: std::mem::transmute::<_, FnBindInt64>(sym(s!("sqlite3_bind_int64"))?),
                step: std::mem::transmute::<_, FnStep>(sym(s!("sqlite3_step"))?),
                column_blob: std::mem::transmute::<_, FnColumnBlob>(sym(s!("sqlite3_column_blob"))?),
                column_bytes: std::mem::transmute::<_, FnColumnBytes>(sym(s!("sqlite3_column_bytes"))?),
                column_int64: std::mem::transmute::<_, FnColumnInt64>(sym(s!("sqlite3_column_int64"))?),
                column_text: std::mem::transmute::<_, FnColumnText>(sym(s!("sqlite3_column_text"))?),
                finalize: std::mem::transmute::<_, FnFinalize>(sym(s!("sqlite3_finalize"))?),
            })
        })();
        if api.is_none() {
            let _ = FreeLibrary(dll);
        }
        api
    })
    .as_ref()
}

struct DbGuard {
    api: &'static SqliteApi,
    db: *mut c_void,
}

impl Drop for DbGuard {
    fn drop(&mut self) {
        if !self.db.is_null() {
            unsafe {
                (self.api.close)(self.db);
            }
        }
    }
}

struct StmtGuard {
    api: &'static SqliteApi,
    stmt: *mut c_void,
}

impl Drop for StmtGuard {
    fn drop(&mut self) {
        if !self.stmt.is_null() {
            unsafe {
                (self.api.finalize)(self.stmt);
            }
        }
    }
}

/// An SQLite database opened for reading only.
pub(super) struct ReadOnlyDb(DbGuard);

impl ReadOnlyDb {
    pub(super) fn open(db_path: &Path) -> Option<ReadOnlyDb> {
        let api = sqlite_api()?;
        let path_c = CString::new(db_path.to_str()?).ok()?;
        let mut db = std::ptr::null_mut();
        // SAFETY: `path_c` is NUL-terminated UTF-8; `db` is always closed by `DbGuard` even if open fails.
        let rc = unsafe { (api.open_v2)(path_c.as_ptr(), &mut db, SQLITE_OPEN_READONLY, std::ptr::null()) };
        let db_guard = DbGuard { api, db };
        if rc != SQLITE_OK || db_guard.db.is_null() {
            return None;
        }
        unsafe {
            (api.busy_timeout)(db_guard.db, BUSY_TIMEOUT_MS);
        }
        Some(ReadOnlyDb(db_guard))
    }

    /// Runs `sql` (with `arg` as `?1`) and gives each row to `row`. `None` when it cannot be run or breaks off before the last row.
    pub(super) fn each(&self, sql: &str, arg: Option<i64>, mut row: impl FnMut(&DbRow)) -> Option<()> {
        let DbGuard { api, db } = &self.0;
        let sql = CString::new(sql).ok()?;
        let mut stmt = std::ptr::null_mut();
        // SAFETY: `sql` is NUL-terminated UTF-8; `stmt` is finalized before the database closes, which `self` keeps open.
        let rc = unsafe { (api.prepare_v2)(*db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) };
        let stmt = StmtGuard { api, stmt };
        if rc != SQLITE_OK || stmt.stmt.is_null() {
            return None;
        }
        // SAFETY: `stmt` is a live statement of this thread for the whole loop.
        unsafe {
            if let Some(arg) = arg
                && (api.bind_int64)(stmt.stmt, 1, arg) != SQLITE_OK
            {
                return None;
            }
            loop {
                match (api.step)(stmt.stmt) {
                    SQLITE_ROW => row(&DbRow(&stmt)),
                    SQLITE_DONE => return Some(()),
                    _ => return None,
                }
            }
        }
    }
}

/// The row a statement stands on. Only [`ReadOnlyDb::each`] makes one, so its columns can be read.
pub(super) struct DbRow<'a>(&'a StmtGuard);

impl DbRow<'_> {
    pub(super) fn int(&self, column: c_int) -> i64 {
        // SAFETY: the statement stands on a row (see the type).
        unsafe { (self.0.api.column_int64)(self.0.stmt, column) }
    }

    pub(super) fn bytes(&self, column: c_int) -> Vec<u8> {
        // SAFETY: as above; the pointer is good for `column_bytes` bytes until the next step, and they are copied here.
        unsafe { self.copy((self.0.api.column_blob)(self.0.stmt, column) as *const u8, column) }
    }

    /// Empty for NULL.
    pub(super) fn text(&self, column: c_int) -> String {
        // SAFETY: as above; `column_text` is asked before `column_bytes`, which then counts the UTF-8 bytes.
        let bytes = unsafe { self.copy((self.0.api.column_text)(self.0.stmt, column), column) };
        String::from_utf8_lossy(&bytes).into_owned()
    }

    unsafe fn copy(&self, ptr: *const u8, column: c_int) -> Vec<u8> {
        unsafe {
            let len = (self.0.api.column_bytes)(self.0.stmt, column);
            if ptr.is_null() || len <= 0 { Vec::new() } else { std::slice::from_raw_parts(ptr, len as usize).to_vec() }
        }
    }
}

/// Reads and parses the XML payload of toast `id` from the SQLite database at `db_path` in read-only mode.
fn read_launch_from_db(db_path: &Path, id: u32) -> Option<ToastLaunch> {
    let mut launch = None;
    ReadOnlyDb::open(db_path)?.each("SELECT Payload FROM Notification WHERE Id = ?1 AND Type = 'toast' LIMIT 1", Some(i64::from(id)), |r| {
        launch = parse_toast_xml(&r.bytes(0));
    })?;
    launch
}

/// Reads the `<toast>` activation attributes for notification `id` from Windows' live `wpndatabase.db`.
fn read_launch(id: u32) -> Option<ToastLaunch> {
    let db_path = notifications_dir()?.join("wpndatabase.db");
    read_launch_from_db(&db_path, id)
}

// ------------------------------------------------------------------ CustomActivator (COM) & protocol launch

/// Looks up a registered `CustomActivator` CLSID for `app_id` under `root\prefix\<app_id>`.
fn read_custom_activator_from(root: &windows_registry::Key, prefix: &str, app_id: &str) -> Option<GUID> {
    if app_id.is_empty() || app_id.contains(['\\', '\0']) {
        return None;
    }
    let subkey = format!(r"{prefix}\{app_id}");
    let value = root.open(&subkey).ok()?.get_string("CustomActivator").ok()?;
    parse_guid(&value)
}

/// Looks up the `CustomActivator` COM CLSID registered for `app_id` in HKCU then HKLM.
pub fn custom_activator_clsid(app_id: &str) -> Option<GUID> {
    let app_id = app_id.trim();
    read_custom_activator_from(windows_registry::CURRENT_USER, r"Software\Classes\AppUserModelId", app_id)
        .or_else(|| read_custom_activator_from(windows_registry::LOCAL_MACHINE, r"SOFTWARE\Classes\AppUserModelId", app_id))
}

/// The handler a desktop program names on its Start menu shortcut and nowhere else (`System.AppUserModel.ToastActivatorCLSID`), as
/// Chrome, Edge and Discord do. The first of `links` that is `app_id`'s and has one. Reads files: only on a click.
fn shortcut_activator(app_id: &str, links: impl IntoIterator<Item = std::path::PathBuf>) -> Option<GUID> {
    crate::shell::ensure_com();
    links.into_iter().find_map(|link| activator_of_link(&link, app_id))
}

/// The notification handler the shortcut `link` names, when it is one of `app_id`.
fn activator_of_link(link: &Path, app_id: &str) -> Option<GUID> {
    use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_ToastActivatorCLSID};
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoTaskMemFree, IPersistFile, STGM_READ};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::Interface;
    let path = wide(link);
    // SAFETY: COM is ready on this thread (`shortcut_activator`); `path` is NUL-terminated and outlives `Load`; each string is freed once.
    unsafe {
        let shell_link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell_link.cast::<IPersistFile>().ok()?.Load(PCWSTR(path.as_ptr()), STGM_READ).ok()?;
        let store: IPropertyStore = shell_link.cast().ok()?;
        let text = |key| {
            let v = store.GetValue(key).ok()?;
            let p = PropVariantToStringAlloc(&v).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        };
        if !text(&PKEY_AppUserModel_ID)?.eq_ignore_ascii_case(app_id) {
            return None;
        }
        parse_guid(&text(&PKEY_AppUserModel_ToastActivatorCLSID)?)
    }
}

#[repr(C)]
struct NotificationUserInputData {
    key: PCWSTR,
    value: PCWSTR,
}

#[windows::core::interface("53E31837-6600-4A81-9395-75CFFE746F94")]
unsafe trait INotificationActivationCallback: IUnknown {
    unsafe fn activate(
        &self,
        app_user_model_id: PCWSTR,
        invoked_args: PCWSTR,
        data: *const NotificationUserInputData,
        count: u32,
    ) -> HRESULT;
}

/// Invokes a notification sender's out-of-process COM `CustomActivator` (`INotificationActivationCallback::Activate`)
/// on a thread of its own, with a 15-second limit so an unresponsive sender cannot hang the worker or block removal. Not on the shell
/// thread: a sender that never answers would keep it, and every program the Dock opens is started there.
fn invoke_custom_activator(clsid: &GUID, app_id: &str, launch: &str) -> bool {
    crate::look::win::allow_any_foreground();
    let clsid = *clsid;
    let app_id = app_id.to_string();
    let launch = launch.to_string();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let started = std::thread::Builder::new().name("rf-toast-activate".into()).spawn(move || {
        let aumid = wide(&app_id);
        let args = wide(&launch);
        // SAFETY: COM is initialised on this thread for the call and released after it; `aumid` and `args` are NUL-terminated and
        // outlive `activate`. `CLSCTX_LOCAL_SERVER` only, so third-party DLLs are never loaded into the Dock's own process. The error
        // becomes a plain `i32` before COM goes, so that no COM pointer outlives it.
        let result = unsafe {
            let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let result = CoCreateInstance::<_, INotificationActivationCallback>(&clsid, None, CLSCTX_LOCAL_SERVER)
                .and_then(|cb| cb.activate(PCWSTR(aumid.as_ptr()), PCWSTR(args.as_ptr()), std::ptr::null(), 0).ok())
                .map_err(|e| e.code().0);
            if init.is_ok() {
                CoUninitialize();
            }
            result
        };
        let _ = tx.send(result);
    });
    let result: Option<Result<(), i32>> = started.ok().and_then(|_| rx.recv_timeout(Duration::from_secs(15)).ok());
    match result {
        Some(Ok(())) => true,
        Some(Err(code)) => {
            log::debug!("notifications: CustomActivator failed: {code:#010x}");
            false
        }
        None => {
            log::debug!("notifications: CustomActivator did not answer in time");
            false
        }
    }
}

/// Opens a validated protocol URI through `ShellExecuteExW` on the STA shell thread without `SEE_MASK_INVOKEIDLIST`.
fn open_protocol_uri(uri: &str) -> bool {
    crate::look::win::allow_any_foreground();
    let uri = uri.to_string();
    let result = crate::sta::call_first(Duration::from_secs(15), move || {
        crate::shell::ensure_com();
        let file = wide(&uri);
        let (mon_mask, monitor) = crate::shell::launch_monitor();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: mon_mask | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            Anonymous: monitor,
            ..Default::default()
        };
        // SAFETY: `file` is NUL-terminated and outlives `ShellExecuteExW`; `cbSize` matches the struct.
        unsafe { ShellExecuteExW(&mut info) }
    });
    match result {
        Some(Ok(())) => true,
        Some(Err(e)) => {
            log::debug!("notifications: protocol activation failed: {:#010x}", e.code().0);
            false
        }
        None => {
            log::debug!("notifications: protocol activation timed out on shell thread");
            false
        }
    }
}

/// Runs the toast's own activation action for notification `id` of `app_id`, returning `true` when handled.
/// Call off the UI thread BEFORE removing the notification from Windows so its payload can still be read.
pub fn activate_toast(id: u32, app_id: &str) -> bool {
    let app_id = app_id.trim();
    if app_id.is_empty() {
        return false;
    }
    let info = read_launch(id);

    // 1. Protocol activation (e.g. Snipping Tool's `ms-screensketch:edit?...`, issue 6479).
    if let Some(info) = &info
        && info.activation_type == ActivationType::Protocol
        && is_safe_protocol_uri(&info.launch)
    {
        if let Some(family) = crate::plm::family_of_aumid(app_id).or_else(|| crate::plm::family_of_link(&info.launch)) {
            crate::plm::after_launch(family);
        }
        if open_protocol_uri(&info.launch) {
            return true;
        }
    }

    // 2. Registered COM CustomActivator (e.g. Cloud Files "Automatic file downloads", issue 6481).
    let allow_custom = info
        .as_ref()
        .is_none_or(|i| matches!(i.activation_type, ActivationType::Foreground | ActivationType::Background));
    if allow_custom && let Some(clsid) = custom_activator_clsid(app_id) {
        let launch = info.as_ref().map_or("", |i| i.launch.as_str());
        if invoke_custom_activator(&clsid, app_id, launch) {
            return true;
        }
    }

    // ... or named on the program's shortcut only: Chrome's news, Discord's messages. Only with the text it wrote into the notification:
    // without it the handler has nothing to open, and the program's window is the better answer.
    if let Some(info) = &info
        && allow_custom
        && !info.launch.is_empty()
        && crate::plm::family_of_aumid(app_id).is_none()
        && let Some(clsid) = shortcut_activator(app_id, crate::apps::start_menu_links())
        && invoke_custom_activator(&clsid, app_id, &info.launch)
    {
        return true;
    }

    // 3. Packaged app with non-empty foreground `launch` arguments.
    if let Some(info) = &info
        && info.activation_type == ActivationType::Foreground
        && !info.launch.is_empty()
        && crate::plm::family_of_aumid(app_id).is_some()
    {
        crate::look::win::allow_any_foreground();
        if crate::activate::packaged(app_id, &info.launch).is_ok() {
            return true;
        }
    }

    false
}

#[cfg(test)]
pub(super) mod tests {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::path::PathBuf;

    use windows::Win32::System::LibraryLoader::GetProcAddress;
    use windows::core::{GUID, s, w};

    use super::{
        ActivationType, DbGuard, SQLITE_OK, ToastLaunch, is_safe_protocol_uri, parse_guid, parse_toast_xml, read_custom_activator_from,
        read_launch_from_db, sqlite_api,
    };

    #[test]
    fn parses_snipping_tool_protocol_xml_and_decodes_entities() {
        let xml = br#"<toast launch="ms-screensketch:edit?isTemporary=true&amp;sharedAccessToken=abc123" activationType="protocol"><visual><binding template="ToastGeneric"><text>Screenshot copied to clipboard</text></binding></visual></toast>"#;
        let parsed = parse_toast_xml(xml).expect("valid Snipping Tool toast XML");
        assert_eq!(parsed.activation_type, ActivationType::Protocol);
        assert_eq!(parsed.launch, "ms-screensketch:edit?isTemporary=true&sharedAccessToken=abc123");
        assert!(is_safe_protocol_uri(&parsed.launch));
        // Privacy check: Debug formatting must never include the launch string itself.
        let dbg = format!("{parsed:?}");
        assert!(!dbg.contains("sharedAccessToken"), "{dbg}");
        assert!(!dbg.contains("ms-screensketch"), "{dbg}");
    }

    /// Chrome, Edge and Discord name their handler on the shortcut only: one is written here and read back.
    #[test]
    fn a_handler_named_on_the_shortcut_is_found() {
        use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_ToastActivatorCLSID};
        use windows::Win32::System::Com::StructuredStorage::{InitPropVariantFromCLSID, PROPVARIANT};
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
        use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
        use windows::core::{Interface, PCWSTR};
        crate::shell::ensure_com();
        let dir = std::env::temp_dir().join(format!("rf-toast-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let handler = GUID::from_u128(0xa2c6cb58_c076_425c_acb7_6d19d64428cd);
        let write = |name: &str, id: &str, with: bool| {
            let path = dir.join(name);
            let w = crate::wide::wide(&path);
            unsafe {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                link.SetPath(w!("C:\\Windows\\notepad.exe")).unwrap();
                let store: IPropertyStore = link.cast().unwrap();
                store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(id)).unwrap();
                if with {
                    store.SetValue(&PKEY_AppUserModel_ToastActivatorCLSID, &InitPropVariantFromCLSID(&handler).unwrap()).unwrap();
                }
                store.Commit().unwrap();
                link.cast::<IPersistFile>().unwrap().Save(PCWSTR(w.as_ptr()), true).unwrap();
            }
            path
        };
        let links = [write("other.lnk", "Other", true), write("plain.lnk", "Browser", false), write("browser.lnk", "Browser", true)];
        assert_eq!(super::shortcut_activator("browser", links.clone()), Some(handler));
        assert_eq!(super::shortcut_activator("Nobody", links.clone()), None);
        assert_eq!(super::shortcut_activator("Browser", links[..2].to_vec()), None, "a shortcut that names none");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_cloud_files_toast_xml() {
        let xml = b"<toast scenario='reminder' launch='action=open&amp;id=42'><actions><action id='button1' activationType='background'/></actions></toast>";
        assert_eq!(
            parse_toast_xml(xml),
            Some(ToastLaunch { launch: "action=open&id=42".into(), activation_type: ActivationType::Foreground })
        );
    }

    #[test]
    fn handles_bom_trailing_nuls_defaults_and_malformed_xml() {
        let mut with_bom = b"\xEF\xBB\xBF<toast launch=\"hello\"/>\0\0".to_vec();
        assert_eq!(
            parse_toast_xml(&with_bom),
            Some(ToastLaunch { launch: "hello".into(), activation_type: ActivationType::Foreground })
        );
        with_bom.clear();
        assert_eq!(parse_toast_xml(&with_bom), None);
        assert_eq!(parse_toast_xml(b"<toast/>"), Some(ToastLaunch { launch: String::new(), activation_type: ActivationType::Foreground }));
        assert_eq!(
            parse_toast_xml(b"<toast activationType=\"Background\" launch=\"bg\"/>"),
            Some(ToastLaunch { launch: "bg".into(), activation_type: ActivationType::Background })
        );
        assert_eq!(
            parse_toast_xml(b"<toast activationType=\"system\"/>"),
            Some(ToastLaunch { launch: String::new(), activation_type: ActivationType::System })
        );
        assert_eq!(parse_toast_xml(b"<tile/>"), None);
        assert_eq!(parse_toast_xml(b"<toast broken"), None);
        assert_eq!(parse_toast_xml(&[0xFF, 0xFE, 0x00]), None);
    }

    #[test]
    fn safe_protocol_uri_allows_protocols_and_rejects_paths_or_dangerous_schemes() {
        for ok in [
            "ms-screensketch:edit?isTemporary=true&sharedAccessToken=abc",
            "ms-screenclip:",
            "ms-settings:notifications",
            "https://example.com/a?b=1",
            "custom+app.v1:open/item",
        ] {
            assert!(is_safe_protocol_uri(ok), "should allow {ok}");
        }
        for bad in [
            "",
            r"C:\Windows\System32\cmd.exe",
            "C:/Windows/notepad.exe",
            "file:///C:/Windows/notepad.exe",
            "FILE:///C:/test.exe",
            "ms-msdt:/id",
            "MS-MSDT:/id",
            "search-ms:query=foo",
            "search:query=foo",
            "shell:AppsFolder",
            "javascript:alert(1)",
            "vbscript:msgbox(1)",
            "data:text/html,hi",
            "ms-its:C:/a.chm::/x.htm",
            "its:C:/a.chm::/x.htm",
            "mk:@MSITStore:C:/a.chm::/x.htm",
            "mhtml:http://example.com/a.mht",
            "res://ieframe.dll/dnserror.htm",
            "hcp://services/subsite",
            "ms-cxh:oobe",
            r"\\server\share\run.exe",
            "relative/path.exe",
            "ms-screensketch:edit\nfoo",
            "ms-screensketch:edit foo",
            "1bad:foo",
            ":noscheme",
        ] {
            assert!(!is_safe_protocol_uri(bad), "should reject {bad}");
        }
    }

    #[test]
    fn parses_guid_with_and_without_braces() {
        let expected = GUID::from_u128(0xA33FB695_B731_4A85_AABE_656397D0E88D);
        assert_eq!(parse_guid("{A33FB695-B731-4A85-AABE-656397D0E88D}"), Some(expected));
        assert_eq!(parse_guid("a33fb695-b731-4a85-aabe-656397d0e88d"), Some(expected));
        assert_eq!(parse_guid("  {a33fb695-b731-4a85-aabe-656397d0e88d}  "), Some(expected));
        assert_eq!(parse_guid("{A33FB695-B731-4A85-AABE-656397D0E88D"), None);
        assert_eq!(parse_guid("not-a-guid"), None);
        // 36 bytes with a letter of two bytes across a place the text is cut at: refused, not a panic
        assert_eq!(parse_guid("a33fb69ü-731-4a85-aabe-656397d0e88d"), None);
        assert_eq!(parse_guid("a33fb695-b731-4a85-aabe-ş56397d0e8d"), None);
        assert_eq!(parse_guid(""), None);
    }

    #[test]
    fn reads_custom_activator_clsid_from_registry() {
        struct KeyGuard(String);
        impl Drop for KeyGuard {
            fn drop(&mut self) {
                let _ = windows_registry::CURRENT_USER.remove_tree(&self.0);
            }
        }
        let base = format!(r"Software\rustyfiles-test-toasts-activate-{}", std::process::id());
        let _guard = KeyGuard(base.clone());
        let app_key = format!(r"{base}\Test.App.Id");
        windows_registry::CURRENT_USER
            .create(&app_key)
            .expect("create temp registry key")
            .set_string("CustomActivator", "{A33FB695-B731-4A85-AABE-656397D0E88D}")
            .expect("set CustomActivator");

        assert_eq!(
            read_custom_activator_from(windows_registry::CURRENT_USER, &base, "Test.App.Id"),
            Some(GUID::from_u128(0xA33FB695_B731_4A85_AABE_656397D0E88D))
        );
        assert_eq!(read_custom_activator_from(windows_registry::CURRENT_USER, &base, "Missing.App"), None);
        assert_eq!(read_custom_activator_from(windows_registry::CURRENT_USER, &base, r"Bad\Subkey"), None);
    }

    /// A database in the temp folder made with `sql`, deleted when dropped.
    pub(in crate::toasts) struct TestDb(PathBuf);

    impl TestDb {
        pub(in crate::toasts) fn new(name: &str, sql: &str) -> TestDb {
            type FnExec = unsafe extern "system" fn(*mut c_void, *const c_char, *mut c_void, *mut c_void, *mut *mut c_char) -> c_int;
            const SQLITE_OPEN_READWRITE: c_int = 2;
            const SQLITE_OPEN_CREATE: c_int = 4;

            let api = sqlite_api().expect("winsqlite3.dll must load from System32");
            let dll = unsafe { crate::load_system_dll(w!("winsqlite3.dll")).expect("winsqlite3.dll") };
            let exec: FnExec = unsafe { std::mem::transmute(GetProcAddress(dll, s!("sqlite3_exec")).expect("sqlite3_exec")) };
            let file = TestDb(std::env::temp_dir().join(format!("rf-toast-{name}-{}.db", std::process::id())));
            let _ = std::fs::remove_file(&file.0);
            let path_c = CString::new(file.0.to_str().expect("utf-8 temp path")).unwrap();
            let mut db = std::ptr::null_mut();
            let rc = unsafe { (api.open_v2)(path_c.as_ptr(), &mut db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, std::ptr::null()) };
            let db_guard = DbGuard { api, db };
            assert_eq!(rc, SQLITE_OK);
            let sql = CString::new(sql).unwrap();
            let rc = unsafe { exec(db_guard.db, sql.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
            assert_eq!(rc, SQLITE_OK);
            file
        }

        pub(in crate::toasts) fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TestDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn reads_toast_xml_from_sqlite_database_via_winsqlite3() {
        let db = TestDb::new(
            "activate",
            "CREATE TABLE Notification (Id INTEGER PRIMARY KEY, Type TEXT, Payload BLOB);\
             INSERT INTO Notification (Id, Type, Payload) VALUES (101, 'toast', CAST('<toast launch=\"ms-screensketch:edit?isTemporary=true&amp;token=xyz\" activationType=\"protocol\"/>' AS BLOB));\
             INSERT INTO Notification (Id, Type, Payload) VALUES (102, 'toast', CAST('<toast scenario=''reminder'' launch=''action=open''/>' AS BLOB));\
             INSERT INTO Notification (Id, Type, Payload) VALUES (103, 'tile', CAST('<toast launch=\"ms-screensketch:wrong\" activationType=\"protocol\"/>' AS BLOB));",
        );

        assert_eq!(
            read_launch_from_db(db.path(), 101),
            Some(ToastLaunch {
                launch: "ms-screensketch:edit?isTemporary=true&token=xyz".into(),
                activation_type: ActivationType::Protocol,
            })
        );
        assert_eq!(
            read_launch_from_db(db.path(), 102),
            Some(ToastLaunch { launch: "action=open".into(), activation_type: ActivationType::Foreground })
        );
        // Non-toast rows and missing ids return None.
        assert_eq!(read_launch_from_db(db.path(), 103), None);
        assert_eq!(read_launch_from_db(db.path(), 999), None);
    }
}
