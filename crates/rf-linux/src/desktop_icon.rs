//! The icon a `.desktop` file names for itself, which file managers show in place of the page every other text file gets
//! (issue 6335). It is the file's `Icon=`, whatever else the entry says: a hidden one, a link or one whose program is not
//! installed has an icon all the same, so `openwith`'s reading of entries, which leaves those out, is not used here.
//!
//! A `.desktop` file can come from anywhere, and so can what it points at: only regular files are read, each up to a size,
//! and anything unusual is no icon.

use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::thumbs::Bgra;

/// The largest `.desktop` file read (the ones with every translation in them are some tens of KB).
const MAX_ENTRY: u64 = 1024 * 1024;
/// The largest icon file read.
const MAX_ICON: u64 = 16 * 1024 * 1024;
/// The largest side of an icon that is decoded.
const MAX_SIDE: u32 = 4096;
/// The sizes a program may install its icon in, in the hicolor theme.
const SIZES: [u32; 13] = [16, 22, 24, 32, 36, 48, 64, 72, 96, 128, 192, 256, 512];

pub fn is_desktop_file(ext: &str) -> bool {
    ext.eq_ignore_ascii_case("desktop")
}

/// The icon of the `.desktop` file at `path`, at most `size` px. Reads the disk: for a worker only.
pub fn icon(path: &Path, size: u32) -> Option<Bgra> {
    icon_in(path, size, &crate::openwith::Dirs::from_env().data)
}

fn icon_in(path: &Path, size: u32, data: &[PathBuf]) -> Option<Bgra> {
    let text = read_capped(path, MAX_ENTRY)?;
    let name = icon_name(&String::from_utf8_lossy(&text))?;
    // (a broken file of one size does not hide the good one of the next)
    candidates(&name, size, data).iter().find_map(|p| picture(p, size))
}

/// The value of `Icon=` in the `[Desktop Entry]` group.
fn icon_name(text: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim).skip_while(|l| *l != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
    let value = lines.find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == "Icon").map(|(_, v)| v.trim()))?;
    // (the format's escapes: a path with a space in it may be written with `\s`)
    let mut name = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('s') => name.push(' '),
                Some('\\') | None => name.push('\\'),
                Some(other) => name.extend(['\\', other]),
            },
            c => name.push(c),
        }
    }
    (!name.is_empty()).then_some(name)
}

/// Where the icon `name` may be, best first for a picture of `size` px: an absolute path is itself; a theme name is looked up in
/// the hicolor theme, where programs install their own (the smallest size that is large enough, then the drawing that has no
/// size, then the largest of the small ones), and last in pixmaps.
fn candidates(name: &str, size: u32, data: &[PathBuf]) -> Vec<PathBuf> {
    if name.starts_with('/') {
        return vec![PathBuf::from(name)];
    }
    if name.contains('/') {
        return Vec::new();
    }
    // (a theme name has no extension, but many entries write one)
    let stem = [".png", ".svg", ".xpm"].iter().find_map(|e| name.strip_suffix(e)).unwrap_or(name);
    let enough = SIZES.iter().filter(|s| **s >= size).map(|s| format!("icons/hicolor/{s}x{s}/apps/{stem}.png"));
    let small = SIZES.iter().rev().filter(|s| **s < size).map(|s| format!("icons/hicolor/{s}x{s}/apps/{stem}.png"));
    enough
        .chain([format!("icons/hicolor/scalable/apps/{stem}.svg")])
        .chain(small)
        .chain([format!("pixmaps/{stem}.png"), format!("pixmaps/{stem}.svg")])
        .flat_map(|rel| data.iter().map(move |d| d.join(&rel)))
        .collect()
}

fn picture(path: &Path, size: u32) -> Option<Bgra> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) {
        // drawn by the system's thumbnailer for SVG, when it has one, as an SVG in a folder is
        let m = std::fs::metadata(path).ok()?;
        return (m.is_file() && m.len() <= MAX_ICON).then(|| crate::thumbnails::thumbnail(path, size))?;
    }
    if !crate::thumbnails::decodable(path) {
        return None;
    }
    let bytes = read_capped(path, MAX_ICON)?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_SIDE as u64 * MAX_SIDE as u64 * 4);
    reader.limits(limits);
    let img = reader.decode().ok()?.into_rgba8();
    Some(crate::thumbnails::to_bgra(&crate::thumbnails::fit(img, size)))
}

/// The bytes of a regular file of at most `max` bytes. Opened without waiting and checked once open, so a pipe or a device
/// behind the name neither holds the worker nor is read.
fn read_capped(path: &Path, max: u64) -> Option<Vec<u8>> {
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("rf-desktop-icon-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Self(d)
        }
        /// A square PNG whose red is `side`, so a test sees which file an icon came from.
        fn png(&self, rel: &str, side: u32) -> PathBuf {
            let p = self.0.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            image::RgbaImage::from_pixel(side, side, image::Rgba([side.min(255) as u8, 0, 0, 255])).save(&p).unwrap();
            p
        }
        fn entry(&self, body: &str) -> PathBuf {
            let p = self.0.join("a.desktop");
            std::fs::write(&p, body).unwrap();
            p
        }
        /// The icon's side and the red of the file it came from.
        fn icon(&self, body: &str, size: u32) -> Option<(u32, u8)> {
            icon_in(&self.entry(body), size, std::slice::from_ref(&self.0)).map(|b| (b.width, b.data[2]))
        }
    }

    #[test]
    fn a_theme_name_gives_the_size_nearest_to_the_one_asked() {
        let s = Scratch::new("sizes");
        for side in [16, 48, 128] {
            s.png(&format!("icons/hicolor/{side}x{side}/apps/game.png"), side);
        }
        let body = "[Desktop Entry]\nIcon=game\n";
        assert_eq!(s.icon(body, 16), Some((16, 16)));
        assert_eq!(s.icon(body, 32), Some((32, 48)), "the smallest that is large enough, made smaller");
        assert_eq!(s.icon(body, 96), Some((96, 128)));
        assert_eq!(s.icon(body, 256), Some((128, 128)), "the largest there is, not blown up");
        assert_eq!(s.icon("[Desktop Entry]\nIcon=game.png\n", 48), Some((48, 48)), "a name with an extension");
    }

    #[test]
    fn a_drawing_comes_before_a_picture_that_is_too_small() {
        let all = candidates("game", 256, &[PathBuf::from("/d")]);
        let at = |rel: &str| all.iter().position(|p| p == &Path::new("/d").join(rel)).unwrap();
        assert!(at("icons/hicolor/256x256/apps/game.png") < at("icons/hicolor/scalable/apps/game.svg"));
        assert!(at("icons/hicolor/scalable/apps/game.svg") < at("icons/hicolor/128x128/apps/game.png"));
        assert!(at("icons/hicolor/16x16/apps/game.png") < at("pixmaps/game.png"));
    }

    #[test]
    fn an_absolute_path_and_pixmaps_are_found() {
        let s = Scratch::new("paths");
        let p = s.png("my icons/own.png", 40);
        assert_eq!(s.icon(&format!("[Desktop Entry]\nIcon={}\n", p.display()), 64), Some((40, 40)));
        assert_eq!(s.icon(&format!("[Desktop Entry]\nIcon={}\n", p.display().to_string().replace(' ', "\\s")), 64), Some((40, 40)));
        s.png("pixmaps/old.png", 50);
        assert_eq!(s.icon("[Desktop Entry]\nIcon=old\n", 64), Some((50, 50)));
        assert_eq!(s.icon("[Desktop Entry]\nIcon=../pixmaps/old\n", 64), None, "a name is no way out of the theme");
    }

    #[test]
    fn the_icon_is_the_entrys_own_whatever_else_it_says() {
        assert_eq!(icon_name("# c\n[Desktop Entry]\nType=Link\nHidden=true\nTryExec=/nonexistent/x\nIcon[de]=b\nIcon = a\nIcon=c\n").as_deref(), Some("a"));
        assert_eq!(icon_name("[Desktop Action new]\nIcon=b\n[Desktop Entry]\nName=A\n[Desktop Action x]\nIcon=c\n"), None, "an action's icon");
        assert_eq!(icon_name("[Desktop Entry]\nIcon=\n"), None);
        assert_eq!(icon_name("Icon=a\n"), None);
    }

    #[test]
    fn what_cannot_be_read_is_no_icon() {
        let s = Scratch::new("bad");
        assert_eq!(s.icon("[Desktop Entry]\nIcon=missing\n", 32), None);
        s.png("pixmaps/a.png", 32);
        let big = format!("[Desktop Entry]\nIcon=a\n{}", "#".repeat(MAX_ENTRY as usize));
        assert_eq!(s.icon(&big, 32), None, "a file too large to be an entry");
        assert!(icon_in(&s.0, 32, &[]).is_none(), "a folder");

        std::fs::create_dir_all(s.0.join("icons/hicolor/32x32/apps")).unwrap();
        std::fs::write(s.0.join("icons/hicolor/32x32/apps/a.png"), b"not a picture").unwrap();
        assert_eq!(s.icon("[Desktop Entry]\nIcon=a\n", 32), Some((32, 32)), "a broken size is passed over");
        let wide = s.0.join("wide.png");
        image::RgbaImage::new(MAX_SIDE + 1, 1).save(&wide).unwrap();
        assert_eq!(s.icon(&format!("[Desktop Entry]\nIcon={}\n", wide.display()), 32), None, "more pixels than an icon has");

        // a pipe nobody writes to: opening it the usual way would wait for ever
        let pipe = s.0.join("pipe.png");
        let c = std::ffi::CString::new(pipe.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert_eq!(s.icon(&format!("[Desktop Entry]\nIcon={}\n", pipe.display()), 32), None);
        assert!(icon_in(&pipe, 32, &[]).is_none());
        assert_eq!(s.icon("[Desktop Entry]\nIcon=/dev/zero\n", 32), None);
    }
}
