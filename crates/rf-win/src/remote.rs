//! A server's items, FTP or SFTP alike: what the app does to them asks here, and the address says which one does it (issue 1379).

use std::path::{Path, PathBuf};

use crate::{ftp, sftp};

fn is_sftp(url: &str) -> bool {
    sftp::is_sftp(Path::new(url))
}

/// Deletes `url`: a file, or a folder with all it holds.
pub fn delete(url: &str, is_dir: bool) -> std::io::Result<()> {
    if is_sftp(url) { sftp::delete(url, is_dir) } else { ftp::delete(url, is_dir) }
}

/// Renames `url` to `new_name` in the same folder.
pub fn rename(url: &str, new_name: &str) -> std::io::Result<()> {
    if is_sftp(url) { sftp::rename(url, new_name) } else { ftp::rename(url, new_name) }
}

/// The items of the folder `url`.
pub fn list(url: &str) -> std::io::Result<Vec<rf_core::Entry>> {
    if is_sftp(url) { sftp::list(url) } else { ftp::list(url) }
}

/// Makes the folder `name` inside `dir_url`.
pub fn make_dir(dir_url: &str, name: &str) -> std::io::Result<()> {
    if is_sftp(dir_url) { sftp::make_dir(dir_url, name) } else { ftp::make_dir(dir_url, name) }
}

/// Makes an empty file `name` in `dir_url`. On SFTP only if the name is free (`AlreadyExists` otherwise); on FTP, which has no such
/// create, an empty file is uploaded over whatever is there, as before.
pub fn new_file(dir_url: &str, name: &str) -> std::io::Result<()> {
    if is_sftp(dir_url) {
        return sftp::new_file(dir_url, name);
    }
    // (it is made on this computer first: a name that is a path would be written, and deleted, somewhere else)
    if rf_core::rename::validate(name).is_err() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let tmp = std::env::temp_dir().join(format!("rustyfiles-new-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    let file = tmp.join(name);
    std::fs::write(&file, b"")?;
    let r = ftp::upload(&file, dir_url);
    let _ = std::fs::remove_file(&file);
    r
}

/// Downloads the file `url` to `dest`.
pub fn download(url: &str, dest: &Path) -> std::io::Result<()> {
    if is_sftp(url) { sftp::download(url, dest) } else { ftp::download(url, dest) }
}

/// Downloads `url` into `dest_dir` under its own name: a file, or a folder with all it holds. Returns what was made.
pub fn download_into(url: &str, is_dir: bool, dest_dir: &Path) -> std::io::Result<PathBuf> {
    if is_sftp(url) { sftp::download_into(url, is_dir, dest_dir) } else { ftp::download_into(url, is_dir, dest_dir) }
}

/// [`download_into`], saying which server paths inside the item did not come down. Only SFTP knows: on FTP the list is empty. Only
/// SFTP stops when `stop` says so (`Interrupted`); an FTP download runs to its end.
pub fn download_checked(url: &str, is_dir: bool, dest_dir: &Path, stop: &dyn Fn() -> bool) -> std::io::Result<sftp::Fetched> {
    if is_sftp(url) {
        sftp::download_checked(url, is_dir, dest_dir, stop)
    } else {
        ftp::download_into(url, is_dir, dest_dir).map(|path| sftp::Fetched { path, left_out: Vec::new() })
    }
}

/// Uploads a local file into the remote folder `dir_url`.
pub fn upload(local: &Path, dir_url: &str) -> std::io::Result<()> {
    if is_sftp(dir_url) { sftp::upload(local, dir_url) } else { ftp::upload(local, dir_url) }
}

/// Uploads a local file or folder, with all it holds, into the remote folder `dir_url`.
pub fn upload_tree(local: &Path, dir_url: &str) -> std::io::Result<()> {
    if is_sftp(dir_url) { sftp::upload_tree(local, dir_url) } else { ftp::upload_tree(local, dir_url) }
}

/// [`upload_tree`] under the name `name`, a plain name in `dir_url`: a copy kept beside an item of the same name there.
pub fn upload_tree_as(local: &Path, dir_url: &str, name: &str) -> std::io::Result<()> {
    if is_sftp(dir_url) { sftp::upload_tree_as(local, dir_url, name) } else { ftp::upload_tree_as(local, dir_url, name) }
}

/// Whether two names of one folder of the server are one item: on SFTP as they are written (a Unix server tells `a.txt` from
/// `A.txt`), on FTP whatever their case (Windows' and phones' FTP servers do not).
pub fn same_name(dir_url: &str, a: &str, b: &str) -> bool {
    if is_sftp(dir_url) { a == b } else { a.to_lowercase() == b.to_lowercase() }
}

/// The name a copy kept beside `name` gets in a folder where `taken` says which names are used: "name (2).ext", "name (3).ext"…,
/// as a copy on this PC names it. A folder's name keeps its dot.
pub fn kept_name(name: &str, is_dir: bool, taken: &dyn Fn(&str) -> bool) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !is_dir => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..).map(|n| format!("{stem} ({n}){ext}")).find(|c| !taken(c)).expect("a free name")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_copy_is_numbered_before_its_extension() {
        let none = |_: &str| false;
        assert_eq!(kept_name("a.txt", false, &none), "a (2).txt");
        assert_eq!(kept_name("archive.tar.gz", false, &none), "archive.tar (2).gz");
        assert_eq!(kept_name("v1.2", true, &none), "v1.2 (2)", "a folder keeps its dot");
        assert_eq!(kept_name(".bashrc", false, &none), ".bashrc (2)");
        let taken = |n: &str| n == "a (2).txt" || n == "a (3).txt";
        assert_eq!(kept_name("a.txt", false, &taken), "a (4).txt");
    }

    #[test]
    fn sftp_names_differ_by_case_and_ftp_names_do_not() {
        assert!(!same_name("sftp://me@h/d", "a.txt", "A.txt"));
        assert!(same_name("sftp://me@h/d", "a.txt", "a.txt"));
        assert!(same_name("ftp://h/d", "a.txt", "A.TXT"));
    }
}
