use std::io::Read;

// Some DNG writers put a large preview before the EXIF directory. Windows
// rounds fractional shutters, so retain the original TIFF offsets when the
// directory is just beyond the prefix. Never follow an arbitrary offset.
fn extra(head: &[u8]) -> Option<usize> {
    if !head.starts_with(b"II*\0") { return None; }
    let root = u32::from_le_bytes(head.get(4..8)?.try_into().ok()?) as usize;
    let dir = head.get(root..)?;
    let count = u16::from_le_bytes(dir.get(..2)?.try_into().ok()?) as usize;
    let entry = dir.get(2..2 + count * 12)?.chunks_exact(12)
        .find(|e| e[..8] == [105, 135, 4, 0, 1, 0, 0, 0])?;
    let offset = u32::from_le_bytes(entry[8..].try_into().ok()?) as usize;
    if offset < head.len() || offset >= 512 << 10 { return None; }
    Some((offset + 4096).min(512 << 10) - head.len())
}

pub(crate) fn extend(head: &mut Vec<u8>, file: &mut impl Read) -> std::io::Result<()> {
    if let Some(bytes) = extra(head) {
        file.take(bytes as u64).read_to_end(head)?;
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
            assert_eq!(super::extra(&head), expected);
        }
        assert_eq!(super::extra(&head[..21]), None);
    }
}
