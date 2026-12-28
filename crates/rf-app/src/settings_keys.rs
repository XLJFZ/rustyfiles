//! The settings that name the key of a command ("Text editor (F4)"). WHY (issue 6326): the key was fixed text, wrong once the
//! command had another shortcut, and nothing said that it can be changed, or where. The key a command has now stands beside such a
//! setting's title as a link to the command's row in Shortcuts in rustyfiles, and takes the old one's place in the setting's text.
//!
//! The texts themselves stay as they are, since the translations hang on them: the key is put in when the setting is drawn.

use crate::settings::Settings;

/// A key a setting's text names: the command it belongs to, and how the text writes it (German and French have names of their own
/// for some keys). A language that writes it in another way keeps its text; the link beside it is right in every language.
pub(crate) struct Key {
    pub action: &'static str,
    spelled: &'static [&'static str],
}

const RENAME: &[Key] = &[Key { action: "RenameItem", spelled: &["F2"] }];
const REOPEN_TAB: &[Key] = &[Key { action: "ReopenClosedTab", spelled: &["Ctrl+Shift+T", "Strg+Umschalt+T", "Ctrl+Maj+T"] }];

/// The settings, by title (Turkish source). Where the title ends with the key in brackets, the link stands in the brackets' place.
const ROWS: &[(&str, &[Key])] = &[
    ("Metin düzenleyici (F4)", &[Key { action: "EditFiles", spelled: &["F4"] }]),
    ("Araç çubuğunu göster (Ctrl+Shift+B)", &[Key { action: "ToggleToolbar", spelled: &["Ctrl+Shift+B"] }]),
    ("F2 birden çok öğeyi yerinde yeniden adlandırır", RENAME),
    ("F2 ile birkaç öğe yeniden adlandırılırken adın tamamı seçili gelir", RENAME),
    ("Aynı adı alan öğelerin numarası", RENAME),
    (
        "Silinenleri Geri Dönüşüm Kutusu'na taşı",
        &[
            Key {
                action: "DeleteItems",
                spelled: &[
                    "Delete", "Entf", "Supprimer", "Suprimeix", "Slet", "Slett", "Suprimir", "Elimina", "Eliminar", "Excluir", "Padam", "Dzēst", "Ștergere", "Fshi",
                    "წაშლა", "删除键",
                ],
            },
            Key {
                action: "DeletePermanently",
                spelled: &["Shift+Delete", "Umschalt+Entf", "Maj+Suppr", "Maj+Supr", "Shift+Slet", "Mayús+Suprimir", "Shift+Eliminar", "Shift+Padam", "Shift+Fshi"],
            },
        ],
    ),
    ("rustyfiles'ı yeniden başlatmak açık pencereyi öne getirsin", &[Key { action: "NewWindow", spelled: &["Ctrl+N", "Strg+N"] }]),
    ("Kayıtlı oturumlar bu pencerede açılsın", REOPEN_TAB),
    ("Kullanılmayan sekmeleri kapat", REOPEN_TAB),
];

/// The keys the setting `title` (as shown) names; empty for any other setting.
pub(crate) fn keys_of(title: &str) -> &'static [Key] {
    ROWS.iter().find(|(source, _)| crate::i18n::t(source) == title).map_or(&[], |(_, keys)| *keys)
}

/// What stands beside a setting's title for a command it names: the command's name in Shortcuts in rustyfiles, the keys it has now
/// as its row there shows them (both built-in ones: "Del / Ctrl+D"; `None` without a shortcut), and whether they are the user's own.
#[derive(Debug, PartialEq)]
pub(crate) struct Link {
    pub action: &'static str,
    pub label: &'static str,
    pub keys: Option<String>,
    pub own: bool,
}

/// The links of the setting `title`; none for a setting that names no key.
pub(crate) fn links_of(title: &str, s: &Settings) -> Vec<Link> {
    let keys = keys_of(title);
    if keys.is_empty() {
        return Vec::new();
    }
    let entries = crate::command_palette::shortcut_entries();
    keys.iter()
        .filter_map(|key| {
            let (label, built_in, _) = entries.iter().find(|(_, _, a)| a == key.action)?;
            let own = s.keybindings.keys_of(key.action);
            let none = own.map_or(built_in.is_empty(), crate::keymap_editor::is_cleared);
            let keys = (!none).then(|| crate::keymap_editor::row_keys(key.action, built_in, own));
            Some(Link { action: key.action, label, own: own.is_some() && keys.is_some(), keys })
        })
        .collect()
}

/// `title` without the key in brackets at its end, if it has one there.
pub(crate) fn without_bracket(title: &str) -> Option<&str> {
    let open = title.strip_suffix([')', '）'])?.rfind(['(', '（'])?;
    Some(title[..open].trim_end())
}

/// The title of a setting where no link stands beside it (the search's results, the Changed list, the Overview, "Turn on ‘…’"): with
/// the key its command has now. A title that names no key is given back as it is.
pub(crate) fn title_now(title: &str, s: &Settings) -> String {
    let keys = keys_of(title);
    match (keys, without_bracket(title)) {
        ([key], Some(name)) => match s.keybindings.keys_of(key.action) {
            None => title.to_string(),
            Some(own) if crate::keymap_editor::is_cleared(own) => name.to_string(),
            Some(own) => format!("{name} ({})", crate::keymap_editor::pretty(own)),
        },
        _ => text_now(title, keys, s),
    }
}

/// The description of the setting `title` with the keys of now. (One whose title has the key in brackets has a description of
/// another kind, the editor's path, which stays as it is.)
pub(crate) fn desc_now(title: &str, desc: &str, s: &Settings) -> String {
    if without_bracket(title).is_some() { desc.to_string() } else { text_now(desc, keys_of(title), s) }
}

/// `text` with the user's own shortcuts in place of the built-in ones it names. A command without a shortcut is named instead: the
/// menus and the command palette still have it.
pub(crate) fn text_now(text: &str, keys: &[Key], s: &Settings) -> String {
    with_keys(text, keys, &|action| {
        let own = s.keybindings.keys_of(action)?;
        if !crate::keymap_editor::is_cleared(own) {
            return Some(crate::keymap_editor::pretty(own));
        }
        crate::command_palette::shortcut_entries().into_iter().find(|(_, _, a)| a == action).map(|(label, ..)| format!("“{label}”"))
    })
}

fn with_keys(text: &str, keys: &[Key], now: &dyn Fn(&str) -> Option<String>) -> String {
    // (all places are found before any is written: a new key may be the old one of the next command)
    let mut places: Vec<(usize, usize, String)> = Vec::new();
    for key in keys {
        let Some(new) = now(key.action) else { continue };
        for old in key.spelled {
            places.extend(whole_keys(text, old).map(|at| (at, at + old.len(), new.clone())));
        }
    }
    places.sort_by_key(|p| p.0);
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (start, end, new) in places {
        out.push_str(&text[from..start]);
        out.push_str(&new);
        from = end;
    }
    out.push_str(&text[from..]);
    out
}

/// Where `text` names the keys `key`, and not longer ones that hold them ("Delete" in "Shift+Delete", "F1" in "F11"). Only Latin
/// letters count as part of a key's name: other scripts write their words right against it.
fn whole_keys<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = usize> + 'a {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '+';
    text.match_indices(key).map(|(at, _)| at).filter(move |&at| !text[..at].ends_with(part) && !text[at + key.len()..].starts_with(part))
}

#[cfg(test)]
mod tests {
    use super::{ROWS, desc_now, keys_of, links_of, text_now, title_now, without_bracket};
    use crate::settings::Settings;

    fn with(own: &[(&str, &str)]) -> Settings {
        let mut s = Settings::default();
        for (action, keys) in own {
            s.keybindings.record(keys, action);
        }
        s
    }

    const BIN: &str = "Silinenleri Geri Dönüşüm Kutusu'na taşı";

    #[test]
    fn a_text_keeps_its_keys_until_they_are_changed() {
        let text = "When off, Delete also deletes permanently, like Shift+Delete";
        let keys = super::ROWS.iter().find(|r| r.0 == BIN).unwrap().1;
        assert_eq!(text_now(text, keys, &Settings::default()), text);
        assert_eq!(text_now(text, keys, &with(&[("DeleteItems", "f9")])), "When off, F9 also deletes permanently, like Shift+Delete");
        assert_eq!(text_now(text, keys, &with(&[("DeletePermanently", "ctrl-f9")])), "When off, Delete also deletes permanently, like Ctrl+F9");
        // (another command's shortcut changes nothing here)
        assert_eq!(text_now(text, keys, &with(&[("NewTab", "f9")])), text);
    }

    /// One command gets the old key of the other: each place is replaced once.
    #[test]
    fn swapped_keys_are_not_replaced_twice() {
        let keys = super::ROWS.iter().find(|r| r.0 == BIN).unwrap().1;
        let swapped = with(&[("DeleteItems", "shift-delete"), ("DeletePermanently", "delete")]);
        assert_eq!(text_now("Delete, like Shift+Delete", keys, &swapped), "Shift+Delete, like Delete");
        assert_eq!(text_now("Shift+Delete と同じく Delete でも", keys, &swapped), "Delete と同じく Shift+Delete でも");
    }

    /// Words of other scripts stand right against the key, and German and French name some keys their own way.
    #[test]
    fn keys_are_found_in_other_languages() {
        let s = with(&[("ReopenClosedTab", "f9"), ("DeleteItems", "f9")]);
        let tabs = super::ROWS.iter().find(|r| r.1[0].action == "ReopenClosedTab").unwrap().1;
        assert_eq!(text_now("탭은 Ctrl+Shift+T를 눌러", tabs, &s), "탭은 F9를 눌러");
        assert_eq!(text_now("mit Strg+Umschalt+T zurück", tabs, &s), "mit F9 zurück");
        assert_eq!(text_now("avec Ctrl+Maj+T).", tabs, &s), "avec F9).");
        let bin = super::ROWS.iter().find(|r| r.0 == BIN).unwrap().1;
        // (as the translations have it; the key's own word of a language is not the verb beside it)
        for (text, now) in [
            ("Wenn aus, löscht Entf die Elemente ebenfalls endgültig, wie Umschalt+Entf", "Wenn aus, löscht F9 die Elemente ebenfalls endgültig, wie F8"),
            ("Désactivé : Supprimer efface aussi définitivement, comme Maj+Suppr", "Désactivé : F9 efface aussi définitivement, comme F8"),
            ("Si está desactivado, Suprimir también elimina de forma permanente, como Mayús+Suprimir", "Si está desactivado, F9 también elimina de forma permanente, como F8"),
            ("Når den er fra, sletter Slet også permanent, ligesom Shift+Slet", "Når den er fra, sletter F9 også permanent, ligesom F8"),
            ("Quando desativado, Eliminar também elimina permanentemente, como Shift+Eliminar", "Quando desativado, F9 também elimina permanentemente, como F8"),
            ("关闭时，删除键会像 Shift+Delete 一样永久删除", "关闭时，F9会像 F8 一样永久删除"),
        ] {
            assert_eq!(text_now(text, bin, &with(&[("DeleteItems", "f9"), ("DeletePermanently", "f8")])), now);
        }
    }

    /// The link says what the command's row on the Shortcuts page says: both built-in keys, the user's own, or that there is none.
    #[test]
    fn a_link_shows_the_keys_of_the_commands_row() {
        let shown = |s: &Settings| links_of(crate::i18n::t(BIN), s).into_iter().map(|l| (l.action, l.keys, l.own)).collect::<Vec<_>>();
        let permanently = ("DeletePermanently", Some("Shift+Del".to_string()), false);
        assert_eq!(shown(&Settings::default()), [("DeleteItems", Some("Del / Ctrl+D".to_string()), false), permanently.clone()]);
        assert_eq!(shown(&with(&[("DeleteItems", "f9")])), [("DeleteItems", Some("F9".to_string()), true), permanently.clone()]);
        let cleared = with(&[("DeleteItems", &crate::keymap_editor::cleared_key("DeleteItems"))]);
        assert_eq!(shown(&cleared), [("DeleteItems", None, false), permanently]);
        assert_eq!(links_of(crate::i18n::t(BIN), &cleared)[0].label, crate::i18n::t("Geri dönüşüm kutusuna taşı"));
        assert!(links_of("Word wrap", &cleared).is_empty());
    }

    #[test]
    fn a_description_follows_the_keys_and_a_path_does_not() {
        let s = with(&[("EditFiles", "f9"), ("ReopenClosedTab", "f8")]);
        assert_eq!(desc_now(crate::i18n::t("Kullanılmayan sekmeleri kapat"), "Ctrl+Shift+T opens it again.", &s), "F8 opens it again.");
        assert_eq!(desc_now(crate::i18n::t("Metin düzenleyici (F4)"), r"C:\Tools\F4\edit.exe", &s), r"C:\Tools\F4\edit.exe");
        assert_eq!(desc_now("Word wrap", "Ctrl+Shift+T", &s), "Ctrl+Shift+T");
    }

    #[test]
    fn a_title_with_the_key_in_brackets_shows_the_key_of_now() {
        let title = crate::i18n::t("Metin düzenleyici (F4)");
        let name = without_bracket(title).unwrap();
        assert!(!name.contains("F4") && !name.is_empty(), "{name}");
        assert_eq!(title_now(title, &Settings::default()), title);
        assert_eq!(title_now(title, &with(&[("EditFiles", "ctrl-e")])), format!("{name} (Ctrl+E)"));
        let cleared = with(&[("EditFiles", &crate::keymap_editor::cleared_key("EditFiles"))]);
        assert_eq!(title_now(title, &cleared), name);
        assert_eq!(without_bracket("文本编辑器（F4）"), Some("文本编辑器"));
        assert_eq!(without_bracket("Word wrap"), None);
        // (a bracket that is no key stays: only the settings of the table are changed)
        assert_eq!(title_now("Inal Sans (recommended)", &cleared), "Inal Sans (recommended)");
    }

    #[test]
    fn a_command_without_a_shortcut_is_named_instead() {
        let keys = keys_of(crate::i18n::t("F2 birden çok öğeyi yerinde yeniden adlandırır"));
        let cleared = with(&[("RenameItem", &crate::keymap_editor::cleared_key("RenameItem"))]);
        let label = crate::i18n::t("Yeniden adlandır");
        assert_eq!(text_now("F2 renames several items in place", keys, &cleared), format!("“{label}” renames several items in place"));
    }

    /// Each setting of the table is drawn with its link, names the keys the table says, and leads to one row of the Shortcuts page.
    #[test]
    fn every_setting_of_the_table_is_drawn_with_its_link() {
        let src = include_str!("settings_view.rs");
        let entries = crate::command_palette::shortcut_entries();
        for (title, keys) in ROWS {
            let at = src.match_indices(&format!("t!(\"{title}\")")).map(|m| m.0).find(|&at| {
                let before = &src[..at];
                before.rfind("key_card(").is_some_and(|k| before[k..].lines().count() <= 5 && !before[k..].contains(';'))
            });
            let at = at.unwrap_or_else(|| panic!("{title} is not drawn with key_card"));
            let texts: String = src[at..].lines().take(3).collect();
            for key in *keys {
                assert!(super::whole_keys(&texts, key.spelled[0]).next().is_some(), "{title} does not name {}", key.spelled[0]);
                let (label, built_in, _) = entries.iter().find(|(_, _, a)| a == key.action).unwrap_or_else(|| panic!("{} has no row", key.action));
                assert_eq!(built_in.replace("Del", "Delete"), key.spelled[0], "{title} names another key than {} has", key.action);
                // (the row is marked by its name)
                assert_eq!(entries.iter().filter(|(l, ..)| l == label).count(), 1, "two commands are called {label}");
            }
        }
    }
}
