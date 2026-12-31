//! The preview pane's picture of an ordinary picture file (JPEG, PNG, …), made inside this process by the
//! Windows Imaging Component and not by the shell.
//!
//! Why: `thumbs::get_image` goes through the shell (`IShellItemImageFactory`), which is several hand-offs between
//! threads and processes (the thumbnail cache, the handler, COM calls that wait for another apartment). Each hand-off
//! needs the CPU for a moment, so on a machine whose cores are all busy (a build, an IDE, the program that asked for the
//! Open dialog) a picture that takes 25 ms on an idle machine took 250 ms to 1 s, and seconds when the list's own
//! thumbnails were being made through the same machinery at the same time. WIC decodes the file where the call is
//! made: no other process, no cache, no lock shared with the list's workers. The JPEG decoder also scales while it
//! decodes, so a 48 megapixel photo is not turned into a 48 megapixel bitmap first.
//!
//! Only formats WIC reads with its own codecs are done here; every other file (videos, documents, RAW, HEIC, …) and
//! every file this cannot read goes the shell's way, as before.

mod ahead;
mod colour;
mod jpeg_fit;

use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Graphics::Imaging::{
    IWICBitmapFrameDecode, IWICColorContext, WICColorContextProfile,
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical,
    WICBitmapTransformOptions, WICBitmapTransformRotate0, WICBitmapTransformRotate180, WICBitmapTransformRotate270,
    WICBitmapTransformRotate90, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{Interface, w};

use crate::shell::ensure_com;
use crate::thumbs::Bgra;

/// Extensions of the files WIC reads with the codecs every Windows has (WebP's is an optional package: when it is
/// missing the decode fails and the shell is asked instead).
pub fn handles(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "bmp" | "dib" | "gif" | "tif" | "tiff" | "webp")
}

/// How to turn a picture with this EXIF orientation (1 to 8) upright: WIC's flip and rotate options.
fn upright(orientation: u16) -> WICBitmapTransformOptions {
    match orientation {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

// `src` turned upright. It is made in memory first, as in `rotate.rs` (issue 1420): the rotator asks its source for columns, and each
// time the file was decoded and scaled from the top again (6 megapixels on their side: 10 seconds as a JPEG, 47 as a TIFF).
fn turned(factory: &IWICImagingFactory, src: &IWICBitmapSource, orientation: u16) -> windows::core::Result<IWICBitmapSource> {
    unsafe {
        let whole = factory.CreateBitmapFromSource(src, WICBitmapCacheOnLoad)?;
        let rotator = factory.CreateBitmapFlipRotator()?;
        rotator.Initialize(&whole, upright(orientation))?;
        rotator.cast()
    }
}

/// The size a picture of `w` x `h` is made at: its long side `size` at most, never enlarged, the same proportions.
fn fitted(w: u32, h: u32, size: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= size || long == 0 {
        return (w.max(1), h.max(1));
    }
    let s = f64::from(size) / f64::from(long);
    (((f64::from(w) * s).round() as u32).max(1), ((f64::from(h) * s).round() as u32).max(1))
}

// Some Windows WebP codecs expose the pixels but no colour contexts. In an extended
// WebP the optional ICCP chunk immediately follows VP8X. Never read the compressed image.
fn webp_profile(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0; 38];
    file.read_exact(&mut header).ok()?;
    if &header[..4] != b"RIFF" || &header[8..16] != b"WEBPVP8X" || header[16..20] != 10u32.to_le_bytes()
        || header[20] & 0x20 == 0 || &header[30..34] != b"ICCP"
    {
        return None;
    }
    let len = u32::from_le_bytes(header[34..38].try_into().ok()?);
    if !(128..=4 << 20).contains(&len) || len + 30 > u32::from_le_bytes(header[4..8].try_into().ok()?) {
        return None;
    }
    let mut bytes = vec![0; len as usize];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn embedded_profile(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode, jxl: bool) -> windows::core::Result<Option<IWICColorContext>> {
    unsafe {
        let mut count = 0;
        if jxl {
            // The JPEG XL extension reports no profile for a non-null empty slice (#4858).
            // SAFETY: the count-only query takes a null array and a writable count.
            (frame.vtable().GetColorContexts)(frame.as_raw(), 0, std::ptr::null_mut(), &mut count).ok()?;
        } else {
            frame.GetColorContexts(&mut [], &mut count)?;
        }
        if !(1..=8).contains(&count) {
            return Ok(None);
        }
        let mut contexts = Vec::new();
        for _ in 0..count {
            contexts.push(Some(factory.CreateColorContext()?));
        }
        frame.GetColorContexts(&mut contexts, &mut count)?;

        // EXIF sRGB is useful for selecting the photo scaler, but never overrides an ICC.
        let mut exif = None;
        for context in contexts.into_iter().take(count as usize).flatten() {
            if context.GetType() == Ok(WICColorContextProfile) {
                return Ok(Some(context));
            }
            if context.GetType() == Ok(windows::Win32::Graphics::Imaging::WICColorContextExifColorSpace)
                && context.GetExifColorSpace() == Ok(1)
            {
                exif = Some(context);
            }
        }
        Ok(exif)
    }
}

// Match the precise Display P3 profile whose curve jpeg_fit uses.
// Fit in linear source space before clipping out-of-gamut pixels (#2171).
fn display_p3(profile: &IWICColorContext) -> bool {
    use sha2::{Digest, Sha256};
    let mut bytes = [0; 548];
    let mut len = 0;
    unsafe { profile.GetProfileBytes(&mut bytes, &mut len) }.is_ok() && len as usize == bytes.len()
        && format!("{:x}", Sha256::digest(bytes)) == "7e1c7ec53e8ea35fed3e169dee62115ac045f26c7bc256fab16a5c26c29eacbd"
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

// This Rec.2020 profile has a different transfer curve from the one assumed
// by WIC's float converter. Filter in the source gamut before clipping (#2171).
fn rec2020_fit(profile: &IWICColorContext, src: &IWICBitmapSource, (w, h): (u32, u32), (tw, th): (u32, u32)) -> Option<Bgra> {
    use sha2::{Digest, Sha256};
    use windows::Win32::Graphics::Imaging::WICRect;
    let mut bytes = [0; 504];
    let mut len = 0;
    unsafe { profile.GetProfileBytes(&mut bytes, &mut len) }.ok()?;
    if len as usize != bytes.len() || format!("{:x}", Sha256::digest(bytes)) != "f0d6596aaa04e6d59ecaab5c3d59ff0bbd67ff31844bdbcb6ea19a87e04bd02b" {
        return None;
    }
    // Type 3 curve and D50 colourants from this exact profile, in 16.16 units.
    let lut: [f32; 256] = std::array::from_fn(|i| {
        let x = i as f32 / 255.0;
        if x < 5324.0 / 65536.0 { x * (14564.0 / 65536.0) }
        else { ((59616.0 * x + 5920.0) / 65536.0).powf(145636.0 / 65536.0) }
    });
    let horizontal = taps(w, tw);
    let vertical = taps(h, th);
    let mut line = vec![[0.0; 3]; tw as usize];
    let mut pending = std::collections::VecDeque::new();
    let mut next = 0;
    let mut data = Vec::with_capacity((tw * th * 4) as usize);
    let mut strip = vec![0; (w * 3 * 32) as usize];
    for top in (0..h).step_by(32) {
        let height = (h - top).min(32);
        let rect = WICRect { X: 0, Y: top as i32, Width: w as i32, Height: height as i32 };
        unsafe { src.CopyPixels(&rect, w * 3, &mut strip) }.ok()?;
        for (offset, row) in strip.chunks_exact(w as usize * 3).take(height as usize).enumerate() {
            let y = top as usize + offset;
            for (dst, tap) in line.iter_mut().zip(&horizontal) {
                *dst = [0.0; 3];
                for (px, &weight) in row[3 * tap.start..].chunks_exact(3).zip(&tap.weights) {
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
            while pending.front().is_some_and(|(t, _)| y + 1 == t.start + t.weights.len()) {
                for [b, g, r] in pending.pop_front()?.1 {
                    data.extend([
                        encoded(-0.01816689 * r - 0.10059618 * g + 1.11831236 * b),
                        encoded(-0.12456781 * r + 1.13291463 * g - 0.00834077 * b),
                        encoded(1.66036505 * r - 0.58745070 * g - 0.07281107 * b),
                        255,
                    ]);
                }
            }
        }
    }
    (data.len() == (tw * th * 4) as usize).then_some(Bgra { width: tw, height: th, data })
}


fn encoded(linear: f32) -> u8 {
    // Use a cached byte only when both ends round to the same value.
    // The intervals crossing a rounding boundary keep the original transfer.
    static LUT: std::sync::OnceLock<[u8; 16385]> = std::sync::OnceLock::new();
    let table = LUT.get_or_init(|| std::array::from_fn(|i| encode_channel(i as f32 / 16384.0)));
    if linear <= 0.0 { return 0; }
    if linear >= 1.0 { return 255; }
    if linear.is_nan() { return 0; }
    let i = (linear * 16384.0) as usize;
    if table[i] == table[i + 1] { table[i] } else { encode_channel(linear) }
}

fn encode_channel(linear: f32) -> u8 {
    let v = if linear <= 0.0031308 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0).round() as u8
}

fn to_bgra([mut r, mut g, mut b, a]: [f32; 4], p3: bool) -> [u8; 4] {
    if a <= 0.0 { return [0; 4]; }
    // Linear Display P3 to linear sRGB, both D65. The difference form keeps
    // neutrals exact. Unpremultiply after the matrix and encode only once.
    if p3 {
        let diff = r - g;
        b = b - 0.01963755 * (r - b) - 0.07863605 * (g - b);
        g -= 0.04205695 * diff;
        r += 0.22494018 * diff;
    }
    [encoded(b / a), encoded(g / a), encoded(r / a), (a * 255.).round() as u8]
}

fn linear_fit(factory: &IWICImagingFactory, source: &IWICBitmapSource, (tw, th): (u32, u32), p3: bool, orientation: u16) -> Option<Bgra> {
    use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat128bppPRGBAFloat, WICBitmapInterpolationModeHighQualityCubic, WICRect};
    unsafe {
        let conv = factory.CreateFormatConverter().ok()?;
        conv.Initialize(source, &GUID_WICPixelFormat128bppPRGBAFloat, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let fit = factory.CreateBitmapScaler().ok()?;
        fit.Initialize(&conv, tw, th, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        if fit.GetPixelFormat().ok()? != GUID_WICPixelFormat128bppPRGBAFloat { return None; }
        // Copy only a strip of floats at a time. Even a 2048px pane needs at most 2 MiB of scratch space.
        let mut raw = vec![0; (tw * th.min(64) * 16) as usize];
        let mut data = Vec::with_capacity((tw * th * 4) as usize);
        for y in (0..th).step_by(64) {
            let rows = (th - y).min(64);
            let rect = WICRect { X: 0, Y: y as i32, Width: tw as i32, Height: rows as i32 };
            let strip = &mut raw[..(tw * rows * 16) as usize];
            fit.CopyPixels(&rect, tw * 16, strip).ok()?;
            for p in strip.chunks_exact(16) {
                let pixel = std::array::from_fn(|i| f32::from_le_bytes(p[4 * i..4 * i + 4].try_into().unwrap()));
                data.extend_from_slice(&to_bgra(pixel, p3));
            }
        }
        orient_fitted(factory, Bgra { width: tw, height: th, data }, orientation)
    }
}

// Rotate the finished pixels so an EXIF tag cannot change the colour transform or filter (#2171).
fn orient_fitted(factory: &IWICImagingFactory, image: Bgra, orientation: u16) -> Option<Bgra> {
    if orientation == 1 {
        return Some(image);
    }
    let Bgra { width: tw, height: th, data } = image;
    unsafe {
        let bitmap = factory.CreateBitmapFromMemory(tw, th, &GUID_WICPixelFormat32bppBGRA, tw * 4, &data).ok()?;
        let rotate = factory.CreateBitmapFlipRotator().ok()?;
        rotate.Initialize(&bitmap, upright(orientation)).ok()?;
        let (w, h) = if orientation >= 5 { (th, tw) } else { (tw, th) };
        copy_bgra(&rotate.cast().ok()?, w, h)
    }
}

// WIC can change channel values even when converting the Windows standard
// sRGB profile to EXIF sRGB. Match the whole profile, never its display name.
pub(crate) fn is_windows_srgb_profile(bytes: &[u8]) -> bool {
    use sha2::{Digest, Sha256};
    bytes.len() == 3144
        && format!("{:x}", Sha256::digest(bytes)) == "2b3aa1645779a9e634744faf9b01e9102b0c9b88fd6deced7934df86b949af7e"
}

fn already_srgb(profile: &IWICColorContext) -> bool {
    unsafe {
        if profile.GetType() == Ok(windows::Win32::Graphics::Imaging::WICColorContextExifColorSpace) {
            return profile.GetExifColorSpace() == Ok(1);
        }
        let mut bytes = [0; 3144];
        let mut len = 0;
        if profile.GetProfileBytes(&mut bytes, &mut len).is_err() {
            return false;
        }
        match len {
            3144 => is_windows_srgb_profile(&bytes),
            588 => {
                use sha2::{Digest, Sha256};
                // Little CMS stamps the profile creation time in the ICC header.
                // Keep every colour tag, rendering intent and profile ID in the match.
                bytes[24..36].fill(0);
                format!("{:x}", Sha256::digest(&bytes[..588])) == "215d9fadbfc938862a82f2633b51fee128b58767f7d7ac55d32cb7e00031bb0d"
            }
            _ => false,
        }
    }
}

fn document_profile(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode, path: &Path) -> Option<IWICColorContext> {
    let jxl = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("jxl"));
    let embedded = embedded_profile(factory, frame, jxl).ok().flatten();
    if embedded.as_ref().is_some_and(|c| unsafe { c.GetType() == Ok(WICColorContextProfile) }) {
        return embedded;
    }
    (|| unsafe {
        if !path.extension()?.eq_ignore_ascii_case("webp") {
            return None;
        }
        let profile = factory.CreateColorContext().ok()?;
        profile.InitializeFromMemory(&webp_profile(path)?).ok()?;
        Some(profile)
    })().or(embedded)
}

/// Read the file's colour metadata on the preview's properties worker, before any
/// conversion to the pane's sRGB bitmap. An untagged picture has no colour row.
pub fn source_colour(path: &Path) -> Option<String> {
    use std::io::Read;
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if matches!(ext.as_str(), "avif" | "heif" | "hif" | "heic") {
        let mut header = Vec::new();
        std::fs::File::open(path).ok()?.take(256 << 10).read_to_end(&mut header).ok()?;
        return colour::primary_colour(&header);
    }
    if !handles(path) && ext != "jxl" {
        return None;
    }
    ensure_com();
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        // (the same shared read as `decode`: reading the colour metadata must not forbid a write either)
        let file = shared_read(path).ok()?;
        let decoder = factory.CreateDecoderFromFileHandle(file.as_raw_handle() as usize, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let profile = document_profile(&factory, &frame, path)?;
        if profile.GetType().ok()? == windows::Win32::Graphics::Imaging::WICColorContextExifColorSpace {
            return (profile.GetExifColorSpace().ok()? == 1).then(|| "sRGB (EXIF)".to_owned());
        }
        let mut len = 0;
        // WIC may report the required length together with an insufficient-buffer error.
        if let Err(err) = profile.GetProfileBytes(&mut [], &mut len)
            && err.code() != windows::Win32::Foundation::WINCODEC_ERR_INSUFFICIENTBUFFER
        {
            return None;
        }
        if !(132..=4 << 20).contains(&len) {
            return None;
        }
        let mut bytes = vec![0; len as usize];
        profile.GetProfileBytes(&mut bytes, &mut len).ok()?;
        colour::icc_name(bytes.get(..len as usize)?)
    }
}

// The camera and Photoshop readers have already unpacked their pixels. Keep the source
// precision until WIC has applied the document profile, then return straight RGBA. With a CMYK profile `rgb` holds four
// 8-bit parts a pixel, 0 for no ink.
pub(crate) fn profile_to_srgb(bytes: &[u8], width: u32, height: u32, rgb: &[u8], bits: u16) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat24bppRGB, GUID_WICPixelFormat32bppCMYK, GUID_WICPixelFormat48bppRGB};
    let (format, pixel) = match (bytes.get(16..20)?, bits) {
        (b"RGB ", 8) => (GUID_WICPixelFormat24bppRGB, 3),
        (b"RGB ", 16) => (GUID_WICPixelFormat48bppRGB, 6),
        (b"CMYK", 8) => (GUID_WICPixelFormat32bppCMYK, 4),
        _ => return None,
    };
    let stride = width.checked_mul(pixel)?;
    if !(128..=4 << 20).contains(&bytes.len())
        || rgb.is_empty() || stride.checked_mul(height)? as usize != rgb.len()
    {
        return None;
    }
    ensure_com();
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let profile = factory.CreateColorContext().ok()?;
        profile.InitializeFromMemory(bytes).ok()?;
        let bitmap = factory.CreateBitmapFromMemory(width, height, &format, stride, rgb).ok()?;
        let src = bitmap.cast().ok()?;
        let wide = || -> Option<Bgra> {
            use windows::Win32::Graphics::Imaging::GUID_WICPixelFormat64bppRGBA;
            let converted = srgb_source(&factory, &profile, &src, &GUID_WICPixelFormat64bppRGBA)?;
            let conv = factory.CreateFormatConverter().ok()?;
            conv.Initialize(&converted, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            copy_bgra(&conv.cast().ok()?, width, height)
        };
        let mut data = (if bits == 16 { wide() } else { None })
            .or_else(|| transform_to_srgb(&factory, &profile, &src, width, height))?.data;
        for pixel in data.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        Some(data)
    }
}

fn transform_to_srgb(factory: &IWICImagingFactory, profile: &IWICColorContext,
    src: &IWICBitmapSource, width: u32, height: u32) -> Option<Bgra> {
    let source = srgb_source(factory, profile, src, &GUID_WICPixelFormat32bppBGRA)?;
    copy_bgra(&source, width, height)
}

fn srgb_source(factory: &IWICImagingFactory, profile: &IWICColorContext, src: &IWICBitmapSource, output: &windows::core::GUID) -> Option<IWICBitmapSource> {
    unsafe {
        let srgb = factory.CreateColorContext().ok()?;
        srgb.InitializeFromExifColorSpace(1).ok()?;
        // WIC's scaler can return premultiplied float pixels for a 16-bit PNG. The
        // colour transform needs straight channels and does not accept that float layout.
        use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat128bppPRGBAFloat, GUID_WICPixelFormat48bppRGB, GUID_WICPixelFormat64bppRGBA};
        let straight;
        // WIC also supports 48bpp BGR but not 48bpp RGB as a transform input.
        let format = src.GetPixelFormat().ok()?;
        let src = if format == GUID_WICPixelFormat128bppPRGBAFloat || format == GUID_WICPixelFormat48bppRGB {
            let converter = factory.CreateFormatConverter().ok()?;
            converter.Initialize(src, &GUID_WICPixelFormat64bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            straight = converter.cast::<IWICBitmapSource>().ok()?;
            &straight
        } else {
            src
        };
        let transform = factory.CreateColorTransformer().ok()?;
        transform.Initialize(src, profile, &srgb, output).ok()?;
        transform.cast().ok()
    }
}

// Floating point pixels in the colors of their profile, at `width` x `height`; what is under 0 or over 1 is cut off. The colour
// transform takes no floats, so they go to it as 16-bit numbers, a band of rows at a time. `None` for 16-bit floats: the codec has
// made sRGB of them. (Scaled first: the size in a damaged file's header may be anything, and nothing here is set aside by it.)
fn float_to_srgb(factory: &IWICImagingFactory, profile: &IWICColorContext, src: &IWICBitmapSource, width: u32, height: u32) -> Option<Bgra> {
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat128bppPRGBAFloat, GUID_WICPixelFormat128bppRGBAFloat, GUID_WICPixelFormat64bppRGBA, GUID_WICPixelFormat96bppRGBFloat, WICRect,
    };
    const ROWS: u32 = 256;
    unsafe {
        let format = src.GetPixelFormat().ok()?;
        if ![GUID_WICPixelFormat96bppRGBFloat, GUID_WICPixelFormat128bppRGBAFloat, GUID_WICPixelFormat128bppPRGBAFloat].contains(&format) {
            return None;
        }
        let convert = |src: &IWICBitmapSource, format| -> Option<IWICBitmapSource> {
            let conv = factory.CreateFormatConverter().ok()?;
            conv.Initialize(src, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            conv.cast().ok()
        };
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h).ok()?;
        let mut src = src.clone();
        if (w, h) != (width, height) {
            // (multiplied by its alpha, so that a see-through pixel's color does not bleed into the ones beside it)
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler.Initialize(&convert(&src, &GUID_WICPixelFormat128bppPRGBAFloat)?, width, height, WICBitmapInterpolationModeFant).ok()?;
            src = scaler.cast().ok()?;
        }
        let conv = convert(&src, &GUID_WICPixelFormat128bppRGBAFloat)?;
        let mut data = Vec::new();
        for top in (0..height).step_by(ROWS as usize) {
            let rows = ROWS.min(height - top);
            let mut floats = vec![0; width as usize * rows as usize * 16];
            let band = WICRect { X: 0, Y: top as i32, Width: width as i32, Height: rows as i32 };
            conv.CopyPixels(&band, width * 16, &mut floats).ok()?;
            let mut shorts = vec![0; floats.len() / 2];
            for (short, float) in shorts.as_chunks_mut::<2>().0.iter_mut().zip(floats.as_chunks::<4>().0) {
                *short = ((f32::from_le_bytes(*float).clamp(0., 1.) * 65535. + 0.5) as u16).to_le_bytes();
            }
            let band = factory.CreateBitmapFromMemory(width, rows, &GUID_WICPixelFormat64bppRGBA, width * 8, &shorts).ok()?;
            let band = transform_to_srgb(factory, profile, &band.cast().ok()?, width, rows)?.data;
            data.try_reserve(band.len()).ok()?;
            data.extend(band);
        }
        Some(Bgra { width, height, data })
    }
}

// Filtering encoded RGB darkens small highlights. Let the codec do the coarse
// reduction, then form a 2K preview in premultiplied linear scRGB. WIC pulls
// scanlines through this chain, without a full-size float bitmap.
fn photo_preview(factory: &IWICImagingFactory, profile: &IWICColorContext, source: &IWICBitmapSource,
    (w, h): (u32, u32), (tw, th): (u32, u32), orientation: u16) -> Option<Bgra> {
    use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat64bppRGBA, GUID_WICPixelFormat128bppPRGBAFloat};
    unsafe {
        let scale = |src: &IWICBitmapSource, (x, y): (u32, u32)| -> Option<IWICBitmapSource> {
            let scaler = factory.CreateBitmapScaler().ok()?;
            scaler.Initialize(src, x, y, WICBitmapInterpolationModeFant).ok()?;
            scaler.cast().ok()
        };
        let convert = |src: &IWICBitmapSource, format: &windows::core::GUID| -> Option<IWICBitmapSource> {
            let conv = factory.CreateFormatConverter().ok()?;
            conv.Initialize(src, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            conv.cast().ok()
        };
        let mut src = source.clone();
        let fine = w.max(h) <= 16384 && u64::from(w) * u64::from(h) <= 52_000_000
            && source.GetPixelFormat().ok()? == GUID_WICPixelFormat24bppBGR;
        if fine && let Some(image) = rec2020_fit(profile, source, (w, h), (tw, th)) {
            return orient_fitted(factory, image, orientation);
        }
        if w.max(h) > 4096 {
            // Ask for full JPEG scanlines before the codec can subsample fine detail (#2171).
            if fine {
                src = convert(&src, &GUID_WICPixelFormat32bppBGRA)?;
            }
            src = scale(&src, fitted(w, h, 4096))?;
        }
        // Keep fractional channel values from the ICC transform until the linear fit (#2171).
        // Rounding a translucent pixel to eight bits before the fit changes its straight
        // colour when WIC unpremultiplies it again. Keep both colour and alpha until the final size.
        let format = source.GetPixelFormat().ok()?;
        let high_depth = format == GUID_WICPixelFormat64bppRGBA || format == windows::Win32::Graphics::Imaging::GUID_WICPixelFormat64bppPRGBA;
        let output = if fine || high_depth { &GUID_WICPixelFormat64bppRGBA } else { &GUID_WICPixelFormat32bppBGRA };
        src = srgb_source(factory, profile, &src, output)?;
        src = convert(&src, &GUID_WICPixelFormat128bppPRGBAFloat)?;
        if high_depth {
            let fit = factory.CreateBitmapScaler().ok()?;
            fit.Initialize(&src, tw, th, windows::Win32::Graphics::Imaging::WICBitmapInterpolationModeHighQualityCubic).ok()?;
            let out = convert(&fit.cast().ok()?, &GUID_WICPixelFormat32bppBGRA)?;
            return orient_fitted(factory, copy_bgra(&out, tw, th)?, orientation);
        }
        src = scale(&src, fitted(w, h, 2048))?;
        src = convert(&src, &GUID_WICPixelFormat32bppBGRA)?;
        if tw.max(th) < 2048 {
            // Fant averages the last fractional pixel footprints unevenly on
            // fine textures. Use the high quality cubic filter for the pane fit.
            let fit = factory.CreateBitmapScaler().ok()?;
            fit.Initialize(&src, tw, th, windows::Win32::Graphics::Imaging::WICBitmapInterpolationModeHighQualityCubic).ok()?;
            src = fit.cast().ok()?;
        }
        if orientation != 1 {
            let rotator = factory.CreateBitmapFlipRotator().ok()?;
            rotator.Initialize(&src, upright(orientation)).ok()?;
            src = rotator.cast().ok()?;
        }
        let out = convert(&src, &GUID_WICPixelFormat32bppBGRA)?;
        let (width, height) = if orientation >= 5 { (th, tw) } else { (tw, th) };
        copy_bgra(&out, width, height)
    }
}

fn copy_bgra(src: &IWICBitmapSource, width: u32, height: u32) -> Option<Bgra> {
    unsafe {
        let stride = width.checked_mul(4)?;
        let mut data = vec![0; stride.checked_mul(height)? as usize];
        src.CopyPixels(std::ptr::null(), stride, &mut data).ok()?;
        Some(Bgra { width, height, data })
    }
}

/// Opens a picture for reading and forbids nobody anything. `CreateDecoderFromFilename` forbids writes: while the pane was decoding a
/// picture nothing could turn it, and a second turn was refused with "being used by another process" until the pane had finished.
fn shared_read(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(crate::wide::exact(path))
}

/// The picture at `size` pixels on its long side (turned upright by its EXIF orientation), straight-alpha BGRA.
/// Blocking, COM: for a worker thread, never the UI thread.
pub fn decode(path: &Path, size: u32) -> anyhow::Result<Bgra> {
    decode_sized(path, size).map(|(picture, _)| picture)
}

/// [`decode`], and the whole picture's own size as it is shown.
pub(crate) fn decode_sized(path: &Path, size: u32) -> anyhow::Result<(Bgra, (u32, u32))> {
    decode_in(path, size, None)
}

pub(crate) fn decode_in(path: &Path, size: u32, bounds: Option<(u32, u32)>) -> anyhow::Result<(Bgra, (u32, u32))> {
    ensure_com();
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        // (the decoder reads from this handle and does not own it: it is declared first, and so closed last)
        let file = shared_read(path)?;
        let decoder = if ahead::helps(path) {
            factory.CreateDecoderFromStream(&ahead::ReadAhead::stream(file.try_clone()?)?, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
        } else {
            factory.CreateDecoderFromFileHandle(file.as_raw_handle() as usize, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?
        };
        let frame = decoder.GetFrame(0)?;
        let (mut fw, mut fh) = (0u32, 0u32);
        frame.GetSize(&mut fw, &mut fh)?;
        anyhow::ensure!(fw > 0 && fh > 0, "empty picture");
        // the orientation tag is only there for the formats that have one (JPEG, TIFF); no tag = upright
        let orientation = frame
            .GetMetadataQueryReader()
            .ok()
            .and_then(|r| {
                let mut v = PROPVARIANT::default();
                r.GetMetadataByName(w!("System.Photo.Orientation"), &mut v).ok()?;
                u16::try_from(&v).ok()
            })
            .filter(|o| (1..=8).contains(o))
            .unwrap_or(1);
        // fit the picture as it is shown (a turned one swaps its sides), then scale the stored one to match
        let (dw, dh) = if orientation >= 5 { (fh, fw) } else { (fw, fh) };
        let (sw, sh) = if let Some((bw, bh)) = bounds {
            let scale = (bw as f64 / dw as f64).min(bh as f64 / dh as f64).min(size as f64 / dw.max(dh) as f64).min(1.);
            (((dw as f64 * scale).round() as u32).max(1), ((dh as f64 * scale).round() as u32).max(1))
        } else {
            fitted(dw, dh, size)
        };
        let (tw, th) = if orientation >= 5 { (sh, sw) } else { (sw, sh) };
        let mut src: IWICBitmapSource = frame.cast()?;
        let mut profile = document_profile(&factory, &frame, path);
        // A TIFF of floating point numbers (SampleFormat 3): Windows takes them for linear light and gives them in sRGB, whatever the
        // profile says, or with the profile put on top of that.
        let float = frame.GetMetadataQueryReader().ok().is_some_and(|r| {
            let mut v = PROPVARIANT::default();
            r.GetMetadataByName(w!("/ifd/{ushort=339}"), &mut v).is_ok() && v.to_string().starts_with('3')
        });
        if float && let Some(profile) = profile.take()
            && let Some(picture) = float_to_srgb(&factory, &profile, &src, tw, th)
        {
            (fw, fh) = (tw, th);
            src = factory.CreateBitmapFromMemory(fw, fh, &GUID_WICPixelFormat32bppBGRA, fw * 4, &picture.data)?.cast()?;
        }
        let srgb = profile.as_ref().is_some_and(already_srgb);
        // Keep the strip path available for 60 MP panoramas, bounded to 64 Mi pixels.
        // The float converter assumes the sRGB transfer curve. Other profiles,
        // notably linear TIFFs, must still go through the ICC transform below.
        if matches!(path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase().as_str(),
            "jpg" | "jpeg" | "jpe" | "jfif" | "tif" | "tiff")
            && !float && (tw, th) != (fw, fh) && size <= 2048 && fw.max(fh) <= 16384
            && u64::from(fw) * u64::from(fh) <= 64 * 1024 * 1024
            && (srgb || profile.as_ref().is_some_and(display_p3))
        {
            use windows::Win32::Graphics::Imaging::{GUID_ContainerFormatJpeg, GUID_ContainerFormatTiff};
            let container = decoder.GetContainerFormat().ok();
            // Read strips from the same TIFF even if the path was replaced. Keep
            // a separate seek position from WIC and allow concurrent edits.
            let tiff = if container == Some(GUID_ContainerFormatTiff) {
                use std::os::windows::io::FromRawHandle;
                use windows::Win32::Foundation::{GENERIC_READ, HANDLE};
                use windows::Win32::Storage::FileSystem::{ReOpenFile, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE};
                ReOpenFile(HANDLE(file.as_raw_handle()), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, Default::default())
                    .ok().map(|h| std::fs::File::from_raw_handle(h.0))
            } else { None };
            if (container == Some(GUID_ContainerFormatJpeg) || container == Some(GUID_ContainerFormatTiff))
                && let Some(image) = jpeg_fit::resize(&src, (tw, th), !srgb, tiff)
                && let Some(image) = orient_fitted(&factory, image, orientation)
            {
                return Ok((image, (dw, dh)));
            }
            if let Some(image) = linear_fit(&factory, &src, (tw, th), !srgb, orientation) {
                return Ok((image, (dw, dh)));
            }
        }
        let profile = profile.filter(|_| !srgb);
        if fw.max(fh) > 2048 && size <= 2048
            && let Some(profile) = &profile
            && let Some(picture) = photo_preview(&factory, profile, &src, (fw, fh), (tw, th), orientation)
        {
            return Ok((picture, (dw, dh)));
        }
        if (tw, th) != (fw, fh) {
            // A JPEG decoder can subsample before WIC filters the image. For ordinary
            // sRGB photos, request full resolution scanlines before the final fit.
            let fine = || -> Option<IWICBitmapSource> {
                use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat24bppRGB};
                let format = src.GetPixelFormat().ok()?;
                if !srgb || (format != GUID_WICPixelFormat24bppBGR && format != GUID_WICPixelFormat24bppRGB)
                    || fw.max(fh) > 16384 || u64::from(fw) * u64::from(fh) > 52_000_000 {
                    return None;
                }
                let rgb = factory.CreateFormatConverter().ok()?;
                rgb.Initialize(&src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
                let fit = factory.CreateBitmapScaler().ok()?;
                fit.Initialize(&rgb, tw, th, windows::Win32::Graphics::Imaging::WICBitmapInterpolationModeHighQualityCubic).ok()?;
                fit.cast().ok()
            };
            src = if let Some(fitted) = fine() {
                fitted
            } else {
                let scaler = factory.CreateBitmapScaler()?;
                scaler.Initialize(&src, tw, th, WICBitmapInterpolationModeFant)?;
                scaler.cast()?
            };
        }
        if orientation != 1 {
            src = turned(&factory, &src, orientation)?;
        }
        // A bad or unsupported profile can fail as late as CopyPixels. Keep the ordinary preview.
        if let Some(picture) = profile.and_then(|p| transform_to_srgb(&factory, &p, &src, sw, sh)) {
            return Ok((picture, (dw, dh)));
        }
        let conv = factory.CreateFormatConverter()?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let stride = sw * 4;
        let mut data = vec![0u8; stride as usize * sh as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut data)?;
        Ok((Bgra { width: sw, height: sh, data }, (dw, dh)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wide::wide;
    use windows::core::PCWSTR;

    /// The pane reads a picture without forbidding others to write it, and a path longer than 260 characters opens as before.
    #[test]
    fn a_long_path_opens_through_the_shared_read() {
        let long = |p: &Path| std::path::PathBuf::from(format!(r"\\?\{}", p.display()));
        let root = std::env::temp_dir().join(format!("rf-pane-long-{}", std::process::id()));
        let dir = root.join("a".repeat(120)).join("b".repeat(120));
        std::fs::create_dir_all(long(&dir)).unwrap();
        let p = dir.join("c.jpg");
        corner_jpeg(&long(&p), 640, 480, 6);
        let answer = decode(&p, 256);
        let _ = std::fs::remove_dir_all(long(&root));
        assert!(answer.is_ok(), "{:?}", answer.err());
    }

    /// Times the shared read against Windows' own opening of the same picture (it forbids writing). Run by hand, in release.
    #[test]
    #[ignore]
    fn time_the_shared_read() {
        crate::shell::ensure_com();
        let p = std::env::temp_dir().join(format!("rf-pane-time-{}.jpg", std::process::id()));
        corner_jpeg(&p, 6000, 4000, 1);
        for _ in 0..4 {
            let t = std::time::Instant::now();
            decode(&p, 1024).unwrap();
            let shared = t.elapsed();
            let t = std::time::Instant::now();
            unsafe {
                let name = wide(&p);
                let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
                let d = f.CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).unwrap();
                let mut all = vec![0u8; 6000 * 4000 * 3];
                d.GetFrame(0).unwrap().CopyPixels(std::ptr::null(), 6000 * 3, &mut all).unwrap();
                let by_name = t.elapsed();
                let t = std::time::Instant::now();
                let file = shared_read(&p).unwrap();
                let d = f.CreateDecoderFromFileHandle(file.as_raw_handle() as usize, std::ptr::null(), WICDecodeMetadataCacheOnDemand).unwrap();
                d.GetFrame(0).unwrap().CopyPixels(std::ptr::null(), 6000 * 3, &mut all).unwrap();
                println!("pane {shared:?}, full size by name {by_name:?}, full size by handle {:?}", t.elapsed());
            }
        }
        let _ = std::fs::remove_file(&p);
    }

    /// A JPEG of `w` x `h` whose four corners are told apart by colour, with the EXIF orientation `o` written in
    /// (no tag at all for 0).
    fn corner_jpeg(path: &Path, w: u32, h: u32, o: u16) {
        use image::codecs::jpeg::JpegEncoder;
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            let (left, top) = (x < w / 2, y < h / 2);
            match (left, top) {
                (true, true) => image::Rgb([230, 20, 20]),
                (false, true) => image::Rgb([20, 230, 20]),
                (true, false) => image::Rgb([20, 20, 230]),
                (false, false) => image::Rgb([230, 230, 20]),
            }
        });
        let mut jpg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpg, 95).encode_image(&img).unwrap();
        if o != 0 {
            // SOI, then an APP1 "Exif" segment with one IFD entry: Orientation (0x0112, SHORT, 1 value)
            let mut seg = b"Exif\0\0MM\0\x2a\0\0\0\x08".to_vec();
            seg.extend_from_slice(&[0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, (o >> 8) as u8, o as u8, 0, 0, 0, 0, 0, 0]);
            let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
            out.extend_from_slice(&((seg.len() + 2) as u16).to_be_bytes());
            out.extend_from_slice(&seg);
            out.extend_from_slice(&jpg[2..]);
            jpg = out;
        }
        std::fs::write(path, jpg).unwrap();
    }

    fn at(b: &Bgra, x: u32, y: u32) -> (u8, u8, u8) {
        let i = ((y * b.width + x) * 4) as usize;
        (b.data[i + 2], b.data[i + 1], b.data[i])
    }

    /// The same upright picture the Quick Look decoder (`look::decode`, which applies the tag with the image crate)
    /// makes, for every orientation: the corners land in the same places.
    #[test]
    fn every_orientation_comes_out_as_quick_look_has_it() {
        let dir = std::env::temp_dir().join(format!("rf-pane-pic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for o in 1..=8u16 {
            let p = dir.join(format!("o{o}.jpg"));
            corner_jpeg(&p, 96, 64, o);
            let ours = decode(&p, 1000).unwrap();
            let theirs = crate::look::decode::decode_full(&p, 1000).unwrap().frames.remove(0).0;
            assert_eq!((ours.width, ours.height), (theirs.width, theirs.height), "orientation {o}: size");
            // (both really read the tag: a picture turned on its side has its sides swapped, a turned-round one its corners)
            assert_eq!((ours.width, ours.height), if o >= 5 { (64, 96) } else { (96, 64) }, "orientation {o}: sides");
            if o == 3 {
                assert!(at(&ours, 5, 5).0 > 200 && at(&ours, 5, 5).1 > 200, "turned round: the yellow corner is at the top left");
            }
            let (w, h) = (ours.width, ours.height);
            for (x, y) in [(5, 5), (w - 6, 5), (5, h - 6), (w - 6, h - 6)] {
                let (a, b) = (at(&ours, x, y), at(&theirs, x, y));
                let close = |p: u8, q: u8| p.abs_diff(q) < 40;
                assert!(close(a.0, b.0) && close(a.1, b.1) && close(a.2, b.2), "orientation {o} at ({x},{y}): ours {a:?}, Quick Look {b:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A picture of 300 x 200 whose pixels say where they are, counting the rows it is asked for.
    #[windows::core::implement(IWICBitmapSource)]
    struct Counted(std::sync::Arc<std::sync::atomic::AtomicU32>);

    impl windows::Win32::Graphics::Imaging::IWICBitmapSource_Impl for Counted_Impl {
        fn GetSize(&self, width: *mut u32, height: *mut u32) -> windows::core::Result<()> {
            unsafe { (*width, *height) = (300, 200) };
            Ok(())
        }
        fn GetPixelFormat(&self) -> windows::core::Result<windows::core::GUID> {
            Ok(GUID_WICPixelFormat32bppBGRA)
        }
        fn GetResolution(&self, x: *mut f64, y: *mut f64) -> windows::core::Result<()> {
            unsafe { (*x, *y) = (96., 96.) };
            Ok(())
        }
        fn CopyPalette(&self, _: windows::core::Ref<windows::Win32::Graphics::Imaging::IWICPalette>) -> windows::core::Result<()> {
            Err(windows::Win32::Foundation::E_NOTIMPL.into())
        }
        fn CopyPixels(&self, part: *const windows::Win32::Graphics::Imaging::WICRect, stride: u32, size: u32, to: *mut u8) -> windows::core::Result<()> {
            let (x, y, w, h) = unsafe { part.as_ref() }.map_or((0, 0, 300, 200), |r| (r.X as usize, r.Y as usize, r.Width as usize, r.Height as usize));
            assert!(h == 0 || (h - 1) * stride as usize + w * 4 <= size as usize);
            self.0.fetch_add(h as u32, std::sync::atomic::Ordering::Relaxed);
            for row in 0..h {
                let to = unsafe { std::slice::from_raw_parts_mut(to.add(row * stride as usize), w * 4) };
                for (column, pixel) in to.chunks_exact_mut(4).enumerate() {
                    pixel.copy_from_slice(&[((x + column) % 256) as u8, ((x + column) / 256) as u8, (y + row) as u8, 255]);
                }
            }
            Ok(())
        }
    }

    /// However a picture is turned, its file is read through once: asked by the rotator itself, a source gave every row again for each
    /// few columns, and a photo taken sideways took seconds.
    #[test]
    fn a_turned_picture_reads_its_source_once() {
        ensure_com();
        // row by row, as the converter after the rotator asks (asked for everything at once, the rotator reads its source once by itself)
        let whole = |src: &IWICBitmapSource, w: u32, h: u32| {
            let mut data = vec![0; (w * h * 4) as usize];
            for (y, row) in data.chunks_exact_mut(w as usize * 4).enumerate() {
                let part = windows::Win32::Graphics::Imaging::WICRect { X: 0, Y: y as i32, Width: w as i32, Height: 1 };
                unsafe { src.CopyPixels(&part, w * 4, row) }.unwrap();
            }
            image::RgbaImage::from_raw(w, h, data).unwrap()
        };
        for o in 2..=8u16 {
            let rows = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
            let src: IWICBitmapSource = Counted(rows.clone()).into();
            let mut expected = image::DynamicImage::ImageRgba8(whole(&src, 300, 200));
            expected.apply_orientation(image::metadata::Orientation::from_exif(o as u8).unwrap());
            rows.store(0, std::sync::atomic::Ordering::Relaxed);
            let factory: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
            let got = whole(&turned(&factory, &src, o).unwrap(), expected.width(), expected.height());
            assert!(got == expected.into_rgba8(), "orientation {o}");
            assert_eq!(rows.load(std::sync::atomic::Ordering::Relaxed), 200, "orientation {o}: rows read");
        }
    }

    #[test]
    fn long_side_is_the_size_asked_and_small_ones_are_not_enlarged() {
        let dir = std::env::temp_dir().join(format!("rf-pane-pic-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.jpg");
        corner_jpeg(&big, 640, 360, 0);
        let b = decode(&big, 160).unwrap();
        assert_eq!((b.width, b.height), (160, 90));
        let small = dir.join("small.jpg");
        corner_jpeg(&small, 64, 48, 0);
        let s = decode(&small, 384).unwrap();
        assert_eq!((s.width, s.height), (64, 48));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn png_previews_fit_both_sides_without_enlarging() {
        let dir = std::env::temp_dir().join(format!("rf-pane-png-box-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("photo.png");
        image::RgbImage::new(600, 400).save(&p).unwrap();
        for (size, bounds, expected) in [
            (640, (480, 522), (480, 320)),
            (640, (480, 240), (360, 240)),
            (640, (900, 900), (600, 400)),
            (300, (900, 900), (300, 200)),
        ] {
            let (b, original) = super::decode_in(&p, size, Some(bounds)).unwrap();
            assert_eq!(original, (600, 400));
            assert_eq!((b.width, b.height), expected);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A PNG's transparency comes out as straight alpha (what GPUI draws), not premultiplied.
    #[test]
    fn png_alpha_is_straight() {
        let dir = std::env::temp_dir().join(format!("rf-pane-pic-png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 100, 50, 128])).save(&p).unwrap();
        let b = decode(&p, 64).unwrap();
        let i = 0usize;
        assert_eq!((b.data[i + 2], b.data[i + 1], b.data[i], b.data[i + 3]), (200, 100, 50, 128));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_wic_cannot_read_is_an_error_and_the_list_of_formats_is_short() {
        let dir = std::env::temp_dir().join(format!("rf-pane-pic-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("not-a-picture.jpg");
        std::fs::write(&p, b"this is text").unwrap();
        assert!(decode(&p, 64).is_err());
        assert!(handles(Path::new("a.JPG")) && handles(Path::new("a.png")));
        assert!(!handles(Path::new("a.mp4")) && !handles(Path::new("a.pdf")) && !handles(Path::new("a.heic")) && !handles(Path::new("noext")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn strip_weights_keep_constant_channels_at_the_edges() {
        for (src, dst) in [(7901, 384), (4523, 220), (13, 1), (1, 1)] {
            let kernels = taps(src, dst);
            assert_eq!(kernels.len(), dst as usize);
            for tap in kernels {
                assert!(tap.start + tap.weights.len() <= src as usize);
                assert!((tap.weights.iter().sum::<f32>() - 1.0).abs() < 0.00001);
            }
        }
    }

    #[test]
    fn fitted_colours_survive_all_eight_orientations() {
        ensure_com();
        let factory: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let orders = [
            [0, 1, 2, 3, 4, 5], [2, 1, 0, 5, 4, 3], [5, 4, 3, 2, 1, 0], [3, 4, 5, 0, 1, 2],
            [0, 3, 1, 4, 2, 5], [3, 0, 4, 1, 5, 2], [5, 2, 4, 1, 3, 0], [2, 5, 1, 4, 0, 3],
        ];
        let pixel = |i: u8| [i, 80 + i, 200 - i, 255];
        for (index, order) in orders.into_iter().enumerate() {
            let image = Bgra { width: 3, height: 2, data: (0..6).flat_map(pixel).collect() };
            let out = orient_fitted(&factory, image, index as u16 + 1).unwrap();
            assert_eq!((out.width, out.height), if index < 4 { (3, 2) } else { (2, 3) });
            assert_eq!(out.data, order.into_iter().flat_map(pixel).collect::<Vec<_>>());
        }
    }

    #[test]
    fn cached_srgb_bytes_keep_the_original_rounding() {
        for i in 0..=65536 {
            let x = i as f32 / 65536.0;
            assert_eq!(super::encoded(x), super::encode_channel(x));
        }
        for x in [-0.1, 1.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(super::encoded(x), super::encode_channel(x));
        }
    }

    #[test]
    fn linear_photo_fit_encodes_straight_channels_after_filtering() {
        for p3 in [false, true] {
            assert_eq!(to_bgra([0.25, 0.25, 0.25, 0.5], p3), [188, 188, 188, 128]);
            assert_eq!(to_bgra([0.1, 0.2, 0.3, 0.0], p3), [0; 4]);
        }
        assert_eq!(to_bgra([0.5, 0.0, 0.0, 1.0], true), [0, 0, 205, 255]);
        assert_eq!(to_bgra([0.5, 0.0, 0.0, 1.0], false), [0, 0, 188, 255]);
    }

    #[test]
    fn a_fitted_jpeg_reports_the_upright_original_size() {
        let path = std::env::temp_dir().join(format!("rf-sized-fit-{}.jpg", std::process::id()));
        corner_jpeg(&path, 3072, 384, 6);
        let (image, original) = decode_sized(&path, 384).unwrap();
        let _ = std::fs::remove_file(path);
        assert_eq!(original, (384, 3072));
        assert_eq!((image.width, image.height), (48, 384));
    }

    #[test]
    fn a_large_tagged_jpeg_keeps_its_linear_profile_during_the_fit() {
        use image::ImageEncoder;
        let png = png::Decoder::new(std::io::Cursor::new(include_bytes!("../tests/data/linear16.png"))).read_info().unwrap();
        let path = std::env::temp_dir().join(format!("rf-wide-jpeg-{}.jpg", std::process::id()));
        let mut bytes = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new(&mut bytes);
        enc.set_icc_profile(png.info().icc_profile.as_ref().unwrap().to_vec()).unwrap();
        enc.write_image(&vec![128; 8192 * 32 * 3], 8192, 32, image::ExtendedColorType::Rgb8).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let b = decode(&path, 384).unwrap();
        let _ = std::fs::remove_file(path);
        assert_eq!((b.width, b.height), (384, 2));
        assert!(at(&b, 192, 0).0.abs_diff(188) <= 2);
    }

    #[test]
    fn a_high_depth_fit_keeps_straight_colour_and_partial_alpha() {
        use image::ImageEncoder;
        let png = png::Decoder::new(std::io::Cursor::new(include_bytes!("../tests/data/linear16.png"))).read_info().unwrap();
        let path = std::env::temp_dir().join(format!("rf-linear-alpha-{}.png", std::process::id()));
        {
            let mut enc = image::codecs::png::PngEncoder::new(std::fs::File::create(&path).unwrap());
            enc.set_icc_profile(png.info().icc_profile.as_ref().unwrap().to_vec()).unwrap();
            let data = [32768_u16; 4].map(u16::to_ne_bytes).concat().repeat(2112 * 44);
            enc.write_image(&data, 2112, 44, image::ExtendedColorType::Rgba16).unwrap();
        }
        let result = decode(&path, 384);
        let _ = std::fs::remove_file(path);
        let image = result.unwrap();
        assert_eq!((image.width, image.height), (384, 8));
        let pixel = &image.data[(4 * 384 + 192) * 4..][..4];
        assert!(pixel[..3].iter().all(|v| v.abs_diff(188) <= 2), "{pixel:?}");
        assert!(pixel[3].abs_diff(128) <= 1);
    }

    #[test]
    fn a_large_linear_photo_keeps_highlight_energy() {
        use image::ImageEncoder;
        let png = png::Decoder::new(std::io::Cursor::new(include_bytes!("../tests/data/linear16.png"))).read_info().unwrap();
        let path = std::env::temp_dir().join(format!("rf-stripes-{}.png", std::process::id()));
        {
            let mut enc = image::codecs::png::PngEncoder::new(std::fs::File::create(&path).unwrap());
            enc.set_icc_profile(png.info().icc_profile.as_ref().unwrap().to_vec()).unwrap();
            let data = [0, 0, 0, 255, 255, 255].repeat(2048 * 4);
            enc.write_image(&data, 4096, 4, image::ExtendedColorType::Rgb8).unwrap();
        }
        let b = decode(&path, 1024).unwrap();
        let _ = std::fs::remove_file(path);
        assert_eq!((b.width, b.height), (1024, 1));
        assert!(at(&b, 512, 0).0.abs_diff(188) <= 2);
    }

    #[test]
    fn reads_the_profile_name_through_wic() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/linear16.png");
        let png = png::Decoder::new(std::io::Cursor::new(include_bytes!("../tests/data/linear16.png"))).read_info().unwrap();
        let expected = colour::icc_name(png.info().icc_profile.as_ref().unwrap()).unwrap();
        assert_eq!(source_colour(&path), Some(expected));
    }

    #[test]
    fn exif_srgb_is_an_identity_but_uncalibrated_is_not() {
        ensure_com();
        unsafe {
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            for space in [1, 65535] {
                let context = factory.CreateColorContext().unwrap();
                context.InitializeFromExifColorSpace(space).unwrap();
                assert_eq!(already_srgb(&context), space == 1);
            }
        }
    }

    #[test]
    fn linear_rgb_is_converted_to_srgb_without_changing_alpha() {
        // Synthetic 16-bit RGBA, linear sRGB primaries, half red, quarter green, eighth blue, half alpha.
        let path = std::env::temp_dir().join(format!("rf-linear-{}.png", std::process::id()));
        std::fs::write(&path, include_bytes!("../tests/data/linear16.png")).unwrap();
        for size in [8, 4] {
            let b = decode(&path, size).unwrap();
            assert_eq!((b.width, b.height), (size, size));
            let (r, g, b_channel) = at(&b, 0, 0);
            assert!(r.abs_diff(188) <= 2 && g.abs_diff(137) <= 2 && b_channel.abs_diff(99) <= 2, "{r} {g} {b_channel}");
            assert!(b.data[3].abs_diff(128) <= 1);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn webp_profile_is_bounded_and_must_be_complete() {
        let path = std::env::temp_dir().join(format!("rf-icc-{}.webp", std::process::id()));
        let mut bytes = b"RIFF\x9e\0\0\0WEBPVP8X\x0a\0\0\0\x20\0\0\0\0\0\0\0\0\0ICCP\x80\0\0\0".to_vec();
        std::fs::write(&path, &bytes).unwrap();
        assert!(webp_profile(&path).is_none());
        bytes.extend([7; 128]);
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(webp_profile(&path).unwrap(), [7; 128]);
        bytes[34..38].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        assert!(webp_profile(&path).is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn fitting() {
        assert_eq!(fitted(1920, 1080, 384), (384, 216));
        assert_eq!(fitted(1080, 1920, 384), (216, 384));
        assert_eq!(fitted(100, 50, 384), (100, 50));
        assert_eq!(fitted(8000, 1, 384), (384, 1));
    }
}
