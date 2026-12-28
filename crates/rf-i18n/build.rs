//! Embeds the locale files (they stay in crates/rf-app/locales, where the translation scripts and contributors keep them).

fn main() {
    locales();
}

/// `locales/<code>.json` (UI translations, `{"<id>": "text"}`) embedded in one contiguous
/// blob (`LOCALE_DATA` + `LOCALE_OFFSETS`), kept separate from `LOCALE_CODES` so
/// scanning language codes at start-up never faults unused compressed locales into RAM.
///
/// The ids stand once, in front (`LOCALE_IDS` of them, 4 bytes each): they are hashes, which do not compress, and every language
/// carried its own copy of them (1.2 MB of the 3.8 MB of translations). Behind them each language is one deflated run of texts in
/// the order of the ids, `\0` between them and `\u{1}` for a text it does not have. The order is that of the files, where related
/// texts stand together: it packs better than the sorted one.
fn locales() {
    use std::collections::HashMap;
    use std::io::Write as _;

    // (read when the script runs, not baked in when it is built: in a build folder shared by several checkouts of the repository,
    // a script built in one checkout ran for another and read the first one's locales, or a deleted folder)
    let dir = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")).join("../rf-app/locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    // A folder that cannot be read fails the build instead of embedding no translations: a quiet empty list built a program that
    // fell back to Turkish in every language, and the locale tests failed only on the machines whose build had hit it (2026-12-23).
    let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("cannot read the locale folder {}: {e}", dir.display()));
    let mut found: Vec<(String, std::path::PathBuf)> = entries
        .map(|e| e.unwrap_or_else(|e| panic!("cannot read the locale folder {}: {e}", dir.display())).path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            let code = p.file_stem()?.to_str()?.to_string();
            (!code.starts_with('_')).then_some((code, p))
        })
        .collect();
    found.sort();
    assert!(found.len() > 10, "only {} locale files in {}: the translations would be missing from the program", found.len(), dir.display());
    // Each file is watched by itself: a folder is only seen as changed when a file is added or removed, not when one's text changes
    // (on Windows a folder's time stays put then), so an edited translation was not embedded until something else rebuilt this crate.
    for (_, path) in &found {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    // Store each locale deflated inside one contiguous `locales.bin`, separate from `LOCALE_CODES`.
    // Interleaving `("code", include_bytes!(...))` placed 5-byte codes between 80 KiB locale blobs, causing language lookup
    // to page in >1 MiB of unused locales on Linux; packed texts also remove startup JSON parsing and per-string leaks.
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut codes = String::from("const LOCALE_CODES: &[&str] = &[\n");
    let mut ids: Vec<u32> = Vec::new();
    let mut known = std::collections::HashSet::new();
    let mut tables: Vec<HashMap<u32, String>> = Vec::new();
    for (code, path) in &found {
        let json = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let texts = parse_locale_json(&json, path);
        for (id, val) in &texts {
            assert!(!val.contains(['\0', '\u{1}']), "{code}: {id:08x} holds a character the packing uses");
            if known.insert(*id) {
                ids.push(*id);
            }
        }
        tables.push(texts.into_iter().collect());
    }
    let mut blob: Vec<u8> = ids.iter().flat_map(|id| id.to_le_bytes()).collect();
    let mut offsets = vec![u32::try_from(blob.len()).expect("locales.bin fits u32")];
    for ((code, _), table) in found.iter().zip(&tables) {
        let mut raw = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            if i > 0 {
                raw.push(0);
            }
            raw.extend_from_slice(table.get(id).map_or("\u{1}", String::as_str).as_bytes());
        }
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&raw).expect("deflate a locale file");
        let packed = enc.finish().expect("deflate a locale file");
        blob.extend_from_slice(&packed);
        offsets.push(u32::try_from(blob.len()).expect("locales.bin fits u32"));
        codes += &format!("    {code:?},\n");
    }
    codes += "];\n";

    let data_path = out_dir.join("locales.bin");
    std::fs::write(&data_path, &blob).expect("write locales.bin");

    let mut out = codes;
    out += "const LOCALE_OFFSETS: &[u32] = &[";
    for (i, off) in offsets.iter().enumerate() {
        if i > 0 {
            out += ", ";
        }
        out += &off.to_string();
    }
    out += "];\n";
    out += &format!("const LOCALE_IDS: usize = {};\n", ids.len());
    out += &format!("static LOCALE_DATA: &[u8] = include_bytes!({:?});\n", data_path.display().to_string());
    let dest = out_dir.join("locales.rs");
    std::fs::write(dest, out).expect("write locales.rs");
}

/// Parses a flat `{"<hex-id>": "<text>", ...}` locale JSON file, in its order, without pulling serde_json into build-dependencies.
fn parse_locale_json(text: &str, path: &std::path::Path) -> Vec<(u32, String)> {
    let bytes = text.strip_prefix('\u{feff}').unwrap_or(text).as_bytes();
    let mut i = 0usize;
    let skip_ws = |i: &mut usize| {
        while *i < bytes.len() && matches!(bytes[*i], b' ' | b'\t' | b'\r' | b'\n') {
            *i += 1;
        }
    };
    let expect = |i: &mut usize, ch: u8| {
        skip_ws(i);
        assert!(*i < bytes.len() && bytes[*i] == ch, "{}: expected '{}' at byte {}", path.display(), ch as char, *i);
        *i += 1;
    };
    let mut map = Vec::new();
    expect(&mut i, b'{');
    skip_ws(&mut i);
    if i < bytes.len() && bytes[i] == b'}' {
        return map;
    }
    loop {
        skip_ws(&mut i);
        let key = parse_json_string(bytes, &mut i, path);
        expect(&mut i, b':');
        skip_ws(&mut i);
        let val = parse_json_string(bytes, &mut i, path);
        if let Ok(id) = u32::from_str_radix(&key, 16) {
            map.push((id, val));
        }
        skip_ws(&mut i);
        assert!(i < bytes.len(), "{}: unexpected end of file", path.display());
        match bytes[i] {
            b',' => i += 1,
            b'}' => {
                i += 1;
                break;
            }
            b => panic!("{}: unexpected byte '{}' at {}", path.display(), b as char, i),
        }
    }
    skip_ws(&mut i);
    assert_eq!(i, bytes.len(), "{}: trailing data after JSON object at byte {i}", path.display());
    map
}

fn parse_hex4(bytes: &[u8], i: &mut usize, path: &std::path::Path) -> u16 {
    assert!(*i + 4 <= bytes.len(), "{}: truncated \\u escape at byte {}", path.display(), *i);
    let s = std::str::from_utf8(&bytes[*i..*i + 4]).unwrap_or_else(|_| panic!("{}: invalid \\u escape at byte {}", path.display(), *i));
    let v = u16::from_str_radix(s, 16).unwrap_or_else(|_| panic!("{}: invalid hex {s:?} at byte {}", path.display(), *i));
    *i += 4;
    v
}

fn parse_json_string(bytes: &[u8], i: &mut usize, path: &std::path::Path) -> String {
    assert!(*i < bytes.len() && bytes[*i] == b'"', "{}: expected '\"' at byte {}", path.display(), *i);
    *i += 1;
    let mut out = Vec::new();
    while *i < bytes.len() {
        let start = *i;
        while *i < bytes.len() && bytes[*i] != b'"' && bytes[*i] != b'\\' {
            *i += 1;
        }
        out.extend_from_slice(&bytes[start..*i]);
        assert!(*i < bytes.len(), "{}: unterminated string", path.display());
        if bytes[*i] == b'"' {
            *i += 1;
            return String::from_utf8(out).unwrap_or_else(|e| panic!("{}: invalid UTF-8: {e}", path.display()));
        }
        *i += 1;
        assert!(*i < bytes.len(), "{}: truncated escape", path.display());
        let esc = bytes[*i];
        *i += 1;
        match esc {
            b'"' => out.push(b'"'),
            b'\\' => out.push(b'\\'),
            b'/' => out.push(b'/'),
            b'b' => out.push(0x08),
            b'f' => out.push(0x0C),
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'u' => {
                let code = parse_hex4(bytes, i, path);
                let ch = if (0xD800..=0xDBFF).contains(&code) {
                    assert!(*i + 2 <= bytes.len() && bytes[*i] == b'\\' && bytes[*i + 1] == b'u', "{}: lone high surrogate at byte {}", path.display(), *i);
                    *i += 2;
                    let low = parse_hex4(bytes, i, path);
                    assert!((0xDC00..=0xDFFF).contains(&low), "{}: invalid low surrogate {low:#x}", path.display());
                    let cp = 0x10000 + (((code as u32) - 0xD800) << 10) + ((low as u32) - 0xDC00);
                    char::from_u32(cp).expect("valid surrogate pair")
                } else {
                    char::from_u32(code as u32).unwrap_or_else(|| panic!("{}: invalid unicode scalar {code:#x}", path.display()))
                };
                let mut buf = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            }
            b => panic!("{}: unknown escape '\\{}' at byte {}", path.display(), b as char, *i),
        }
    }
    panic!("{}: unterminated string", path.display());
}
