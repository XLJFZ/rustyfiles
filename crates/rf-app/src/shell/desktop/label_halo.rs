//! The shadow of an icon's name: the letters themselves, blurred, on a picture of their own that is drawn under the white text.
//!
//! WHY (2026-12-30): it was a blurred box as wide as the line. On a plain wallpaper that box was what one saw: a dark smudge behind
//! every name, not a shadow. In the shape of the letters it hugs the words and leaves the picture between two names alone. GPUI blurs
//! boxes only, so the picture is made here, on a worker, once for a name at a size.
//!
//! Dark enough to read on a light picture full of detail, such a shadow alone looked like a hard black outline. So where the desktop
//! draws the wallpaper itself, the picture is a piece of the wallpaper: blurred, so that no line of it runs through the letters, and
//! darkened from pixel to pixel by what the white letters need there (nothing on a dark one). It has no edge, and the shadow over it is
//! faint. It belongs to one place on one wallpaper. An icon that is selected or being dragged, and one over a live wallpaper, gets the
//! shadow alone (black); how dark that is (`label_shadow`) is the picture's opacity.

use std::sync::Arc;

use gpui::SharedString;
use rf_win::thumbs::Bgra;

use super::label_shadow::{self, LightGrid};

/// The letters are drawn this many times bigger and averaged down: GDI rounds the width of every small letter to whole pixels, and the
/// line then ends a few pixels away from where GPUI's does.
const FINE: u32 = 4;
/// The share of black of the shadow's parts at their thickest: right below the letters, around them, and the wide one that only the
/// shadow without a wallpaper has.
const BELOW: f32 = 0.50;
const AROUND: f32 = 0.40;
const WIDE: f32 = 0.40;

/// What the picture depends on, in physical pixels.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub lines: Arc<[SharedString]>,
    pub family: SharedString,
    pub font: u32,
    /// The room one line has (its text stands in the middle), and its height.
    pub line: (u32, u32),
    /// For a piece of the wallpaper: which one (`LightGrid::id`), and where on it the picture's left upper corner lies.
    pub place: Option<(u64, (i32, i32))>,
}

fn radius(font: u32) -> usize {
    (font as usize + 6) / 12
}

/// How far the picture reaches past the lines on every side.
pub(super) fn room(font: u32) -> u32 {
    // (the passes of the widest blurs, and one to spare)
    11 * radius(font).max(1) as u32
}

/// How opaque the picture is for a `glow` that `label_shadow` asks for (0 on a dark picture, 0.6 on a white one).
pub(super) fn opacity(glow: f32) -> f32 {
    (0.45 + glow / 0.6 * 0.55).clamp(0.0, 1.0)
}

/// The picture. None when it belongs to a wallpaper that `grid` is not. It draws text and blurs: not on the interface thread.
pub(super) fn draw(key: &Key, grid: Option<&LightGrid>) -> Option<Bgra> {
    let behind = match key.place {
        Some((id, at)) => Some((grid.filter(|g| g.id == id)?, at)),
        None => None,
    };
    crate::ui_font::for_gdi(&key.family);
    let m = room(key.font);
    let (w, h) = (key.line.0 + 2 * m, key.line.1 * key.lines.len() as u32 + 2 * m);
    let mut ink = vec![0f32; w as usize * h as usize];
    for (n, text) in key.lines.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
        // (with the room above and below it: a tall letter is not cut)
        let tall = key.line.1 + 2 * m;
        let fine = rf_win::text_mask::line(text, &key.family, key.font * FINE, (w * FINE, tall * FINE), crate::rtl::first_strong_is_rtl(text), true)?;
        let top = n * key.line.1 as usize;
        for (y, rows) in fine.chunks_exact((w * FINE * FINE) as usize).enumerate() {
            for x in 0..w as usize {
                let sum: u32 = rows.chunks_exact((w * FINE) as usize).flat_map(|r| &r[x * FINE as usize..(x + 1) * FINE as usize]).map(|&a| a as u32).sum();
                let at = &mut ink[(top + y) * w as usize + x];
                *at = at.max(sum as f32 / (255 * FINE * FINE) as f32);
            }
        }
    }
    let mut data = Vec::with_capacity(ink.len() * 4);
    let r = radius(key.font).max(1);
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    match behind {
        None => {
            let wide = blurred(&ink, w as usize, 3 * r, 3);
            for (a, wide) in shade(&ink, w as usize, r).iter().zip(wide) {
                data.extend([0, 0, 0, byte(1.0 - (1.0 - a) * (1.0 - WIDE * (wide * 3.2).min(1.0)))]);
            }
        }
        Some((grid, at)) => {
            let soft = grid.soft(at, (w as usize, h as usize), (key.font as f32 / 2.0).max(5.0));
            for ((s, cover), color) in shade(&ink, w as usize, r).iter().zip(cloud(&ink, w as usize, r)).zip(soft) {
                let kept = label_shadow::kept(color);
                // The shadow follows the picture too: strongest where most of the light had to go.
                let s = s * (0.25 + (1.0 - kept)).min(0.7);
                // What lies over the wallpaper: the piece, `cover` thick, and the shadow on top of it.
                let alpha = 1.0 - (1.0 - cover) * (1.0 - s);
                let piece = if alpha > 0.0 { kept * cover * (1.0 - s) / alpha } else { 0.0 };
                data.extend(color.map(|c| byte(c * piece)));
                data.push(byte(alpha));
            }
        }
    }
    Some(Bgra { width: w, height: h, data })
}

/// The shadow (0..1) of letters that cover `ink`: a soft part around them and a closer one that has fallen a little.
fn shade(ink: &[f32], w: usize, r: usize) -> Vec<f32> {
    let mut fallen = vec![0f32; ink.len()];
    fallen[r * w..].copy_from_slice(&ink[..ink.len() - r * w]);
    let around = blurred(ink, w, 2 * r, 3);
    let below = blurred(&fallen, w, r, 2);
    around.iter().zip(&below).map(|(a, b)| 1.0 - (1.0 - AROUND * (a * 2.6).min(1.0)) * (1.0 - BELOW * (b * 1.5).min(1.0))).collect()
}

/// How thick (0..1) the piece of the wallpaper lies: whole under the letters and between them, gone a few pixels further, with no edge.
fn cloud(ink: &[f32], w: usize, r: usize) -> Vec<f32> {
    let near: Vec<f32> = blurred(ink, w, 2 * r, 3).iter().map(|a| (a * 5.0).min(1.0)).collect();
    blurred(&near, w, 2 * r, 2).iter().map(|a| (a * 1.12).min(1.0)).collect()
}

/// `passes` box blurs of radius `r` along both axes (nothing outside the picture).
fn blurred(src: &[f32], w: usize, r: usize, passes: usize) -> Vec<f32> {
    let h = src.len() / w;
    let mut a = src.to_vec();
    let mut b = vec![0f32; a.len()];
    // one axis: `count` lines that begin `next_line` apart, of `n` values `step` apart
    let run = |src: &[f32], dst: &mut [f32], count: usize, next_line: usize, n: usize, step: usize| {
        for l in 0..count {
            let at = |i: usize| l * next_line + i * step;
            let mut sum: f32 = (0..r.min(n)).map(|i| src[at(i)]).sum();
            for i in 0..n {
                if i + r < n {
                    sum += src[at(i + r)];
                }
                if i > r {
                    sum -= src[at(i - r - 1)];
                }
                dst[at(i)] = sum.max(0.0) / (2 * r + 1) as f32;
            }
        }
    };
    for _ in 0..passes {
        run(&a, &mut b, h, w, w, 1);
        run(&b, &mut a, w, 1, h, w);
    }
    a
}

#[cfg(test)]
mod tests {
    use super::{Key, blurred, draw, opacity, room};
    use crate::shell::desktop::label_shadow::{self, LightGrid};

    fn key(lines: &[&str], font: u32) -> Key {
        Key { lines: lines.iter().map(|s| gpui::SharedString::from(s.to_string())).collect(), family: "Segoe UI".into(), font, line: (font * 7, font * 5 / 4), place: None }
    }

    #[test]
    fn a_blur_keeps_the_amount_and_spreads_it_evenly() {
        let mut src = vec![0f32; 21 * 21];
        src[10 * 21 + 10] = 1.0;
        let out = blurred(&src, 21, 2, 3);
        assert!((out.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        assert!((out[10 * 21 + 7] - out[10 * 21 + 13]).abs() < 1e-5 && (out[7 * 21 + 10] - out[13 * 21 + 10]).abs() < 1e-5);
        assert_eq!(out[0], 0.0);
    }

    #[test]
    fn the_shadow_hugs_the_letters_and_fades_out_before_the_pictures_edge() {
        for font in [12, 15, 18, 24, 36] {
            let k = key(&["il", "Notes"], font);
            let p = draw(&k, None).expect("a picture");
            let (w, h) = (p.width as usize, p.height as usize);
            assert_eq!((p.width, p.height), (k.line.0 + 2 * room(font), 2 * k.line.1 + 2 * room(font)));
            let alpha = |x: usize, y: usize| p.data[(y * w + x) * 4 + 3];
            for x in 0..w {
                assert!(alpha(x, 0) <= 2 && alpha(x, h - 1) <= 2, "font {font}");
            }
            // "il" is a few pixels wide: beside it, where the longer second line still has its shadow, there is none
            let y = room(font) as usize + k.line.1 as usize / 2;
            assert!(alpha(w / 2, y) > 120, "font {font}: {}", alpha(w / 2, y));
            assert!(alpha(w / 2 - font as usize * 2, y) < 40, "font {font}: a box, not the letters");
        }
    }

    /// White letters on a white picture are read by the shadow alone: right beside the ink it has to darken the picture enough.
    #[test]
    fn the_edges_of_the_letters_read_on_a_white_picture() {
        for font in [12, 15, 18, 24] {
            let k = key(&["Notes"], font);
            let p = draw(&k, None).unwrap();
            let (w, tall) = (p.width, k.line.1 + 2 * room(font));
            let ink = rf_win::text_mask::line("Notes", "Segoe UI", font, (w, tall), false, true).unwrap();
            let covered = |x: i32, y: i32| x >= 0 && y >= 0 && x < w as i32 && y < tall as i32 && ink[(y * w as i32 + x) as usize] > 200;
            let mut beside = Vec::new();
            for y in 0..tall as i32 {
                for x in 0..w as i32 {
                    if ink[(y * w as i32 + x) as usize] == 0 && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| covered(x + dx, y + dy)) {
                        beside.push(p.data[((y * w as i32 + x) * 4 + 3) as usize] as f32 / 255.0);
                    }
                }
            }
            let mean = beside.iter().sum::<f32>() / beside.len() as f32 * opacity(0.6);
            let v = 1.0 - mean;
            let contrast = label_shadow::contrast(1.0, label_shadow::luminance((v, v, v)));
            assert!(contrast >= 4.5, "font {font}: {contrast} at {mean}");
        }
    }

    /// The name on a piece of the wallpaper, laid over the wallpaper as GPUI does it: (the picture's bytes, its size).
    fn laid_over(wall: &rf_win::thumbs::Bgra, k: &Key) -> (Vec<[f32; 3]>, usize) {
        let grid = LightGrid::new(wall);
        let at = (30, 20);
        let p = draw(&Key { place: Some((grid.id, at)), ..k.clone() }, Some(&grid)).expect("a picture");
        let w = p.width as usize;
        let out = p.data.as_chunks::<4>().0.iter().enumerate().map(|(i, c)| {
            let (x, y) = (i % w + at.0 as usize, i / w + at.1 as usize);
            let under = &wall.data[(y * wall.width as usize + x) * 4..];
            let a = c[3] as f32 / 255.0;
            std::array::from_fn(|n| (c[n] as f32 * a + under[n] as f32 * (1.0 - a)) / 255.0)
        }).collect();
        (out, w)
    }

    fn wall(at: impl Fn(u32, u32) -> u8) -> rf_win::thumbs::Bgra {
        let data = (0..240 * 160).flat_map(|i| { let c = at(i % 240, i / 240); [c, c, c, 255] }).collect();
        rf_win::thumbs::Bgra { width: 240, height: 160, data }
    }

    #[test]
    fn a_name_on_a_light_busy_wallpaper_stands_on_a_calm_dark_enough_ground() {
        let k = key(&["Notes", "Notes"], 12);
        let (out, w) = laid_over(&wall(|x, y| if (x / 3 + y / 3) % 2 == 0 { 255 } else { 150 }), &k);
        // the middle of the first line, letters or not
        let y = room(12) as usize + k.line.1 as usize / 2;
        let row: Vec<f32> = (w / 2 - 14..w / 2 + 14).map(|x| out[y * w + x][0]).collect();
        let (low, high) = row.iter().fold((1f32, 0f32), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(high - low < 0.16, "the squares still show: {low}..{high}");
        assert!(label_shadow::contrast(1.0, label_shadow::luminance((high, high, high))) >= 4.5, "{high}");
        // and the picture's corner is the wallpaper untouched
        assert!(out[0][0] > 0.98);
    }

    #[test]
    fn a_dark_wallpaper_is_hardly_touched_and_a_light_one_gets_what_it_needs() {
        let k = key(&["Notes"], 12);
        let change = |c: u8| {
            let (out, _) = laid_over(&wall(|_, _| c), &k);
            out.iter().map(|p| (c as f32 / 255.0 - p[0]).abs()).fold(0f32, f32::max)
        };
        assert!(change(30) < 0.06, "{}", change(30));
        assert!(change(110) < change(180) && change(180) < change(250));
        assert!(change(250) > 0.5);
    }

    #[test]
    fn a_picture_of_another_wallpaper_is_not_made() {
        let grid = LightGrid::new(&wall(|_, _| 9));
        assert!(draw(&Key { place: Some((grid.id + 1000, (0, 0))), ..key(&["a"], 12) }, Some(&grid)).is_none());
        assert!(draw(&Key { place: Some((grid.id, (0, 0))), ..key(&["a"], 12) }, None).is_none());
    }

    #[test]
    fn a_brighter_picture_gets_a_darker_shadow() {
        assert!(opacity(0.0) < opacity(0.3) && opacity(0.3) < opacity(0.6));
        assert_eq!(opacity(0.6), 1.0);
    }
}
