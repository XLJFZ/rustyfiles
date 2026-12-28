//! The mark macOS puts on a download (its `com.apple.quarantine` attribute): Gatekeeper checks an app that has it before it first runs.
//!
//! What is extracted keeps its execute permission, so without the mark a program out of a downloaded archive would run unchecked. So
//! everything an extraction makes gets the mark of its archive, as it is made; what was in the destination before is left alone. Only the
//! Mac has this mark: elsewhere, and for an archive without it, nothing here does anything.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use super::zone::Mark;

/// The mark of `archive`, if it has one.
pub(crate) fn of(archive: &Path) -> Mark {
    sys::get(archive).filter(|v| !v.is_empty()).map(Into::into)
}

/// Marks a file just made, before anything is in it. Returns the permissions it can get: a program that could not be marked must not
/// be ready to run.
pub(crate) fn file(mark: &Mark, made: &File, mode: Option<u32>) -> Option<u32> {
    match mark {
        Some(v) if !sys::set_open(made, v) => mode.map(|m| m & !0o111),
        _ => mode,
    }
}

/// Marks a folder or a link just made (the link itself, not what it leads to).
pub(crate) fn path(mark: &Mark, made: &Path) {
    if let Some(v) = mark {
        sys::set(made, v);
    }
}

/// `fs::create_dir_all`, with the mark on every folder it makes.
pub(crate) fn create_dir_all(mark: &Mark, dir: &Path) -> io::Result<()> {
    if cfg!(not(target_os = "macos")) || mark.is_none() || dir.as_os_str().is_empty() || dir.is_dir() {
        return fs::create_dir_all(dir);
    }
    if let Some(up) = dir.parent() {
        create_dir_all(mark, up)?;
    }
    match fs::create_dir(dir) {
        Ok(()) => {
            path(mark, dir);
            Ok(())
        }
        // (another writer made it at the same moment, and marks it)
        Err(_) if dir.is_dir() => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::fs::File;
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    const NAME: &CStr = c"com.apple.quarantine";
    const XATTR_NOFOLLOW: c_int = 1;

    unsafe extern "C" {
        fn getxattr(path: *const c_char, name: *const c_char, value: *mut c_void, size: usize, position: u32, options: c_int) -> isize;
        fn setxattr(path: *const c_char, name: *const c_char, value: *const c_void, size: usize, position: u32, options: c_int) -> c_int;
        fn fsetxattr(fd: c_int, name: *const c_char, value: *const c_void, size: usize, position: u32, options: c_int) -> c_int;
    }

    pub(super) fn get(path: &Path) -> Option<Vec<u8>> {
        let path = CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: both names end in NUL; without a buffer the call only returns the size, then it writes at most that many bytes
        unsafe {
            let size = getxattr(path.as_ptr(), NAME.as_ptr(), std::ptr::null_mut(), 0, 0, 0);
            let mut value = vec![0u8; usize::try_from(size).ok()?];
            let size = getxattr(path.as_ptr(), NAME.as_ptr(), value.as_mut_ptr().cast(), value.len(), 0, 0);
            value.truncate(usize::try_from(size).ok()?);
            Some(value)
        }
    }

    pub(super) fn set(path: &Path, value: &[u8]) -> bool {
        let Ok(path) = CString::new(path.as_os_str().as_bytes()) else { return false };
        // SAFETY: both names end in NUL, and `value` is as long as said
        unsafe { setxattr(path.as_ptr(), NAME.as_ptr(), value.as_ptr().cast(), value.len(), 0, XATTR_NOFOLLOW) == 0 }
    }

    pub(super) fn set_open(file: &File, value: &[u8]) -> bool {
        // SAFETY: as above, and the file is open
        unsafe { fsetxattr(file.as_raw_fd(), NAME.as_ptr(), value.as_ptr().cast(), value.len(), 0, 0) == 0 }
    }
}

#[cfg(not(target_os = "macos"))]
mod sys {
    use std::fs::File;
    use std::path::Path;

    pub(super) fn get(_: &Path) -> Option<Vec<u8>> {
        None
    }

    pub(super) fn set(_: &Path, _: &[u8]) -> bool {
        true
    }

    pub(super) fn set_open(_: &File, _: &[u8]) -> bool {
        true
    }
}
