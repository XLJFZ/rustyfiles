//! Handing a copy or a move to TeraCopy, when it is installed (issues 3930 and 615): the right-drag menu's "Copy here with TeraCopy".
//!
//! `TeraCopy.exe Copy|Move *"<list>" "<folder>"`, the call its own button for Total Commander makes. The list is a UTF-8
//! text with one full path per line, so 20,000 items fit where a command line would not. Tried with TeraCopy 4.0.5: names in any
//! script, a folder written with a `\` at its end, and paths longer than 260 characters all arrive.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::fileops::Transfer;
use crate::runcmd::{Found, Started};

/// TeraCopy's program, from the folder its installer writes down for the whole PC. The user's own part of the registry is not asked:
/// any program can write there, and rustyfiles may be running as administrator.
pub fn installed() -> Option<PathBuf> {
    let folder = windows_registry::LOCAL_MACHINE.open(r"SOFTWARE\Code Sector\TeraCopy").ok()?.get_string("Path").ok()?;
    program_in(&folder)
}

fn program_in(folder: &str) -> Option<PathBuf> {
    let exe = Path::new(folder.trim().trim_matches('"')).join("TeraCopy.exe");
    (exe.is_absolute() && exe.is_file()).then_some(exe)
}

/// Whether TeraCopy can be given these items for `dest`: all of them plain paths on a drive with a letter, and `dest` not one of
/// them nor inside one. By the names alone, so that a large selection does not hold the menu up. Pure.
pub fn takes(sources: &[PathBuf], dest: &Path) -> bool {
    let Some(to) = plain(dest) else { return false };
    let to = format!("{}\\", to.trim_end_matches('\\').to_lowercase());
    !sources.is_empty()
        && sources.iter().all(|s| {
            // (a whole drive has no name to arrive under)
            s.file_name().is_some() && plain(s).is_some_and(|s| !to.starts_with(&format!("{}\\", s.trim_end_matches('\\').to_lowercase())))
        })
}

/// `C:\folder\name` as text; `None` for a phone, a server, an item of the Recycle Bin, and a name that the list or the command line
/// would not carry as it is (one that ends in a space or a dot is read as another name).
fn plain(p: &Path) -> Option<&str> {
    let s = p.to_str()?;
    let b = s.as_bytes();
    let on_drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\";
    let odd = |c: char| c.is_control() || matches!(c, '"' | '/' | '*' | '?' | '<' | '>' | '|');
    (on_drive && !s.contains(odd) && !s[3..].split('\\').any(|n| n.ends_with([' ', '.'])) && !crate::recycle::in_bin(p)).then_some(s)
}

/// Starts TeraCopy on the items and returns: it goes on in its own window. The list is written to a new folder of its own in
/// `lists`, which the caller empties of old ones; it cannot go at once, TeraCopy reads it after it has started. Not for the
/// interface thread.
pub fn hand_over(exe: &Path, kind: Transfer, sources: &[PathBuf], dest: &Path, lists: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(takes(sources, dest), "not plain paths");
    let args = arguments(kind, &write_list(sources, lists)?, dest);
    // (as every program is started here: with the rights rustyfiles has)
    match crate::runcmd::start(&Found { exe: exe.to_path_buf(), args }, exe.parent().unwrap_or(dest)) {
        Started::Failed(why) => anyhow::bail!(why),
        Started::Yes | Started::Pending | Started::Declined => Ok(()),
    }
}

fn arguments(kind: Transfer, list: &Path, dest: &Path) -> String {
    let word = if kind == Transfer::Move { "Move" } else { "Copy" };
    format!("{word} *\"{}\" \"{}\"", list.display(), dest.display())
}

/// One full path per line, UTF-8 with its mark, as TeraCopy writes its own lists. The folder and the file are both made new under a
/// name nobody can guess, so that nothing put there before is written to.
fn write_list(sources: &[PathBuf], lists: &Path) -> std::io::Result<PathBuf> {
    use std::hash::{BuildHasher, Hasher};
    std::fs::create_dir_all(lists)?;
    // (each RandomState has keys of its own, drawn from the system's random source)
    let here = lists.join(format!("teracopy-{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish()));
    std::fs::create_dir(&here)?;
    let list = here.join("list.txt");
    let mut text = String::from("\u{feff}");
    for s in sources {
        text.push_str(&s.to_string_lossy());
        text.push_str("\r\n");
    }
    std::fs::File::create_new(&list)?.write_all(text.as_bytes())?;
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(p: &[&str]) -> Vec<PathBuf> {
        p.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn plain_items_on_a_drive_are_taken() {
        let to = Path::new(r"D:\Kopie żółte\日本");
        assert!(takes(&paths(&[r"C:\Ödev\şarkı 1.txt", r"C:\a.b\it's 100% & (x).txt"]), to));
        assert!(takes(&paths(&[r"C:\a\b.txt"]), Path::new(r"D:\")), "a drive's root");
        assert!(takes(&paths(&[r"C:\a\b.txt"]), Path::new(r"C:\a")), "a copy beside itself: TeraCopy gives it another name");
        let long = format!(r"C:\{}\x.txt", ["a".repeat(100), "b".repeat(100), "c".repeat(100)].join("\\"));
        assert!(takes(&paths(&[&long]), to));
    }

    #[test]
    fn anything_else_is_not() {
        let to = Path::new(r"D:\to");
        for bad in [
            "ftp://host/a.txt",
            "sftp://host/a.txt",
            r"\\server\share\a.txt",
            r"\\?\C:\a.txt",
            r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\phone\a.jpg",
            r"C:\$Recycle.Bin\S-1-5-21\$RABC.txt",
            r"C:\",
            r"a.txt",
            "C:\\a\nb.txt",
            "C:\\a\"b.txt",
            r"C:\a .\b.txt",
            r"C:\a.txt ",
        ] {
            assert!(!takes(&paths(&[r"C:\fine.txt", bad]), to), "{bad}");
        }
        assert!(!takes(&[], to));
        assert!(!takes(&paths(&[r"C:\a.txt"]), Path::new("ftp://host/to")));
        assert!(!takes(&paths(&[r"C:\a.txt"]), Path::new(r"\\server\share")));
    }

    #[test]
    fn a_folder_is_not_put_into_itself() {
        assert!(!takes(&paths(&[r"C:\a"]), Path::new(r"C:\a")));
        assert!(!takes(&paths(&[r"C:\a"]), Path::new(r"c:\A\b")), "Windows does not tell capitals apart");
        assert!(takes(&paths(&[r"C:\a"]), Path::new(r"C:\ab")));
    }

    #[test]
    fn the_command_line_names_the_list_and_the_folder() {
        let (list, to) = (Path::new(r"C:\Temp x\list.txt"), Path::new(r"D:\a b\ş"));
        assert_eq!(arguments(Transfer::Copy, list, to), r#"Copy *"C:\Temp x\list.txt" "D:\a b\ş""#);
        assert_eq!(arguments(Transfer::Move, list, Path::new(r"D:\")), r#"Move *"C:\Temp x\list.txt" "D:\""#);
    }

    #[test]
    fn every_list_is_a_new_file_with_one_path_per_line() {
        let dir = std::env::temp_dir().join(format!("rf-teracopy-{}", std::process::id()));
        let items = paths(&[r"C:\zażółć\şğı.txt", r"C:\日本 語.txt"]);
        let (a, b) = (write_list(&items, &dir).unwrap(), write_list(&items, &dir).unwrap());
        assert_ne!(a, b);
        assert_eq!(std::fs::read(&a).unwrap(), "\u{feff}C:\\zażółć\\şğı.txt\r\nC:\\日本 語.txt\r\n".as_bytes());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_program_has_to_be_there() {
        let dir = std::env::temp_dir().join(format!("rf-teracopy-exe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let folder = format!("{}\\", dir.display());
        assert_eq!(program_in(&folder), None);
        std::fs::write(dir.join("TeraCopy.exe"), b"not a program").unwrap();
        assert_eq!(program_in(&folder), Some(dir.join("TeraCopy.exe")));
        assert_eq!(program_in(""), None, "never looked for in the current folder");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
