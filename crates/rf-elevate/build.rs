// The icon and the version resource of rustyfiles-elevated.exe (code signing checks it: every signed file names the product and its version).
fn main() {
    #[cfg(windows)]
    version_resource("rustyfiles helper for administrator jobs", "rustyfiles-elevated.exe");
}

/// The version resource (Properties > Details, and what code signing checks: every signed file names the product and its version).
/// Written into OUT_DIR with the crate's version, as rf-app does for rustyfiles.exe.
#[cfg(windows)]
fn version_resource(description: &str, file: &str) {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<u32> = ver.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let commas = format!("{},{},{},0", n.first().unwrap_or(&0), n.get(1).unwrap_or(&0), n.get(2).unwrap_or(&0));
    // the app's icon too: every exe of ours shows rustyfiles' logo (Task Manager, Properties, a UAC prompt), not Windows' blank one
    let icon = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../rf-app/assets/rustyfiles.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon = icon.display().to_string().replace('\\', "/");
    // the first line: rc.exe reads the file in the PC's own code page unless told it is UTF-8, and then does not find the icon under a
    // folder such as "Büro"
    let rc = format!(
        "#pragma code_page(65001)\n1 ICON \"{icon}\"\n1 VERSIONINFO\nFILEVERSION {commas}\nPRODUCTVERSION {commas}\nFILEOS 0x40004\nFILETYPE {kind}\nBEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n      VALUE \"CompanyName\", \"Gelen Medya\"\n      VALUE \"FileDescription\", \"{description}\"\n      VALUE \"ProductName\", \"rustyfiles\"\n      VALUE \"FileVersion\", \"{ver}\"\n      VALUE \"ProductVersion\", \"{ver}\"\n      VALUE \"OriginalFilename\", \"{file}\"\n      VALUE \"LegalCopyright\", \"MIT License\"\n    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x0409, 0x04B0\n  END\nEND\n",
        kind = if file.ends_with(".dll") { "0x2" } else { "0x1" },
    );
    let path = out.join("version.rc");
    std::fs::write(&path, rc).expect("write version.rc");
    // (the program only, not the library other crates link)
    embed_resource::compile_for(&path, ["rustyfiles-elevated"], embed_resource::NONE).manifest_optional().expect("embed the version resource");
}
