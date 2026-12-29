//! Which drawings the interface's icons have: Lucide's, or Hugeicons' (Settings > Appearance).
//!
//! Hugeicons' are one text (`assets/hugeicons.txt`, made by `scripts/hugeicons.py`), read the first time that set is asked for: with
//! Lucide, which is the default, it costs nothing but its place in the program file. An icon it does not have stays Lucide's, so a
//! new icon needs no second drawing.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::icons::ICONS;

static HUGEICONS: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum IconSet {
    #[default]
    Lucide,
    Hugeicons,
}

/// Chooses the set for the whole process. The windows show it when they are drawn again.
pub fn set_icon_set(set: IconSet) {
    HUGEICONS.store(set == IconSet::Hugeicons, Ordering::Relaxed);
}

/// GPUI's key for the icon at `index` of [`ICONS`], in the chosen set. The two sets have their own keys: GPUI keeps what it drew by key.
#[inline]
pub(crate) fn path(index: usize) -> &'static str {
    if HUGEICONS.load(Ordering::Relaxed) { huge_path(index) } else { ICONS[index].0 }
}

/// Path and the inside of the `<svg>`, in path order.
static HUGE: LazyLock<Vec<(&'static str, &'static str)>> =
    LazyLock::new(|| include_str!("../assets/hugeicons.txt").lines().filter_map(|line| line.split_once('\t')).collect());

/// The key of every icon in the Hugeicons set, by its place in [`ICONS`].
static HUGE_PATHS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    ICONS
        .iter()
        .map(|&(lucide, _)| {
            let key = format!("huge{lucide}");
            HUGE.binary_search_by(|(path, _)| (*path).cmp(&key)).map_or(lucide, |i| HUGE[i].0)
        })
        .collect()
});

fn huge_path(index: usize) -> &'static str {
    HUGE_PATHS[index]
}

/// The drawing at `path` when it is one of Hugeicons'.
pub(crate) fn huge_svg(path: &str) -> Option<Vec<u8>> {
    if !path.starts_with("hugeicons/") {
        return None;
    }
    let i = HUGE.binary_search_by(|(key, _)| (*key).cmp(path)).ok()?;
    const OPEN: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\">";
    Some([OPEN, HUGE[i].1, "</svg>"].concat().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IconAssets;
    use gpui::AssetSource;

    #[test]
    fn every_hugeicon_belongs_to_one_of_our_icons_and_loads() {
        assert!(HUGE.windows(2).all(|pair| pair[0].0 < pair[1].0), "in order, for the search");
        let used = HUGE_PATHS.iter().filter(|path| path.starts_with("hugeicons/")).count();
        assert_eq!(used, HUGE.len(), "a line without an icon of ours");
        for path in HUGE_PATHS.iter() {
            let svg = IconAssets.load(path).unwrap().unwrap_or_else(|| panic!("{path}"));
            let svg = std::str::from_utf8(&svg).unwrap();
            assert!(svg.contains("<svg") && svg.trim_end().ends_with("</svg>"), "{path}");
        }
        assert!(IconAssets.load("hugeicons/missing.svg").unwrap().is_none());
    }

    /// The window's own buttons look like Windows' in both sets.
    #[test]
    fn an_icon_without_a_hugeicon_stays_lucides() {
        for stem in ["window-close", "window-maximize", "window-minimize", "window-restore", "eject"] {
            let lucide = format!("icons/{stem}.svg");
            let i = ICONS.iter().position(|(path, _)| *path == lucide).unwrap();
            assert_eq!(huge_path(i), lucide);
        }
    }
}
