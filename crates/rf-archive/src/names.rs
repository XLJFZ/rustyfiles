//! ZIP entry names. Entries without the UTF-8 flag are in the creating PC's OEM code page:
//! Explorer's "Compressed (zipped) folder" on Turkish Windows writes CP857, so the `zip` crate's
//! CP437 fallback turns "Şirket" into "×irket". Decode like Explorer does instead.

use std::borrow::Cow;
use std::sync::OnceLock;

#[cfg(windows)]
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IDEFAULTCODEPAGE, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
#[cfg(windows)]
use windows::core::PCWSTR;

/// The user locale's traditional OEM code page (857 for tr-TR, 437 for en-US). Deliberately
/// not `GetOEMCP()`: with "Use Unicode UTF-8 for worldwide language support" enabled that is
/// 65001, but old archives were still written in the legacy page.
#[cfg(windows)]
pub fn legacy_oem_codepage() -> u32 {
    static CP: OnceLock<u32> = OnceLock::new();
    *CP.get_or_init(|| {
        let mut buf = [0u16; 8];
        let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IDEFAULTCODEPAGE, Some(&mut buf)) };
        let cp = if n > 1 { String::from_utf16_lossy(&buf[..n as usize - 1]).trim().parse().unwrap_or(437) } else { 437 };
        if cp == 0 || cp == 65001 { 437 } else { cp }
    })
}

#[cfg(windows)]
fn decode_codepage(raw: &[u8], cp: u32) -> Option<String> {
    let n = unsafe { MultiByteToWideChar(cp, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), raw, None) };
    if n <= 0 {
        return None;
    }
    let mut out = vec![0u16; n as usize];
    let n = unsafe { MultiByteToWideChar(cp, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), raw, Some(&mut out)) };
    (n > 0).then(|| String::from_utf16_lossy(&out[..n as usize]))
}

/// Off Windows there is no OEM code page setting; take the one Windows would use for the
/// user's language (LC_ALL / LC_CTYPE / LANG, then the macOS preferred languages), since the
/// archives in question were made on Windows PCs of that language.
#[cfg(not(windows))]
pub fn legacy_oem_codepage() -> u32 {
    static CP: OnceLock<u32> = OnceLock::new();
    *CP.get_or_init(|| {
        let lang = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
            .or_else(apple_language)
            .unwrap_or_default()
            .to_ascii_lowercase();
        oem_codepage_for_language(lang.get(..2).unwrap_or(""))
    })
}

#[cfg(not(windows))]
fn apple_language() -> Option<String> {
    // `defaults read -g AppleLanguages` prints `( "tr-TR", "en-US" )`
    let out = std::process::Command::new("/usr/bin/defaults").args(["read", "-g", "AppleLanguages"]).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    text.split('"').nth(1).map(str::to_string)
}

/// Windows' default OEM code page per language (LOCALE_IDEFAULTCODEPAGE).
#[cfg(not(windows))]
fn oem_codepage_for_language(lang: &str) -> u32 {
    match lang {
        "tr" => 857,
        "ru" | "uk" | "be" | "bg" | "sr" | "mk" | "kk" | "ky" | "tt" => 866,
        "el" => 737,
        "pl" | "cs" | "sk" | "hu" | "hr" | "sl" | "ro" | "bs" | "sq" => 852,
        "lt" | "lv" | "et" => 775,
        "he" => 862,
        "ar" | "fa" | "ur" => 720,
        "pt" => 850,
        "de" | "fr" | "es" | "it" | "nl" | "da" | "nb" | "nn" | "no" | "sv" | "fi" | "is" | "ca" | "eu" | "gl" => 850,
        "th" => 874,
        "ja" => 932,
        "zh" => 936,
        "ko" => 949,
        "vi" => 1258,
        _ => 437,
    }
}

#[cfg(not(windows))]
fn decode_codepage(raw: &[u8], cp: u32) -> Option<String> {
    let table = oem_cp::code_table::DECODING_TABLE_CP_MAP.get(&(cp as u16))?;
    Some(table.decode_string_lossy(raw))
}

/// Reads a name in a guessed code page; `None` when its bytes don't fit it.
pub type Decoder = Box<dyn Fn(&[u8]) -> Option<String> + Send + Sync>;

static GUESS: OnceLock<fn(&[&[u8]]) -> Option<Decoder>> = OnceLock::new();

/// Sets, once, what finds the code page of an archive's old names (rf-core's `legacynames::guess`, which this crate can't
/// reach). It gets all of them together and answers only when it is sure; without it the user's own region is taken.
pub fn set_name_guess(f: fn(&[&[u8]]) -> Option<Decoder>) {
    let _ = GUESS.set(f);
}

/// Names of this many bytes are enough to guess from.
const GUESS_BYTES: usize = 64 * 1024;

/// How one archive's names are read. WHY per archive (issue 5201): a name alone doesn't tell its code page, and a Chinese,
/// Japanese or Korean archive on a PC of another region was read in that region's page.
#[derive(Default)]
pub(crate) struct Names(Option<Decoder>);

impl Names {
    pub(crate) fn of(a: &rarchive::Archive) -> Names {
        Names::find(a.entries().iter().filter(|e| in_codepage(&e.raw_name, &e.name)).map(|e| e.raw_name.as_slice()))
    }

    pub(crate) fn of_zip<R: std::io::Read + std::io::Seek>(za: &mut zip::ZipArchive<R>) -> Names {
        let mut raw = Vec::new();
        for i in 0..za.len() {
            // an entry that can't be read is reported by the caller's own pass
            let Ok(f) = za.by_index_raw(i) else { continue };
            if f.name().is_ok_and(|n| in_codepage(f.name_raw(), &n)) {
                raw.push(f.name_raw().to_vec());
            }
        }
        Names::find(raw.iter().map(Vec::as_slice))
    }

    fn find<'a>(raw: impl Iterator<Item = &'a [u8]>) -> Names {
        // a Chinese, Japanese or Korean region stays the answer: the four are too alike to overrule it
        let Some(guess) = GUESS.get().filter(|_| !matches!(legacy_oem_codepage(), 932 | 936 | 949 | 950)) else {
            return Names::default();
        };
        let mut left = GUESS_BYTES;
        let sample: Vec<&[u8]> = raw
            .take_while(|n| {
                let more = left > 0;
                left = left.saturating_sub(n.len());
                more
            })
            .collect();
        Names(if sample.is_empty() { None } else { guess(&sample) })
    }

    /// The entry's name; `fallback` is the reader's own decoding.
    pub(crate) fn name<'a>(&self, raw: &[u8], fallback: Cow<'a, str>) -> Cow<'a, str> {
        match &self.0 {
            Some(d) if in_codepage(raw, &fallback) => match d(raw) {
                Some(s) => Cow::Owned(slashes(&s)),
                None => entry_name(raw, fallback),
            },
            _ => entry_name(raw, fallback),
        }
    }

    pub(crate) fn of_entry(&self, e: &rarchive::Entry) -> String {
        self.name(&e.raw_name, Cow::Borrowed(&e.name)).into_owned()
    }

    /// The entry's name is read in a guessed code page.
    pub(crate) fn guessed(&self, raw: &[u8], fallback: &str) -> bool {
        self.0.as_ref().is_some_and(|d| in_codepage(raw, fallback) && d(raw).is_some())
    }
}

/// The name is stored in some code page the archive doesn't name: not UTF-8, and not resolved by the reader.
fn in_codepage(raw: &[u8], fallback: &str) -> bool {
    if std::str::from_utf8(raw).is_ok() {
        return false;
    }
    // A resolved Unicode Path name is not the code page 437 reading of the header bytes and it
    // is the archive's own word for the entry, so keep it. The plain 437 reading means no
    // better name was stored and the header bytes still need the OEM page (#4346).
    // The reader drops a directory's trailing slash from the fallback while the header keeps
    // it (rarchive names a folder "Şirket", not "Şirket/"): compare without it, or every
    // legacy coded folder looks like a resolved Unicode Path name and stays CP437 mojibake.
    // It also turns every backslash into a slash, the second byte of a Shift JIS or Big5 letter
    // such as 表 or 功 included (PR 5974), so both are compared with slashes only.
    let plain = decode_codepage(raw, 437).map(|s| slashes(&s));
    plain.as_deref().map(|s| s.trim_end_matches('/')) == Some(slashes(fallback).trim_end_matches('/'))
}

/// A backslash in a decoded name separates folders, as a slash does.
fn slashes(name: &str) -> String {
    name.replace('\\', "/")
}

/// Best name for an entry: valid UTF-8 bytes are UTF-8 (flagged or not); a name the reader
/// already resolved from the Info-ZIP Unicode Path field stays as it is; anything else is the
/// legacy OEM code page; `fallback` (the reader's own decoding) if that fails too.
fn entry_name<'a>(raw: &[u8], fallback: Cow<'a, str>) -> Cow<'a, str> {
    if raw.is_ascii() {
        return fallback;
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        return Cow::Owned(s.to_string());
    }
    if !in_codepage(raw, &fallback) {
        return fallback;
    }
    match decode_codepage(raw, legacy_oem_codepage()) {
        Some(s) => Cow::Owned(slashes(&s)),
        None => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cp857_names() {
        // "Şirket ığüşöç" in CP857
        let raw = [0x9E, b'i', b'r', b'k', b'e', b't', b' ', 0x8D, 0xA7, 0x81, 0x9F, 0x94, 0x87];
        assert_eq!(decode_codepage(&raw, 857).as_deref(), Some("Şirket ığüşöç"));
        if legacy_oem_codepage() == 857 {
            // the fallback is the code page 437 reading of the same bytes
            assert_eq!(entry_name(&raw, Cow::Borrowed("₧irket ìºüƒöç")), "Şirket ığüşöç");
        }
        assert_eq!(entry_name("Şirket".as_bytes(), Cow::Borrowed("?")), "Şirket");
        assert_eq!(entry_name(b"plain.txt", Cow::Borrowed("plain.txt")), "plain.txt");
    }

    #[test]
    fn unicode_path_name_is_kept() {
        // Shift JIS header bytes for a Japanese folder name. The reader resolved the Unicode
        // Path field into the fallback and that name must not be decoded again as OEM bytes.
        let raw = [0x83, 0x65, 0x83, 0x58, 0x83, 0x67];
        assert_eq!(entry_name(&raw, Cow::Borrowed("テスト")), "テスト");
    }

    #[test]
    fn a_backslash_byte_is_a_letters_half_or_a_separator() {
        // 表.txt in Shift JIS (the second byte is a backslash); the reader has turned it into a slash
        assert!(in_codepage(b"\x95\x5C.txt", "ò/.txt"));
        assert!(in_codepage(b"\x95\x5C.txt", "ò\\.txt"));
        assert!(!in_codepage(b"\x95\x5C.txt", "表.txt"));
        // one that is still there after decoding does separate folders (dir\ş.txt in CP857)
        let names = Names(Some(Box::new(|n| decode_codepage(n, 857))));
        assert_eq!(names.name(b"dir\\\x9F.txt", Cow::Borrowed("dir/ƒ.txt")), "dir/ş.txt");
    }

    #[test]
    fn folder_entries_decode_like_files() {
        // "仪表电气部/" in GBK (CP936), without the UTF-8 flag. rarchive's fallback name drops the
        // trailing slash from a directory; the plain CP437 reading must still be recognized so the
        // folder is decoded in the OEM page like its files are.
        let raw = [0xD2, 0xC7, 0xB1, 0xED, 0xB5, 0xE7, 0xC6, 0xF8, 0xB2, 0xBF, b'/'];
        let fallback = Cow::Borrowed("╥╟▒φ╡τ╞°▓┐");
        if legacy_oem_codepage() == 936 {
            assert_eq!(entry_name(&raw, fallback), "仪表电气部/");
        }
        if legacy_oem_codepage() == 857 {
            // "Şirket/" in CP857 with the slash dropped from the reader's fallback
            let raw = [0x9E, b'i', b'r', b'k', b'e', b't', b'/'];
            let fallback = Cow::Borrowed("₧irket");
            assert_eq!(entry_name(&raw, fallback), "Şirket/");
        }
    }
}

#[cfg(test)]
mod live {
    /// `RF_ZIP857=<zip without UTF-8 flag, CP857 names>`: listing must show the Turkish names.
    #[test]
    fn lists_cp857_zip() {
        let Ok(p) = std::env::var("RF_ZIP857") else { return };
        let names: Vec<String> = crate::list(std::path::Path::new(&p)).unwrap().into_iter().map(|e| e.path).collect();
        eprintln!("{names:?}");
        assert!(names.iter().any(|n| n == "Şirket raporu.txt"), "{names:?}");
    }
}
