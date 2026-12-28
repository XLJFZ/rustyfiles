//! Windows can read the dimensions of a tiled AVIF and still fail at CopyPixels. Select each tile
//! as the primary item in a private copy and let the same WIC codec scale it into the preview.

use super::*;
use anyhow::ensure;
use std::io::Read;
use windows::Win32::Graphics::Imaging::WICRect;

fn payload<'a>(mut boxes: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    while !boxes.is_empty() {
        let size = u32::from_be_bytes(boxes.get(..4)?.try_into().ok()?) as usize;
        let body = boxes.get(8..size)?;
        if &boxes[4..8] == kind {
            return Some(body);
        }
        boxes = &boxes[size..];
    }
    None
}

// Only the simple grid layout: 16-bit item IDs, one absolute extent per item, no auxiliary alpha.
// The grid descriptor gives the row and column count. The dimg references are in display order.
fn grid(bytes: &[u8], dimensions: (u32, u32)) -> Option<(usize, usize, Vec<[u8; 2]>)> {
    let meta = payload(bytes, b"meta")?.get(4..)?;
    let pitm = payload(meta, b"pitm")?;
    let [0, 0, 0, 0, hi, lo] = *pitm else { return None };
    let primary = [hi, lo];
    let refs = payload(meta, b"iref")?.strip_prefix(&[0; 4])?;
    if payload(refs, b"auxl").is_some() {
        return None;
    }
    let tiles = payload(refs, b"dimg")?.strip_prefix(&primary)?;
    let count = u16::from_be_bytes(tiles.get(..2)?.try_into().ok()?) as usize;
    if !(2..=64).contains(&count) || tiles.len() != 2 + count * 2 {
        return None;
    }
    let locations = payload(meta, b"iloc")?.strip_prefix(&[0, 0, 0, 0, 0x44, 0])?;
    let items = u16::from_be_bytes(locations.get(..2)?.try_into().ok()?) as usize;
    if locations.len() != 2 + items * 14 {
        return None;
    }
    let mut entries = locations[2..].chunks_exact(14);
    if !entries.clone().all(|e| e[2..6] == [0, 0, 0, 1]) {
        return None;
    }
    let entry = entries.find(|e| e[..2] == primary)?;
    if entry[10..] != [0, 0, 0, 8] {
        return None;
    }
    let offset = u32::from_be_bytes(entry[6..10].try_into().ok()?) as usize;
    let [0, 0, rows, cols, a, b, c, d] = *bytes.get(offset..)?.get(..8)? else { return None };
    let cols = cols as usize + 1;
    if (rows as usize + 1) * cols != count || dimensions != (u16::from_be_bytes([a, b]) as u32, u16::from_be_bytes([c, d]) as u32) {
        return None;
    }
    let ids = tiles[2..].chunks_exact(2).map(|id| [id[0], id[1]]).collect();
    let primary_offset = pitm.as_ptr() as usize - bytes.as_ptr() as usize + 4;
    Some((primary_offset, cols, ids))
}

pub(super) fn fill(factory: &IWICImagingFactory, path: &Path, full: (u32, u32), size: (u32, u32), data: &mut [u8]) -> anyhow::Result<()> {
    const LIMIT: u64 = 32 << 20;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= LIMIT as usize, "AVIF too large for tile preview");
    let (pos, cols, ids) = grid(&bytes, full).ok_or_else(|| anyhow::anyhow!("unsupported AVIF grid"))?;
    let rows = ids.len() / cols;
    let mut tile_size = None;
    for (i, id) in ids.into_iter().enumerate() {
        bytes[pos..pos + 2].copy_from_slice(&id);
        unsafe {
            // The stream borrows bytes until the decoder and all its sources drop at the end of this iteration.
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(&bytes)?;
            let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            ensure!(w > 0 && h > 0 && w <= 8192 && h <= 8192 && *tile_size.get_or_insert((w, h)) == (w, h), "invalid AVIF tile");
            ensure!(full.0.div_ceil(w) as usize == cols && full.1.div_ceil(h) as usize == rows, "inconsistent AVIF grid");
            // Round shared edges once. The final row and column can contain padding beyond the canvas.
            let edge = |x: u32, src: u32, dst: u32| ((x as u64 * dst as u64 + (src / 2) as u64) / src as u64) as u32;
            let x = (i % cols) as u32 * w;
            let y = (i / cols) as u32 * h;
            let (left, top) = (edge(x, full.0, size.0), edge(y, full.1, size.1));
            let tw = edge(x + w, full.0, size.0) - left;
            let th = edge(y + h, full.1, size.1) - top;
            let width = tw.min(size.0 - left);
            let height = th.min(size.1 - top);
            if width == 0 || height == 0 {
                continue;
            }
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant)?;
            let conv = factory.CreateFormatConverter()?;
            conv.Initialize(&scaler, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let rect = WICRect { X: 0, Y: 0, Width: width as i32, Height: height as i32 };
            let start = (top as usize * size.0 as usize + left as usize) * 4;
            conv.CopyPixels(&rect, size.0 * 4, &mut data[start..])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Four solid 128 x 128 tiles (red, green, blue, yellow), cropped to 240 x 200.
    const SAMPLE: &[u8] = include_bytes!("../../tests/data/grid.avif");

    #[test]
    fn grid_uses_reference_order_and_checks_the_canvas() {
        let mut file = SAMPLE.to_vec();
        let first = file.windows(4).position(|b| b == b"dimg").unwrap() + 8;
        file.swap(first + 1, first + 3);
        let (pos, cols, ids) = grid(&file, (240, 200)).unwrap();
        assert_eq!(&file[pos..pos + 2], &[0, 1]);
        assert_eq!(cols, 2);
        assert_eq!(ids, [[0, 3], [0, 2], [0, 4], [0, 5]]);
        assert!(grid(&file, (241, 200)).is_none());
        let descriptor = file.windows(4).position(|b| b == b"mdat").unwrap() + 4;
        for n in 0..descriptor + 8 {
            assert!(grid(&file[..n], (240, 200)).is_none());
        }
        file[descriptor + 3] = 2;
        assert!(grid(&file, (240, 200)).is_none());
    }

    #[test]
    #[ignore = "requires the optional Windows AVIF codec"]
    fn tiled_avif_is_scaled_and_cropped() {
        let path = std::env::temp_dir().join(format!("rf-grid-{}.avif", std::process::id()));
        std::fs::write(&path, SAMPLE).unwrap();
        ensure_com();
        let factory: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let mut data = vec![0; 120 * 100 * 4];
        let result = fill(&factory, &path, (240, 200), (120, 100), &mut data);
        let decoded = decode_sized(&path, 120);
        let _ = std::fs::remove_file(&path);
        result.unwrap();
        let (preview, original) = decoded.unwrap();
        assert_eq!(original, (240, 200));
        assert_eq!((preview.width, preview.height), (120, 100));
        let pixel = |x: usize, y: usize| {
            let i = (y * 120 + x) * 4;
            (data[i + 2] > 80, data[i + 1] > 80, data[i] > 80)
        };
        assert_eq!(pixel(63, 63), (true, false, false));
        assert_eq!(pixel(64, 63), (false, true, false));
        assert_eq!(pixel(63, 64), (false, false, true));
        assert_eq!(pixel(119, 99), (true, true, false));
    }
}
