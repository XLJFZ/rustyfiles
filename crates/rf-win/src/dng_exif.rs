use std::io::{Read, Seek, SeekFrom};

// Some DNG writers put a large preview before the EXIF directory. Windows
// rounds fractional shutters, so retain the original TIFF offsets when the
// directory is just beyond the prefix. Never follow an arbitrary offset.
fn extra(head: &[u8]) -> Option<(usize, usize)> {
    if !head.starts_with(b"II*\0") { return None; }
    let root = u32::from_le_bytes(head.get(4..8)?.try_into().ok()?) as usize;
    let dir = head.get(root..)?;
    let count = u16::from_le_bytes(dir.get(..2)?.try_into().ok()?) as usize;
    let entry = dir.get(2..2 + count * 12)?.chunks_exact(12)
        .find(|e| e[..8] == [105, 135, 4, 0, 1, 0, 0, 0])?;
    let offset = u32::from_le_bytes(entry[8..].try_into().ok()?) as usize;
    if offset < head.len() || offset >= 512 << 10 { return None; }
    Some((root, offset))
}

// Keep the offsets relative to the TIFF header. If a name or exposure
// value can overlap the skipped bytes, read the gap too.
fn needs_gap(dir: &[u8], root: bool, start: usize, end: usize) -> bool {
    let Some(count) = dir.first_chunk::<2>() else { return true };
    let Some(entries) = dir.get(2..2 + u16::from_le_bytes(*count) as usize * 12) else { return true };
    entries.chunks_exact(12).any(|entry| {
        let tag = u16::from_le_bytes([entry[0], entry[1]]);
        if root && !matches!(tag, 271 | 272) { return false; }
        let size = match u16::from_le_bytes([entry[2], entry[3]]) {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => return true,
        };
        let len = u32::from_le_bytes(entry[4..8].try_into().unwrap()) as u64 * size;
        let at = u32::from_le_bytes(entry[8..].try_into().unwrap()) as usize;
        len > 4 && at < end && at as u64 + len > start as u64
    })
}

pub(crate) fn extend(head: &mut Vec<u8>, file: &mut (impl Read + Seek)) -> std::io::Result<()> {
    let Some((root, offset)) = extra(head) else { return Ok(()) };
    let start = head.len();
    let bytes = (512 * 1024 - offset).min(4096);
    if offset == start || needs_gap(&head[root..], true, start, offset) {
        file.take((offset - start + bytes) as u64).read_to_end(head)?;
        return Ok(());
    }
    file.seek(SeekFrom::Start(offset as u64))?;
    head.resize(offset, 0);
    (&mut *file).take(bytes as u64).read_to_end(head)?;
    if needs_gap(&head[offset..], false, start, offset) {
        file.seek(SeekFrom::Start(start as u64))?;
        file.read_exact(&mut head[start..offset])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_extend_for_a_nearby_exif_directory() {
        let mut head = b"II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0".to_vec();
        head.extend_from_slice(&0u32.to_le_bytes());
        head.resize(256 << 10, 0);
        for (offset, expected) in [(8u32, None), (266938, Some(8890)), (524287, Some(262144)),
            (524288, None), (u32::MAX, None)] {
            head[18..22].copy_from_slice(&offset.to_le_bytes());
            assert_eq!(super::extra(&head).map(|(_, at)| (at + 4096).min(512 << 10) - head.len()), expected);
        }
        assert_eq!(super::extra(&head[..21]), None);
    }

    #[test]
    fn reads_the_gap_only_when_an_exif_value_points_back_into_it() {
        let mut file = b"II*\0\x08\0\0\0\x01\0\x69\x87\x04\0\x01\0\0\0\x40\0\0\0".to_vec();
        file.resize(64, 7);
        file.extend_from_slice(&[1, 0, 154, 130, 5, 0, 1, 0, 0, 0, 82, 0, 0, 0, 0, 0, 0, 0]);
        file.extend_from_slice(&[1, 0, 0, 0, 200, 0, 0, 0]);
        let read = |data: &[u8]| {
            let mut head = data[..32].to_vec();
            super::extend(&mut head, &mut std::io::Cursor::new(data)).unwrap();
            head
        };
        let head = read(&file);
        assert_eq!(head[42], 0);
        assert_eq!(head[64..], file[64..]);
        file[74] = 40;
        assert_eq!(read(&file), file);
    }
}
