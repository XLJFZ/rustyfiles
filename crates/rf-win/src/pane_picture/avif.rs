//! Optional libavif path. Some Windows codecs return chroma and luma in place of RGB
//! for 4:4:4 files. A profile transform cannot recover RGB from those values (#4855).
use super::*;
use avif_preview::*;
use std::io::Read;
use windows::Win32::Graphics::Imaging::GUID_WICPixelFormat64bppRGBA;

struct Decoder(*mut avifDecoder);
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { avifDecoderDestroy(self.0) }
    }
}

pub(super) fn preview(factory: &IWICImagingFactory, path: &Path, size: u32) -> Option<(Bgra, (u32, u32))> {
    const LIMIT: u64 = 64 << 20;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > LIMIT {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > LIMIT as usize {
        return None;
    }
    decode(factory, &bytes, size)
}

fn decode(factory: &IWICImagingFactory, bytes: &[u8], size: u32) -> Option<(Bgra, (u32, u32))> {
    // The decoder owns the image and ICC data. Its memory IO borrows bytes for this call.
    unsafe {
        let ptr = avifDecoderCreate();
        if ptr.is_null() {
            return None;
        }
        let _decoder = Decoder(ptr);
        // Leave CPU capacity for the UI and concurrent thumbnail requests.
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        (*ptr).maxThreads = (cores / 2).clamp(1, 12) as i32;
        (*ptr).imageSizeLimit = 52_000_000;
        (*ptr).imageDimensionLimit = 16384;
        (*ptr).ignoreXMP = 1;
        if avifDecoderSetIOMemory(ptr, bytes.as_ptr(), bytes.len()) != AVIF_RESULT_OK
            || avifDecoderParse(ptr) != AVIF_RESULT_OK || avifDecoderNextImage(ptr) != AVIF_RESULT_OK
        {
            return None;
        }
        let image = (*ptr).image;
        let src = image.as_ref()?;
        // Leave clean apertures and non-square pixels to the platform's presentation logic.
        if src.transformFlags & (AVIF_TRANSFORM_CLAP | AVIF_TRANSFORM_PASP) != 0 {
            return None;
        }
        // avifImageScale changes the dimensions in place. The pane needs the original, upright size.
        let original = if src.transformFlags & AVIF_TRANSFORM_IROT != 0 && matches!(src.irot.angle, 1 | 3) {
            (src.height, src.width)
        } else {
            (src.width, src.height)
        };
        let side = size.clamp(1, 4096);
        let target = fitted(src.width, src.height, side);
        // A tiled P3 export loses highlights if we shrink the YUV planes first.
        if src.yuvFormat == AVIF_PIXEL_FORMAT_YUV444 && src.alphaPlane.is_null() && src.icc.size == 0
            && src.colorPrimaries == 12 && src.transferCharacteristics == 13
            && src.transformFlags == 0 && side <= 2048 && target != (src.width, src.height)
        {
            return Some((fit_p3(src, target, (*ptr).maxThreads)?, original));
        }
        // Reducing YUV all the way to a small preview loses colour detail before
        // the P3 transform (#4855). Finish the fit in RGB, bounded to 1024 px.
        let intermediate = if src.alphaPlane.is_null() && src.icc.size == 0
            && src.colorPrimaries == 12 && src.transferCharacteristics == 13
        {
            side.max((side * 2).min(1024))
        } else {
            side
        };
        let (w, h) = fitted(src.width, src.height, intermediate);
        // libavif clears the diagnostic buffer even on a successful resize (#4855).
        if (w, h) != (src.width, src.height) && (!src.alphaPlane.is_null()
            || avifImageScale(image, w, h, &mut (*ptr).diag) != AVIF_RESULT_OK)
        {
            return None;
        }
        let img = image.as_ref()?;
        let mut rgb = avifRGBImage::default();
        avifRGBImageSetDefaults(&mut rgb, image);
        rgb.depth = 16;
        rgb.format = AVIF_RGB_FORMAT_RGBA;
        rgb.alphaPremultiplied = 0;
        rgb.rowBytes = w * 8;
        let mut samples = vec![0u16; (w * h * 4) as usize];
        rgb.pixels = samples.as_mut_ptr().cast();
        if avifImageYUVToRGB(image, &mut rgb) != AVIF_RESULT_OK {
            return None;
        }
        let mut data = if img.icc.size != 0 {
            if img.icc.size > 4 << 20 || img.icc.data.is_null() {
                return None;
            }
            let profile = factory.CreateColorContext().ok()?;
            profile.InitializeFromMemory(std::slice::from_raw_parts(img.icc.data, img.icc.size)).ok()?;
            let srgb = factory.CreateColorContext().ok()?;
            srgb.InitializeFromExifColorSpace(1).ok()?;
            let raw = std::slice::from_raw_parts(samples.as_ptr().cast::<u8>(), samples.len() * 2);
            let bitmap = factory.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat64bppRGBA, w * 8, raw).ok()?;
            let transform = factory.CreateColorTransformer().ok()?;
            transform.Initialize(&bitmap, &profile, &srgb, &GUID_WICPixelFormat32bppBGRA).ok()?;
            let mut out = vec![0; samples.len()];
            transform.CopyPixels(std::ptr::null(), w * 4, &mut out).ok()?;
            out
        } else {
            let mut out = Vec::with_capacity(samples.len());
            for px in samples.chunks_exact(4) {
                let [r, g, b] = srgb([px[0], px[1], px[2]], img.colorPrimaries, img.transferCharacteristics)?;
                out.extend([b, g, r, ((u32::from(px[3]) + 128) / 257) as u8]);
            }
            out
        };
        if (w, h) != target {
            let buf = image::RgbaImage::from_raw(w, h, data)?;
            data = image::imageops::resize(&buf, target.0, target.1, image::imageops::FilterType::CatmullRom).into_raw();
        }
        let (w, h) = target;
        if img.transformFlags & (AVIF_TRANSFORM_IROT | AVIF_TRANSFORM_IMIR) != 0 {
            // Rotate anticlockwise, then mirror. The spatial operations preserve BGRA byte order.
            let mut buf = image::RgbaImage::from_raw(w, h, data)?;
            if img.transformFlags & AVIF_TRANSFORM_IROT != 0 {
                use image::imageops::*;
                buf = match img.irot.angle {
                    1 => rotate270(&buf),
                    2 => rotate180(&buf),
                    3 => rotate90(&buf),
                    _ => buf,
                };
            }
            if img.transformFlags & AVIF_TRANSFORM_IMIR != 0 {
                if img.imir.axis == 0 {
                    image::imageops::flip_vertical_in_place(&mut buf);
                } else {
                    image::imageops::flip_horizontal_in_place(&mut buf);
                }
            }
            let (width, height) = buf.dimensions();
            data = buf.into_raw();
            return Some((Bgra { width, height, data }, original));
        }
        Some((Bgra { width: w, height: h, data }, original))
    }
}

// Normalised Catmull-Rom weights at the destination pixel centres. Only
// in-bounds source samples contribute, including at the edges of the frame.
struct Tap {
    start: usize,
    weights: Vec<f32>,
}

fn taps(src: u32, dst: u32) -> Vec<Tap> {
    let scale = f64::from(src) / f64::from(dst);
    (0..dst).map(|i| {
        let centre = (f64::from(i) + 0.5) * scale - 0.5;
        let start = (centre - 2.0 * scale).ceil().max(0.0) as usize;
        let end = ((centre + 2.0 * scale).floor() as usize + 1).min(src as usize);
        let mut weights: Vec<f32> = (start..end).map(|j| {
            let x = (j as f64 - centre).abs() / scale;
            if x < 1.0 {
                (1.0 + x * x * (1.5 * x - 2.5)) as f32
            } else {
                (0.5 * (1.0 - x) * (2.0 - x).powi(2)) as f32
            }
        }).collect();
        let sum: f32 = weights.iter().sum();
        for w in &mut weights { *w /= sum; }
        Tap { start, weights }
    }).collect()
}

// Decode only a narrow view at a time. A 4:4:4 crop has no chroma neighbours
// outside the strip. Accumulate linear light before clipping to sRGB (#4855).
fn fit_p3(src: &avifImage, (tw, th): (u32, u32), workers: i32) -> Option<Bgra> {
    struct View(*mut avifImage);
    impl Drop for View {
        fn drop(&mut self) { unsafe { avifImageDestroy(self.0) } }
    }
    let view = View(std::ptr::NonNull::new(unsafe { avifImageCreateEmpty() })?.as_ptr());
    let (w, h) = (src.width, src.height);
    let horizontal = taps(w, tw);
    let vertical = taps(h, th);
    let lut: Vec<_> = (0..=65535).map(|i| {
        let a = i as f32 / 65535.0;
        if a <= 0.04045 { a / 12.92 } else { ((a + 0.055) / 1.055).powf(2.4) }
    }).collect();
    let mut samples = vec![[0u16; 4]; w as usize * 64];
    let mut line = vec![[0.0; 3]; tw as usize];
    let mut pending = std::collections::VecDeque::new();
    let mut next = 0;
    let mut data = Vec::with_capacity((tw * th * 4) as usize);
    for top in (0..h).step_by(64) {
        let height = (h - top).min(64);
        let rect = avifCropRect { x: 0, y: top, width: w, height };
        // The decoder owns the planes for the lifetime of the borrowed view.
        unsafe {
            if avifImageSetViewRect(view.0, src, &rect) != AVIF_RESULT_OK { return None; }
            let mut rgb = avifRGBImage::default();
            avifRGBImageSetDefaults(&mut rgb, view.0);
            // Share the decoder's thread limit. Small strips cost more to split than to convert.
            if w >= 2048 && height >= 32 {
                rgb.maxThreads = workers.min(8);
            }
            rgb.depth = 16;
            rgb.format = AVIF_RGB_FORMAT_RGBA;
            rgb.rowBytes = w * 8;
            rgb.pixels = samples.as_mut_ptr().cast();
            if avifImageYUVToRGB(view.0, &mut rgb) != AVIF_RESULT_OK { return None; }
        }
        for (offset, row) in samples.chunks_exact(w as usize).take(height as usize).enumerate() {
            let y = top as usize + offset;
            for (dst, tap) in line.iter_mut().zip(&horizontal) {
                *dst = [0.0; 3];
                for (px, &weight) in row[tap.start..].iter().zip(&tap.weights) {
                    for c in 0..3 { dst[c] += lut[px[c] as usize] * weight; }
                }
            }
            while let Some(tap) = vertical.get(next).filter(|t| t.start == y) {
                pending.push_back((tap, vec![[0.0; 3]; tw as usize]));
                next += 1;
            }
            for (tap, pixels) in &mut pending {
                let weight = tap.weights[y - tap.start];
                for (dst, src) in pixels.iter_mut().zip(&line) {
                    for c in 0..3 { dst[c] += src[c] * weight; }
                }
            }
            while pending.front().is_some_and(|(tap, _)| y + 1 == tap.start + tap.weights.len()) {
                for [r, g, b] in pending.pop_front()?.1 {
                    let [r, g, b] = p3_linear(r, g, b).map(encode);
                    data.extend([b, g, r, 255]);
                }
            }
        }
    }
    (data.len() == (tw * th * 4) as usize).then_some(Bgra { width: tw, height: th, data })
}

fn p3_linear(r: f32, g: f32, b: f32) -> [f32; 3] {
    [r + 0.2249402*(r-g), g + 0.042057*(g-r), b + 0.0196376*(b-r) + 0.078636*(b-g)]
}

fn encode(x: f32) -> u8 {
    let a = x.clamp(0.0, 1.0);
    let encoded = if a <= 0.0031308 { 12.92 * a } else { 1.055 * a.powf(1.0 / 2.4) - 0.055 };
    (encoded * 255.0).round() as u8
}

// CICP primaries and transfer are independent of the YUV matrix handled by libavif.
// Decode to linear light first. PQ is absolute (203 nit diffuse white), HLG assumes a
// 1000 nit reference display. The pane is SDR: compress highlights with a shared gain.
fn srgb(pixel: [u16; 3], primaries: u16, transfer: u16) -> Option<[u8; 3]> {
    let mut v = pixel.map(|x| f32::from(x) / 65535.0);
    for x in &mut v {
        let a = *x;
        *x = match transfer {
            2 | 13 => if a <= 0.04045 { a / 12.92 } else { ((a + 0.055) / 1.055).powf(2.4) },
            1 | 6 | 14 | 15 => if a < 0.081 { a / 4.5 } else { ((a + 0.099) / 1.099).powf(1.0 / 0.45) },
            8 => a,
            16 => {
                let p = a.powf(32.0 / 2523.0);
                ((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p)).powf(16384.0 / 2610.0) * (10000.0 / 203.0)
            }
            18 => if a <= 0.5 { a * a / 3.0 } else { (((a - 0.5599107) / 0.17883277).exp() + 0.28466892) / 12.0 },
            _ => return None,
        };
    }
    let [r, g, b] = v;
    let mut linear = match primaries {
        1 | 2 => v,
        // Both spaces use D65. Channel differences keep equal inputs neutral (#4855).
        12 => p3_linear(r, g, b),
        9 => [1.660491*r - 0.587641*g - 0.072850*b, -0.124550*r + 1.132900*g - 0.008349*b, -0.018151*r - 0.100579*g + 1.118730*b],
        _ => return None,
    };
    if transfer == 18 {
        let y = 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2];
        linear = linear.map(|x| x * y.max(0.0).powf(0.2) * (1000.0 / 203.0));
    }
    if matches!(transfer, 16 | 18) {
        let peak = linear.into_iter().fold(0.0f32, f32::max);
        if peak > 0.75 {
            let gain = (1.0 - 0.25 / (1.0 + 4.0 * (peak - 0.75))) / peak;
            linear = linear.map(|x| x * gain);
        }
    }
    Some(linear.map(encode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cropped_edges_preserve_constant_light() {
        for tap in taps(8256, 384) {
            assert!(tap.start + tap.weights.len() <= 8256);
            assert!((tap.weights.iter().sum::<f32>() - 1.0).abs() < 0.00001);
        }
        assert_eq!(p3_linear(0.5, 0.5, 0.5).map(encode), [188; 3]);
    }

    #[test]
    fn display_p3_grays_stay_neutral() {
        for n in 0..=1023 {
            let gray = ((n * 65535u32 + 511) / 1023) as u16;
            assert_eq!(srgb([gray; 3], 12, 13), srgb([gray; 3], 1, 13));
        }
    }

    #[test]
    fn linear_and_hdr_grays_keep_their_order() {
        assert_eq!(srgb([32768; 3], 1, 8), Some([188; 3]));
        assert_eq!(srgb([0, 255, 32768], 1, 8), Some([0, 13, 188]));
        for transfer in [16, 18] {
            let ramp = (0..=1023).map(|n| srgb([(n * 65535u32 / 1023) as u16; 3], 9, transfer).unwrap()[0]).collect::<Vec<_>>();
            assert!(ramp.windows(2).all(|p| p[0] <= p[1]));
            assert_eq!(ramp[0], 0);
            assert!(ramp[1023] > 245);
        }
    }

    #[test]
    fn tiled_picture_needs_no_windows_avif_extension() {
        ensure_com();
        let factory: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let file = include_bytes!("../../tests/data/grid.avif");
        let (b, original) = decode(&factory, file, 120).unwrap();
        assert_eq!(original, (240, 200));
        assert_eq!((b.width, b.height), (120, 100));
        assert!(b.data[2] > 200 && b.data[1] < 25 && b.data[0] < 25);
        assert!(decode(&factory, &file[..16], 120).is_none());
    }
}
