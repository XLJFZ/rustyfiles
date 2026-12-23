//! Ratings for the preview's existing background property request. Windows uses a percentage,
//! while Bridge can keep a different rating for a RAW original in a neighbouring XMP file.

use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

use crate::xmp_rating::xmp_rating;

fn windows_stars(rating: u32) -> Option<u32> {
    match rating {
        RATING_ONE_STAR_MIN..=RATING_ONE_STAR_MAX => Some(1),
        RATING_TWO_STARS_MIN..=RATING_TWO_STARS_MAX => Some(2),
        RATING_THREE_STARS_MIN..=RATING_THREE_STARS_MAX => Some(3),
        RATING_FOUR_STARS_MIN..=RATING_FOUR_STARS_MAX => Some(4),
        RATING_FIVE_STARS_MIN..=RATING_FIVE_STARS_MAX => Some(5),
        _ => None,
    }
}

fn shell_rating(store: &IPropertyStore) -> Option<u32> {
    let number = |key: &windows::Win32::Foundation::PROPERTYKEY| {
        let value = unsafe { store.GetValue(key) }.ok()?;
        u32::try_from(&value).ok()
    };
    number(&PKEY_Rating).and_then(windows_stars).or_else(|| number(&PKEY_SimpleRating).filter(|n| (1..=5).contains(n)))
}

// The property worker has no folder listing. Only when an XMP exists, ask
// Windows for stem.* and reject incomplete searches or ambiguous groups.
// A neighbouring JPEG requires an explicit crs:RawFileName in the XMP.
fn jpeg_companion(raw: &Path) -> Option<bool> {
    use windows::Win32::Foundation::ERROR_NO_MORE_FILES;
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, FindNextFileW, WIN32_FIND_DATAW};
    use windows::core::PCWSTR;
    use crate::wide::{from_wide, long_path};
    use rf_core::attrs;

    let stem = raw.file_stem()?.to_str()?.to_lowercase();
    let raw_ext = rf_convert::ext_of(raw);
    let pattern = long_path(&raw.with_extension("*"));
    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe { FindFirstFileW(PCWSTR(pattern.as_ptr()), &mut data) }.ok()?;
    let (mut owner, mut xmp, mut acr, mut jpeg) = (false, false, false, false);
    let result = loop {
        let name = from_wide(&data.cFileName);
        let path = Path::new(&name);
        // Wildcards can also match a short name or an extra extension.
        if data.dwFileAttributes & attrs::DIRECTORY == 0
            && path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.to_lowercase() == stem)
        {
            if data.dwFileAttributes & attrs::REPARSE_POINT != 0 { break None; }
            match rf_convert::ext_of(path).as_str() {
                ext if ext == raw_ext && !owner => owner = true,
                "xmp" if !xmp => xmp = true,
                "acr" if !acr => acr = true,
                "jpg" | "jpeg" if !jpeg => jpeg = true,
                _ => break None,
            }
        }
        if let Err(e) = unsafe { FindNextFileW(handle, &mut data) } {
            break (e.code() == ERROR_NO_MORE_FILES.to_hresult() && owner && xmp).then_some(jpeg);
        }
    };
    unsafe { let _ = FindClose(handle); }
    result
}

#[derive(Default, PartialEq)]
struct Details {
    rating: Option<i8>,
    label: Option<String>,
    settings: Option<bool>,
    crop: Option<bool>,
}

fn details(doc: &roxmltree::Document<'_>) -> Details {
    use crate::xmp_rating::{CRS, property, rating};
    let flag = |name| match property(doc, (CRS, name)).ok()?? {
        s if s == "1" || s.eq_ignore_ascii_case("true") => Some(true),
        s if s == "0" || s.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    };
    let label = property(doc, ("http://ns.adobe.com/xap/1.0/", "Label")).ok().flatten()
        .filter(|s| !s.is_empty() && s.chars().count() <= 128 && !s.contains(char::is_control))
        .map(str::to_owned);
    Details { rating: rating(doc), label, settings: flag("HasSettings"), crop: flag("HasCrop") }
}

fn packet(path: &Path, raw: Option<&Path>) -> Option<Details> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || crate::propcols::is_online_only(meta.file_attributes()) {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    if let Some(raw) = raw {
        return crate::xmp_rating::for_raw(file, raw, jpeg_companion(raw)?, details);
    }
    let limit = 256 << 10;
    let mut bytes = Vec::new();
    (&mut file).take(limit).read_to_end(&mut bytes).ok()?;
    let ext = rf_convert::ext_of(path);
    // RAW edit flags and labels belong to the verified sidecar. Its embedded
    // preview may describe a previous edit, so only use it for fallback stars.
    let exported = matches!(ext.as_str(), "jpg" | "jpeg" | "jfif" | "tif" | "tiff");
    let head = embedded(&bytes, exported);
    if head.as_ref().is_some_and(|d| d.rating.is_some()) {
        return head;
    }
    // Lightroom can place metadata after the image. Match the sidebar's
    // read bounds without ever scanning the intervening strips of a large TIFF.
    if bytes.len() < limit as usize {
        return head;
    }
    match ext.as_str() {
        "tif" | "tiff" => {
            file.seek(SeekFrom::End(-(limit as i64))).ok()?;
            bytes.clear();
            file.take(limit).read_to_end(&mut bytes).ok()?;
        }
        "avif" | "heic" | "heif" if meta.len() <= 4 << 20 => {
            file.take((4 << 20) - limit).read_to_end(&mut bytes).ok()?;
        }
        _ => return head,
    }
    embedded(&bytes, exported).or(head)
}

fn embedded(mut rest: &[u8], exported: bool) -> Option<Details> {
    let mut fallback = None;
    // An AVIF may carry a short XMP packet before the one with the photo's rating.
    let end = b"</x:xmpmeta>";
    while let Some(start) = rest.windows(10).position(|w| w == b"<x:xmpmeta") {
        let packet = &rest[start..];
        let Some(pos) = packet.windows(end.len()).position(|w| w == end) else { break };
        let len = pos + end.len();
        rest = &packet[len..];
        let Ok(xml) = std::str::from_utf8(&packet[..len]) else { continue };
        if !exported {
            if let Some(stars) = xmp_rating(xml) {
                return Some(Details { rating: Some(stars), ..Default::default() });
            }
            continue;
        }
        let options = roxmltree::ParsingOptions { nodes_limit: 32_768, ..Default::default() };
        if let Ok(doc) = roxmltree::Document::parse_with_options(xml, options) {
            let d = details(&doc);
            if d.rating.is_some() { return Some(d); }
            if d != Details::default() && fallback.is_none() { fallback = Some(d); }
        }
    }
    fallback
}

fn display_rating(xmp: Option<i8>, shell: impl FnOnce() -> Option<u32>) -> Option<String> {
    // The property store can lag behind Lightroom edits. Explicit XMP values
    // win even when a photo has been rejected or its stars have been cleared.
    match xmp.or_else(|| shell().map(|n| n as i8))? {
        -1 => Some("✕".into()),
        0 => Some("☆☆☆☆☆".into()),
        n @ 1..=5 => Some("★".repeat(n as usize)),
        _ => None,
    }
}

pub(super) fn rows(path: &Path, store: Option<&IPropertyStore>) -> Vec<(&'static str, String)> {
    let ext = rf_convert::ext_of(path);
    let local_picture = (rf_convert::is_picture(&ext) || matches!(ext.as_str(), "psb" | "pdd" | "jfif"))
        && !crate::drives::is_network_path(path);
    // A JPEG exported beside a NEF with the same stem must not inherit the NEF's rating.
    let sidecar = local_picture && rf_convert::is_camera_raw(&ext);
    let mut data = if sidecar { packet(&path.with_extension("xmp"), Some(path)) } else { None }.unwrap_or_default();
    if local_picture && data.rating.is_none() {
        if let Some(embedded) = packet(path, None) {
            if sidecar { data.rating = embedded.rating; } else { data = embedded; }
        }
    }
    let mut out = Vec::new();
    if let Some(stars) = display_rating(data.rating, || store.and_then(shell_rating)) {
        out.push(("Derecelendirme", stars));
    }
    if let Some(label) = data.label {
        out.push(("Adobe etiketi", label));
    }
    // Missing flags are unknown. Keep explicit negatives separate from absent metadata.
    for (label, flag) in [("Camera Raw ayarları", data.settings), ("Camera Raw kırpması", data.crop)] {
        if let Some(value) = flag {
            out.push((label, if value { "✓" } else { "✗" }.into()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stars(path: &Path, store: Option<&IPropertyStore>) -> Option<String> {
        rows(path, store).into_iter().find(|(key, _)| *key == "Derecelendirme").map(|(_, value)| value)
    }

    #[test]
    fn shell_ratings_use_the_windows_cutoffs() {
        for (lo, hi, stars) in [(1, 12, 1), (13, 37, 2), (38, 62, 3), (63, 87, 4), (88, 99, 5)] {
            assert_eq!(windows_stars(lo), Some(stars));
            assert_eq!(windows_stars(hi), Some(stars));
        }
        assert_eq!(windows_stars(0), None);
        assert_eq!(windows_stars(100), None);
    }

    fn xmp(description: &str) -> String {
        format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:xmp="http://ns.adobe.com/xap/1.0/">
            <rdf:Description {description}</rdf:RDF></x:xmpmeta>"#)
    }

    #[test]
    fn exported_labels_and_edit_flags_are_independent_of_stars() {
        let xml = xmp(r#"xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/" c:HasSettings="False" c:HasCrop="1"><xmp:Label> 选择 </xmp:Label></rdf:Description>"#);
        let d = embedded(xml.as_bytes(), true).unwrap();
        assert_eq!((d.rating, d.settings, d.crop), (None, Some(false), Some(true)));
        assert_eq!(d.label.as_deref(), Some("选择"));
        assert!(embedded(xml.as_bytes(), false).is_none());
        let xml = xmp(r#"xmp:Rating="3" xmp:Label="Red"><xmp:Label>Blue</xmp:Label></rdf:Description>"#);
        let d = embedded(xml.as_bytes(), true).unwrap();
        assert_eq!((d.rating, d.settings, d.crop, d.label), (Some(3), None, None, None));
        assert!(embedded(xmp(r#"xmp:Label="A&#10;B"/>"#).as_bytes(), true).is_none());
    }

    #[test]
    fn only_the_xmp_rating_is_read() {
        assert_eq!(xmp_rating(&xmp(r#"xmp:Rating="4"/>"#)), Some(4));
        assert_eq!(xmp_rating(&xmp("><xmp:Rating> 2 </xmp:Rating></rdf:Description>")), Some(2));
        assert_eq!(xmp_rating(&xmp(r#"Rating="4"/>"#)), None);
        assert_eq!(xmp_rating(&xmp(r#"xmp:Rating="6"/>"#)), None);
        assert_eq!(xmp_rating(&xmp(r#"xmp:Rating="-1"/>"#)), Some(-1));
    }

    #[test]
    fn explicit_ratings_override_stale_shell_stars() {
        assert_eq!(display_rating(Some(3), || Some(5)).as_deref(), Some("★★★"));
        assert_eq!(display_rating(Some(-1), || Some(5)).as_deref(), Some("✕"));
        assert_eq!(display_rating(Some(0), || Some(5)).as_deref(), Some("☆☆☆☆☆"));
        assert_eq!(display_rating(None, || Some(5)).as_deref(), Some("★★★★★"));
        assert_eq!(display_rating(None, || None), None);
    }

    #[test]
    fn sidecar_overrides_only_the_raw_even_without_a_property_handler() {
        let dir = std::env::temp_dir().join(format!("rf-ratings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("photo.NEF");
        let jpg = dir.join("photo.jpg");
        let sidecar = dir.join("photo.xmp");
        let unrated = xmp("/>");
        let embedded = [unrated.as_bytes(), b"\xff\0".as_slice(), xmp(r#"xmp:Rating="3"/>"#).as_bytes(), b"\0\xff"].concat();
        std::fs::write(&raw, &embedded).unwrap();
        std::fs::write(&sidecar, xmp(r#"xmp:Rating="5"/>"#)).unwrap();
        assert_eq!(stars(&raw, None).as_deref(), Some("★★★★★"));
        std::fs::write(&jpg, &embedded).unwrap();
        assert_eq!(stars(&raw, None).as_deref(), Some("★★★"));
        let named = xmp(r#"xmlns:c="http://ns.adobe.com/camera-raw-settings/1.0/" c:RawFileName="photo.nef" xmp:Rating="5"/>"#);
        std::fs::write(&sidecar, &named).unwrap();
        assert_eq!(stars(&raw, None).as_deref(), Some("★★★★★"));
        assert_eq!(stars(&jpg, None).as_deref(), Some("★★★"));
        std::fs::write(dir.join("photo.cr3"), &embedded).unwrap();
        assert_eq!(stars(&raw, None).as_deref(), Some("★★★"));
        std::fs::remove_file(dir.join("photo.cr3")).unwrap();
        std::fs::remove_file(&jpg).unwrap();
        std::fs::write(&sidecar, xmp(r#"xmp:Rating="0"/>"#)).unwrap();
        assert_eq!(stars(&raw, None).as_deref(), Some("☆☆☆☆☆"));
        std::fs::write(&sidecar, b"<truncated").unwrap();
        assert_eq!(stars(&raw, None).as_deref(), Some("★★★"));
        let mut tail = vec![0; 512 << 10];
        tail.extend_from_slice(&embedded);
        for ext in ["tif", "avif", "heif", "heic"] {
            let path = raw.with_extension(ext);
            std::fs::write(&path, &tail).unwrap();
            assert_eq!(stars(&path, None).as_deref(), Some("★★★"));
        }
        let jxl = raw.with_extension("jxl");
        std::fs::write(&jxl, &embedded).unwrap();
        assert_eq!(stars(&jxl, None).as_deref(), Some("★★★"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
