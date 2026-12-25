//! The Network entry: the Windows windows its right click menu starts, the FTP connections it lists, and the God Mode folder
//! the sidebar can put under it. The menu itself is `Workspace::network_menu_at`; what can be decided without a window is here.

use std::path::{Path, PathBuf};

/// Whether `loc` is Windows' Network folder (the sidebar's Network entry, and the crumb of a computer inside it).
pub fn is_network_root(loc: &rf_core::Location) -> bool {
    matches!(loc, rf_core::Location::Shell { parsing, .. } if parsing.trim_end_matches('\\').eq_ignore_ascii_case(rf_win::shellfolder::NETWORK))
}

/// `target` as an address the app's own FTP client opens (`ftp://host/dir`), when it is one: a network location made with Windows'
/// "Add a network location" wizard keeps the site as `ftp://…` (the shell may hand it back with backslashes). SFTP and FTPS count
/// too. Pure.
pub fn ftp_address(target: &Path) -> Option<PathBuf> {
    let s = target.to_string_lossy().replace('\\', "/");
    let (scheme, rest) = s.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "ftp" | "ftps" | "sftp") {
        return None;
    }
    let rest = rest.trim_start_matches('/');
    (!rest.is_empty()).then(|| PathBuf::from(format!("{scheme}://{rest}")))
}

/// The FTP connections the user has: the network locations that point at an FTP site, then the FTP folders pinned in the sidebar,
/// each once. (name to show, address to open). The name never carries a password. Pure.
pub fn ftp_connections(shortcuts: &[(String, PathBuf)], pins: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let mut add = |name: String, url: PathBuf| {
        if !out.iter().any(|(_, u)| u.to_string_lossy().eq_ignore_ascii_case(&url.to_string_lossy())) {
            out.push((name, url));
        }
    };
    for (name, target) in shortcuts {
        if let Some(url) = ftp_address(target) {
            add(name.clone(), url);
        }
    }
    for pin in pins {
        if let Some(url) = ftp_address(pin) {
            let shown = rf_core::history::redact_credentials(&url.to_string_lossy());
            add(shown, url);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ftp_location_is_told_from_a_folder() {
        assert_eq!(ftp_address(Path::new("ftp://host/pub")), Some(PathBuf::from("ftp://host/pub")));
        assert_eq!(ftp_address(Path::new(r"ftp:\\host\pub")), Some(PathBuf::from("ftp://host/pub")));
        assert_eq!(ftp_address(Path::new("FTPS://host")), Some(PathBuf::from("ftps://host")));
        assert_eq!(ftp_address(Path::new("sftp://u@host:22/home")), Some(PathBuf::from("sftp://u@host:22/home")));
        assert_eq!(ftp_address(Path::new(r"\\server\share")), None);
        assert_eq!(ftp_address(Path::new(r"C:\ftp")), None);
        assert_eq!(ftp_address(Path::new("https://host/x")), None);
        assert_eq!(ftp_address(Path::new("ftp://")), None);
    }

    #[test]
    fn connections_are_listed_once_and_without_a_password() {
        let shortcuts = vec![
            ("Site".to_string(), PathBuf::from("ftp://a.example/pub")),
            ("Share".to_string(), PathBuf::from(r"\\nas\share")),
        ];
        let pins = vec![PathBuf::from("ftp://a.example/PUB"), PathBuf::from("ftp://me:secret@b.example/x"), PathBuf::from(r"C:\Users")];
        let got = ftp_connections(&shortcuts, &pins);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].0, "Site");
        assert_eq!(got[1].0, "ftp://me@b.example/x");
        assert_eq!(got[1].1, PathBuf::from("ftp://me:secret@b.example/x"), "the address keeps what opens it");
        assert!(ftp_connections(&[], &[]).is_empty());
    }

    #[test]
    fn the_network_folder_is_told_by_its_parsing_name() {
        let net = |p: &str| rf_core::Location::Shell { parsing: p.into(), name: String::new() };
        assert!(is_network_root(&net(rf_win::shellfolder::NETWORK)));
        assert!(is_network_root(&net("::{f02c1a0d-be21-4350-88b0-7367fc96ef3c}")));
        assert!(!is_network_root(&net("::{ED7BA470-8E54-465E-825C-99712043E01C}")));
    }
}
