//! Lossless URL editing for Windows Internet shortcut files.

use std::path::Path;

use windows::Win32::Globalization::{CP_UTF7, WideCharToMultiByte};
use windows::core::PCSTR;

#[derive(Clone)]
pub struct InternetShortcut {
    original: Vec<u8>,
    pub url: String,
    pub icon: Option<(String, i32)>,
}

#[derive(Clone, Copy)]
enum Encoding {
    Utf8(bool),
    Utf16(bool),
    Ansi(&'static encoding_rs::Encoding),
}

fn decode(data: &[u8]) -> Result<(String, Encoding), String> {
    if data.starts_with(&[0xff, 0xfe]) || data.starts_with(&[0xfe, 0xff]) {
        let le = data[0] == 0xff;
        let bytes = &data[2..];
        if bytes.len() % 2 != 0 {
            return Err("Invalid UTF-16 shortcut".into());
        }
        let units: Vec<_> = bytes
            .chunks_exact(2)
            .map(|b| {
                if le {
                    u16::from_le_bytes([b[0], b[1]])
                } else {
                    u16::from_be_bytes([b[0], b[1]])
                }
            })
            .collect();
        return String::from_utf16(&units)
            .map(|s| (s, Encoding::Utf16(le)))
            .map_err(|_| "Invalid UTF-16 shortcut".into());
    }
    if let Some(bytes) = data.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return std::str::from_utf8(bytes)
            .map(|s| (s.to_owned(), Encoding::Utf8(true)))
            .map_err(|_| "Invalid UTF-8 shortcut".into());
    }
    if !data.is_ascii() {
        if let Ok(s) = std::str::from_utf8(data) {
            return Ok((s.to_owned(), Encoding::Utf8(false)));
        }
    }
    let cp = unsafe { windows::Win32::Globalization::GetACP() };
    let label = match cp {
        932 => "shift_jis".to_string(),
        936 => "gbk".into(),
        949 => "euc-kr".into(),
        950 => "big5".into(),
        65001 => "utf-8".into(),
        _ => format!("windows-{cp}"),
    };
    let enc = encoding_rs::Encoding::for_label(label.as_bytes())
        .ok_or_else(|| format!("Unsupported Windows code page {cp}"))?;
    let (s, _, invalid) = enc.decode(data);
    if invalid {
        return Err("Invalid shortcut encoding".into());
    }
    let (roundtrip, _, invalid) = enc.encode(&s);
    if invalid || roundtrip.as_ref() != data {
        return Err("Shortcut encoding cannot be preserved".into());
    }
    Ok((s.into_owned(), Encoding::Ansi(enc)))
}

fn encode(s: &str, enc: Encoding) -> Result<Vec<u8>, String> {
    match enc {
        Encoding::Utf8(bom) => {
            let mut v = if bom { vec![0xef, 0xbb, 0xbf] } else { vec![] };
            v.extend_from_slice(s.as_bytes());
            Ok(v)
        }
        Encoding::Utf16(le) => {
            let mut v = if le {
                vec![0xff, 0xfe]
            } else {
                vec![0xfe, 0xff]
            };
            for c in s.encode_utf16() {
                v.extend_from_slice(&if le { c.to_le_bytes() } else { c.to_be_bytes() });
            }
            Ok(v)
        }
        Encoding::Ansi(enc) => {
            let (bytes, _, invalid) = enc.encode(s);
            if invalid {
                Err("URL cannot be represented in the shortcut's encoding".into())
            } else {
                Ok(bytes.into_owned())
            }
        }
    }
}

fn section_entry_range(s: &str, key: &str) -> Result<Option<(std::ops::Range<usize>, std::ops::Range<usize>)>, String> {
    entry_range_in(s, "InternetShortcut", key)
}

fn entry_range_in(s: &str, name: &str, key: &str) -> Result<Option<(std::ops::Range<usize>, std::ops::Range<usize>)>, String> {
    let mut section = false;
    let mut found = None;
    let mut offset = 0;
    for line in s.split_inclusive('\n') {
        let text = line.trim_end_matches(['\r', '\n']);
        let trimmed = text.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].eq_ignore_ascii_case(name);
        } else if section {
            if let Some(eq) = text.find('=') {
                if text[..eq].trim().eq_ignore_ascii_case(key) {
                    if found.is_some() {
                        return Err(format!("Shortcut contains multiple {key} entries"));
                    }
                    found = Some((offset..offset + line.len(), offset + eq + 1..offset + text.len()));
                }
            }
        }
        offset += line.len();
    }
    Ok(found)
}

fn url_range(s: &str) -> Result<std::ops::Range<usize>, String> {
    section_entry_range(s, "URL")?
        .map(|(_, value)| value)
        .ok_or_else(|| "Internet shortcut has no URL entry".into())
}

/// Windows keeps an address with letters outside the code page in two more sections: `[InternetShortcut.A]`, a copy of the line
/// under `[InternetShortcut]` (`?` for what the code page lacks), and `[InternetShortcut.W]`, the address in UTF-7. It reads the
/// last one only while the first two say the same. The values of the three lines then.
fn wide_url(s: &str) -> Option<[std::ops::Range<usize>; 3]> {
    let value = |name| Some(entry_range_in(s, name, "URL").ok()??.1);
    let main = value("InternetShortcut")?;
    let ansi = value("InternetShortcut.A")?;
    let wide = value("InternetShortcut.W")?;
    (s[main.clone()].trim() == s[ansi.clone()].trim()).then_some([main, ansi, wide])
}

/// The address Windows opens.
fn url_of(s: &str) -> Result<String, String> {
    match wide_url(s) {
        Some([_, _, wide]) => crate::encoding::decode(s[wide].trim().as_bytes(), CP_UTF7).ok_or_else(|| "Invalid UTF-7 shortcut".into()),
        None => Ok(s[url_range(s)?].to_owned()),
    }
}

fn utf7(s: &str) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.is_empty() {
        return String::new();
    }
    let n = unsafe { WideCharToMultiByte(CP_UTF7, 0, &units, None, PCSTR::null(), None) };
    let mut out = vec![0u8; n.max(0) as usize];
    unsafe { WideCharToMultiByte(CP_UTF7, 0, &units, Some(&mut out), PCSTR::null(), None) };
    String::from_utf8_lossy(&out).into_owned()
}

/// Writes `url` where Windows reads the address from. An address that stays the same leaves the lines as they are.
fn put_url(s: &mut String, url: &str, enc: Encoding) -> Result<(), String> {
    let Some(ranges) = wide_url(s) else {
        let range = url_range(s)?;
        s.replace_range(range, url);
        return Ok(());
    };
    if url_of(s)? == url {
        return Ok(());
    }
    let plain: String = match enc {
        Encoding::Ansi(enc) => url
            .chars()
            .map(|c| if enc.encode(c.encode_utf8(&mut [0; 4])).2 { "?".repeat(c.len_utf16()) } else { c.to_string() })
            .collect(),
        _ => url.to_owned(),
    };
    let mut edits: Vec<_> = ranges.into_iter().zip([plain.clone(), plain, utf7(url)]).collect();
    // from the end of the file, so that the ranges before an edit stay where they are
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    for (range, value) in edits {
        s.replace_range(range, &value);
    }
    Ok(())
}

fn read_icon(s: &str) -> Option<(String, i32)> {
    let (_, file_range) = section_entry_range(s, "IconFile").ok()??;
    let file = s[file_range].trim();
    if file.is_empty() {
        return None;
    }
    let index = section_entry_range(s, "IconIndex")
        .ok()
        .flatten()
        .and_then(|(_, r)| s[r].trim().parse::<i32>().ok())
        .unwrap_or(0);
    Some((file.to_owned(), index))
}

fn section_insert_point(s: &str) -> Result<(usize, &'static str), String> {
    let eol = if s.contains("\r\n") { "\r\n" } else { "\n" };
    let mut section = false;
    let mut end = None;
    let mut offset = 0;
    for line in s.split_inclusive('\n') {
        let text = line.trim_end_matches(['\r', '\n']);
        let trimmed = text.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if section {
                return Ok((end.unwrap_or(offset), eol));
            }
            section = trimmed[1..trimmed.len() - 1].eq_ignore_ascii_case("InternetShortcut");
            end = if section { Some(offset + line.len()) } else { None };
        } else if section && !trimmed.is_empty() {
            end = Some(offset + line.len());
        }
        offset += line.len();
    }
    if section {
        return Ok((end.unwrap_or(s.len()), eol));
    }
    Err("Internet shortcut has no [InternetShortcut] section".into())
}

fn set_key(s: &mut String, key: &str, value: Option<&str>) -> Result<(), String> {
    match (section_entry_range(s, key)?, value) {
        (Some((_, val_range)), Some(v)) => {
            s.replace_range(val_range, v);
        }
        (Some((line_range, _)), None) => {
            s.replace_range(line_range, "");
        }
        (None, Some(v)) => {
            let (at, eol) = section_insert_point(s)?;
            let prefix = if at > 0 && !s[..at].ends_with('\n') { eol } else { "" };
            s.insert_str(at, &format!("{prefix}{key}={v}{eol}"));
        }
        (None, None) => {}
    }
    Ok(())
}

fn replace_fields(
    data: &[u8],
    new_url: &str,
    new_icon: Option<(&str, i32)>,
) -> Result<Vec<u8>, String> {
    if new_url.contains(['\r', '\n', '\0']) {
        return Err("URL must be a single line".into());
    }
    if let Some((file, _)) = new_icon {
        if file.contains(['\r', '\n', '\0']) {
            return Err("Icon path must be a single line".into());
        }
    }
    let (mut s, enc) = decode(data)?;
    put_url(&mut s, new_url, enc)?;
    match new_icon {
        Some((file, index)) => {
            set_key(&mut s, "IconFile", Some(file))?;
            set_key(&mut s, "IconIndex", Some(&index.to_string()))?;
        }
        None => {
            set_key(&mut s, "IconFile", None)?;
            set_key(&mut s, "IconIndex", None)?;
        }
    }
    encode(&s, enc)
}

#[cfg(test)]
fn replace_url(data: &[u8], new_url: &str) -> Result<Vec<u8>, String> {
    if new_url.contains(['\r', '\n', '\0']) {
        return Err("URL must be a single line".into());
    }
    let (mut s, enc) = decode(data)?;
    put_url(&mut s, new_url, enc)?;
    encode(&s, enc)
}

pub fn read(path: &Path) -> Result<InternetShortcut, String> {
    let original = std::fs::read(path).map_err(|e| e.to_string())?;
    if original.len() > 1024 * 1024 {
        return Err("Internet shortcut is too large".into());
    }
    let (s, _) = decode(&original)?;
    let url = url_of(&s)?;
    let icon = read_icon(&s);
    Ok(InternetShortcut { original, url, icon })
}

pub fn save(
    path: &Path,
    shortcut: &InternetShortcut,
    url: &str,
    icon: Option<(&str, i32)>,
) -> Result<InternetShortcut, String> {
    crate::fileops::refuse_look_alike(path).map_err(|e| e.to_string())?;
    let icon_owned = icon.map(|(f, i)| (f.to_owned(), i));
    let bytes = if icon_owned == shortcut.icon {
        // Leave existing IconFile/IconIndex lines untouched when only the URL changed.
        if url.contains(['\r', '\n', '\0']) {
            return Err("URL must be a single line".into());
        }
        let (mut s, enc) = decode(&shortcut.original)?;
        put_url(&mut s, url, enc)?;
        encode(&s, enc)?
    } else {
        replace_fields(&shortcut.original, url, icon)?
    };
    if std::fs::read(path).map_err(|e| e.to_string())? != shortcut.original {
        return Err("Internet shortcut changed on disk; reopen Properties".into());
    }
    // The shell caches Internet shortcuts independently of file contents. Saving through
    // IUniformResourceLocator tells Windows to invalidate that cache; restore the exact edited
    // text afterwards because the shell may add or rewrite unrelated INI entries.
    crate::shell::ensure_com();
    unsafe {
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READWRITE,
        };
        use windows::Win32::UI::Shell::{CLSID_InternetShortcut, IUniformResourceLocatorW};
        use windows::core::{Interface, PCWSTR};
        let locator: IUniformResourceLocatorW =
            CoCreateInstance(&CLSID_InternetShortcut, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| e.to_string())?;
        let file: IPersistFile = locator.cast().map_err(|e| e.to_string())?;
        let name = crate::wide::wide(path);
        let value = crate::wide::wide(url);
        file.Load(PCWSTR(name.as_ptr()), STGM_READWRITE)
            .map_err(|e| e.to_string())?;
        locator
            .SetURL(PCWSTR(value.as_ptr()), 0)
            .map_err(|e| e.to_string())?;
        file.Save(PCWSTR(name.as_ptr()), true)
            .map_err(|e| e.to_string())?;
    }
    std::fs::write(path, &bytes).map_err(|e| {
        format!("Windows may already have saved the URL, but restoring the shortcut's other data failed: {e}. Reopen Properties and check the file.")
    })?;
    crate::shell::notify_updated(path);
    Ok(InternetShortcut {
        original: bytes,
        url: url.to_string(),
        icon: icon_owned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changes_only_the_internet_shortcut_url() {
        let source = b"[Other]\r\nURL=leave\r\n[InternetShortcut]\r\nIconFile=abc.ico\r\nURL=https://old.test\r\nIDList=123\r\n";
        let expected = b"[Other]\r\nURL=leave\r\n[InternetShortcut]\r\nIconFile=abc.ico\r\nURL=https://new.test\r\nIDList=123\r\n";
        assert_eq!(replace_url(source, "https://new.test").unwrap(), expected);
    }
    #[test]
    fn rejects_newline_injection() {
        assert!(
            replace_url(
                b"[InternetShortcut]\nURL=https://old\n",
                "https://new\nIconFile=bad"
            )
            .is_err()
        );
    }
    #[test]
    fn preserves_utf16_and_other_fields() {
        for little in [true, false] {
            let input = "[InternetShortcut]\r\nURL=https://old\r\nIconFile=іконка.ico\r\n";
            let output = "[InternetShortcut]\r\nURL=https://новий\r\nIconFile=іконка.ico\r\n";
            let source = encode(input, Encoding::Utf16(little)).unwrap();
            let expected = encode(output, Encoding::Utf16(little)).unwrap();
            assert_eq!(replace_url(&source, "https://новий").unwrap(), expected);
        }
    }
    #[test]
    fn refuses_duplicate_or_missing_url() {
        assert!(replace_url(b"[InternetShortcut]\nURL=one\nURL=two\n", "new").is_err());
        assert!(replace_url(b"[Other]\nURL=one\n", "new").is_err());
    }
    #[test]
    fn edits_a_real_file_and_refuses_external_changes() {
        let dir = std::env::temp_dir().join(format!(
            "rustyfiles-url-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("shortcut.url");
        std::fs::write(
            &file,
            b"[InternetShortcut]\r\nURL=https://old.test\r\nIconIndex=4\r\n",
        )
        .unwrap();
        let shortcut = read(&file).unwrap();
        let saved = save(&file, &shortcut, "https://new.test", None).unwrap();
        assert_eq!(read(&file).unwrap().url, "https://new.test");
        assert_eq!(
            std::fs::read(&file).unwrap(),
            b"[InternetShortcut]\r\nURL=https://new.test\r\nIconIndex=4\r\n"
        );
        std::fs::write(&file, b"changed externally").unwrap();
        assert!(save(&file, &saved, "https://third.test", None).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"changed externally");
        std::fs::remove_dir_all(dir).unwrap();
    }
    fn shell_url(path: &Path) -> String {
        use windows::Win32::System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
        };
        use windows::Win32::UI::Shell::{CLSID_InternetShortcut, IUniformResourceLocatorW};
        use windows::core::{Interface, PCWSTR};
        crate::shell::ensure_com();
        unsafe {
            let locator: IUniformResourceLocatorW =
                CoCreateInstance(&CLSID_InternetShortcut, None, CLSCTX_INPROC_SERVER).unwrap();
            let file: IPersistFile = locator.cast().unwrap();
            let name = crate::wide::wide(path);
            file.Load(PCWSTR(name.as_ptr()), STGM_READ).unwrap();
            let ptr = locator.GetURL().unwrap();
            let url = ptr.to_string().unwrap();
            CoTaskMemFree(Some(ptr.0.cast()));
            url
        }
    }
    #[test]
    fn windows_reloads_new_url_after_save() {
        let dir = std::env::temp_dir().join(format!(
            "rustyfiles-url-shell-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shortcut.url");
        let original = b"[InternetShortcut]\r\nURL=https://example.com/before\r\nIconFile=custom.ico\r\nCustomKey=keep\r\n";
        std::fs::write(&path, original).unwrap();
        assert_eq!(shell_url(&path), "https://example.com/before");
        let shortcut = read(&path).unwrap();
        let saved = save(&path, &shortcut, "https://example.com/after", shortcut.icon.as_ref().map(|(f, i)| (f.as_str(), *i))).unwrap();
        assert_eq!(shell_url(&path), "https://example.com/after");
        assert_eq!(std::fs::read(&path).unwrap(), b"[InternetShortcut]\r\nURL=https://example.com/after\r\nIconFile=custom.ico\r\nCustomKey=keep\r\n");
        save(&path, &saved, "https://example.com/again", saved.icon.as_ref().map(|(f, i)| (f.as_str(), *i))).unwrap();
        assert_eq!(shell_url(&path), "https://example.com/again");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shell_cache_reader_child() {
        let Some(dir) = std::env::var_os("RUSTYFILES_URL_TEST_READER") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let path = dir.join("cross-process.url");
        assert_eq!(shell_url(&path), "https://example.com/before");
        std::fs::write(dir.join("ready"), b"ready").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while !dir.join("go").exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(dir.join("go").exists(), "writer did not finish");
        assert_eq!(shell_url(&path), "https://example.com/after");
    }

    #[test]
    fn saving_refreshes_windows_reader_in_another_process() {
        let dir = std::env::temp_dir().join(format!(
            "rustyfiles-url-cross-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cross-process.url");
        let old =
            b"[InternetShortcut]\r\nURL=https://example.com/before\r\nIconFile=custom.ico\r\n";
        std::fs::write(&path, old).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "internet_shortcut::tests::shell_cache_reader_child",
                "--nocapture",
            ])
            .env("RUSTYFILES_URL_TEST_READER", &dir)
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !dir.join("ready").exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(dir.join("ready").exists(), "reader did not start");
        let shortcut = read(&path).unwrap();
        save(&path, &shortcut, "https://example.com/after", shortcut.icon.as_ref().map(|(f, i)| (f.as_str(), *i))).unwrap();
        std::fs::write(dir.join("go"), b"go").unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"[InternetShortcut]\r\nURL=https://example.com/after\r\nIconFile=custom.ico\r\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn shell_write(path: &Path, url: &str) {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
        use windows::Win32::UI::Shell::{CLSID_InternetShortcut, IUniformResourceLocatorW};
        use windows::core::{Interface, PCWSTR};
        crate::shell::ensure_com();
        unsafe {
            let locator: IUniformResourceLocatorW =
                CoCreateInstance(&CLSID_InternetShortcut, None, CLSCTX_INPROC_SERVER).unwrap();
            let file: IPersistFile = locator.cast().unwrap();
            let value = crate::wide::wide(url);
            locator.SetURL(PCWSTR(value.as_ptr()), 0).unwrap();
            let name = crate::wide::wide(path);
            file.Save(PCWSTR(name.as_ptr()), true).unwrap();
        }
    }

    /// Windows keeps an address with letters outside the PC's code page as `?????` under `[InternetShortcut]`, and the real one
    /// under `[InternetShortcut.W]`. Greek, Cyrillic and Han together: no one ANSI code page holds all three.
    #[test]
    fn reads_and_edits_the_address_windows_keeps_for_other_letters() {
        let dir = std::env::temp_dir().join(format!(
            "rustyfiles-url-wide-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shortcut.url");
        let url = "https://example.com/Σοφία-София-東京?q=a+b";
        shell_write(&path, url);
        let shortcut = read(&path).unwrap();
        assert_eq!(shortcut.url, url);
        // a new icon leaves the address as it was
        let saved = save(&path, &shortcut, &shortcut.url, Some(("custom.ico", 0))).unwrap();
        assert_eq!(shell_url(&path), url);
        assert_eq!(read(&path).unwrap().url, url);
        // an edit of the address is what Windows opens from then on
        for new in [format!("{url}#top"), "https://example.com/plain".to_string()] {
            let shortcut = read(&path).unwrap();
            save(&path, &shortcut, &new, saved.icon.as_ref().map(|(f, i)| (f.as_str(), *i))).unwrap();
            assert_eq!(shell_url(&path), new);
            assert_eq!(read(&path).unwrap().url, new);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Windows uses `[InternetShortcut.W]` only while `[InternetShortcut.A]` says what `[InternetShortcut]` says: an address
    /// another program changed under `[InternetShortcut]` alone is the one that counts.
    #[test]
    fn a_left_over_wide_address_is_not_read() {
        let dir = std::env::temp_dir().join(format!(
            "rustyfiles-url-stale-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shortcut.url");
        std::fs::write(
            &path,
            b"[InternetShortcut]\r\nURL=https://example.com/new\r\n[InternetShortcut.A]\r\nURL=https://example.com/caf\r\n[InternetShortcut.W]\r\nURL=https://example.com/caf+AOk-\r\n",
        )
        .unwrap();
        assert_eq!(shell_url(&path), "https://example.com/new");
        assert_eq!(read(&path).unwrap().url, "https://example.com/new");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saving_utf16_preserves_original_encoding_and_metadata() {
        let dir = std::env::temp_dir().join(format!(
            "rustyfiles-url-utf16-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shortcut.url");
        let original = encode(
            "[InternetShortcut]\r\nURL=https://example.com/before\r\nIconFile=іконка.ico\r\n",
            Encoding::Utf16(true),
        )
        .unwrap();
        let expected = encode(
            "[InternetShortcut]\r\nURL=https://example.com/after\r\nIconFile=іконка.ico\r\n",
            Encoding::Utf16(true),
        )
        .unwrap();
        std::fs::write(&path, &original).unwrap();
        assert_eq!(shell_url(&path), "https://example.com/before");
        let shortcut = read(&path).unwrap();
        save(&path, &shortcut, "https://example.com/after", shortcut.icon.as_ref().map(|(f, i)| (f.as_str(), *i))).unwrap();
        assert_eq!(shell_url(&path), "https://example.com/after");
        assert_eq!(std::fs::read(&path).unwrap(), expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_adds_updates_and_removes_url_icon() {
        let bare = b"[Other]\r\nIconFile=ignored.ico\r\n[InternetShortcut]\r\nURL=https://example.com\r\n";
        let added = replace_fields(bare, "https://example.com", Some((r"C:\icons\site.ico", 2))).unwrap();
        assert_eq!(
            added,
            b"[Other]\r\nIconFile=ignored.ico\r\n[InternetShortcut]\r\nURL=https://example.com\r\nIconFile=C:\\icons\\site.ico\r\nIconIndex=2\r\n"
        );
        let parsed = std::str::from_utf8(&added).unwrap();
        assert_eq!(read_icon(parsed), Some((r"C:\icons\site.ico".to_string(), 2)));

        let updated = replace_fields(&added, "https://example.com", Some((r"C:\Windows\System32\shell32.dll", 13))).unwrap();
        assert_eq!(
            updated,
            b"[Other]\r\nIconFile=ignored.ico\r\n[InternetShortcut]\r\nURL=https://example.com\r\nIconFile=C:\\Windows\\System32\\shell32.dll\r\nIconIndex=13\r\n"
        );

        let cleared = replace_fields(&updated, "https://example.com", None).unwrap();
        assert_eq!(cleared, bare);
        assert_eq!(read_icon(std::str::from_utf8(&cleared).unwrap()), None);
    }

    #[test]
    fn rejects_newline_injection_in_icon_path() {
        assert!(
            replace_fields(
                b"[InternetShortcut]\nURL=https://example.com\n",
                "https://example.com",
                Some(("a.ico\nURL=https://evil.test", 0)),
            )
            .is_err()
        );
    }

    #[test]
    fn edits_icon_while_preserving_other_sections_and_utf16() {
        let input = "[InternetShortcut]\r\nURL=https://example.com\r\nIDList=123\r\n[Other]\r\nKeep=yes\r\n";
        let source = encode(input, Encoding::Utf16(true)).unwrap();
        let expected = encode(
            "[InternetShortcut]\r\nURL=https://example.com\r\nIDList=123\r\nIconFile=іконка.ico\r\nIconIndex=0\r\n[Other]\r\nKeep=yes\r\n",
            Encoding::Utf16(true),
        )
        .unwrap();
        assert_eq!(replace_fields(&source, "https://example.com", Some(("іконка.ico", 0))).unwrap(), expected);
    }
}
