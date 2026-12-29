use std::io::{Read, Seek, SeekFrom};

// Skip media data even if it comes before the metadata. Never decode a frame for this row.
pub(super) fn depth(file: &mut std::fs::File) -> Option<u8> {
    let end = file.metadata().ok()?.len();
    let mut at = 0u64;
    for _ in 0..64 {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut header = [0; 8];
        file.read_exact(&mut header).ok()?;
        let (size, offset) = match u32::from_be_bytes(header[..4].try_into().ok()?) {
            1 => {
                let mut wide = [0; 8];
                file.read_exact(&mut wide).ok()?;
                (u64::from_be_bytes(wide), 16)
            }
            n => (u64::from(n), 8),
        };
        at = at.checked_add(size)?;
        if size < offset || at > end { return None; }
        if &header[4..] == b"meta" {
            if size > 256 << 10 { return None; }
            let mut data = vec![0; (size - offset) as usize];
            file.read_exact(&mut data).ok()?;
            return primary_depth(&data);
        }
    }
    None
}

fn next_box<'a>(data: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
    let (item, rest) = data.split_at_checked(size)?;
    *data = rest;
    Some((item.get(4..8)?, item.get(8..)?))
}

fn child<'a>(mut data: &'a [u8], kind: &[u8]) -> Option<&'a [u8]> {
    while let Some((name, payload)) = next_box(&mut data) {
        if name == kind { return Some(payload); }
    }
    None
}

fn id(data: &mut &[u8], version: u8) -> Option<u32> {
    let (bytes, rest) = data.split_at_checked(match version { 0 => 2, 1 => 4, _ => return None })?;
    *data = rest;
    Some(bytes.iter().fold(0, |n, b| (n << 8) | u32::from(*b)))
}

// A thumbnail or alpha plane can have its own pixi. Follow the primary item's
// one-based indices and only report a single depth when the channels agree.
fn primary_depth(meta: &[u8]) -> Option<u8> {
    let meta = meta.strip_prefix(&[0; 4])?;
    let pitm = child(meta, b"pitm")?;
    let primary = id(&mut pitm.get(4..)?, pitm[0])?;
    let iprp = child(meta, b"iprp")?;
    let mut props = child(iprp, b"ipco")?;
    let ipma = child(iprp, b"ipma")?;
    let mut entries = ipma.get(8..)?;
    if ipma[1..3] != [0, 0] || ipma[3] > 1 { return None; }
    let width = 1 + usize::from(ipma[3]);
    for _ in 0..u32::from_be_bytes(ipma[4..8].try_into().ok()?) {
        let item = id(&mut entries, ipma[0])?;
        let (&count, rest) = entries.split_first()?;
        let (indices, tail) = rest.split_at_checked(usize::from(count) * width)?;
        entries = tail;
        if item != primary { continue; }
        let mut linked: Vec<_> = indices.chunks_exact(width).map(|n| match n {
            [v] => u16::from(v & 127),
            [hi, lo] => u16::from_be_bytes([hi & 127, *lo]),
            _ => 0,
        }).collect();
        linked.sort_unstable();
        let mut depth = None;
        for index in 1..=*linked.last()? {
            let (kind, value) = next_box(&mut props)?;
            if kind != b"pixi" || linked.binary_search(&index).is_err() { continue; }
            let (&count, channels) = value.strip_prefix(&[0; 4])?.split_first()?;
            let bits = *channels.first()?;
            if depth.is_some() || bits == 0 || usize::from(count) != channels.len()
                || channels.iter().any(|&v| v != bits) { return None; }
            depth = Some(bits);
        }
        return depth;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(kind: &[u8], payload: &[u8]) -> Vec<u8> {
        [&((payload.len() + 8) as u32).to_be_bytes()[..], kind, payload].concat()
    }

    fn meta(pitm: &[u8], ipma: &[u8], channels: &[u8]) -> Vec<u8> {
        let thumb = boxed(b"pixi", &[0,0,0,0,1,8]);
        let ipco = boxed(b"ipco", &[thumb, boxed(b"pixi", channels)].concat());
        let iprp = boxed(b"iprp", &[ipco, boxed(b"ipma", ipma)].concat());
        [vec![0; 4], boxed(b"pitm", pitm), iprp].concat()
    }

    #[test]
    fn ignores_thumbnail_and_rejects_mixed_or_incomplete_channels() {
        let image = |channels: &[u8]| meta(&[0,0,0,0,0,2], &[0,0,0,0, 0,0,0,2, 0,1,1,1, 0,2,1,130], channels);
        let data = image(&[0,0,0,0,3,10,10,10]);
        assert_eq!(primary_depth(&data), Some(10));
        for n in 0..data.len() { assert_eq!(primary_depth(&data[..n]), None); }
        assert_eq!(primary_depth(&image(&[0,0,0,0,3,10,8,10])), None);
        assert_eq!(primary_depth(&image(&[0,0,0,0,3,10,10])), None);
    }

    #[test]
    fn wide_item_and_property_indices() {
        let image = |hi| meta(&[1,0,0,0,0,1,0,2], &[1,0,0,1, 0,0,0,1, 0,hi,0,2, 1,128,2], &[0,0,0,0,1,12]);
        assert_eq!(primary_depth(&image(1)), Some(12));
        assert_eq!(primary_depth(&image(0)), None);
    }
}
