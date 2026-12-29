use std::io::{Read, Seek};

// Canon stores both reduced and full-size RAW tracks alongside a JPEG preview.
// Only inspect complete movie metadata in the prefix, never the pixel payload.
pub(super) fn depth(file: &mut std::fs::File) -> Option<u8> {
    file.rewind().ok()?;
    let mut head = Vec::new();
    file.take(256 * 1024).read_to_end(&mut head).ok()?;
    parse(&head)
}

fn parse(head: &[u8]) -> Option<u8> {
    if head.get(4..12)? != b"ftypcrx " { return None; }
    let mut best = (0, None);
    walk(head, &[b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd", b"CRAW", b"CMP1"], &mut best)?;
    best.1
}

fn walk(mut data: &[u8], path: &[&[u8; 4]], best: &mut (u64, Option<u8>)) -> Option<()> {
    let (expected, rest) = path.split_first()?;
    while !data.is_empty() {
        let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
        let kind = data.get(4..8)?;
        let body = data.get(8..size)?;
        data = data.get(size..)?;
        if kind != *expected { continue; }
        if kind == b"CMP1" {
            // CMP1 offsets follow LibRaw's crxParseImageHeader. Ignore single-plane previews.
            let h = body.get(..32)?;
            if h[25] >> 4 != 4 { continue; }
            let w = u32::from_be_bytes(h[8..12].try_into().ok()?);
            let hgt = u32::from_be_bytes(h[12..16].try_into().ok()?);
            if !matches!(&h[4..6], [1 | 2, 0]) || w == 0 || hgt == 0 || (w | hgt) & 1 != 0
                || h[25] & 15 > 3 || !matches!((h[26] >> 4, h[24]), (0 | 3, 9..=14) | (1, 9..=15)) {
                return None;
            }
            let area = u64::from(w) * u64::from(hgt);
            if area > best.0 { *best = (area, Some(h[24])); }
            else if area == best.0 && best.1 != Some(h[24]) { best.1 = None; }
        } else {
            // Skip the sample description header and Canon's visual sample entry fields.
            let skip = match kind { b"stsd" => 8, b"CRAW" => 82, _ => 0 };
            walk(body.get(skip..)?, rest, best)?;
            if kind == b"moov" { break; }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&((body.len() + 8) as u32).to_be_bytes()[..], kind, body].concat()
    }

    fn track(width: u32, bits: u8, planes: u8) -> Vec<u8> {
        let mut h = [0; 32];
        h[4] = 1;
        h[8..12].copy_from_slice(&width.to_be_bytes());
        h[12..16].copy_from_slice(&1080u32.to_be_bytes());
        h[24] = bits;
        h[25] = planes << 4;
        let raw = atom(b"CRAW", &[&[0; 82][..], &atom(b"CMP1", &h)].concat());
        let mut description = atom(b"stsd", &[&[0; 8][..], &raw].concat());
        for kind in [b"stbl", b"minf", b"mdia", b"trak"] { description = atom(kind, &description); }
        description
    }

    #[test]
    fn chooses_full_raw_and_rejects_ambiguous_or_truncated_headers() {
        let movie = |tracks: Vec<u8>| [atom(b"ftyp", b"crx "), atom(b"moov", &tracks)].concat();
        let file = movie([track(1200, 12, 4), track(5000, 14, 4), track(6000, 8, 1)].concat());
        assert_eq!(parse(&file), Some(14));
        for end in 0..file.len() { assert_eq!(parse(&file[..end]), None); }
        assert_eq!(parse(&movie([track(5000, 12, 4), track(5000, 14, 4)].concat())), None);
        assert_eq!(parse(&movie(track(5000, 64, 4))), None);
        assert_eq!(parse(&movie(atom(b"free", &track(5000, 14, 4)))), None);
    }
}
