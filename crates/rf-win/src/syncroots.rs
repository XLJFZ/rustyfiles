//! The cloud folders Windows knows about: every sync root a Cloud Files provider registered (OneDrive, Proton Drive, pCloud,
//! Nextcloud, Box, MEGA, ...), as Explorer lists them in its navigation pane.
//!
//! WHY (issue 141: "The "Cloud and Linux" sidebar section only shows a fixed set of providers ... Other sync clients that use the
//! Windows Cloud Files API, such as Proton Drive, never appear there"). A provider registers each root with
//! `StorageProviderSyncRootManager.Register`, which Windows keeps under
//! `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager\<id>`: the id is "provider!user SID!account", the key
//! has the display name (`DisplayNameResource`, plain text or an indirect "@file,-id" string), and its `UserSyncRoots` subkey has
//! one value per user, named by the user's SID, whose data is the root's path. Only this account's roots are listed. Reading the
//! registry needs no package identity and no WinRT.

use std::path::PathBuf;

const KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager";

/// One registered sync root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncRoot {
    /// What Explorer calls it ("Proton Drive - name@example.com", "OneDrive - Personal").
    pub name: String,
    pub path: PathBuf,
    /// The provider's part of the id ("ProtonDrive", "OneDrive").
    pub provider: String,
    /// The CLSID of the root's registered navigation-pane item (a root's `NamespaceCLSID`, a pinned folder's own class).
    pub namespace: Option<String>,
}

impl SyncRoot {
    /// The shell's name of the root's navigation-pane item ("::{CLSID}"), whose picture Explorer shows for it.
    pub fn shell_item(&self) -> Option<String> {
        self.namespace.as_ref().map(|c| format!("::{c}"))
    }
}

/// The pinned folders that are not the navigation-pane item of one of `roots` (Proton Drive pins its account folder as its root's
/// item, and Explorer shows the two as one).
pub fn without_root_items(pinned: Vec<SyncRoot>, roots: &[SyncRoot]) -> Vec<SyncRoot> {
    let is_root_item = |p: &SyncRoot| {
        p.namespace.as_deref().is_some_and(|c| roots.iter().any(|r| r.namespace.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(c))))
    };
    pinned.into_iter().filter(|p| !is_root_item(p)).collect()
}

/// The parts of a sync root id: (provider, user SID, account). An id without them gives the whole id as the provider.
pub fn id_parts(id: &str) -> (&str, &str, &str) {
    let mut it = id.splitn(3, '!');
    let provider = it.next().unwrap_or(id);
    (provider, it.next().unwrap_or(""), it.next().unwrap_or(""))
}

/// The name shown for a root: its display name when it has one, else the provider (and the account, when there is one).
pub fn shown_name(display: Option<&str>, id: &str) -> String {
    if let Some(d) = display.map(str::trim).filter(|d| !d.is_empty()) {
        return d.to_string();
    }
    match id_parts(id) {
        (p, _, "") => p.to_string(),
        (p, _, account) => format!("{p} - {account}"),
    }
}

fn resolve_resource(reference: &str) -> Option<String> {
    use windows::Win32::UI::Shell::SHLoadIndirectString;
    use windows::core::PCWSTR;
    let from = crate::wide::wide(reference);
    let mut buf = [0u16; 260];
    unsafe { SHLoadIndirectString(PCWSTR(from.as_ptr()), &mut buf, None).ok()? };
    Some(crate::wide::from_wide(&buf)).filter(|s| !s.is_empty())
}

/// This account's sync roots that exist on the disk, in the registry's order.
pub fn list() -> Vec<SyncRoot> {
    let Some(sid) = crate::dock::startuser::current_sid() else { return Vec::new() };
    let Ok(root) = windows_registry::LOCAL_MACHINE.open(KEY) else { return Vec::new() };
    let Ok(ids) = root.keys() else { return Vec::new() };
    let classes = windows_registry::CLASSES_ROOT.open("CLSID").ok();
    let mut out: Vec<SyncRoot> = Vec::new();
    for id in ids {
        let Ok(key) = root.open(&id) else { continue };
        let Ok(path) = key.open("UserSyncRoots").and_then(|u| u.get_string(&sid)) else { continue };
        let path = PathBuf::from(crate::localized::expand_env(&path));
        if !path.is_dir() || out.iter().any(|r| r.path == path) {
            continue;
        }
        let display = key.get_string("DisplayNameResource").ok().and_then(|d| if d.starts_with('@') { resolve_resource(&d) } else { Some(d) });
        // only a registered class has a shell item and a picture
        let namespace = key
            .get_string("NamespaceCLSID")
            .ok()
            .map(|c| c.trim().to_string())
            .filter(|c| c.starts_with('{') && classes.as_ref().is_some_and(|k| k.open(c).is_ok()));
        out.push(SyncRoot { name: shown_name(display.as_deref(), &id), path, provider: id_parts(&id).0.to_string(), namespace });
    }
    out
}

/// The thumbnail handler that the provider of the sync root holding `path` registered with Windows (issue 1745), if it did: it
/// makes a placeholder's picture from the provider's server without downloading the file. OneDrive registers one. A sync client
/// names the handler's class in the `ThumbnailProvider` value of its root's key, beside `NamespaceCLSID`, or in its package's manifest. The roots are read from
/// the registry once a minute at most.
pub fn thumbnail_provider(path: &std::path::Path) -> Option<windows::core::GUID> {
    use parking_lot::Mutex;
    static ROOTS: Mutex<Option<(std::time::Instant, Vec<(PathBuf, windows::core::GUID)>)>> = Mutex::new(None);
    let mut roots = ROOTS.lock();
    if roots.as_ref().is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(60)) {
        *roots = Some((std::time::Instant::now(), roots_with_thumbnails()));
    }
    let (_, roots) = roots.as_ref()?;
    roots.iter().find(|(root, _)| is_under_any(path, std::slice::from_ref(root))).map(|(_, clsid)| *clsid)
}

/// This account's sync roots whose key names a registered thumbnail handler.
fn roots_with_thumbnails() -> Vec<(PathBuf, windows::core::GUID)> {
    let Some(sid) = crate::dock::startuser::current_sid() else { return Vec::new() };
    let Ok(root) = windows_registry::LOCAL_MACHINE.open(KEY) else { return Vec::new() };
    let Ok(ids) = root.keys() else { return Vec::new() };
    let mut out = Vec::new();
    for id in ids {
        let Ok(key) = root.open(&id) else { continue };
        // (the class is not looked up under HKCR\CLSID: OneDrive is a packaged app and registers its classes in its package, not
        // there. A value an uninstalled provider left behind does no harm: without its provider no placeholder can be downloaded.)
        let Ok(path) = key.open("UserSyncRoots").and_then(|u| u.get_string(&sid)) else { continue };
        let named = key.get_string("ThumbnailProvider").ok().and_then(|c| parse_clsid(&c));
        let Some(clsid) = named.or_else(|| package_thumbnails(&key.get_string("AUMID").ok()?)) else { continue };
        out.push((PathBuf::from(crate::localized::expand_env(&path)), clsid));
    }
    log::debug!("sync roots with a thumbnail provider: {out:?}");
    out
}

/// The thumbnail handler that the packaged app `aumid` ("family!app") names in its manifest instead of the registry (issue 7306:
/// UniFi Drive).
fn package_thumbnails(aumid: &str) -> Option<windows::core::GUID> {
    let dir = crate::dock::iconload::package_dir(crate::plm::family_of_aumid(aumid)?)?;
    manifest_thumbnails(&std::fs::read_to_string(dir.join("AppxManifest.xml")).ok()?)
}

/// The class of `<desktop3:CloudFiles><desktop3:ThumbnailProviderHandler Clsid="..."/>` in the text of an `AppxManifest.xml`. Pure.
fn manifest_thumbnails(xml: &str) -> Option<windows::core::GUID> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}')).ok()?;
    let clouds = doc.descendants().filter(|n| n.tag_name().name() == "CloudFiles");
    clouds.flat_map(|c| c.descendants()).find(|n| n.tag_name().name() == "ThumbnailProviderHandler").and_then(|n| parse_clsid(n.attribute("Clsid")?))
}

/// A class as the registry writes it, `{021E4F06-9DCC-49AD-88CF-ECC2DA314C8A}`. Pure.
fn parse_clsid(text: &str) -> Option<windows::core::GUID> {
    windows::core::GUID::try_from(text.trim().trim_start_matches('{').trim_end_matches('}')).ok()
}

/// Whether `path` is one of `roots` or inside one, the letters' case aside (Windows' paths). Pure.
fn is_under_any(path: &std::path::Path, roots: &[PathBuf]) -> bool {
    let norm = |p: &std::path::Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let p = norm(path);
    roots.iter().any(|r| {
        let r = norm(r);
        !r.is_empty() && (p == r || p.strip_prefix(&r).is_some_and(|rest| rest.starts_with('\\')))
    })
}

const NAMESPACE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace";

/// The folders a sync client pinned to Explorer's navigation pane itself, outside the Cloud Files API: each is a CLSID under this
/// user's `Desktop\NameSpace` whose class has `System.IsPinnedToNameSpaceTree` = 1 and an `Instance\InitPropertyBag` with the
/// folder's `TargetFolderPath`. MEGA puts every one of its sync folders there (a request on Discord, 2026-11-23: "Files shows them
/// automatically"; Files reads the same keys), and Dropbox, Box and Nextcloud have used it too. Only folders that exist.
pub fn pinned_folders() -> Vec<SyncRoot> {
    let Ok(classes) = windows_registry::CLASSES_ROOT.open("CLSID") else { return Vec::new() };
    pinned_in(windows_registry::CURRENT_USER, NAMESPACE, &classes).into_iter().filter(|r| r.path.is_dir()).collect()
}

fn pinned_in(hive: &windows_registry::Key, namespace: &str, classes: &windows_registry::Key) -> Vec<SyncRoot> {
    let Ok(ns) = hive.open(namespace) else { return Vec::new() };
    let Ok(ids) = ns.keys() else { return Vec::new() };
    let mut out: Vec<SyncRoot> = Vec::new();
    for id in ids {
        let Ok(class) = classes.open(&id) else { continue };
        if class.get_u32("System.IsPinnedToNameSpaceTree").ok() != Some(1) {
            continue;
        }
        let Ok(target) = class.open(r"Instance\InitPropertyBag").and_then(|b| b.get_string("TargetFolderPath")) else { continue };
        let path = PathBuf::from(crate::localized::expand_env(&target));
        if out.iter().any(|r| r.path == path) {
            continue;
        }
        let provider = ns.open(&id).and_then(|k| k.get_string("")).unwrap_or_default().trim().to_string();
        let label = class.get_string("").unwrap_or_default();
        out.push(SyncRoot { name: pinned_name(&provider, &label, &path), path, provider, namespace: Some(id) });
    }
    out
}

/// The name of a pinned folder: the class's own name, else the provider's, else the folder's. MEGA calls every one of its folders
/// "MEGA", so the folder's name is added to tell them apart ("MEGA (Projects)"), as Files does.
fn pinned_name(provider: &str, label: &str, path: &std::path::Path) -> String {
    let folder = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| path.display().to_string());
    let base = [label.trim(), provider.trim()].into_iter().find(|s| !s.is_empty()).unwrap_or(&folder).to_string();
    if base.eq_ignore_ascii_case("MEGA") && !folder.eq_ignore_ascii_case("MEGA") { format!("MEGA ({folder})") } else { base }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_pinned_to_the_navigation_pane_is_read_with_its_name() {
        let base = format!(r"Software\rustyfiles-test\pinned-{}", std::process::id());
        let cu = windows_registry::CURRENT_USER;
        let ns = format!(r"{base}\NameSpace");
        let mega = "{11111111-2222-3333-4444-555555555555}";
        let unpinned = "{66666666-2222-3333-4444-555555555555}";
        cu.create(format!(r"{ns}\{mega}")).unwrap().set_string("", "MEGA").unwrap();
        cu.create(format!(r"{ns}\{unpinned}")).unwrap().set_string("", "Other").unwrap();
        let class = cu.create(format!(r"{base}\CLSID\{mega}")).unwrap();
        class.set_string("", "MEGA").unwrap();
        class.set_u32("System.IsPinnedToNameSpaceTree", 1).unwrap();
        cu.create(format!(r"{base}\CLSID\{mega}\Instance\InitPropertyBag")).unwrap().set_string("TargetFolderPath", r"D:\Work\Projects").unwrap();
        let other = cu.create(format!(r"{base}\CLSID\{unpinned}")).unwrap();
        other.set_u32("System.IsPinnedToNameSpaceTree", 0).unwrap();
        cu.create(format!(r"{base}\CLSID\{unpinned}\Instance\InitPropertyBag")).unwrap().set_string("TargetFolderPath", r"D:\Elsewhere").unwrap();
        let classes = cu.open(format!(r"{base}\CLSID")).unwrap();
        let got = pinned_in(cu, &ns, &classes);
        let _ = cu.remove_tree(r"Software\rustyfiles-test");
        assert_eq!(
            got,
            [SyncRoot { name: "MEGA (Projects)".into(), path: PathBuf::from(r"D:\Work\Projects"), provider: "MEGA".into(), namespace: Some(mega.into()) }]
        );
        assert_eq!(got[0].shell_item().as_deref(), Some("::{11111111-2222-3333-4444-555555555555}"));
    }

    #[test]
    fn the_item_a_root_names_as_its_own_is_not_a_place_of_its_own() {
        let place = |name: &str, path: &str, namespace: Option<&str>| SyncRoot {
            name: name.into(),
            path: PathBuf::from(path),
            provider: String::new(),
            namespace: namespace.map(Into::into),
        };
        let proton = "{098E20FC-E4CD-4D83-A719-7F5348048FFB}";
        let roots = [place("Proton Drive - My files", r"C:\Users\a\Proton Drive\main\My files", Some(proton))];
        let pinned = vec![
            // (the case of the letters differs between the two keys on some machines)
            place("Proton Drive", r"C:\Users\a\Proton Drive\main", Some(proton.to_lowercase().as_str())),
            place("MEGA (Projects)", r"D:\Work\Projects", Some("{11111111-2222-3333-4444-555555555555}")),
        ];
        let kept: Vec<String> = without_root_items(pinned, &roots).into_iter().map(|p| p.name).collect();
        assert_eq!(kept, ["MEGA (Projects)"]);
        // a root without an item of its own leaves every pinned folder where it was
        let bare = [place("pCloud", r"P:\", None)];
        assert_eq!(without_root_items(vec![place("Box", r"C:\Users\a\Box", Some("{22222222-2222-3333-4444-555555555555}"))], &bare).len(), 1);
    }

    /// Issue 7306: UniFi Drive's manifest, as its user sent it.
    #[test]
    fn a_packaged_providers_thumbnail_handler_is_read_from_its_manifest() {
        let manifest = |handler: &str| {
            format!(
                r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10" xmlns:desktop3="http://schemas.microsoft.com/appx/manifest/desktop/windows10/3">
  <Applications><Application Id="App"><Extensions>
    <desktop3:Extension Category="windows.cloudFiles"><desktop3:CloudFiles>{handler}<desktop3:CloudFilesContextMenus/></desktop3:CloudFiles></desktop3:Extension>
  </Extensions></Application></Applications>
</Package>"#
            )
        };
        let unifi = manifest(r#"<desktop3:ThumbnailProviderHandler Clsid="3d781652-78c5-4038-87a4-ec5940ab560a" />"#);
        assert_eq!(manifest_thumbnails(&unifi), parse_clsid("{3D781652-78C5-4038-87A4-EC5940AB560A}"));
        assert!(manifest_thumbnails(&unifi).is_some());
        assert_eq!(manifest_thumbnails(&format!("\u{feff}{unifi}")), manifest_thumbnails(&unifi));
        assert_eq!(manifest_thumbnails(&manifest("")), None, "a provider without one");
        assert_eq!(manifest_thumbnails("not a manifest"), None);
        assert_eq!(package_thumbnails("No.Such.Package_0000000000000!App"), None);
    }

    #[test]
    fn a_class_is_read_as_the_registry_writes_it() {
        let onedrive = parse_clsid("{021E4F06-9DCC-49AD-88CF-ECC2DA314C8A}").expect("OneDrive's thumbnail handler");
        assert_eq!(onedrive.data1, 0x021E4F06);
        assert_eq!(onedrive.data4, [0x88, 0xCF, 0xEC, 0xC2, 0xDA, 0x31, 0x4C, 0x8A]);
        assert_eq!(parse_clsid(" {021e4f06-9dcc-49ad-88cf-ecc2da314c8a} "), Some(onedrive), "spaces and small letters");
        assert_eq!(parse_clsid(""), None);
        assert_eq!(parse_clsid("not a class"), None);
    }

    #[test]
    fn a_file_is_under_a_root_whatever_the_case_of_its_letters() {
        let roots = [PathBuf::from(r"C:\Users\SP\OneDrive"), PathBuf::from(r"D:\Proton Drive\")];
        assert!(is_under_any(std::path::Path::new(r"c:\users\sp\onedrive\Pictures\Camera Roll\a.jpg"), &roots));
        assert!(is_under_any(std::path::Path::new(r"C:\Users\SP\OneDrive"), &roots));
        assert!(is_under_any(std::path::Path::new(r"D:\Proton Drive\x.png"), &roots));
        // a folder whose name only begins like a root's is not inside it
        assert!(!is_under_any(std::path::Path::new(r"C:\Users\SP\OneDrive - Firma\a.jpg"), &roots));
        assert!(!is_under_any(std::path::Path::new(r"C:\Users\SP\Pictures\a.jpg"), &roots));
        assert!(!is_under_any(std::path::Path::new(r"C:\a.jpg"), &[]));
    }

    #[test]
    fn a_pinned_folder_is_named_by_its_class_then_its_provider_then_itself() {
        let p = std::path::Path::new(r"C:\Users\a\Box");
        assert_eq!(pinned_name("Box", "Box Drive", p), "Box Drive");
        assert_eq!(pinned_name("Nextcloud", " ", p), "Nextcloud");
        assert_eq!(pinned_name("", "", p), "Box");
        assert_eq!(pinned_name("MEGA", "MEGA", std::path::Path::new(r"C:\Users\a\MEGA")), "MEGA");
    }

    #[test]
    fn an_id_has_a_provider_a_user_and_an_account() {
        assert_eq!(id_parts("ProtonDrive!S-1-5-21-1-2-3-1001!user@proton.me"), ("ProtonDrive", "S-1-5-21-1-2-3-1001", "user@proton.me"));
        assert_eq!(id_parts("OneDrive!S-1-5-21-1!Personal"), ("OneDrive", "S-1-5-21-1", "Personal"));
        assert_eq!(id_parts("Odd"), ("Odd", "", ""));
    }

    #[test]
    fn a_root_is_named_by_its_display_name_else_by_its_id() {
        assert_eq!(shown_name(Some("Proton Drive"), "ProtonDrive!S-1!a@b"), "Proton Drive");
        assert_eq!(shown_name(Some("  "), "ProtonDrive!S-1!a@b"), "ProtonDrive - a@b");
        assert_eq!(shown_name(None, "pCloud!S-1!"), "pCloud");
    }

    #[test]
    fn listing_this_accounts_roots_does_not_fail() {
        // (what is listed depends on the machine: every root listed exists and is named)
        for r in list() {
            assert!(r.path.is_dir() && !r.name.is_empty(), "{r:?}");
        }
    }
}
