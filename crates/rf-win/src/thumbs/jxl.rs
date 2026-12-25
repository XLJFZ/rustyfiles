//! The pane needs sRGB even when a JPEG XL file specifies wide primaries or carries an ICC profile.
//! A shell thumbnail provider is optional and gives us no colour information with its bitmap.

use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Duration;
use std::path::Path;

use image::RgbaImage;
use jxl_oxide::{AllocTracker, EnumColourEncoding, JxlImage, RenderingIntent};

use super::Bgra;

const SWITCH: &str = "--jpeg-xl-preview";
const MAX_BYTES: u64 = 96 << 20;
static HOST: OnceLock<std::path::PathBuf> = OnceLock::new();

/// Called before starting the UI. Only a host that handles the switch can launch a worker.
/// Release builds abort on panic, so a damaged picture must be decoded outside the browser.
pub fn jpeg_xl_worker() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(SWITCH)) {
        if let Ok(path) = std::env::current_exe() {
            let _ = HOST.set(path);
        }
        return false;
    }
    if let Some(side) = args.next().and_then(|v| v.to_str()?.parse::<u32>().ok()).filter(|v| (1..=4096).contains(v)) {
        let strip = match (args.next(), args.next()) {
            (None, None) => None,
            (Some(w), Some(h)) => {
                let parse = |v: &std::ffi::OsStr| v.to_str()?.parse::<u32>().ok().filter(|n| (1..=4096).contains(n));
                let (Some(w), Some(h)) = (parse(&w), parse(&h)) else { return true };
                Some((w, h))
            }
            _ => return true,
        };
        let _ = write_preview(side, strip);
    }
    true
}

fn write_preview(side: u32, strip: Option<(u32, u32)>) -> Option<()> {
    let image = decode(std::io::stdin().lock().take(if strip.is_some() { 4 << 20 } else { MAX_BYTES }), side, strip)?;
    let frame = crate::look::decode::bgra_within(image, side);
    let mut out = std::io::stdout().lock();
    out.write_all(&frame.width.to_le_bytes()).ok()?;
    out.write_all(&frame.height.to_le_bytes()).ok()?;
    out.write_all(&frame.data).ok()?;
    out.flush().ok()
}

fn read_preview(mut input: impl Read, side: u32) -> Option<Bgra> {
    let mut num = [0; 4];
    input.read_exact(&mut num).ok()?;
    let width = u32::from_le_bytes(num);
    input.read_exact(&mut num).ok()?;
    let height = u32::from_le_bytes(num);
    if width == 0 || height == 0 || width.max(height) > side.min(4096) {
        return None;
    }
    let mut data = vec![0; (width * height * 4) as usize];
    input.read_exact(&mut data).ok()?;
    (input.read(&mut num).ok()? == 0).then_some(Bgra { width, height, data })
}

pub(super) fn preview(path: &Path, size: u32, stale: impl Fn() -> bool) -> Option<Bgra> {
    if stale() { return None; }
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_BYTES {
        return None;
    }
    // Pass the already-open file, never a path to reopen after it has changed.
    isolated(size.clamp(1, 4096), file.into(), None, stale)
}

// Compare the complete strip, not the filename or timestamp. A replacement can keep both.
// Two photos can each have a pane render and a tile. Keep the previous two-entry byte budget.
struct Recent {
    bytes: Vec<u8>,
    dims: (u32, u32),
    side: u32,
    frame: Bgra,
}

fn remember(cache: &mut Vec<Recent>, entry: Recent) {
    const BUDGET: usize = 2 * ((4 << 20) + (256 << 10));
    let cost = |r: &Recent| r.bytes.len() + r.frame.data.len();
    // Concurrent requests can finish the same render before either has populated the cache.
    if cache.iter().any(|r| r.side == entry.side && r.dims == entry.dims && r.bytes == entry.bytes) {
        return;
    }
    while !cache.is_empty() && (cache.len() >= 4 || cache.iter().map(cost).sum::<usize>() + cost(&entry) > BUDGET) {
        cache.remove(0);
    }
    cache.push(entry);
}

pub(crate) fn dng_preview(bytes: &[u8], size: u32, dims: (u32, u32)) -> Option<Bgra> {
    static CACHE: std::sync::Mutex<Vec<Recent>> = std::sync::Mutex::new(Vec::new());
    let side = size.clamp(1, 4096).min(dims.0.max(dims.1));
    if let Ok(cache) = CACHE.lock()
        && let Some(hit) = cache.iter().find(|r| r.side == side && r.dims == dims && r.bytes == bytes)
    {
        return Some(hit.frame.clone());
    }
    let frame = isolated(side, Stdio::piped(), Some((bytes.to_vec(), dims)), || false)?;
    if bytes.len() <= 256 * 1024 && frame.data.len() <= 4 << 20 && let Ok(mut cache) = CACHE.lock() {
        remember(&mut cache, Recent { bytes: bytes.to_vec(), dims, side, frame: frame.clone() });
    }
    Some(frame)
}

fn isolated(side: u32, input: Stdio, strip: Option<(Vec<u8>, (u32, u32))>, stale: impl Fn() -> bool) -> Option<Bgra> {
    let mut cmd = Command::new(HOST.get()?);
    cmd.args([SWITCH, &side.to_string()]);
    if let Some((_, (w, h))) = &strip {
        cmd.args([w.to_string(), h.to_string()]);
    }
    let mut child = cmd.stdin(input).stdout(Stdio::piped()).stderr(Stdio::null())
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .spawn().ok()?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let output = child.stdout.take();
    let stdin = child.stdin.take();
    // Drain the pipe while the worker is writing. A stalled decoder must not hold a pane thread indefinitely.
    let reader = std::thread::Builder::new().spawn(move || {
        if let Some((bytes, _)) = strip {
            let Some(mut pipe) = stdin else { return };
            if pipe.write_all(&bytes).is_err() { return; }
        }
        let _ = tx.send(output.and_then(|pipe| read_preview(pipe, side)));
    });
    let frame = reader.ok().and_then(|_| wait_for_frame(&rx, stale));
    if frame.is_none() {
        let _ = child.kill();
    }
    child.wait().ok()?.success().then_some(frame).flatten()
}

// Poll only while a child is running. A newer selection should not wait for a full decode.
fn wait_for_frame(rx: &std::sync::mpsc::Receiver<Option<Bgra>>, stale: impl Fn() -> bool) -> Option<Bgra> {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !stale() {
        let remaining = deadline.checked_duration_since(std::time::Instant::now())?;
        match rx.recv_timeout(remaining.min(Duration::from_millis(25))) {
            Ok(frame) => return frame,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    None
}

fn fitted(w: u32, h: u32, side: u32) -> (u32, u32) {
    let scale = side as f64 / w.max(h) as f64;
    let fit = |v: u32| ((v as f64 * scale).round() as u32).max(1);
    (fit(w), fit(h))
}

fn decode(reader: impl Read, size: u32, strip: Option<(u32, u32)>) -> Option<RgbaImage> {
    // This decoder renders at the original resolution. Bound its working grids separately from
    // the outgoing RGBA buffer, and let the shell handle pictures beyond the pane's budget.
    let budget = if strip.is_some() { 64 << 20 } else { 768 << 20 };
    let mut picture = JxlImage::builder().alloc_tracker(AllocTracker::with_limit(budget)).read(reader).ok()?;
    let (w, h) = (picture.width(), picture.height());
    if !picture.is_loading_done() || w.max(h) > 32768 || u64::from(w) * u64::from(h) > 50_000_000 {
        return None;
    }
    let metadata = &picture.image_header().metadata;
    // A DNG preview strip must describe the same upright RGB image as its directory.
    if let Some(dims) = strip {
        if dims != (w, h) || metadata.orientation != 1 || metadata.grayscale() || metadata.bit_depth.bits_per_sample() != 8
            || !metadata.ec_info.is_empty() || metadata.animation.is_some()
        {
            return None;
        }
    }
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
    let side = size.clamp(1, 4096);
    let reduce = w.max(h) > side;
    if reduce {
        target.tf = jxl_oxide::color::TransferFunction::Linear;
    }
    // Request the transform before rendering, while the decoder still has the source precision.
    picture.request_color_encoding(target);
    if reduce {
        // A 34 MP photo exhausted the decoder budget before the first row (#4858).
        // Keep one filter across bands to avoid seams and a second, sRGB resize.
        return render_linear(&mut picture, (8_000_000 / w).max(1), side);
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

type Pixel = [f32; 4];

fn add(dst: &mut Pixel, src: Pixel, weight: f32) {
    for c in 0..4 { dst[c] += src[c] * weight; }
}

fn encode([r, g, b, a]: Pixel) -> image::Rgba<u8> {
    let byte = |v: f32| {
        let l = (v / a.max(f32::EPSILON)).clamp(0.0, 1.0);
        let s = if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).round() as u8
    };
    image::Rgba([byte(r), byte(g), byte(b), (a * 255.0).round() as u8])
}

fn render_linear(picture: &mut JxlImage, band_rows: u32, side: u32) -> Option<RgbaImage> {
    let (w, h) = (picture.width(), picture.height());
    let (tw, th) = fitted(w, h, side);
    let mut image = RgbaImage::new(tw, th);
    let mut output = image.rows_mut();
    let horizontal = taps(w, tw);
    let vertical = taps(h, th);
    let mut linear = vec![[0.0; 4]; w as usize];
    let mut line = vec![[0.0; 4]; tw as usize];
    // Only the output rows whose filter overlaps the current input row are live.
    let mut pending = std::collections::VecDeque::new();
    let mut next = 0;
    for top in (0..h).step_by(band_rows as usize) {
        let height = band_rows.min(h - top);
        picture.set_image_region(jxl_oxide::CropInfo { left: 0, top, width: w, height });
        let frame = picture.render_frame_cropped(0).ok()?;
        let mut stream = frame.stream();
        let channels = stream.channels() as usize;
        if (stream.width(), stream.height()) != (w, height) || !(1..=4).contains(&channels) {
            return None;
        }
        let mut row = vec![0.0f32; w as usize * channels];
        for y in top as usize..(top + height) as usize {
            if stream.write_to_buffer(&mut row) != row.len() {
                return None;
            }
            for (dst, src) in linear.iter_mut().zip(row.chunks_exact(channels)) {
                let [r, g, b, a] = expand(src, 1.0)?;
                *dst = [r * a, g * a, b * a, a];
            }
            for (dst, tap) in line.iter_mut().zip(&horizontal) {
                *dst = [0.0; 4];
                for (&src, &weight) in linear[tap.start..].iter().zip(&tap.weights) {
                    add(dst, src, weight);
                }
            }
            while let Some(tap) = vertical.get(next).filter(|t| t.start == y) {
                pending.push_back((tap, vec![[0.0; 4]; tw as usize]));
                next += 1;
            }
            for (tap, pixels) in &mut pending {
                let weight = tap.weights[y - tap.start];
                for (dst, &src) in pixels.iter_mut().zip(&line) {
                    add(dst, src, weight);
                }
            }
            while pending.front().is_some_and(|(tap, _)| y + 1 == tap.start + tap.weights.len()) {
                let (_, pixels) = pending.pop_front()?;
                for (dst, pixel) in output.next()?.zip(pixels) {
                    *dst = encode(pixel);
                }
            }
        }
    }
    if output.next().is_some() { return None; }
    Some(image)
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

#[cfg(test)]
mod tests {
    use super::*;
    use rf_convert::{Picture, PictureFormat, PictureOptions, encode_picture};

    #[test]
    fn recent_strips_share_a_byte_budget_and_do_not_duplicate_renders() {
        let entry = |id, side, len| Recent {
            bytes: vec![id], dims: (1024, 1024), side,
            frame: Bgra { width: side, height: side, data: vec![0; len] },
        };
        let mut cache = Vec::new();
        for id in [1, 2, 1] {
            for side in [384, 512] {
                remember(&mut cache, entry(id, side, (side * side * 4) as usize));
            }
        }
        assert_eq!(cache.len(), 4);
        remember(&mut cache, entry(3, 1024, 4 << 20));
        assert_eq!(cache.len(), 4);
        assert_eq!(cache[0].side, 512);
        remember(&mut cache, entry(4, 1024, 4 << 20));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache[0].bytes, [3]);
    }

    #[test]
    fn a_stale_preview_stops_waiting_even_with_the_output_pipe_open() {
        let (tx, rx) = std::sync::mpsc::channel();
        let polls = std::cell::Cell::new(0);
        assert!(wait_for_frame(&rx, || {
            polls.set(polls.get() + 1);
            polls.get() > 1
        }).is_none());
        assert_eq!(polls.get(), 2);
        drop(tx);
        assert!(wait_for_frame(&rx, || false).is_none());
    }

    #[test]
    fn only_complete_bounded_worker_frames_are_displayed() {
        let valid = [1, 0, 0, 0, 1, 0, 0, 0, 42, 23, 7, 255];
        assert_eq!(read_preview(&valid[..], 1).unwrap().data, valid[8..]);
        for len in 0..valid.len() {
            assert!(read_preview(&valid[..len], 1).is_none());
        }
        assert!(read_preview(&[255; 8][..], 4096).is_none());
        assert!(read_preview(&[0; 8][..], 4096).is_none());
        assert!(read_preview(&[valid, valid].concat()[..], 1).is_none());
    }

    #[test]
    fn cropped_bands_keep_every_row_including_the_short_last_band() {
        let rgba: Vec<u8> = (0..32).flat_map(|y| [y * 7, 96, 45, 255].repeat(64)).collect();
        let picture = Picture { width: 64, height: 32, rgba: &rgba };
        let bytes = encode_picture(picture, PictureFormat::Jxl, &PictureOptions::default()).unwrap();
        let mut image = JxlImage::builder().read(bytes.as_slice()).unwrap();
        let full = render_linear(&mut image, 32, 32).unwrap();
        assert_ne!(full.get_pixel(0, 0), full.get_pixel(0, 15));
        assert_eq!(render_linear(&mut image, 13, 32).unwrap(), full);
    }

    #[test]
    fn highlights_are_averaged_in_linear_light() {
        let weights = taps(2, 1);
        let pair = |black_alpha| {
            let mut pixel = [0.0; 4];
            add(&mut pixel, [1.0; 4], weights[0].weights[0]);
            add(&mut pixel, [0.0, 0.0, 0.0, black_alpha], weights[0].weights[1]);
            encode(pixel).0
        };
        assert_eq!(pair(1.0), [188, 188, 188, 255]);
        assert_eq!(pair(0.0), [255, 255, 255, 128]);
    }

    #[test]
    fn a_short_axis_and_a_noninteger_reduction_keep_constant_colour() {
        for (src, dst) in [(1, 1), (5504, 274), (7706, 384), (37, 36)] {
            let samples = taps(src, dst);
            assert_eq!(samples.len(), dst as usize);
            for t in samples {
                assert!(t.start + t.weights.len() <= src as usize);
                assert!((t.weights.iter().sum::<f32>() - 1.0).abs() < 0.00001);
            }
        }
    }

    #[test]
    fn a_jpeg_xl_preview_keeps_colour_and_straight_alpha() {
        for alpha in [128, 255] {
            let rgba = [210, 96, 45, alpha].repeat(64 * 32);
            let picture = Picture { width: 64, height: 32, rgba: &rgba };
            let bytes = encode_picture(picture, PictureFormat::Jxl, &PictureOptions::default()).unwrap();
            let image = decode(bytes.as_slice(), 32, None).unwrap();
            assert!(decode(bytes.as_slice(), 32, Some((64, 33))).is_none());
            if alpha == 128 {
                assert!(decode(bytes.as_slice(), 32, Some((64, 32))).is_none());
            }
            assert_eq!(image.dimensions(), (32, 16));
            let b = crate::look::decode::bgra_within(image, 32);
            assert_eq!((b.width, b.height), (32, 16));
            let px = &b.data[..4];
            assert_eq!(px[3], alpha);
            assert!(px[0].abs_diff(45) <= 8 && px[1].abs_diff(96) <= 8 && px[2].abs_diff(210) <= 8, "{px:?}");
            assert!(decode(&bytes[..4], 32, None).is_none());
        }
    }
}
