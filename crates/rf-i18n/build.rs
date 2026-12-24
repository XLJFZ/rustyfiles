//! Embeds the locale files (they stay in crates/rf-app/locales, where the translation scripts and contributors keep them).

fn main() {
    locales();
}

/// `locales/<code>.json` (UI translations, `{"<id>": "text"}`) embedded as
/// `LOCALES: &[(code, json)]`, sorted by code. Files starting with "_" are not locales.
fn locales() {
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
    // A `static`, not a `const`: a const is written out again where it is used, and the release build came to hold every translation
    // twice (6.8 MB more in rustyfiles.exe and in directlook.exe, seen in 0.9.8 against 0.9.4, and a start some 14 ms longer: issue 289).
    // Each file is stored DEFLATED and opened when its language is first used: 13 MB of JSON took that much of the program, which is
    // read from the disk at every start (~2 ms a MB measured on 2026-12-20), and the download carried it for every language.
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut out = String::from("pub static LOCALES: &[(&str, &[u8])] = &[\n");
    for (code, path) in &found {
        use std::io::Write as _;
        let json = std::fs::read(path).expect("read a locale file");
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&json).expect("deflate a locale file");
        let packed = out_dir.join(format!("{code}.json.deflate"));
        std::fs::write(&packed, enc.finish().expect("deflate a locale file")).expect("write a locale file");
        out += &format!("    ({code:?}, include_bytes!({:?})),\n", packed.display().to_string());
    }
    out += "];\n";
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(dest, out).expect("write locales.rs");
}
