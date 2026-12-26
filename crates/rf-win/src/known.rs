use std::path::{Path, PathBuf};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Profile, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::GUID;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KnownFolder {
    Desktop,
    Downloads,
    Documents,
    Pictures,
    Music,
    Videos,
    Profile,
}

impl KnownFolder {
    pub const PINNED_DEFAULTS: [KnownFolder; 6] = [
        KnownFolder::Desktop,
        KnownFolder::Downloads,
        KnownFolder::Documents,
        KnownFolder::Pictures,
        KnownFolder::Music,
        KnownFolder::Videos,
    ];

    pub fn title(self) -> &'static str {
        match self {
            KnownFolder::Desktop => "Masaüstü",
            KnownFolder::Downloads => "İndirilenler",
            KnownFolder::Documents => "Belgeler",
            KnownFolder::Pictures => "Resimler",
            KnownFolder::Music => "Müzik",
            KnownFolder::Videos => "Videolar",
            KnownFolder::Profile => "Kullanıcı",
        }
    }

    /// The folder as Explorer's "This PC" lists it, a name the shell takes (`SHCreateItemFromParsingName`). Its picture is the
    /// folder's own (Desktop, Music...) wherever the folder is: the folder's path gives a plain folder once it is moved somewhere
    /// its desktop.ini did not follow (a sync folder such as Nextcloud or OneDrive leaves desktop.ini out), Explorer does not.
    pub fn this_pc_name(self) -> &'static str {
        match self {
            KnownFolder::Desktop => r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}",
            KnownFolder::Downloads => r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{088E3905-0323-4B02-9826-5D99428E115F}",
            KnownFolder::Documents => r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{D3162B92-9365-467A-956B-92703ACA08AF}",
            KnownFolder::Pictures => r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{24AD3AD4-A569-4530-98E1-AB02F9417AA8}",
            KnownFolder::Music => r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{3DFDF296-DBEC-4FB4-81D1-6A3438BCF4DE}",
            KnownFolder::Videos => r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\::{F86FA3AB-70D2-4FC7-9C99-FCBF05467F3A}",
            // (the user's folder is no child of This PC: the desktop's own item)
            KnownFolder::Profile => r"::{59031A47-3F72-44A7-89C5-5595FE6B30EE}",
        }
    }

    fn id(self) -> GUID {
        match self {
            KnownFolder::Desktop => FOLDERID_Desktop,
            KnownFolder::Downloads => FOLDERID_Downloads,
            KnownFolder::Documents => FOLDERID_Documents,
            KnownFolder::Pictures => FOLDERID_Pictures,
            KnownFolder::Music => FOLDERID_Music,
            KnownFolder::Videos => FOLDERID_Videos,
            KnownFolder::Profile => FOLDERID_Profile,
        }
    }

    pub fn path(self) -> Option<PathBuf> {
        unsafe {
            let p = SHGetKnownFolderPath(&self.id(), KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s.map(PathBuf::from)
        }
    }
}

pub fn known_folders() -> Vec<(KnownFolder, PathBuf)> {
    KnownFolder::PINNED_DEFAULTS
        .iter()
        .filter_map(|k| k.path().map(|p| (*k, p)))
        .collect()
}

/// Where Windows puts each of [`known_folders`] when nobody moved it (`C:\Users\name\Downloads`), whether or not it is there.
pub fn default_places() -> Vec<(KnownFolder, PathBuf)> {
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT_PATH, KF_FLAG_DONT_VERIFY};
    KnownFolder::PINNED_DEFAULTS
        .iter()
        .filter_map(|k| unsafe {
            let p = SHGetKnownFolderPath(&k.id(), KF_FLAG_DEFAULT_PATH | KF_FLAG_DONT_VERIFY, None).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s.filter(|s| !s.is_empty()).map(|s| (*k, PathBuf::from(s)))
        })
        .collect()
}

/// Every known folder a tile or a sidebar row can stand for: the user folders, and the ones Explorer lists beside them in a
/// profile. Their property sheet has a Location tab that moves the folder (Windows keeps that tab on the folder's own item).
fn all_known_ids() -> Vec<GUID> {
    use windows::Win32::UI::Shell::{
        FOLDERID_CameraRoll, FOLDERID_Contacts, FOLDERID_Favorites, FOLDERID_Links, FOLDERID_Objects3D, FOLDERID_PublicDocuments,
        FOLDERID_SavedGames, FOLDERID_SavedPictures, FOLDERID_Screenshots, FOLDERID_SavedSearches,
    };
    vec![
        // (not the Desktop: its item is the desktop itself, whose Properties are Windows' personalisation; the folder on the disk is
        // opened by its path, which has the Location tab too)
        FOLDERID_Downloads, FOLDERID_Documents, FOLDERID_Pictures, FOLDERID_Music, FOLDERID_Videos, FOLDERID_Profile,
        FOLDERID_Links, FOLDERID_Contacts, FOLDERID_Favorites, FOLDERID_SavedGames, FOLDERID_SavedSearches, FOLDERID_Objects3D,
        FOLDERID_CameraRoll, FOLDERID_Screenshots, FOLDERID_SavedPictures, FOLDERID_PublicDocuments,
    ]
}

fn kf_path(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
    }
}

/// Windows' Screenshots folder (where its own snips go), as the user has it: moved or not, made yet or not (`KF_FLAG_DONT_VERIFY`: the
/// path of a folder Windows has not made yet, which the snip's save makes). `None` when Windows names none.
pub fn screenshots_folder() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Screenshots, KF_FLAG_DONT_VERIFY};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_DONT_VERIFY, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
    }
}

/// Whether two paths name the same folder: the case and a closing backslash do not count. Pure.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let (a, b) = (norm(a), norm(b));
    // (a drive's root keeps its backslash in the shell's answer, `B:\`, and loses it here: `b:` on both sides)
    !a.is_empty() && a == b
}

/// The first of `known` (an id with where the shell has it now) that `path` is. Pure: the shell's answers are given.
pub fn pick_known<T: Copy>(path: &Path, known: &[(T, PathBuf)]) -> Option<T> {
    known.iter().find(|(_, p)| same_folder(path, p)).map(|(id, _)| *id)
}

/// The known folder `path` is, if any (`C:\Users\me\Music`, or wherever the user moved it: a drive's root too).
pub fn known_folder_id_for(path: &Path) -> Option<GUID> {
    let known: Vec<(GUID, PathBuf)> = all_known_ids().into_iter().filter_map(|id| kf_path(&id).map(|p| (id, p))).collect();
    pick_known(path, &known)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_path_is_matched_to_its_known_folder() {
        use std::path::{Path, PathBuf};
        let known = vec![(1, PathBuf::from(r"C:\Users\me\Music")), (2, PathBuf::from(r"B:\")), (3, PathBuf::from(r"K:\Графика"))];
        assert_eq!(super::pick_known(Path::new(r"c:\users\ME\music\"), &known), Some(1));
        assert_eq!(super::pick_known(Path::new("B:"), &known), Some(2));
        assert_eq!(super::pick_known(Path::new(r"B:\"), &known), Some(2));
        assert_eq!(super::pick_known(Path::new(r"K:\графика"), &known), Some(3));
        assert_eq!(super::pick_known(Path::new(r"C:\Users\me\Music\Albums"), &known), None);
        assert_eq!(super::pick_known(Path::new(""), &known), None);
    }

    #[test]
    fn the_shell_has_a_path_for_the_user_folders() {
        assert!(super::known_folder_id_for(&super::KnownFolder::Music.path().unwrap()).is_some());
    }

    #[test]
    fn resolves_desktop() {
        let p = super::KnownFolder::Desktop.path().unwrap();
        assert!(p.exists());
    }

    #[test]
    fn the_shell_knows_every_this_pc_name() {
        use super::KnownFolder;
        use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
        use windows::core::HSTRING;
        crate::shell::ensure_com();
        for k in KnownFolder::PINNED_DEFAULTS.into_iter().chain([KnownFolder::Profile]) {
            let item: windows::core::Result<IShellItem> = unsafe { SHCreateItemFromParsingName(&HSTRING::from(k.this_pc_name()), None) };
            assert!(item.is_ok(), "{k:?}: {:?}", item.err());
        }
    }
}
