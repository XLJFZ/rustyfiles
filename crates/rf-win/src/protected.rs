//! Folders Windows' ransomware protection ("Controlled folder access" in Windows Security) keeps this program out of: Documents,
//! Pictures, Videos, Music, the Desktop and the ones the user added. It never says that it was the one that refused. A new folder or
//! file, and a copy, fail with "The system cannot find the file specified" (2) in a folder that is plainly there, and a move with
//! "Access is denied" (5), which the shell's engine then shows as "Folder In Use" (issue 5494).

use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{DELETE, FILE_ATTRIBUTE_HIDDEN, FILE_FLAG_DELETE_ON_CLOSE};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::PCWSTR;

/// The protection refused a change: the app says so, and where to allow it (`shellless::op_failure_text`).
#[derive(Debug)]
pub struct Blocked;

impl std::fmt::Display for Blocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("blocked by Controlled folder access")
    }
}

impl std::error::Error for Blocked {}

/// Whether the protection is on and blocking (1): set in Windows Security, or by a policy. Auditing (2) and the modes that only guard
/// the disk's own sectors (3, 4) refuse nothing here.
fn is_on() -> bool {
    [
        r"SOFTWARE\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access",
        r"SOFTWARE\Policies\Microsoft\Windows Defender\Windows Defender Exploit Guard\Controlled Folder Access",
    ]
    .into_iter()
    .any(|key| {
        let (key, name) = (crate::wide::wide(key), crate::wide::wide("EnableControlledFolderAccess"));
        let mut v = 0u32;
        let mut len = size_of::<u32>() as u32;
        let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut len)) };
        r.is_ok() && v == 1
    })
}

/// Whether `e`, from making something new in `dir`, is the protection's refusal. A folder that is really gone gives "path not found"
/// (3) instead, so "file not found" about a name that was to be made has no other meaning in a folder that is there.
pub fn refused(dir: &Path, e: &std::io::Error) -> bool {
    e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND.0 as i32) && dir.is_dir() && is_on()
}

/// Whether the protection keeps this program out of `dir`, asked after something failed there: a refused move looks like any other
/// "access denied", only making a file tells them apart. The file is hidden, and gone as soon as it is closed. Nothing is tried while
/// the protection is off.
pub fn refuses(dir: &Path) -> bool {
    if !is_on() {
        return false;
    }
    let probe = dir.join(format!(".rustyfiles-{}.tmp", std::process::id()));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .access_mode(GENERIC_WRITE.0 | DELETE.0)
        .attributes(FILE_ATTRIBUTE_HIDDEN.0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(probe)
        .is_err_and(|e| refused(dir, &e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_takes_new_files_is_not_called_protected() {
        let dir = std::env::temp_dir().join(format!("rf-protected-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!refuses(&dir));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "the file it tries with is gone again");
        // only "file not found", and only about a folder that is there
        let err = |code| std::io::Error::from_raw_os_error(code);
        assert!(!refused(&dir, &err(5)));
        assert!(!refused(&dir, &err(3)));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!refused(&dir, &err(2)));
    }

    /// On a PC with the protection on (and this program not allowed): `cargo test -p rf-win --lib protected::tests -- --ignored`
    #[test]
    #[ignore = "needs Controlled folder access to be on"]
    fn a_protected_folder_says_that_it_is_protected() {
        let dir = Path::new(r"C:\Users\Public\Documents");
        assert!(refuses(dir));
        assert!(crate::fileops::new_folder(dir, "rf-protected").unwrap_err().is::<Blocked>());
        assert!(crate::fileops::new_text_file(dir, "rf-protected").unwrap_err().is::<Blocked>());
        // a file, a folder with a file in it and an empty folder, copied and moved: refused with the reason, and still where they were
        use crate::fileops::{Tracker, Transfer};
        let from = std::env::temp_dir().join(format!("rf-protected-from-{}", std::process::id()));
        std::fs::create_dir_all(from.join("rf-full")).unwrap();
        std::fs::create_dir_all(from.join("rf-empty")).unwrap();
        std::fs::write(from.join("rf-one.txt"), b"x").unwrap();
        std::fs::write(from.join("rf-full").join("a.txt"), b"x").unwrap();
        for kind in [Transfer::Copy, Transfer::Move] {
            for name in ["rf-one.txt", "rf-full", "rf-empty"] {
                let tracker = std::sync::Arc::new(Tracker::new(Box::new(|_, _, _| {}), Default::default()));
                let e = crate::fastcopy::transfer(kind, &[from.join(name)], dir, tracker.clone()).unwrap_err();
                assert!(e.is::<Blocked>(), "{name}: {e:#}");
                assert!(tracker.results.lock().unwrap().is_empty(), "nothing to undo");
                assert!(from.join(name).exists() && !dir.join(name).exists());
            }
        }
        std::fs::remove_dir_all(&from).unwrap();
    }
}
