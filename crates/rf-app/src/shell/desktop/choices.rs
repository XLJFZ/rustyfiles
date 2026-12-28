//! The app's own choices for the desktop's system icons (Settings, "Masaüstü" page), as the desktop reads them.
//!
//! Which of This PC, Recycle Bin, Network, the user's folder and Control Panel are on the desktop used to be Windows' business alone
//! (`HideDesktopIcons`, which only Windows' own Settings page writes). Now each has a setting of ours with three states, "follow
//! Windows" (the default: nothing changes), "show" and "hide", and so does "show desktop icons" as a whole. The rules are
//! `rf_core::desktop::virtuals::apply` (pure, tested there); this file only carries the current choices to where the desktop reads
//! them: a process-wide cell, because the desktop's item source is built on a worker thread and asks for them at every read.
//!
//! Besides the settings there is ONE more way to hide the icons: the desktop's own right-click menu ("Masaüstü simgelerini göster"),
//! whose state lives in the layout file (`Store::show_icons`) and is kept here as `menu_hidden`. Either one hiding them hides them.
//! Nothing here touches the registry.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::RwLock;
use rf_core::desktop::items::Visibility;
use rf_core::desktop::virtuals::{self, Choices, IconChoice, VirtualKind, VirtualSettings};

use crate::settings::Settings;

static SETTINGS: RwLock<Choices> = RwLock::new(Choices { kinds: [IconChoice::Follow; 5], show_icons: IconChoice::Follow });
static MENU_HIDDEN: AtomicBool = AtomicBool::new(false);
/// Which files the desktop shows: hidden and system ones, and the ones left out by name (issue 3794). Carried here with the choices
/// because the item source took it only once, at the start, so that Ctrl+H reached the folder windows alone (issue 6396).
static VISIBILITY: RwLock<Visibility> = RwLock::new(Visibility { show_hidden: false, show_system: false, dot_hidden: false, hide_names: Vec::new() });

/// The choices the settings hold.
pub fn from_settings(s: &Settings) -> Choices {
    let mut c = Choices { show_icons: s.desktop_show_icons, ..Default::default() };
    c.set(VirtualKind::ThisPc, s.desktop_icon_this_pc);
    c.set(VirtualKind::UserFiles, s.desktop_icon_user_files);
    c.set(VirtualKind::Network, s.desktop_icon_network);
    c.set(VirtualKind::RecycleBin, s.desktop_icon_recycle_bin);
    c.set(VirtualKind::ControlPanel, s.desktop_icon_control_panel);
    c
}

/// The setting field of each kind (used by the Settings page and its tests, which check that every control writes its own field).
pub fn get(s: &Settings, k: VirtualKind) -> IconChoice {
    from_settings(s).of(k)
}

pub fn set(s: &mut Settings, k: VirtualKind, c: IconChoice) {
    match k {
        VirtualKind::ThisPc => s.desktop_icon_this_pc = c,
        VirtualKind::UserFiles => s.desktop_icon_user_files = c,
        VirtualKind::Network => s.desktop_icon_network = c,
        VirtualKind::RecycleBin => s.desktop_icon_recycle_bin = c,
        VirtualKind::ControlPanel => s.desktop_icon_control_panel = c,
    }
}

/// What "hide all icons" comes to when the menu's own switch is also considered: hidden by the menu is hidden, whatever the setting
/// says; otherwise the setting's choice stands. Pure.
pub fn effective(settings: Choices, menu_hidden: bool) -> Choices {
    if menu_hidden { Choices { show_icons: IconChoice::Hide, ..settings } } else { settings }
}

/// The choices to apply now.
pub fn current() -> Choices {
    effective(*SETTINGS.read(), MENU_HIDDEN.load(Ordering::Relaxed))
}

/// The same as a function the item source can hold.
pub fn source() -> Arc<dyn Fn() -> Choices + Send + Sync> {
    Arc::new(current)
}

/// Takes the choices from the settings. `true` when they changed (the desktop must read its items again).
pub fn update_from_settings(s: &Settings) -> bool {
    let (new, seen) = (from_settings(s), visibility_from(s));
    let (mut cur, mut cur_seen) = (SETTINGS.write(), VISIBILITY.write());
    if *cur == new && *cur_seen == seen {
        return false;
    }
    (*cur, *cur_seen) = (new, seen);
    true
}

/// Which files the settings show on the desktop, as in the folder windows.
pub fn visibility_from(s: &Settings) -> Visibility {
    Visibility { show_hidden: s.show_hidden, show_system: s.show_system_files, dot_hidden: false, hide_names: crate::settings::hide_names(s) }
}

/// Which files are shown, as last taken from the settings.
pub fn visibility() -> Visibility {
    VISIBILITY.read().clone()
}

/// The menu's "show desktop icons" switch (from the layout file at load, from the menu after that).
pub fn set_menu_hidden(hidden: bool) -> bool {
    MENU_HIDDEN.swap(hidden, Ordering::Relaxed) != hidden
}

pub fn menu_hidden() -> bool {
    MENU_HIDDEN.load(Ordering::Relaxed)
}

/// Whether every icon is hidden without the menu's switch: by the setting, by Windows' own "Show desktop icons" when the setting follows
/// it, or by a policy. The switch has nothing to offer then, and with only the setting asked it kept its tick over an empty desktop
/// (issue 4037). `windows`: what Windows says, `None` on a scratch desktop, where that counts for nothing.
pub fn hidden_without_the_menu(windows: Option<VirtualSettings>) -> bool {
    all_hidden(windows, &SETTINGS.read())
}

fn all_hidden(windows: Option<VirtualSettings>, settings: &Choices) -> bool {
    windows.map_or(settings.show_icons == IconChoice::Hide, |w| virtuals::apply(w, settings).desktop_disabled())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_follow_windows_everywhere() {
        let c = from_settings(&Settings::default());
        assert!(c.is_default(), "an untouched profile changes nothing about the desktop");
    }

    #[test]
    fn each_setting_reaches_its_own_kind() {
        for k in VirtualKind::ALL {
            let mut s = Settings::default();
            set(&mut s, k, IconChoice::Show);
            let c = from_settings(&s);
            for other in VirtualKind::ALL {
                assert_eq!(c.of(other), if other == k { IconChoice::Show } else { IconChoice::Follow }, "{k:?} changed {other:?}");
            }
            assert_eq!(get(&s, k), IconChoice::Show);
            assert_eq!(c.show_icons, IconChoice::Follow);
        }
        let s = Settings { desktop_show_icons: IconChoice::Hide, ..Default::default() };
        assert_eq!(from_settings(&s).show_icons, IconChoice::Hide);
    }

    #[test]
    fn the_menu_can_hide_the_icons_but_never_show_what_the_settings_hide() {
        let hide = Choices { show_icons: IconChoice::Hide, ..Default::default() };
        let show = Choices { show_icons: IconChoice::Show, ..Default::default() };
        let follow = Choices::default();
        assert_eq!(effective(follow, false), follow);
        assert_eq!(effective(show, false), show);
        assert_eq!(effective(follow, true).show_icons, IconChoice::Hide);
        assert_eq!(effective(show, true).show_icons, IconChoice::Hide, "hidden from the menu stays hidden even when the setting says show");
        assert_eq!(effective(hide, false).show_icons, IconChoice::Hide);
        // the kinds are not touched by it
        let mut c = Choices::default();
        c.set(VirtualKind::ThisPc, IconChoice::Show);
        assert_eq!(effective(c, true).of(VirtualKind::ThisPc), IconChoice::Show);
    }

    #[test]
    fn the_menu_knows_when_its_switch_cannot_bring_the_icons_back() {
        use rf_core::desktop::registry::MemRegistry;
        use rf_core::desktop::virtuals::{KEY_ADVANCED, KEY_POLICIES_EXPLORER, read};
        let hidden = |windows: &MemRegistry, c| all_hidden(Some(read(windows)), &Choices { show_icons: c, ..Default::default() });
        let (on, off) = (MemRegistry::new(), MemRegistry::new().cu_dword(KEY_ADVANCED, "HideIcons", 1));
        assert!(!hidden(&on, IconChoice::Follow) && !hidden(&on, IconChoice::Show));
        assert!(hidden(&on, IconChoice::Hide), "the setting hides them");
        assert!(hidden(&off, IconChoice::Follow), "Windows hides them and the setting follows it (issue 4037)");
        assert!(!hidden(&off, IconChoice::Show), "the setting shows them whatever Windows says");
        let policy = MemRegistry::new().cu_dword(KEY_POLICIES_EXPLORER, "NoDesktop", 1);
        assert!(hidden(&policy, IconChoice::Show), "a policy wins over the setting");
        // a scratch desktop: only the setting counts
        assert!(!all_hidden(None, &Choices::default()));
        assert!(all_hidden(None, &Choices { show_icons: IconChoice::Hide, ..Default::default() }));
    }

    #[test]
    fn the_settings_are_carried_over_once_and_a_second_identical_update_is_no_change() {
        // (the cell is process-wide and other tests run in this process: this test leaves it as it found it)
        let before = *SETTINGS.read();
        let mut s = Settings::default();
        set(&mut s, VirtualKind::Network, IconChoice::Show);
        update_from_settings(&s);
        assert!(!update_from_settings(&s), "nothing changed the second time");
        assert_eq!(current().of(VirtualKind::Network), IconChoice::Show);
        (s.hide_names, s.hide_name_list) = (true, "ZZZZZ*; *".into());
        assert!(update_from_settings(&s), "a name to hide is a change");
        assert_eq!(visibility().hide_names, ["zzzzz*"], "a pattern for every file is no pattern");
        s.hide_names = false;
        assert!(update_from_settings(&s) && visibility().hide_names.is_empty(), "the list is kept, but off");
        s.show_hidden = !s.show_hidden;
        assert!(update_from_settings(&s) && visibility().show_hidden == s.show_hidden, "Ctrl+H reaches the desktop too");
        s.show_system_files = !s.show_system_files;
        assert!(update_from_settings(&s) && visibility().show_system == s.show_system_files);
        *SETTINGS.write() = before;
    }
}
