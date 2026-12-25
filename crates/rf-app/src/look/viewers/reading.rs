use gpui::{ListState, Modifiers, Pixels, px};
use std::rc::Rc;

use crate::{look::viewer::MoreItem, t};

pub(super) fn page_direction(key: &str, mods: &Modifiers) -> Option<f32> {
    if mods.control || mods.alt || mods.shift || mods.platform {
        return None;
    }
    match key {
        "up" | "pageup" => Some(-1.),
        "down" | "pagedown" => Some(1.),
        _ => None,
    }
}

pub(super) fn page_distance(height: Pixels, direction: f32) -> Pixels {
    // Leave a little of the previous screen visible, even on a tall PDF page.
    (height - px(24.)).max(height / 2.) * direction
}

pub(super) fn scroll_list(list: &ListState, direction: f32) {
    list.scroll_by(page_distance(list.viewport_bounds().size.height, direction));
}

#[derive(Clone, Copy)]
pub(super) enum FontSize {
    Larger,
    Smaller,
    Reset,
}

impl FontSize {
    pub(super) fn key(key: &str, mods: &Modifiers) -> Option<Self> {
        if !mods.control || mods.alt || mods.platform || (mods.shift && key != "+") {
            return None;
        }
        match key {
            "=" | "+" => Some(Self::Larger),
            "-" => Some(Self::Smaller),
            "0" => Some(Self::Reset),
            _ => None,
        }
    }

    pub(super) fn apply(self, current: f32, default: f32) -> f32 {
        match self {
            Self::Larger => current + 2.,
            Self::Smaller => current - 2.,
            Self::Reset => default,
        }.clamp(6., 72.)
    }

    pub(super) fn menu(action: impl Fn(Self, &mut gpui::Window, &mut gpui::App) + Clone + 'static) -> Vec<MoreItem> {
        [
            (Self::Larger, t!("Yazı boyutunu büyüt")),
            (Self::Smaller, t!("Yazı boyutunu küçült")),
            (Self::Reset, t!("Yazı boyutunu sıfırla")),
        ].into_iter().map(|(size, label)| {
            let action = action.clone();
            MoreItem { label: label.into(), action: Rc::new(move |window, cx| action(size, window, cx)) }
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_keys_are_separate_from_file_navigation() {
        let plain = Modifiers::default();
        for key in ["up", "pageup"] {
            assert_eq!(page_direction(key, &plain), Some(-1.));
        }
        for key in ["down", "pagedown"] {
            assert_eq!(page_direction(key, &plain), Some(1.));
        }
        for key in ["left", "right"] {
            assert_eq!(page_direction(key, &plain), None);
        }
        assert_eq!(page_direction("up", &Modifiers { shift: true, ..plain }), None);
        assert_eq!(page_distance(px(600.), 1.), px(576.));
        assert_eq!(page_distance(px(600.), -1.), px(-576.));
        assert_eq!(page_distance(px(0.), 1.), px(0.));
    }

    #[test]
    fn text_size_shortcuts_clamp_and_reset() {
        let ctrl = Modifiers { control: true, ..Modifiers::default() };
        assert_eq!(FontSize::key("=", &ctrl).unwrap().apply(14., 14.), 16.);
        assert_eq!(FontSize::key("+", &Modifiers { shift: true, ..ctrl }).unwrap().apply(72., 14.), 72.);
        assert_eq!(FontSize::key("-", &ctrl).unwrap().apply(6., 14.), 6.);
        assert_eq!(FontSize::key("0", &ctrl).unwrap().apply(32., 14.), 14.);
        assert!(FontSize::key("=", &Modifiers::default()).is_none());
    }
}
