//! The JPEG XL picture behind the window (issue 6868). GPUI reads every other kind by itself; this one goes through the codec Windows
//! has from the Microsoft Store, once and off the interface thread. When it cannot be read, the choice in Settings says why.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Asset, ImageSource, RenderImage, Window};
use rf_win::look::decode::{JxlProblem, decode_jxl};

use crate::t;

/// The longest side kept, px: a 4K screen's. A larger picture is made smaller while it is read.
const MAX_SIDE: u32 = 3840;

/// The kinds the file dialog offers.
pub const FILTER: &str = if cfg!(windows) { "*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif;*.jxl" } else { "*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif" };

struct Jxl;

impl Asset for Jxl {
    type Source = PathBuf;
    type Output = Option<Arc<RenderImage>>;

    fn load(path: PathBuf, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        cx.background_executor().spawn(async move {
            match decode_jxl(&path, MAX_SIDE) {
                Ok(b) => crate::image_cache::to_render_image(&b),
                Err(e) => {
                    log::warn!("background picture: {}: {e:?}", path.display());
                    None
                }
            }
        })
    }
}

fn is_jxl(path: &Path) -> bool {
    cfg!(windows) && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jxl"))
}

/// The picture for `img`. A JPEG XL one shows nothing until it is read.
pub fn source(path: PathBuf) -> ImageSource {
    if !is_jxl(&path) {
        return path.into();
    }
    (move |window: &mut Window, cx: &mut App| window.use_asset::<Jxl>(&path, cx).flatten().map(Ok)).into()
}

/// Whether a picture just chosen can be shown, with the reason when it cannot. Reads the file: not for the interface thread.
pub fn check(path: &Path) -> Result<(), JxlProblem> {
    if is_jxl(path) { decode_jxl(path, MAX_SIDE).map(|_| ()) } else { Ok(()) }
}

pub fn why(problem: JxlProblem) -> &'static str {
    match problem {
        JxlProblem::NoCodec => t!("Bu JPEG XL resmi gösterilemiyor: Windows'un \"JPEG XL Görüntü Uzantısı\" gerekli (Microsoft Store)"),
        JxlProblem::Unreadable => t!("Bu JPEG XL resmi okunamadı; dosya bozuk olabilir."),
    }
}

/// Forgets what was read before, so a file chosen again is read again: it may have changed, or the codec may be there now.
pub fn forget(path: &PathBuf, cx: &mut App) {
    cx.remove_asset::<Jxl>(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_jpeg_xl_picture_takes_the_new_way() {
        for name in ["a.png", "a.jpg", "a.webp", "a.gif", "jxl", "a.jxl.png"] {
            assert!(matches!(source(name.into()), ImageSource::Resource(_)), "{name}");
            assert_eq!(check(Path::new(name)), Ok(()), "{name}: not even opened");
        }
        for name in ["a.jxl", "A.JXL"] {
            assert_eq!(matches!(source(name.into()), ImageSource::Custom(_)), cfg!(windows), "{name}");
        }
        assert_eq!(FILTER.contains("jxl"), cfg!(windows));
    }

    #[test]
    fn a_missing_codec_and_a_damaged_file_do_not_say_the_same() {
        assert!(why(JxlProblem::NoCodec).contains("Microsoft Store"));
        assert!(!why(JxlProblem::Unreadable).contains("Microsoft Store"));
    }
}
