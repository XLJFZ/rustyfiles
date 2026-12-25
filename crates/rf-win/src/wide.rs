use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf, Prefix};

/// NUL-terminated UTF-16.
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// [`wide`] for a name given to the shell (`SHParseDisplayName`, `SHCreateItemFromParsingName`): an FTP address with its backslashes
/// turned into slashes. `Path::join` puts a backslash before each name it adds, and the shell refuses `ftp://host:port\DCIM` with
/// "The parameter is incorrect" (0x80070057), so dragging, copying and the menu failed on FTP while the list worked (issue 223).
pub fn shell_name(s: impl AsRef<OsStr>) -> Vec<u16> {
    let mut w: Vec<u16> = s.as_ref().encode_wide().collect();
    let ftp: Vec<u16> = "ftp://".encode_utf16().collect();
    let is_ftp = w.len() > ftp.len() && w[..ftp.len()].iter().zip(&ftp).all(|(a, b)| char::from_u32(u32::from(*a)).is_some_and(|c| c.to_ascii_lowercase() as u32 == u32::from(*b)));
    if is_ftp {
        for c in w.iter_mut() {
            if *c == u16::from(b'\\') {
                *c = u16::from(b'/');
            }
        }
    }
    w.push(0);
    w
}

/// UTF-16 buffer (possibly NUL-terminated) → String.
pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Adds the `\\?\` prefix so paths longer than MAX_PATH work. With that prefix Windows
/// takes the path literally, so `/` separators are turned into backslashes first.
pub fn long_path(p: &Path) -> Vec<u16> {
    let s = p.as_os_str();
    let mut raw: Vec<u16> = s.encode_wide().collect();
    for c in raw.iter_mut() {
        if *c == u16::from(b'/') {
            *c = u16::from(b'\\');
        }
    }
    let has_prefix = raw.starts_with(&[b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16]);
    let is_unc = raw.starts_with(&[b'\\' as u16, b'\\' as u16]);
    let mut out: Vec<u16> = Vec::with_capacity(raw.len() + 9);
    if !has_prefix {
        if is_unc {
            out.extend(r"\\?\UNC".encode_utf16());
            out.extend_from_slice(&raw[1..]); // keep one leading backslash
        } else {
            out.extend(r"\\?\".encode_utf16());
            out.extend_from_slice(&raw);
        }
    } else {
        out.extend_from_slice(&raw);
    }
    out.push(0);
    out
}

/// Whether a single path component ends with a dot or a space, ignoring `.` and `..`.
fn ends_with_dot_or_space(name: &OsStr) -> bool {
    if name == OsStr::new(".") || name == OsStr::new("..") {
        return false;
    }
    matches!(name.encode_wide().last(), Some(c) if c == u16::from(b'.') || c == u16::from(b' '))
}

/// The offending name inside `c` if it ends with a dot or a space (a normal component, or a UNC share name).
fn component_offender<'a>(c: &Component<'a>) -> Option<&'a OsStr> {
    match c {
        Component::Normal(name) if ends_with_dot_or_space(name) => Some(name),
        Component::Prefix(prefix) => match prefix.kind() {
            Prefix::UNC(_, share) | Prefix::VerbatimUNC(_, share) if ends_with_dot_or_space(share) => Some(share),
            _ => None,
        },
        _ => None,
    }
}

/// First component of `path` (folder, file name, or UNC share) whose name ends with a dot or a space, ignoring `.`, `..`, drive
/// letters, `\\?\` prefixes and URLs. Pure.
pub(crate) fn trailing_dot_or_space(path: &Path) -> Option<&OsStr> {
    if rf_core::addrcmd::looks_like_url(&path.to_string_lossy()) {
        return None;
    }
    path.components().find_map(|c| component_offender(&c))
}

/// First offending component in `path` and whether it is a folder (an ancestor component or UNC share, rather than the leaf item).
fn offending_component(path: &Path) -> Option<(&OsStr, bool)> {
    let comps: Vec<Component<'_>> = path.components().collect();
    for (i, c) in comps.iter().enumerate() {
        if let Some(name) = component_offender(c) {
            let is_folder = matches!(c, Component::Prefix(_)) || i + 1 < comps.len();
            return Some((name, is_folder));
        }
    }
    None
}

/// Strips `\\?\` (and turns `\\?\UNC\` back into `\\`) from a UTF-16 path returned by Win32. Pure.
fn strip_verbatim_prefix(w: &[u16]) -> PathBuf {
    const VERBATIM: [u16; 4] = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16];
    if !w.starts_with(&VERBATIM) {
        return PathBuf::from(OsString::from_wide(w));
    }
    let rest = &w[4..];
    let is_unc = rest.len() >= 4
        && rest[..3].iter().zip(b"unc").all(|(&a, &b)| char::from_u32(u32::from(a)).is_some_and(|c| c.to_ascii_lowercase() as u32 == u32::from(b)))
        && rest[3] == u16::from(b'\\');
    if is_unc {
        let mut out = Vec::with_capacity(rest.len() - 2);
        out.push(b'\\' as u16);
        out.push(b'\\' as u16);
        out.extend_from_slice(&rest[4..]);
        PathBuf::from(OsString::from_wide(&out))
    } else {
        PathBuf::from(OsString::from_wide(rest))
    }
}

/// Queries Windows for the 8.3 short form of a `\\?\`-prefixed NUL-terminated path (`GetShortPathNameW`).
fn short_path_wide(long: &[u16]) -> Option<Vec<u16>> {
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    use windows::core::PCWSTR;
    let mut buf = vec![0u16; long.len().max(260)];
    loop {
        // SAFETY: `long` is NUL-terminated UTF-16; `buf` is a writable UTF-16 slice of length `buf.len()`.
        let n = unsafe { GetShortPathNameW(PCWSTR(long.as_ptr()), Some(&mut buf)) } as usize;
        if n == 0 {
            return None;
        }
        if n < buf.len() {
            buf.truncate(n);
            return Some(buf);
        }
        buf.resize(n, 0);
    }
}

/// Looks up the 8.3 alternate name (`WIN32_FIND_DATAW.cAlternateFileName`) of `path` via `FindFirstFileW` on its `\\?\` path.
///
/// WHY (issue 5076): `GetShortPathNameW` skips querying `cAlternateFileName` for names that fit 8.3 length rules (such as `Inc.`,
/// three characters plus a trailing dot), returning `Inc.` unchanged even when NTFS assigned it `INC~1`.
fn alternate_short_name(path: &Path) -> Option<OsString> {
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    use windows::core::PCWSTR;
    let long = long_path(path);
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `long` is NUL-terminated UTF-16 and `data` is a valid out-pointer; handle is closed immediately.
    let handle = unsafe { FindFirstFileW(PCWSTR(long.as_ptr()), &mut data) }.ok()?;
    let _ = unsafe { FindClose(handle) };
    let len = data.cAlternateFileName.iter().position(|&c| c == 0).unwrap_or(data.cAlternateFileName.len());
    if len == 0 {
        return None;
    }
    let alt = OsString::from_wide(&data.cAlternateFileName[..len]);
    (!ends_with_dot_or_space(&alt)).then_some(alt)
}

/// Replaces any remaining trailing-dot/space normal components in `path` with their NTFS 8.3 alternate names.
fn resolve_remaining_short_names(path: &Path) -> Result<PathBuf, anyhow::Error> {
    let comps: Vec<Component<'_>> = path.components().collect();
    let mut out = PathBuf::new();
    for (i, c) in comps.iter().enumerate() {
        match c {
            Component::Normal(name) if ends_with_dot_or_space(name) => {
                let probe = out.join(name);
                match alternate_short_name(&probe) {
                    Some(alt) => out.push(alt),
                    None => return Err(unopenable_error(name, i + 1 < comps.len())),
                }
            }
            _ => out.push(c.as_os_str()),
        }
    }
    if let Some((name, is_folder)) = offending_component(&out) {
        return Err(unopenable_error(name, is_folder));
    }
    Ok(out)
}

/// Returns a plain Win32 path that the shell and external programs can open (issue 5076).
///
/// Paths with no component ending in a dot or a space are returned unchanged. Otherwise Win32 path normalisation strips trailing
/// dots and spaces and looks up the wrong path, while `SHCreateItemFromParsingName` rejects `\\?\` paths too; so the offending
/// prefix is resolved to its 8.3 short name (leaving any clean trailing components and file extension intact), or an error explains
/// why Windows programs cannot open it.
pub fn openable_path(path: &Path) -> anyhow::Result<PathBuf> {
    if trailing_dot_or_space(path).is_none() {
        return Ok(path.to_path_buf());
    }
    let comps: Vec<Component<'_>> = path.components().collect();
    let last_bad = comps.iter().rposition(|c| component_offender(c).is_some()).unwrap();
    // Keep `RootDir` attached to a UNC prefix so pushing the remaining tail never resets the path.
    let split = if matches!(comps.get(last_bad + 1), Some(Component::RootDir)) { last_bad + 2 } else { last_bad + 1 };
    let bad_prefix: PathBuf = comps[..split].iter().collect();

    if let Some(short_w) = short_path_wide(&long_path(&bad_prefix)) {
        let mut resolved = strip_verbatim_prefix(&short_w);
        for c in &comps[split..] {
            resolved.push(c.as_os_str());
        }
        if trailing_dot_or_space(&resolved).is_none() {
            return Ok(resolved);
        }
        return resolve_remaining_short_names(&resolved);
    }

    let (name, is_folder) = offending_component(path).expect("checked above");
    Err(unopenable_error(name, is_folder))
}

fn unopenable_error(name: &OsStr, is_folder: bool) -> anyhow::Error {
    let name = name.to_string_lossy();
    if is_folder {
        anyhow::anyhow!("Windows programs cannot open a file in \"{name}\" because the folder's name ends with a dot or a space; rename the folder to open it")
    } else {
        anyhow::anyhow!("Windows programs cannot open \"{name}\" because its name ends with a dot or a space; rename it to open it")
    }
}

/// `paths` with short names (`AAAAAA~1`) written as the items' own names. What Windows does not know stays as it is.
///
/// WHY (issue 4924). The shell's drag object names an item past 260 characters in its short form, our own drags too: a folder moved
/// that way arrived named `AAAAAA~1`, and the pane it left was not read again, as its folder was not the one in the path.
/// Asks the disk (only about a path with a `~`), so not for the interface thread.
pub fn long_names(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().map(|p| long_name(p).unwrap_or_else(|| p.clone())).collect()
}

fn long_name(p: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Storage::FileSystem::GetLongPathNameW;
    if !p.as_os_str().encode_wide().any(|c| c == u16::from(b'~')) {
        return None;
    }
    let w = long_path(p);
    let mut buf = vec![0u16; 32768]; // the longest path Windows has
    // SAFETY: `w` is NUL-terminated; the buffer is as long as it is said to be.
    let n = unsafe { GetLongPathNameW(windows::core::PCWSTR(w.as_ptr()), Some(&mut buf)) } as usize;
    if n == 0 || n > buf.len() {
        return None;
    }
    let long = &buf[..n];
    let (prefix, unc): (Vec<u16>, Vec<u16>) = (r"\\?\".encode_utf16().collect(), r"\\?\UNC\".encode_utf16().collect());
    // the prefix is ours unless the caller's path had it
    let out = if p.as_os_str().encode_wide().take(4).eq(prefix.iter().copied()) {
        long.to_vec()
    } else if let Some(rest) = long.strip_prefix(&unc[..]) {
        r"\\".encode_utf16().chain(rest.iter().copied()).collect()
    } else {
        long.strip_prefix(&prefix[..]).unwrap_or(long).to_vec()
    };
    Some(PathBuf::from(std::ffi::OsString::from_wide(&out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cleans up a temp folder through its `\\?\` path even if a test panics (issue 5076).
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rf-wide-{tag}-{}", std::process::id()));
            let verbatim = PathBuf::from(from_wide(&long_path(&dir)));
            let _ = std::fs::remove_dir_all(&verbatim);
            std::fs::create_dir_all(&verbatim).unwrap();
            Self(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let verbatim = PathBuf::from(from_wide(&long_path(&self.0)));
            let _ = std::fs::remove_dir_all(&verbatim);
        }
    }

    fn verbatim(p: &Path) -> PathBuf {
        PathBuf::from(from_wide(&long_path(p)))
    }

    /// Issue 4924. (A short name written out is tried with the engine: `fastcopy`.)
    #[test]
    fn a_name_that_only_looks_short_stays() {
        let d = std::env::temp_dir().join(format!("rf-long-names-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let d = long_names(&[d])[0].clone();
        let own = d.join("notes~1");
        std::fs::write(&own, b"x").unwrap();
        let verbatim = PathBuf::from(format!(r"\\?\{}", own.display()));
        let same = vec![own, verbatim, d.join("gone~1"), PathBuf::from(r"C:\Users\x"), PathBuf::from("ftp://h/a~1"), PathBuf::from("a~1")];
        assert_eq!(long_names(&same), same);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_ftp_address_reaches_the_shell_with_slashes_and_a_path_as_it_is() {
        let text = |w: Vec<u16>| from_wide(&w);
        assert_eq!(text(shell_name(r"ftp://192.168.1.5:2221\DCIM\a.jpg")), "ftp://192.168.1.5:2221/DCIM/a.jpg");
        assert_eq!(text(shell_name(r"FTP://h\x")), "FTP://h/x");
        assert_eq!(text(shell_name(r"C:\Users\x")), r"C:\Users\x");
        assert_eq!(text(shell_name(r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\x")), r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\x");
    }

    /// Issue 5076: only components ending with a dot or a space (not `.`, `..`, drive letters or `\\?\`) need short-name lookup.
    #[test]
    fn detects_components_ending_with_dot_or_space() {
        assert_eq!(trailing_dot_or_space(Path::new(r"C:\a.\b")), Some(OsStr::new("a.")));
        assert_eq!(trailing_dot_or_space(Path::new(r"C:\a\b.")), Some(OsStr::new("b.")));
        assert_eq!(trailing_dot_or_space(Path::new(r"C:\a \b")), Some(OsStr::new("a ")));
        assert_eq!(trailing_dot_or_space(Path::new(r"C:\a\..\b")), None);
        assert_eq!(trailing_dot_or_space(Path::new(r"\\?\C:\a.\b")), Some(OsStr::new("a.")));
        assert_eq!(trailing_dot_or_space(Path::new(r"\\server\share.\x")), Some(OsStr::new("share.")));
        assert_eq!(trailing_dot_or_space(Path::new(r"\\?\UNC\server\share.\x")), Some(OsStr::new("share.")));
        assert_eq!(trailing_dot_or_space(Path::new(r"C:\a\.\b")), None);
        assert_eq!(trailing_dot_or_space(Path::new(r"\\?\C:\a\..\b")), None);
        assert_eq!(trailing_dot_or_space(Path::new(r"C:\a\.hidden\file.txt")), None);
        assert_eq!(trailing_dot_or_space(Path::new("https://en.wikipedia.org/wiki/Inc.")), None);
    }

    /// Issue 5076: stripping `\\?\` and `\\?\UNC\` yields plain Win32 paths.
    #[test]
    fn strips_verbatim_and_unc_prefixes() {
        let strip = |s: &str| {
            let w: Vec<u16> = s.encode_utf16().collect();
            strip_verbatim_prefix(&w)
        };
        assert_eq!(strip(r"\\?\C:\Temp\INC~1"), PathBuf::from(r"C:\Temp\INC~1"));
        assert_eq!(strip(r"\\?\UNC\server\SHARE~1\a.txt"), PathBuf::from(r"\\server\SHARE~1\a.txt"));
        assert_eq!(strip(r"\\?\unc\server\share\a.txt"), PathBuf::from(r"\\server\share\a.txt"));
        assert_eq!(strip(r"C:\Temp\a.txt"), PathBuf::from(r"C:\Temp\a.txt"));
    }

    /// Issue 5076: a normal path without trailing dots or spaces comes back unchanged.
    #[test]
    fn normal_path_comes_back_unchanged() {
        let tmp = TempDir::new("normal");
        let file = tmp.0.join("plain").join("a.txt");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"hello").unwrap();
        assert_eq!(openable_path(&file).unwrap(), file);
    }

    /// Issue 5076: a file in a folder ending with a dot or a space resolves to a plain readable path or names the folder.
    #[test]
    fn file_in_trailing_dot_or_space_folder_is_openable_or_explained() {
        let tmp = TempDir::new("folder");
        for folder_name in ["Inc.", "Space "] {
            let folder = tmp.0.join(folder_name);
            let file = folder.join("a.json");
            std::fs::create_dir_all(verbatim(&folder)).unwrap();
            std::fs::write(verbatim(&file), b"payload-5076").unwrap();

            match openable_path(&file) {
                Ok(resolved) => {
                    let s = resolved.to_string_lossy();
                    assert!(!s.starts_with(r"\\?\"), "must be a plain unprefixed path: {s}");
                    assert_eq!(std::fs::read(&resolved).unwrap(), b"payload-5076", "plain path {s} must be readable");
                    assert_eq!(resolved.extension().and_then(|e| e.to_str()), Some("json"), "extension preserved: {s}");
                    println!("issue 5076 [{folder_name}]: short path used -> {s}");
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    assert!(msg.contains(folder_name), "error must name the offending folder {folder_name:?}: {msg}");
                    println!("issue 5076 [{folder_name}]: short names off -> {msg}");
                }
            }
        }
    }

    /// Issue 5076: a file whose own name ends with a dot resolves to a plain readable path or names the file.
    #[test]
    fn file_ending_with_dot_is_openable_or_explained() {
        let tmp = TempDir::new("filedot");
        for file_name in ["a.txt.", "a."] {
            let file = tmp.0.join(file_name);
            std::fs::write(verbatim(&file), b"dot-file-5076").unwrap();

            match openable_path(&file) {
                Ok(resolved) => {
                    let s = resolved.to_string_lossy();
                    assert!(!s.starts_with(r"\\?\"), "must be a plain unprefixed path: {s}");
                    assert_eq!(std::fs::read(&resolved).unwrap(), b"dot-file-5076", "plain path {s} must be readable");
                    println!("issue 5076 [{file_name}]: short path used -> {s}");
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    assert!(msg.contains(file_name), "error must name the offending file {file_name:?}: {msg}");
                    println!("issue 5076 [{file_name}]: short names off -> {msg}");
                }
            }
        }
    }

    /// Issue 5076: when no short path can be resolved, the error names the offending folder and says renaming fixes it.
    #[test]
    fn unresolvable_trailing_dot_folder_returns_clear_error() {
        let missing = std::env::temp_dir().join(format!("rf-wide-missing-{}", std::process::id())).join("Inc.").join("a.txt");
        let err = openable_path(&missing).unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("Inc."), "{msg}");
        assert!(msg.to_ascii_lowercase().contains("rename"), "{msg}");
    }
}
