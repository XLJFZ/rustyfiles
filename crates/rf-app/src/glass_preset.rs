//! Settings › Look and feel › Glass and transparency: the "Glass" choice at the top of the page (design 1.2.2, step M15). It stores
//! nothing of its own: each of its three set-ups writes the five settings that decide where HyperGlass is (the window's material, the
//! menus', the Dock's islands, the Alt+Tab switcher, the Open / Save window), and the page reads back which set-up they make, or
//! "Custom" when they make none.
//!
//! WHY: "glass" was asked about more than anything but the Dock (FAQ #2), and about thirty answers each had to name three or four
//! switches on two categories. People choose where glass is, not five materials one by one; the rows below stay for fine control.
//!
//! Pure: it names fields and values. The page applies a set-up through `settings::update`.

use crate::settings::{BackdropPref, MenuMaterial, Settings};

/// One set-up of the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Preset {
    /// HyperGlass on the window, its menus, the Dock, Alt+Tab and the Open / Save window.
    Everywhere,
    /// The window keeps a Windows material (Mica, as the defaults have it); the Dock and Alt+Tab are glass.
    DockOnly,
    /// No HyperGlass anywhere: for screenshots, recordings and screen sharing, which can leave glass out.
    None,
}

impl Preset {
    pub(crate) const ALL: [Preset; 3] = [Preset::Everywhere, Preset::DockOnly, Preset::None];
}

/// Where the five settings put glass now: the window, the menus, the Dock's islands, the switcher, the Open / Save window.
fn glass_at(s: &Settings) -> [bool; 5] {
    let window = s.backdrop == BackdropPref::Glass;
    // ("Automatic" menus take the window's material, HyperGlass included: `rf_ui::look::Material::resolve`)
    let menus = s.menu_material == MenuMaterial::Glass || (s.menu_material == MenuMaterial::Automatic && window);
    // (the Open / Save window shows the main window's material only while its switch is on: `workspace::picker_matte`)
    let picker = window && s.picker_see_through;
    [window, menus, !s.dock_opaque, s.dock_switcher_glass, picker]
}

/// The set-up the settings make, or `None` for "Custom".
pub(crate) fn of(s: &Settings) -> Option<Preset> {
    match glass_at(s) {
        [true, true, true, true, true] => Some(Preset::Everywhere),
        [false, false, true, true, false] => Some(Preset::DockOnly),
        [false, false, false, false, false] => Some(Preset::None),
        _ => None,
    }
}

/// Writes a set-up. A window or menu material that is not HyperGlass is kept when glass leaves it (a Mica or Acrylic chosen by
/// hand stays); one that is HyperGlass goes back to its default.
pub(crate) fn apply(s: &mut Settings, preset: Preset) {
    let d = Settings::default();
    let glass = preset == Preset::Everywhere;
    if glass {
        s.backdrop = BackdropPref::Glass;
        if s.menu_material != MenuMaterial::Glass {
            s.menu_material = MenuMaterial::Automatic;
        }
    } else {
        if s.backdrop == BackdropPref::Glass {
            s.backdrop = d.backdrop;
        }
        if s.menu_material == MenuMaterial::Glass {
            s.menu_material = d.menu_material;
        }
    }
    s.picker_see_through = glass;
    s.dock_opaque = preset == Preset::None;
    s.dock_switcher_glass = preset != Preset::None;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guard 12 of the design (5.2) for the Glass choice: each set-up applied is read back as itself, from the defaults and from
    /// every other set-up; the defaults are "Glass on the Dock only"; one changed setting makes "Custom".
    #[test]
    fn each_preset_round_trips_and_the_defaults_are_glass_on_the_dock_only() {
        assert_eq!(of(&Settings::default()), Some(Preset::DockOnly));
        for from in Preset::ALL {
            for to in Preset::ALL {
                let mut s = Settings::default();
                apply(&mut s, from);
                apply(&mut s, to);
                assert_eq!(of(&s), Some(to), "{from:?} then {to:?}");
            }
        }
        let mut s = Settings::default();
        s.dock_opaque = true;
        assert_eq!(of(&s), None, "a solid Dock with glass behind Alt+Tab is none of the three");
        let mut s = Settings::default();
        apply(&mut s, Preset::Everywhere);
        s.menu_material = MenuMaterial::Solid;
        assert_eq!(of(&s), None);
    }

    #[test]
    fn a_material_chosen_by_hand_stays_when_glass_leaves() {
        let mut s = Settings { backdrop: BackdropPref::Acrylic, menu_material: MenuMaterial::Mica, ..Settings::default() };
        apply(&mut s, Preset::None);
        assert_eq!((s.backdrop, s.menu_material), (BackdropPref::Acrylic, MenuMaterial::Mica));
        apply(&mut s, Preset::Everywhere);
        assert_eq!((s.backdrop, s.menu_material), (BackdropPref::Glass, MenuMaterial::Automatic));
        apply(&mut s, Preset::DockOnly);
        assert_eq!(s.backdrop, Settings::default().backdrop);
        assert_eq!(of(&s), Some(Preset::DockOnly));
    }

    /// It writes only the five settings it names.
    #[test]
    fn a_preset_writes_only_its_five_settings() {
        let fields = ["backdrop", "menu_material", "dock_opaque", "dock_switcher_glass", "picker_see_through"];
        for preset in Preset::ALL {
            let mut s = Settings::default();
            apply(&mut s, preset);
            let before = toml::Value::try_from(Settings::default()).unwrap();
            let after = toml::Value::try_from(&s).unwrap();
            let (before, after) = (before.as_table().unwrap(), after.as_table().unwrap());
            for (key, value) in after {
                if before.get(key) != Some(value) {
                    assert!(fields.contains(&key.as_str()), "{preset:?} changed {key}");
                }
            }
        }
    }
}
