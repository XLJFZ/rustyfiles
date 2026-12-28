//! The program behind an installer's advertised shortcut.
//!
//! WHY (issue 6743): such a shortcut does not name its program. `IShellLink::GetPath` gives the icon the installer left in
//! `C:\Windows\Installer\{product}\`, so a pin made from one never matched the program's window, and the dock showed the program a
//! second time beside its pin. The installer itself knows which file the shortcut starts.

use std::path::{Path, PathBuf};

/// Whether a shortcut's target is a file the installer keeps for a product (`...\Installer\{product code}\...`). Pure.
fn is_installers_own(target: &Path) -> bool {
    let Some(folder) = target.parent() else { return false };
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let product = name(folder);
    product.len() == 38 && product.starts_with('{') && product.ends_with('}') && folder.parent().is_some_and(|p| name(p).eq_ignore_ascii_case("Installer"))
}

/// The program `lnk` starts, when `target` (what the shortcut says) is only the installer's icon and the program is on this PC. The
/// library is loaded for such a shortcut only, and nothing is installed or repaired by asking.
pub(super) fn program_behind(lnk: &Path, target: &Path) -> Option<PathBuf> {
    if !is_installers_own(target) {
        return None;
    }
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{s, w};
    type ShortcutTarget = unsafe extern "system" fn(*const u16, *mut u16, *mut u16, *mut u16) -> u32;
    type ComponentPath = unsafe extern "system" fn(*const u16, *const u16, *mut u16, *mut u32) -> i32;
    const INSTALLSTATE_LOCAL: i32 = 3;
    let link = crate::wide::wide(lnk);
    let (mut product, mut feature, mut component) = ([0u16; 39], [0u16; 39], [0u16; 39]);
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    // SAFETY: the signatures are those of msi.h; the three codes have the 39 characters it asks for, and `len` is the buffer's size.
    unsafe {
        let msi = LoadLibraryExW(w!("msi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let shortcut_target: ShortcutTarget = std::mem::transmute(GetProcAddress(msi, s!("MsiGetShortcutTargetW"))?);
        let component_path: ComponentPath = std::mem::transmute(GetProcAddress(msi, s!("MsiGetComponentPathW"))?);
        if shortcut_target(link.as_ptr(), product.as_mut_ptr(), feature.as_mut_ptr(), component.as_mut_ptr()) != 0 {
            return None;
        }
        if component_path(product.as_ptr(), component.as_ptr(), path.as_mut_ptr(), &mut len) != INSTALLSTATE_LOCAL {
            return None;
        }
    }
    let program = PathBuf::from(crate::wide::from_wide(&path));
    (program.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && program.is_file()).then_some(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_the_installer_keeps_for_a_product_is_asked_about() {
        assert!(is_installers_own(Path::new(r"C:\WINDOWS\Installer\{24DE2E1A-B3F1-4FC7-8018-57F6ED81C58A}\MailcraftIcon.ico")));
        for other in [r"C:\Program Files\mailcraft\mailcraft.exe", r"C:\Tools\Installer\app.exe", r"C:\Tools\{24DE2E1A-B3F1-4FC7-8018-57F6ED81C58A}\app.exe", ""] {
            assert!(!is_installers_own(Path::new(other)), "{other}");
        }
    }

    /// The advertised shortcuts of this PC's Start menu, each with the program behind it.
    #[test]
    #[ignore = "looks at this PC's shortcuts"]
    fn the_shortcuts_of_this_pc() {
        let mut dirs = vec![PathBuf::from(std::env::var("ProgramData").unwrap()).join(r"Microsoft\Windows\Start Menu"), PathBuf::from(std::env::var("APPDATA").unwrap()).join(r"Microsoft\Windows\Start Menu")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
                    && let Some(f) = super::super::pins::read_link(&p)
                    && is_installers_own(Path::new(&f.icon_file))
                {
                    println!("{}: {}", p.display(), f.target.display());
                }
            }
        }
    }
}
