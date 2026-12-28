//! The picture that follows the pointer once dragged icons leave the desktop's window and the system's drag takes over.
//!
//! WHY (issue 6418): with no picture of ours Windows makes its own, always 96 x 96 pixels and grabbed at its lower edge, so an icon
//! dragged to another monitor grew and jumped, and a file's thumbnail came with a white ground. The icons are handed over as they
//! are drawn here: their own size, their own see-through parts, and where they stood around the pointer.

use rf_win::thumbs::Bgra;

/// How far from the pointer an icon is still part of the picture (pixels): dragging the whole desktop is not a screen-wide picture.
const REACH: i32 = 256;

/// One icon of the drag: its pixels (straight BGRA) and the square it is drawn in.
pub struct Piece<'a> {
    pub data: &'a [u8],
    pub size: (u32, u32),
    /// The square's left upper corner on the canvas, and its side.
    pub at: (i32, i32),
    pub side: u32,
}

/// The icons near the pointer on one see-through picture, and where in it the pointer is. None with nothing to show.
pub fn compose(pieces: &[Piece], pointer: (i32, i32)) -> Option<(Bgra, (i32, i32))> {
    let near = |p: &&Piece| {
        let side = p.side as i32;
        let inside = |at: i32, pointer: i32| at >= pointer - REACH && at + side <= pointer + REACH;
        inside(p.at.0, pointer.0) && inside(p.at.1, pointer.1) && p.size.0 > 0 && p.size.1 > 0 && p.data.len() == p.size.0 as usize * p.size.1 as usize * 4
    };
    let shown: Vec<&Piece> = pieces.iter().filter(near).collect();
    if shown.is_empty() {
        return None;
    }
    // (the pointer is part of it: a press on the name is below the icon)
    let left = shown.iter().map(|p| p.at.0).min()?.min(pointer.0);
    let top = shown.iter().map(|p| p.at.1).min()?.min(pointer.1);
    let right = shown.iter().map(|p| p.at.0 + p.side as i32).max()?.max(pointer.0 + 1);
    let bottom = shown.iter().map(|p| p.at.1 + p.side as i32).max()?.max(pointer.1 + 1);
    let (w, h) = ((right - left) as usize, (bottom - top) as usize);
    let mut data = vec![0u8; w * h * 4];
    for p in shown {
        let (pw, ph, px) = fitted(p)?;
        // (a picture that is not square stands in the middle of its square, as on the desktop)
        let x0 = (p.at.0 - left) as usize + (p.side as usize - pw) / 2;
        let y0 = (p.at.1 - top) as usize + (p.side as usize - ph) / 2;
        for (y, row) in px.chunks_exact(pw * 4).enumerate() {
            for (x, s) in row.chunks_exact(4).enumerate() {
                let i = ((y0 + y) * w + x0 + x) * 4;
                // (icons that stand on top of each other: the more solid one wins)
                if s[3] > 0 && s[3] >= data[i + 3] {
                    data[i..i + 4].copy_from_slice(s);
                }
            }
        }
    }
    Some((Bgra { width: w as u32, height: h as u32, data }, (pointer.0 - left, pointer.1 - top)))
}

/// The pixels of `p`, made to fit its square with their proportions kept.
fn fitted(p: &Piece) -> Option<(usize, usize, Vec<u8>)> {
    let (w, h) = p.size;
    let scale = p.side as f32 / w.max(h) as f32;
    let fit = |v: u32| ((v as f32 * scale).round() as u32).clamp(1, p.side.max(1));
    let (nw, nh) = (fit(w), fit(h));
    if (nw, nh) == (w, h) {
        return Some((w as usize, h as usize, p.data.to_vec()));
    }
    // (four channels, whichever order they stand in)
    let img = image::RgbaImage::from_raw(w, h, p.data.to_vec())?;
    Some((nw as usize, nh as usize, image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle).into_raw()))
}

#[cfg(test)]
mod tests {
    use super::{Piece, compose};

    fn solid(w: u32, h: u32) -> Vec<u8> {
        [10, 20, 30, 255].repeat((w * h) as usize)
    }

    #[test]
    fn an_icon_keeps_its_size_and_its_place_under_the_pointer() {
        let px = solid(48, 48);
        let (pic, grab) = compose(&[Piece { data: &px, size: (48, 48), at: (100, 200), side: 48 }], (110, 230)).unwrap();
        assert_eq!((pic.width, pic.height, grab), (48, 48, (10, 30)));
        assert_eq!(pic.data, px);
    }

    #[test]
    fn a_press_on_the_name_leaves_see_through_room_down_to_the_pointer() {
        let px = solid(48, 48);
        let (pic, grab) = compose(&[Piece { data: &px, size: (48, 48), at: (100, 200), side: 48 }], (124, 260)).unwrap();
        assert_eq!((pic.width, pic.height, grab), (48, 61, (24, 60)));
        assert_eq!(&pic.data[(60 * 48 + 24) * 4..][..4], &[0, 0, 0, 0]);
    }

    #[test]
    fn a_wide_picture_is_fitted_and_nothing_white_is_put_behind_it() {
        let px = solid(96, 48);
        let (pic, _) = compose(&[Piece { data: &px, size: (96, 48), at: (0, 0), side: 48 }], (24, 24)).unwrap();
        assert_eq!((pic.width, pic.height), (48, 48));
        assert_eq!(&pic.data[..4], &[0, 0, 0, 0], "above it");
        assert_eq!(&pic.data[(24 * 48 + 24) * 4..][..4], &[10, 20, 30, 255], "in it");
    }

    #[test]
    fn icons_far_from_the_pointer_and_broken_ones_are_left_out() {
        let px = solid(48, 48);
        let piece = |at, data| Piece { data, size: (48, 48), at, side: 48 };
        let (pic, grab) = compose(&[piece((0, 0), &px), piece((80, 0), &px), piece((2000, 0), &px)], (20, 20)).unwrap();
        assert_eq!((pic.width, pic.height, grab), (128, 48, (20, 20)));
        assert!(compose(&[piece((2000, 0), &px)], (20, 20)).is_none());
        assert!(compose(&[piece((0, 0), &px[..8])], (20, 20)).is_none());
    }
}
