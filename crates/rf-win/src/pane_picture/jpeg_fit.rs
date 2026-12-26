//! Resize opaque sRGB JPEGs while WIC reads the following scanlines.
//! Only owned bytes cross threads. A colour transform or transparency still
//! needs the general float path in the parent module.

use super::{Bgra, IWICBitmapSource, encoded};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Graphics::Imaging::{GUID_WICPixelFormat24bppBGR, WICRect};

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

fn filter(band: Band<'_>, width: usize, columns: &[Kernel], linear: &[f32; 256]) {
    let stride = width * 3;
    let out = columns.len();
    // A fourth lane lets the compiler vectorise the multiply-adds.
    let mut row = vec![[0.0f32; 4]; width];
    let mut scaled = vec![[0.0f32; 4]; out * (band.pixels.len() / stride)];
    for (line, dst) in band.pixels.chunks_exact(stride).zip(scaled.chunks_exact_mut(out)) {
        for (q, p) in row.iter_mut().zip(line.chunks_exact(3)) {
            *q = [linear[p[0] as usize], linear[p[1] as usize], linear[p[2] as usize], 0.0];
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
            p.copy_from_slice(&[encoded(v[0]), encoded(v[1]), encoded(v[2]), 255]);
        }
    }
}

// Other panes can use the ordinary path without waiting for this preview.
static BUSY: AtomicBool = AtomicBool::new(false);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) { BUSY.store(false, Ordering::Release); }
}

pub(super) fn resize(src: &IWICBitmapSource, (tw, th): (u32, u32)) -> Option<Bgra> {
    let (mut w, mut h) = (0, 0);
    unsafe {
        src.GetSize(&mut w, &mut h).ok()?;
        if src.GetPixelFormat().ok()? != GUID_WICPixelFormat24bppBGR { return None; }
    }
    // Bound strip overlap even on panoramas and tiny thumbnails.
    if tw == 0 || th == 0 || tw > w || th > h || w > 32 * tw || h > 32 * th { return None; }
    let cores = std::thread::available_parallelism().ok()?.get();
    if cores < 4 || BUSY.swap(true, Ordering::Acquire) { return None; }
    let _permit = Permit;
    let linear: [f32; 256] = std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let (width, height, out, rows) = (w as usize, h as usize, tw as usize, th as usize);
    let x = weights(width, out);
    let y = weights(height, rows);
    let stride = width * 3;
    let band = (128 * rows / height).clamp(1, 64);
    let mut data = vec![0u8; out * rows * 4];
    std::thread::scope(|scope| {
        let mut senders = Vec::new();
        let workers = if out >= 1024 && cores >= 8 { 3 } else { 2 };
        for _ in 0..workers {
            let (tx, rx) = std::sync::mpsc::sync_channel::<Band<'_>>(0);
            let columns = &x;
            let lut = &linear;
            std::thread::Builder::new().spawn_scoped(scope, move || {
                for task in rx { filter(task, width, columns, lut); }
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
            let mut pixels = std::mem::take(&mut overlap);
            let offset = pixels.len();
            pixels.resize((hi - lo) * stride, 0);
            if hi > last {
                let rect = WICRect { X: 0, Y: last as i32, Width: w as i32, Height: (hi - last) as i32 };
                unsafe { src.CopyPixels(&rect, w * 3, &mut pixels[offset..]).ok()?; }
            }
            // Reuse the rows needed by both bands, so the JPEG decoder never seeks backwards.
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
        let band = Band { pixels, rows: &weights(1, 1), output: &mut output };
        filter(band, 1024, &weights(1024, 128), &linear);
        for p in output.chunks_exact(4).skip(2).take(124) {
            assert_eq!(p, [188, 188, 188, 255]);
        }
    }
}
