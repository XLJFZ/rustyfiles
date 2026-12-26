//! Fit opaque sRGB and Display P3 photos in linear light while WIC reads
//! the next rows. Other formats and alpha use the general float path.

use super::{Bgra, IWICBitmapSource, to_bgra};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat48bppRGB, WICRect};

type Kernel = (usize, Vec<f32>);

// Sample at pixel centres and widen the cubic kernel when reducing.
fn weights(input: usize, output: usize) -> Vec<Kernel> {
    let ratio = input as f64 / output as f64;
    (0..output).map(|i| {
        let mid = (i as f64 + 0.5) * ratio - 0.5;
        let first = (mid - 2.0 * ratio).ceil().max(0.0) as usize;
        let end = ((mid + 2.0 * ratio).ceil() as usize).min(input);
        let mut taps: Vec<_> = (first..end).map(|j| {
            let x = (j as f64 - mid).abs() / ratio;
            (if x < 1.0 { 1.0 + x * x * (1.5 * x - 2.5) } else { 0.5 * (2.0 - x).powi(2) * (1.0 - x) }) as f32
        }).collect();
        let sum: f32 = taps.iter().sum();
        for x in &mut taps { *x /= sum; }
        (first, taps)
    }).collect()
}

struct Band<'a> {
    pixels: Vec<u8>,
    rows: &'a [Kernel],
    output: &'a mut [u8],
}

fn inverse(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn filter<const BYTES: usize>(band: &mut Band<'_>, width: usize, columns: &[Kernel], linear: &[f32], p3: bool) {
    let stride = width * BYTES;
    let out = columns.len();
    // A fourth lane lets the compiler vectorise the multiply-adds.
    let mut row = vec![[0.0f32; 4]; width];
    let mut scaled = vec![[0.0f32; 4]; out * (band.pixels.len() / stride)];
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
            let mut sum = [0.0f32; 4];
            for (v, &k) in row[*first..].iter().zip(taps) {
                for c in 0..4 { sum[c] += v[c] * k; }
            }
            *pixel = sum;
        }
    }
    let mut sums = vec![[0.0f32; 4]; out];
    for ((first, taps), line) in band.rows.iter().zip(band.output.chunks_exact_mut(out * 4)) {
        sums.fill([0.0; 4]);
        let offset = (*first - band.rows[0].0) * out;
        for (row, &k) in scaled[offset..].chunks_exact(out).zip(taps) {
            for (v, sum) in row.iter().zip(&mut sums) {
                for c in 0..4 { sum[c] += v[c] * k; }
            }
        }
        for (v, p) in sums.iter().zip(line.chunks_exact_mut(4)) {
            p.copy_from_slice(&to_bgra([v[0], v[1], v[2], 1.0], p3));
        }
    }
}

// Other panes can use the ordinary path without waiting for this preview.
static BUSY: AtomicBool = AtomicBool::new(false);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) { BUSY.store(false, Ordering::Release); }
}

pub(super) fn resize(src: &IWICBitmapSource, size: (u32, u32), p3: bool) -> Option<Bgra> {
    let format = unsafe { src.GetPixelFormat().ok()? };
    if format == GUID_WICPixelFormat24bppBGR {
        fit::<3>(src, size, p3)
    } else if format == GUID_WICPixelFormat48bppRGB {
        fit::<6>(src, size, p3)
    } else {
        None
    }
}

fn fit<const BYTES: usize>(src: &IWICBitmapSource, (tw, th): (u32, u32), p3: bool) -> Option<Bgra> {
    let (mut w, mut h) = (0, 0);
    unsafe { src.GetSize(&mut w, &mut h).ok()?; }
    // Bound strip overlap even on panoramas and tiny thumbnails.
    if tw == 0 || th == 0 || tw > w || th > h || w > 32 * tw || h > 32 * th { return None; }
    let cores = std::thread::available_parallelism().ok()?.get();
    if cores < 4 || BUSY.swap(true, Ordering::Acquire) { return None; }
    let _permit = Permit;
    // Both profiles use the sRGB transfer curve. Preserve all 16 bits until filtering.
    static RGB16: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let rgb8: [f32; 256] = std::array::from_fn(|i| inverse(i as f32 / 255.0));
    let linear: &[f32] = if BYTES == 3 {
        &rgb8
    } else {
        RGB16.get_or_init(|| (0..=65535).map(|i| inverse(i as f32 / 65535.0)).collect())
    };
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
        let workers = if (out >= 1024 || width * height >= 24_000_000) && cores >= 8 { 3 } else { 2 };
        // Workers return the source buffer after filtering. Never wait for a
        // buffer here: the first strip and the last partial strip differ in size.
        let (recycle, free) = std::sync::mpsc::sync_channel::<Vec<u8>>(workers);
        for _ in 0..workers {
            let recycle = recycle.clone();
            let (tx, rx) = std::sync::mpsc::sync_channel::<Band<'_>>(0);
            let columns = &x;
            let lut = linear;
            std::thread::Builder::new().spawn_scoped(scope, move || {
                for mut task in rx {
                    filter::<BYTES>(&mut task, width, columns, lut, p3);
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
                let rect = WICRect { X: 0, Y: last as i32, Width: w as i32, Height: (hi - last) as i32 };
                unsafe { src.CopyPixels(&rect, stride as u32, &mut pixels[offset..]).ok()?; }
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
    fn alternating_stripes_are_averaged_in_linear_light() {
        let pixels = [0, 0, 0, 255, 255, 255].repeat(512);
        let mut output = vec![0; 128 * 4];
        let mut linear = [0.0; 256];
        linear[255] = 1.0;
        let mut band = Band { pixels, rows: &weights(1, 1), output: &mut output };
        filter::<3>(&mut band, 1024, &weights(1024, 128), &linear, false);
        for p in output.chunks_exact(4).skip(2).take(124) {
            assert_eq!(p, [188, 188, 188, 255]);
        }
    }

    #[test]
    fn p3_bgr8_and_rgb16_agree_across_channels() {
        let lut8: [f32; 256] = std::array::from_fn(|i| inverse(i as f32 / 255.0));
        let lut16: Vec<_> = (0..=65535).map(|i| inverse(i as f32 / 65535.0)).collect();
        let mut a = [0; 4];
        let mut b = [0; 4];
        for [r, g, blue] in [[205u8, 54, 25], [36, 188, 32], [46, 32, 218], [128; 3]] {
            let rows = weights(1, 1);
            let mut small = Band { pixels: [blue, g, r].repeat(8), rows: &rows, output: &mut a };
            let mut large = Band { pixels: [r, r, g, g, blue, blue].repeat(8), rows: &rows, output: &mut b };
            let columns = weights(8, 1);
            filter::<3>(&mut small, 8, &columns, &lut8, true);
            filter::<6>(&mut large, 8, &columns, &lut16, true);
            assert_eq!(a, b);
            assert_eq!(a, to_bgra([lut8[r as usize], lut8[g as usize], lut8[blue as usize], 1.0], true));
        }
    }

    #[test]
    fn rgb16_keeps_low_bytes_and_filters_before_gamut_clipping() {
        let lut: Vec<_> = (0..=65535).map(|i| inverse(i as f32 / 65535.0)).collect();
        let mut output = [0; 4];
        let rows = weights(1, 1);
        let pixels = vec![255, 255, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255];
        filter::<6>(&mut Band { pixels, rows: &rows, output: &mut output }, 2, &weights(2, 1), &lut, true);
        assert_eq!(output, [188, 188, 188, 255]);
        let pixels = [255, 0, 255, 0, 255, 0].repeat(2);
        filter::<6>(&mut Band { pixels, rows: &rows, output: &mut output }, 2, &weights(2, 1), &lut, true);
        assert_eq!(output, [1, 1, 1, 255]);
    }
}
