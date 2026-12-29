//! rustyfiles-open: the Microsoft Store edition's stand-in, kept OUTSIDE the package (notes/design/2026-12-16-store-uninstall-safety.md).
//!
//! WHY: what the Store edition registers for Windows (the default file manager's folder verbs and Win+E, Start with Windows, the
//! Open/Save dialogs' way back to the app) has to name a program. The package's own folder changes with every update and goes away
//! with the package, and an MSIX uninstall runs none of our code: a folder verb left naming a removed program leaves Windows unable
//! to open any folder. So the Store edition copies this small program to `%LOCALAPPDATA%\rustyfiles\store` and registers IT
//! (`rf_win::package::launch_path`). While the package is installed it only hands its arguments to the app (through the app
//! execution alias). Once the package is gone, the first time Windows starts it (a folder opened, Win+E, the next sign-in) it puts
//! back what the Store edition changed, opens what was asked in File Explorer, and removes itself. Files (files-community) does the
//! same with its own launcher.
//!
//! It never decides "gone" lightly: the alias must be missing AND Windows must hold no package of ours for this user, twice, a few
//! seconds apart (a Store update replaces the package and its alias while it runs).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

// The undoing halves of the two registrations that would otherwise point at nothing: the same files rf-win compiles, so the undo
// here can never drift from what the app writes.
#[allow(dead_code)]
#[path = "../../rf-win/src/default_fm_undo.rs"]
mod default_fm_undo;
#[allow(dead_code)]
#[path = "../../rf-win/src/dialog_reg.rs"]
mod dialog_reg;

/// The package identity's name, the start of its family and full names (packaging/msix/AppxManifest.xml, scripts/msix-pack.ps1).
const PACKAGE_NAME: &str = "GelenMedya.rustyfiles_";
/// The Run value the app writes while something needs undoing after an uninstall (`rf_win::package::sync_uninstall_check`).
pub const CHECK_VALUE: &str = "rustyfiles uninstall check";
const CHECK_ARG: &str = "--uninstall-check";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return ExitCode::FAILURE };
    let alias = local.join(r"Microsoft\WindowsApps\rustyfiles.exe");
    let check = args.len() == 1 && args[0] == CHECK_ARG;
    if installed(&alias) {
        if check {
            return ExitCode::SUCCESS;
        }
        return match Command::new(&alias).args(&args).spawn() {
            Ok(child) => {
                // the app's window may come to the front: it was the user who started this
                let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(child.id()) };
                ExitCode::SUCCESS
            }
            Err(_) => ExitCode::FAILURE,
        };
    }
    // Gone, or only being replaced: asked again after a pause long enough for an update to put the alias back.
    std::thread::sleep(Duration::from_secs(4));
    if installed(&alias) {
        if !check {
            let _ = Command::new(&alias).args(&args).spawn();
        }
        return ExitCode::SUCCESS;
    }
    undo_everything(&local);
    // what was asked goes to File Explorer: a folder or a place (`::{CLSID}`, `shell:`) the verbs passed, or a bare start (Win+E);
    // the app's own switches (`--background` at sign-in, `--pick` from a dialog, which falls back to Windows' dialog) open nothing
    if !check {
        match args.first() {
            None => {
                let _ = Command::new(explorer()).spawn();
            }
            Some(a) if !a.to_string_lossy().starts_with("--") => {
                let _ = Command::new(explorer()).arg(a).spawn();
            }
            Some(_) => {}
        }
    }
    tell_the_user();
    remove_self(&local);
    ExitCode::SUCCESS
}

/// The package is there: its app execution alias exists, or Windows still lists a package of ours for this user.
fn installed(alias: &Path) -> bool {
    alias.exists() || package_registered()
}

/// Windows' per-user record of installed packages (one key per package full name). Only ever used to NOT undo: when the record
/// cannot be read, the alias alone decides.
fn package_registered() -> bool {
    const PACKAGES: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let Ok(key) = windows_registry::CURRENT_USER.open(PACKAGES) else { return false };
    let Ok(names) = key.keys() else { return false };
    names.into_iter().any(|n| n.starts_with(PACKAGE_NAME))
}

fn windows_dir() -> PathBuf {
    std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

fn explorer() -> PathBuf {
    windows_dir().join("explorer.exe")
}

/// Everything the Store edition changed in Windows goes back, in the order and the way the GitHub edition's uninstall does it
/// (rf-app `installer::before_uninstall`); settings in %APPDATA% stay.
///
/// ONLY WHAT IS OURS. The GitHub edition writes the same keys (and shares the dialog folder, the sign-in task's name, the add-ons'
/// folder, the taskbar note and the administrator helper): a registration is taken away only when it names this launcher or the
/// package, and what both editions share is left alone while the GitHub edition is installed.
fn undo_everything(local: &Path) {
    let me = std::env::current_exe().unwrap_or_default();
    let classes = default_fm_undo::CLASSES;
    undo_default_fm(classes, &me);
    undo_dialogs(dialog_reg::CLASSES, &me);
    // Start with Windows: the app's Run values and its sign-in task when they name us, and the check that started this
    undo_run(RUN_KEY, &me);
    let task = format!("rustyfiles start ({})", std::env::var("USERNAME").unwrap_or_default());
    let schtasks = windows_dir().join(r"System32\schtasks.exe");
    let named_us = Command::new(&schtasks)
        .args(["/Query", "/TN", &task, "/XML"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| ours(&String::from_utf16_lossy(&utf16(&o.stdout)), &me) || ours(&String::from_utf8_lossy(&o.stdout), &me));
    if named_us {
        let _ = Command::new(&schtasks).args(["/Delete", "/TN", &task, "/F"]).creation_flags(CREATE_NO_WINDOW).status();
    }
    if github_edition_installed(local) {
        return;
    }
    // the Dock's hide of the taskbar: Explorer's auto-hide back to the user's own value, the taskbar windows shown
    if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
        taskbar_back(&roaming.join("rustyfiles"));
    }
    // the add-ons: HyperDownload's browser and "Open with" entries go while its program is there, then the add-ons' folder and
    // their Start menu entries
    addons_away(local);
    // the helper for the jobs that need administrator rights: Windows asks once more, as it did when it was set up
    helper_away();
}

/// Whether `text` (a registry command, a task's definition, a sidecar file) names this launcher, the app execution alias or the
/// package's own folder.
fn ours(text: &str, me: &Path) -> bool {
    let t = text.to_lowercase();
    let me = me.to_string_lossy().to_lowercase();
    (!me.is_empty() && t.contains(&me))
        || t.contains(r"\microsoft\windowsapps\rustyfiles.exe")
        || t.contains(r"\windowsapps\gelenmedya.rustyfiles_")
        || t.contains(r"\rustyfiles\store\rustyfiles-open.exe")
}

fn utf16(bytes: &[u8]) -> Vec<u16> {
    bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

/// The GitHub edition (Velopack's install) is there: what both editions share stays.
fn github_edition_installed(local: &Path) -> bool {
    local.join(r"rustyfiles\current\rustyfiles.exe").is_file()
}

/// The default file manager, when its folder verb names us (another copy's or another program's registration stays).
fn undo_default_fm(classes: &str, me: &Path) {
    let open = default_fm_undo::verb_command(classes, r"Folder\shell\open").unwrap_or_default();
    let explore = default_fm_undo::verb_command(classes, r"Folder\shell\explore").unwrap_or_default();
    if ours(&open, me) || ours(&explore, me) {
        let _ = default_fm_undo::disable(classes);
    }
    // "Open in rustyfiles" in Explorer's menu
    let entry = default_fm_undo::verb_command(classes, &format!(r"Directory\shell\{}", default_fm_undo::MENU_VERB)).unwrap_or_default();
    if ours(&entry, me) {
        default_fm_undo::remove_menu_entry(classes);
    }
}

/// The Open/Save dialogs, when the registered DLL's sidecar names us (both editions keep their copies in the same folder; the
/// sidecar beside each copy says which program it starts).
fn undo_dialogs(classes: &str, me: &Path) {
    let named_us = dialog_reg::registered_paths(classes).iter().any(|dll| {
        std::fs::read_to_string(Path::new(dll).with_file_name("rustyfiles-exe.txt")).is_ok_and(|exe| ours(&exe, me))
    });
    if named_us {
        let _ = dialog_reg::disable(classes);
    }
}

/// The Run values that name us, and the uninstall check.
fn undo_run(run_key: &str, me: &Path) {
    let Ok(run) = windows_registry::CURRENT_USER.options().read().write().open(run_key) else { return };
    for name in ["rustyfiles", "DirectLook"] {
        if run.get_string(name).is_ok_and(|v| ours(&v, me)) {
            let _ = run.remove_value(name);
        }
    }
    let _ = run.remove_value(CHECK_VALUE);
}

fn taskbar_back(settings: &Path) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, SW_SHOWNA, ShowWindow};
    use windows::core::w;
    let note = settings.join("taskbar-autohide-before");
    if let Ok(before) = std::fs::read_to_string(&note) {
        // (our own tray host is gone with the package, so shell32's message reaches Explorer's taskbar)
        let flags = (if before.trim() == "1" { ABS_AUTOHIDE } else { 0 } | ABS_ALWAYSONTOP) as isize;
        let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
        d.lParam = windows::Win32::Foundation::LPARAM(flags);
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d) };
        let _ = std::fs::remove_file(&note);
    }
    // the taskbar windows the Dock hid (in memory only: sign-in shows them anyway, this is for an uninstall mid-session)
    unsafe {
        if let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), None) {
            let _ = ShowWindow(tray, SW_SHOWNA);
        }
        let mut after = HWND::default();
        while let Ok(second) = FindWindowExW(None, Some(after), w!("Shell_SecondaryTrayWnd"), None) {
            let _ = ShowWindow(second, SW_SHOWNA);
            after = second;
        }
    }
    let _ = std::fs::remove_file(settings.join("shell-state.json"));
}

fn addons_away(local: &Path) {
    let root = local.join("rustyfiles-addons");
    if !root.exists() {
        return;
    }
    // HyperDownload's own --unregister takes back what its --register wrote (the browsers' host keys, .torrent and magnet:)
    if let Ok(versions) = std::fs::read_dir(root.join("hyperdownload")) {
        for v in versions.flatten() {
            let exe = v.path().join("hyperdownload.exe");
            if exe.exists() {
                let _ = Command::new(&exe).arg("--unregister").creation_flags(CREATE_NO_WINDOW).status();
                break;
            }
        }
    }
    const HOSTS: [&str; 4] = [r"Google\Chrome", r"Microsoft\Edge", r"BraveSoftware\Brave-Browser", "Chromium"];
    for browser in HOSTS {
        let _ = windows_registry::CURRENT_USER.remove_tree(format!(r"Software\{browser}\NativeMessagingHosts\com.gelenmedya.hyperdownload"));
    }
    if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
        let programs = roaming.join(r"Microsoft\Windows\Start Menu\Programs");
        for lnk in ["inalterm.lnk", "HyperTask.lnk", "RustyWallpaper.lnk", "Atonacht.lnk"] {
            let _ = std::fs::remove_file(programs.join(lnk));
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

fn helper_away() {
    let Some(pf) = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles")) else { return };
    let helper = PathBuf::from(pf).join(r"rustyfiles-helper\rustyfiles-elevated.exe");
    let Some(sid) = user_sid().filter(|_| helper.exists()) else { return };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{HSTRING, w};
    let file = HSTRING::from(helper.as_os_str());
    let params = HSTRING::from(format!("uninstall --user {sid}"));
    // Windows' own prompt (UAC); a "no" leaves the helper, which starts only when rustyfiles asks for it
    unsafe { ShellExecuteW(None, w!("runas"), &file, &params, None, SW_HIDE) };
}

/// The user's SID ("S-1-5-21-..."), as `whoami` prints it: the helper's task carries it in its name.
fn user_sid() -> Option<String> {
    let out = Command::new(windows_dir().join(r"System32\whoami.exe")).args(["/user", "/fo", "csv", "/nh"]).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let sid = text.trim().rsplit(',').next()?.trim().trim_matches('"').to_string();
    sid.starts_with("S-1-").then_some(sid)
}

fn tell_the_user() {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    use windows::core::w;
    unsafe {
        MessageBoxW(
            None,
            w!("rustyfiles was uninstalled, so the Windows settings it changed have been put back. Folders open in File Explorer again."),
            w!("rustyfiles"),
            MB_OK | MB_ICONINFORMATION,
        )
    };
}

/// This program's folder goes once it has exited (a running program cannot delete itself).
fn remove_self(local: &Path) {
    let dir = local.join(r"rustyfiles\store");
    let cmd = format!("ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display());
    // cmd starts in the Windows folder: a working folder inside `dir` would keep it from going
    let _ = Command::new(windows_dir().join(r"System32\cmd.exe")).arg("/c").raw_arg(cmd).current_dir(windows_dir()).creation_flags(CREATE_NO_WINDOW).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> String {
        format!(r"Software\rustyfiles-open-test-{tag}-{}\Classes", std::process::id())
    }

    fn set(root: &str, verb: &str, command: &str) {
        windows_registry::CURRENT_USER.create(format!(r"{root}\{verb}\command")).unwrap().set_string("", command).unwrap();
    }

    #[test]
    fn only_a_registration_naming_this_launcher_or_the_package_is_ours() {
        let me = Path::new(r"C:\Users\u\AppData\Local\rustyfiles\store\rustyfiles-open.exe");
        assert!(ours(r#""C:\Users\u\AppData\Local\rustyfiles\store\rustyfiles-open.exe" "%1""#, me));
        assert!(ours(r#""C:\Users\u\AppData\Local\Microsoft\WindowsApps\rustyfiles.exe" "%1""#, me));
        assert!(ours(r"C:\Program Files\WindowsApps\GelenMedya.rustyfiles_1.3.0.0_x64__3p6vatfpyx9c6\rustyfiles.exe", me));
        // the GitHub edition's own, Scoop's, another file manager's: not ours
        assert!(!ours(r#""C:\Users\u\AppData\Local\rustyfiles\current\rustyfiles.exe" "%1""#, me));
        assert!(!ours(r#""C:\Users\u\scoop\apps\rustyfiles\current\current\rustyfiles.exe" "%1""#, me));
        assert!(!ours(r#""E:\apps\fpilot\FPilot.exe" "%1""#, me));
    }

    #[test]
    fn the_default_file_manager_goes_only_when_it_names_us() {
        let me = Path::new(r"C:\x\rustyfiles\store\rustyfiles-open.exe");
        let theirs = scratch("theirs");
        set(&theirs, r"Folder\shell\open", r#""C:\Users\u\AppData\Local\rustyfiles\current\rustyfiles.exe" "%1""#);
        undo_default_fm(&theirs, me);
        assert!(default_fm_undo::verb_command(&theirs, r"Folder\shell\open").is_some(), "the GitHub edition's registration stays");
        let mine = scratch("mine");
        set(&mine, r"Folder\shell\open", r#""C:\x\rustyfiles\store\rustyfiles-open.exe" "%1""#);
        set(&mine, r"Folder\shell\explore", r#""C:\x\rustyfiles\store\rustyfiles-open.exe" "%1""#);
        undo_default_fm(&mine, me);
        assert!(default_fm_undo::verb_command(&mine, r"Folder\shell\open").is_none(), "ours goes");
        assert!(default_fm_undo::verb_command(&mine, r"Folder\shell\explore").is_none());
        for root in [theirs, mine] {
            let _ = windows_registry::CURRENT_USER.remove_tree(root.trim_end_matches(r"\Classes"));
        }
    }

    #[test]
    fn only_the_run_values_naming_us_go() {
        let key = format!(r"Software\rustyfiles-open-test-run-{}", std::process::id());
        let me = Path::new(r"C:\x\rustyfiles\store\rustyfiles-open.exe");
        let run = windows_registry::CURRENT_USER.create(&key).unwrap();
        run.set_string("rustyfiles", r#""C:\x\rustyfiles\store\rustyfiles-open.exe" --background"#).unwrap();
        run.set_string("DirectLook", r#""C:\Users\u\AppData\Local\rustyfiles\current\directlook.exe" --background"#).unwrap();
        run.set_string(CHECK_VALUE, r#""C:\x\rustyfiles\store\rustyfiles-open.exe" --uninstall-check"#).unwrap();
        undo_run(&key, me);
        assert!(run.get_string("rustyfiles").is_err());
        assert!(run.get_string(CHECK_VALUE).is_err());
        assert!(run.get_string("DirectLook").is_ok(), "the GitHub edition's DirectLook start stays");
        let _ = windows_registry::CURRENT_USER.remove_tree(&key);
    }
}
