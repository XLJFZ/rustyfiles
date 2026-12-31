use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[path = "cr3.rs"]
mod cr3;
#[path = "heif.rs"]
mod heif;
#[path = "tiff.rs"]
mod tiff;

#[derive(Default)]
pub(super) struct Source {
    pub depth: Option<u8>,
    pub dimensions: Option<(u32, u32)>,
    pub float: bool,
}

pub(super) fn read(path: &Path, ext: &str) -> Option<Source> {
    use std::os::windows::fs::MetadataExt;
    if !matches!(ext, "jpg" | "jpeg" | "jfif" | "jpe" | "png" | "apng" | "psd" | "psb" | "jxl" |
        "avif" | "heic" | "heif" | "hif" | "tif" | "tiff" | "dng" | "nef" | "arw" | "cr3" | "webp" | "tga") {
        return None;
    }
    if crate::drives::is_network_path(path) { return None; }
    let info = std::fs::symlink_metadata(path).ok()?;
    if !info.is_file() || crate::propcols::is_online_only(info.file_attributes()) { return None; }
    let mut file = std::fs::File::open(path).ok()?;
    let mut source = Source::default();
    source.depth = match ext {
        "tif" | "tiff" | "dng" | "nef" | "arw" => {
            let mut image = tiff::read(&mut file, ext)?;
            // Sensor storage may include black borders outside the finished photo.
            if matches!(ext, "nef" | "arw") { image.dimensions = None; }
            return Some(image);
        }
        "avif" | "heic" | "heif" | "hif" => heif::depth(&mut file),
        "cr3" => cr3::depth(&mut file),
        "tga" => {
            let mut header = [0; 18];
            file.read_exact(&mut header).ok()?;
            let size = crate::look::decode::tga_size(&header, info.len())?;
            return Some(Source { dimensions: Some(size), ..Source::default() });
        }
        "jxl" => {
            let (size, depth) = crate::look::decode::jxl_header(&mut std::io::BufReader::new(file))?;
            source.dimensions = Some(size);
            source.float = depth.is_some_and(|(_, float)| float);
            depth.map(|(bits, _)| bits)
        }
        "jpg" | "jpeg" | "jfif" | "jpe" => jpeg(&mut std::io::BufReader::new(file)),
        _ => {
            let mut header = [0; 33];
            file.read_exact(&mut header).ok()?;
            return fixed(&header);
        }
    };
    Some(source)
}

fn fixed(b: &[u8; 33]) -> Option<Source> {
    let number = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap());
    let (w, h, bits, float) = if b.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        // Indexed PNG stores palette indices, not colour channel samples.
        match (b[25], b[24]) {
            (0, 1 | 2 | 4) | (0 | 2 | 4 | 6, 8 | 16) => {}
            _ => return None,
        }
        (number(16), number(20), b[24], false)
    } else if b.starts_with(b"8BPS\0") && matches!(b[5], 1 | 2) && b[6..12] == [0; 6]
        && (1..=56).contains(&u16::from_be_bytes([b[12], b[13]]))
        && b[22] == 0 && matches!(b[23], 1 | 8 | 16 | 32) {
        (number(18), number(14), b[23], b[23] == 32)
    } else if b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" && matches!(&b[12..16], b"VP8 " | b"VP8L" | b"VP8X") {
        return Some(Source { depth: Some(8), ..Source::default() });
    } else { return None };
    if w == 0 || h == 0 { return None; }
    Some(Source { dimensions: Some((w, h)), depth: Some(bits), float })
}

// Skip APP segments (which may contain an entirely different JPEG thumbnail).
fn jpeg(file: &mut (impl Read + Seek)) -> Option<u8> {
    let mut word = [0; 2];
    file.read_exact(&mut word).ok()?;
    if word != [0xff, 0xd8] { return None; }
    for _ in 0..128 {
        file.read_exact(&mut word).ok()?;
        if word[0] != 0xff { return None; }
        for _ in 0..32 {
            if word[1] != 0xff { break; }
            file.read_exact(&mut word[1..]).ok()?;
        }
        let marker = word[1];
        if matches!(marker, 0 | 0xff | 0xd0..=0xda) { return None; }
        file.read_exact(&mut word).ok()?;
        let len = u16::from_be_bytes(word).checked_sub(2)?;
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            let mut frame = [0; 6];
            file.read_exact(&mut frame).ok()?;
            if frame[5] == 0 || len != 6 + 3 * u16::from(frame[5]) { return None; }
            let mut components = [0; 765];
            file.read_exact(&mut components[..usize::from(len - 6)]).ok()?;
            return (2..=16).contains(&frame[0]).then_some(frame[0]);
        }
        file.seek(SeekFrom::Current(i64::from(len))).ok()?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tga_dimensions_come_from_the_header_with_or_without_compression() {
        let path = std::env::temp_dir().join(format!("rf-tga-size-{}.tga", std::process::id()));
        let size = |bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            let dimensions = read(&path, "tga").and_then(|s| s.dimensions);
            std::fs::remove_file(&path).unwrap();
            dimensions
        };
        let mut data = vec![0; 18];
        data[2] = 2;
        data[12..16].copy_from_slice(&[2, 0, 1, 0]);
        data[16] = 24;
        data.extend([0, 0, 255, 0, 255, 0]);
        assert_eq!(size(&data), Some((2, 1)));
        assert_eq!(size(&data[..23]), None);

        data.truncate(18);
        data[2] = 10;
        data[12..14].copy_from_slice(&257u16.to_le_bytes());
        data.extend([255, 0, 0, 255, 255, 0, 255, 0, 128, 255, 0, 0]);
        assert_eq!(size(&data), Some((257, 1)));
        assert_eq!(size(&data[..18]), None);
        data[14] = 0;
        assert_eq!(size(&data), None);
    }

    #[test]
    fn jpeg_uses_frame_precision_and_ignores_app_data() {
        let data = [255,216,255,225,0,6,255,192,0,0,255,255,194,0,11,12,0,8,0,8,1,1,17,0];
        assert_eq!(jpeg(&mut std::io::Cursor::new(data)), Some(12));
        for end in 0..data.len() {
            assert_eq!(jpeg(&mut std::io::Cursor::new(&data[..end])), None);
        }
    }

    #[test]
    fn channel_count_does_not_multiply_precision() {
        let mut b = [0; 33];
        b[..16].copy_from_slice(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
        b[19] = 8;
        b[23] = 8;
        b[24] = 16;
        b[25] = 6;
        assert_eq!(fixed(&b).unwrap().depth, Some(16));
        b[25] = 3;
        assert!(fixed(&b).is_none());
        let mut ps = [0; 33];
        ps[..6].copy_from_slice(b"8BPS\0\x02");
        ps[13] = 3;
        ps[17] = 1;
        ps[21] = 2;
        ps[23] = 16;
        assert_eq!(fixed(&ps).unwrap().dimensions, Some((2, 1)));
        assert_eq!(fixed(&ps).unwrap().depth, Some(16));
        ps[5] = 1;
        ps[23] = 32;
        assert!(fixed(&ps).unwrap().float);
    }
}
