//! Settings › Advanced › Export settings, with the user's own themes in the file (issue 4434). The settings file names the theme in
//! use, but a theme is a folder of files beside it, so on another PC the imported settings named a theme that was not there.
//!
//! The file is a zip: `settings.toml`, the same text a plain export holds, and `themes/<name>/…`. It may come from someone else, so
//! what is unpacked is a theme as the Add-ons store takes one ([`crate::theme_bundle::unpack`]: known names, sizes and pictures only),
//! and a theme that is already on this PC is never written over.

use crate::theme_bundle::{check_png, member_limit, unpack, THEME_LIMIT, THEME_MEMBERS};
use anyhow::{Context as _, Result, ensure};
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const SETTINGS: &str = "settings.toml";
const THEMES: &str = "themes/";
const MAX_SETTINGS: u64 = 8 << 20;
const MAX_THEMES: usize = 128;

/// What an exported file holds: the text of its settings, and the themes this PC does not have yet.
pub struct Exported {
    pub settings: String,
    pub new_themes: Vec<String>,
}

/// Whether an export to `path` takes the themes along: the kind picked in the save dialog, by its extension.
pub fn is_bundle(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

/// A theme's name read from a file: one folder name, and not one of the hidden folders an unfinished install leaves.
fn theme_name(name: &str) -> bool {
    !name.starts_with('.') && rf_core::rename::validate(name).is_ok()
}

/// The name a theme's file gets in the zip. Names are matched whatever their letter case when a theme is loaded, and the list of what
/// a theme may hold is in small letters. None for a file no theme uses.
fn member_name(folder: &str, file: &str) -> Option<String> {
    let name = match folder {
        "" => ["theme.toml", "background.png", "preview.png", "LICENSE", "LICENSE.txt", "NOTICE.txt"].into_iter().find(|n| n.eq_ignore_ascii_case(file))?.to_string(),
        "icons" => format!("icons/{}", file.to_lowercase()),
        _ if file.eq_ignore_ascii_case("LICENSE.txt") => "fonts/LICENSE.txt".into(),
        _ => {
            let (stem, ext) = file.rsplit_once('.')?;
            format!("fonts/{stem}.{}", ext.to_ascii_lowercase())
        }
    };
    member_limit(&name).is_some().then_some(name)
}

/// The files of the theme folder `dir` as (path, name in the zip); what a theme cannot hold goes to `left_out`. A folder that cannot be
/// read is an error, not a theme without its icons.
fn theme_files(dir: &Path, theme: &str, left_out: &mut Vec<String>) -> Result<Vec<(PathBuf, String)>> {
    let mut files = Vec::new();
    for folder in ["", "icons", "fonts"] {
        let from = dir.join(folder);
        let mut entries: Vec<_> = match std::fs::read_dir(&from).and_then(|d| d.collect::<Result<Vec<_>, _>>()) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !folder.is_empty() => continue,
            r => r.with_context(|| from.display().to_string())?,
        };
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let file = e.file_name().to_string_lossy().into_owned();
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            // (Windows' own files are nobody's loss)
            if (folder.is_empty() && is_dir && (file.eq_ignore_ascii_case("icons") || file.eq_ignore_ascii_case("fonts")))
                || file.eq_ignore_ascii_case("desktop.ini")
                || file.eq_ignore_ascii_case("thumbs.db")
            {
                continue;
            }
            let name = member_name(folder, &file).filter(|_| e.file_type().is_ok_and(|t| t.is_file()));
            match name.filter(|n| files.len() < THEME_MEMBERS && files.iter().all(|(_, had): &(PathBuf, String)| had != n)) {
                Some(name) => files.push((e.path(), name)),
                None => left_out.push([theme, folder, &file].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\\")),
            }
        }
    }
    Ok(files)
}

/// Writes the settings and the themes `names` of the folder `root` to `dest`. Gives back the files that were left out because no
/// theme can hold them (the import would refuse them). `dest` is replaced only by a finished file.
pub fn write(dest: &Path, settings: &str, root: &Path, names: &[String]) -> Result<Vec<String>> {
    let mut part = dest.as_os_str().to_owned();
    part.push(format!(".{}.part", std::process::id()));
    let part = PathBuf::from(part);
    let mut left_out = Vec::new();
    // (what the import would refuse is no backup)
    ensure!(settings.len() as u64 <= MAX_SETTINGS, "{SETTINGS} is too large");
    // (made before anything can fail below: a file of that name that is not ours stays)
    let file = std::fs::File::create_new(&part).with_context(|| part.display().to_string())?;
    let result = (|| -> Result<()> {
        let mut zip = rf_archive::ZipWriter::new(file);
        let options = rf_archive::SimpleFileOptions::default();
        zip.start_file(SETTINGS, options)?;
        zip.write_all(settings.as_bytes())?;
        for (n, theme) in names.iter().enumerate() {
            if n >= MAX_THEMES || !theme_name(theme) {
                left_out.push(theme.clone());
                continue;
            }
            let mut left = THEME_LIMIT;
            for (path, name) in theme_files(&root.join(theme), theme, &mut left_out)? {
                let limit = member_limit(&name).unwrap_or(0).min(left);
                let mut bytes = Vec::new();
                std::fs::File::open(&path).and_then(|f| f.take(limit + 1).read_to_end(&mut bytes)).with_context(|| path.display().to_string())?;
                let size = bytes.len() as u64;
                if size > limit || (size == 0 && !name.contains("LICENSE") && name != "NOTICE.txt") || (name.ends_with(".png") && check_png(&path, &name).is_err()) {
                    left_out.push(format!("{theme}\\{}", name.replace('/', "\\")));
                    continue;
                }
                left -= size;
                zip.start_file(format!("{THEMES}{theme}/{name}"), options)?;
                zip.write_all(&bytes)?;
            }
        }
        zip.finish()?.sync_all()?;
        std::fs::rename(&part, dest)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result.map(|_| left_out)
}

/// Reads an exported file of either kind: the plain settings file, or the zip with the themes (told by its first bytes). `root` is
/// the themes folder of this PC. Blocking.
pub fn read(path: &Path, root: Option<&Path>) -> Result<Exported> {
    let mut head = Vec::new();
    std::fs::File::open(path)?.take(4).read_to_end(&mut head)?;
    if head != b"PK\x03\x04" {
        return Ok(Exported { settings: std::fs::read_to_string(path)?, new_themes: Vec::new() });
    }
    let mut zip = rf_archive::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path)?))?;
    ensure!(zip.len() <= MAX_THEMES * THEME_MEMBERS + 1, "too many entries");
    let mut settings = String::new();
    let entry = zip.by_name(SETTINGS)?;
    ensure!(entry.size() <= MAX_SETTINGS, "{SETTINGS} is too large");
    entry.take(MAX_SETTINGS).read_to_string(&mut settings)?;
    let mut seen = HashSet::new();
    let mut new_themes = Vec::new();
    for name in zip.file_names() {
        let name = name?;
        let Some((theme, _)) = name.strip_prefix(THEMES).and_then(|n| n.split_once('/')) else { continue };
        if theme_name(theme) && seen.insert(theme.to_lowercase()) && root.is_some_and(|r| !r.join(theme).exists()) {
            ensure!(new_themes.len() < MAX_THEMES, "too many themes");
            new_themes.push(theme.to_string());
        }
    }
    new_themes.sort_by_key(|n| n.to_lowercase());
    Ok(Exported { settings, new_themes })
}

/// Unpacks the themes `names` of the exported file `path` into the themes folder `root`, each one whole or not at all. Gives back
/// those that could not be. Blocking.
pub fn install_themes(path: &Path, root: &Path, names: &[String]) -> Vec<String> {
    let one = |name: &String| -> Result<()> {
        ensure!(theme_name(name), "no folder name");
        let target = root.join(name);
        ensure!(!target.try_exists()?, "theme folder already exists");
        std::fs::create_dir_all(root)?;
        let mut zip = rf_archive::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(path)?))?;
        let stage = root.join(format!(".{name}.{}.install", std::process::id()));
        std::fs::create_dir(&stage)?;
        let result = unpack(&mut zip, &format!("{THEMES}{name}/"), &stage, &|| false).and_then(|files| {
            ensure!(files > 0, "an empty theme");
            Ok(std::fs::rename(&stage, &target)?)
        });
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&stage);
        }
        result
    };
    names
        .iter()
        .filter(|n| match one(n) {
            Ok(()) => false,
            Err(e) => {
                log::warn!("import settings: the theme {n} could not be taken: {e:#}");
                true
            }
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-settings-bundle-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = rf_archive::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, bytes) in files {
            zip.start_file(*name, rf_archive::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn themes_travel_with_the_settings() {
        let d = folder("travel");
        let (from, to, file) = (d.join("from"), d.join("to"), d.join("out.zip"));
        fs::create_dir_all(from.join("Gün batımı/icons")).unwrap();
        fs::create_dir_all(from.join("Gün batımı/notes")).unwrap();
        fs::write(from.join("Gün batımı/theme.toml"), "[dark]\naccent = '#abcdef'").unwrap();
        fs::write(from.join("Gün batımı/icons/Folder.SVG"), "<svg/>").unwrap();
        fs::write(from.join("Gün batımı/readme.md"), "x").unwrap();
        // a theme of icons only has no theme.toml
        fs::create_dir_all(from.join("Icons only/icons")).unwrap();
        fs::write(from.join("Icons only/icons/pdf.svg"), "<svg/>").unwrap();
        let names = ["Gün batımı".to_string(), "Icons only".to_string()];

        fs::write(&file, "an older export").unwrap();
        assert_eq!(write(&file, "show_hidden = true\n", &from, &names).unwrap(), ["Gün batımı\\notes", "Gün batımı\\readme.md"]);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2, "nothing half written stays (the themes folder and the file)");

        let got = read(&file, Some(&to)).unwrap();
        assert_eq!(got.settings, "show_hidden = true\n");
        assert_eq!(got.new_themes, names);
        assert!(install_themes(&file, &to, &got.new_themes).is_empty());
        assert_eq!(fs::read_to_string(to.join("Gün batımı/theme.toml")).unwrap(), "[dark]\naccent = '#abcdef'");
        assert!(to.join("Gün batımı/icons/folder.svg").is_file() && to.join("Icons only/icons/pdf.svg").is_file());

        // a theme that is here already stays as it is
        fs::write(to.join("Gün batımı/theme.toml"), "mine").unwrap();
        assert!(read(&file, Some(&to)).unwrap().new_themes.is_empty());
        assert_eq!(install_themes(&file, &to, &names[..1]), names[..1]);
        assert_eq!(fs::read_to_string(to.join("Gün batımı/theme.toml")).unwrap(), "mine");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_backup_that_cannot_be_whole_leaves_the_one_before_it() {
        let d = folder("whole");
        let (from, file) = (d.join("from"), d.join("out.zip"));
        fs::create_dir_all(from.join("A")).unwrap();
        fs::write(from.join("A/theme.toml"), "[dark]").unwrap();
        fs::write(&file, "the good one").unwrap();
        // a file of someone else under the name the unfinished backup takes
        let part = d.join(format!("out.zip.{}.part", std::process::id()));
        fs::write(&part, "not ours").unwrap();
        assert!(write(&file, "", &from, &["A".into()]).is_err());
        assert_eq!(fs::read_to_string(&part).unwrap(), "not ours");
        fs::remove_file(&part).unwrap();
        // a theme whose icons cannot be listed (here: no folder), and one that is gone
        fs::write(from.join("A/icons"), "x").unwrap();
        assert!(write(&file, "", &from, &["A".into()]).is_err());
        assert!(write(&file, "", &from, &["B".into()]).is_err());
        assert!(crate::themes::read_list(&file).is_err());
        assert!(crate::themes::read_list(&d.join("none")).unwrap().is_empty());
        // more than an import takes
        assert!(write(&file, &" ".repeat(MAX_SETTINGS as usize + 1), &from, &[]).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "the good one");
        assert!(!part.exists());
        write(&file, &" ".repeat(MAX_SETTINGS as usize), &from, &[]).unwrap();
        assert_eq!(read(&file, None).unwrap().settings.len() as u64, MAX_SETTINGS);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_plain_settings_file_is_still_read() {
        let d = folder("plain");
        fs::write(d.join("s.toml"), "show_hidden = true\n").unwrap();
        let got = read(&d.join("s.toml"), Some(&d)).unwrap();
        assert!(got.settings == "show_hidden = true\n" && got.new_themes.is_empty());
        assert!(!is_bundle(Path::new("a.toml")) && !is_bundle(Path::new("a")) && is_bundle(Path::new("a.ZIP")));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_file_from_someone_else_writes_only_themes_and_only_in_the_themes_folder() {
        let d = folder("hostile");
        let (root, file) = (d.join("themes"), d.join("in.zip"));
        zip_of(
            &file,
            &[
                ("settings.toml", b"a = 1"),
                ("themes/../evil/theme.toml", b"x"),
                ("themes/C:/theme.toml", b"x"),
                ("themes/.hidden/theme.toml", b"x"),
                ("themes/Program/theme.toml", b"x"),
                ("themes/Program/run.exe", b"MZ"),
                ("themes/Climber/icons/../../../out.svg", b"x"),
                ("themes/Picture/icons/a.png", b"no picture"),
                ("themes/Good/theme.toml", b"[dark]"),
            ],
        );
        let names = read(&file, Some(&root)).unwrap().new_themes;
        assert_eq!(names, ["Climber", "Good", "Picture", "Program"]);
        assert_eq!(install_themes(&file, &root, &names), ["Climber", "Picture", "Program"]);
        let there: Vec<_> = fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(there, ["Good"], "the refused ones leave nothing behind");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
        assert_eq!(install_themes(&file, &root, &["../evil".into()]), ["../evil"]);
        zip_of(&file, &[("themes/Good/theme.toml", b"[dark]")]);
        assert!(read(&file, Some(&root)).is_err(), "a zip without settings is no export");
        fs::remove_dir_all(d).unwrap();
    }
}
