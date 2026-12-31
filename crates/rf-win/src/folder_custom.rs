//! A folder's own icon (desktop.ini), for the Properties window's Customize tab. Blocking disk work
//! (and a shell dialog for `pick_icon`): call off the UI thread.

use std::path::Path;

use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
use windows::Win32::UI::Shell::{PickIconDlg, SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify};
use windows::core::PCWSTR;

use crate::localized::decode_with_codepage;
use crate::wide::{from_wide, long_path, wide};

const SECTION: &str = ".ShellClassInfo";
const TAGS_SECTION: &str = "{F29F85E0-4FF9-1068-AB91-08002B27B3D9}";
const ATTR_READONLY: u32 = 0x1;
const ATTR_HIDDEN: u32 = 0x2;
const ATTR_SYSTEM: u32 = 0x4;
const ATTR_NORMAL: u32 = 0x80;

/// desktop.ini bytes → text. A file without a mark is the PC's ANSI code page unless it is valid UTF-8, the way the folder's own
/// name is read from it (`localized`). It was read as one character per byte, so an icon in a folder with a Chinese name was looked
/// for under a garbled path, and choosing another icon wrote the garbled text of every other key back (issue 6138).
fn decode(b: &[u8]) -> String {
    decode_with_codepage(b, crate::encoding::legacy_ansi_codepage())
}

/// What Explorer writes: UTF-16LE with a BOM.
fn encode(text: &str) -> Vec<u8> {
    let mut out = vec![0xff, 0xfe];
    for u in text.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

fn section_name(line: &str) -> Option<&str> {
    let t = line.trim();
    t.strip_prefix('[')?.strip_suffix(']')
}

/// `key=value` of a line, key trimmed.
fn key_value(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once('=')?;
    Some((k.trim(), v.trim()))
}

fn get_key(lines: &[String], section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for l in lines {
        if let Some(s) = section_name(l) {
            inside = s.eq_ignore_ascii_case(section);
        } else if inside && let Some((k, v)) = key_value(l) && k.eq_ignore_ascii_case(key) {
            return Some(v.to_string());
        }
    }
    None
}

/// Removes every `key` in `section`.
fn remove_key(lines: &mut Vec<String>, section: &str, key: &str) {
    let mut inside = false;
    lines.retain(|l| {
        if let Some(s) = section_name(l) {
            inside = s.eq_ignore_ascii_case(section);
            true
        } else {
            !(inside && key_value(l).is_some_and(|(k, _)| k.eq_ignore_ascii_case(key)))
        }
    });
}

/// Puts `key=value` into `section` (replacing the key, creating the section at the top when absent).
fn set_key(lines: &mut Vec<String>, section: &str, key: &str, value: &str) {
    remove_key(lines, section, key);
    let entry = format!("{key}={value}");
    match lines.iter().position(|l| section_name(l).is_some_and(|s| s.eq_ignore_ascii_case(section))) {
        Some(i) => lines.insert(i + 1, entry),
        None => {
            lines.insert(0, entry);
            lines.insert(0, format!("[{section}]"));
        }
    }
}

/// Drops sections left without any key and blank lines; true when nothing meaningful remains.
fn tidy(lines: &mut Vec<String>) -> bool {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if section_name(&lines[i]).is_some() {
            let mut j = i + 1;
            while j < lines.len() && section_name(&lines[j]).is_none() {
                j += 1;
            }
            if lines[i + 1..j].iter().any(|l| !l.trim().is_empty()) {
                out.push(lines[i].clone());
                out.extend(lines[i + 1..j].iter().filter(|l| !l.trim().is_empty()).cloned());
            }
            i = j;
        } else {
            if !lines[i].trim().is_empty() {
                out.push(lines[i].clone());
            }
            i += 1;
        }
    }
    *lines = out;
    lines.is_empty()
}

/// The lines and whether desktop.ini exists. Only a missing file lets an edit start from scratch.
fn read_lines(ini: &Path) -> std::io::Result<(Vec<String>, bool)> {
    match std::fs::read(ini) {
        Ok(b) => Ok((decode(&b).lines().map(str::to_string).collect(), true)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Vec::new(), false)),
        Err(e) => Err(e),
    }
}

fn set_raw_attrs(path: &Path, attrs: u32) -> std::io::Result<()> {
    // (the `\\?\` form: past 260 characters a plain path is not found, and the folder's tags and icon could not be set)
    let w = long_path(path);
    unsafe { SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attrs)) }.map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

fn attrs_of(path: &Path) -> Option<u32> {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|m| m.file_attributes())
}

/// Parsed custom icon entry from a folder's `desktop.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderIcon {
    pub file: String,
    pub index: i32,
}

/// Reads the folder's icon metadata from `desktop.ini`.
pub fn folder_icon_info(dir: &Path) -> Option<FolderIcon> {
    let (lines, _) = read_lines(&dir.join("desktop.ini")).ok()?;
    if let Some(res) = get_key(&lines, SECTION, "IconResource").filter(|s| !s.is_empty()) {
        // "path,index"; the index may be negative (a resource id) and the path may itself hold commas
        let (file, index) = match res.rsplit_once(',') {
            Some((f, i)) if i.trim().parse::<i32>().is_ok() => (f.trim().trim_matches('"').to_string(), i.trim().parse().unwrap_or(0)),
            _ => (res.trim_matches('"').to_string(), 0),
        };
        return Some(FolderIcon { file, index });
    }
    let file = get_key(&lines, SECTION, "IconFile").filter(|s| !s.is_empty())?;
    let index = get_key(&lines, SECTION, "IconIndex").and_then(|s| s.parse().ok()).unwrap_or(0);
    Some(FolderIcon { file: file.trim_matches('"').to_string(), index })
}

/// The folder's own icon from its desktop.ini (`[.ShellClassInfo]` `IconResource=path,index`, or `IconFile` +
/// `IconIndex`), as (file, index); None when it uses the default. The file is as stored (may hold %env%).
pub fn folder_icon(dir: &Path) -> Option<(String, i32)> {
    folder_icon_info(dir).map(|i| (i.file, i.index))
}

/// Sets (Some) or removes (None) the folder's icon the way Explorer does: edits desktop.ini (UTF-16LE with a
/// BOM, other sections and keys kept), marks it hidden + system, and sets the folder's READONLY attribute
/// (what makes Explorer read desktop.ini). Removing drops the icon keys, deletes desktop.ini when nothing else
/// is left in it and then clears the folder's READONLY bit; either way the shell is told to refresh the folder.
pub fn set_folder_icon(dir: &Path, icon: Option<(&str, i32)>) -> anyhow::Result<()> {
    let dir = &*crate::wide::exact(dir);
    let ini = dir.join("desktop.ini");
    let (mut lines, existed) = read_lines(&ini)?;
    match icon {
        Some((file, index)) => {
            remove_key(&mut lines, SECTION, "IconFile");
            remove_key(&mut lines, SECTION, "IconIndex");
            set_key(&mut lines, SECTION, "IconResource", &format!("{file},{index}"));
            tidy(&mut lines);
            if existed {
                // a hidden + system file cannot be overwritten until those bits are off
                set_raw_attrs(&ini, ATTR_NORMAL)?;
            }
            let mut text = lines.join("\r\n");
            text.push_str("\r\n");
            std::fs::write(&ini, encode(&text))?;
            set_raw_attrs(&ini, ATTR_HIDDEN | ATTR_SYSTEM)?;
            let cur = attrs_of(dir).unwrap_or(0);
            if cur & ATTR_READONLY == 0 {
                set_raw_attrs(dir, cur | ATTR_READONLY)?;
            }
        }
        None => {
            if !existed {
                return Ok(());
            }
            remove_key(&mut lines, SECTION, "IconResource");
            remove_key(&mut lines, SECTION, "IconFile");
            remove_key(&mut lines, SECTION, "IconIndex");
            let empty = tidy(&mut lines);
            set_raw_attrs(&ini, ATTR_NORMAL)?;
            if empty {
                std::fs::remove_file(&ini)?;
                let cur = attrs_of(dir).unwrap_or(0);
                if cur & ATTR_READONLY != 0 {
                    let a = cur & !ATTR_READONLY;
                    set_raw_attrs(dir, if a == 0 { ATTR_NORMAL } else { a })?;
                }
            } else {
                let mut text = lines.join("\r\n");
                text.push_str("\r\n");
                std::fs::write(&ini, encode(&text))?;
                set_raw_attrs(&ini, ATTR_HIDDEN | ATTR_SYSTEM)?;
            }
        }
    }
    let w = wide(dir);
    // SAFETY: a NUL-terminated wide path, read during the call
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(w.as_ptr() as *const _), None) };
    Ok(())
}

/// Writes `bytes` to `ini` via a sibling temp file and rename so a failed write leaves the old file intact (issue 6059).
fn write_ini_atomic(ini: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = ini.with_file_name("desktop.ini.rf-tmp");
    let existed = ini.exists();
    let old_attrs = if existed { attrs_of(ini) } else { None };
    let write_res = (|| -> std::io::Result<()> {
        // (a new file, never one that lies there already: under a link of that name the write would go elsewhere)
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::File::create_new(&tmp)?;
        use std::io::Write;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if existed {
        // hidden + system must come off before replacing on Windows
        if let Err(e) = set_raw_attrs(ini, ATTR_NORMAL) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    }
    if let Err(e) = std::fs::rename(&tmp, ini) {
        let _ = std::fs::remove_file(&tmp);
        if let Some(a) = old_attrs {
            let _ = set_raw_attrs(ini, a);
        }
        return Err(e);
    }
    Ok(())
}

/// Normalizes folder tag entries: trims whitespace, drops empties, and deduplicates case-insensitively.
pub fn normalize_folder_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    }
    out
}

/// Reads a folder's Windows Explorer tags from its `desktop.ini` (ANSI, UTF-8, or UTF-16LE/BE; issue 6059).
pub fn folder_tags(dir: &Path) -> Vec<String> {
    let text = match std::fs::read(dir.join("desktop.ini")) {
        Ok(b) => decode(&b),
        Err(_) => return Vec::new(),
    };
    rf_core::wintags::folder_tags(&text)
}

/// Writes or clears a folder's Windows Explorer tags (`Prop5=31,Tag1;Tag2`) in `desktop.ini` (issue 6059).
/// Preserves all other sections and keys (including ANSI-encoded ones decoded in the system code page),
/// replaces the file atomically via a temp file + rename, sets hidden + system on `desktop.ini`, and
/// ensures the folder keeps `READONLY` so Explorer reads it.
pub fn set_folder_tags(dir: &Path, tags: &[String]) -> anyhow::Result<()> {
    let dir = &*crate::wide::exact(dir);
    let ini = dir.join("desktop.ini");
    let (mut lines, existed) = read_lines(&ini)?;
    let clean = normalize_folder_tags(tags);
    if !clean.is_empty() {
        set_key(&mut lines, TAGS_SECTION, "Prop5", &format!("31,{}", clean.join(";")));
        tidy(&mut lines);
        let mut text = lines.join("\r\n");
        text.push_str("\r\n");
        write_ini_atomic(&ini, &encode(&text))?;
        set_raw_attrs(&ini, ATTR_HIDDEN | ATTR_SYSTEM)?;
        let cur = attrs_of(dir).unwrap_or(0);
        if cur & ATTR_READONLY == 0 {
            set_raw_attrs(dir, cur | ATTR_READONLY)?;
        }
    } else if existed {
        remove_key(&mut lines, TAGS_SECTION, "Prop5");
        let empty = tidy(&mut lines);
        if empty {
            set_raw_attrs(&ini, ATTR_NORMAL)?;
            std::fs::remove_file(&ini)?;
            let cur = attrs_of(dir).unwrap_or(0);
            if cur & ATTR_READONLY != 0 {
                let a = cur & !ATTR_READONLY;
                set_raw_attrs(dir, if a == 0 { ATTR_NORMAL } else { a })?;
            }
        } else {
            let mut text = lines.join("\r\n");
            text.push_str("\r\n");
            write_ini_atomic(&ini, &encode(&text))?;
            set_raw_attrs(&ini, ATTR_HIDDEN | ATTR_SYSTEM)?;
        }
    } else {
        return Ok(());
    }
    let w = wide(dir);
    // SAFETY: a NUL-terminated wide path, read during the call
    unsafe { SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(w.as_ptr() as *const _), None) };
    Ok(())
}

/// The variables a folder's `desktop.ini` may use in the path of its icon: the places Windows and programs keep icon files in.
///
/// WHY NOT EVERY VARIABLE (a private security report, 2026-12-15). The path is written by whoever made the folder, which on a share,
/// a USB drive or a synced folder is someone else. Every variable of this process was put into it, so such a file could lift a value
/// out of the environment (a key or a token kept there) into a path that is then looked up on a server of its choosing.
const ICON_PATH_VARS: [&str; 21] = [
    "SystemRoot",
    "windir",
    "SystemDrive",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "ProgramW6432",
    "CommonProgramFiles",
    "ProgramData",
    "ALLUSERSPROFILE",
    "PUBLIC",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "HOMEDRIVE",
    "HOMEPATH",
    "TEMP",
    "TMP",
    "CommonProgramFiles(x86)",
    "OneDrive",
    "OneDriveConsumer",
    "OneDriveCommercial",
];

/// `\\server\share` of a path on another computer, lower case; `Some(String::new())` for a device path, which is no place to read
/// an icon from at all. `None` for a path on a drive or a relative one. Pure.
fn remote_root(p: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    match p.components().next() {
        Some(Component::Prefix(pre)) => match pre.kind() {
            Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                Some(format!(r"\\{}\{}", server.to_string_lossy(), share.to_string_lossy()).to_lowercase())
            }
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) => None,
            _ => Some(String::new()),
        },
        _ => {
            // (`//server/share` and other spellings the parser does not call a prefix)
            let s = p.to_string_lossy();
            (s.starts_with(r"\\") || s.starts_with("//")).then(String::new)
        }
    }
}

/// Whether the icon file `icon`, named by a `desktop.ini` or a shortcut found in `from`, is on another computer than `from` itself,
/// and so must not be opened to draw a row. Pure.
///
/// WHY (a private security report, 2026-12-15). Opening a file on `\\host\share` makes Windows sign in to that host with the user's
/// account. A folder with such an icon path in its `desktop.ini` did that for whoever only LOOKED at the folder above it: no click.
/// Windows' own shell refuses remote icon paths for the same reason. An icon on the share the folder itself is on stays allowed:
/// that share is already open, and a NAS's own folder icons live there.
pub fn icon_on_another_computer(icon: &Path, from: Option<&Path>) -> bool {
    match remote_root(icon) {
        None => false,
        Some(root) => root.is_empty() || from.and_then(remote_root).is_none_or(|own| own != root),
    }
}

/// Expands `%NAME%` references to the folders icon files are kept in ([`ICON_PATH_VARS`]); every other name stays as written.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%') {
            Some(b) if b > 0 && ICON_PATH_VARS.iter().any(|v| v.eq_ignore_ascii_case(&after[..b])) && std::env::var(&after[..b]).is_ok() => {
                out.push_str(&std::env::var(&after[..b]).unwrap_or_default());
                rest = &after[b + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Windows' "Change Icon" dialog (PickIconDlg from shell32) owned by `owner`, starting at `file`,`index`
/// (default shell32.dll, 3). Returns the chosen (file, index), environment variables expanded, or None when
/// cancelled. Must run on an STA thread with a message loop (callers use `crate::sta::run`).
pub fn pick_icon(owner: HWND, file: &str, index: i32) -> Option<(String, i32)> {
    crate::shell::ensure_com();
    let start = if file.is_empty() { r"%SystemRoot%\System32\shell32.dll".to_string() } else { file.to_string() };
    let start = expand_env(&start);
    let mut buf = [0u16; 520];
    let w = wide(&start);
    let n = w.len().min(buf.len() - 1);
    buf[..n].copy_from_slice(&w[..n]);
    let mut idx = if file.is_empty() { 3 } else { index };
    // SAFETY: buf is a writable, NUL-terminated buffer of the length passed; idx outlives the call
    let ok = unsafe { PickIconDlg(Some(owner), &mut buf, Some(&mut idx)) };
    if ok == 0 {
        return None;
    }
    let chosen = expand_env(&from_wide(&buf));
    if chosen.is_empty() { None } else { Some((chosen, idx)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rf-folder-custom-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn set_read_remove_icon() {
        let d = temp("a");
        assert_eq!(folder_icon(&d), None);
        set_folder_icon(&d, Some((r"C:\Windows\System32\shell32.dll", 4))).unwrap();
        assert_eq!(folder_icon(&d), Some((r"C:\Windows\System32\shell32.dll".to_string(), 4)));
        let ini = d.join("desktop.ini");
        let bytes = std::fs::read(&ini).unwrap();
        assert_eq!(&bytes[..2], &[0xff, 0xfe]); // UTF-16LE BOM like Explorer's
        let a = attrs_of(&ini).unwrap();
        assert!(a & ATTR_HIDDEN != 0 && a & ATTR_SYSTEM != 0);
        assert!(attrs_of(&d).unwrap() & ATTR_READONLY != 0);
        // change it (the hidden + system file is overwritten)
        set_folder_icon(&d, Some((r"C:\x\y.ico", 0))).unwrap();
        assert_eq!(folder_icon(&d), Some((r"C:\x\y.ico".to_string(), 0)));
        set_folder_icon(&d, None).unwrap();
        assert_eq!(folder_icon(&d), None);
        assert!(!ini.exists());
        assert!(attrs_of(&d).unwrap() & ATTR_READONLY == 0);
        set_folder_icon(&d, None).unwrap(); // nothing to remove: fine
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn unrelated_keys_survive_and_legacy_form_is_read() {
        let d = temp("b");
        let ini = d.join("desktop.ini");
        std::fs::write(&ini, "[.ShellClassInfo]\r\nIconFile=C:\\a.dll\r\nIconIndex=-7\r\nInfoTip=Merhaba\r\n\r\n[ViewState]\r\nMode=\r\nVid=\r\n").unwrap();
        assert_eq!(folder_icon(&d), Some((r"C:\a.dll".to_string(), -7)));
        set_folder_icon(&d, Some((r"C:\b.ico", 0))).unwrap();
        assert_eq!(folder_icon(&d), Some((r"C:\b.ico".to_string(), 0)));
        let text = decode(&std::fs::read(&ini).unwrap());
        assert!(text.contains("InfoTip=Merhaba") && text.contains("[ViewState]") && !text.contains("IconIndex"), "{text}");
        set_folder_icon(&d, None).unwrap();
        assert_eq!(folder_icon(&d), None);
        // other content remains: file and READONLY stay
        let text = decode(&std::fs::read(&ini).unwrap());
        assert!(text.contains("InfoTip=Merhaba") && !text.contains("IconResource"), "{text}");
        assert!(attrs_of(&d).unwrap() & ATTR_READONLY != 0);
        // clean up: hidden + system must come off before the tree can be removed
        set_raw_attrs(&ini, ATTR_NORMAL).unwrap();
        set_raw_attrs(&d, 0x10).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn changing_or_resetting_an_icon_leaves_an_unreadable_desktop_ini_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_WRITE};

        for (name, icon) in [("change-locked", Some(("new.ico", 1))), ("reset-locked", None)] {
            let d = temp(name);
            let ini = d.join("desktop.ini");
            let original = format!("[{SECTION}]\r\nIconResource=old.ico,0\r\nInfoTip=Keep me\r\n[{TAGS_SECTION}]\r\nProp5=31,Work\r\n");
            std::fs::write(&ini, &original).unwrap();
            // Only reads are blocked. Starting from an empty file could still overwrite or delete it.
            let held = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0).open(&ini).unwrap();
            let result = set_folder_icon(&d, icon);
            drop(held);
            let after = std::fs::read(&ini);
            std::fs::remove_dir_all(&d).unwrap();

            assert!(result.is_err(), "{name}");
            assert_eq!(after.unwrap(), original.as_bytes(), "{name}");
        }
    }

    /// Issue 6138: a desktop.ini in the PC's ANSI code page (here Chinese, 936), as programs write it without a mark.
    #[test]
    fn an_ansi_file_is_read_in_the_code_page_of_the_pc() {
        let mut raw = b"[.ShellClassInfo]\r\nIconResource=E:\\awa\\".to_vec();
        raw.extend_from_slice(&[0xCE, 0xC4, 0xBC, 0xFE, 0xBC, 0xD0]); // 文件夹
        raw.extend_from_slice(b"\\imageres.icl,3\r\n");
        let lines: Vec<String> = decode_with_codepage(&raw, 936).lines().map(str::to_string).collect();
        assert_eq!(get_key(&lines, SECTION, "IconResource").as_deref(), Some(r"E:\awa\文件夹\imageres.icl,3"));
        // the other forms: UTF-8 without a mark, UTF-8 and UTF-16 with one
        let text = "[.ShellClassInfo]\r\nInfoTip=文件夹\r\n";
        assert_eq!(decode(text.as_bytes()), text);
        assert_eq!(decode(&[&[0xEF, 0xBB, 0xBF], text.as_bytes()].concat()), text);
        assert_eq!(decode(&encode(text)), text);
        let be: Vec<u8> = [0xFE, 0xFF].into_iter().chain(text.encode_utf16().flat_map(u16::to_be_bytes)).collect();
        assert_eq!(decode(&be), text);
    }

    #[test]
    fn env_expansion() {
        assert_eq!(expand_env("100%"), "100%");
        assert_eq!(expand_env("%NO_SUCH_VAR_X%\\a"), "%NO_SUCH_VAR_X%\\a");
        if let Ok(r) = std::env::var("SystemRoot") {
            assert_eq!(expand_env(r"%SystemRoot%\x"), format!(r"{r}\x"));
            assert_eq!(expand_env(r"%systemroot%\x"), format!(r"{r}\x"), "any letter case, as Windows reads them");
        }
        // a variable that is no icon folder stays as written, whatever it holds (PATH is set on every PC)
        assert!(std::env::var("PATH").is_ok());
        assert_eq!(expand_env(r"\\host\%PATH%\a.ico"), r"\\host\%PATH%\a.ico");
    }

    /// The private report of 2026-12-15: an icon on another computer is not opened; one on the folder's own share or on a drive is.
    #[test]
    fn an_icon_on_another_computer_is_told_from_one_at_home() {
        let p = Path::new;
        // on a drive, or beside the folder: never another computer
        assert!(!icon_on_another_computer(p(r"C:\Windows\System32\shell32.dll"), Some(p(r"D:\Music"))));
        assert!(!icon_on_another_computer(p(r"\\?\C:\Icons\a.ico"), None));
        assert!(!icon_on_another_computer(p("folder.ico"), Some(p(r"\\nas\media\Films"))));
        // another host, from a local folder, from a shortcut, or from a folder on a different share or server
        assert!(icon_on_another_computer(p(r"\\evil\x\a.ico"), Some(p(r"D:\Music"))));
        assert!(icon_on_another_computer(p(r"\\evil\x\a.ico"), None));
        assert!(icon_on_another_computer(p(r"\\evil\x\a.ico"), Some(p(r"\\nas\media\Films"))));
        assert!(icon_on_another_computer(p(r"\\nas\other\a.ico"), Some(p(r"\\nas\media\Films"))));
        assert!(icon_on_another_computer(p(r"\\?\UNC\evil\x\a.ico"), Some(p(r"D:\Music"))));
        assert!(icon_on_another_computer(p("//evil/x/a.ico"), Some(p(r"D:\Music"))));
        // the share the folder is on is already open (a NAS's own icons), in any letter case and spelling
        assert!(!icon_on_another_computer(p(r"\\NAS\Media\icons\a.ico"), Some(p(r"\\nas\media\Films"))));
        assert!(!icon_on_another_computer(p(r"\\?\UNC\nas\media\a.ico"), Some(p(r"\\nas\media\Films"))));
        // a device path is no icon file
        assert!(icon_on_another_computer(p(r"\\.\pipe\x"), Some(p(r"D:\Music"))));
    }

    #[test]
    fn folder_tags_round_trip_preserves_other_keys_and_cleans_up() {
        let d = std::env::temp_dir().join(format!("rf-wintags-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ini = d.join("desktop.ini");
        std::fs::write(&ini, "[.ShellClassInfo]\r\nIconResource=x.ico,0\r\nInfoTip=KeepMe\r\n").unwrap();

        set_folder_tags(&d, &["Games".into(), " Work ".into(), "games".into()]).unwrap();
        assert_eq!(folder_tags(&d), ["Games", "Work"]);
        assert!(attrs_of(&d).unwrap() & ATTR_READONLY != 0);
        let text = decode(&std::fs::read(&ini).unwrap());
        assert!(text.contains("IconResource=x.ico,0") && text.contains("InfoTip=KeepMe"), "{text}");

        // what lies under the temporary name is not written into, and nothing is left there
        std::fs::write(d.join("desktop.ini.rf-tmp"), "old").unwrap();
        set_folder_tags(&d, &["Work".into()]).unwrap();
        assert_eq!(folder_tags(&d), ["Work"]);
        assert!(!d.join("desktop.ini.rf-tmp").exists());

        // Clearing tags removes Prop5 while leaving existing icon & note intact.
        set_folder_tags(&d, &[]).unwrap();
        assert!(folder_tags(&d).is_empty());
        let text = decode(&std::fs::read(&ini).unwrap());
        assert!(text.contains("IconResource=x.ico,0") && text.contains("InfoTip=KeepMe") && !text.contains("Prop5"), "{text}");

        set_raw_attrs(&ini, ATTR_NORMAL).unwrap();
        set_raw_attrs(&d, 0x10).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Properties › Customize past 260 characters ended in "The system cannot find the path specified".
    #[test]
    fn tags_and_icon_are_set_on_a_folder_past_260_characters() {
        let base = std::env::temp_dir().join(format!("rf-customize-long-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let d = base.join("a".repeat(120)).join("b".repeat(120));
        std::fs::create_dir_all(&d).unwrap();
        let ini = d.join("desktop.ini");

        let tagged = set_folder_tags(&d, &["Work".into()]).map_err(|e| e.to_string());
        let (tags, marked) = (folder_tags(&d), attrs_of(&ini).unwrap_or(0) & (ATTR_HIDDEN | ATTR_SYSTEM));
        let iconed = set_folder_icon(&d, Some((r"C:\Windows\System32\shell32.dll", 15))).map_err(|e| e.to_string());
        let icon = folder_icon(&d);
        let read_only = attrs_of(&d).unwrap_or(0) & ATTR_READONLY;
        let removed = set_folder_icon(&d, None).and_then(|()| set_folder_tags(&d, &[])).map_err(|e| e.to_string());
        let left = ini.exists();
        let _ = std::fs::remove_dir_all(&base);

        assert_eq!(tagged, Ok(()));
        assert_eq!(tags, ["Work"]);
        assert_eq!(marked, ATTR_HIDDEN | ATTR_SYSTEM);
        assert_eq!(iconed, Ok(()));
        assert_eq!(icon, Some((r"C:\Windows\System32\shell32.dll".into(), 15)));
        assert_eq!(read_only, ATTR_READONLY);
        assert_eq!(removed, Ok(()));
        assert!(!left);
    }
}
