//! Whether a strip of an OpenEXR file asks for more memory than it can fill.
//!
//! WHY: the `exr` crate asks for the memory of a strip by the numbers in the file as they stand there: the width in the header, and in
//! DWAA and DWAB the sizes of its parts, which every strip begins with. In a damaged file they can be terabytes. That is no error that
//! could be caught: the program ends.

use std::io::Cursor;

use anyhow::{Context, ensure};
use exr::block::chunk::TileCoordinates;
use exr::math::Vec2;
use exr::meta::header::Header;
use exr::meta::{BlockDescription, MetaData};
use exr::prelude::Compression;

/// No strip takes that much, all its channels together: 256 lines of 8K with 160 channels are 0.6 GB. Below it the free memory decides.
const LIMIT: usize = 4 << 30;

/// An error when a strip of the picture the `image` crate shows does (the first part with red, green and blue), or when there is not
/// enough memory for it. Whatever else may be wrong with the file is left for the reader to say.
pub(super) fn check(file: &[u8]) -> anyhow::Result<()> {
    let mut start = Cursor::new(file);
    let Ok(meta) = MetaData::read_from_buffered(&mut start, false) else { return Ok(()) };
    let shown = meta.headers.iter().position(|h| !h.deep && ["R", "G", "B"].iter().all(|name| h.channels.list.iter().any(|c| c.name.eq(*name))));
    let Some(table) = shown.and_then(|part| table(&meta, part, file.get(start.position() as usize..)?)) else { return Ok(()) };
    let mut most = 0;
    for at in table {
        if let Some((part, size, packed)) = usize::try_from(u64::from_le_bytes(*at)).ok().and_then(|at| strip(&meta, file.get(at..)?)) {
            most = most.max(unpacked(part, size, packed).context("a strip with impossible sizes")?);
        }
    }
    // (the crate holds a strip twice while it unpacks it. Only asked for, never written to: that takes no time)
    let mut room = Vec::<u8>::new();
    let enough = room.try_reserve_exact(most * 2).is_ok();
    // (memory that nobody looks at is not even asked for in an optimized build, and there would always be enough)
    std::hint::black_box(&room);
    ensure!(enough, "not enough memory for a strip");
    Ok(())
}

/// The bytes a strip (or tile) of `size` pixels has to be unpacked to: none when it lies in the file as it is. `None` when there cannot
/// be such a strip, or the sizes it begins with are not possible for so many pixels.
pub(super) fn unpacked(part: &Header, size: (usize, usize), packed: &[u8]) -> Option<usize> {
    let whole = size.0.checked_mul(size.1)?.checked_mul(part.channels.bytes_per_pixel).filter(|n| *n <= LIMIT)?;
    if packed.len() == whole {
        return Some(0);
    }
    // (a strip shorter than its sizes is an error for the crate)
    let Some(head) = packed.first_chunk::<88>().filter(|_| matches!(part.compression, Compression::DWAA(_) | Compression::DWAB(_))) else { return Some(whole) };
    let number = |i: usize| u64::from_le_bytes(head.as_chunks::<8>().0[i]);
    let blocks = size.0.div_ceil(8) * size.1.div_ceil(8) * part.channels.list.len();
    // what is kept as it is; alphas as tokens, and unpacked; of the cosines one number for every 8x8 pixels of a channel, and the others
    [(1, whole), (6, whole * 2), (7, whole), (9, blocks), (8, blocks * 64)].iter().all(|&(i, most)| number(i) <= most as u64).then_some(whole)
}

/// Where the strips of a part's full-size picture begin. `rest`: the file behind the header.
fn table<'a>(meta: &MetaData, part: usize, rest: &'a [u8]) -> Option<&'a [[u8; 8]]> {
    let before = meta.headers[..part].iter().try_fold(0usize, |n, h| n.checked_add(h.chunk_count))?;
    let h = &meta.headers[part];
    // (the smaller copies of a tiled picture come after its full size, and are not read)
    let count = match h.blocks {
        BlockDescription::ScanLines => h.chunk_count,
        BlockDescription::Tiles(t) => h.layer_size.0.div_ceil(t.tile_size.0.max(1)).checked_mul(h.layer_size.1.div_ceil(t.tile_size.1.max(1)))?,
    };
    rest.as_chunks().0.get(before..before.checked_add(count)?)
}

/// The part a strip belongs to, its size in pixels and its packed bytes. `None`: the crate does not unpack it either.
fn strip<'a>(meta: &'a MetaData, mut from: &'a [u8]) -> Option<(&'a Header, (usize, usize), &'a [u8])> {
    let mut number = || {
        let (n, rest) = from.split_first_chunk::<4>()?;
        from = rest;
        Some(i32::from_le_bytes(*n))
    };
    let part = if meta.requirements.is_multilayer() { number()? } else { 0 };
    let part = meta.headers.get(usize::try_from(part).ok()?).filter(|h| !h.deep)?;
    let place = match part.blocks {
        BlockDescription::ScanLines => part.get_scan_line_block_tile_coordinates(number()?).ok()?,
        BlockDescription::Tiles(_) => {
            let mut pair = || Some(Vec2(usize::try_from(number()?).ok()?, usize::try_from(number()?).ok()?));
            let (tile_index, level_index) = (pair()?, pair()?);
            // (the size of a copy made smaller more often than a number has bits is a panic in the crate)
            if level_index.0.max(level_index.1) > 31 {
                return None;
            }
            TileCoordinates { tile_index, level_index }
        }
    };
    let packed = usize::try_from(number()?).ok()?;
    let size = part.get_absolute_block_pixel_coordinates(place).ok()?.size;
    Some((part, (size.0, size.1), from.get(..packed)?))
}

#[cfg(test)]
mod tests {
    use exr::prelude::*;

    use super::{BlockDescription, Header, MetaData, check, strip, table, unpacked};
    use crate::look::decode::own_picture_thumbnail;

    /// `parts` pictures in one file, with the three ways a channel is kept in DWA: cosines (the colours), tokens (the alpha) and as it
    /// is (the depth).
    fn file(size: (usize, usize), compression: Compression, blocks: Blocks, parts: usize) -> Vec<u8> {
        let wave = |i: usize| (0..size.0 * size.1).map(move |at| ((at % size.0) as f32 / 9. + i as f32).sin().abs() * (at / size.0 + 1) as f32 / size.1 as f32);
        let half = |i| FlatSamples::F16(wave(i).map(f16::from_f32).collect());
        let part = |n: usize| {
            let channels = [("A", half(0)), ("B", half(1)), ("G", half(2)), ("R", half(3)), ("Z", FlatSamples::F32(wave(4).collect()))];
            let channels = channels.into_iter().map(|(name, samples)| AnyChannel::new(name, samples)).collect();
            Layer::new(size, LayerAttributes::named(n.to_string().as_str()), Encoding { compression, blocks, line_order: LineOrder::Increasing }, AnyChannels::sort(channels))
        };
        let layers: Vec<Layer<AnyChannels<FlatSamples>>> = (0..parts).map(part).collect();
        let mut bytes = std::io::Cursor::new(Vec::new());
        Image::from_layers(ImageAttributes::new(IntegerBounds::from_dimensions(size)), layers).write().to_buffered(&mut bytes).unwrap();
        bytes.into_inner()
    }

    /// Where the strips of the first part lie in `file`: the packed bytes, and whether they begin with sizes.
    fn strips(file: &[u8]) -> Vec<(usize, bool)> {
        let mut start = std::io::Cursor::new(file);
        let meta = MetaData::read_from_buffered(&mut start, false).unwrap();
        let table = table(&meta, 0, &file[start.position() as usize..]).unwrap();
        let find = |at: &[u8; 8]| {
            let (part, size, packed) = strip(&meta, &file[u64::from_le_bytes(*at) as usize..]).unwrap();
            (packed.as_ptr() as usize - file.as_ptr() as usize, packed.len() != size.0 * size.1 * part.channels.bytes_per_pixel)
        };
        table.iter().map(find).collect()
    }

    const TILES: Blocks = Blocks::Tiles(Vec2(32, 16));

    #[test]
    fn a_strip_that_asks_for_terabytes_is_an_error() {
        let path = std::env::temp_dir().join(format!("rf-exr-strips-{}.exr", std::process::id()));
        for (compression, blocks, parts) in [(Compression::DWAA(None), Blocks::ScanLines, 1), (Compression::DWAB(None), Blocks::ScanLines, 2), (Compression::DWAA(None), TILES, 1)] {
            let good = file((70, 50), compression, blocks, parts);
            std::fs::write(&path, &good).unwrap();
            assert!(own_picture_thumbnail(&path, 32).is_some());
            let (last, _) = strips(&good).into_iter().rfind(|s| s.1).unwrap();
            // the unpacked sizes, one after another (before, every one of these files ended the program)
            for size in [1, 6, 7, 8, 9] {
                let mut bad = good.clone();
                bad[last + size * 8..][..8].copy_from_slice(&(1u64 << 44).to_le_bytes());
                std::fs::write(&path, &bad).unwrap();
                assert!(check(&bad).is_err(), "{compression:?} {size}");
                assert!(own_picture_thumbnail(&path, 32).is_none(), "{compression:?} {size}");
            }
        }
        // the header alone: a picture half a billion pixels wide
        let mut bad = file((70, 50), Compression::ZIP16, Blocks::ScanLines, 1);
        let name = b"dataWindow\0box2i\0";
        let window = bad.windows(name.len()).position(|w| w == name).unwrap() + name.len() + 4;
        bad[window + 8..][..4].copy_from_slice(&(1i32 << 29).to_le_bytes());
        std::fs::write(&path, &bad).unwrap();
        assert!(check(&bad).is_err());
        assert!(own_picture_thumbnail(&path, 32).is_none());
        std::fs::remove_file(path).unwrap();
    }

    /// 256 lines of an 8K render with 40 layers in one part: more than half a gigabyte, and nothing is wrong with it.
    #[test]
    fn a_large_strip_with_very_many_channels_is_not_refused() {
        let size = (7680, 4320);
        let channels = (0..40).flat_map(|layer| ["A", "B", "G", "R"].map(|c| ChannelDescription::named(format!("{layer:02}.{c}").as_str(), SampleType::F16)));
        let part = Header::new("render".into(), size, channels.collect()).with_encoding(Compression::DWAB(None), BlockDescription::ScanLines, LineOrder::Increasing);
        let (whole, blocks) = (7680 * 256 * 160 * 2, 960 * 32 * 160);
        // the largest sizes such a strip can begin with, and one more
        let most = [2, whole, 0, 0, 0, 0, whole * 2, whole, blocks * 64, blocks, 1].map(|n| n as u64);
        assert_eq!(unpacked(&part, (7680, 256), most.map(u64::to_le_bytes).as_flattened()), Some(whole));
        for i in [1, 6, 7, 8, 9] {
            let mut more = most;
            more[i] += 1;
            assert_eq!(unpacked(&part, (7680, 256), more.map(u64::to_le_bytes).as_flattened()), None, "{i}");
        }
    }

    #[test]
    fn good_strips_pass_and_so_does_what_the_reader_has_to_judge() {
        for compression in [Compression::DWAA(None), Compression::DWAB(None), Compression::ZIP16] {
            for blocks in [Blocks::ScanLines, TILES] {
                for (size, parts) in [((70, 50), 1), ((70, 50), 2), ((3, 1), 1), ((257, 9), 1)] {
                    let good = file(size, compression, blocks, parts);
                    check(&good).unwrap_or_else(|e| panic!("{compression:?} {blocks:?} {size:?}: {e}"));
                    let places = strips(&good);
                    // (three pixels do not get smaller: that strip begins with them and not with sizes)
                    assert_eq!(places[0].1, size != (3, 1), "{compression:?} {blocks:?} {size:?}");
                    for cut in [0, 9, 400, places[0].0 + 30, good.len() - 1] {
                        check(&good[..cut]).unwrap();
                    }
                }
            }
        }
    }
}
