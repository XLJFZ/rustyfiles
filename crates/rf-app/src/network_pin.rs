//! Pins of folders in network shares (issue 6358). A folder GVfs shows has a path that is gone with the session, and going to that path
//! connects nothing: such a pin keeps the folder's address (`smb://server/share/folder`) in the pins' own list, and opening it connects
//! the share first. Only Linux has such folders; elsewhere [`address`] is always `None` and a pin is the path it was.

use std::path::{Path, PathBuf};

use crate::settings::Settings;
use rf_core::history::Location;

/// The address of the network folder `p` is: a pin's own, or that of a folder in a connected share. From the text alone, no disk or
/// network. The settings are a file anyone can edit: what is no address of a folder is none here, and a password in one is dropped.
pub fn address(p: &Path) -> Option<String> {
    #[cfg(target_os = "linux")]
    return in_pin(p).or_else(|| rf_win::gvfs::address_of(p));
    #[cfg(not(target_os = "linux"))]
    {
        let _ = p;
        None
    }
}

/// The address `p` holds in place of a path. `Path::join` and the rest of a path's work keep it an address, but no disk call knows it.
#[cfg(target_os = "linux")]
pub fn in_pin(p: &Path) -> Option<String> {
    p.to_str().filter(|s| s.starts_with("smb://")).and_then(rf_win::gvfs::folder_address)
}

/// Whether Home's item `p` opens in rustyfiles: a pinned address is always a folder's; a path, in a connected share too, can be a file's.
pub fn opens_as_folder(p: &Path) -> bool {
    #[cfg(target_os = "linux")]
    if in_pin(p).is_some() {
        return true;
    }
    p.is_dir()
}

/// What a pin of `p` keeps: its address for a folder in a network share, else `p`.
fn kept(p: PathBuf) -> PathBuf {
    address(&p).map_or(p, PathBuf::from)
}

/// Whether two pins name the same folder.
pub fn same(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    #[cfg(target_os = "linux")]
    if let (Some(a), Some(b)) = (address(a), address(b)) {
        return rf_win::gvfs::same_address(&a, &b);
    }
    false
}

/// The pin of the folder `p` as the pins hold it: its name is kept under that spelling.
pub fn pin_of(pins: &[PathBuf], p: &Path) -> Option<PathBuf> {
    pins.iter().find(|pin| *pin == p).or_else(|| pins.iter().find(|pin| same(pin, p))).cloned()
}

/// Whether the pin `p` is the folder open at `cur`: a pinned address is, where its share is connected (one of `network`).
pub fn is_at(p: &Path, cur: &Location, network: &[(String, PathBuf)]) -> bool {
    #[cfg(target_os = "linux")]
    if let Some(address) = in_pin(p) {
        return connected(&address, network).is_some_and(|dir| cur.path() == Some(&dir));
    }
    let _ = network;
    cur.path().is_some_and(|c| c == p)
}

/// `dir` as a pin keeps it. A pin it has already under another spelling (the path an older version kept) becomes this one, in its place
/// and with the name it was given; two of them become one.
pub fn adopt(pins: &mut Vec<PathBuf>, names: &mut [(PathBuf, String)], dir: PathBuf) -> PathBuf {
    let dir = kept(dir);
    for p in pins.iter_mut().chain(names.iter_mut().map(|(p, _)| p)).filter(|p| same(p, &dir)) {
        p.clone_from(&dir);
    }
    let mut seen = false;
    pins.retain(|p| *p != dir || !std::mem::replace(&mut seen, true));
    dir
}

/// The addresses the pins, their names, the groups and the projects hold for `from`, a folder in a connected share that was renamed or
/// deleted there, each as it is written: an address typed by hand can differ in its capitals.
pub fn spellings(s: &Settings, from: &Path) -> Vec<PathBuf> {
    if address(from).is_none() {
        return Vec::new();
    }
    let groups = s.sidebar_groups.iter().chain(&s.projects_outside_groups).chain(s.projects.iter().flat_map(|p| &p.groups));
    let pins = s.pinned.iter().chain(&s.projects_outside_pinned).flatten();
    let all = pins.chain(s.pinned_names.iter().map(|(p, _)| p)).chain(s.projects.iter().flat_map(|p| &p.pinned)).chain(groups.flat_map(|g| &g.folders));
    let mut found: Vec<PathBuf> = Vec::new();
    for at in all.flat_map(|p| p.ancestors()).filter(|p| *p != from && same(p, from)) {
        if !found.iter().any(|f| f == at) {
            found.push(at.to_path_buf());
        }
    }
    found
}

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::fluent_menu::{Item, Menu, MenuIcon};
    use crate::folder_view::FolderEvent;
    use crate::t;
    use crate::workspace::Workspace;
    use gpui::{App, ClipboardItem, Context, Window};
    use rf_ui::IconName as L;
    use rf_win::gvfs;

    /// The connected place (one of `mounts`, the sidebar's network places) the folder at `address` is in.
    fn mount_of<'a>(address: &str, mounts: &'a [(String, PathBuf)]) -> Option<&'a Path> {
        let share = gvfs::share_address(address);
        mounts.iter().map(|(_, dir)| dir.as_path()).find(|dir| gvfs::address_of(dir).is_some_and(|a| gvfs::same_address(&a, &share)))
    }

    /// The path a pinned address has now; `None` while its share is not connected. No disk call: the folder can be gone from the share.
    pub fn connected(address: &str, mounts: &[(String, PathBuf)]) -> Option<PathBuf> {
        let mut dir = mount_of(address, mounts)?.to_path_buf();
        dir.extend(gvfs::address_folders(address).into_iter().skip(1));
        Some(dir)
    }

    impl Workspace {
        /// Opens `loc` when it is a pinned address, its share connected first; `event`: elsewhere than in the tab in front. False for
        /// every other place, which opens as it did.
        pub(crate) fn open_pinned_address(&mut self, loc: &Location, event: Option<fn(Location) -> FolderEvent>, window: &mut Window, cx: &mut Context<Self>) -> bool {
            let Some(address) = loc.path().and_then(in_pin) else { return false };
            let tab = self.active_tab();
            // (the password this tab's server accepted, as for a share opened from its list)
            let login = tab.read(cx).share_password(&address).map(|password| (String::new(), password));
            let open = event.map(|event| (tab.downgrade(), event));
            self.connect_network_place(address, login, open, window, cx);
            true
        }

        /// The menu of a pinned address: it has no path while it is not connected, so none of the rows that work on one.
        pub(crate) fn address_menu(&mut self, path: PathBuf, address: String, window: &mut Window, cx: &mut Context<Self>) {
            let me = cx.entity().downgrade();
            let loc = Location::Path(path.clone());
            let open = |event: Option<fn(Location) -> FolderEvent>| {
                let (me, loc) = (me.clone(), loc.clone());
                move |w: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |ws, cx| ws.open_pinned_address(&loc, event, w, cx));
                }
            };
            let with = |f: fn(&mut Workspace, PathBuf, &mut Window, &mut Context<Workspace>)| {
                let (me, path) = (me.clone(), path.clone());
                move |w: &mut Window, cx: &mut App| {
                    let _ = me.update(cx, |ws, cx| f(ws, path.clone(), w, cx));
                }
            };
            let mut items = vec![
                Item::action(t!("Aç"), MenuIcon::Lucide(L::SquareArrowOutUpRight), open(None)),
                Item::action(t!("Yeni sekmede aç"), MenuIcon::Lucide(L::SquarePlus), open(Some(FolderEvent::OpenInNewTab))),
                Item::action(t!("Yeni pencerede aç"), MenuIcon::Lucide(L::AppWindow), open(Some(FolderEvent::OpenInNewWindow))),
                Item::Separator,
            ];
            // (a group's row can hold an address that is no pin)
            if pin_of(&self.current_pins(cx), &path).is_some() {
                items.push(Item::action(t!("Kenar çubuğundan kaldır"), MenuIcon::Lucide(L::PinOff), with(|ws, p, _, cx| ws.set_pinned(p, false, cx))));
                items.push(Item::action(t!("Kenar çubuğundaki adı…"), MenuIcon::Lucide(L::PencilLine), with(|ws, p, w, cx| {
                    let p = pin_of(&ws.current_pins(cx), &p).unwrap_or(p);
                    let own = rf_core::history::pin_name(&p);
                    crate::workspace::name_pin(p, own, w, cx)
                })));
            } else {
                items.push(Item::action(t!("Kenar çubuğuna sabitle"), MenuIcon::Lucide(L::Pin), with(|ws, p, _, cx| ws.set_pinned(p, true, cx))));
            }
            items.extend(crate::sidebar_groups::menu_items(&path, cx));
            let shown = address.clone();
            items.push(Item::action(t!("Yolu kopyala"), MenuIcon::Lucide(L::ClipboardCopy), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(shown.clone()))));
            // (only what GVfs connected: KIOFuse cannot let go of one place)
            if let Some(dir) = mount_of(&address, &self.places.read(cx).network).filter(|d| gvfs::mount_label(d).is_some()).map(Path::to_path_buf) {
                items.push(Item::action(t!("Disconnect"), MenuIcon::Lucide(L::Eject), move |w, cx| {
                    let _ = me.update(cx, |ws, cx| ws.disconnect_network_place(dir.clone(), w, cx));
                }));
            }
            crate::fluent_menu::show_context(Menu { quick: Vec::new(), items }, window.mouse_position(), window, cx);
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    /// Where GVfs shows a folder of the share "docs" of the server "nas". `None` where there is no session (a build server): the test
    /// that asked has then run in a process of its own that has one, as the variable is not to be changed under the other tests.
    fn shown(folder: &str) -> Option<PathBuf> {
        let Some(run) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) else {
            let test = std::thread::current().name().expect("a test's thread has its name").to_string();
            let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &test]).env("XDG_RUNTIME_DIR", "/run/user/1000").output().unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && said.contains("1 passed"), "{said}");
            return None;
        };
        Some(Path::new(&run).join("gvfs/smb-share:server=nas,share=docs,user=ana").join(folder))
    }

    #[test]
    fn only_an_address_is_one() {
        assert_eq!(in_pin(Path::new("smb://ana:secret@nas/docs/a%20b")).as_deref(), Some("smb://ana@nas/docs/a%20b"), "never a password");
        for other in ["smb://nas/", "smb://nas/docs/../x", "sftp://nas/docs", "/home/ção", "smb:/nas/docs"] {
            assert_eq!(in_pin(Path::new(other)), None, "{other}");
        }
        assert!(!same(Path::new("smb://nas/docs/Plans"), Path::new("smb://bob@nas/docs/Plans")));
        assert!(!same(Path::new("/a/Plans"), Path::new("/a/plans")));
    }

    #[test]
    fn a_folder_of_a_share_is_pinned_by_its_address_once() {
        assert_eq!(adopt(&mut Vec::new(), &mut [], p("/home/ana/Plans")), p("/home/ana/Plans"));
        let Some(old) = shown("Relatórios #1") else { return };
        let mut pins = vec![p("/a"), old.clone(), p("/b"), p("smb://ana@nas/docs/Relat%C3%B3rios%20%231")];
        let mut names = [(old.clone(), "Reports".to_string())];
        let dir = adopt(&mut pins, &mut names, old);
        assert_eq!(dir, p("smb://ana@nas/docs/Relat%C3%B3rios%20%231"));
        assert_eq!(pins, [p("/a"), dir.clone(), p("/b")], "the pin an older version made is replaced where it is");
        assert_eq!(names, [(dir, "Reports".to_string())]);
    }

    /// A recent document in a connected share is a file: chosen with Open on Home it was gone to as a folder.
    #[test]
    fn only_a_pinned_address_is_a_folder_unseen() {
        assert!(opens_as_folder(Path::new("smb://ana@nas/docs/Plans")));
        assert!(opens_as_folder(&std::env::temp_dir()));
        let Some(file) = shown("plan.txt") else { return };
        assert!(address(&file).is_some() && !opens_as_folder(&file));
    }

    /// The name given from the share's row under Network goes to the pin, which holds the address.
    #[test]
    fn a_pin_is_found_by_the_path_of_its_folder() {
        let Some(docs) = shown("") else { return };
        let pins = [p("/a"), p("smb://ana@nas/Docs")];
        let pin = pin_of(&pins, &docs).unwrap();
        assert_eq!(pin, pins[1]);
        let shown_pin = crate::places::Pinned { title: "Docs".into(), path: pins[1].clone(), icon: rf_ui::IconName::Folder, shell_icon: None };
        assert_eq!(crate::places::pin_title(&shown_pin, &[(pin, "Office".to_string())]), "Office");
        assert_eq!(pin_of(&pins, Path::new("/b")), None);
    }

    #[test]
    fn a_connected_address_has_a_path() {
        let Some(docs) = shown("") else { return };
        let mounts = [("other".to_string(), p("/mnt/x")), ("docs".to_string(), docs)];
        assert_eq!(connected("smb://ana@nas/Docs/Relat%C3%B3rios/2026", &mounts), shown("Relatórios/2026"));
        assert_eq!(connected("smb://ana@nas/photos", &mounts), None);
        assert_eq!(connected("smb://ana@nas/docs", &mounts[..1]), None);
    }

    /// Renaming a folder in a connected share moves the pins of it and of what is inside.
    #[test]
    fn pins_by_address_follow_their_folder() {
        let Some(from) = shown("Work") else { return };
        let pins = vec![p("/a"), p("smb://ana@nas/docs/Work/x%20y"), p("smb://ana@nas/docs/Workshop")];
        let s = Settings { pinned: Some(pins.clone()), ..Default::default() };
        let found = spellings(&s, &from);
        assert_eq!(found, [p("smb://ana@nas/docs/Work")]);
        let moved = crate::places::pins_after(&pins, &found[0], Some(Path::new("smb://ana@nas/docs/Old%20work"))).unwrap();
        assert_eq!(moved, [p("/a"), p("smb://ana@nas/docs/Old%20work/x%20y"), pins[2].clone()]);
        let outside = Settings { projects_outside_pinned: Some(pins), ..Default::default() };
        assert_eq!(spellings(&outside, &from), found, "the pins kept aside while a project is open follow too");
        assert!(spellings(&s, Path::new("/a")).is_empty(), "a path is followed as a path");
    }
}
