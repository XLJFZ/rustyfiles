//! Text records in unencrypted Mobipocket and Kindle Format 8 books.

use std::io::{Read, Seek, SeekFrom};

use anyhow::{Context, Result, bail, ensure};

use crate::tr::tr;

const TEXT_LIMIT: usize = 4 << 20;
const RECORD_LIMIT: usize = 1 << 20;
const INVALID: &str = "Geçersiz Kindle kitabı";
const DRM: &str = "Bu Kindle kitabı DRM korumalı";

pub(super) fn has_signature(head: &[u8]) -> bool {
    head.get(60..68) == Some(b"BOOKMOBI")
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16> {
    let value = bytes.get(offset..offset + 2).with_context(|| tr(INVALID))?;
    Ok(u16::from_be_bytes([value[0], value[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<usize> {
    let value = bytes.get(offset..offset + 4).with_context(|| tr(INVALID))?;
    Ok(u32::from_be_bytes([value[0], value[1], value[2], value[3]]) as usize)
}

struct Records<R> {
    reader: R,
    offsets: Vec<u64>,
}

impl<R: Read + Seek> Records<R> {
    fn open(mut reader: R) -> Result<Self> {
        let mut header = [0; 78];
        reader.read_exact(&mut header).with_context(|| tr(INVALID))?;
        ensure!(has_signature(&header), tr(INVALID));
        let count = usize::from(u16_at(&header, 76)?);
        let mut table = vec![0; count * 8];
        reader.read_exact(&mut table).with_context(|| tr(INVALID))?;
        let mut offsets = table.chunks_exact(8).map(|entry| u32_at(entry, 0).map(|n| n as u64)).collect::<Result<Vec<_>>>()?;
        let end = reader.seek(SeekFrom::End(0))?;
        offsets.push(end);
        ensure!(count > 1 && offsets[0] >= (header.len() + table.len()) as u64, tr(INVALID));
        ensure!(offsets.windows(2).all(|pair| pair[0] <= pair[1]), tr(INVALID));
        Ok(Self { reader, offsets })
    }

    fn read(&mut self, index: usize) -> Result<Vec<u8>> {
        let range = self.offsets.get(index..index + 2).with_context(|| tr(INVALID))?;
        let len = range[1] - range[0];
        ensure!(len <= RECORD_LIMIT as u64, tr(INVALID));
        let mut bytes = vec![0; len as usize];
        self.reader.seek(SeekFrom::Start(range[0]))?;
        self.reader.read_exact(&mut bytes).with_context(|| tr(INVALID))?;
        Ok(bytes)
    }
}

/// Remove the variable-size entries and duplicated UTF-8 bytes at each record's end.
fn payload(mut record: &[u8], flags: u16) -> Result<&[u8]> {
    for bit in 1..16 {
        if flags & (1 << bit) == 0 {
            continue;
        }
        let mut size = 0;
        let mut terminated = false;
        for (i, &byte) in record.iter().rev().take(4).enumerate() {
            size |= usize::from(byte & 0x7f) << (i * 7);
            if byte & 0x80 != 0 {
                ensure!(size > i && size <= record.len(), tr(INVALID));
                terminated = true;
                break;
            }
        }
        ensure!(terminated, tr(INVALID));
        record = &record[..record.len() - size];
    }
    if flags & 1 != 0 {
        let size = usize::from(record.last().copied().with_context(|| tr(INVALID))? & 3) + 1;
        ensure!(size <= record.len(), tr(INVALID));
        record = &record[..record.len() - size];
    }
    Ok(record)
}

fn palmdoc(mut input: &[u8], output: &mut Vec<u8>, limit: usize) -> Result<()> {
    let start = output.len();
    while let Some((&code, rest)) = input.split_first() {
        if output.len() >= limit {
            break;
        }
        input = rest;
        match code {
            1..=8 => {
                let len = usize::from(code);
                let literal = input.get(..len).with_context(|| tr(INVALID))?;
                output.extend_from_slice(literal);
                input = &input[len..];
            }
            0x80..=0xbf => {
                let (&low, rest) = input.split_first().with_context(|| tr(INVALID))?;
                input = rest;
                let pair = usize::from(u16::from_be_bytes([code, low]));
                let distance = (pair >> 3) & 0x7ff;
                ensure!(distance > 0 && distance <= output.len() - start, tr(INVALID));
                for _ in 0..(pair & 7) + 3 {
                    output.push(output[output.len() - distance]);
                }
            }
            0xc0..=0xff => output.extend([b' ', code ^ 0x80]),
            _ => output.push(code),
        }
    }
    output.truncate(limit);
    Ok(())
}

pub(super) fn read(reader: impl Read + Seek) -> Result<(String, bool)> {
    let mut records = Records::open(reader)?;
    let header = records.read(0)?;
    ensure!(header.get(16..20) == Some(b"MOBI"), tr(INVALID));
    ensure!(u16_at(&header, 12)? == 0, tr(DRM));
    let compression = u16_at(&header, 0)?;
    ensure!(matches!(compression, 1 | 2), tr("Kindle kitabının sıkıştırma biçimi desteklenmiyor"));
    let count = usize::from(u16_at(&header, 8)?);
    ensure!(count > 0 && count < records.offsets.len() - 1, tr(INVALID));
    let header_len = u32_at(&header, 20)?;
    ensure!((24..=header.len() - 16).contains(&header_len), tr(INVALID));
    let flags = if header_len >= 0xe4 { u16_at(&header, 0xf2)? } else { 0 };
    let encoding = match u32_at(&header, 28)? {
        1252 => encoding_rs::WINDOWS_1252,
        65001 => encoding_rs::UTF_8,
        _ => bail!(tr("Kindle kitabının metin kodlaması desteklenmiyor")),
    };
    let mut text_len = u32_at(&header, 4)?;
    // KF8 appends CSS and other flows after the main HTML flow.
    if u32_at(&header, 36)? == 8 && header_len >= 0xb8 && u32_at(&header, 0xc4)? > 1 {
        let index = u32_at(&header, 0xc0)?;
        ensure!(index < records.offsets.len() - 1, tr(INVALID));
        let flow = records.read(index)?;
        ensure!(flow.starts_with(b"FDST") && u32_at(&flow, 12)? == 0, tr(INVALID));
        text_len = u32_at(&flow, 16)?.min(text_len);
    }
    let limit = text_len.min(TEXT_LIMIT);
    let mut text = Vec::new();
    for index in 1..=count {
        if text.len() == limit {
            break;
        }
        let raw = records.read(index)?;
        let data = payload(&raw, flags)?;
        if compression == 2 {
            palmdoc(data, &mut text, limit)?;
        } else {
            text.extend_from_slice(&data[..data.len().min(limit - text.len())]);
        }
    }
    ensure!(text.len() == limit, tr(INVALID));
    let (text, _, _) = encoding.decode(&text);
    Ok((text.into_owned(), text_len > limit))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn book(records: &[&[u8]]) -> Vec<u8> {
        let mut bytes = vec![0; 78 + 8 * records.len()];
        bytes[60..68].copy_from_slice(b"BOOKMOBI");
        bytes[76..78].copy_from_slice(&(records.len() as u16).to_be_bytes());
        for (index, record) in records.iter().enumerate() {
            let offset = (bytes.len() as u32).to_be_bytes();
            let entry = 78 + 8 * index;
            bytes[entry..entry + 4].copy_from_slice(&offset);
            bytes.extend_from_slice(record);
        }
        bytes
    }

    fn header(compression: u16, length: u32, count: u16, encoding: u32, version: u32) -> [u8; 0xf4] {
        let mut data = [0; 0xf4];
        data[..2].copy_from_slice(&compression.to_be_bytes());
        data[4..8].copy_from_slice(&length.to_be_bytes());
        data[8..10].copy_from_slice(&count.to_be_bytes());
        data[16..20].copy_from_slice(b"MOBI");
        data[20..24].copy_from_slice(&0xe4u32.to_be_bytes());
        data[28..32].copy_from_slice(&encoding.to_be_bytes());
        data[36..40].copy_from_slice(&version.to_be_bytes());
        data
    }

    #[test]
    fn reads_palmdoc_with_overlaps_and_trailing_entries() {
        let mut info = header(2, 17, 2, 1252, 6);
        info[0xf2..0xf4].copy_from_slice(&3u16.to_be_bytes());
        // The match copies six bytes, including bytes it writes itself. The second record
        // uses a space shorthand and a Windows-1252 literal. Both records have two trailers.
        let first = b"<p>a\x80\x0b\0\xff\x82";
        let second = b"\xc2\x01\xe9</p>\0\xff\x82";
        let bytes = book(&[&info, first, second, b"unused resource"]);
        assert_eq!(read(Cursor::new(bytes)).unwrap(), ("<p>aaaaaaa Bé</p>".to_owned(), false));
    }

    #[test]
    fn reads_kf8_html_flow_across_record_boundaries() {
        let html = "<p>Chapter 章节</p>".as_bytes();
        let css = b"p { color: red; }";
        let end = (html.len() as u32).to_be_bytes();
        let length = ((html.len() + css.len()) as u32).to_be_bytes();
        let mut info = header(1, u32::from_be_bytes(length), 3, 65001, 8);
        info[0xc0..0xc4].copy_from_slice(&4u32.to_be_bytes());
        info[0xc4..0xc8].copy_from_slice(&2u32.to_be_bytes());
        let fdst = [b"FDST\0\0\0\x0c\0\0\0\x02\0\0\0\0".as_slice(), &end, &end, &length].concat();
        // The first Chinese character straddles the two records.
        let bytes = book(&[&info, &html[..12], &html[12..], css, &fdst]);
        assert_eq!(read(Cursor::new(bytes)).unwrap(), ("<p>Chapter 章节</p>".to_owned(), false));
    }

    #[test]
    fn refuses_protection_and_invalid_record_references() {
        let mut info = header(2, 3, 1, 65001, 6);
        info[12..14].copy_from_slice(&2u16.to_be_bytes());
        let protected = book(&[&info, b"bad"]);
        assert_eq!(read(Cursor::new(protected)).unwrap_err().to_string(), tr(DRM));

        info[12..14].fill(0);
        let bad_match = book(&[&info, b"\x80\x08"]);
        assert!(read(Cursor::new(bad_match)).is_err());
        let mut bad_offset = book(&[&info, b"abc"]);
        bad_offset[86..90].fill(0xff);
        assert!(read(Cursor::new(bad_offset)).is_err());
    }
}
