//! The wallpaper of a theme chosen while rustyfiles is the Windows shell (issue 905).
//!
//! WHY. Choosing a theme in Settings writes `CurrentTheme` (the `.theme` file's path), then asks the shell's desktop wallpaper
//! object (`IDesktopWallpaper`) for the picture. Explorer serves that object; with no Explorer it is not registered
//! (`REGDB_E_CLASSNOTREG`), so the theme stopped after the registry write and the desktop kept the old picture. Here the theme's
//! `[Control Panel\Desktop]` section is read and applied through `SystemParametersInfo(SPI_SETDESKWALLPAPER)`, which needs no shell
//! and tells every window (our desktop cover among them) with `WM_SETTINGCHANGE`.
//!
//! Theme slideshows are read from `[Slideshow]` and advanced by the shell host when Explorer is absent (issue 5384).

use std::path::{Path, PathBuf};

/// What a theme says about the wallpaper.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ThemeWallpaper {
    /// The picture, with `%VARIABLES%` as written in the file.
    pub path: String,
    /// `WallpaperStyle` (0 centre/tile, 2 stretch, 6 fit, 10 fill, 22 span), as written.
    pub style: Option<String>,
    /// `TileWallpaper` (0 or 1), as written.
    pub tile: Option<String>,
}

/// The pictures and timing of a theme's `[Slideshow]` section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeSlideshow {
    pub pictures: Vec<PathBuf>,
    pub interval_ms: u64,
    pub shuffle: bool,
}

/// The theme file's text: UTF-16 with its byte order mark, or 8-bit (themes Windows ships are plain text).
pub fn decode(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}

/// The wallpaper lines of the `[Control Panel\Desktop]` section. `None` when the section names no picture (a slideshow theme, a
/// solid colour, or no such section).
pub fn wallpaper_of(text: &str) -> Option<ThemeWallpaper> {
    let w = desktop_settings(text);
    (!w.path.is_empty()).then_some(w)
}

fn desktop_settings(text: &str) -> ThemeWallpaper {
    let mut inside = false;
    let mut w = ThemeWallpaper::default();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case(r"[Control Panel\Desktop]");
            continue;
        }
        if !inside || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim().trim_matches('"').to_string());
        if key.eq_ignore_ascii_case("Wallpaper") {
            w.path = value;
        } else if key.eq_ignore_ascii_case("WallpaperStyle") {
            w.style = Some(value);
        } else if key.eq_ignore_ascii_case("TileWallpaper") {
            w.tile = Some(value);
        }
    }
    w
}

/// Reads the image list and timing from a theme's `[Slideshow]` section (issue 5384).
/// Explicit `ItemNPath` entries take precedence over `ImagesRootPath`. A theme pack names its pictures from its own folder
/// (`DesktopBackground\img1.jpg`): such a path is looked for beside the theme, in `folder`.
pub fn slideshow_of(text: &str, folder: &Path, var: &dyn Fn(&str) -> Option<String>) -> Option<ThemeSlideshow> {
    let mut inside = false;
    let mut root = None;
    let mut interval_ms = 1_800_000;
    let mut shuffle = false;
    let mut items = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[Slideshow]");
            continue;
        }
        if !inside || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let (key, value) = (key.trim(), value.trim().trim_matches('"'));
        if key.eq_ignore_ascii_case("ImagesRootPath") {
            root = Some(folder.join(expand(value, var)));
        } else if key.eq_ignore_ascii_case("Interval") {
            interval_ms = value.parse::<u64>().ok().filter(|n| *n > 0).unwrap_or(interval_ms);
        } else if key.eq_ignore_ascii_case("Shuffle") {
            shuffle = value == "1";
        } else if key.len() > 8
            && key.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("Item"))
            && key.get(key.len() - 4..).is_some_and(|s| s.eq_ignore_ascii_case("Path"))
            && let Ok(index) = key[4..key.len() - 4].parse::<usize>()
        {
            let path = folder.join(expand(value, var));
            if path.is_file() && is_wallpaper_file(&path) {
                items.push((index, path));
            }
        }
    }
    items.sort_by_key(|(index, _)| *index);
    let mut pictures: Vec<PathBuf> = items.into_iter().map(|(_, path)| path).collect();
    if pictures.is_empty() {
        let dir = root?;
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file() && is_wallpaper_file(p)).collect();
        entries.sort();
        pictures = entries;
    }
    (!pictures.is_empty()).then_some(ThemeSlideshow { pictures, interval_ms: interval_ms.max(1_000), shuffle })
}

fn is_wallpaper_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "bmp" | "gif" | "jpe" | "jpeg" | "jpg" | "jxr" | "png" | "tif" | "tiff" | "webp"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

/// Whether the wallpaper `current` belongs to the slideshow: one of its pictures, or the copy Explorer keeps of the picture it shows.
///
/// WHY (PR #5427): a picture the user chose while no Explorer runs ("Set as wallpaper") leaves `BackgroundType` at slideshow, so the
/// type alone would let the next turn put a slideshow picture over it.
pub fn shows_slideshow(slideshow: &ThemeSlideshow, current: Option<&Path>) -> bool {
    current.is_some_and(|c| rf_core::desktop::wallpaper::is_transcoded_copy(c) || slideshow.pictures.iter().any(|p| same_path(p, c)))
}

/// Selects the next picture, wrapping at the end and avoiding the current picture when shuffling (issue 5384).
pub fn next_picture(slideshow: &ThemeSlideshow, current: Option<&Path>, seed: u64) -> Option<PathBuf> {
    if slideshow.pictures.is_empty() {
        return None;
    }
    let current_index = current.and_then(|p| slideshow.pictures.iter().position(|candidate| same_path(candidate, p)));
    if slideshow.shuffle && slideshow.pictures.len() > 1 {
        let index = match current_index {
            Some(i) => {
                let offset = seed as usize % (slideshow.pictures.len() - 1);
                (i + 1 + offset) % slideshow.pictures.len()
            }
            None => seed as usize % slideshow.pictures.len(),
        };
        return Some(slideshow.pictures[index].clone());
    }
    let next = current_index.map_or(0, |i| (i + 1) % slideshow.pictures.len());
    Some(slideshow.pictures[next].clone())
}

/// `%NAME%` replaced by the environment's value (a name that is not set stays as it is, `%%` too).
pub fn expand(s: &str, var: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match var(name) {
                    Some(v) => out.push_str(&v),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The `.theme` file the user chose last (`CurrentTheme`), if any.
pub fn current_theme() -> Option<PathBuf> {
    windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes")
        .ok()?
        .get_string("CurrentTheme")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

/// Puts the wallpaper of `theme` on the desktop: its style first (read by Windows at the change), then the picture. Returns the
/// picture that was set, or why nothing was.
pub fn apply(theme: &Path) -> Result<PathBuf, String> {
    let bytes = std::fs::read(theme).map_err(|e| format!("the theme could not be read: {e}"))?;
    let text = decode(&bytes);
    let Some(w) = wallpaper_of(&text) else { return Err("the theme names no single picture".into()) };
    let picture = theme.parent().unwrap_or(Path::new("")).join(expand(&w.path, &|n| std::env::var(n).ok()));
    if !picture.is_file() {
        return Err("the theme's picture is not there".into());
    }
    apply_picture(&w, &picture)?;
    Ok(picture)
}

/// Loads a theme's slideshow definition with its paths expanded (issue 5384).
pub fn slideshow(theme: &Path) -> Result<Option<ThemeSlideshow>, String> {
    let bytes = std::fs::read(theme).map_err(|e| format!("the theme could not be read: {e}"))?;
    Ok(slideshow_of(&decode(&bytes), theme.parent().unwrap_or(Path::new("")), &|n| std::env::var(n).ok()))
}

/// The current system wallpaper path used to resume or advance a theme slideshow (issue 5384).
pub fn current_wallpaper() -> Option<PathBuf> {
    windows_registry::CURRENT_USER
        .open(r"Control Panel\Desktop")
        .ok()?
        .get_string("WallPaper")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

/// Whether Windows currently says its desktop background is a slideshow (issue 5427).
pub fn windows_slideshow_active() -> bool {
    let background_type = windows_registry::CURRENT_USER
        .open(rf_core::desktop::wallpaper::KEY_WALLPAPERS)
        .ok()
        .and_then(|key| key.get_u32("BackgroundType").ok());
    background_type_is_slideshow(background_type)
}

fn background_type_is_slideshow(background_type: Option<u32>) -> bool {
    background_type == Some(2)
}

/// Applies the theme's layout and one of its slideshow pictures (issue 5384).
pub fn apply_slideshow_picture(theme: &Path, picture: &Path) -> Result<PathBuf, String> {
    let bytes = std::fs::read(theme).map_err(|e| format!("the theme could not be read: {e}"))?;
    let w = desktop_settings(&decode(&bytes));
    if !picture.is_file() {
        return Err("the slideshow picture is not there".into());
    }
    apply_picture(&w, picture)?;
    Ok(picture.to_path_buf())
}

fn apply_picture(w: &ThemeWallpaper, picture: &Path) -> Result<(), String> {
    if let Ok(desk) = windows_registry::CURRENT_USER.create(r"Control Panel\Desktop") {
        if let Some(style) = &w.style {
            let _ = desk.set_string("WallpaperStyle", style);
        }
        if let Some(tile) = &w.tile {
            let _ = desk.set_string("TileWallpaper", tile);
        }
    }
    crate::fileactions::set_wallpaper(picture).map_err(|e| format!("Windows did not take the picture: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: &str = "; Copyright\r\n[Theme]\r\nDisplayName=@x\r\n[Control Panel\\Desktop]\r\nWallpaper=%SystemRoot%\\web\\wallpaper\\Windows\\img19.jpg\r\nTileWallpaper=0\r\nWallpaperStyle=10\r\n[VisualStyles]\r\nWallpaper=not this one\r\n";

    #[test]
    fn only_the_windows_slideshow_background_type_enables_rotation() {
        assert!(!background_type_is_slideshow(None));
        assert!(!background_type_is_slideshow(Some(0)));
        assert!(!background_type_is_slideshow(Some(1)));
        assert!(background_type_is_slideshow(Some(2)));
        assert!(!background_type_is_slideshow(Some(3)));
    }

    #[test]
    fn the_desktop_section_gives_the_picture_and_its_style() {
        let w = wallpaper_of(DARK).unwrap();
        assert_eq!(w.path, r"%SystemRoot%\web\wallpaper\Windows\img19.jpg");
        assert_eq!(w.style.as_deref(), Some("10"));
        assert_eq!(w.tile.as_deref(), Some("0"));
    }

    #[test]
    fn a_theme_without_a_picture_gives_none() {
        assert_eq!(wallpaper_of("[Control Panel\\Desktop]\r\nWallpaper=\r\n[Slideshow]\r\nInterval=60000\r\n"), None);
        assert_eq!(wallpaper_of("[Theme]\r\nWallpaper=x.jpg\r\n"), None, "only the desktop section counts");
    }

    #[test]
    fn utf16_and_utf8_files_read_the_same() {
        let mut utf16 = vec![0xFF, 0xFE];
        for u in DARK.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode(&utf16), DARK);
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(DARK.as_bytes());
        assert_eq!(decode(&bom), DARK);
        assert_eq!(decode(DARK.as_bytes()), DARK);
    }

    #[test]
    fn variables_are_expanded_and_unknown_ones_kept() {
        let var = |n: &str| (n.eq_ignore_ascii_case("SystemRoot")).then(|| r"C:\Windows".to_string());
        assert_eq!(expand(r"%SystemRoot%\web\a.jpg", &var), r"C:\Windows\web\a.jpg");
        assert_eq!(expand(r"%Nope%\a.jpg", &var), r"%Nope%\a.jpg");
        assert_eq!(expand("100% sure", &var), "100% sure");
        assert_eq!(expand(r"C:\plain.jpg", &var), r"C:\plain.jpg");
    }

    #[test]
    fn slideshow_reads_explicit_items_in_numeric_order_and_uses_windows_interval() {
        let dir = std::env::temp_dir().join(format!("rf-theme-slideshow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("first.jpg");
        let second = dir.join("second.png");
        std::fs::write(&first, b"").unwrap();
        std::fs::write(&second, b"").unwrap();
        let text = format!(
            "[Slideshow]\r\nInterval=60000\r\nShuffle=1\r\nItem10Path={}\r\nItem2Path={}\r\n[Control Panel\\Desktop]\r\nWallpaper=ignored.jpg\r\n",
            first.display(),
            second.display()
        );
        let slideshow = slideshow_of(&text, Path::new(""), &|_| None).unwrap();
        assert_eq!(slideshow.pictures, vec![second.clone(), first.clone()]);
        assert_eq!(slideshow.interval_ms, 60_000);
        assert!(slideshow.shuffle);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn slideshow_reads_sorted_files_from_its_root_and_never_turns_faster_than_a_second() {
        let dir = std::env::temp_dir().join(format!("rf-theme-slideshow-root-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = dir.join("a.jpg");
        let second = dir.join("b.png");
        std::fs::write(&second, b"").unwrap();
        std::fs::write(&first, b"").unwrap();
        let text = format!("[Slideshow]\r\nImagesRootPath={}\r\nInterval=0\r\n", dir.display());
        let slideshow = slideshow_of(&text, Path::new(""), &|_| None).unwrap();
        assert_eq!(slideshow.pictures, vec![first, second]);
        assert_eq!(slideshow.interval_ms, 1_800_000, "no usable interval: Windows' half an hour");
        let quick = slideshow_of(&text.replace("Interval=0", "Interval=5"), Path::new(""), &|_| None).unwrap();
        assert_eq!(quick.interval_ms, 1_000);
        assert!(!slideshow.shuffle);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_the_user_chose_is_not_part_of_the_slideshow() {
        let s = ThemeSlideshow { pictures: vec![PathBuf::from(r"C:\w\a.jpg"), PathBuf::from(r"C:\w\b.jpg")], interval_ms: 60_000, shuffle: false };
        assert!(shows_slideshow(&s, Some(Path::new(r"c:\W\B.jpg"))));
        assert!(shows_slideshow(&s, Some(Path::new(r"C:\Users\x\AppData\Roaming\Microsoft\Windows\Themes\TranscodedWallpaper"))), "Explorer's copy");
        assert!(!shows_slideshow(&s, Some(Path::new(r"D:\mine\holiday.jpg"))));
        assert!(!shows_slideshow(&s, None));
    }

    #[test]
    fn slideshow_advance_wraps_and_shuffle_does_not_repeat_the_current_picture() {
        let slideshow = ThemeSlideshow {
            pictures: vec![PathBuf::from("a.jpg"), PathBuf::from("b.jpg"), PathBuf::from("c.jpg")],
            interval_ms: 60_000,
            shuffle: false,
        };
        assert_eq!(next_picture(&slideshow, Some(Path::new("c.jpg")), 0), Some(PathBuf::from("a.jpg")));
        assert_eq!(next_picture(&slideshow, None, 0), Some(PathBuf::from("a.jpg")));
        assert_eq!(next_picture(&slideshow, Some(Path::new("B.JPG")), 0), Some(PathBuf::from("c.jpg")));
        let shuffled = ThemeSlideshow { shuffle: true, ..slideshow };
        assert_ne!(next_picture(&shuffled, Some(Path::new("b.jpg")), 0), Some(PathBuf::from("b.jpg")));
        assert_eq!(next_picture(&ThemeSlideshow { pictures: vec![], interval_ms: 1_000, shuffle: false }, None, 0), None);
    }

    /// Issue 5384: a theme pack's pictures are named from the theme's own folder.
    #[test]
    fn a_theme_packs_pictures_are_found_beside_the_theme() {
        let dir = std::env::temp_dir().join(format!("rf-themepack-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("DesktopBackground")).unwrap();
        for name in ["a.jpg", "b.jpg"] {
            std::fs::write(dir.join("DesktopBackground").join(name), b"x").unwrap();
        }
        let theme = dir.join("pack.theme");
        let both = [dir.join(r"DesktopBackground\a.jpg"), dir.join(r"DesktopBackground\b.jpg")];
        std::fs::write(&theme, "[Slideshow]\r\nImagesRootPath=DesktopBackground\r\n").unwrap();
        assert_eq!(slideshow(&theme).unwrap().unwrap().pictures, both);
        std::fs::write(&theme, "[Slideshow]\r\nItem0Path=DesktopBackground\\b.jpg\r\n").unwrap();
        assert_eq!(slideshow(&theme).unwrap().unwrap().pictures, both[1..]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
