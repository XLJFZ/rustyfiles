use std::io::Read;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RATING: (&str, &str) = ("http://ns.adobe.com/xap/1.0/", "Rating");

pub(crate) const CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";

pub(crate) fn property<'a>(doc: &'a roxmltree::Document<'_>, key: (&str, &str)) -> Result<Option<&'a str>, ()> {
    let root = doc.root_element();
    let rdf = if root.has_tag_name((RDF, "RDF")) {
        root
    } else {
        let mut packets = root.children().filter(|n| n.has_tag_name((RDF, "RDF")));
        let first = packets.next().ok_or(())?;
        if packets.next().is_some() { return Err(()); }
        first
    };
    let mut value = None;
    for desc in rdf.children().filter(|n| n.has_tag_name((RDF, "Description"))) {
        if desc.attribute((RDF, "about")).is_some_and(|s| !s.is_empty()) { continue; }
        if let Some(v) = desc.attribute(key) && value.replace(v).is_some() { return Err(()); }
        for child in desc.children().filter(|n| n.has_tag_name(key)) {
            if child.children().count() != 1 || value.replace(child.text().ok_or(())?).is_some() { return Err(()); }
        }
    }
    Ok(value.map(str::trim))
}

pub(crate) fn rating(doc: &roxmltree::Document<'_>) -> Option<i8> {
    property(doc, RATING).ok()??.parse().ok().filter(|n| (-1..=5).contains(n))
}

fn metadata<T>(doc: &roxmltree::Document<'_>, raw: &str, jpeg: bool, read: impl Fn(&roxmltree::Document<'_>) -> T) -> Option<T> {
    // A JPEG export can share the stem. Require an explicit RAW filename
    // in that case, and never accept a conflicting or repeated filename.
    match property(doc, (CRS, "RawFileName")).ok()? {
        Some(name) if name.to_lowercase() != raw.to_lowercase() => return None,
        None if jpeg => return None,
        _ => {}
    }
    Some(read(doc))
}

pub(crate) fn xmp_rating(xml: &str) -> Option<i8> {
    let options = roxmltree::ParsingOptions { nodes_limit: 32_768, ..Default::default() };
    rating(&roxmltree::Document::parse_with_options(xml, options).ok()?)
}

// Lightroom can put tens of MiB of masks after a short description. Parse
// just the opening element in its original namespace context when the full
// document exceeds our limits. Never search mask history for rating strings.
fn header(bytes: &[u8]) -> Option<String> {
    let tag = b"<rdf:Description";
    let start = bytes.windows(tag.len()).position(|s| s == tag)?;
    // A single mask attribute may extend past the entire read budget.
    // Close only after a complete quoted attribute, never inside its value.
    let mut quote = None;
    let mut end = None;
    for (i, &byte) in bytes.iter().enumerate().skip(start + tag.len()) {
        match (quote, byte) {
            (None, b'>' | b'/') => break,
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(q), b) if q == b => {
                end = Some(i + 1);
                quote = None;
            }
            _ => {}
        }
    }
    let head = std::str::from_utf8(&bytes[..end?]).ok()?;
    Some(format!("{head}/></rdf:RDF></x:xmpmeta>"))
}

// Lightroom stores lookup tables as enormous attributes before HasSettings
// and RawFileName. Keep only the opening tag and skip the quoted payloads.
// Never splice an arbitrary file tail into the description: it can be history.
fn compact_header(input: impl Read) -> Option<Vec<u8>> {
    use std::io::{BufRead, BufReader};
    let mut reader = BufReader::with_capacity(64 << 10, input.take(128 << 20));
    let mut out = Vec::new();
    let mut quote = None;
    let mut description = false;
    while out.len() < 64 << 10 {
        let mut byte = [0];
        reader.read_exact(&mut byte).ok()?;
        let b = byte[0];
        out.push(b);
        if let Some(q) = quote {
            if b == q { quote = None; }
            continue;
        }
        match b {
            b'"' | b'\'' => {
                let name = out.strip_suffix(b"=\"").and_then(|s| s.rsplit(u8::is_ascii_whitespace).next());
                let table = name.and_then(|n| n.strip_prefix(b"crs:Table_").or_else(|| n.strip_prefix(b"crss:Table_")));
                if description && table.is_some_and(|id| id.len() == 32 && id.iter().all(u8::is_ascii_hexdigit)) {
                    reader.skip_until(b'"').ok()?;
                    out.push(b'"');
                } else {
                    quote = Some(b);
                }
            }
            b'n' if out.ends_with(b"<rdf:Description") => description = true,
            b'>' if description => return Some(out),
            _ => {}
        }
    }
    None
}

pub(crate) fn for_raw<T>(file: std::fs::File, raw: &std::path::Path, jpeg: bool,
    read: impl Fn(&roxmltree::Document<'_>) -> T) -> Option<T> {
    let name = raw.file_name()?.to_str()?;
    let from_header = |bytes: &[u8]| {
        let xml = header(bytes)?;
        metadata(&roxmltree::Document::parse(&xml).ok()?, name, jpeg, &read)
    };
    let size = file.metadata().ok()?.len();
    // Lightroom may place RawFileName after several MiB of table data.
    // Only spend the larger budget when needed to disambiguate a JPEG.
    let limit = if jpeg { 8 << 20 } else { 2 << 20 };
    let large = size > limit;
    let mut bytes = Vec::new();
    if large {
        let mut file = file;
        (&mut file).take(64 << 10).read_to_end(&mut bytes).ok()?;
        // Only read beyond the prefix for the known table layout.
        if size <= 128 << 20 && bytes.windows(7).any(|s| s == b":Table_")
            && let Some(compact) = compact_header(bytes.as_slice().chain(file))
        {
            return from_header(&compact);
        }
        return from_header(&bytes);
    }
    file.take(limit).read_to_end(&mut bytes).ok()?;
    let xml = std::str::from_utf8(&bytes).ok()?;
    let options = roxmltree::ParsingOptions { nodes_limit: 32_768, ..Default::default() };
    match roxmltree::Document::parse_with_options(xml, options) {
        Ok(doc) => metadata(&doc, name, jpeg, &read),
        Err(roxmltree::Error::NodesLimitReached) => from_header(&bytes),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_rating(bytes: &[u8]) -> Option<i8> {
        xmp_rating(&header(bytes)?)
    }

    #[test]
    fn tables_can_span_buffers_but_history_is_not_a_current_adjustment() {
        let xml = format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="{RDF}">
            <rdf:Description xmlns:crs="{CRS}" xmlns:crss="urn:s" xmlns:m="{}" m:Rating="2"
            crss:Table_0123456789ABCDEF0123456789ABCDEF="{}"
            crs:Table_0123456789ABCDEF0123456789ABCDEF="{}" crs:HasSettings="True" crs:RawFileName="a.nef">
            <rdf:Description crs:HasSettings="False"/></rdf:Description></rdf:RDF></x:xmpmeta>"#,
            RATING.0, "x".repeat(70000), "y".repeat(70000));
        let compact = compact_header(xml.as_bytes()).unwrap();
        assert!(compact.len() < 1024);
        let packet = header(&compact).unwrap();
        let doc = roxmltree::Document::parse(&packet).unwrap();
        assert_eq!(metadata(&doc, "A.NEF", true, rating), Some(Some(2)));
        assert_eq!(metadata(&doc, "other.nef", false, rating), None);
        assert_eq!(property(&doc, (CRS, "HasSettings")), Ok(Some("True")));
        assert!(compact_header(&xml.as_bytes()[..80000]).is_none());
        assert!(compact_header(xml.replace("crss:Table_", "other_").as_bytes()).is_none());
    }

    #[test]
    fn only_a_named_raw_can_share_a_stem_with_a_jpeg() {
        let read = |attrs: &str, jpeg| {
            let xml = format!(r#"<rdf:RDF xmlns:rdf="{RDF}" xmlns:m="{}" xmlns:c="{CRS}"><rdf:Description m:Rating="4" {attrs}/></rdf:RDF>"#, RATING.0);
            metadata(&roxmltree::Document::parse(&xml).unwrap(), "a.NEF", jpeg, rating)
        };
        assert!(read("", true).is_none());
        assert!(read("c:RawFileName='b.nef'", false).is_none());
        assert_eq!(read("c:RawFileName='A.nef'", true).unwrap(), Some(4));
    }

    #[test]
    fn a_large_mask_does_not_hide_the_rating_in_the_header() {
        let head = format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="{RDF}">
            <rdf:Description xmlns:m="{}" m:Rating="4" note="{}"><mask>"#, RATING.0, "a".repeat(18000));
        assert_eq!(header_rating(head.as_bytes()), Some(4));
        assert_eq!(header_rating(head.replace(RATING.0, "urn:other").as_bytes()), None);
        assert_eq!(header_rating(head.replace("note=", "rdf:about='other' note=").as_bytes()), None);
        assert_eq!(header_rating(&head.as_bytes()[..1000]), Some(4));
        assert_eq!(header_rating(&head.as_bytes()[..head.find("4\"").unwrap()]), None);
    }

    #[test]
    fn ignore_nested_and_conflicting_ratings() {
        let packet = |s: &str| format!(r#"<rdf:RDF xmlns:rdf="{RDF}" xmlns:m="{}"><rdf:Description>{s}</rdf:Description></rdf:RDF>"#, RATING.0);
        assert_eq!(xmp_rating(&packet("<m:Rating>-1</m:Rating>")), Some(-1));
        assert_eq!(xmp_rating(&packet("<m:Rating>0</m:Rating>")), Some(0));
        assert_eq!(xmp_rating(&packet("<m:Rating>5</m:Rating><m:Rating>3</m:Rating>")), None);
        assert_eq!(xmp_rating(&packet("<rdf:RDF><rdf:Description m:Rating='4'/></rdf:RDF>")), None);
    }
}
