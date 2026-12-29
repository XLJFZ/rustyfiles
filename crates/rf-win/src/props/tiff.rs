use std::io::{Read, Seek, SeekFrom};

use super::Source;

// The first directory can describe a thumbnail. A DNG mask can even be the
// same size as the main picture, so neither position nor area identifies it.
pub(super) fn read(file: &mut std::fs::File, ext: &str) -> Option<Source> {
    parse(file, !matches!(ext, "tif" | "tiff"))
}

fn parse(file: &mut (impl Read + Seek), raw: bool) -> Option<Source> {
    let mut header = [0; 8];
    file.rewind().ok()?;
    file.read_exact(&mut header).ok()?;
    let little = match &header[..4] {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |b: &[u8]| {
        let pair = [b[0], b[1]];
        if little { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) }
    };
    let long = |b: &[u8]| {
        let word = [b[0], b[1], b[2], b[3]];
        if little { u32::from_le_bytes(word) } else { u32::from_be_bytes(word) }
    };
    let mut pending = vec![long(&header[4..])];
    let mut seen = Vec::new();
    let mut root_orientation = 1;
    while let Some(offset) = pending.pop() {
        if seen.len() >= 16 { break; }
        if offset < 8 || seen.contains(&offset) { continue; }
        seen.push(offset);
        let mut count = [0; 2];
        file.seek(SeekFrom::Start(offset.into())).ok()?;
        file.read_exact(&mut count).ok()?;
        let n = usize::from(short(&count));
        if n > 512 { return None; }
        let mut dir = vec![0; n * 12 + 4];
        file.read_exact(&mut dir).ok()?;
        let entry = |id: u16| dir.chunks_exact(12).find(|e| short(e) == id);
        let scalar = |id, default| {
            let Some(e) = entry(id) else { return default };
            if long(&e[4..]) != 1 { return None; }
            match short(&e[2..]) {
                3 => Some(u32::from(short(&e[8..]))),
                4 => Some(long(&e[8..])),
                _ => None,
            }
        };
        let orientation = scalar(274, Some(root_orientation))?;
        if seen.len() == 1 { root_orientation = orientation; }
        let main = if raw {
            matches!(scalar(262, None), Some(32803 | 34892)) // CFA or LinearRaw
        } else {
            matches!(scalar(262, None), Some(0..=3 | 5 | 6 | 8..=10 | 32803 | 34892))
        };
        if main && scalar(254, Some(0)) == Some(0) && scalar(255, Some(1)) != Some(2) {
            let (w, h) = (scalar(256, None)?, scalar(257, None)?);
            if w == 0 || h == 0 { return None; }
            let dimensions = Some(if (5..=8).contains(&orientation) { (h, w) } else { (w, h) });
            let mut uniform = |id, default| {
                let Some(e) = entry(id) else { return default };
                let n = long(&e[4..]);
                if short(&e[2..]) != 3 || !(1..=16).contains(&n) || scalar(277, Some(1))? != n {
                    return None;
                }
                let mut buf = [0; 32];
                let bytes = &mut buf[..n as usize * 2];
                if n <= 2 {
                    bytes.copy_from_slice(&e[8..8 + n as usize * 2]);
                } else {
                    file.seek(SeekFrom::Start(long(&e[8..]).into())).ok()?;
                    file.read_exact(bytes).ok()?;
                }
                let value = short(bytes);
                bytes.chunks_exact(2).all(|v| short(v) == value).then_some(value)
            };
            let format = uniform(339, Some(1));
            let depth = match (format, uniform(258, None)) {
                (Some(1 | 2), Some(bits @ 1..=64)) | (Some(3), Some(bits @ (16 | 24 | 32 | 64))) => Some(bits as u8),
                _ => None,
            };
            return Some(Source { dimensions, depth, float: format == Some(3) });
        }
        pending.push(long(&dir[n * 12..]));
        if let Some(e) = entry(330) {
            let count = long(&e[4..]);
            if !matches!(short(&e[2..]), 4 | 13) || !(1..=32).contains(&count) { continue; }
            if count == 1 {
                pending.push(long(&e[8..]));
            } else {
                let mut offsets = vec![0; count as usize * 4];
                file.seek(SeekFrom::Start(long(&e[8..]).into())).ok()?;
                file.read_exact(&mut offsets).ok()?;
                pending.extend(offsets.chunks_exact(4).rev().map(long));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn directory(bytes: &mut Vec<u8>, tags: &[(u16, u16, u32, u32)]) {
        bytes.extend((tags.len() as u16).to_le_bytes());
        for &(id, ty, count, value) in tags {
            bytes.extend(id.to_le_bytes());
            bytes.extend(ty.to_le_bytes());
            bytes.extend(count.to_le_bytes());
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend([0; 4]);
    }

    #[test]
    fn raw_uses_the_full_size_linear_image_and_inherits_orientation() {
        let mut bytes = b"II*\0\x08\0\0\0".to_vec();
        directory(&mut bytes, &[(254, 4, 1, 1), (274, 3, 1, 8), (330, 4, 2, 50)]);
        bytes.extend(58u32.to_le_bytes());
        bytes.extend(112u32.to_le_bytes());
        directory(&mut bytes, &[(254, 4, 1, 4), (256, 4, 1, 8192), (257, 4, 1, 5456), (262, 3, 1, 4)]);
        directory(&mut bytes, &[(256, 4, 1, 8192), (257, 4, 1, 5456), (258, 3, 3, 190),
            (262, 3, 1, 34892), (277, 3, 1, 3), (339, 3, 3, 196)]);
        bytes.extend([16, 0, 16, 0, 16, 0, 3, 0, 3, 0, 3, 0]);
        let source = parse(&mut Cursor::new(&bytes), true).unwrap();
        assert_eq!(source.dimensions, Some((5456, 8192)));
        assert_eq!(source.depth, Some(16));
        assert!(source.float);
        bytes[190] = 8;
        assert!(parse(&mut Cursor::new(&bytes), true).unwrap().depth.is_none());
    }

    #[test]
    fn skips_cycles_and_does_not_treat_grayscale_previews_as_sensor_data() {
        let mut bytes = b"II*\0\x08\0\0\0".to_vec();
        directory(&mut bytes, &[(256, 4, 1, 640), (257, 4, 1, 480), (258, 3, 1, 8),
            (262, 3, 1, 1), (330, 4, 1, 8)]);
        assert_eq!(parse(&mut Cursor::new(&bytes), false).unwrap().depth, Some(8));
        assert!(parse(&mut Cursor::new(&bytes), true).is_none());
        assert!(parse(&mut Cursor::new(&bytes[..24]), false).is_none());
    }
}
