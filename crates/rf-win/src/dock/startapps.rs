//! What the Start panel does with one app of "All apps": start it, start it as administrator, find its file.
//!
//! Every call goes through the one shell thread (`crate::sta::call`, with a limit): worker threads that call the shell hang it (see
//! that function's comment). So all of these may be called from any thread; they block until the shell thread answers or the limit
//! passes.

use std::path::PathBuf;
use std::time::Duration;

use super::startpins::own_link;
use crate::apps::App;

/// How long the shell thread may take to start something before the caller stops waiting (the start itself goes on).
const START_LIMIT: Duration = Duration::from_secs(15);
const LOOK_LIMIT: Duration = Duration::from_secs(4);

/// Starts the app, as a double click on it in Explorer's "All apps" would.
pub fn launch(app: &App) -> anyhow::Result<()> {
    let app = app.clone();
    // (a pinned shortcut, issue 4730, starts the Dock's way: `apps::launch` starts the program itself when the shell's open fails, and a
    // "No" to Windows' consent prompt is such a failure)
    let start = move || match own_link(&app.id) {
        Some(link) => super::launch::start(&super::model::Launch::Link(link)),
        None => crate::apps::launch(&app),
    };
    crate::sta::call_launch(START_LIMIT, start).unwrap_or_else(|| anyhow::bail!("the shell did not answer in {START_LIMIT:?}"))
}

/// The program or shortcut the app starts (`System.Link.TargetParsingPath` of its AppsFolder item). `None` for packaged apps, which
/// have none, and for anything the shell does not say.
pub fn location(app: &App) -> Option<PathBuf> {
    let parsing = app.parsing();
    crate::sta::call(LOOK_LIMIT, move || target_of(&parsing)).flatten()
}

pub(crate) fn target_of(parsing: &str) -> Option<PathBuf> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName};
    crate::shell::ensure_com();
    let w = crate::wide::wide(parsing);
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreFromParsingName(windows::core::PCWSTR(w.as_ptr()), None, GPS_DEFAULT).ok()?;
        let key = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };
        let v = store.GetValue(&key).ok()?;
        let s = PropVariantToStringAlloc(&v).ok()?;
        let out = s.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(s.0 as *const _));
        out.filter(|t| !t.trim().is_empty()).map(PathBuf::from)
    }
}

/// Starts the app with administrator rights. Windows shows its own consent prompt (UAC) because the USER asked for the elevation
/// by choosing this item: that is the point, and nothing else in the dock ever elevates. A classic app is started from its program
/// when the shell names one, anything else by its place in "All apps"; a pinned shortcut itself, or its arguments would be lost.
pub fn launch_as_admin(app: &App) -> anyhow::Result<()> {
    let app = app.clone();
    crate::sta::call_launch(START_LIMIT, move || own_link(&app.id).map_or_else(|| run_as_admin(&app), |link| run_file_as_admin(&link))).unwrap_or_else(|| anyhow::bail!("the shell did not answer in {START_LIMIT:?}"))
}

/// Whether "Run as administrator" can work for a packaged app, by its AppUserModelID (issue 8108: Calculator had the row, and Windows
/// answered with an error). Reads the package's manifest once: not for the interface thread.
pub fn can_run_as_admin(aumid: &str) -> bool {
    super::iconload::elevates(aumid)
}

/// The same as far as it is known now.
pub fn can_run_as_admin_known(aumid: &str) -> Option<bool> {
    super::iconload::elevates_known(aumid)
}

/// Starts a packaged app with administrator rights through its place in "All apps", the way the Start panel starts one
/// (`launch_as_admin`): the Dock menu asks for a packaged app by its AppUserModelID alone (issue 8108).
pub fn launch_packaged_as_admin(aumid: &str) -> anyhow::Result<()> {
    let parsing = crate::apps::parsing_of(aumid);
    crate::sta::call_launch(START_LIMIT, move || run_target_as_admin(std::ffi::OsStr::new(&parsing), None)).unwrap_or_else(|| anyhow::bail!("the shell did not answer in {START_LIMIT:?}"))
}

/// Starts a program file with administrator rights (a result of the search that is a program: `cmd.exe`, a tool on the path). As
/// with an app, Windows shows its consent prompt because the user chose this.
pub fn launch_file_as_admin(path: &std::path::Path) -> anyhow::Result<()> {
    let path = path.to_path_buf();
    crate::sta::call_launch(START_LIMIT, move || run_file_as_admin(&path)).unwrap_or_else(|| anyhow::bail!("the shell did not answer in {START_LIMIT:?}"))
}

fn run_file_as_admin(path: &std::path::Path) -> anyhow::Result<()> {
    run_target_as_admin(path.as_os_str(), path.parent())
}

/// The one "runas" ask: a file, or a shell place by its parsing name when there is no file.
fn run_target_as_admin(target: &std::ffi::OsStr, dir: Option<&std::path::Path>) -> anyhow::Result<()> {
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    crate::shell::ensure_com();
    let file = crate::wide::wide(target);
    let dir = dir.map(crate::wide::wide);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        hwnd: crate::shell::asking_window(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info)? };
    Ok(())
}

/// Whether a failure is the user answering "No" to Windows' consent prompt (`ERROR_CANCELLED`): not an error worth a message.
pub fn is_cancelled(e: &anyhow::Error) -> bool {
    use windows::core::HRESULT;
    e.chain().any(|c| c.downcast_ref::<windows::core::Error>().is_some_and(|w| w.code() == HRESULT::from_win32(1223)))
}

fn run_as_admin(app: &App) -> anyhow::Result<()> {
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};
    crate::shell::ensure_com();
    let target = target_of(&app.parsing()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.is_file());
    let file = match &target {
        Some(p) => crate::wide::wide(p.as_os_str()),
        None => crate::wide::wide(app.parsing()),
    };
    let dir = target.as_ref().and_then(|p| p.parent()).map(crate::wide::wide);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        hwnd: crate::shell::asking_window(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info)? };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HRESULT;

    #[test]
    fn declining_the_consent_prompt_is_recognised_through_added_context_and_nothing_else_is() {
        let declined = anyhow::Error::from(windows::core::Error::from_hresult(HRESULT::from_win32(1223)));
        assert!(is_cancelled(&declined));
        assert!(is_cancelled(&declined.context("starting Paint as administrator")));
        let other = anyhow::Error::from(windows::core::Error::from_hresult(HRESULT::from_win32(2)));
        assert!(!is_cancelled(&other));
        assert!(!is_cancelled(&anyhow::anyhow!("the shell did not answer")));
    }
}
