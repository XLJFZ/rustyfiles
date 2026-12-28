//! The address of a shell folder with no path on a disk (a phone, a router's storage, a library) as the address box shows it and
//! takes it back: the names File Explorer shows, `This PC\Phone\Internal storage\DCIM` (issue 5694: the box was empty there).
//!
//! Windows does not take such an address back itself (`SHParseDisplayName` finds nothing for `This PC\...`), so the folder is looked
//! for by its names, one level at a time, from the place the address begins at. A folder that has no such address shows its parsing
//! name (`::{...}`), which `parse_location` takes back.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rf_core::Location;
use rf_win::shellfolder::{self as sf, ShellChild};

/// The libraries' folder.
const LIBRARIES: &str = "::{031E4825-7B94-4DC3-B131-E946B44C8DD5}";

/// The places an address by names can begin at.
const ROOTS: [&str; 3] = [sf::THIS_PC, sf::NETWORK, LIBRARIES];

/// The address of the last of `places`, the folders from the outermost to the open one as (name, parsing name): their names, or the
/// open one's parsing name when they would not lead back to it (another place at the top, a name that is empty or holds a `\`). Pure.
pub(crate) fn address(places: &[(String, String)]) -> Option<String> {
    let (_, top) = places.first()?;
    let (_, open) = places.last()?;
    let leads_back = ROOTS.iter().any(|r| r.eq_ignore_ascii_case(top)) && places.iter().all(|(name, _)| !name.trim().is_empty() && !name.contains('\\'));
    if !leads_back {
        return Some(open.clone());
    }
    Some(places.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join("\\"))
}

/// Whether the typed path may be an address by names: one that begins with a name, not at a drive, a server or a protocol. (`\\nas`
/// alone and `sftp://host` are relative paths to Rust, so `is_relative` does not tell.)
pub(crate) fn may_be(typed: &Path) -> bool {
    let typed = typed.to_string_lossy();
    let first = typed.split(['\\', '/']).next().unwrap_or_default();
    cfg!(windows) && !first.is_empty() && !first.contains(':')
}

/// The open shell folder: the address the box shows for it, and where it is.
pub(crate) type Open = (String, Location);

/// The folder an address by names stands for; `None` when it begins at no place of [`ROOTS`] or a name in it is not found. Names
/// added to the address of the `open` folder are looked for in that one. Blocks (device I/O): call from a worker thread; `stop` ends
/// the look early.
pub(crate) fn find(text: &str, open: Option<&Open>, stop: &AtomicBool) -> Option<Location> {
    let names_of = |root: &str| {
        // (as Windows names it, and as rustyfiles does in its own language)
        let own = match root {
            sf::THIS_PC => Some(crate::t!("Bu bilgisayar").to_string()),
            sf::NETWORK => Some(crate::t!("Ağ").to_string()),
            _ => None,
        };
        sf::display_name(root).into_iter().chain(own).collect()
    };
    find_with(text, open, &names_of, &|parsing, name| child_folder(parsing, name, stop))
}

/// The folder called `name` in the shell folder `parsing`; the listing ends at it, or at `stop`.
fn child_folder(parsing: &str, name: &str, stop: &AtomicBool) -> Option<ShellChild> {
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let hit = RefCell::new(None);
    let _ = sf::list(parsing, &|| hit.borrow().is_some() || stop.load(Ordering::Relaxed), &mut |batch| {
        let mut hit = hit.borrow_mut();
        if hit.is_none() {
            *hit = batch.into_iter().find(|c| c.is_folder && same(&c.name, name));
        }
    });
    hit.into_inner()
}

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// [`find`] with the shell given: `names_of` a place of [`ROOTS`], and the `child` folder of a name in a folder.
fn find_with(text: &str, open: Option<&Open>, names_of: &dyn Fn(&str) -> Vec<String>, child: &dyn Fn(&str, &str) -> Option<ShellChild>) -> Option<Location> {
    let text = text.trim().trim_matches('"').trim_end_matches('\\');
    let below_open = open.and_then(|(shown, here)| Some((here.clone(), text.strip_prefix(shown.as_str())?.strip_prefix('\\')?)));
    let (mut at, rest) = match below_open {
        // (not from the top: of two phones of one model the first would be found)
        Some(below) => below,
        None => {
            let (first, rest) = text.split_once('\\').unwrap_or((text, ""));
            let root = ROOTS.into_iter().find(|r| !first.trim().is_empty() && names_of(r).iter().any(|n| same(n, first)))?;
            (Location::from_shell_name(root).unwrap_or_else(|| Location::Shell { parsing: root.to_string(), name: String::new() }), rest)
        }
    };
    let mut names = rest.split('\\').filter(|n| !n.is_empty());
    while let Some(name) = names.next() {
        let Location::Shell { parsing, .. } = &at else { return None };
        let found = child(parsing, name)?;
        // (a network computer has no `fs_path`, but its parsing name is one: `\\nas`, as `open_shell_entry` has it on a double-click)
        let server = found.parsing.starts_with(r"\\").then(|| PathBuf::from(&found.parsing));
        if let Some(dir) = found.fs_path.or(server) {
            // a drive or a server: from here on it is a path
            return Some(Location::Path(names.fold(dir, |dir: PathBuf, name| dir.join(name))));
        }
        at = Location::Shell { parsing: found.parsing, name: found.name };
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: &str = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_04e8";
    const SECOND_PHONE: &str = r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_04e8#2";

    fn folder(name: &str, parsing: &str, fs_path: Option<&str>) -> ShellChild {
        ShellChild { name: name.into(), parsing: parsing.into(), is_folder: true, fs_path: fs_path.map(PathBuf::from), size: None, modified_ms: None, created_ms: None }
    }

    /// A PC with a phone (whose folders' parsing names are not their names) and a drive.
    fn fake_child(parsing: &str, name: &str) -> Option<ShellChild> {
        let storage = format!(r"{PHONE}\SID-{{10001,,242114080768}}");
        let list = if parsing.eq_ignore_ascii_case(sf::THIS_PC) {
            vec![folder("Data (D:)", r"D:\", Some(r"D:\")), folder("Galaxy S21", PHONE, None)]
        } else if parsing == PHONE {
            vec![folder("Internal storage", &storage, None)]
        } else if parsing == storage {
            vec![folder("DCIM", &format!(r"{storage}\{{A1}}"), None)]
        } else if parsing == SECOND_PHONE {
            vec![folder("Internal storage", "second storage", None)]
        } else if parsing == sf::NETWORK {
            vec![folder("NAS", r"\\NAS", None)]
        } else {
            Vec::new()
        };
        list.into_iter().find(|c| same(&c.name, name))
    }

    fn look(text: &str) -> Option<Location> {
        look_from(text, None)
    }

    fn look_from(text: &str, open: Option<&Open>) -> Option<Location> {
        let names_of = |root: &str| match root {
            sf::THIS_PC => vec!["Dieser PC".to_string(), "This PC".to_string()],
            sf::NETWORK => vec!["Netzwerk".to_string()],
            _ => Vec::new(),
        };
        find_with(text, open, &names_of, &fake_child)
    }

    fn place(name: &str, parsing: &str) -> (String, String) {
        (name.into(), parsing.into())
    }

    /// Issue 5694: the address box of a phone's folder was empty.
    #[test]
    fn a_phones_folder_has_the_address_explorer_shows_and_it_leads_back() {
        let dcim = format!(r"{PHONE}\SID-{{10001,,242114080768}}\{{A1}}");
        let storage = format!(r"{PHONE}\SID-{{10001,,242114080768}}");
        let places = [place("This PC", sf::THIS_PC), place("Galaxy S21", PHONE), place("Internal storage", &storage), place("DCIM", &dcim)];
        let shown = address(&places).unwrap();
        assert_eq!(shown, r"This PC\Galaxy S21\Internal storage\DCIM");
        assert_eq!(look(&shown), Some(Location::Shell { parsing: dcim, name: "DCIM".into() }));
        // as Windows names This PC in another language, in other letters, quoted, with a separator at the end
        let phone = Some(Location::Shell { parsing: PHONE.into(), name: "Galaxy S21".into() });
        for text in [r"Dieser PC\Galaxy S21", r"this pc\galaxy s21\", "\"This PC\\Galaxy S21\"", r"  This PC\Galaxy S21  "] {
            assert_eq!(look(text), phone, "{text}");
        }
    }

    #[test]
    fn a_folder_whose_names_would_not_lead_back_shows_its_parsing_name() {
        let other = r"::{11111111-2222-3333-4444-555555555555}";
        assert_eq!(address(&[place("Some cloud", other), place("Photos", &format!(r"{other}\p1"))]).unwrap(), format!(r"{other}\p1"));
        assert_eq!(address(&[place("This PC", sf::THIS_PC), place(r"a\b", PHONE)]).as_deref(), Some(PHONE));
        assert_eq!(address(&[place("This PC", sf::THIS_PC), place(" ", PHONE)]).as_deref(), Some(PHONE));
        assert_eq!(address(&[]), None);
    }

    #[test]
    fn an_address_that_names_nothing_is_left_to_the_rest_of_the_field() {
        for text in ["", r"\", "cmd", r"docs\note.txt", r"This PC\No such phone", r"This PC\Galaxy S21\No such folder\DCIM", r"Netzwerk\PC2"] {
            assert_eq!(look(text), None, "{text}");
        }
        assert!(look("This PC").is_some_and(|l| l.is_this_pc()));
        assert_eq!(look("Netzwerk"), Some(Location::Shell { parsing: sf::NETWORK.into(), name: String::new() }));
        // a drive's name leads to its path
        #[cfg(windows)]
        assert_eq!(look(r"This PC\Data (D:)\Photos\2026"), Some(Location::Path(PathBuf::from(r"D:\Photos\2026"))));
        // so does a computer's, which is a server (its shares are not the shell's to list)
        assert_eq!(look(r"Netzwerk\NAS"), Some(Location::Path(PathBuf::from(r"\\NAS"))));
        #[cfg(windows)]
        assert_eq!(look(r"Netzwerk\nas\Photos"), Some(Location::Path(PathBuf::from(r"\\NAS\Photos"))));
    }

    /// Two phones of one model have the same names: what is added to the open one's address is looked for in that one.
    #[test]
    fn names_added_to_the_open_folders_address_go_on_from_there() {
        let open = (r"This PC\Galaxy S21".to_string(), Location::Shell { parsing: SECOND_PHONE.into(), name: "Galaxy S21".into() });
        let second = Some(Location::Shell { parsing: "second storage".into(), name: "Internal storage".into() });
        assert_eq!(look_from(r"This PC\Galaxy S21\Internal storage", Some(&open)), second);
        assert_eq!(look_from("\"This PC\\Galaxy S21\\Internal storage\\\"", Some(&open)), second);
        assert_eq!(look_from(r"This PC\Data (D:)", Some(&open)), Some(Location::Path(PathBuf::from(r"D:\"))));
        // (a longer name is another folder, not one inside)
        assert_eq!(look_from(r"This PC\Galaxy S21 Ultra\DCIM", Some(&open)), None);
    }

    /// A server and an FTP address are no names, though Rust calls their paths relative: they went nowhere in the dialogs.
    #[test]
    #[cfg(windows)]
    fn a_server_a_drive_or_a_protocol_is_no_address_by_names() {
        for text in [r"\\nas", r"\\nas\", r"\\nas\share", "//nas", "ftp://h/x", "sftp://h/x", "https://example.com", r"C:\Users", "C:", r"\Windows", ""] {
            assert!(!may_be(Path::new(text)), "{text}");
        }
        for text in ["This PC", r"This PC\Galaxy S21", r"Libraries\", "docs"] {
            assert!(may_be(Path::new(text)), "{text}");
        }
    }

    /// Once the wait for a slow device is over, the look does not go on through it.
    #[test]
    #[cfg(windows)]
    fn a_look_that_is_stopped_finds_nothing() {
        let name = sf::display_name(sf::THIS_PC).expect("This PC has a name");
        let drive = format!(r"{name}\{}", first_drive_name());
        assert!(matches!(find(&drive, None, &AtomicBool::new(false)), Some(Location::Path(_))));
        assert_eq!(find(&drive, None, &AtomicBool::new(true)), None);
    }

    #[cfg(windows)]
    fn first_drive_name() -> String {
        let mut all = Vec::new();
        let _ = sf::list(sf::THIS_PC, &|| false, &mut |b| all.extend(b));
        all.into_iter().find(|c| c.is_folder && c.fs_path.is_some()).expect("a drive in This PC").name
    }

    /// The same on the real shell: a library has no path either, and every Windows has some.
    #[test]
    #[cfg(windows)]
    fn a_librarys_address_leads_back_on_this_windows() {
        let mut libraries = Vec::new();
        let _ = sf::list(LIBRARIES, &|| false, &mut |b| libraries.extend(b));
        let (Some(root), Some(library)) = (sf::display_name(LIBRARIES), libraries.into_iter().find(|c| c.is_folder && c.fs_path.is_none())) else {
            eprintln!("no libraries on this Windows: nothing to try");
            return;
        };
        let shown = address(&[(root.clone(), LIBRARIES.into()), (library.name.clone(), library.parsing.clone())]).unwrap();
        assert_eq!(shown, format!(r"{root}\{}", library.name));
        assert_eq!(find(&shown, None, &AtomicBool::new(false)), Some(Location::Shell { parsing: library.parsing, name: library.name }));
    }
}
