//! "İlgili ayarlar" at the end of a Settings sub-page: settings that live on another sub-page but that someone on this one may be
//! looking for. WHY: the settings people did not find where they looked (Discord, 2026-12-06/07: "Kısayol oluştur" looked for among
//! the copying settings while its switch was the context menu's; "Dock boyutu" wanted where "Yan adalar…" was switched on). A link
//! opens the other sub-page with the setting's row marked, as a search result does.
//!
//! The titles are the Turkish source texts the settings are drawn with (`t!`), the key the search marks a row by.

use crate::settings_nav::Sub;

/// The start-at-sign-in switch's title, as `settings_view` draws it on this system.
const START_WITH_SYSTEM: &str =
    if cfg!(target_os = "linux") { "Oturum açıldığında rustyfiles'ı aç" } else { "Windows başladığında rustyfiles'ı aç" };

/// The related settings of a sub-page: (the sub-page it is on, its title).
pub fn related(sub: Sub) -> &'static [(Sub, &'static str)] {
    match sub {
        Sub::FilesCopy => &[(Sub::ContextMenu, "Tüm komutları göster")],
        // (design 1.13: Windows' icons in the menus are a Window setting since M22)
        Sub::ContextMenu => &[(Sub::FilesArchives, "Sıkıştır'a tıklayınca"), (Sub::FilesArchives, "Çıkar'a tıklayınca"), (Sub::AppearanceWindow, "Windows'un simgeleri: menülerde")],
        Sub::FilesArchives => &[(Sub::ContextMenu, "Tüm komutları göster")],
        // (the preview's folder size is a Folder sizes setting since the three met there, design 1.4.7)
        Sub::FilesPreview => &[(Sub::LookWindow, "DirectLook: Boşlukla önizleme"), (Sub::FilesSizes, "Klasör boyutu yalnızca istenince")],
        Sub::FilesBehaviour => &[(Sub::FilesSizes, "Üzerine gelince klasör boyutlarını hesapla")],
        Sub::FileSearch => &[(Sub::HyperSearch, "Web araması"), (Sub::FilesSizes, "Klasör boyutlarını Everything'den al")],
        Sub::FilesSizes => &[(Sub::FileSearch, "rustyfiles'ın ad dizini (hızlı)")],
        Sub::AppearanceWindow => &[(Sub::AppearanceGlass, "Düz Dock (camsız)")],
        // (design 1.13: the other two of the five "compact" places, and the Dock's tray, whose homes are their own pages)
        Sub::AppearanceText => &[(Sub::FilesView, "Sıkışık öğeler"), (Sub::AppearanceWindow, "Kompakt menüler"), (Sub::DockRight, "Tepsi simgeleri sık dursun")],
        // (design 1.2.2: the two other places glass is, whose homes are elsewhere)
        Sub::AppearanceGlass => &[(Sub::DockAltTab, "Değiştiricinin arkasında cam"), (Sub::WindowsDialogs, "Aç / Kaydet penceresinde de HyperGlass")],
        Sub::DockGeneral => &[(Sub::Desktop, "Masaüstü simgelerini göster")],
        Sub::WindowsExplorer => &[(Sub::WindowsStartup, START_WITH_SYSTEM)],
        Sub::Tabs => &[(Sub::TwinPane, "Yeni sekmeleri çift bölmeyle aç")],
        Sub::TwinPane => &[(Sub::Tabs, "Yeni sekme şunu açar")],
        // (design 1.13: what a click does is a mouse question too, but its home is Clicking and selecting)
        Sub::Scrolling => &[(Sub::FilesBehaviour, "Öğeleri tek tıklamayla aç"), (Sub::FilesBehaviour, "Üzerine gelince seç")],
        // (design 1.9.2: the keys whose home is another page, shown with the ones that work everywhere; links, not second switches,
        // so one setting stays one row; the Windows key and Alt+Tab joined when the Dock's parts got their switches, M28)
        // (design 1.12: the update rows went to System › Updates, M21; people looked for them on About)
        Sub::About => &[(Sub::Updates, "Güncelleme kanalı")],
        // (design 1.13: the Dock has a performance mode of its own, on the Glass page)
        Sub::Performance => &[(Sub::AppearanceGlass, "Dock performans kipi")],
        // (HyperTask's key is on its add-on's page, M23: the link shows only while HyperTask is installed, `related_rows`)
        Sub::ShortcutsGlobal => &[
            (Sub::HyperSearch, "HyperSearch kısayolu"),
            (Sub::DockLeft, "Windows tuşu rustyfiles Başlat'ını açsın"),
            (Sub::DockAltTab, "Alt+Tab rustyfiles'ın pencere değiştiricisini açsın"),
            (Sub::AddonHyperTask, "Ctrl+Shift+Esc HyperTask'i açsın"),
            (Sub::LookContent, "Metinde satır numaraları"),
            (Sub::LookContent, "Metinde sözcük kaydırma"),
        ],
        _ => &[],
    }
}

// Some links point to Dock and desktop entries only available on Windows (#5071).
#[cfg(all(test, windows))]
mod tests {
    use super::related;
    use crate::settings_nav::{SUBS, Sub};

    /// The sub-page a setting is drawn on, read from the sources (the same way the placement tests read them): the Dock's and the
    /// desktop's entry tables, else the page functions of `settings_view` with their marks.
    fn sub_of_title(title: &str) -> Option<Sub> {
        if let Some(e) = crate::dock_page::entries().into_iter().find(|e| e.title == title) {
            return Some(e.section.sub());
        }
        if crate::desktop_page::entries().iter().any(|e| e.title == title) {
            return Some(Sub::Desktop);
        }
        let src = include_str!("settings_view.rs");
        // (the Look and feel page function puts each row in a group, `ag(AppearanceGroup::…)`, and a group is a sub-page)
        if let Some(sub) = sub_in_appearance(src, title) {
            return Some(sub);
        }
        // (an add-on's settings are on its page: the arm of `addons_page::addon_settings` they are drawn in)
        if let Some(sub) = sub_in_addon_settings(title) {
            return Some(sub);
        }
        let names: Vec<(String, Sub)> = SUBS.iter().map(|i| (format!("{:?}", i.sub), i.sub)).collect();
        let by_name = |n: &str| names.iter().find(|(s, _)| s == n).map(|x| x.1);
        for (func, home) in [
            ("general", Sub::GeneralLanguage),
            ("files", Sub::FilesView),
            ("advanced", Sub::GeneralBackup),
            ("look", Sub::LookWindow),
            ("layout", Sub::FilesLayout),
            ("quick_search_cards", Sub::HyperSearch),
            ("actions", Sub::Shortcuts),
            ("about", Sub::About),
        ] {
            let start = src.find(&format!("\nfn {func}(")).unwrap_or_else(|| panic!("fn {func}"));
            let end = src[start + 1..].find("\nfn ").map_or(src.len(), |e| start + 1 + e);
            let body = &src[start..end];
            let Some(at) = body.find(&format!("t!(\"{title}\")")) else { continue };
            let before = &body[..at];
            let mark = ["part_at(", "note_as("].iter().filter_map(|m| before.rfind(m)).max();
            return Some(match mark {
                Some(m) => {
                    let line = &before[m..];
                    let s = line.find("Sub::").expect("a mark names a sub") + 5;
                    by_name(&line[s..].chars().take_while(|c| c.is_alphanumeric()).collect::<String>()).expect("a known sub")
                }
                None => home,
            });
        }
        None
    }

    /// The add-on page a row of `addons_page::addon_settings` is on, by the add-on's arm named last before its title.
    fn sub_in_addon_settings(title: &str) -> Option<Sub> {
        let src = include_str!("addons_page.rs");
        let start = src.find("\nfn addon_settings(")?;
        let end = src[start + 1..].find("\nfn ").map_or(src.len(), |e| start + 1 + e);
        let body = &src[start..end];
        let at = body.find(&format!("t!(\"{title}\")"))?;
        let before = &body[..at];
        [
            ("crate::hyperdownload::ID =>", Sub::AddonHyperDownload),
            ("\"hypertask\" =>", Sub::AddonHyperTask),
            ("crate::ctx_menu::INALTERM =>", Sub::AddonInalterm),
            ("\"hypersnip\" =>", Sub::AddonHypersnip),
            ("crate::hyperdrive::ID =>", Sub::AddonHyperdrive),
        ]
        .iter()
        .filter_map(|(arm, sub)| before.rfind(arm).map(|i| (i, *sub)))
        .max_by_key(|x| x.0)
        .map(|x| x.1)
    }

    /// The sub-page of a row of `settings_view::appearance`, by the group named last before its title (`AppearanceGroup::sub`).
    fn sub_in_appearance(src: &str, title: &str) -> Option<Sub> {
        let start = src.find("\nfn appearance(")?;
        let end = src[start + 1..].find("\nfn ").map_or(src.len(), |e| start + 1 + e);
        let body = &src[start..end];
        let at = body.find(&format!("t!(\"{title}\")"))?;
        group_before(&body[..at])
    }

    /// The sub-page of the group of `settings_view::appearance` named last in `before`.
    fn group_before(before: &str) -> Option<Sub> {
        let g = before.rfind("ag(AppearanceGroup::")? + "ag(AppearanceGroup::".len();
        Some(match before[g..].split(')').next()? {
            "Theme" => Sub::AppearanceTheme,
            "Glass" => Sub::AppearanceGlass,
            "Text" => Sub::AppearanceText,
            "Window" | "WinIcons" => Sub::AppearanceWindow,
            "Tabs" => Sub::Tabs,
            "Toolbar" => Sub::AppearanceBars,
            "Sidebar" => Sub::AppearanceSidebar,
            "Files" => Sub::FilesView,
            "Preview" => Sub::FilesPreview,
            "Home" => Sub::AppearanceHome,
            _ => return None,
        })
    }

    #[test]
    fn every_related_setting_exists_where_it_points() {
        for info in &SUBS {
            for &(to, title) in related(info.sub) {
                assert_ne!(to, info.sub, "{:?} links to itself", info.sub);
                // (guard 10 of the design: a link goes to a page of the list; one this system leaves out, an add-on that is not
                // installed or the Dock on Linux, is not drawn: `settings_view::related_rows`)
                assert!(crate::settings_nav::info(to).ready, "{title} (linked from {:?}) is on a page that is not ready", info.sub);
                assert_eq!(sub_of_title(title), Some(to), "{title} (linked from {:?}) is not on {to:?}", info.sub);
                // (and its English is there: the link is drawn with the setting's own title)
                assert!(crate::i18n_en::EN.iter().any(|(k, _)| *k == title), "{title} has no English");
            }
        }
    }

    /// Every sub-page the scanned page functions draw `title` on, each place it is written (`sub_of_title` takes the first): the
    /// same title can be a row on its page and a word elsewhere, such as an item of the context menu's list, or the line that
    /// turns a setting on from the page that needs it (`needs_on`).
    fn subs_of_title(title: &str) -> Vec<Sub> {
        let src = include_str!("settings_view.rs");
        let key = format!("t!(\"{title}\")");
        let body_of = |func: &str| {
            let start = src.find(&format!("\nfn {func}(")).unwrap_or_else(|| panic!("fn {func}"));
            let end = src[start + 1..].find("\nfn ").map_or(src.len(), |e| start + 1 + e);
            &src[start..end]
        };
        let names: Vec<(String, Sub)> = SUBS.iter().map(|i| (format!("{:?}", i.sub), i.sub)).collect();
        let by_name = |n: &str| names.iter().find(|(s, _)| s == n).map(|x| x.1);
        let mut out: Vec<Sub> = sub_in_addon_settings(title).into_iter().collect();
        let body = body_of("appearance");
        for (at, _) in body.match_indices(&key) {
            if let Some(sub) = group_before(&body[..at]) {
                out.push(sub);
            }
        }
        for (func, home) in [
            ("general", Sub::GeneralLanguage),
            ("files", Sub::FilesView),
            ("advanced", Sub::GeneralBackup),
            ("look", Sub::LookWindow),
            ("layout", Sub::FilesLayout),
            ("quick_search_cards", Sub::HyperSearch),
            ("actions", Sub::Shortcuts),
            ("about", Sub::About),
        ] {
            let body = body_of(func);
            for (at, _) in body.match_indices(&key) {
                let before = &body[..at];
                let mark = ["part_at(", "note_as("].iter().filter_map(|m| before.rfind(m)).max();
                out.push(match mark {
                    Some(m) => {
                        let line = &before[m..];
                        let s = line.find("Sub::").expect("a mark names a sub") + 5;
                        by_name(&line[s..].chars().take_while(|c| c.is_alphanumeric()).collect::<String>()).expect("a known sub")
                    }
                    None => home,
                });
            }
        }
        out
    }

    /// The cross-check guard 2 lost in M25 (its reset lists are read from PLACEMENT now, so it compares PLACEMENT with itself): each
    /// labelled setting is drawn, in the page functions' source, on the page its reset and its `#id` go to (`sub_of_field`). The old
    /// page functions still draw every row, and a row drawn only on another page than its home's would be reset and found on a page
    /// that does not show it: the Address bar rows were such a pair until M25 moved them by hand. (Its title may stand on other pages
    /// too, as a word or a Turn on line: `subs_of_title`.)
    #[test]
    fn every_labelled_setting_is_drawn_on_its_home() {
        let dock = crate::dock_page::entries();
        let desktop = crate::desktop_page::entries();
        let mut checked = 0;
        let mut wrong = Vec::new();
        for &(field, title, _) in crate::settings_spec::LABELS {
            // (the Dock's and the desktop's rows are their tables', which `fields_on` and the Dock tests check)
            if dock.iter().any(|e| e.field == field) || desktop.iter().any(|e| e.field == field) {
                continue;
            }
            let Some(home) = crate::settings_reset::sub_of_field(field) else { continue };
            let drawn = subs_of_title(title);
            // (a title the scanned page functions do not draw: a page of its own module, which these marks do not reach)
            if drawn.is_empty() {
                continue;
            }
            checked += 1;
            if !drawn.contains(&home) {
                wrong.push(format!("{field} (\"{title}\"): drawn on {drawn:?}, its home is {home:?}"));
            }
        }
        assert!(wrong.is_empty(), "settings drawn away from their home:\n{}", wrong.join("\n"));
        assert!(checked > 150, "only {checked} labelled settings were found in the sources");
    }

    /// Guard 11 of the design (5.2) for Shortcuts everywhere, the mirror place of design 1.0 built so far (M20): the keys whose
    /// home is another page are links to that home, not second controls. So its own fields are reset by no other page, and no
    /// field of a linked key is reset (or drawn) here.
    #[test]
    fn the_shortcuts_everywhere_links_are_not_copies() {
        use crate::settings_reset::fields_on;
        let here = fields_on(Sub::ShortcutsGlobal);
        assert!(!here.is_empty(), "the page resets its fields");
        for sub in crate::settings_nav::SUBS.iter().map(|i| i.sub).filter(|s| *s != Sub::ShortcutsGlobal) {
            let fields = fields_on(sub);
            for f in &here {
                assert!(!fields.contains(f), "{f} is on Shortcuts everywhere and is reset by {sub:?} too");
            }
        }
        assert!(!here.contains(&"quick_search_keys"), "HyperSearch's key has its home on HyperSearch's page");
        for &(to, title) in related(Sub::ShortcutsGlobal) {
            assert_ne!(sub_of_title(title), Some(Sub::ShortcutsGlobal), "{title} is drawn on Shortcuts everywhere: a copy");
            assert_ne!(to, Sub::ShortcutsGlobal);
        }
    }
}
