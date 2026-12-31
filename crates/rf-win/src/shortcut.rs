//! `.lnk` shortcuts via IShellLinkW + IPersistFile. Blocking + COM: call off the UI thread.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkDataList, IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD;
use windows::core::{Interface, PCWSTR};

use crate::shell::ensure_com;
use crate::wide::{from_wide, long_path, wide};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShortcutInfo {
    /// Empty when the target is not a file-system path (e.g. a Control Panel item).
    pub target: PathBuf,
    pub args: String,
    pub working_dir: PathBuf,
    /// Icon file ("" = use the target's icon) and its resource index.
    pub icon: String,
    pub icon_index: i32,
}

/// Reads a `.lnk` file.
pub fn resolve(path: &Path) -> anyhow::Result<ShortcutInfo> {
    ensure_com();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        let w = long_path(path);
        file.Load(PCWSTR(w.as_ptr()), STGM_READ)?;

        let mut buf = vec![0u16; 32768];
        let mut fd = WIN32_FIND_DATAW::default();
        // SLGP_RAWPATH (0x4) keeps %env% variables unexpanded; we want the expanded one (flags 0).
        let _ = link.GetPath(&mut buf, &mut fd, 0);
        let target = from_wide(&buf);
        buf.fill(0);
        let _ = link.GetArguments(&mut buf);
        let args = from_wide(&buf);
        buf.fill(0);
        let _ = link.GetWorkingDirectory(&mut buf);
        let working_dir = from_wide(&buf);
        buf.fill(0);
        let mut icon_index = 0i32;
        let _ = link.GetIconLocation(&mut buf, &mut icon_index);
        let icon = from_wide(&buf);

        Ok(ShortcutInfo { target: target.into(), args, working_dir: working_dir.into(), icon, icon_index })
    }
}

/// The address a shortcut points at when it is an FTP site (`ftp://host/dir`). Such a shortcut names no path ([`resolve`] gives an
/// empty target): Windows' "Add a network location" keeps the site only as an item of the shell.
pub fn ftp_address(path: &Path) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{ILFree, SHGetNameFromIDList, SIGDN_DESKTOPABSOLUTEPARSING};
    ensure_com();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        let w = long_path(path);
        file.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
        let pidl = link.GetIDList().ok().filter(|p| !p.is_null())?;
        let name = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        ILFree(Some(pidl));
        name.map(PathBuf::from).filter(|p| crate::ftp::is_ftp(p))
    }
}

/// Saves the link of `file` as `path`. `IPersistFile::Save` cuts a path at 259 characters, writes the file under the cut name and
/// says it went well, given the `\\?\` form too: a shortcut past that is saved in the temporary folder and written from there.
fn save_as(file: &IPersistFile, path: &Path) -> anyhow::Result<()> {
    static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let long = path.as_os_str().encode_wide().count() > 259;
    let to = if long {
        let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("rustyfiles-link-{}-{run}.lnk", std::process::id()))
    } else {
        path.to_path_buf()
    };
    let w = wide(&to);
    // SAFETY: `w` ends in a zero
    unsafe { file.Save(PCWSTR(w.as_ptr()), true) }?;
    if long {
        let written = std::fs::read(&to).and_then(|bytes| std::fs::write(path, bytes));
        let _ = std::fs::remove_file(&to);
        // (as Save reports it: a folder only an administrator may write in is still asked about)
        written.map_err(windows::core::Error::from)?;
    }
    Ok(())
}

/// Creates (or overwrites) `link_path` (should end in `.lnk`) pointing at `target`.
/// The working directory defaults to the target's folder (or the target itself for folders).
pub fn create(link_path: &Path, target: &Path) -> anyhow::Result<()> {
    ensure_com();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let t = wide(target);
        link.SetPath(PCWSTR(t.as_ptr()))?;
        let dir = if target.is_dir() { Some(target) } else { target.parent() };
        if let Some(d) = dir.filter(|d| !d.as_os_str().is_empty()) {
            let dw = wide(d);
            let _ = link.SetWorkingDirectory(PCWSTR(dw.as_ptr()));
        }
        let file: IPersistFile = link.cast()?;
        save_as(&file, link_path)?;
    }
    Ok(())
}

/// Creates (or overwrites) `link_path` pointing at a shell item that has no file of its own, named by its parsing name: an app of "All
/// apps" (`shell:AppsFolder\<AppUserModelID>`, a packaged app such as Claude or Calculator). This is the shortcut Windows' own Start makes
/// when such an app is dragged onto the desktop: it holds the item's ID list, and opening it starts the app.
pub fn create_for_item(link_path: &Path, parsing_name: &str) -> anyhow::Result<()> {
    use windows::Win32::UI::Shell::{Common::ITEMIDLIST, ILFree, SHParseDisplayName};
    ensure_com();
    unsafe {
        let name = wide(Path::new(parsing_name));
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut pidl, 0, None)?;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let set = link.SetIDList(pidl);
        ILFree(Some(pidl));
        set?;
        let file: IPersistFile = link.cast()?;
        save_as(&file, link_path)?;
    }
    Ok(())
}

/// What the Shortcut tab shows and edits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    /// The target as stored (environment variables unexpanded, SLGP_RAWPATH); "" when the link points at a non-file-system item.
    pub target: String,
    pub args: String,
    pub working_dir: String,
    /// The link's comment (IShellLinkW::GetDescription).
    pub comment: String,
    /// SW_SHOWNORMAL (1), SW_SHOWMAXIMIZED (3) or SW_SHOWMINNOACTIVE (7).
    pub show: i32,
    /// IShellLinkW::GetHotkey: low byte virtual key, high byte HOTKEYF_* modifiers (0 = none).
    pub hotkey: u16,
    pub icon: String,
    pub icon_index: i32,
    /// "Run as administrator" (SLDF_RUNAS_USER in IShellLinkDataList flags).
    pub run_as_admin: bool,
}

/// SLDF_RUNAS_USER: the link asks to run elevated.
const SLDF_RUNAS_USER: u32 = 0x2000;
/// SLGP_RAWPATH: give the path with %env% variables unexpanded.
const SLGP_RAWPATH: u32 = 0x4;

fn load_link(path: &Path) -> anyhow::Result<(IShellLinkW, IPersistFile)> {
    ensure_com();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        let w = long_path(path);
        file.Load(PCWSTR(w.as_ptr()), STGM_READ)?;
        Ok((link, file))
    }
}

/// The target name and folder bit for an Open/Save filter. Use the attributes recorded in the link so that listing a
/// desktop full of shortcuts never has to visit their targets (which may be on disconnected drives).
pub fn filter_target(path: &Path) -> Option<(PathBuf, bool)> {
    let (link, _file) = load_link(path).ok()?;
    let mut buf = vec![0u16; 32768];
    let mut fd = WIN32_FIND_DATAW::default();
    if unsafe { link.GetPath(&mut buf, &mut fd, 0) }.is_ok() {
        let target = from_wide(&buf);
        if !target.is_empty() {
            return Some((target.into(), fd.dwFileAttributes & rf_core::entry::attrs::DIRECTORY != 0));
        }
    }
    // A shell folder such as This PC, a library or a phone can have only an ID list (PR 7663).
    // Ask about that item, without resolving the link or probing an ordinary file-system target.
    use windows::Win32::System::SystemServices::SFGAO_FOLDER;
    let attrs = unsafe { linked_item(&link)?.GetAttributes(SFGAO_FOLDER).ok()? };
    attrs.contains(SFGAO_FOLDER).then(|| (PathBuf::new(), true))
}

fn linked_item(link: &IShellLinkW) -> Option<windows::Win32::UI::Shell::IShellItem> {
    use windows::Win32::UI::Shell::{ILFree, SHCreateItemFromIDList};
    unsafe {
        let pidl = link.GetIDList().ok().filter(|p| !p.is_null())?;
        let item = SHCreateItemFromIDList(pidl);
        ILFree(Some(pidl));
        item.ok()
    }
}

/// Open a shortcut with no file-system path as a shell folder, only when the user opens the link.
/// Keep the target's ID list for devices whose parsing name alone cannot be opened again.
pub fn virtual_folder(path: &Path) -> Option<crate::shellfolder::Place> {
    let (link, _file) = load_link(path).ok()?;
    let place = crate::shellfolder::browsable_item(&linked_item(&link)?)?;
    place.fs_path.is_none().then_some(place)
}

/// The desktop-absolute parsing name of a `.lnk` target's ID list (for shell targets such as `::{2559A1F3-...}` that have no
/// file-system path), when readable.
pub(crate) fn target_parsing_name(path: &Path) -> Option<String> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetNameFromIDList, SIGDN_DESKTOPABSOLUTEPARSING};
    let (link, _file) = load_link(path).ok()?;
    unsafe {
        let pidl = link.GetIDList().ok()?;
        let name = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING);
        CoTaskMemFree(Some(pidl as *const _));
        let raw = name.ok()?;
        let s = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        s
    }
}

/// Reads everything the Shortcut tab shows from a `.lnk` file.
pub fn details(path: &Path) -> anyhow::Result<Details> {
    let (link, _file) = load_link(path)?;
    unsafe {
        let mut buf = vec![0u16; 32768];
        let mut fd = WIN32_FIND_DATAW::default();
        let _ = link.GetPath(&mut buf, &mut fd, SLGP_RAWPATH);
        let target = from_wide(&buf);
        buf.fill(0);
        let _ = link.GetArguments(&mut buf);
        let args = from_wide(&buf);
        buf.fill(0);
        let _ = link.GetWorkingDirectory(&mut buf);
        let working_dir = from_wide(&buf);
        buf.fill(0);
        let _ = link.GetDescription(&mut buf);
        let comment = from_wide(&buf);
        buf.fill(0);
        let mut icon_index = 0i32;
        let _ = link.GetIconLocation(&mut buf, &mut icon_index);
        let icon = from_wide(&buf);
        let show = link.GetShowCmd().map(|s| s.0).unwrap_or(1);
        let hotkey = link.GetHotkey().unwrap_or(0);
        let run_as_admin = link.cast::<IShellLinkDataList>().and_then(|dl| dl.GetFlags()).is_ok_and(|f| f & SLDF_RUNAS_USER != 0);
        Ok(Details { target, args, working_dir, comment, show, hotkey, icon, icon_index, run_as_admin })
    }
}

/// Writes the editable parts back into the existing .lnk (IPersistFile::Save over the same file).
/// The target is only replaced when it changed and is not empty, so links to non-file-system items
/// (whose target is an ID list) keep it.
pub fn save(path: &Path, d: &Details) -> anyhow::Result<()> {
    crate::fileops::refuse_look_alike(path)?;
    let (link, file) = load_link(path)?;
    unsafe {
        let mut buf = vec![0u16; 32768];
        let mut fd = WIN32_FIND_DATAW::default();
        let _ = link.GetPath(&mut buf, &mut fd, SLGP_RAWPATH);
        if !d.target.is_empty() && from_wide(&buf) != d.target {
            link.SetPath(PCWSTR(wide(&d.target).as_ptr()))?;
        }
        link.SetArguments(PCWSTR(wide(&d.args).as_ptr()))?;
        link.SetWorkingDirectory(PCWSTR(wide(&d.working_dir).as_ptr()))?;
        link.SetDescription(PCWSTR(wide(&d.comment).as_ptr()))?;
        link.SetShowCmd(SHOW_WINDOW_CMD(d.show))?;
        link.SetHotkey(d.hotkey)?;
        link.SetIconLocation(PCWSTR(wide(&d.icon).as_ptr()), d.icon_index)?;
        if let Ok(dl) = link.cast::<IShellLinkDataList>() {
            let flags = dl.GetFlags()?;
            let want = if d.run_as_admin { flags | SLDF_RUNAS_USER } else { flags & !SLDF_RUNAS_USER };
            if want != flags {
                dl.SetFlags(want)?;
            }
        }
        save_as(&file, path)?;
    }
    Ok(())
}

/// "Ctrl + Alt + K" text for a hotkey as IShellLinkW stores it (empty for 0). The rules and the text live in
/// `rf_core::hotkey`, where they are tested; this is the name the Properties window has always called.
pub fn hotkey_text(hotkey: u16) -> String {
    rf_core::hotkey::text(hotkey)
}

/// Makes the shortcuts (its path, what it opens) that [`create`] was refused for want of rights, in folders such as `C:\Program Files`
/// (issue 7547). They are written in a temporary folder and Windows' own copy brings them to their place, so it asks for
/// administrator rights, once for each folder. Returns those that are there now and the first error; a "No" from the user is none.
/// Blocks until the user has answered: worker thread only.
pub fn create_asking(refused: &[(PathBuf, PathBuf)]) -> (Vec<PathBuf>, Option<anyhow::Error>) {
    static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("rustyfiles-links-{}-{run}", std::process::id()));
    let mut failed = None;
    let mut made = Vec::new();
    for (n, (dir, links)) in by_folder(refused).into_iter().enumerate() {
        let from = base.join(n.to_string());
        let done = (|| -> anyhow::Result<()> {
            std::fs::create_dir_all(&from)?;
            let mut files = Vec::new();
            for (link, target) in &links {
                let file = from.join(link.file_name().unwrap_or_default());
                create(&file, target)?;
                files.push(file);
            }
            crate::fileops::copy_asking(&files, &dir)?;
            Ok(())
        })();
        if let Err(e) = done {
            failed.get_or_insert(e);
        }
        made.extend(links.into_iter().map(|(link, _)| link).filter(|l| l.exists()));
    }
    let _ = std::fs::remove_dir_all(&base);
    (made, failed)
}

/// Shortcuts grouped by the folder they belong in, in the order they came. Pure.
fn by_folder(links: &[(PathBuf, PathBuf)]) -> Vec<(PathBuf, Vec<(PathBuf, PathBuf)>)> {
    let mut out: Vec<(PathBuf, Vec<(PathBuf, PathBuf)>)> = Vec::new();
    for l in links {
        let Some(dir) = l.0.parent() else { continue };
        match out.iter_mut().find(|(d, _)| d == dir) {
            Some((_, v)) => v.push(l.clone()),
            None => out.push((dir.to_path_buf(), vec![l.clone()])),
        }
    }
    out
}

pub fn is_access_denied(err: &anyhow::Error) -> bool {
    err.downcast_ref::<windows::core::Error>()
        .is_some_and(|e| e.code() == windows::Win32::Foundation::E_ACCESSDENIED)
        || format!("{err:#}").contains("0x80070005")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_then_details() {
        let dir = std::env::temp_dir().join(format!("rf-lnk-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("hedef.txt");
        std::fs::write(&target, b"x").unwrap();
        let lnk = dir.join("hedef.lnk");
        create(&lnk, &target).unwrap();
        let mut d = details(&lnk).unwrap();
        assert!(d.target.ends_with("hedef.txt"), "{}", d.target);
        d.args = "--bayrak \"a b\"".into();
        d.comment = "deneme".into();
        d.show = 3;
        d.hotkey = 0x0200 | 0x0400 | b'K' as u16;
        d.run_as_admin = true;
        d.icon = r"C:\Windows\System32\shell32.dll".into();
        d.icon_index = 4;
        save(&lnk, &d).unwrap();
        let back = details(&lnk).unwrap();
        assert_eq!(back.args, d.args);
        assert_eq!(back.comment, "deneme");
        assert_eq!(back.show, 3);
        assert_eq!(back.hotkey, d.hotkey);
        assert!(back.run_as_admin);
        assert_eq!(back.icon.to_lowercase(), d.icon.to_lowercase());
        assert_eq!(back.icon_index, 4);
        assert_eq!(back.target, d.target);
        assert_eq!(hotkey_text(back.hotkey), "Ctrl + Alt + K");
        assert_eq!(hotkey_text(0), "");
        assert_eq!(hotkey_text(0x0100 | 0x70), "Shift + F1");
        d.run_as_admin = false;
        save(&lnk, &d).unwrap();
        assert!(!details(&lnk).unwrap().run_as_admin);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The Shortcut tab's hot key edit: a combination decided by the field's rules is stored by the existing save, comes back as the same
    /// text, and nothing else of the shortcut changes. Works on a link made in a temp folder.
    #[test]
    fn a_decided_hotkey_is_saved_and_nothing_else_changes() {
        use rf_core::hotkey::{Decision, Held, decide, text};
        let dir = std::env::temp_dir().join(format!("rf-lnk-hotkey-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("hedef.txt");
        std::fs::write(&target, b"x").unwrap();
        let lnk = dir.join("hedef.lnk");
        create(&lnk, &target).unwrap();
        // some other parts set first, so that "unchanged" means something
        let mut d0 = details(&lnk).unwrap();
        d0.args = "--a".into();
        d0.comment = "açıklama".into();
        d0.show = 7;
        d0.run_as_admin = false;
        save(&lnk, &d0).unwrap();
        let d0 = details(&lnk).unwrap();
        assert_eq!(d0.hotkey, 0);
        // the file as the existing save writes it with the hot key empty (the reference for the byte comparison below)
        save(&lnk, &d0).unwrap();
        let base = std::fs::read(&lnk).unwrap();
        // K alone is completed to Ctrl + Alt + K
        let Decision::Set(w) = decide(b'K', Held::default()) else { panic!("K alone must be taken") };
        let mut d1 = d0.clone();
        d1.hotkey = w;
        save(&lnk, &d1).unwrap();
        // Not only the fields of `Details`: every byte of the .lnk (ID list, link info, extra data, property store) is the same
        // except the two bytes of the header that hold the hot key (offset 64, HotKeyFlags of the shell link header).
        let with_key = std::fs::read(&lnk).unwrap();
        assert_eq!(base.len(), with_key.len(), "the file's size must not change");
        let differing: Vec<usize> = (0..base.len()).filter(|&i| base[i] != with_key[i]).collect();
        assert!(!differing.is_empty() && differing.iter().all(|&i| (64..66).contains(&i)), "bytes that differ: {differing:?}");
        assert_eq!(u16::from_le_bytes([with_key[64], with_key[65]]), w);
        let back = details(&lnk).unwrap();
        assert_eq!(text(back.hotkey), "Ctrl + Alt + K");
        assert_eq!(Details { hotkey: 0, ..back.clone() }, d0, "only the hot key may differ");
        // Backspace empties it again, again with nothing else touched
        assert_eq!(decide(0x08, Held::default()), Decision::Clear);
        let mut d2 = back.clone();
        d2.hotkey = 0;
        save(&lnk, &d2).unwrap();
        assert_eq!(details(&lnk).unwrap(), d0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn create_then_resolve() {
        let dir = std::env::temp_dir().join(format!("rf-lnk-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("hedef.txt");
        std::fs::write(&target, b"x").unwrap();
        let lnk = dir.join("hedef.lnk");
        create(&lnk, &target).unwrap();
        assert!(lnk.exists());
        let info = resolve(&lnk).unwrap();
        // compare real paths: the temp folder may come as a short 8.3 name (C:\Users\RUNNER~1)
        // while the shortcut resolves to the long one
        let same = |a: &std::path::Path, b: &std::path::Path| std::fs::canonicalize(a).unwrap() == std::fs::canonicalize(b).unwrap();
        assert!(same(&info.target, &target), "{:?} vs {:?}", info.target, target);
        assert!(info.args.is_empty());
        assert!(same(&info.working_dir, &dir), "{:?} vs {:?}", info.working_dir, dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// One question for each folder, and the shortcuts keep their order (issue 7547).
    #[test]
    fn refused_shortcuts_are_grouped_by_folder() {
        let l = |a: &str| (PathBuf::from(a), PathBuf::from(r"C:\x\t.exe"));
        let got = by_folder(&[l(r"C:\A\1.lnk"), l(r"C:\B\2.lnk"), l(r"C:\A\3.lnk")]);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], (PathBuf::from(r"C:\A"), vec![l(r"C:\A\1.lnk"), l(r"C:\A\3.lnk")]));
        assert_eq!(got[1].1, vec![l(r"C:\B\2.lnk")]);
    }

    #[test]
    fn access_denied_detection() {
        let e = anyhow::Error::new(windows::core::Error::from(windows::Win32::Foundation::E_ACCESSDENIED));
        assert!(is_access_denied(&e));
        let txt = anyhow::anyhow!("IPersistFile::Save failed (0x80070005)");
        assert!(is_access_denied(&txt));
        let other = anyhow::anyhow!("not found");
        assert!(!is_access_denied(&other));
    }

    /// Past 259 characters Save cut the path, wrote the file under the cut name and said it went well, and no shortcut there could
    /// be read.
    #[test]
    fn a_shortcut_in_a_folder_past_260_characters_is_made_there_and_read() {
        let base = std::env::temp_dir().join(format!("rf-lnk-long-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let folder = base.join("a".repeat(120));
        let deep = folder.join("b".repeat(120));
        std::fs::create_dir_all(&deep).unwrap();
        let target = base.join("hedef.txt");
        std::fs::write(&target, b"x").unwrap();
        // the longest name Save still writes as asked, and the first one it cut
        let of_length = |n: usize| folder.join(format!("{}.lnk", "c".repeat(n - folder.as_os_str().len() - 5)));
        let edge: Vec<bool> = [259, 260].map(of_length).iter().map(|l| create(l, &target).is_ok() && l.is_file()).collect();

        let lnk = deep.join("hedef.lnk");
        create(&lnk, &target).unwrap();
        let made = lnk.is_file();
        create_for_item(&deep.join("pc.lnk"), "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").unwrap();
        let item_made = deep.join("pc.lnk").is_file();
        let edited = details(&lnk).and_then(|mut d| {
            d.comment = "deneme".into();
            save(&lnk, &d)?;
            details(&lnk)
        });
        let read = resolve(&lnk);
        let filtered = filter_target(&lnk);
        // a write that is refused (here: a folder stands in the way) is still the refusal the administrator question is asked for
        std::fs::create_dir(deep.join("dolu.lnk")).unwrap();
        let refused = create(&deep.join("dolu.lnk"), &target).err().is_some_and(|e| is_access_denied(&e));
        let names: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.file_name().len()).collect();
        let _ = std::fs::remove_dir_all(&base);

        assert_eq!(edge, [true, true]);
        assert!(made && item_made, "made {made}, for an item {item_made}");
        assert_eq!(edited.unwrap().comment, "deneme");
        assert!(read.unwrap().target.ends_with("hedef.txt"));
        assert!(filtered.is_some());
        assert!(refused);
        // (the two of the edge and the deep folder: nothing under a cut name beside them)
        assert_eq!(names.len(), 3, "{names:?}");
    }
}
