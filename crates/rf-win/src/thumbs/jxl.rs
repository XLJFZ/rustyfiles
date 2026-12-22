//! The pane needs sRGB even when a JPEG XL file specifies wide primaries or carries an ICC profile.
//! A shell thumbnail provider is optional and gives us no colour information with its bitmap.

use std::io::Read;
use std::path::Path;

use image::RgbaImage;
use jxl_oxide::{AllocTracker, EnumColourEncoding, JxlImage, RenderingIntent};

use super::Bgra;

pub(super) fn preview(path: &Path, size: u32) -> Option<Bgra> {
    const MAX_BYTES: u64 = 64 << 20;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES {
        return None;
    }
    let image = std::panic::catch_unwind(|| decode(file.take(MAX_BYTES), size)).ok()??;
    fit_preview(image, size.max(1))
}

// Keep the last display-size fit alpha-aware too. Straight RGB in transparent
// pixels must not bleed into neighbouring opaque pixels.
fn fit_preview(image: RgbaImage, size: u32) -> Option<Bgra> {
    use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images};
    let (w, h) = image.dimensions();
    if w.max(h) <= size {
        return Some(crate::look::decode::bgra_within(image, size));
    }
    let (tw, th) = fitted(w, h, size);
    let src = images::ImageRef::new(w, h, image.as_raw(), PixelType::U8x4).ok()?;
    let mut dst = images::Image::new(tw, th, PixelType::U8x4);
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom)).use_alpha(true);
    Resizer::new().resize(&src, &mut dst, &options).ok()?;
    Some(crate::look::decode::bgra_within(RgbaImage::from_raw(tw, th, dst.into_vec())?, size))
}

fn fitted(w: u32, h: u32, side: u32) -> (u32, u32) {
    let scale = side as f64 / w.max(h) as f64;
    let fit = |v: u32| ((v as f64 * scale).round() as u32).max(1);
    (fit(w), fit(h))
}

fn decode(reader: impl Read, size: u32) -> Option<RgbaImage> {
    // This decoder renders at the original resolution. Bound its working grids separately from
    // the outgoing RGBA buffer, and let the shell handle pictures beyond the pane's budget.
    let mut picture = JxlImage::builder().alloc_tracker(AllocTracker::with_limit(768 << 20)).read(reader).ok()?;
    let (w, h) = (picture.width(), picture.height());
    if !picture.is_loading_done() || w.max(h) > 32768 || u64::from(w) * u64::from(h) > 50_000_000 {
        return None;
    }
    let metadata = &picture.image_header().metadata;
    // The pane expects straight alpha. Do not reinterpret associated colour samples as straight.
    if metadata.ec_info.iter().any(|c| c.alpha_associated() == Some(true)) {
        return None;
    }
    let mut target = if metadata.grayscale() {
        EnumColourEncoding::gray_srgb(RenderingIntent::Relative)
    } else {
        EnumColourEncoding::srgb(RenderingIntent::Relative)
    };
    // Form a high-quality preview in linear light before fitting it to the pane.
    // Averaging encoded samples here darkens fine detail and specular highlights.
    let side = size.clamp(2048, 4096);
    let reduce = w.max(h) > side;
    if reduce {
        target.tf = jxl_oxide::color::TransferFunction::Linear;
    }
    // Request the transform before rendering, while the decoder still has the source precision.
    picture.request_color_encoding(target);
    if reduce {
        // A 34 MP photo exhausted the 768 MiB decoder budget before the first row (#4858).
        // Bound the working grids per render and filter only after joining the bands.
        let linear = render_linear(&mut picture, (8_000_000 / w).max(1))?;
        drop(picture);
        return Some(reduce_linear(linear, side));
    }
    let frame = picture.render_frame(0).ok()?;
    let mut stream = frame.stream();
    let channels = stream.channels() as usize;
    if (stream.width(), stream.height()) != (w, h) || !(1..=4).contains(&channels) {
        return None;
    }
    // The stream already applies the file's orientation and selects the first alpha channel.
    let mut rgba = RgbaImage::new(w, h);
    let mut row = vec![0u8; w as usize * channels];
    for pixels in rgba.rows_mut() {
        if stream.write_to_buffer(&mut row) != row.len() {
            return None;
        }
        for (dst, src) in pixels.zip(row.chunks_exact(channels)) {
            dst.0 = expand(src, 255)?;
        }
    }
    Some(rgba)
}

fn render_linear(picture: &mut JxlImage, band_rows: u32) -> Option<Linear> {
    let (w, h) = (picture.width(), picture.height());
    let mut linear = Linear::new(w, h);
    let mut rows = linear.rows_mut();
    for top in (0..h).step_by(band_rows as usize) {
        let height = band_rows.min(h - top);
        picture.set_image_region(jxl_oxide::CropInfo { left: 0, top, width: w, height });
        let frame = picture.render_frame_cropped(0).ok()?;
        let mut stream = frame.stream();
        let channels = stream.channels() as usize;
        if (stream.width(), stream.height()) != (w, height) || !(1..=4).contains(&channels) {
            return None;
        }
        let mut row = vec![0u16; w as usize * channels];
        for pixels in rows.by_ref().take(height as usize) {
            if stream.write_to_buffer(&mut row) != row.len() {
                return None;
            }
            for (dst, src) in pixels.zip(row.chunks_exact(channels)) {
                let [r, g, b, a] = expand(src, u16::MAX)?;
                let associate = |v: u16| ((u32::from(v) * u32::from(a) + 32767) / 65535) as u16;
                dst.0 = [associate(r), associate(g), associate(b), a];
            }
        }
    }
    Some(linear)
}

fn expand<T: Copy>(src: &[T], opaque: T) -> Option<[T; 4]> {
    Some(match *src {
        [v] => [v, v, v, opaque],
        [v, a] => [v, v, v, a],
        [r, g, b] => [r, g, b, opaque],
        [r, g, b, a] => [r, g, b, a],
        _ => return None,
    })
}

type Linear = image::ImageBuffer<image::Rgba<u16>, Vec<u16>>;

fn reduce_linear(src: Linear, side: u32) -> RgbaImage {
    let (w, h) = src.dimensions();
    let (tw, th) = fitted(w, h, side);
    let small = image::imageops::resize(&src, tw, th, image::imageops::FilterType::CatmullRom);
    drop(src);
    RgbaImage::from_fn(small.width(), small.height(), |x, y| {
        let [r, g, b, a] = small.get_pixel(x, y).0;
        let encode = |v: u16| {
            let l = v.min(a) as f32 / a.max(1) as f32;
            let s = if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            (s * 255.0).round() as u8
        };
        image::Rgba([encode(r), encode(g), encode(b), ((u32::from(a) + 128) / 257) as u8])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_convert::{Picture, PictureFormat, PictureOptions, encode_picture};

    #[test]
    fn cropped_bands_keep_every_row_including_the_short_last_band() {
        let rgba: Vec<u8> = (0..32).flat_map(|y| [y * 7, 96, 45, 255].repeat(64)).collect();
        let picture = Picture { width: 64, height: 32, rgba: &rgba };
        let bytes = encode_picture(picture, PictureFormat::Jxl, &PictureOptions::default()).unwrap();
        let mut image = JxlImage::builder().read(bytes.as_slice()).unwrap();
        let full = render_linear(&mut image, 32).unwrap();
        assert_ne!(full.get_pixel(0, 0), full.get_pixel(0, 31));
        assert_eq!(render_linear(&mut image, 13).unwrap(), full);
    }

    #[test]
    fn highlights_are_averaged_in_linear_light() {
        let mut pair = Linear::new(2, 1);
        pair.put_pixel(0, 0, image::Rgba([65535; 4]));
        pair.put_pixel(1, 0, image::Rgba([0, 0, 0, 65535]));
        assert_eq!(reduce_linear(pair.clone(), 1).get_pixel(0, 0).0, [188, 188, 188, 255]);
        pair.put_pixel(1, 0, image::Rgba([0; 4]));
        let pixel = reduce_linear(pair, 1).get_pixel(0, 0).0;
        assert_eq!(&pixel[..3], &[255; 3]);
        assert!(pixel[3].abs_diff(128) <= 1);
        let edge = RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 0]).unwrap();
        let b = fit_preview(edge, 1).unwrap();
        assert!(b.data[2] >= 253 && b.data[0] == 0 && b.data[3].abs_diff(128) <= 1);
    }

    #[test]
    fn a_jpeg_xl_preview_keeps_colour_and_straight_alpha() {
        for alpha in [128, 255] {
            let rgba = [210, 96, 45, alpha].repeat(64 * 32);
            let picture = Picture { width: 64, height: 32, rgba: &rgba };
            let bytes = encode_picture(picture, PictureFormat::Jxl, &PictureOptions::default()).unwrap();
            let image = decode(bytes.as_slice(), 32).unwrap();
            assert_eq!(image.dimensions(), (64, 32));
            let b = fit_preview(image, 32).unwrap();
            assert_eq!((b.width, b.height), (32, 16));
            let px = &b.data[..4];
            assert_eq!(px[3], alpha);
            assert!(px[0].abs_diff(45) <= 8 && px[1].abs_diff(96) <= 8 && px[2].abs_diff(210) <= 8, "{px:?}");
            assert!(decode(&bytes[..4], 32).is_none());
        }
    }
}
