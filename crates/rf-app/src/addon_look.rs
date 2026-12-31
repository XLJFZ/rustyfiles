//! `look.json` in the add-ons' folder: rustyfiles' look as an add-on draws it. Its theme with the colours it resolved to (the
//! user's theme folder's included), the accent, the interface font and its size, the window material (HyperGlass with its five
//! values) and the language. It is written again whenever one of them changes, so an add-on that watches the file follows at once.
//!
//! WHY: an add-on was started with `--theme` and `--lang` only, and nothing told it the accent, the font, the material or the
//! colours of a theme folder. So each add-on guessed: one read rustyfiles' own `settings.toml` (whose layout is no promise, and
//! which is in another folder for a portable copy or a test copy), one kept a palette of its own. docs/addons.md describes the file;
//! following it is a rule of the add-on list (the user, 2026-12-24).

use std::path::PathBuf;
use std::sync::Mutex;

use gpui::{App, Hsla, Rgba};
use serde_json::{Value, json};

/// The file's layout; a new field does not change it, a changed meaning does.
pub const VERSION: u32 = 1;

/// Where the file is: beside the add-ons' folders. `None` without a data folder.
pub fn path() -> Option<PathBuf> {
    crate::addons::root().map(|r| r.join("look.json"))
}

/// `#RRGGBB`, or `#RRGGBBAA` for a colour that lets the material show through. Pure.
pub fn hex(c: Hsla) -> String {
    let c: Rgba = c.into();
    let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    let (r, g, b, a) = (byte(c.r), byte(c.g), byte(c.b), byte(c.a));
    if a == 255 { format!("#{r:02X}{g:02X}{b:02X}") } else { format!("#{r:02X}{g:02X}{b:02X}{a:02X}") }
}

/// The material's name in the file. Pure.
fn material_name(m: crate::settings::BackdropPref) -> &'static str {
    use crate::settings::BackdropPref::*;
    match m {
        Mica => "mica",
        MicaAlt => "mica_alt",
        Acrylic => "acrylic",
        Solid => "solid",
        Glass => "glass",
    }
}

/// What the file says, for the settings and the palette given. Pure.
pub fn describe(s: &crate::settings::Settings, p: &crate::theme::Palette, font: &str) -> Value {
    use crate::settings::ThemePref;
    let theme = if s.theme == ThemePref::Black { "black" } else if p.dark { "dark" } else { "light" };
    // (the Black theme is opaque black whatever the material, as rustyfiles' own windows are)
    let material = if s.theme == ThemePref::Black { crate::settings::BackdropPref::Solid } else { s.backdrop_in_use() };
    let glass = (material == crate::settings::BackdropPref::Glass).then(|| {
        json!({
            "frost": s.hg_frost.min(100),
            "tint": s.hg_tint.min(100),
            "refraction": s.hg_refraction.min(100),
            "saturation": s.hg_saturation.min(100),
            "surface": s.hg_surface.min(100),
        })
    });
    json!({
        "version": VERSION,
        "theme": theme,
        "theme_setting": s.theme.code(),
        // (the language in use: "system" told an add-on nothing)
        "language": s.language.resolve().code(),
        "accent": hex(p.accent),
        "font": font,
        "text_percent": s.text_percent,
        "material": material_name(material),
        "glass": glass,
        "colors": {
            "window": hex(p.window_bg),
            "sidebar": hex(p.sidebar_bg),
            "content": hex(p.content_bg),
            "card": hex(p.card_bg),
            "text": hex(p.text),
            "text_secondary": hex(p.text_secondary),
            "text_tertiary": hex(p.text_tertiary),
            "border": hex(p.border),
            "divider": hex(p.divider),
            "accent": hex(p.accent),
            "accent_text": hex(p.accent_text),
            "hover": hex(p.hover),
            "pressed": hex(p.pressed),
            "selection": hex(p.selection),
            "danger": hex(p.danger),
        },
    })
}

/// The palette as rustyfiles' own windows paint it on `material`: with "Solid" there is nothing behind the window's thin wash, so its
/// ground is opaque. hyperdownload painted the wash over nothing and was light grey with the dark theme's white text (issue 8576).
fn on_ground(p: crate::theme::Palette, material: crate::settings::BackdropPref) -> crate::theme::Palette {
    if material == crate::settings::BackdropPref::Solid { p.matte() } else { p }
}

/// What was last written: the same look is not written again.
static WRITTEN: Mutex<String> = Mutex::new(String::new());

/// Writes the file for the look rustyfiles has now, off the interface thread, when it differs from the last one written. Only the
/// main process writes it (DirectLook and the Dock follow the same settings).
pub fn refresh(cx: &App) {
    if crate::background::side_process() || crate::background::one_shot() {
        return;
    }
    let Some(file) = path() else { return };
    let s = cx.global::<crate::settings::Settings>();
    let mut p = on_ground(crate::theme::Palette::for_appearance(s.theme, || cx.window_appearance()), s.backdrop_in_use());
    crate::themes::apply(&mut p);
    let font = cx.try_global::<crate::settings::InterfaceFont>().map(|f| f.0.to_string()).unwrap_or_default();
    let Ok(text) = serde_json::to_string_pretty(&describe(s, &p, &font)) else { return };
    {
        let mut last = WRITTEN.lock().unwrap();
        if *last == text {
            return;
        }
        *last = text.clone();
    }
    std::thread::spawn(move || {
        let Some(dir) = file.parent() else { return };
        let _ = std::fs::create_dir_all(dir);
        // (written whole and then put in place: an add-on reading it never sees half of it)
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, text.as_bytes()).is_ok() && std::fs::rename(&tmp, &file).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_written_as_hex_with_their_alpha_only_when_they_have_one() {
        assert_eq!(hex(gpui::rgb(0x0067C0).into()), "#0067C0");
        let clear = Hsla { a: 0.5, ..gpui::rgb(0xFFFFFF).into() };
        assert_eq!(hex(clear), "#FFFFFF80");
    }

    /// Issue 8576: an add-on paints its window with this colour alone, so without a material behind it it has to be opaque.
    #[test]
    fn the_window_colour_is_opaque_with_the_solid_material_only() {
        use crate::settings::BackdropPref;
        for p in [crate::theme::Palette::dark, crate::theme::Palette::light] {
            assert_eq!(on_ground(p(), BackdropPref::Solid).window_bg.a, 1.0);
            assert_eq!(on_ground(p(), BackdropPref::Mica).window_bg.a, p().window_bg.a);
        }
    }

    #[test]
    fn the_file_names_the_theme_the_material_and_the_glass_only_with_glass() {
        use crate::settings::{BackdropPref, Settings, ThemePref};
        let mut s = Settings::default();
        s.theme = ThemePref::Dark;
        s.backdrop = BackdropPref::Acrylic;
        let v = describe(&s, &crate::theme::Palette::dark(), "Segoe UI Variable");
        assert_eq!(v["version"], VERSION);
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["theme_setting"], "dark");
        assert_eq!(v["font"], "Segoe UI Variable");
        assert_eq!(v["text_percent"], 100);
        assert!(v["glass"].is_null());
        assert!(v["colors"]["text"].as_str().unwrap().starts_with('#'));
        assert_eq!(v["accent"], v["colors"]["accent"]);
        s.theme = ThemePref::Black;
        let v = describe(&s, &crate::theme::Palette::black(), "Segoe UI Variable");
        assert_eq!((v["theme"].as_str(), v["material"].as_str()), (Some("black"), Some("solid")), "Black is opaque whatever the material");
    }
}
