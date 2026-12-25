//! Media/document properties from the Windows property system (duration, resolution, frame
//! rate, bitrate, camera…), formatted by Windows itself (localized). Blocking: off the UI thread.

use std::path::Path;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::PropertiesSystem::{
    GPS_BESTEFFORT, GPS_OPENSLOWITEM, IPropertyStore, PDFF_DEFAULT, PSFormatForDisplayAlloc,
    SHGetPropertyStoreFromParsingName,
};
use windows::core::PCWSTR;

use crate::shell::ensure_com;
use crate::wide::wide;

/// (label, key) pairs shown in the preview pane, in display order.
fn wanted() -> Vec<(&'static str, PROPERTYKEY)> {
    vec![
        ("Süre", PKEY_Media_Duration),
        ("Çözünürlük", PKEY_Video_FrameWidth), // merged with height below
        ("Kare hızı", PKEY_Video_FrameRate),
        ("Video bit hızı", PKEY_Video_EncodingBitrate),
        ("Toplam bit hızı", PKEY_Video_TotalBitrate),
        ("Ses bit hızı", PKEY_Audio_EncodingBitrate),
        ("Örnekleme", PKEY_Audio_SampleRate),
        ("Kanal", PKEY_Audio_ChannelCount),
        ("Boyutlar", PKEY_Image_Dimensions),
        ("Bit derinliği", PKEY_Image_BitDepth),
        ("Kamera", PKEY_Photo_CameraModel),
        ("Çekim tarihi", PKEY_Photo_DateTaken),
        ("Sanatçı", PKEY_Music_Artist),
        ("Albüm", PKEY_Music_AlbumTitle),
        ("Yıl", PKEY_Media_Year),
        ("Başlık", PKEY_Title),
        ("Sayfa", PKEY_Document_PageCount),
        ("Yazar", PKEY_Author),
        // a picture's (or document's) comment, as Explorer's Details show it (discussion 926)
        ("Yorumlar", PKEY_Comment),
    ]
}

fn focal_length(mm: f64) -> Option<String> {
    (mm.is_finite() && mm > 0.0).then(|| format!("{} mm", format!("{mm:.1}").trim_end_matches(".0")))
}

fn display(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let pv = store.GetValue(key).ok()?;
        // The Shell formatter rounds fractional focal lengths to whole millimetres.
        if *key == PKEY_Photo_FocalLength {
            use windows::Win32::System::Com::StructuredStorage::PropVariantToDouble;

            if let Some(value) = PropVariantToDouble(&pv).ok().and_then(focal_length) {
                return Some(value);
            }
        }
        let s = PSFormatForDisplayAlloc(key, &pv, PDFF_DEFAULT).ok()?;
        let out = s.to_string().ok();
        CoTaskMemFree(Some(s.0 as *const _));
        out.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }
}

// Windows can shorten the camera model and omit the lens on TIFF-based RAWs.
// Keep the names in the file, even when a handler supplies only some properties.
fn raw_fields(path: &Path, ext: &str) -> Option<exif::Exif> {
    use std::io::{Read, Seek, SeekFrom};
    use std::os::windows::fs::MetadataExt;

    if !matches!(ext, "nef" | "arw" | "cr2" | "cr3" | "dng") || crate::drives::is_network_path(path) { return None; }
    let info = std::fs::symlink_metadata(path).ok()?;
    if !info.is_file() || crate::propcols::is_online_only(info.file_attributes()) { return None; }
    let mut prefix = Vec::new();
    let mut file = std::fs::File::open(path).ok()?;
    (&mut file).take(256 << 10).read_to_end(&mut prefix).ok()?;
    if ext == "cr3" {
        let (body, lens) = crate::embedded_thumb::cr3_directories(&prefix)?;
        return canon_fields(body, lens);
    }
    // Some DNGs leave their first directory after the pixels. Only relocate
    // the directory in memory. The name and EXIF offsets still point into the prefix.
    if ext == "dng" && prefix.starts_with(b"II*\0") {
        crate::dng_exif::extend(&mut prefix, &mut file).ok()?;
        let offset = u32::from_le_bytes(prefix.get(4..8)?.try_into().ok()?) as u64;
        let end = prefix.len() as u32;
        if offset >= end as u64 && offset < info.len() {
            file.seek(SeekFrom::Start(offset)).ok()?;
            file.take(4096).read_to_end(&mut prefix).ok()?;
            prefix[4..8].copy_from_slice(&end.to_le_bytes());
        }
    }
    exif::Reader::new().continue_on_error(true).read_from_container(&mut std::io::Cursor::new(prefix))
        .or_else(|e| e.distill_partial_result(|_| {})).ok()
}

// CMT2 starts at an EXIF subdirectory. Append a small root directory in
// memory so the original lens offsets stay relative to the CMT2 TIFF header.
fn canon_fields(body: &[u8], lens: &[u8]) -> Option<exif::Exif> {
    if !body.starts_with(b"II*\0") || !lens.starts_with(b"II*\0") { return None; }
    let offset = |b: &[u8]| Some(u32::from_le_bytes(b.get(..4)?.try_into().ok()?) as usize);
    let root = body.get(offset(body.get(4..)?)?..)?;
    let count = u16::from_le_bytes(root.get(..2)?.try_into().ok()?) as usize;
    let entries = root.get(2..2 + count * 12)?;
    let pointer = lens.get(4..8)?;
    if offset(pointer)? < 8 || offset(pointer)? >= lens.len() { return None; }
    let mut data = lens.to_vec();
    let mut directory = Vec::new();
    for tag in [15, 16] {
        let Some(item) = entries.chunks_exact(12).find(|e| e[..4] == [tag, 1, 2, 0]) else { continue };
        let len = offset(&item[4..])?;
        if len > 256 { continue; }
        if len > 4 {
            let Some(name) = body.get(offset(&item[8..])?..).and_then(|b| b.get(..len)) else { continue };
            directory.extend_from_slice(&item[..8]);
            directory.extend_from_slice(&(data.len() as u32).to_le_bytes());
            data.extend_from_slice(name);
        } else {
            directory.extend_from_slice(item);
        }
    }
    let at = data.len() as u32;
    data[4..8].copy_from_slice(&at.to_le_bytes());
    data.extend_from_slice(&(1 + directory.len() as u16 / 12).to_le_bytes());
    data.extend_from_slice(&directory);
    data.extend_from_slice(&[105, 135, 4, 0, 1, 0, 0, 0]);
    data.extend_from_slice(pointer);
    data.extend_from_slice(&[0; 4]);
    exif::Reader::new().continue_on_error(true).read_raw(data).or_else(|e| e.distill_partial_result(|_| {})).ok()
}

fn exposure(data: &exif::Exif, key: &PROPERTYKEY) -> Option<String> {
    use exif::{In, Tag, Value};
    let tag = if *key == PKEY_Photo_FNumber { Tag::FNumber }
        else if *key == PKEY_Photo_ISOSpeed { Tag::PhotographicSensitivity }
        else if *key == PKEY_Photo_ExposureTime { Tag::ExposureTime }
        else if *key == PKEY_Photo_FocalLength { Tag::FocalLength }
        else { return None };
    let field = data.get_field(tag, In::PRIMARY)?;
    if tag == Tag::PhotographicSensitivity {
        let iso = field.value.get_uint(0)?;
        return (iso > 0 && iso < 65535).then(|| iso.to_string());
    }
    let Value::Rational(items) = &field.value else { return None };
    let [value] = items.as_slice() else { return None };
    if value.num == 0 || value.denom == 0 { return None; }
    if tag == Tag::FocalLength { return focal_length(value.to_f64()); }
    Some(field.display_value().with_unit(data).to_string())
}

fn camera_name(data: &exif::Exif, key: &PROPERTYKEY) -> Option<String> {
    let tag = if *key == PKEY_Photo_CameraModel { exif::Tag::Model }
        else if *key == PKEY_Photo_CameraManufacturer { exif::Tag::Make }
        else if *key == PKEY_Photo_LensModel { exif::Tag::LensModel }
        else { return None };
    let exif::Value::Ascii(parts) = &data.get_field(tag, exif::In::PRIMARY)?.value else { return None };
    // Some Nikon files pad the name with many empty strings.
    let name = std::str::from_utf8(parts.first()?).ok()?.trim();
    (!name.is_empty() && name.len() < 200 && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

// A drone may record only the lens specification. It is neither a model
// name nor necessarily the focal length used for this exposure.
fn lens_spec(data: &exif::Exif) -> Option<String> {
    let field = data.get_field(exif::Tag::LensSpecification, exif::In::PRIMARY)?;
    let exif::Value::Rational(v) = &field.value else { return None };
    if v.len() != 4 || v.iter().any(|n| n.num == 0 || n.denom == 0) { return None; }
    let mm = v[0].to_f64();
    if mm == v[1].to_f64() && v[2].to_f64() == v[3].to_f64() {
        let suffix = if mm.fract() == 0.0 { ".0" } else { "" };
        return Some(format!("{mm}{suffix} mm f/{}", v[2].to_f64()));
    }
    if tag == Tag::FocalLength { return focal_length(value.to_f64()); }
    Some(field.display_value().with_unit(data).to_string())
}

/// Returns non-empty properties as (label, value).
pub fn media_props(path: &Path) -> Vec<(&'static str, String)> {
    ensure_com();
    let w = wide(path);
    // BESTEFFORT: don't force slow handlers to fully parse; never hydrates cloud files by itself
    let store: Option<IPropertyStore> =
        unsafe { SHGetPropertyStoreFromParsingName(PCWSTR(w.as_ptr()), None, GPS_BESTEFFORT | GPS_OPENSLOWITEM) }.ok();
    let ext = rf_convert::ext_of(path);
    let raw = raw_fields(path, &ext);
    if raw.is_none() && store.is_none() { return Vec::new(); }
    let property = |key: &PROPERTYKEY| raw.as_ref().and_then(|data| camera_name(data, key).or_else(|| exposure(data, key)))
        .or_else(|| display(store.as_ref()?, key));
    let mut out = Vec::new();
    for (label, key) in wanted() {
        if key == PKEY_Video_FrameWidth {
            if let (Some(wd), Some(h)) = (property(&PKEY_Video_FrameWidth), property(&PKEY_Video_FrameHeight)) {
                out.push((label, format!("{wd} × {h}")));
            }
            continue;
        }
        if let Some(v) = property(&key) {
            out.push((label, v));
        }
        if key == PKEY_Photo_CameraModel && rf_convert::is_picture(&ext) {
            // A handler may expose exposure data even when the camera model is absent.
            for (label, field) in [
                ("Kamera markası", PKEY_Photo_CameraManufacturer),
                ("Lens modeli", PKEY_Photo_LensModel),
                ("F sayısı", PKEY_Photo_FNumber),
                ("ISO duyarlılığı", PKEY_Photo_ISOSpeed),
                ("Pozlama süresi", PKEY_Photo_ExposureTime),
                ("Objektif odak uzaklığı", PKEY_Photo_FocalLength),
            ] {
                if let Some(value) = property(&field) {
                    out.push((label, value));
                } else if field == PKEY_Photo_LensModel && let Some(spec) = raw.as_ref().and_then(lens_spec) {
                    out.push(("Lens özellikleri", spec));
                }
            }
        }
    }
    out
}

/// The descriptive fields a user may write (Explorer's Details tab: Description).
/// `tags` and `authors` are lists, written "a; b".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Editable {
    pub title: String,
    pub subject: String,
    pub tags: String,
    pub comment: String,
    pub authors: String,
}

fn editable_keys() -> [PROPERTYKEY; 5] {
    [PKEY_Title, PKEY_Subject, PKEY_Keywords, PKEY_Comment, PKEY_Author]
}

/// The fields as they are now; None when the file's type has no properties that can be
/// written (most types: only those with a property handler of their own, such as JPEG, MP3,
/// MP4, Office documents) or the file can't be opened for writing.
pub fn editable(path: &Path) -> Option<Editable> {
    use windows::Win32::UI::Shell::PropertiesSystem::{GPS_READWRITE, IPropertyStoreCapabilities};
    use windows::core::Interface;
    ensure_com();
    let w = wide(path);
    let store: IPropertyStore = unsafe { SHGetPropertyStoreFromParsingName(PCWSTR(w.as_ptr()), None, GPS_READWRITE) }.ok()?;
    let caps: IPropertyStoreCapabilities = store.cast().ok()?;
    // (S_OK = writable; S_FALSE and errors are not)
    let writable = |k: &PROPERTYKEY| unsafe { caps.IsPropertyWritable(k) }.is_ok();
    let keys = editable_keys();
    if !keys.iter().any(writable) {
        return None;
    }
    let get = |k: &PROPERTYKEY| display(&store, k).unwrap_or_default();
    Some(Editable { title: get(&keys[0]), subject: get(&keys[1]), tags: get(&keys[2]), comment: get(&keys[3]), authors: get(&keys[4]) })
}

/// Writes the fields of `new` that differ from `old` into the file. An empty text removes the
/// property.
pub fn set_editable(path: &Path, old: &Editable, new: &Editable) -> anyhow::Result<()> {
    use windows::Win32::System::Com::StructuredStorage::{InitPropVariantFromStringAsVector, PROPVARIANT};
    use windows::Win32::UI::Shell::PropertiesSystem::{GPS_READWRITE, PSCoerceToCanonicalValue};
    ensure_com();
    let w = wide(path);
    let store: IPropertyStore = unsafe { SHGetPropertyStoreFromParsingName(PCWSTR(w.as_ptr()), None, GPS_READWRITE) }?;
    let pairs = [(&old.title, &new.title), (&old.subject, &new.subject), (&old.tags, &new.tags), (&old.comment, &new.comment), (&old.authors, &new.authors)];
    let mut changed = false;
    for (key, (was, now)) in editable_keys().iter().zip(pairs) {
        if was == now {
            continue;
        }
        let text = now.trim();
        let mut pv = if text.is_empty() {
            PROPVARIANT::default()
        } else {
            // "a; b" as a list of strings; made the property's own type below (a single string
            // for a title, a list for tags)
            let wt = wide(text);
            unsafe { InitPropVariantFromStringAsVector(PCWSTR(wt.as_ptr())) }?
        };
        if !text.is_empty() {
            unsafe { PSCoerceToCanonicalValue(key, &mut pv) }?;
        }
        unsafe { store.SetValue(key, &pv) }?;
        changed = true;
    }
    if changed {
        unsafe { store.Commit() }?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn camera_names_ignore_padding_and_missing_fields() {
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        tiff.extend_from_slice(&[1, 0, 16, 1, 2, 0, 8, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0]);
        tiff.extend_from_slice(b"Z 8\0\0\0\0\0");
        let data = exif::Reader::new().read_raw(tiff).unwrap();
        assert_eq!(super::camera_name(&data, &super::PKEY_Photo_CameraModel).as_deref(), Some("Z 8"));
        assert_eq!(super::camera_name(&data, &super::PKEY_Photo_LensModel), None);
    }

    #[test]
    fn canon_exposure_needs_a_valid_directory_and_nonzero_fraction() {
        let body = b"II*\0\x08\0\0\0\0\0\0\0\0\0";
        let mut lens = b"II*\0\x08\0\0\0".to_vec();
        lens.extend_from_slice(&[1, 0, 154, 130, 5, 0, 1, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0]);
        lens.extend_from_slice(&[1, 0, 0, 0, 200, 0, 0, 0]);
        let shutter = |bytes: &[u8]| super::exposure(&super::canon_fields(body, bytes)?, &super::PKEY_Photo_ExposureTime);
        assert_eq!(shutter(&lens).as_deref(), Some("1/200 s"));
        lens[30] = 0;
        assert_eq!(shutter(&lens), None);
        lens[4] = 255;
        assert!(super::canon_fields(body, &lens).is_none());
    }

    #[test]
    fn focal_length_rounds_both_sources_to_one_decimal() {
        assert_eq!(super::focal_length(43.0 / 3.0).as_deref(), Some("14.3 mm"));
        let body = b"II*\0\x08\0\0\0\0\0\0\0\0\0";
        let mut lens = b"II*\0\x08\0\0\0".to_vec();
        lens.extend_from_slice(&[1, 0, 10, 146, 5, 0, 1, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0]);
        lens.extend_from_slice(&[43, 0, 0, 0, 3, 0, 0, 0]);
        let fields = super::canon_fields(body, &lens).unwrap();
        assert_eq!(super::exposure(&fields, &super::PKEY_Photo_FocalLength).as_deref(), Some("14.3 mm"));
        assert_eq!(super::focal_length(18.5).as_deref(), Some("18.5 mm"));
        assert_eq!(super::focal_length(160.0).as_deref(), Some("160 mm"));
        for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(super::focal_length(invalid), None);
        }
    }

    /// A JPEG's title and tags are written and read back; a text file has nothing to write.
    #[test]
    fn descriptive_fields_are_written_into_the_file() {
        use super::{Editable, editable, set_editable};
        let dir = std::env::temp_dir().join(format!("rf-props-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jpg = dir.join("a.jpg");
        image::RgbImage::from_pixel(8, 8, image::Rgb([200, 80, 20])).save(&jpg).unwrap();
        let was = editable(&jpg).expect("a JPEG has writable properties");
        assert_eq!(was, Editable::default());
        let new = Editable { title: "Gün batımı".into(), tags: "tatil; deniz".into(), comment: "ilk deneme".into(), ..Default::default() };
        set_editable(&jpg, &was, &new).unwrap();
        let now = editable(&jpg).unwrap();
        assert_eq!((now.title.as_str(), now.tags.as_str(), now.comment.as_str()), ("Gün batımı", "tatil; deniz", "ilk deneme"));
        // an emptied field is removed; the others stay
        set_editable(&jpg, &now, &Editable { title: String::new(), ..now.clone() }).unwrap();
        let last = editable(&jpg).unwrap();
        assert_eq!((last.title.as_str(), last.tags.as_str()), ("", "tatil; deniz"));
        // still a picture
        assert_eq!(image::image_dimensions(&jpg).unwrap(), (8, 8));
        let txt = dir.join("a.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert_eq!(editable(&txt), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_dimensions() {
        let jpg = std::fs::read_dir(r"C:\Windows\Web\Wallpaper\Windows")
            .ok()
            .and_then(|mut d| d.find_map(|e| e.ok().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jpg"))));
        if let Some(p) = jpg {
            let props = super::media_props(&p);
            assert!(props.iter().any(|(l, _)| *l == "Boyutlar"), "{props:?}");
        }
    }
}
