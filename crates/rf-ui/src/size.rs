//! Measurements for inline rename and the dock's search field.

use gpui::{AbsoluteLength, DefiniteLength, Div, Hsla, Pixels, Rems, Styled, div};

use crate::tokens::{BORDER, input, radius, space, typography};

/// Keep the accent outline on the existing hit target, including when a name wraps.
#[inline]
pub fn rename_frame(fill: Hsla, accent: Hsla) -> Div {
    div().rounded(radius::SMALL).bg(fill).border(BORDER).border_color(accent)
}

/// Keep the first letter over the row label. A box exactly as wide as the name
/// scrolls it to make room for the caret at the end (issue 1778).
#[inline]
pub fn row_rename_frame(fill: Hsla, accent: Hsla) -> Div {
    let inset = input::NAME_PAD_X + BORDER;
    rename_frame(fill, accent).ml(-inset).mr(-(inset + input::CARET_ROOM)).px(input::NAME_PAD_X)
}

/// The selection overlay and the editor must shape the name at the same size.
#[derive(Clone, Copy)]
pub struct RenameSize {
    pub font: AbsoluteLength,
    inset: Rems,
}

impl RenameSize {
    /// The surrounding row already supplies the inset.
    #[inline]
    pub fn label(font: Pixels) -> Self {
        Self { font: font.into(), inset: Rems::ZERO }
    }

    #[inline]
    pub fn caption() -> Self {
        Self { font: typography::CAPTION.size.into(), inset: space::XS }
    }

    #[inline]
    pub fn single<T: Styled>(self, field: T) -> T {
        compact(field).px(self.inset).text_size(self.font)
    }

    /// A name centred in a row. The field is as tall as the box inside its outline and has the label's own line height, so its line
    /// is centred on the same point as the label's and is rounded to the same pixel at every display scale. (It was a 20 px line
    /// lifted by a fixed 2 px: right at 100% only, and up to 2 pixels too high at 150%, issue 1146.) The line can be taller than
    /// the box, more so with larger text: the clip keeps the selection off the outline.
    #[inline]
    pub fn in_row<T: Styled>(self, field: T, line: DefiniteLength) -> T {
        field.h_full().py(Pixels::ZERO).px(self.inset).overflow_hidden().text_size(self.font).line_height(line)
    }

    /// A wrapped name grows by the tile's line height. If the view changes during
    /// rename, the same editor can occupy a row with the usual compact insets.
    #[inline]
    pub(crate) fn multiline<T: Styled>(self, field: T, tile_line: Option<Pixels>, rem: Pixels) -> T {
        let field = field.text_size(self.font);
        let inset = self.inset.to_pixels(rem);
        match tile_line {
            Some(line) => field.px(inset + input::NAME_PAD_X).line_height(line),
            None => field.px(inset + input::PAD_X).py(input::PAD_Y).line_height(input::LINE),
        }
    }
}

#[inline]
fn compact<T: Styled>(field: T) -> T {
    field.h(input::HEIGHT).line_height(input::LINE).py(input::PAD_Y)
}

/// The island and its open search field use dock units even at fractional scales.
#[inline]
pub fn dock_text(scale: f32) -> Pixels {
    typography::BODY.size.to_pixels(input::DOCK_EM * scale)
}

/// Extend the hit area back over the leading inset so the caret starts at the placeholder.
#[inline]
pub fn dock_input<T: Styled>(field: T, font: Pixels) -> T {
    compact(field).text_size(font).px(input::PAD_X).ml(-input::PAD_X)
}

#[cfg(test)]
mod tests {
    use super::{RenameSize, dock_input, dock_text, row_rename_frame};
    use gpui::{Styled, black, div, phi, px, relative, rems, white};

    #[test]
    fn frame_keeps_the_label_origin_and_leaves_two_pixels_for_the_caret() {
        let mut frame = row_rename_frame(black(), white());
        let style = frame.style();
        assert_eq!(style.corner_radii.top_left, Some(px(6.).into()));
        assert_eq!(style.border_widths.left, Some(px(1.).into()));
        assert_eq!(style.padding.left, Some(px(4.).into()));
        assert_eq!(style.margin.left, Some(px(-5.).into()));
        assert_eq!(style.margin.right, Some(px(-7.).into()));
    }

    #[test]
    fn rename_keeps_the_label_size_and_the_window_line_metrics() {
        let mut row = RenameSize::label(px(13.)).single(div());
        assert_eq!(row.style().size.height, Some(rems(1.5).into()));
        assert_eq!(row.style().padding.top, Some(px(2.).into()));
        assert_eq!(row.style().padding.left, Some(rems(0.).into()));
        assert_eq!(row.text_style().line_height, Some(rems(1.25).into()));
        assert_eq!(row.text_style().font_size.unwrap().to_pixels(px(20.)), px(13.));
        let mut caption = RenameSize::caption().single(div());
        assert_eq!(caption.style().padding.left, Some(rems(0.25).into()));
        assert_eq!(caption.text_style().font_size.unwrap().to_pixels(px(20.)), px(15.));
    }

    #[test]
    fn a_name_in_a_row_keeps_the_labels_line_and_has_no_offset_of_its_own() {
        let mut field = RenameSize::label(px(14.)).in_row(div(), phi());
        assert_eq!(field.text_style().line_height, Some(phi()));
        assert_eq!(field.style().size.height, Some(relative(1.).into()));
        assert_eq!(field.style().padding.top, Some(px(0.).into()));
        assert_eq!(field.style().padding.bottom, Some(px(0.).into()));
        assert_eq!(field.style().margin.top, None);
    }

    #[test]
    fn tiles_grow_by_whole_name_lines_without_vertical_padding() {
        let size = RenameSize::label(px(12.));
        let mut tile = size.multiline(div(), Some(px(17.)), px(16.));
        assert_eq!(tile.style().size.height, None);
        assert_eq!(tile.text_style().line_height, Some(px(17.).into()));
        assert_eq!(tile.style().padding.left, Some(px(4.).into()));
        assert_eq!(tile.style().padding.top, None);
        let mut row = size.multiline(div(), None, px(16.));
        assert_eq!(row.style().padding.left, Some(px(8.).into()));
        assert_eq!(row.style().padding.top, Some(px(2.).into()));
        let mut caption = RenameSize::caption().multiline(div(), None, px(20.));
        assert_eq!(caption.style().padding.right, Some(px(13.).into()));
    }

    #[test]
    fn dock_scales_only_the_text_and_cancels_the_leading_inset() {
        for scale in [0.75, 1., 1.25, 1.5] {
            let mut field = dock_input(div(), dock_text(scale));
            assert_eq!(field.text_style().font_size, Some(px(14. * scale).into()));
            assert_eq!(field.style().size.height, Some(rems(1.5).into()));
            assert_eq!(field.style().margin.left, Some(px(-8.).into()));
            assert_eq!(field.style().padding.left, Some(px(8.).into()));
            assert_eq!(field.style().padding.right, Some(px(8.).into()));
        }
    }
}
