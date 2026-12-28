//! Editors that a `.desktop` file describes, for "Open in editor" (Settings > Developer tools): any program whose desktop file says it
//! is a text editor or an IDE that opens folders (`Categories` has `TextEditor` or `IDE`, `MimeType` has `inode/directory`) and does
//! not need a terminal. The editors known by name are looked for on the PATH by `platform::editors`; this finds the others.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Whether `p` is a file somebody may run.
fn runs(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The first of `names` that is a program in one of the absolute directories of `path` (an empty entry or `.` would mean the current
/// folder, where a downloaded folder could carry a program of that name).
fn find_in(path: &std::ffi::OsStr, names: &[&str]) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = std::env::split_paths(path).filter(|d| d.is_absolute()).collect();
    names.iter().find_map(|n| dirs.iter().map(|d| d.join(n)).find(|p| runs(p)))
}

/// The names of editors found in `.desktop` files, kept for the whole run: an editor's name is a `&'static str`, and the list is
/// looked for again now and then, so each name is made once.
fn name_kept(name: &str) -> &'static str {
    static KEPT: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut kept = KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(known) = kept.iter().find(|n| **n == name) {
        return known;
    }
    let made: &'static str = Box::leak(name.to_string().into_boxed_str());
    kept.push(made);
    made
}

/// The `applications` folders of the desktop, the user's first (Desktop Entry / Base Directory specifications).
fn application_dirs(data_home: Option<PathBuf>, data_dirs: Option<std::ffi::OsString>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = data_home.into_iter().collect();
    match data_dirs.filter(|d| !d.is_empty()) {
        Some(d) => dirs.extend(std::env::split_paths(&d)),
        None => dirs.extend(["/usr/local/share", "/usr/share"].map(PathBuf::from)),
    }
    dirs.into_iter().filter(|d| d.is_absolute()).map(|d| d.join("applications")).collect()
}

/// What an editor needs from its `.desktop` file.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    name: String,
    /// The program, from the first word of `Exec`.
    program: String,
}

/// The program of a `.desktop` file that is an editor which opens a folder, or `None` for anything else. Its `Exec` may hold only the
/// program, options (`--new-window`) and field codes (`%F`): a line such as `flatpak run org.example.Editor %F` or `env X=1 editor`
/// starts something else first, and the folder would go to that.
fn editor_entry(text: &str) -> Option<Entry> {
    let mut in_entry = false;
    let (mut name, mut exec, mut categories, mut mime) = (None, None, "", "");
    let (mut hidden, mut terminal, mut application) = (false, false, false);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_entry) else { continue };
        match key.trim() {
            "Name" => name = Some(value.trim()),
            "Exec" => exec = Some(value.trim()),
            "Categories" => categories = value,
            "MimeType" => mime = value,
            "Terminal" => terminal = value.trim() == "true",
            "NoDisplay" | "Hidden" => hidden |= value.trim() == "true",
            "Type" => application = value.trim() == "Application",
            _ => {}
        }
    }
    let has = |list: &str, wanted: &[&str]| list.split(';').any(|c| wanted.contains(&c.trim()));
    if !application || hidden || terminal || !has(categories, &["TextEditor", "IDE"]) || !has(mime, &["inode/directory"]) {
        return None;
    }
    let words = crate::openwith::split_exec(exec?);
    let (program, rest) = words.split_first()?;
    if !rest.iter().all(|w| w.starts_with('-') || w.starts_with('%')) || program.starts_with('%') {
        return None;
    }
    Some(Entry { name: name.filter(|n| !n.is_empty())?.to_string(), program: program.clone() })
}

/// The editors that the `.desktop` files in `dirs` describe: the program found as `Exec` names it (a full path, or a name on `path`).
fn desktop_editors_in(dirs: &[PathBuf], path: &std::ffi::OsStr) -> Vec<(&'static str, PathBuf)> {
    let mut found: Vec<(&'static str, PathBuf)> = Vec::new();
    // (the user's folder is first: a file of the same name in a later folder is hidden by it, as on the desktop)
    let mut seen_files = std::collections::HashSet::new();
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
        files.sort();
        for file in files {
            if !file.file_name().is_some_and(|n| seen_files.insert(n.to_os_string())) {
                continue;
            }
            let Some(entry) = std::fs::read_to_string(&file).ok().as_deref().and_then(editor_entry) else { continue };
            let exe = if Path::new(&entry.program).is_absolute() { Some(PathBuf::from(&entry.program)).filter(|p| runs(p)) } else { find_in(path, &[&entry.program]) };
            if let Some(exe) = exe {
                found.push((name_kept(&entry.name), exe));
            }
        }
    }
    found.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    found
}

/// The editors the desktop files of this computer describe, by name and program, in the order of their names. Blocking.
pub(crate) fn found(path: &std::ffi::OsStr) -> Vec<(&'static str, PathBuf)> {
    let home = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| dirs::home_dir().map(|h| h.join(".local/share")));
    desktop_editors_in(&application_dirs(home, std::env::var_os("XDG_DATA_DIRS")), path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-editor-entries-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn program(d: &Path, name: &str) -> PathBuf {
        let p = d.join(name);
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    fn path_of(dirs: &[&Path]) -> std::ffi::OsString {
        std::env::join_paths(dirs).unwrap()
    }

    const RSCODE: &str = "[Desktop Entry]\nName=RSCode\nExec=/usr/share/rscode/rscode %F\nType=Application\nCategories=TextEditor;Development;IDE;\nMimeType=inode/directory;application/x-rscode-workspace;\nActions=new-empty-window;\n\n[Desktop Action new-empty-window]\nName=New Empty Window\nExec=/usr/share/rscode/rscode --new-window %F\n";

    #[test]
    fn an_editor_that_opens_folders_is_read_from_its_desktop_file() {
        assert_eq!(editor_entry(RSCODE), Some(Entry { name: "RSCode".into(), program: "/usr/share/rscode/rscode".into() }));
        // (the action's own Exec and Name do not count: only the first group)
        let with_option = RSCODE.replace("rscode %F\nType", "rscode --new-window %F\nType");
        assert_eq!(editor_entry(&with_option).map(|e| e.program), Some("/usr/share/rscode/rscode".into()));
    }

    #[test]
    fn what_is_not_an_editor_for_folders_is_left_out() {
        let without = |from: &str, to: &str| RSCODE.replace(from, to);
        assert_eq!(editor_entry(&without("Categories=TextEditor;Development;IDE;", "Categories=FileManager;")), None, "a file manager");
        assert_eq!(editor_entry(&without("inode/directory;", "")), None, "an editor that cannot open a folder");
        assert_eq!(editor_entry(&without("Type=Application", "Type=Application\nTerminal=true")), None, "needs a terminal");
        assert_eq!(editor_entry(&without("Type=Application", "Type=Application\nNoDisplay=true")), None, "hidden");
        assert_eq!(editor_entry(&without("Exec=/usr/share/rscode/rscode %F", "Exec=flatpak run org.example.Editor %F")), None, "starts another program first");
        assert_eq!(editor_entry(&without("Exec=/usr/share/rscode/rscode %F", "Exec=env X=1 /usr/bin/editor %F")), None, "starts another program first");
    }

    #[test]
    fn an_editor_is_found_from_its_desktop_file() {
        let (apps, bin) = (dir("apps"), dir("bin"));
        let exe = program(&bin, "rscode");
        std::fs::write(apps.join("com.example.rscode.desktop"), RSCODE.replace("/usr/share/rscode/rscode", exe.to_str().unwrap())).unwrap();
        // the program by a name on the PATH, as a desktop file can give it
        let by_name = program(&bin, "zeta-edit");
        std::fs::write(apps.join("zeta.desktop"), RSCODE.replace("RSCode", "Zeta").replace("/usr/share/rscode/rscode", "zeta-edit")).unwrap();
        // a file of the same name in a later folder is hidden by the first
        let later = dir("later");
        std::fs::write(later.join("zeta.desktop"), RSCODE.replace("RSCode", "Other").replace("/usr/share/rscode/rscode", "zeta-edit")).unwrap();
        let found = desktop_editors_in(&[apps.clone(), later.clone()], &path_of(&[&bin]));
        assert_eq!(found, vec![("RSCode", exe), ("Zeta", by_name)]);
        for d in [apps, bin, later] {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn a_desktop_file_that_names_a_missing_program_is_no_editor() {
        let (apps, bin) = (dir("apps-missing"), dir("bin-missing"));
        std::fs::write(apps.join("gone.desktop"), RSCODE.replace("/usr/share/rscode/rscode", "/nonexistent/rscode")).unwrap();
        assert!(desktop_editors_in(&[apps.clone()], &path_of(&[&bin])).is_empty());
        let _ = std::fs::remove_dir_all(&apps);
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn the_applications_folders_follow_the_desktop_rules() {
        let dirs = application_dirs(Some(PathBuf::from("/home/u/.local/share")), None);
        assert_eq!(dirs, ["/home/u/.local/share/applications", "/usr/local/share/applications", "/usr/share/applications"].map(PathBuf::from));
        let dirs = application_dirs(None, Some("/opt/share:relative".into()));
        assert_eq!(dirs, [PathBuf::from("/opt/share/applications")], "a relative folder is not used");
    }
}
