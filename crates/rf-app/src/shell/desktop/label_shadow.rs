//! The wallpaper worker measures the light behind each name, and how dark the shadow under the white letters has to be for it
//! (`label_halo` draws that shadow). Until the shadow's picture is there, one faint copy directly below the ink stands in for it.

use rf_core::desktop::geom::{Rect, Rgb, Size};
use rf_win::thumbs::Bgra;

pub const TEXT_ALPHA: f32 = 1.0;
const COPY_ALPHA: f32 = 0.26;
pub(super) const SELECTION_ALPHA: f32 = 0.34;
// White at 4.5:1 allows (1 + 0.05) / 4.5 - 0.05 behind it.
const LIGHT_LIMIT: f32 = 0.183;

/// How far around the words the picture is measured, and the shadow's strength when the picture is unavailable, for instance when a live wallpaper draws behind us.
pub const GLOW_ALPHA: f32 = 0.42;
const GLOW_BLUR_EM: f32 = 0.6;
const GLOW_SPREAD_EM: f32 = 0.08;
const GLOW_PAD_EM: f32 = 0.2;
const GLOW_DROP_EM: f32 = 0.08;

pub fn glow_drop(font: f32) -> f32 {
    font * GLOW_DROP_EM
}

/// (blur radius, spread, horizontal padding) of the glow for a font of `font` logical pixels.
pub fn glow(font: f32) -> (f32, f32, f32) {
    (font * GLOW_BLUR_EM, font * GLOW_SPREAD_EM, font * GLOW_PAD_EM)
}

/// GPUI snaps absolute offsets to device pixels. Half-pixel copies landed under the white ink.
pub fn drop_offset(enabled: bool, window_scale: f32) -> Option<f32> {
    enabled.then(|| 1.0 / window_scale)
}

fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Relative luminance (WCAG) of an sRGB colour, each channel 0..1.
pub fn luminance(rgb: (f32, f32, f32)) -> f32 {
    relative(linear(rgb.0), linear(rgb.1), linear(rgb.2))
}

fn relative(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// The wallpaper is already composited over the monitor's background colour and opaque.
fn bgra_light([b, g, r, _]: [u8; 4]) -> f64 {
    static LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| std::array::from_fn(|i| linear(i as f32 / 255.0)));
    let table = &*LINEAR;
    relative(table[r as usize], table[g as usize], table[b as usize]) as f64
}

/// Keep the second moment too: averaging each block first would make a fine checkerboard look calm.
const BLOCK: u32 = 8;

pub(super) struct LightGrid {
    size: Size,
    blocks: Vec<(f64, f64)>,
    /// The mean colour of each block (blue, green, red as stored, 0..1): the picture as `soft` blurs it.
    colors: Vec<[f32; 3]>,
    /// Tells this picture from the one before it.
    pub id: u64,
}

static NEXT_GRID_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl LightGrid {
    /// One colour everywhere, without making a full-screen bitmap to measure it (issue 4488).
    pub(super) fn solid(bg: Rgb) -> Self {
        let l = bgra_light([bg.2, bg.1, bg.0, 255]);
        let color = [bg.2 as f32 / 255.0, bg.1 as f32 / 255.0, bg.0 as f32 / 255.0];
        Self { size: Size::new(1, 1), blocks: vec![(l, l * l)], colors: vec![color], id: NEXT_GRID_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }
    }

    pub(super) fn new(bitmap: &Bgra) -> Self {
        let size = Size::new(bitmap.width, bitmap.height);
        let stride = size.w.div_ceil(BLOCK) as usize;
        let mut blocks = vec![(0.0, 0.0); stride * size.h.div_ceil(BLOCK) as usize];
        let mut colors = vec![[0f32; 3]; blocks.len()];
        for (y, row) in bitmap.data.as_chunks::<4>().0.chunks(size.w.max(1) as usize).enumerate() {
            let start = y / BLOCK as usize * stride;
            for (x, pixels) in row.chunks(BLOCK as usize).enumerate() {
                let (sum, squares) = &mut blocks[start + x];
                let mut tint = [0u32; 3];
                for &pixel in pixels {
                    for (t, c) in tint.iter_mut().zip(pixel) {
                        *t += c as u32;
                    }
                    let l = bgra_light(pixel);
                    *sum += l;
                    *squares += l * l;
                }
                // (the last blocks can be cut off at the picture's edge)
                let rows = BLOCK.min(size.h - y as u32 / BLOCK * BLOCK);
                let of = (rows * pixels.len() as u32 * 255) as f32;
                for (c, t) in colors[start + x].iter_mut().zip(tint) {
                    *c += t as f32 / of;
                }
            }
        }
        Self { size, blocks, colors, id: NEXT_GRID_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }
    }

    /// The picture blurred by `sigma` pixels, `w` x `h` pixels from `at` on. Past the picture's edge its outermost colours go on.
    pub(super) fn soft(&self, at: (i32, i32), (w, h): (usize, usize), sigma: f32) -> Vec<[f32; 3]> {
        let stride = self.size.w.div_ceil(BLOCK) as usize;
        if self.colors.is_empty() {
            return vec![[0.0; 3]; w * h];
        }
        if let &[c] = self.colors.as_slice() {
            return vec![c; w * h];
        }
        // For each pixel of one axis, the blocks around it and how much each of them counts.
        let near = |from: i32, n: usize, blocks: usize| -> Vec<(usize, Vec<f32>)> {
            let side = BLOCK as f32;
            let reach = (sigma * 3.0 / side).ceil() as i32;
            (0..n as i32).map(|i| {
                let place = ((from + i) as f32 + 0.5).clamp(0.0, blocks as f32 * side) / side - 0.5;
                let middle = place.round() as i32;
                let first = (middle - reach).clamp(0, blocks as i32 - 1);
                let last = (middle + reach).clamp(0, blocks as i32 - 1);
                let mut share: Vec<f32> = (first..=last).map(|b| (-((b as f32 - place) * side / sigma).powi(2) / 2.0).exp()).collect();
                let sum: f32 = share.iter().sum();
                share.iter_mut().for_each(|s| *s /= sum);
                (first as usize, share)
            }).collect()
        };
        let mix = |colors: &mut dyn Iterator<Item = (f32, [f32; 3])>| colors.fold([0f32; 3], |m, (s, c)| [m[0] + s * c[0], m[1] + s * c[1], m[2] + s * c[2]]);
        let rows = near(at.1, h, self.colors.len() / stride);
        let columns = near(at.0, w, stride);
        let mut out = Vec::with_capacity(w * h);
        for (top, down) in &rows {
            let row: Vec<[f32; 3]> = (0..stride).map(|x| mix(&mut down.iter().enumerate().map(|(n, &s)| (s, self.colors[(top + n) * stride + x])))).collect();
            out.extend(columns.iter().map(|(left, across)| mix(&mut across.iter().enumerate().map(|(n, &s)| (s, row[left + n])))));
        }
        out
    }

    /// Mean and standard deviation in bitmap pixels. Weight partial blocks by how much of the name they cover.
    fn sample(&self, rect: Rect) -> Option<(f32, f32)> {
        let bounds = Rect::from_size(0, 0, self.size.w, self.size.h);
        let r = rect.intersect(&bounds);
        if r.is_empty() {
            return None;
        }
        let stride = self.size.w.div_ceil(BLOCK);
        let (mut sum, mut squares) = (0.0, 0.0);
        for y in r.top as u32 / BLOCK..(r.bottom as u32).div_ceil(BLOCK) {
            for x in r.left as u32 / BLOCK..(r.right as u32).div_ceil(BLOCK) {
                let block = Rect::from_size((x * BLOCK) as i32, (y * BLOCK) as i32, BLOCK, BLOCK).intersect(&bounds);
                let weight = block.intersect(&r).area() as f64 / block.area() as f64;
                let (s, q) = self.blocks[(y * stride + x) as usize];
                sum += s * weight;
                squares += q * weight;
            }
        }
        let mean = sum / r.area() as f64;
        let variance = squares / r.area() as f64 - mean * mean;
        Some((mean as f32, variance.max(0.0).sqrt() as f32))
    }
}

/// How much of a colour (blue, green, red, 0..1) may stay behind white letters for them to read at 4.5:1. 1 on a dark one.
pub(super) fn kept([b, g, r]: [f32; 3]) -> f32 {
    (LIGHT_LIMIT / luminance((r, g, b)).max(LIGHT_LIMIT)).powf(1.0 / 2.2)
}

/// The same canvas can be shown at different sizes in the preview. The bitmap fills the shown rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Area {
    pub canvas: Size,
    pub text: Rect,
    pub font: u32,
}

impl Area {
    fn on_picture(self, size: Size) -> Rect {
        let (blur, spread, pad) = glow(self.font as f32);
        let drop = glow_drop(self.font as f32);
        let reach = blur + spread;
        let sx = size.w as f32 / self.canvas.w.max(1) as f32;
        let sy = size.h as f32 / self.canvas.h.max(1) as f32;
        Rect::new(
            ((self.text.left as f32 - pad - reach) * sx).floor() as i32,
            ((self.text.top as f32 + drop - reach) * sy).floor() as i32,
            ((self.text.right as f32 + pad + reach) * sx).ceil() as i32,
            ((self.text.bottom as f32 + drop + reach) * sy).ceil() as i32,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Strength {
    pub glow: f32,
    pub copy: f32,
}

impl Strength {
    fn choose(mean: f32, spread: f32) -> Self {
        let needed = 1.0 - LIGHT_LIMIT / mean.max(LIGHT_LIMIT);
        Self::quantised(needed + spread)
    }

    fn quantised(alpha: f32) -> Self {
        // Round up so a step never costs contrast. Above the cap we rely on the renderer
        // blending black over encoded channels, which darkens the picture more than linear blending.
        const MAX: f32 = 0.6;
        let glow = (alpha * 20.0).ceil().clamp(0.0, MAX * 20.0) / 20.0;
        Self { glow, copy: COPY_ALPHA * (0.5 + 0.5 * glow / MAX) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shadow {
    pub normal: Strength,
    pub selected: Strength,
}

impl Shadow {
    const FALLBACK: Strength = Strength { glow: GLOW_ALPHA, copy: COPY_ALPHA };
    pub const FIXED: Self = Self { normal: Self::FALLBACK, selected: Self::FALLBACK };

    pub fn for_area(grid: &LightGrid, area: Area) -> Self {
        let Some((mean, spread)) = grid.sample(area.on_picture(grid.size)) else { return Self::FIXED };
        Self::choose(mean, spread)
    }

    fn choose(mean: f32, spread: f32) -> Self {
        let normal = Strength::choose(mean, spread);
        // A pale selection can brighten a mid-tone enough to lose contrast. Allow for the lightest
        // accent in encoded sRGB so a selection or theme change never has to sample the picture again.
        let encoded = |l: f32| if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        let fill = encoded(mean) * (1.0 - SELECTION_ALPHA) + SELECTION_ALPHA;
        let selected = Strength::quantised(normal.glow.max(1.0 - encoded(LIGHT_LIMIT) / fill));
        Self { normal, selected }
    }
}

/// WCAG contrast ratio of two luminances.
pub fn contrast(a: f32, b: f32) -> f32 {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// The renderer blends black over encoded channels. Check the glow under the words alone,
/// without counting the faint copy below them towards contrast.
pub fn contrast_encoded_blend(bg: (f32, f32, f32)) -> f32 {
    contrast_under_glow(bg, Strength::choose(luminance(bg), 0.0).glow)
}

fn contrast_under_glow(bg: (f32, f32, f32), glow: f32) -> f32 {
    let keep = 1.0 - glow;
    contrast(luminance((TEXT_ALPHA, TEXT_ALPHA, TEXT_ALPHA)), luminance((bg.0 * keep, bg.1 * keep, bg.2 * keep)))
}

/// The colour of the selection fill over the picture `bg`: `accent` at `alpha` (the view's `sel_bg`).
pub fn selected_over(bg: (f32, f32, f32), accent: (f32, f32, f32), alpha: f32) -> (f32, f32, f32) {
    let mix = |b: f32, a: f32| b * (1.0 - alpha) + a * alpha;
    (mix(bg.0, accent.0), mix(bg.1, accent.1), mix(bg.2, accent.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
    const MID: (f32, f32, f32) = (0.5, 0.5, 0.5);
    const BLACK: (f32, f32, f32) = (0.0, 0.0, 0.0);

    #[test]
    fn the_wallpaper_is_bgra_and_light_is_linear() {
        for (pixel, expected) in [
            ([0, 0, 0, 255], 0.0),
            ([255, 255, 255, 255], 1.0),
            ([0, 0, 255, 255], 0.2126),
            ([0, 255, 0, 255], 0.7152),
            ([255, 0, 0, 255], 0.0722),
            ([10, 10, 10, 255], 0.00303527),
            ([128, 128, 128, 255], 0.2158605),
        ] {
            assert!((bgra_light(pixel) - expected).abs() < 1e-6, "{pixel:?}");
        }
    }

    #[test]
    fn a_rectangle_counts_only_its_part_of_the_picture_even_at_the_last_short_block() {
        let mut data = Vec::new();
        for y in 0..11 {
            for x in 0..13 {
                let c = if x >= 8 && y >= 8 { 255 } else { 0 };
                data.extend([c, c, c, 255]);
            }
        }
        let grid = LightGrid::new(&Bgra { width: 13, height: 11, data });
        assert_eq!(grid.sample(Rect::new(-5, -2, 8, 11)), Some((0.0, 0.0)));
        assert_eq!(grid.sample(Rect::new(8, 8, 20, 20)), Some((1.0, 0.0)));
        assert_eq!(grid.sample(Rect::new(3, 8, 13, 11)), Some((0.5, 0.5)));
        assert_eq!(grid.sample(Rect::new(13, 0, 16, 10)), None);
        let (mean, spread) = grid.sample(Rect::new(6, 6, 10, 10)).unwrap();
        assert_eq!(mean, 0.25);
        assert!((spread - 0.1875f32.sqrt()).abs() < 1e-6);
    }

    #[test]
    fn the_soft_picture_keeps_flat_colours_and_loses_fine_lines() {
        let (w, h) = (69u32, 43u32);
        let grid = |at: &dyn Fn(u32, u32) -> [u8; 3]| {
            let data = (0..w * h).flat_map(|i| { let [b, g, r] = at(i % w, i / w); [b, g, r, 255] }).collect();
            LightGrid::new(&Bgra { width: w, height: h, data })
        };
        // (one colour everywhere, also in the cut-off blocks at the edge and past it)
        for c in grid(&|_, _| [51, 102, 204]).soft((-10, 20), (90, 40), 6.0) {
            assert!((c[0] - 0.2).abs() < 1e-3 && (c[1] - 0.4).abs() < 1e-3 && (c[2] - 0.8).abs() < 1e-3, "{c:?}");
        }
        for c in grid(&|x, _| if x % 4 < 2 { [255; 3] } else { [0; 3] }).soft((10, 10), (40, 20), 6.0) {
            assert!((c[0] - 0.5).abs() < 0.03, "{c:?}");
        }
        // a dark half and a light half run into each other without a step
        let edge = grid(&|x, _| if x < 32 { [0; 3] } else { [255; 3] }).soft((0, 20), (64, 1), 6.0);
        assert!(edge[4][0] < 0.02 && edge[60][0] > 0.98);
        assert!(edge.windows(2).all(|p| (-1e-4..0.08).contains(&(p[1][0] - p[0][0]))));
    }

    #[test]
    fn only_as_much_of_the_picture_is_taken_away_as_the_letters_need() {
        assert_eq!(kept([0.0; 3]), 1.0);
        assert_eq!(kept([0.4; 3]), 1.0);
        for c in [[1.0; 3], [0.8; 3], [0.6; 3], [0.2, 0.9, 1.0], [0.0, 1.0, 1.0], [1.0, 1.0, 0.0]] {
            let k = kept(c);
            let under = contrast(1.0, luminance((c[2] * k, c[1] * k, c[0] * k)));
            assert!((4.4..5.2).contains(&under), "{c:?}: {under}");
        }
    }

    #[test]
    fn fine_texture_needs_more_glow_than_a_flat_patch_of_the_same_brightness() {
        let data = (0..64).flat_map(|i| {
            let c = if i % 8 == 0 { 255 } else { 0 };
            [c, c, c, 255]
        }).collect();
        let grid = LightGrid::new(&Bgra { width: 8, height: 8, data });
        let text = Rect::new(0, 0, 8, 8);
        let (mean, spread) = grid.sample(text).unwrap();
        assert_eq!(mean, 0.125);
        assert!((spread - (mean * (1.0 - mean)).sqrt()).abs() < 1e-6);
        let busy = Shadow::for_area(&grid, Area { canvas: grid.size, text, font: 12 }).normal;
        let calm = Strength::choose(mean, 0.0);
        assert!(busy.glow > calm.glow && busy.copy > calm.copy);
    }

    #[test]
    fn the_preview_scales_the_words_and_the_glow_together() {
        let area = Area { canvas: Size::new(200, 100), text: Rect::new(40, 30, 80, 60), font: 12 };
        assert_eq!(area.on_picture(area.canvas), Rect::new(29, 22, 91, 70));
        assert_eq!(area.on_picture(Size::new(100, 50)), Rect::new(14, 11, 46, 35));
    }

    #[test]
    fn glow_rounds_up_to_twentieths_and_the_copy_keeps_at_least_half_its_strength() {
        assert_eq!(Strength::choose(0.0, 0.0), Strength { glow: 0.0, copy: 0.13 });
        assert_eq!(Strength::choose(1.0, 0.0), Strength { glow: 0.6, copy: 0.26 });
        assert_eq!(Strength::choose(luminance(MID), 0.0).glow, 0.15);
        assert_eq!(Strength::choose(0.2, 0.0).glow, 0.10);
        assert_eq!(Strength::choose(0.201, 0.0).glow, 0.10);
        for i in 0..=1000 {
            let mean = i as f32 / 1000.0;
            for spread in [0.0, 0.1, 0.5] {
                let s = Strength::choose(mean, spread);
                assert!((0.0..=0.6).contains(&s.glow) && (0.13..=0.26).contains(&s.copy));
                assert!((s.glow * 20.0).fract().abs() < 1e-5);
                if mean * 0.4 <= 0.183 {
                    assert!(contrast(1.0, mean * (1.0 - s.glow)) >= 4.5, "{mean} {s:?}");
                }
            }
        }
    }

    #[test]
    fn the_name_reads_on_white_on_a_mid_tone_and_on_black() {
        assert!(contrast_encoded_blend(WHITE) >= 4.5, "{}", contrast_encoded_blend(WHITE));
        assert!(contrast_encoded_blend(MID) >= 4.5, "{}", contrast_encoded_blend(MID));
        assert!(contrast_encoded_blend(BLACK) >= 15.0, "{}", contrast_encoded_blend(BLACK));
        // and the shadow is no worse for any grey in between
        for g in 0..=20 {
            let v = g as f32 / 20.0;
            assert!(contrast_encoded_blend((v, v, v)) >= 4.5, "grey {v}");
        }
        // a saturated light picture (yellow, cyan) is the hard case after white
        for bg in [(1.0, 1.0, 0.0), (0.0, 1.0, 1.0), (1.0, 0.9, 0.2)] {
            assert!(contrast_encoded_blend(bg) >= 4.5, "{bg:?}");
        }
    }

    #[test]
    fn the_linear_model_is_the_cautious_one() {
        // Blending black over encoded values darkens a grey at least as much as blending in linear light.
        for g in 0..=20 {
            let v = g as f32 / 20.0;
            let mean = luminance((v, v, v));
            let under = mean * (1.0 - Strength::choose(mean, 0.0).glow);
            assert!(contrast_encoded_blend((v, v, v)) >= contrast(1.0, under) - 1e-4, "grey {v}");
        }
    }

    #[test]
    fn the_ink_does_not_depend_on_the_theme_and_the_selection_fill_keeps_it_readable() {
        // light-theme and dark-theme accents of Windows (a deep blue, a light blue) over a white and a mid-grey picture
        for accent in [(0.0, 0.47, 0.83), (0.38, 0.80, 1.0), (0.85, 0.2, 0.2), WHITE] {
            for g in 0..=100 {
                let v = g as f32 / 100.0;
                let bg = (v, v, v);
                let fill = selected_over(bg, accent, SELECTION_ALPHA);
                let shadow = Shadow::choose(luminance(bg), 0.0);
                assert!(contrast_under_glow(fill, shadow.selected.glow) >= 4.5, "accent {accent:?} over {bg:?}");
            }
        }
    }

    #[test]
    fn the_single_copy_is_one_device_pixel_below_the_letters_at_every_scale() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 3.0] {
            let dy = drop_offset(true, scale).unwrap();
            assert_eq!((dy * scale - 0.5).ceil(), 1.0);
        }
    }

    #[test]
    fn the_glow_is_soft_and_follows_the_text_size() {
        let (blur, spread, pad) = glow(12.0);
        assert!(blur >= 6.0 && blur <= 9.0, "soft enough to read as a halo, not a box: {blur}");
        assert!(spread < blur / 4.0, "mostly blur, hardly any solid edge");
        assert!(pad > 0.0 && pad < 4.0);
        assert_eq!(glow(24.0).0, 2.0 * blur, "twice the text, twice the blur");
        assert!(GLOW_ALPHA > 0.3 && GLOW_ALPHA < 0.55, "darkens the picture under the words without hiding it");
    }

    #[test]
    fn a_solid_light_grid_matches_a_full_bitmap_of_the_same_colour() {
        let bg = Rgb(195, 0, 82);
        let (w, h) = (64, 48);
        let data = [bg.2, bg.1, bg.0, 255].repeat((w * h) as usize);
        let full = LightGrid::new(&Bgra { width: w, height: h, data });
        let solid = LightGrid::solid(bg);
        assert_ne!(full.id, solid.id, "each light grid gets its own id");
        let area = Area { canvas: Size::new(w, h), text: Rect::new(10, 12, 50, 30), font: 12 };
        assert_eq!(Shadow::for_area(&solid, area), Shadow::for_area(&full, area), "label shadows match the bitmap");
        let far = Area { canvas: Size::new(3094, 1264), text: Rect::new(2900, 1100, 3000, 1130), font: 12 };
        assert_eq!(Shadow::for_area(&solid, far), Shadow::for_area(&full, area), "a far icon on a wide desktop reads the same colour");
        let got = solid.soft((10, 12), (8, 4), 6.0);
        let want = full.soft((10, 12), (8, 4), 6.0);
        assert_eq!(got.len(), want.len());
        for (a, b) in got.iter().zip(&want) {
            for i in 0..3 {
                assert!((a[i] - b[i]).abs() < 1e-5, "blurred colour channel {i} matches the bitmap");
            }
        }
    }

    #[test]
    fn turning_off_listview_shadow_leaves_only_the_white_text() {
        assert!(drop_offset(false, 1.0).is_none());
        assert_eq!(TEXT_ALPHA, 1.0);
    }
}
