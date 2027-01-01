//! DirectLook ayarları: kendi dosyası `directlook.toml` (rustyfiles'ın `settings.toml`'u ile iki
//! süreç birbirinin değişikliğini ezmesin diye ayrı). Her değişiklik diskten taze okunur, üzerine
//! yazılır, kaydedilir.

use crate::t;
use std::path::{Path, PathBuf};

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

use crate::settings::{LookBackdrop, LookImageTheme};

/// DirectLook ayarları (varsayılanlar QuickLook'unkiler).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookSettings {
    /// Explorer ve masaüstünde de Boşluk ile önizleme (sistem geneli klavye kancası).
    pub look_system_wide: bool,
    /// QuickLook.exe çalışırken de sistem geneli kısayolu aç.
    pub look_ignore_quicklook: bool,
    pub look_tray_icon: bool,
    pub look_backdrop: LookBackdrop,
    /// Arka plan rengi (0xRRGGBB), `None` = arka plan olduğu gibi.
    pub look_backdrop_color: Option<u32>,
    pub look_topmost: bool,
    /// The one-time switch of "Keep on top" to off has been made (see `load`).
    pub look_topmost_settled: bool,
    pub look_show_in_taskbar: bool,
    /// Boşluğu basılı tutup bırakınca kapan.
    pub look_hold_to_close: bool,
    pub look_close_on_lost_focus: bool,
    /// The keys of the shown viewer (a video's K, J, L) work while the keyboard is still in rustyfiles' list. Off: there they are letters
    /// that look for a name.
    pub look_keys_from_list: bool,
    pub look_show_reload: bool,
    pub look_auto_reload: bool,
    /// Another file shown in the open window gives it that file's size (off; issue 4759). Off: the window keeps its size (PR 1773).
    pub look_fit_each_file: bool,
    pub look_focus_on_open: bool,
    pub look_focus_text_on_open: bool,
    pub look_transition: bool,
    pub look_software_render: bool,
    /// true: yalnız `look_ext_allowlist`'teki uzantılar; false: `look_ext_blocklist` dışındakiler.
    pub look_ext_allow_mode: bool,
    pub look_ext_allowlist: String,
    pub look_ext_blocklist: String,
    pub look_image_theme: LookImageTheme,
    /// Hide the dark border padding around PDF pages in DirectLook (issue 1838).
    pub look_pdf_borderless: bool,
    pub look_svg_web: bool,
    /// 3D models of the types rustyfiles does not draw itself are shown by F3D, where it is installed (`crate::f3d`). Off by default:
    /// it is another program, and keeps a processor core busy while it is open.
    pub look_f3d: bool,
    pub look_loop: bool,
    /// Start video previews without audio.
    pub look_muted: bool,
    pub look_volume: f32,
    pub look_text_line_numbers: bool,
    pub look_text_wrap: bool,
    pub look_text_detect_format: bool,
    pub look_text_font: String,
    pub look_text_font_size: f32,
}

impl Default for LookSettings {
    fn default() -> Self {
        Self {
            look_system_wide: false,
            look_ignore_quicklook: false,
            look_tray_icon: true,
            look_backdrop: LookBackdrop::Mica,
            look_backdrop_color: None,
            look_topmost: false,
            look_topmost_settled: true,
            look_show_in_taskbar: false,
            look_hold_to_close: true,
            look_close_on_lost_focus: false,
            look_keys_from_list: false,
            look_show_reload: false,
            look_auto_reload: false,
            look_fit_each_file: false,
            look_focus_on_open: false,
            look_focus_text_on_open: false,
            look_transition: true,
            look_software_render: false,
            look_ext_allow_mode: false,
            look_ext_allowlist: String::new(),
            look_ext_blocklist: ".insv".into(),
            look_image_theme: LookImageTheme::Dark,
            look_pdf_borderless: false,
            look_svg_web: true,
            look_f3d: false,
            look_loop: false,
            look_muted: false,
            look_volume: 1.0,
            look_text_line_numbers: true,
            look_text_wrap: true,
            look_text_detect_format: true,
            look_text_font: String::new(),
            look_text_font_size: 14.0,
        }
    }
}

impl Global for LookSettings {}

pub fn path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join("directlook.toml"))
}

impl LookSettings {
    /// DirectLook has work of its own without rustyfiles: the Space key in Explorer and on the desktop. Without it, it leaves when
    /// rustyfiles does (issue 440: it stayed, idle, holding 200 MB). Its tray icon is no reason to stay: it is on by default, and
    /// only shows while DirectLook runs anyway.
    pub fn stays_alone(&self) -> bool {
        self.look_system_wide
    }

    pub fn load() -> LookSettings {
        let Some(p) = path() else { return LookSettings::default() };
        let mut s = LookSettings::load_from(&p);
        // Keep on top is off by default now, as Quick Look on the Mac goes behind when another app comes forward. A file from before had it on by default for everyone: it is turned off once; turned on
        // again after that, it stays on.
        if !s.look_topmost_settled {
            s.look_topmost = false;
            s.look_topmost_settled = true;
            if p.exists() {
                // (a settings file that cannot be written is logged by `save_to`; the settings in memory are right either way)
                let _ = s.save_to(&p);
            }
        }
        s
    }

    pub fn load_from(p: &Path) -> LookSettings {
        match rf_core::read_config(p) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                log::warn!("directlook.toml: {e}");
                LookSettings::default()
            }),
            Err(_) => LookSettings::default(),
        }
    }

    pub fn save(&self) {
        if let Some(p) = path() {
            let _ = self.save_to(&p);
        }
    }

    /// Yaz-sonra-yeniden-adlandır (yarım dosya kalmaz). A failure is logged with the file and given back (issue 1857: a portable copy
    /// under Program Files could not write here, and every switch of the page went back without a word).
    pub fn save_to(&self, p: &Path) -> std::io::Result<()> {
        static LOCK: parking_lot::Mutex<u64> = parking_lot::Mutex::new(0);
        let mut n = LOCK.lock();
        *n += 1;
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = p.with_extension(format!("toml.{}.{}.tmp", std::process::id(), *n));
        let r = (|| {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&tmp, text)?;
            std::fs::rename(&tmp, p).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
        })();
        if let Err(e) = &r {
            log::warn!("directlook settings: cannot write {}: {e}", p.display());
        }
        r
    }
}

/// Ayarı değiştirir: diskteki güncel hâli okunur (öteki süreç de yazmış olabilir), değişiklik
/// uygulanır, kaydedilir; bu süreçteki kopya güncellenir.
pub fn update(cx: &mut App, f: impl FnOnce(&mut LookSettings)) {
    let mut s = LookSettings::load();
    f(&mut s);
    let failed = path().and_then(|p| s.save_to(&p).err().map(|e| (p, e)));
    cx.set_global(s);
    cx.refresh_windows();
    // (the page reads the file again, so a change that was not written seems to do nothing: say why)
    if let Some((p, e)) = failed {
        let text = format!("{}\n\n{}: {e}", t!("DirectLook ayarları kaydedilemedi. Taşınabilir sürüm, yazılabilir bir klasörde olmalı (Program Files'ın dışında)."), p.display());
        if let Some(w) = cx.active_window() {
            let _ = w.update(cx, |_, window, cx| crate::prompt::notice(t!("DirectLook"), text, window, cx));
        }
    }
}

/// Bu süreçteki kopya (yoksa diskten okunur).
pub fn get(cx: &mut App) -> &LookSettings {
    if cx.try_global::<LookSettings>().is_none() {
        cx.set_global(LookSettings::load());
    }
    cx.global::<LookSettings>()
}

impl LookSettings {
    pub(super) fn focus_for_viewer(&self, viewer: &str, path: &Path) -> bool {
        self.look_focus_on_open || (self.look_focus_text_on_open && match viewer {
            "text" | "email" => true,
            "markdown" => super::viewer::Probe::ext_of(path) != "ipynb",
            // The document viewer also renders spreadsheets, slides and binary summaries.
            "document" => matches!(super::viewer::Probe::ext_of(path).as_str(), "docx" | "odt" | "rtf" | "epub"),
            _ => false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{LookSettings, Path};
    use crate::look::viewer::{Probe, pick};

    #[test]
    fn defaults_follow_quicklook() {
        let s = LookSettings::default();
        assert!(!s.look_topmost && !s.look_system_wide && !s.look_fit_each_file && !s.look_keys_from_list && s.look_hold_to_close && s.look_transition && !s.look_focus_on_open);
        assert_eq!(s.look_ext_blocklist, ".insv");
        assert_eq!(s.look_volume, 1.0);
        assert!(!s.look_muted);
        assert!(!s.look_focus_text_on_open);
    }

    #[test]
    fn text_focus_is_scoped_to_supported_previews() {
        let mut s = LookSettings::default();
        let zip: &[u8] = b"PK\x03\x04";
        let text: &[u8] = b"sample text";
        for (name, head, text_focus) in [
            ("a.txt", text, true), ("a.py", text, true), ("a.log", text, true),
            ("a.json", text, true), ("a.yaml", text, true), ("a.ini", text, true),
            ("a.md", text, true), ("a.DOCX", zip, true), ("a.odt", zip, true),
            ("a.rtf", b"{\\rtf1 sample", true), ("a.epub", zip, true), ("a.eml", text, true),
            ("a.xlsx", zip, false), ("a.pptx", zip, false), ("a.ods", zip, false),
            ("a.csv", text, false), ("a.tsv", text, false), ("a.pdf", b"%PDF-", false),
            ("a.png", b"\x89PNG\r\n\x1a\n", false), ("a.ipynb", text, false),
        ] {
            let path = Path::new(name);
            let probe = Probe { path: path.into(), ext: Probe::ext_of(path), head: head.to_vec(), is_dir: false, exists: true };
            let viewer = pick(&probe).name();
            s.look_focus_on_open = false;
            s.look_focus_text_on_open = false;
            assert!(!s.focus_for_viewer(viewer, path), "{name}");
            s.look_focus_text_on_open = true;
            assert_eq!(s.focus_for_viewer(viewer, path), text_focus, "{name} ({viewer})");
            s.look_focus_on_open = true;
            assert!(s.focus_for_viewer(viewer, path), "{name}");
        }
        s.look_focus_on_open = false;
        assert!(!s.focus_for_viewer("opening", Path::new("a.docx")));
    }

    #[test]
    fn round_trip_and_unknown_or_missing_keys() {
        let dir = std::env::temp_dir().join(format!("rf-lookcfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("directlook.toml");
        let mut s = LookSettings::default();
        s.look_topmost = false;
        s.look_volume = 0.5;
        s.look_focus_text_on_open = true;
        s.save_to(&p).unwrap();
        assert_eq!(LookSettings::load_from(&p), s);
        // eski/eksik/bilinmeyen alanlar: varsayılanla doldurulur, dosya bozuk sayılmaz
        std::fs::write(&p, "look_topmost = false\nbilinmeyen = 3\n").unwrap();
        let l = LookSettings::load_from(&p);
        assert!(!l.look_topmost && l.look_transition);
        assert!(!l.look_focus_text_on_open);
        // dosya yok: varsayılan
        assert_eq!(LookSettings::load_from(&dir.join("yok.toml")), LookSettings::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
