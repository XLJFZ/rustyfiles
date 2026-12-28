//! A soft shadow layer for an icon bitmap, drawn under the icon so a white or light grey icon still shows on light glass. Pure: a
//! bitmap in, a bitmap out.
//!
//! The layer is the icon with a [`margin`] of room on every side, black, and its alpha is the icon's alpha moved down and blurred, times
//! [`STRENGTH`]. The pictures are straight alpha (as `resample` makes them), and black is the same straight or premultiplied, so the
//! layer fits either. It is drawn centred on the icon, reaching `margin` past each edge.
//!
//! WHY THE ROOM (a user on Discord, 2026-12-21): the layer used to be exactly as big as the icon, so an icon that fills its square (a
//! browser's round logo) had the part of its shadow that falls past its edges cut off, a straight line under it.

use crate::thumbs::Bgra;

/// The shadow's darkest alpha, as a share of full.
pub const STRENGTH: f32 = 0.35;

/// How far the shadow falls and how far it is blurred, in px, for an icon `h` px tall: a 16 px tray icon 1 and 1, a 48 to 64 px
/// dock icon 2 and 2.
fn reach(h: u32) -> usize {
    (((h + 16) / 32) as usize).max(1)
}

/// The room the layer has past each edge of an icon `h` px tall: the fall (`reach`) and the two blur passes (`reach` each), and one row
/// more so that the last one the blur reaches is inside the layer.
pub fn margin(h: u32) -> u32 {
    3 * reach(h) as u32 + 1
}

/// The side of the icon a layer `side` px wide was made for (the layer is `side + 2 * margin(side)`), for drawing the layer at the right
/// size around the icon. `None` for a side no icon gives.
pub fn icon_side_of(layer_side: u32) -> Option<u32> {
    (0..=layer_side).rev().find(|&h| h + 2 * margin(h) == layer_side)
}

/// A box blur of radius `r` along one line (outside the line is transparent).
fn blur_line(src: &[f32], dst: &mut [f32], r: usize) {
    let n = src.len();
    let k = (2 * r + 1) as f32;
    for (i, d) in dst.iter_mut().enumerate() {
        *d = src[i.saturating_sub(r)..(i + r + 1).min(n)].iter().sum::<f32>() / k;
    }
}

/// The shadow of `src`: [`margin`] px bigger on every side, black, with the icon's alpha moved down and blurred (two box passes along
/// each axis).
pub fn shadow(src: &Bgra) -> Bgra {
    let (iw, ih) = (src.width as usize, src.height as usize);
    let m = margin(src.height) as usize;
    let (w, h) = (iw + 2 * m, ih + 2 * m);
    let mut out = Bgra { width: w as u32, height: h as u32, data: vec![0; w * h * 4] };
    if iw == 0 || ih == 0 || src.data.len() < iw * ih * 4 {
        return out;
    }
    let r = reach(src.height);
    let mut a = vec![0f32; w * h];
    for y in 0..ih {
        for x in 0..iw {
            a[(y + m + r) * w + x + m] = src.data[(y * iw + x) * 4 + 3] as f32;
        }
    }
    let mut tmp = vec![0f32; w.max(h)];
    let mut line = vec![0f32; w.max(h)];
    for _ in 0..2 {
        for row in a.chunks_exact_mut(w) {
            blur_line(row, &mut tmp[..w], r);
            row.copy_from_slice(&tmp[..w]);
        }
        for x in 0..w {
            for y in 0..h {
                line[y] = a[y * w + x];
            }
            blur_line(&line[..h], &mut tmp[..h], r);
            for y in 0..h {
                a[y * w + x] = tmp[y];
            }
        }
    }
    for (px, v) in out.data.chunks_exact_mut(4).zip(&a) {
        px[3] = (v * STRENGTH).round() as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(size: u32, from: u32, to: u32, alpha: u8) -> Bgra {
        let mut b = Bgra { width: size, height: size, data: vec![0; (size * size * 4) as usize] };
        for y in from..to {
            for x in from..to {
                let i = ((y * size + x) * 4) as usize;
                b.data[i..i + 4].copy_from_slice(&[255, 255, 255, alpha]);
            }
        }
        b
    }

    fn alpha(b: &Bgra, x: u32, y: u32) -> u8 {
        b.data[((y * b.width + x) * 4 + 3) as usize]
    }

    #[test]
    fn nothing_in_nothing_out() {
        for size in [16, 48, 64] {
            let s = shadow(&square(size, 0, 0, 0));
            let side = size + 2 * margin(size);
            assert_eq!((s.width, s.height), (side, side));
            assert!(s.data.iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn the_shadow_falls_below_the_icon_and_not_above_it() {
        for size in [16u32, 64] {
            let (from, to) = (size * 3 / 8, size * 5 / 8);
            let s = shadow(&square(size, from, to, 255));
            // (in the layer, the icon's pixel (x, y) is at (x + m, y + m))
            let m = margin(size);
            let (mid, from, to) = (size / 2 + m, from + m, to + m);
            assert!(alpha(&s, mid, to) > 0, "just below the bottom edge ({size} px)");
            assert!(alpha(&s, mid, to + 1) > 0);
            // the shift and the blur together reach `2 * reach - reach` above the top edge: the rows above that are clear
            let clear = from.saturating_sub(reach(size) as u32 + 1);
            for y in 0..clear {
                assert!((0..s.width).all(|x| alpha(&s, x, y) == 0), "row {y} of {size}");
            }
            assert!(alpha(&s, mid, mid) > alpha(&s, mid, from.saturating_sub(1)), "denser under the icon than at its top edge");
        }
    }

    #[test]
    fn the_shadow_is_black_and_never_darker_than_its_strength() {
        let s = shadow(&square(64, 8, 56, 255));
        assert!(s.data.chunks_exact(4).all(|p| p[..3] == [0, 0, 0]));
        let top = s.data.chunks_exact(4).map(|p| p[3]).max().unwrap();
        assert!(top > 0 && top as f32 <= STRENGTH * 255.0 + 1.0, "{top}");
        // a half see-through icon casts half the shadow
        let half = shadow(&square(64, 8, 56, 128)).data.chunks_exact(4).map(|p| p[3]).max().unwrap();
        assert!(half < top);
    }

    /// An icon that fills its whole square keeps all of its shadow: the layer has room past every edge, and the last row and column of
    /// the layer are clear (nothing was cut there).
    #[test]
    fn an_icon_that_fills_its_square_keeps_its_whole_shadow() {
        for size in [16u32, 48, 64] {
            let s = shadow(&square(size, 0, size, 255));
            let m = margin(size);
            assert!(alpha(&s, size / 2 + m, size + m) > 0, "the shadow falls past the icon's bottom edge ({size} px)");
            let last = s.height - 1;
            assert!((0..s.width).all(|x| alpha(&s, x, last) == 0), "the layer's last row is clear ({size} px)");
            assert!((0..s.height).all(|y| alpha(&s, s.width - 1, y) == 0 && alpha(&s, 0, y) == 0), "its sides are clear ({size} px)");
        }
    }

    #[test]
    fn the_icon_side_is_found_back_from_the_layer() {
        for size in [1u32, 16, 24, 32, 47, 48, 64, 96, 137, 256] {
            assert_eq!(icon_side_of(size + 2 * margin(size)), Some(size), "{size}");
        }
    }

    #[test]
    fn reach_grows_with_the_icon() {
        assert_eq!([reach(16), reach(24), reach(32), reach(48), reach(64), reach(137)], [1, 1, 1, 2, 2, 4]);
    }

    #[test]
    fn a_bitmap_shorter_than_it_says_gives_an_empty_shadow() {
        let s = shadow(&Bgra { width: 8, height: 8, data: vec![255; 10] });
        assert!(s.data.iter().all(|&b| b == 0));
    }
}
