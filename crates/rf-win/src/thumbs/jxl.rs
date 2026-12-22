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
    let image = std::panic::catch_unwind(|| decode(file.take(MAX_BYTES))).ok()??;
    Some(crate::look::decode::bgra_within(image, size.max(1)))
}

fn decode(reader: impl Read) -> Option<RgbaImage> {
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
    let target = if metadata.grayscale() {
        EnumColourEncoding::gray_srgb(RenderingIntent::Relative)
    } else {
        EnumColourEncoding::srgb(RenderingIntent::Relative)
    };
    // Request the transform before rendering, while the decoder still has the source precision.
    picture.request_color_encoding(target);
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
            dst.0 = match *src {
                [v] => [v, v, v, 255],
                [v, a] => [v, v, v, a],
                [r, g, b] => [r, g, b, 255],
                [r, g, b, a] => [r, g, b, a],
                _ => return None,
            };
        }
    }
    Some(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_convert::{Picture, PictureFormat, PictureOptions, encode_picture};

    #[test]
    fn a_jpeg_xl_preview_keeps_colour_and_straight_alpha() {
        for alpha in [128, 255] {
            let rgba = [210, 96, 45, alpha].repeat(64 * 32);
            let picture = Picture { width: 64, height: 32, rgba: &rgba };
            let bytes = encode_picture(picture, PictureFormat::Jxl, &PictureOptions::default()).unwrap();
            let image = decode(bytes.as_slice()).unwrap();
            assert_eq!(image.dimensions(), (64, 32));
            let b = crate::look::decode::bgra_within(image, 32);
            assert_eq!((b.width, b.height), (32, 16));
            let px = &b.data[..4];
            assert_eq!(px[3], alpha);
            assert!(px[0].abs_diff(45) <= 8 && px[1].abs_diff(96) <= 8 && px[2].abs_diff(210) <= 8, "{px:?}");
            assert!(decode(&bytes[..4]).is_none());
        }
    }
}
