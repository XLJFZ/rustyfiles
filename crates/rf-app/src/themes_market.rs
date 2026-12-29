//! The themes of the Add-ons store: `themes.json` in rustyfiles' own repository lists themes (a `theme.toml` each, see `themes.rs` and
//! `docs/themes.md`), and one click brings one into the themes folder. Like the add-ons' list, nothing is downloaded until the user
//! clicks, and a file whose SHA-256 is not the listed one is not written.
//!
//! `RUSTYFILES_THEMES_MANIFEST` names another list (a URL, or a file path) for testing.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::addons::{FileRef, Maker};

pub const MANIFEST_URL: &str = "https://raw.githubusercontent.com/gelenmedya/rustyfiles/main/themes.json";

/// A `theme.toml` is a few KB of colours: a download that goes past this is not one, and is stopped.
const MAX_FILE: u64 = 256 * 1024;
/// The theme list's size limit: the list is about 1.2 MB with its 1951 themes, so 8 MB leaves room to grow (it was read with the
/// add-on list's 1 MB and came out cut).
const MAX_LIST: u64 = 8 << 20;

#[derive(Clone, Debug, Deserialize)]
pub struct ThemeList {
    pub themes: Vec<ThemeInfo>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ThemeInfo {
    /// Becomes the folder's name in the themes folder: plain letters, digits, `-` and `_`.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: Option<String>,
    /// "rustyfiles" or "community" (missing: rustyfiles).
    #[serde(default)]
    pub by: Option<String>,
    /// "dark" or "light": the side the theme leads with, for the store's Dark / Light filter (missing: both).
    #[serde(default)]
    pub appearance: Option<String>,
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// Optional per-locale store descriptions; old manifests continue to show their English description.
    #[serde(default)]
    pub locales: std::collections::BTreeMap<String, ThemeLocaleText>,
    /// Two or three `#RRGGBB` colours of the theme, drawn as its preview strip.
    #[serde(default)]
    pub colors: Vec<String>,
    /// Optional inline thumbnail; the catalogue never needs a second request per card.
    #[serde(default)]
    pub preview: Option<String>,
    /// A single theme.toml or a complete .zip.
    pub file: FileRef,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ThemeLocaleText {
    #[serde(default)]
    pub description: Option<String>,
}

impl ThemeInfo {
    /// Prefer a curated locale (exact, then language-only), then translate the generated Zed description.
    pub fn description_for(&self, lang: &str, zed_template: &str) -> String {
        let tag = lang.trim().replace('_', "-");
        let lower = tag.to_ascii_lowercase();
        let language = lower.split('-').next().unwrap_or("");
        let pick = |code: &str| self.locales.iter().find(|(key, _)| key.eq_ignore_ascii_case(code))
            .and_then(|(_, entry)| entry.description.as_deref()).filter(|text| !text.trim().is_empty());
        let localized = pick(&tag).or_else(|| {
            if language == "zh" {
                let hant = ["-tw", "-hk", "-mo", "-hant"].iter().any(|s| lower.contains(s));
                return pick(if hant { "zh-Hant" } else { "zh-Hans" });
            }
            if language.is_empty() {
                return None;
            }
            pick(language).or_else(|| self.locales.iter().find_map(|(key, entry)| {
                key.split(['-', '_']).next().filter(|p| p.eq_ignore_ascii_case(language))
                    .and_then(|_| entry.description.as_deref()).filter(|text| !text.trim().is_empty())
            }))
        });
        if let Some(text) = localized {
            return text.to_string();
        }
        // The generated sentence needs just one translation (PR 6712), not a copy for each theme.
        // Match the whole source description and preserve the author exactly; other descriptions remain untouched.
        if let Some(author) = self.author.as_deref().filter(|author| !author.trim().is_empty()) {
            if self.description.strip_prefix("Zed theme by ") == Some(author) && zed_template.matches("{author}").count() == 1 {
                return zed_template.replace("{author}", author);
            }
        }
        self.description.clone()
    }

    pub fn maker(&self) -> Maker {
        Maker::parse(self.by.as_deref())
    }
}

/// Reads the list (blocking: call it off the UI thread).
pub fn fetch_list() -> Result<ThemeList, String> {
    let from = std::env::var("RUSTYFILES_THEMES_MANIFEST").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| MANIFEST_URL.to_string());
    serde_json::from_slice(&crate::addons::read_source_max(&from, MAX_LIST)?).map_err(|e| e.to_string())
}

/// Whether an id may become a folder name (it was read from a list on the internet).
pub(crate) fn valid_id(id: &str) -> bool {
    id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && rf_core::rename::validate(id).is_ok()
}

/// Whether the theme `id` is in the themes folder `root`.
pub fn installed_in(root: &Path, id: &str) -> bool {
    valid_id(id) && root.join(id).join("theme.toml").is_file()
}

/// Brings `info`'s `theme.toml` into `<root>\<id>\`: downloaded, checked against the list's SHA-256, read as a theme (a file that
/// holds no colour is not one) and only then written. Blocking.
pub fn install_in(root: &Path, info: &ThemeInfo, cancelled: &dyn Fn() -> bool) -> Result<PathBuf, String> {
    if !valid_id(&info.id) {
        return Err(crate::i18n::tx("the list names a theme id that is no plain name: {detail}", "the list names a theme id that is no plain name: {detail}").replace("{detail}", &format!("{:?}", info.id)));
    }
    std::fs::create_dir_all(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let tmp = root.join(format!(".{}.download", info.id));
    let seen = std::cell::Cell::new(0u64);
    let bundle = info.file.url.to_ascii_lowercase().split(['?', '#']).next().is_some_and(|s| s.ends_with(".zip"));
    let limit = if bundle { 64 << 20 } else { MAX_FILE };
    let got = crate::addons::download(&info.file.url, &tmp, 0, &|n| seen.set(n), &|| cancelled() || seen.get() > limit);
    let result = got.and_then(|sha| {
        if seen.get() > limit {
            return Err(crate::i18n::tx("the file is far larger than a theme file: it was not installed", "the file is far larger than a theme file: it was not installed").to_string());
        }
        if !sha.eq_ignore_ascii_case(info.file.sha256.trim()) {
            return Err(crate::i18n::tx("the download is not the file the list names (its SHA-256 differs): it was not installed", "the download is not the file the list names (its SHA-256 differs): it was not installed").to_string());
        }
        if bundle {
            return crate::theme_bundle::install(&tmp, root, &info.id, cancelled).map_err(|e| e.to_string());
        }
        let bytes = std::fs::read(&tmp).map_err(|e| e.to_string())?;
        let text = crate::themes::toml_text(&bytes).ok_or(crate::i18n::tx("theme.toml is not text", "theme.toml is not text"))?;
        if !crate::themes::parse(&text)?.has_overrides() {
            return Err(crate::i18n::tx("theme.toml has no valid colour or font setting", "theme.toml has no valid colour or font setting").to_string());
        }
        let folder = root.join(&info.id);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        std::fs::write(folder.join("theme.toml"), &bytes).map_err(|e| e.to_string())?;
        Ok(folder)
    });
    let _ = std::fs::remove_file(&tmp);
    result.map_err(|e| if e == "cancelled" && seen.get() > limit { crate::i18n::tx("the file is far larger than a theme file: it was not installed", "the file is far larger than a theme file: it was not installed").to_string() } else { e })
}

/// Removes the theme folder `id` from `root`. Blocking.
pub fn remove_in(root: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err(crate::i18n::tx("no such theme", "no such theme").into());
    }
    let folder = root.join(id);
    if !folder.exists() {
        return Ok(());
    }
    std::fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha_of(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rf-themes-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn who_made_a_theme_defaults_to_rustyfiles() {
        let list: ThemeList = serde_json::from_str(
            r##"{"themes":[{"id":"a","name":"A","version":"1","file":{"url":"u","sha256":"s"}},
                          {"id":"b","name":"B","version":"1","by":"community","author":"chip","colors":["#000000","#ffffff"],"file":{"url":"u","sha256":"s"}}]}"##,
        )
        .unwrap();
        assert_eq!(list.themes[0].maker(), Maker::Rustyfiles);
        assert_eq!(list.themes[1].maker(), Maker::Community);
        assert_eq!(list.themes[1].author.as_deref(), Some("chip"));
        assert_eq!(list.themes[1].colors.len(), 2);
    }

    #[test]
    fn a_theme_description_uses_the_active_locale_and_falls_back_to_english() {
        let list: ThemeList = serde_json::from_str(
            r#"{"themes":[{"id":"a","name":"A","author":"Lee","version":"1","description":"English description","file":{"url":"u","sha256":"s"},
                          "locales":{"ko-KR":{"description":"한국어 설명"},"fr":{"description":"Description française"},"es":{"description":"   "},"de":{}}},
                         {"id":"b","name":"B","version":"1","description":"Legacy English","file":{"url":"u","sha256":"s"}}]}"#,
        ).unwrap();
        let theme = &list.themes[0];
        assert_eq!(theme.description_for("ko-KR", "Zed theme by {author}"), "한국어 설명");
        assert_eq!(theme.description_for("KO_kr", "Zed theme by {author}"), "한국어 설명");
        assert_eq!(theme.description_for("fr-FR", "Zed theme by {author}"), "Description française");
        for lang in ["en-US", "es", "de", "ja-JP", ""] {
            assert_eq!(theme.description_for(lang, "Zed theme by {author}"), "English description");
        }
        assert_eq!(list.themes[1].description_for("ko-KR", "Zed theme by {author}"), "Legacy English");
        assert_eq!(theme.name, "A");
        assert_eq!(theme.author.as_deref(), Some("Lee"));
    }

    #[test]
    fn a_generated_zed_description_is_translated_once_without_changing_the_author() {
        let list: ThemeList = serde_json::from_str(
            r#"{"themes":[{"id":"a","name":"A","author":"Lee {author} / 김","version":"1","description":"Zed theme by Lee {author} / 김","file":{"url":"u","sha256":"s"}},
                         {"id":"b","name":"B","author":"Lee","version":"1","description":"Zed theme by Lee with brighter colors","file":{"url":"u","sha256":"s"}},
                         {"id":"c","name":"C","version":"1","description":"Zed theme by Lee","file":{"url":"u","sha256":"s"}},
                         {"id":"d","name":"D","author":"  ","version":"1","description":"Zed theme by   ","file":{"url":"u","sha256":"s"}},
                         {"id":"e","name":"E","author":"Lee","version":"1","description":"Zed theme by Lee","file":{"url":"u","sha256":"s"},"locales":{"ko-KR":{"description":"직접 작성한 설명"}}},
                         {"id":"f","name":"F","author":"Lee","version":"1","description":"Zed theme by Kim","file":{"url":"u","sha256":"s"}}]}"#,
        ).unwrap();
        let t = "{author} 님이 만든 Zed 테마";
        let themes = &list.themes;
        assert_eq!(themes[0].description_for("ko-KR", t), "Lee {author} / 김 님이 만든 Zed 테마");
        assert_eq!(themes[0].description_for("en-GB", "Zed theme by {author}"), themes[0].description);
        assert_eq!(themes[0].description_for("ko-KR", "bad template"), themes[0].description);
        assert_eq!(themes[0].description_for("ko-KR", "{author} {author}"), themes[0].description);
        assert_eq!(themes[1].description_for("ko-KR", t), themes[1].description);
        assert_eq!(themes[2].description_for("ko-KR", t), themes[2].description);
        assert_eq!(themes[3].description_for("ko-KR", t), themes[3].description);
        assert_eq!(themes[4].description_for("ko-KR", t), "직접 작성한 설명");
        assert_eq!(themes[5].description_for("ko-KR", t), themes[5].description);
        let mut variant = themes[0].clone();
        variant.locales.insert("ko-KR".into(), ThemeLocaleText { description: Some("한국어 설명".into()) });
        variant.locales.insert("zh-Hans".into(), ThemeLocaleText { description: Some("简体".into()) });
        variant.locales.insert("zh-Hant".into(), ThemeLocaleText { description: Some("繁體".into()) });
        assert_eq!(variant.description_for("ko", t), "한국어 설명");
        assert_eq!(variant.description_for("zh-CN", t), "简体");
        assert_eq!(variant.description_for("zh_TW", t), "繁體");
        variant.locales.remove("zh-Hant");
        assert_eq!(variant.description_for("zh-TW", "Zed theme by {author}"), variant.description);
    }

    #[test]
    fn the_generated_zed_template_has_turkish_source_and_english_fallback() {
        let theme: ThemeInfo = serde_json::from_str(r#"{"id":"a","name":"A","version":"1","author":"Lee {author}","description":"Zed theme by Lee {author}","file":{"url":"u","sha256":"s"}}"#).unwrap();
        let before = rf_i18n::active();
        rf_i18n::set(rf_i18n::Lang::Tr);
        assert_eq!(theme.description_for(rf_i18n::active().code(), crate::t!("{author} tarafından yapılan Zed teması")), "Lee {author} tarafından yapılan Zed teması");
        rf_i18n::set(rf_i18n::Lang::En);
        assert_eq!(theme.description_for(rf_i18n::active().code(), crate::t!("{author} tarafından yapılan Zed teması")), "Zed theme by Lee {author}");
        rf_i18n::set(before);
    }

    #[test]
    fn all_generated_zed_catalog_entries_keep_their_author_when_translated() {
        let list: ThemeList = serde_json::from_slice(&std::fs::read(repo_root().join("themes.json")).unwrap()).unwrap();
        let mut count = 0;
        for theme in &list.themes {
            if let Some(author) = theme.author.as_deref() {
                if theme.description.strip_prefix("Zed theme by ") == Some(author) {
                    let mut generated = theme.clone();
                    generated.locales.clear();
                    assert_eq!(generated.description_for("en-GB", "Zed theme by {author}"), theme.description);
                    assert_eq!(generated.description_for("ko-KR", "{author} 님이 만든 Zed 테마"), format!("{author} 님이 만든 Zed 테마"));
                    count += 1;
                }
            }
        }
        assert!(count > 0);
    }

    /// Every theme the list names is in the repository, and the SHA-256 in the list is that file's. A bundle is a `.zip`
    /// in the theme's folder; it must install and carry both palettes. The hashes must be written again whenever a theme
    /// file changes (`Get-FileHash -Algorithm SHA256 themes\<id>\theme.toml` or the bundle's `.zip`).
    #[test]
    fn every_listed_theme_is_in_the_repository_with_its_sha256() {
        let bytes = std::fs::read(repo_root().join("themes.json")).unwrap();
        assert!((bytes.len() as u64) < MAX_LIST / 2, "the list nears the size the app reads: raise MAX_LIST");
        let list: ThemeList = serde_json::from_slice(&bytes).unwrap();
        assert!(!list.themes.is_empty());
        for t in &list.themes {
            assert!(valid_id(&t.id), "{}", t.id);
            // (ours sit in themes\<id>, the community's converted ones in themes\zed\<id>)
            let rel = if t.maker() == Maker::Community { format!("zed/{}", t.id) } else { t.id.clone() };
            let base = format!("https://raw.githubusercontent.com/gelenmedya/rustyfiles/main/themes/{rel}");
            assert!(t.appearance.as_deref().is_none_or(|a| a == "dark" || a == "light"), "{}: appearance", t.id);
            let theme = if t.file.url.ends_with(".zip") {
                let prefix = format!("{base}/");
                let name = t.file.url.strip_prefix(prefix.as_str()).unwrap_or_else(|| panic!("{}: bundle outside its theme folder", t.id));
                assert!(!name.contains('/') && name.ends_with(".zip") && name.len() > 4, "{}: bundle name", t.id);
                let file = repo_root().join("themes").join(&rel).join(name);
                let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", t.id));
                assert_eq!(sha_of(&bytes), t.file.sha256, "{}: the list's SHA-256 is not the file's", t.id);
                let root = scratch(&format!("listed-{}", t.id));
                let folder = crate::theme_bundle::install(&file, &root, &t.id, &|| false).unwrap_or_else(|e| panic!("{}: the bundle does not install: {e}", t.id));
                let text = crate::themes::toml_text(&std::fs::read(folder.join("theme.toml")).unwrap()).unwrap();
                let theme = crate::themes::parse(&text).unwrap();
                let _ = std::fs::remove_dir_all(&root);
                theme
            } else {
                assert_eq!(t.file.url, format!("{base}/theme.toml"));
                let bytes = std::fs::read(repo_root().join("themes").join(&rel).join("theme.toml")).unwrap_or_else(|e| panic!("{}: {e}", t.id));
                assert_eq!(sha_of(&bytes), t.file.sha256, "{}: the list's SHA-256 is not the file's", t.id);
                crate::themes::parse(&crate::themes::toml_text(&bytes).unwrap()).unwrap()
            };
            assert!(theme.has_both_palettes(), "{}: both tables", t.id);
            assert!((2..=3).contains(&t.colors.len()), "{}: the preview strip", t.id);
            assert!(t.colors.iter().all(|c| crate::themes::parse_hex(c).is_some()), "{}", t.id);
        }
    }

    /// A community theme is somebody else's work: its licence travels with it (a LICENSE next to its theme.toml), with where it came
    /// from, and the list names its author.
    #[test]
    fn every_community_theme_has_its_licence_and_source_next_to_it() {
        let list: ThemeList = serde_json::from_slice(&std::fs::read(repo_root().join("themes.json")).unwrap()).unwrap();
        for t in list.themes.iter().filter(|t| t.maker() == Maker::Community) {
            let dir = repo_root().join("themes").join("zed").join(&t.id);
            let lic = std::fs::read_to_string(dir.join("LICENSE")).unwrap_or_else(|e| panic!("{}: no LICENSE: {e}", t.id));
            assert!(lic.to_lowercase().contains("permission is hereby granted"), "{}: LICENSE is not the MIT text", t.id);
            assert!(dir.join("SOURCE.txt").is_file(), "{}: no SOURCE.txt", t.id);
            assert!(t.author.as_deref().is_some_and(|a| !a.trim().is_empty()), "{}: no author", t.id);
        }
    }

    #[test]
    fn theme_download_distinguishes_a_cancel_from_an_oversized_file() {
        let base = scratch("cancel-or-size");
        let src = base.join("src.toml");
        std::fs::write(&src, vec![b'x'; MAX_FILE as usize + 1]).unwrap();
        let root = base.join("themes");
        let info: ThemeInfo = serde_json::from_value(serde_json::json!({
            "id": "demo", "name": "Demo", "version": "1",
            "file": {"url": src.display().to_string(), "sha256": "00".repeat(32), "size": 0}
        })).unwrap();
        assert_eq!(install_in(&root, &info, &|| true).unwrap_err(), "cancelled");
        let error = install_in(&root, &info, &|| false).unwrap_err();
        assert_eq!(error, crate::i18n::tx("the file is far larger than a theme file: it was not installed", "the file is far larger than a theme file: it was not installed"));
        assert!(!installed_in(&root, "demo"));
        assert!(!root.join(".demo.download").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_theme_is_installed_only_when_its_sha256_is_right_and_removed_whole() {
        let base = scratch("install");
        let src = base.join("src.toml");
        std::fs::write(&src, "[dark]\naccent = \"#3DD6C6\"\n").unwrap();
        let bytes = std::fs::read(&src).unwrap();
        let root = base.join("themes");
        let mut info = ThemeInfo {
            id: "demo".into(),
            name: "Demo".into(),
            author: None,
            by: None,
            appearance: None,
            version: "1".into(),
            description: String::new(),
            locales: Default::default(),
            colors: vec![],
            preview: None,
            file: FileRef { url: src.display().to_string(), sha256: "00".repeat(32), size: 0 },
        };
        let err = install_in(&root, &info, &|| false).unwrap_err();
        assert!(err.contains("SHA-256"), "{err}");
        assert!(!installed_in(&root, "demo"), "nothing is written from a wrong file");
        assert!(!root.join(".demo.download").exists(), "and nothing is left over");
        info.file.sha256 = sha_of(&bytes).to_uppercase();
        let folder = install_in(&root, &info, &|| false).unwrap();
        assert_eq!(std::fs::read(folder.join("theme.toml")).unwrap(), bytes);
        assert!(installed_in(&root, "demo"));
        remove_in(&root, "demo").unwrap();
        assert!(!installed_in(&root, "demo"));
        // Typography alone is enough for a theme.
        let typography = b"font = 'Inal Sans'\ntext_percent = 112\n";
        std::fs::write(&src, typography).unwrap();
        info.file.sha256 = sha_of(typography);
        let folder = install_in(&root, &info, &|| false).unwrap();
        assert!(crate::themes::load(&folder, "demo").has_overrides());
        remove_in(&root, "demo").unwrap();
        // a file that is no theme is refused even when it is the listed one
        std::fs::write(&src, "this is not toml [").unwrap();
        info.file.sha256 = sha_of(&std::fs::read(&src).unwrap());
        assert!(install_in(&root, &info, &|| false).is_err());
        assert!(!installed_in(&root, "demo"));
        // an id that climbs out of the folder is refused
        info.id = "..".into();
        assert!(install_in(&root, &info, &|| false).is_err());
        assert!(remove_in(&root, r"..\x").is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
