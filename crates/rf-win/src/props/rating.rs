//! Ratings for the preview's existing background property request. Windows uses a percentage,
//! while Bridge can keep a different rating for a RAW original in a neighbouring XMP file.

use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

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

fn xmp_rating(xml: &str) -> Option<u32> {
    const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
    const RATING: (&str, &str) = ("http://ns.adobe.com/xap/1.0/", "Rating");
    let options = roxmltree::ParsingOptions { nodes_limit: 32_768, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml, options).ok()?;
    let value = doc.descendants().filter(|n| n.has_tag_name((RDF, "RDF"))).flat_map(|n| n.children())
        .filter(|n| n.has_tag_name((RDF, "Description")))
        .find_map(|n| n.attribute(RATING).or_else(|| n.children().find(|c| c.has_tag_name(RATING))?.text()))?;
    // An explicit zero (unrated) or -1 (rejected) in a sidecar supersedes any older stars in the RAW.
    match value.trim().parse::<i32>().ok()? {
        -1 | 0 => Some(0),
        n @ 1..=5 => Some(n as u32),
        _ => None,
    }
}

fn packet(path: &Path, sidecar: bool) -> Option<u32> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || crate::propcols::is_online_only(meta.file_attributes()) {
        return None;
    }
    // Read only the front of the photo. Never scan an entire large RAW for a missing rating.
    let mut bytes = Vec::new();
    let limit = if sidecar { 2 << 20 } else { 256 << 10 };
    std::fs::File::open(path).ok()?.take(limit).read_to_end(&mut bytes).ok()?;
    if sidecar {
        return xmp_rating(std::str::from_utf8(&bytes).ok()?);
    }
    // An AVIF may carry a short XMP packet before the one with the photo's rating.
    let mut rest = bytes.as_slice();
    let end = b"</x:xmpmeta>";
    while let Some(start) = rest.windows(10).position(|w| w == b"<x:xmpmeta") {
        let packet = &rest[start..];
        let len = packet.windows(end.len()).position(|w| w == end)? + end.len();
        if let Some(stars) = std::str::from_utf8(&packet[..len]).ok().and_then(xmp_rating) {
            return Some(stars);
        }
        rest = &packet[len..];
    }
    None
}

pub(super) fn stars(path: &Path, store: Option<&IPropertyStore>) -> Option<String> {
    let ext = rf_convert::ext_of(path);
    let local_picture = rf_convert::is_picture(&ext) && !crate::drives::is_network_path(path);
    // A JPEG exported beside a NEF with the same stem must not inherit the NEF's rating.
    let sidecar = local_picture && rf_convert::is_camera_raw(&ext);
    let count = (if sidecar { packet(&path.with_extension("xmp"), true) } else { None })
        .or_else(|| store.and_then(shell_rating))
        .or_else(|| if local_picture { packet(path, false) } else { None })?;
    (count > 0).then(|| "★".repeat(count as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn only_the_xmp_rating_is_read() {
        assert_eq!(xmp_rating(&xmp(r#"xmp:Rating="4"/>"#)), Some(4));
        assert_eq!(xmp_rating(&xmp("><xmp:Rating> 2 </xmp:Rating></rdf:Description>")), Some(2));
        assert_eq!(xmp_rating(&xmp(r#"Rating="4"/>"#)), None);
        assert_eq!(xmp_rating(&xmp(r#"xmp:Rating="6"/>"#)), None);
        assert_eq!(xmp_rating(&xmp(r#"xmp:Rating="-1"/>"#)), Some(0));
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
        std::fs::write(&jpg, &embedded).unwrap();
        std::fs::write(&sidecar, xmp(r#"xmp:Rating="5"/>"#)).unwrap();
        assert_eq!(stars(&raw, None).as_deref(), Some("★★★★★"));
        assert_eq!(stars(&jpg, None).as_deref(), Some("★★★"));
        std::fs::write(&sidecar, xmp(r#"xmp:Rating="0"/>"#)).unwrap();
        assert_eq!(stars(&raw, None), None);
        std::fs::write(&sidecar, b"<truncated").unwrap();
        assert_eq!(stars(&raw, None).as_deref(), Some("★★★"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
