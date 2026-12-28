//! rustyfiles' own "Pin to taskbar" (issue 184): Windows' question "Would you like to pin rustyfiles to your taskbar?", asked through its
//! `TaskbarManager`. A desktop program needed a token from Microsoft for that until KB5074105 (January 2026, builds 26100.7705 and
//! 26200.7705); since then any program may ask while its window is in front, and the user answers. There is no such call for another
//! program's pin, nor one that takes a pin away.
//!
//! Windows lets only a program ask that is in the Start menu under the AppUserModelID its process runs with. The installed copy's
//! shortcut is Velopack's; the portable copy has none, so it gets one when its user asks for the pin ([`prepare`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::UI::Shell::{ITaskbarManagerDesktopAppSupportStatics, TaskbarManager};
use windows::core::{Interface, PCWSTR};

use crate::wide::wide;

/// Where rustyfiles stands with the taskbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pin {
    /// This Windows takes no such question from a program: the user pins by hand.
    Unsupported,
    NotPinned,
    Pinned,
}

/// Asks Explorer, which can take its time: off the UI thread.
pub fn state() -> Pin {
    let look = || -> windows::core::Result<Pin> {
        // (only a marker: a Windows without it knows the question from packaged programs alone)
        windows::core::factory::<TaskbarManager, ITaskbarManagerDesktopAppSupportStatics>()?;
        let taskbar = TaskbarManager::GetDefault()?;
        if needs_token() || !taskbar.IsSupported()? {
            return Ok(Pin::Unsupported);
        }
        Ok(if taskbar.IsCurrentAppPinnedAsync()?.join()? { Pin::Pinned } else { Pin::NotPinned })
    };
    look().unwrap_or_else(|e| {
        log::info!("taskbar pin: not to be asked for here: {e}");
        Pin::Unsupported
    })
}

/// Whether this Windows still wants Microsoft's token: the look its own documentation gives ("Pin your app to the taskbar"). The name
/// of the value is the feature's, the same on every PC.
fn needs_token() -> bool {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModel\LimitedAccessFeatures\com.microsoft.windows.taskbar.pin");
    let name = wide("4096B239A7295B635C090E647E867B5707DA6AB6CB78340B01FE4E0C8F4953D4");
    let (mut value, mut size) = (0u32, 4u32);
    let read = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_DWORD, None, Some(&mut value as *mut u32 as *mut _), Some(&mut size))
    };
    read.is_ok() && value != 0
}

/// How long Windows gets to say yes with nothing new to see, and after a shortcut went into the Start menu (Windows 11 took 4.4 seconds
/// to know of one, whether the shell was told of it or not).
const AT_ONCE: Duration = Duration::from_secs(1);
const NEW_LINK: Duration = Duration::from_secs(15);

/// Gets everything ready for [`ask`], and says whether Windows allows the question now: not when a policy forbids pins, or when no
/// window of ours is in front. Waits for Windows: off the UI thread. `app_id`: the AppUserModelID of this process.
pub fn prepare(app_id: &str) -> anyhow::Result<bool> {
    let taskbar = TaskbarManager::GetDefault()?;
    let Some((link, launcher)) = portable_link() else { return allowed_within(&taskbar, AT_ONCE) };
    // (a shortcut left behind by a folder that moved still has the id: Windows would allow the question, for a program that is gone)
    let left_behind = started_by(&link).is_some_and(|there| !same_path(&there, &launcher));
    if !left_behind && allowed_within(&taskbar, AT_ONCE)? {
        return Ok(true);
    }
    write_link(&link, &launcher, app_id)?;
    log::info!("taskbar pin: the portable copy is in the Start menu now, as {}", link.display());
    allowed_within(&taskbar, NEW_LINK)
}

/// The portable copy's shortcut in the user's Start menu and what it is to start; `None` for an installed copy.
fn portable_link() -> Option<(PathBuf, PathBuf)> {
    let launcher = crate::portable::launcher()?;
    let programs = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs");
    let link = link_in(&programs, &launcher, &started_by, &|program| program.exists());
    Some((link, launcher))
}

/// What a shortcut starts: `None` when there is no such file, an empty path when it cannot be read.
fn started_by(link: &Path) -> Option<PathBuf> {
    link.is_file().then(|| crate::shortcut::resolve(link).map(|s| s.target).unwrap_or_default())
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b)
}

fn allowed_within(taskbar: &TaskbarManager, time: Duration) -> anyhow::Result<bool> {
    let end = Instant::now() + time;
    loop {
        if taskbar.IsPinningAllowed()? {
            return Ok(true);
        }
        if Instant::now() >= end {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The portable copy's shortcut in the folder `programs`: `rustyfiles.lnk`, unless one of that name starts another copy (the installed
/// one's must stay as it is) or cannot be read. One whose program is gone is taken over. `target`: as [`started_by`]; `is_there`:
/// whether a program is.
fn link_in(programs: &Path, launcher: &Path, target: &dyn Fn(&Path) -> Option<PathBuf>, is_there: &dyn Fn(&Path) -> bool) -> PathBuf {
    let link = programs.join("rustyfiles.lnk");
    match target(&link) {
        Some(other) if !same_path(&other, launcher) && (other.as_os_str().is_empty() || is_there(&other)) => programs.join("rustyfiles (portable).lnk"),
        _ => link,
    }
}

/// A shortcut to `launcher` that carries `app_id` from the moment it is there (Windows reads a new one at once).
fn write_link(link: &Path, launcher: &Path, app_id: &str) -> anyhow::Result<()> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    crate::shell::ensure_com();
    let (target, file) = (wide(launcher), wide(link));
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shortcut.SetPath(PCWSTR(target.as_ptr()))?;
        if let Some(dir) = launcher.parent() {
            let dir = wide(dir);
            shortcut.SetWorkingDirectory(PCWSTR(dir.as_ptr()))?;
        }
        let store: IPropertyStore = shortcut.cast()?;
        store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(app_id))?;
        store.Commit()?;
        shortcut.cast::<IPersistFile>()?.Save(PCWSTR(file.as_ptr()), true)?;
    }
    Ok(())
}

/// Has Windows ask the user. On the UI thread, with a window of ours in front ([`prepare`] first); the answer comes when the user has
/// given it: whether rustyfiles is pinned now.
pub fn ask() -> anyhow::Result<impl Future<Output = anyhow::Result<bool>>> {
    let answer = TaskbarManager::GetDefault()?.RequestPinCurrentAppAsync()?;
    Ok(async move { Ok(answer.await?) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portable_copys_shortcut_leaves_the_installed_copys_alone() {
        let programs = Path::new(r"C:\Start");
        let launcher = Path::new(r"D:\Tools\rustyfiles\rustyfiles.exe");
        let gone = Path::new(r"D:\Old\rustyfiles\rustyfiles.exe");
        let named = |there: Option<&'static str>| link_in(programs, launcher, &move |_| there.map(PathBuf::from), &|program| program != gone);
        assert_eq!(named(None), programs.join("rustyfiles.lnk"), "nothing there yet");
        assert_eq!(named(Some(r"d:\tools\RustyFiles\rustyfiles.exe")), programs.join("rustyfiles.lnk"), "its own from before");
        assert_eq!(named(Some(r"C:\Users\a\AppData\Local\rustyfiles\current\rustyfiles.exe")), programs.join("rustyfiles (portable).lnk"));
        assert_eq!(named(gone.to_str()), programs.join("rustyfiles.lnk"), "its own from before the folder moved");
        assert_eq!(named(Some("")), programs.join("rustyfiles (portable).lnk"), "one that cannot be read is not ours to replace");
    }
}
