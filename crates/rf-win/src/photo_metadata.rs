//! Read once per local picture on the folder's background worker. Ask for all
//! fields together so a shell handler only has to open the file once.
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rf_core::propcols::{PropCell, PropValue};
use crate::propcols::{PropSource, SystemSource};

use crate::xmp_rating::xmp_rating;

fn windows_rating(value: i64) -> Option<i8> {
    match value {
        1..=12 => Some(1),
        13..=37 => Some(2),
        38..=62 => Some(3),
        63..=87 => Some(4),
        88..=99 => Some(5),
        _ => None,
    }
}

fn local_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return false };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if crate::propcols::is_online_only(meta.file_attributes()) {
            return false;
        }
    }
    meta.is_file()
}

fn adjusted(doc: &roxmltree::Document<'_>) -> Option<bool> {
    use crate::xmp_rating::{CRS, property};
    let flag = |name| match property(doc, (CRS, name)).ok()?? {
        v if v == "1" || v.eq_ignore_ascii_case("true") => Some(true),
        v if v == "0" || v.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    };
    // A crop can be present even when Camera Raw reports no settings.
    // A rating or a label alone says nothing about adjustments.
    match (flag("HasSettings"), flag("HasCrop")) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

#[derive(Default)]
struct Sidecar {
    stars: Option<i8>,
    adjusted: Option<bool>,
    label: String,
}

fn sidecar_fields(doc: &roxmltree::Document<'_>) -> Sidecar {
    // Adobe label names are user-defined. Keep the text separate from local tags.
    let label = crate::xmp_rating::property(doc, ("http://ns.adobe.com/xap/1.0/", "Label"))
        .ok().flatten()
        .filter(|s| s.chars().count() <= 128 && !s.contains(char::is_control))
        .unwrap_or_default().to_owned();
    Sidecar { stars: crate::xmp_rating::rating(doc), adjusted: adjusted(doc), label }
}

// A RAW sidecar can override even an existing rating, including when the
// photographer cleared the stars. A same-stem JPEG must not inherit it.
fn sidecar(path: &Path, jpeg: bool) -> Option<Sidecar> {
    if !rf_convert::is_camera_raw(&rf_convert::ext_of(path)) {
        return None;
    }
    let xmp = path.with_extension("xmp");
    if !local_file(&xmp) {
        return None;
    }
    crate::xmp_rating::for_raw(std::fs::File::open(&xmp).ok()?, path, jpeg, sidecar_fields)
}

fn fields(cells: &[PropCell], sidecar: Option<i8>) -> [String; 12] {
    let number = |i: usize| match &cells.get(i)?.value {
        PropValue::Int(n) => Some(*n),
        _ => None,
    };
    let stars = sidecar.or_else(|| number(5).and_then(windows_rating))
        .or_else(|| number(6).filter(|v| (1..=5).contains(v)).map(|v| v as i8));
    let mut values: [String; 12] = Default::default();
    for (value, cell) in values[..5].iter_mut().zip(cells) {
        *value = cell.text.trim().to_owned();
    }
    // The Shell display string rounds 18.5 mm to 18 and can split one focal length
    // across localized and EXIF units. Use the number already in the same cell.
    if let Some(cell) = cells.get(8) {
        values[6] = match &cell.value {
            PropValue::Float(mm) if mm.is_finite() && *mm > 0.0 => format!("{mm} mm"),
            PropValue::Int(mm) if *mm > 0 => format!("{mm} mm"),
            _ => cell.text.trim().to_owned(),
        };
    }
    values[7] = number(9).and_then(chrono::DateTime::from_timestamp_millis)
        .map(|time| time.with_timezone(&chrono::Local).date_naive().to_string()).unwrap_or_default();
    // A make can cover several drone models. Never count it as a model.
    if let Some(make) = cells.get(7) {
        values[11] = make.text.trim().to_owned();
    }
    values[5] = match stars {
        Some(n) => n.to_string(),
        None if !cells.is_empty() => "0".to_owned(),
        None => String::new(),
    };
    values
}

// Lightroom can store the rating in an XMP packet the Windows handler omits.
fn embedded_rating(data: &[u8]) -> Option<i8> {
    embedded_fields(data, false)?.stars
}

fn embedded_fields(mut data: &[u8], exported: bool) -> Option<Sidecar> {
    let mut fallback = None;
    let end = b"</x:xmpmeta>";
    while let Some(start) = data.windows(10).position(|w| w == b"<x:xmpmeta") {
        let packet = &data[start..];
        let Some(pos) = packet.windows(end.len()).position(|w| w == end) else { break };
        let len = pos + end.len();
        data = &packet[len..];
        let Ok(xml) = std::str::from_utf8(&packet[..len]) else { continue };
        // A RAW preview can contain an earlier edit. Only its rating is a fallback.
        if !exported {
            if let Some(stars) = xmp_rating(xml) {
                return Some(Sidecar { stars: Some(stars), ..Default::default() });
            }
            continue;
        }
        let options = roxmltree::ParsingOptions { nodes_limit: 32_768, ..Default::default() };
        if let Ok(doc) = roxmltree::Document::parse_with_options(xml, options) {
            let fields = sidecar_fields(&doc);
            if fields.stars.is_some() { return Some(fields); }
            if fallback.is_none() && (fields.adjusted.is_some() || !fields.label.is_empty()) {
                fallback = Some(fields);
            }
        }
    }
    fallback
}

// Only inspect complete boxes in the bounded file prefix.
fn child_box<'a>(mut data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    while data.len() >= 8 {
        let len = u32::from_be_bytes(data[..4].try_into().ok()?) as usize;
        if len < 8 { return None; }
        let (item, rest) = data.split_at_checked(len)?;
        if &item[4..8] == kind { return Some(&item[8..]); }
        data = rest;
    }
    None
}

// A JPEG XL container stores a big-endian TIFF offset at the front of its Exif box.
fn jxl_exif(data: &[u8]) -> Option<&[u8]> {
    let item = child_box(data, b"Exif")?;
    let offset = u32::from_be_bytes(item.get(..4)?.try_into().ok()?) as usize;
    item.get(4..)?.get(offset..)
}

fn canon_fields(data: &[u8], values: &mut [String; 12]) -> Option<()> {
    let canon = child_box(child_box(data, b"moov")?, b"uuid")?;
    if canon.get(..16)? != [0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0,
        0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48] { return None; }
    let boxes = &canon[16..];
    exif_fields(child_box(boxes, b"CMT1")?, values);
    // CMT2 starts at the EXIF subdirectory. Append a one-entry TIFF directory
    // pointing to it in memory so existing offsets and exposure units survive.
    let exif = child_box(boxes, b"CMT2")?;
    if exif.get(..4)? != b"II*\0" { return None; }
    let offset = exif.get(4..8)?;
    let mut copy = exif.to_vec();
    let at = u32::try_from(copy.len()).ok()?;
    copy.extend_from_slice(&[1, 0, 105, 135, 4, 0, 1, 0, 0, 0]);
    copy.extend_from_slice(offset);
    copy.extend_from_slice(&[0; 4]);
    copy[4..8].copy_from_slice(&at.to_le_bytes());
    exif_fields(&copy, values);
    Some(())
}

fn camera_fields(data: &[u8], values: &mut [String; 12]) {
    if data.get(4..12) == Some(b"ftypcrx ") {
        let _ = canon_fields(data, values);
    } else {
        exif_fields(data, values);
    }
}

fn exif_fields(data: &[u8], values: &mut [String; 12]) {
    use exif::Tag;
    let data = if data.get(4..8) == Some(b"JXL ") { jxl_exif(data).unwrap_or_default() } else { data };
    // A TIFF's pixel strips and some tags can be beyond the bounded prefix.
    let Ok(exif) = exif::Reader::new().continue_on_error(true).read_from_container(&mut std::io::Cursor::new(data))
        .or_else(|e| e.distill_partial_result(|_| {})) else { return };
    // Keep the local camera day. Two shutter releases on that day belong in one group.
    if let Some(field) = exif.get_field(Tag::DateTimeOriginal, exif::In::PRIMARY)
        && let exif::Value::Ascii(parts) = &field.value
        && let Some(day) = parts.first().and_then(|b| b.get(..10)).and_then(|b| std::str::from_utf8(b).ok())
        && let Ok(date) = chrono::NaiveDate::parse_from_str(day, "%Y:%m:%d")
    {
        values[7] = date.to_string();
    }
    let tags = [(11, Tag::Make), (0, Tag::Model), (1, Tag::LensModel), (2, Tag::FNumber), (3, Tag::PhotographicSensitivity),
        (4, Tag::ExposureTime), (6, Tag::FocalLength)];
    for (index, tag) in tags {
        // Some DJI DNGs record only lens specifications. Keep actual focal length separate.
        if let Some(field) = exif.get_field(tag, exif::In::PRIMARY).or_else(|| {
            if tag != Tag::LensModel { return None; }
            let spec = exif.get_field(Tag::LensSpecification, exif::In::PRIMARY)?;
            match &spec.value {
                exif::Value::Rational(items) if items.len() == 4 && items.iter().all(|v| v.num > 0 && v.denom > 0) => Some(spec),
                _ => None,
            }
        }) {
            let text = match &field.value {
                // Nikon pads LensModel with NULs. Formatting the full list adds empty names.
                exif::Value::Ascii(parts) if matches!(tag, Tag::Make | Tag::Model | Tag::LensModel) => {
                    let Some(name) = parts.first().and_then(|part| std::str::from_utf8(part).ok()) else { continue };
                    name.to_owned()
                }
                // Match DJI fixed-lens descriptions without rounding the focal length.
                exif::Value::Rational(v) if field.tag == Tag::LensSpecification && v.len() == 4
                    && v[0].to_f64() == v[1].to_f64() && v[2].to_f64() == v[3].to_f64() => {
                    let mm = v[0].to_f64();
                    let suffix = if mm.fract() == 0.0 { ".0" } else { "" };
                    format!("{mm}{suffix} mm f/{}", v[2].to_f64())
                }
                _ => field.display_value().with_unit(&exif).to_string(),
            };
            let label = text.trim_matches('"').trim();
            if !label.is_empty() && label.len() < 200 && !label.chars().any(char::is_control) {
                values[index] = label.to_owned();
            }
        }
    }
}

// Lightroom writes the main directory after the strips but the EXIF subdirectory
// before them. Keep the original EXIF offsets and copy the camera names and pointer.
fn tiff_directory(head: &mut Vec<u8>, tail: &[u8], start: u64) -> Option<()> {
    if head.get(..4)? != b"II*\0" { return None; }
    let offset = |b: &[u8]| Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as u64);
    let pos = offset(&head[4..])?;
    if pos < head.len() as u64 { return None; }
    let directory = tail.get(pos.checked_sub(start)? as usize..)?;
    let count = u16::from_le_bytes(directory.get(..2)?.try_into().ok()?) as usize;
    let entries = directory.get(2..2 + count * 12)?;
    let exif = entries.chunks_exact(12).find(|e| e[..4] == [105, 135, 4, 0] && offset(&e[4..]) == Some(1))?;
    let prefix = head.len() as u64;
    let mut camera = |tag: u8| -> Option<[u8; 12]> {
        let mut field: [u8; 12] = entries.chunks_exact(12).find(|e| e[..4] == [tag, 1, 2, 0])?.try_into().ok()?;
        let len = offset(&field[4..])? as usize;
        if len > 256 { return None; }
        if len > 4 {
            let at = offset(&field[8..])?;
            if at >= start {
                let name = tail.get((at - start) as usize..)?.get(..len)?;
                field[8..].copy_from_slice(&(head.len() as u32).to_le_bytes());
                head.extend_from_slice(name);
            } else if at.checked_add(len as u64)? > prefix {
                return None;
            }
        }
        Some(field)
    };
    let model = camera(16)?;
    let make = camera(15);
    let index = head.len() as u32;
    head[4..8].copy_from_slice(&index.to_le_bytes());
    head.extend_from_slice(&(2 + u16::from(make.is_some())).to_le_bytes());
    if let Some(make) = make { head.extend_from_slice(&make); }
    head.extend_from_slice(&model);
    head.extend_from_slice(exif);
    head.extend_from_slice(&[0; 4]);
    Some(())
}

fn header_fields(data: &[u8], rating: Option<i8>) -> [String; 12] {
    let mut values = fields(&[], rating);
    camera_fields(data, &mut values);
    values
}

fn photo_header(path: &Path, current: impl Fn() -> bool) -> std::io::Result<([String; 12], Sidecar)> {
    use std::io::{Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let mut data = Vec::new();
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
    let limit = 256 << 10;
    // Most Nikon files have the complete filter record in the first 64 KiB.
    // Keep the original budget for later EXIF tags and embedded XMP ratings.
    if ext == "nef" {
        let first = 64 << 10;
        (&mut file).take(first).read_to_end(&mut data)?;
        if !current() { return Ok(Default::default()); }
        let rating = embedded_rating(&data);
        let values = header_fields(&data, rating);
        if data.len() < first as usize || values[..8].iter().all(|v| !v.is_empty()) {
            return Ok((values, Sidecar { stars: rating, ..Default::default() }));
        }
    }
    if !current() { return Ok(Default::default()); }
    (&mut file).take(limit - data.len() as u64).read_to_end(&mut data)?;
    if !current() { return Ok(Default::default()); }
    let exported = matches!(ext.as_str(), "jpg" | "jpeg" | "jfif" | "tif" | "tiff");
    let mut embedded = embedded_fields(&data, exported).unwrap_or_default();
    // Some exports put EXIF and XMP after the compressed image.
    if data.len() == limit as usize {
        // A folder change during the first read must not start another disk request.
        if !current() { return Ok(Default::default()); }
        match ext.as_str() {
            // Some DNGs put IFD0 after the image but keep names and EXIF in the prefix.
            "dng" if data.starts_with(b"II*\0") => {
                crate::dng_exif::extend(&mut data, &mut file)?;
                let start = u32::from_le_bytes(data[4..8].try_into().unwrap()) as u64;
                if start >= limit && start < file.metadata()?.len() {
                    file.seek(SeekFrom::Start(start))?;
                    let mut directory = Vec::new();
                    file.take(4096).read_to_end(&mut directory)?;
                    let _ = tiff_directory(&mut data, &directory, start);
                }
            }
            "tiff" | "tif" => {
                let start = file.seek(SeekFrom::End(-(limit as i64)))?;
                let mut tail = Vec::new();
                file.take(limit).read_to_end(&mut tail)?;
                if embedded.stars.is_none() && let Some(fields) = embedded_fields(&tail, true) {
                    embedded = fields;
                }
                let _ = tiff_directory(&mut data, &tail, start);
            }
            "avif" | "heic" | "heif" if embedded.stars.is_none() && file.metadata()?.len() <= 4 << 20 => {
                file.take((4 << 20) - limit).read_to_end(&mut data)?;
                embedded.stars = embedded_rating(&data);
            }
            _ => {}
        }
    }
    if !current() { return Ok(Default::default()); }
    Ok((header_fields(&data, embedded.stars), embedded))
}

pub fn read(path: &Path, paired_jpeg: Option<bool>, current: impl Fn() -> bool) -> [String; 12] {
    static SOURCE: OnceLock<SystemSource> = OnceLock::new();
    static KEYS: OnceLock<[Arc<str>; 10]> = OnceLock::new();
    if crate::drives::is_network_path(path) || !local_file(path) {
        return Default::default();
    }
    let names = KEYS.get_or_init(|| [
        "System.Photo.CameraModel", "System.Photo.LensModel", "System.Photo.FNumber",
        "System.Photo.ISOSpeed", "System.Photo.ExposureTime", "System.Rating",
        "System.SimpleRating", "System.Photo.CameraManufacturer", "System.Photo.FocalLength", "System.Photo.DateTaken",
    ].map(Arc::from));
    let (mut values, embedded) = photo_header(path, &current).unwrap_or_default();
    // Navigation can cancel a scan while a read is in progress. Avoid
    // opening a sidecar or queuing a shell request for the previous folder.
    if !current() { return Default::default(); }
    let fallback = embedded.stars;
    let Sidecar { stars, adjusted, label } = paired_jpeg.and_then(|jpeg| sidecar(path, jpeg)).unwrap_or(embedded);
    let rating = stars.or(fallback);
    if let Some(n) = rating { values[5] = n.to_string(); }
    if let Some(edited) = adjusted {
        values[9] = u8::from(edited).to_string();
    }
    values[10] = label;
    values[8] = rf_convert::ext_of(path).to_ascii_uppercase();
    // A complete EXIF/XMP record needs no second read by a shell handler.
    if values[..8].iter().any(String::is_empty) && current() {
        let source = SOURCE.get_or_init(|| SystemSource::new(Duration::from_secs(2)));
        let cells = source.read(path, names).unwrap_or_default();
        for (value, fallback) in values.iter_mut().zip(fields(&cells, rating)) {
            if value.is_empty() { *value = fallback; }
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_plain_top_level_xmp_label_is_accepted() {
        let read = |attrs: &str, body: &str| {
            let xml = format!(r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:x="http://ns.adobe.com/xap/1.0/"><rdf:Description {attrs}>{body}</rdf:Description></rdf:RDF>"#);
            sidecar_fields(&roxmltree::Document::parse(&xml).unwrap())
        };
        let red = read("x:Label=' Red '", "");
        assert_eq!(red.label, "Red");
        assert_eq!((red.stars, red.adjusted), (None, None));
        assert_eq!(read("", "<x:Label>选择</x:Label>").label, "选择");
        assert_eq!(read("Label='Red'", "").label, "");
        assert_eq!(read("x:Label='Red'", "<x:Label>Green</x:Label>").label, "");
        assert_eq!(read("", "<x:Label>A&#10;B</x:Label>").label, "");
        assert_eq!(read("", &format!("<x:Label>{}</x:Label>", "a".repeat(129))).label, "");
    }

    #[test]
    fn a_crop_counts_even_when_settings_are_false() {
        let check = |attrs: &str| {
            let xml = format!(r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="{}"><rdf:Description {attrs}/></rdf:RDF>"#, crate::xmp_rating::CRS);
            adjusted(&roxmltree::Document::parse(&xml).unwrap())
        };
        assert_eq!(check(""), None);
        assert_eq!(check("c:HasSettings='False' c:HasCrop='True'"), Some(true));
        assert_eq!(check("c:HasSettings='0' c:HasCrop='0'"), Some(false));
        assert_eq!(check("c:HasSettings='false'"), None);
    }

    #[test]
    fn incomplete_boxes_never_supply_camera_metadata() {
        assert_eq!(child_box(b"\0\0\0\x07moov", b"moov"), None);
        assert_eq!(child_box(b"\0\0\0\x09moov", b"moov"), None);
        assert_eq!(child_box(b"\0\0\0\x08free\0\0\0\x09moovA", b"moov"), Some(&b"A"[..]));
        assert_eq!(jxl_exif(b"\0\0\0\x0cExif\0\0\0\x01"), None);
        assert_eq!(canon_fields(b"\0\0\0\x10moov\0\0\0\x08uuid", &mut Default::default()), None);
    }

    #[test]
    fn focal_length_filters_keep_fractional_millimetres_and_match_exif_units() {
        let mut cells = vec![PropCell::empty(); 9];
        for (value, expected) in [
            (PropValue::Float(18.5), "18.5 mm"),
            (PropValue::Float(18.0), "18 mm"),
            (PropValue::Int(18), "18 mm"),
            (PropValue::Float(f64::INFINITY), "18"),
            (PropValue::Int(0), "18"),
            (PropValue::Empty, "18"),
        ] {
            cells[8] = PropCell::new(" 18 ", value);
            assert_eq!(fields(&cells, None)[6], expected);
        }
    }

    #[test]
    fn a_rejected_raw_and_a_cleared_rating_override_the_camera() {
        let mut cells = vec![PropCell::empty(); 8];
        cells[5] = PropCell::new("5 stars", PropValue::Int(99));
        cells[7] = PropCell::new("DJI", PropValue::text("DJI"));
        assert_eq!(fields(&cells, None)[0], "");
        assert_eq!(fields(&cells, None)[11], "DJI");
        cells[0] = PropCell::new(" FC9113 ", PropValue::text("FC9113"));
        assert_eq!(fields(&cells, None)[0], "FC9113");
        assert_eq!(fields(&cells, None)[11], "DJI");
        assert_eq!(fields(&cells, None)[5], "5");
        assert_eq!(fields(&cells, Some(3))[5], "3");
        assert_eq!(fields(&cells, None)[6], "");
        assert_eq!(fields(&cells, None)[7], "");
        assert_eq!(fields(&cells, Some(-1))[5], "-1");
        assert_eq!(fields(&cells, Some(0))[5], "0");
        assert_eq!(fields(&[], None)[5], "");
        assert_eq!(windows_rating(37), Some(2));
        assert_eq!(windows_rating(38), Some(3));
        assert_eq!(windows_rating(100), None);
    }

    #[test]
    fn padded_lens_names_keep_only_the_name() {
        let mut data = b"II*\0\x08\0\0\0".to_vec();
        data.extend_from_slice(&[1, 0, 105, 135, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0]);
        data.extend_from_slice(&[1, 0, 52, 164, 2, 0, 8, 0, 0, 0, 44, 0, 0, 0, 0, 0, 0, 0]);
        data.extend_from_slice(b"Lens\0\0\0\0");
        assert_eq!(header_fields(&data, None)[1], "Lens");
    }

    #[test]
    fn bounded_jxl_and_tiff_offsets() {
        assert_eq!(jxl_exif(b"\0\0\0\x10Exif\0\0\0\0II*\0"), Some(&b"II*\0"[..]));
        assert_eq!(jxl_exif(b"\0\0\0\x10Exif\xff\xff\xff\xffII*\0"), None);
        let mut head = b"II*\0\x64\0\0\0".to_vec();
        let mut tail = vec![2, 0, 16, 1, 2, 0, 6, 0, 0, 0, 126, 0, 0, 0, 105, 135, 4, 0, 1, 0, 0, 0, 8, 0, 0, 0];
        assert!(tiff_directory(&mut head, &tail, 100).is_none());
        tail.extend_from_slice(b"Model\0");
        assert!(tiff_directory(&mut head, &tail, 100).is_some());
        assert_eq!(&head[8..14], b"Model\0");
        assert_eq!(head[4], 14);
    }

    #[test]
    fn only_exports_inherit_edits_and_labels_from_embedded_xmp() {
        let packet = |attrs: &str| format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:m="http://ns.adobe.com/xap/1.0/" xmlns:c="{}"><rdf:Description {attrs}/></rdf:RDF></x:xmpmeta>"#, crate::xmp_rating::CRS);
        let first = packet("m:Label='Blue' c:HasCrop='True'");
        let export = embedded_fields(first.as_bytes(), true).unwrap();
        assert_eq!((export.stars, export.adjusted, export.label.as_str()), (None, Some(true), "Blue"));
        assert!(embedded_fields(first.as_bytes(), false).is_none());
        let both = first + &packet("m:Rating='0' m:Label='Red' c:HasSettings='False' c:HasCrop='False'");
        let export = embedded_fields(both.as_bytes(), true).unwrap();
        assert_eq!((export.stars, export.adjusted, export.label.as_str()), (Some(0), Some(false), "Red"));
        let raw = embedded_fields(both.as_bytes(), false).unwrap();
        assert_eq!((raw.stars, raw.adjusted, raw.label.as_str()), (Some(0), None, ""));
    }

    #[test]
    fn xmp_uses_the_rating_namespace_and_valid_range() {
        let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:xmp="http://ns.adobe.com/xap/1.0/"><rdf:Description xmp:Rating="-1"/></rdf:RDF>"#;
        assert_eq!(xmp_rating(xml), Some(-1));
        let packet = format!(r#"head<x:xmpmeta xmlns:x="adobe:ns:meta/">{xml}</x:xmpmeta>tail"#);
        assert_eq!(embedded_rating(packet.as_bytes()), Some(-1));
        assert_eq!(xmp_rating(&xml.replace("-1", "6")), None);
        assert_eq!(xmp_rating(&xml.replace("xmp:Rating", "Rating")), None);
    }
}
