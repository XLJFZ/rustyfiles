//! Fit opaque sRGB and Display P3 photos in linear light while WIC reads
//! the next rows. Other formats and alpha use the general float path.

use super::{Bgra, IWICBitmapSource, to_bgra};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat48bppRGB, WICRect};

use std::io::{Read, Seek, SeekFrom};

/// Only accept a classic little-endian, uncompressed, single-strip RGB16
/// first frame. WIC still supplies the profile, orientation and dimensions.
fn strip(reader: &mut (impl Read + Seek), w: u32, h: u32) -> Option<u64> {
    let mut header = [0; 8];
    reader.rewind().ok()?;
    reader.read_exact(&mut header).ok()?;
    if &header[..4] != b"II*\0" { return None; }
    let ifd = u32::from_le_bytes(header[4..].try_into().ok()?);
    reader.seek(SeekFrom::Start(ifd.into())).ok()?;
    let mut count = [0; 2];
    reader.read_exact(&mut count).ok()?;
    let n = usize::from(u16::from_le_bytes(count));
    if !(10..=256).contains(&n) { return None; }
    let mut entries = vec![0; n * 12];
    reader.read_exact(&mut entries).ok()?;
    let bytes = w.checked_mul(h)?.checked_mul(6)?;
    let mut prev = 0;
    let mut found = 0;
    let mut bits = 0;
    let mut offset = 0;
    for e in entries.chunks_exact(12) {
        let tag = u16::from_le_bytes([e[0], e[1]]);
        if tag <= prev { return None; }
        prev = tag;
        let kind = u16::from_le_bytes([e[2], e[3]]);
        let count = u32::from_le_bytes(e[4..8].try_into().ok()?);
        let value = u32::from_le_bytes(e[8..].try_into().ok()?);
        match (tag, kind, count, value) {
            (256, 3 | 4, 1, x) if x == w => (),
            (257, 3 | 4, 1, x) if x == h => (),
            (258, 3, 3, x) => bits = x,
            (259, 3, 1, 1) | (262, 3, 1, 2) | (277, 3, 1, 3) | (284, 3, 1, 1) => (),
            (273, 4, 1, x) if x >= 8 => offset = x,
            (278, 3 | 4, 1, x) if x >= h => (),
            (279, 4, 1, x) if x == bytes => (),
            // Reject nonstandard layouts, fill order, prediction, tiles,
            // extra samples and explicit sample formats (including floats).
            (256..=259 | 262 | 266 | 273 | 277..=279 | 284 | 317 | 322..=325 | 338..=339, ..) => return None,
            _ => continue,
        }
        found += 1;
    }
    if found != 10 || u64::from(offset) + u64::from(bytes) > reader.seek(SeekFrom::End(0)).ok()? { return None; }
    reader.seek(SeekFrom::Start(bits.into())).ok()?;
    let mut depths = [0; 6];
    reader.read_exact(&mut depths).ok()?;
    (depths == [16, 0, 16, 0, 16, 0]).then_some(offset.into())
}

type Kernel = (usize, Vec<f32>);

// Integrate each output pixel's footprint in linear light for substantial
// reductions. Integer edge coordinates keep adjacent strips contiguous
// even at fractional ratios. Retain cubic interpolation near native size.
fn weights(input: usize, output: usize) -> Vec<Kernel> {
    if input >= 2 * output {
        return (0..output).map(|i| {
            let left = i * input;
            let right = left + input;
            let first = left / output;
            let end = right.div_ceil(output);
            let mut taps: Vec<_> = (first..end).map(|j| {
                let span = right.min((j + 1) * output) - left.max(j * output);
                (span as f64 / input as f64) as f32
            }).collect();
            // Put the rounding residual on the smallest contribution.
            let residual = 1.0 - taps.iter().copied().map(f64::from).sum::<f64>();
            let k = if taps[0] < taps[taps.len() - 1] { 0 } else { taps.len() - 1 };
            taps[k] = (f64::from(taps[k]) + residual) as f32;
            (first, taps)
        }).collect();
    }
    let ratio = input as f64 / output as f64;
    (0..output).map(|i| {
        let mid = (i as f64 + 0.5) * ratio - 0.5;
        let first = (mid - 2.0 * ratio).ceil().max(0.0) as usize;
        let end = ((mid + 2.0 * ratio).ceil() as usize).min(input);
        let taps: Vec<_> = (first..end).map(|j| {
            let x = (j as f64 - mid).abs() / ratio;
            if x < 1.0 { 1.0 + x * x * (1.5 * x - 2.5) } else { 0.5 * (2.0 - x).powi(2) * (1.0 - x) }
        }).collect();
        // Normalise before rounding to avoid a systematic gain error on long kernels.
        let sum: f64 = taps.iter().sum();
        let taps = taps.into_iter().map(|x| (x / sum) as f32).collect();
        (first, taps)
    }).collect()
}

struct Band<'a> {
    pixels: Vec<u8>,
    rows: &'a [Kernel],
    output: &'a mut [u8],
}

fn inverse(v: f64) -> f32 {
    (if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }) as f32
}

// The 548-byte profile matched by display_p3 has its own 16.16 curve
// coefficients. Using the sRGB defaults loses faint shadow tints (#4950).
fn profile_linear(v: f64, p3: bool) -> f32 {
    if !p3 { return inverse(v); }
    (if v < 2556. / 65536. { v * (5046. / 65536.) }
     else { ((62128. * v + 3408.) / 65536.).powf(157286. / 65536.) }) as f32
}

fn rgb16_table(p3: bool) -> &'static [f32] {
    static SRGB: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    static P3: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let table = if p3 { &P3 } else { &SRGB };
    table.get_or_init(|| (0..=65535).map(|i| profile_linear(i as f64 / 65535., p3)).collect())
}

// Each worker owns its buffers. Keep their high-water mark until the
// photo is finished, even when rounding makes adjacent bands uneven.
#[derive(Default)]
struct Scratch {
    row: Vec<[f32; 4]>,
    scaled: Vec<[f32; 4]>,
    sums: Vec<[f64; 4]>,
}

fn filter<const BYTES: usize>(scratch: &mut Scratch, band: &mut Band<'_>, width: usize, columns: &[Kernel], linear: &[f32], p3: bool) {
    let stride = width * BYTES;
    let out = columns.len();
    // A fourth lane lets the compiler vectorise the multiply-adds.
    let Scratch { row, scaled, sums } = scratch;
    row.resize(width, [0.0; 4]);
    let needed = out * (band.pixels.len() / stride);
    if scaled.len() < needed {
        scaled.reserve_exact(needed - scaled.len());
        scaled.resize(needed, [0.0; 4]);
    }
    // Only expose the rows overwritten by this band.
    let scaled = &mut scaled[..needed];
    for (line, dst) in band.pixels.chunks_exact(stride).zip(scaled.chunks_exact_mut(out)) {
        for (q, p) in row.iter_mut().zip(line.chunks_exact(BYTES)) {
            *q = if BYTES == 3 {
                [linear[p[2] as usize], linear[p[1] as usize], linear[p[0] as usize], 0.0]
            } else {
                let get = |i: usize| linear[u16::from_le_bytes([p[i], p[i + 1]]) as usize];
                [get(0), get(2), get(4), 0.0]
            };
        }
        for ((first, taps), pixel) in columns.iter().zip(dst) {
            // Four independent chains shorten both the dependency path and
            // the accumulation of rounding error on wide reductions.
            let samples = &row[*first..*first + taps.len()];
            let (blocks, tail) = samples.as_chunks::<4>();
            let (coeffs, rest) = taps.as_chunks::<4>();
            let mut acc = [[0.0f32; 4]; 4];
            for (block, weights) in blocks.iter().zip(coeffs) {
                for i in 0..4 {
                    for c in 0..4 { acc[i][c] += block[i][c] * weights[i]; }
                }
            }
            let mut sum = std::array::from_fn(|c| (acc[0][c] + acc[1][c]) + (acc[2][c] + acc[3][c]));
            for (v, &k) in tail.iter().zip(rest) {
                for c in 0..4 { sum[c] += v[c] * k; }
            }
            *pixel = sum;
        }
    }
    // The reduced rows are short. Accumulate in double precision here
    // to avoid shifting dark P3 colours across the final byte boundary.
    sums.resize(out, [0.0; 4]);
    for ((first, taps), line) in band.rows.iter().zip(band.output.chunks_exact_mut(out * 4)) {
        sums.fill([0.0; 4]);
        let offset = (*first - band.rows[0].0) * out;
        for (row, &k) in scaled[offset..].chunks_exact(out).zip(taps) {
            for (v, sum) in row.iter().zip(sums.iter_mut()) {
                for c in 0..4 { sum[c] += f64::from(v[c]) * f64::from(k); }
            }
        }
        for (v, p) in sums.iter().zip(line.chunks_exact_mut(4)) {
            p.copy_from_slice(&to_bgra([v[0] as f32, v[1] as f32, v[2] as f32, 1.0], p3));
        }
    }
}

// Other panes can use the ordinary path without waiting for this preview.
static BUSY: AtomicBool = AtomicBool::new(false);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) { BUSY.store(false, Ordering::Release); }
}

pub(super) fn resize(src: &IWICBitmapSource, size: (u32, u32), p3: bool, file: Option<std::fs::File>) -> Option<Bgra> {
    let format = unsafe { src.GetPixelFormat().ok()? };
    if format == GUID_WICPixelFormat24bppBGR {
        fit::<3>(src, size, p3, None)
    } else if format == GUID_WICPixelFormat48bppRGB {
        fit::<6>(src, size, p3, file)
    } else {
        None
    }
}

fn fit<const BYTES: usize>(src: &IWICBitmapSource, (tw, th): (u32, u32), p3: bool, file: Option<std::fs::File>) -> Option<Bgra> {
    let (mut w, mut h) = (0, 0);
    unsafe { src.GetSize(&mut w, &mut h).ok()?; }
    // Bound strip overlap even on panoramas and tiny thumbnails.
    if tw == 0 || th == 0 || tw > w || th > h || w > 32 * tw || h > 32 * th { return None; }
    let cores = std::thread::available_parallelism().ok()?.get();
    if cores < 4 || BUSY.swap(true, Ordering::Acquire) { return None; }
    let _permit = Permit;
    let rgb8: [f32; 256];
    let linear: &[f32] = if BYTES == 3 {
        rgb8 = std::array::from_fn(|i| profile_linear(i as f64 / 255., p3));
        &rgb8
    } else {
        rgb16_table(p3)
    };
    let mut raw = file.and_then(|mut f| {
        let start = strip(&mut f, w, h)?;
        f.seek(SeekFrom::Start(start)).ok()?;
        Some(f)
    });
    let (width, height, out, rows) = (w as usize, h as usize, tw as usize, th as usize);
    let x = weights(width, out);
    let y = weights(height, rows);
    let stride = width * BYTES;
    // Amortise WIC calls on large photos. Keep wide strips near 8 MiB
    // before the cubic overlap and retain the old bound on narrow images.
    let lines = ((8 << 20) / stride).clamp(128, 256);
    let band = (lines * rows / height).clamp(1, 64);
    let mut data = vec![0u8; out * rows * 4];
    std::thread::scope(|scope| {
        let mut senders = Vec::new();
        // Without WIC unpacking the strip, filtering becomes the bottleneck.
        let workers = if raw.is_some() && cores >= 12 && width * height >= 24_000_000 {
            5
        } else if (out >= 1024 || width * height >= 24_000_000) && cores >= 8 {
            3
        } else {
            2
        };
        // Workers return the source buffer after filtering. Never wait for a
        // buffer here: the first strip and the last partial strip differ in size.
        let (recycle, free) = std::sync::mpsc::sync_channel::<Vec<u8>>(workers);
        for _ in 0..workers {
            let recycle = recycle.clone();
            let (tx, rx) = std::sync::mpsc::sync_channel::<Band<'_>>(0);
            let columns = &x;
            let lut = linear;
            std::thread::Builder::new().spawn_scoped(scope, move || {
                let mut scratch = Scratch::default();
                for mut task in rx {
                    filter::<BYTES>(&mut scratch, &mut task, width, columns, lut, p3);
                    let _ = recycle.try_send(task.pixels);
                }
            }).ok()?;
            senders.push(tx);
        }
        let mut last = 0;
        let mut overlap = Vec::new();
        for (i, output) in data.chunks_mut(out * 4 * band).enumerate() {
            let start = i * band;
            let end = (start + band).min(rows);
            let lo = y[start].0;
            let hi = y[end - 1].0 + y[end - 1].1.len();
            let mut pixels = free.try_recv().unwrap_or_default();
            let offset = overlap.len();
            pixels.resize((hi - lo) * stride, 0);
            pixels[..offset].copy_from_slice(&overlap);
            overlap.clear();
            if hi > last {
                if let Some(f) = &mut raw {
                    f.read_exact(&mut pixels[offset..]).ok()?;
                } else {
                    let rect = WICRect { X: 0, Y: last as i32, Width: w as i32, Height: (hi - last) as i32 };
                    unsafe { src.CopyPixels(&rect, stride as u32, &mut pixels[offset..]).ok()?; }
                }
            }
            // Reuse the rows needed by both bands, so the decoder never seeks backwards.
            if end < rows { overlap.extend_from_slice(&pixels[(y[end].0 - lo) * stride..]); }
            last = hi;
            senders[i % workers].send(Band { pixels, rows: &y[start..end], output }).ok()?;
        }
        Some(())
    })?;
    Some(Bgra { width: tw, height: th, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_strip_requires_complete_unsigned_chunky_rgb16() {
        let mut data = b"II*\0\x08\0\0\0\x0a\0".to_vec();
        for (tag, kind, count, value) in [
            (256u16, 4u16, 1u32, 2u32), (257, 4, 1, 1), (258, 3, 3, 134),
            (259, 3, 1, 1), (262, 3, 1, 2), (273, 4, 1, 140), (277, 3, 1, 3),
            (278, 4, 1, 1), (279, 4, 1, 12), (284, 3, 1, 1),
        ] {
            data.extend(tag.to_le_bytes());
            data.extend(kind.to_le_bytes());
            data.extend(count.to_le_bytes());
            data.extend(value.to_le_bytes());
        }
        data.extend([0, 0, 0, 0, 16, 0, 16, 0, 16, 0]);
        data.resize(152, 0);
        let check = |v: &[u8]| strip(&mut std::io::Cursor::new(v), 2, 1);
        assert_eq!(check(&data), Some(140));
        for len in 0..data.len() { assert_eq!(check(&data[..len]), None); }
        for (at, byte) in [(0, 77), (18, 3), (54, 5), (74, 2), (90, 4), (126, 2), (136, 8)] {
            let mut bad = data.clone();
            bad[at] = byte;
            assert_eq!(check(&bad), None);
        }
    }

    #[test]
    fn area_fit_covers_fractional_edges_without_ringing() {
        let k = weights(5, 2);
        assert_eq!((k[0].0, k[1].0), (0, 2));
        assert_eq!(k[0].1, k[1].1.iter().copied().rev().collect::<Vec<_>>());
        assert!((k[0].1[2] - 0.2).abs() < 1e-7);
        for (i, (start, taps)) in weights(1962, 654).iter().enumerate() {
            assert_eq!(*start, i * 3);
            assert_eq!(taps.len(), 3);
            assert!(taps.iter().all(|v| (*v - 1.0 / 3.0).abs() < 1e-7));
        }
    }

    #[test]
    fn wide_kernels_preserve_unit_gain_after_rounding() {
        for (_, taps) in weights(8256, 384) {
            let gain: f64 = taps.iter().copied().map(f64::from).sum();
            assert!((gain - 1.0).abs() < 2e-8);
        }
    }

    #[test]
    fn cubic_weights_cover_the_edges_without_changing_flat_colours() {
        for (input, output) in [(1, 1), (2051, 375), (8192, 384), (16384, 512)] {
            let kernels = weights(input, output);
            assert_eq!(kernels[0].0, 0);
            let (start, last) = kernels.last().unwrap();
            assert_eq!(start + last.len(), input);
            for (start, taps) in kernels {
                assert!(start + taps.len() <= input);
                assert!((taps.iter().sum::<f32>() - 1.0).abs() < 0.00001);
            }
        }
    }

    #[test]
    fn uneven_bands_do_not_reuse_previous_colours() {
        let mut scratch = Scratch::default();
        let columns = weights(32, 4);
        let linear = std::array::from_fn::<_, 256, _>(|i| inverse(i as f64 / 255.0));
        for (height, value) in [(17, 255u8), (3, 0), (16, 128), (19, 32)] {
            let mut output = [0; 16];
            let mut band = Band {
                pixels: vec![value; 32 * 3 * height],
                rows: &weights(height, 1),
                output: &mut output,
            };
            filter::<3>(&mut scratch, &mut band, 32, &columns, &linear, true);
            assert_eq!(output, [value, value, value, 255].repeat(4).as_slice());
        }
    }

    #[test]
    fn alternating_stripes_are_averaged_in_linear_light() {
        let pixels = [0, 0, 0, 255, 255, 255].repeat(512);
        let mut output = vec![0; 128 * 4];
        let mut linear = [0.0; 256];
        linear[255] = 1.0;
        let mut band = Band { pixels, rows: &weights(1, 1), output: &mut output };
        filter::<3>(&mut Scratch::default(), &mut band, 1024, &weights(1024, 128), &linear, false);
        for p in output.chunks_exact(4).skip(2).take(124) {
            assert_eq!(p, [188, 188, 188, 255]);
        }
    }

    #[test]
    fn display_p3_shadow_tint_survives_switching_profiles() {
        for p3 in [true, false, true] {
            let table = rgb16_table(p3);
            let [r, g, b] = [13343usize, 13243, 13408].map(|i| table[i]);
            let expected = if p3 { [52, 51, 52, 255] } else { [52, 52, 52, 255] };
            assert_eq!(to_bgra([r, g, b, 1.], p3), expected);
        }
    }

    #[test]
    fn p3_bgr8_and_rgb16_agree_across_channels() {
        let lut8: [f32; 256] = std::array::from_fn(|i| profile_linear(i as f64 / 255.0, true));
        let lut16 = rgb16_table(true);
        let mut a = [0; 4];
        let mut b = [0; 4];
        for [r, g, blue] in [[205u8, 54, 25], [36, 188, 32], [46, 32, 218], [128; 3]] {
            let rows = weights(1, 1);
            let mut small = Band { pixels: [blue, g, r].repeat(8), rows: &rows, output: &mut a };
            let mut large = Band { pixels: [r, r, g, g, blue, blue].repeat(8), rows: &rows, output: &mut b };
            let columns = weights(8, 1);
            filter::<3>(&mut Scratch::default(), &mut small, 8, &columns, &lut8, true);
            filter::<6>(&mut Scratch::default(), &mut large, 8, &columns, lut16, true);
            assert_eq!(a, b);
            assert_eq!(a, to_bgra([lut8[r as usize], lut8[g as usize], lut8[blue as usize], 1.0], true));
        }
    }

    #[test]
    fn rgb16_keeps_low_bytes_and_filters_before_gamut_clipping() {
        let lut: Vec<_> = (0..=65535).map(|i| inverse(i as f64 / 65535.0)).collect();
        let mut output = [0; 4];
        let rows = weights(1, 1);
        let pixels = vec![255, 255, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255];
        filter::<6>(&mut Scratch::default(), &mut Band { pixels, rows: &rows, output: &mut output }, 2, &weights(2, 1), &lut, true);
        assert_eq!(output, [188, 188, 188, 255]);
        let pixels = [255, 0, 255, 0, 255, 0].repeat(2);
        filter::<6>(&mut Scratch::default(), &mut Band { pixels, rows: &rows, output: &mut output }, 2, &weights(2, 1), &lut, true);
        assert_eq!(output, [1, 1, 1, 255]);
    }
}
