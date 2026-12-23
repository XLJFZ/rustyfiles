use std::io::Read;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RATING: (&str, &str) = ("http://ns.adobe.com/xap/1.0/", "Rating");

fn rating(doc: &roxmltree::Document<'_>) -> Option<i8> {
    let root = doc.root_element();
    let rdf = if root.has_tag_name((RDF, "RDF")) {
        root
    } else {
        let mut packets = root.children().filter(|n| n.has_tag_name((RDF, "RDF")));
        let first = packets.next()?;
        if packets.next().is_some() { return None; }
        first
    };
    let mut value = None;
    for desc in rdf.children().filter(|n| n.has_tag_name((RDF, "Description"))) {
        if desc.attribute((RDF, "about")).is_some_and(|s| !s.is_empty()) { continue; }
        if let Some(v) = desc.attribute(RATING) && value.replace(v).is_some() { return None; }
        for child in desc.children().filter(|n| n.has_tag_name(RATING)) {
            if child.children().count() != 1 || value.replace(child.text()?).is_some() { return None; }
        }
    }
    value?.trim().parse().ok().filter(|n| (-1..=5).contains(n))
}

pub(crate) fn xmp_rating(xml: &str) -> Option<i8> {
    let options = roxmltree::ParsingOptions { nodes_limit: 32_768, ..Default::default() };
    rating(&roxmltree::Document::parse_with_options(xml, options).ok()?)
}

// Lightroom can put tens of MiB of masks after a short description. Parse
// just the opening element in its original namespace context when the full
// document exceeds our limits. Never search mask history for rating strings.
fn header_rating(bytes: &[u8]) -> Option<i8> {
    let bytes = &bytes[..bytes.len().min(64 << 10)];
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
    let xml = format!("{head}/></rdf:RDF></x:xmpmeta>");
    xmp_rating(&xml)
}

pub(crate) fn sidecar(file: std::fs::File) -> Option<i8> {
    let size = file.metadata().ok()?.len();
    let large = size > 2 << 20;
    let mut bytes = Vec::new();
    file.take(if large { 64 << 10 } else { 2 << 20 }).read_to_end(&mut bytes).ok()?;
    if large { return header_rating(&bytes); }
    let xml = std::str::from_utf8(&bytes).ok()?;
    let options = roxmltree::ParsingOptions { nodes_limit: 32_768, ..Default::default() };
    match roxmltree::Document::parse_with_options(xml, options) {
        Ok(doc) => rating(&doc),
        Err(roxmltree::Error::NodesLimitReached) => header_rating(&bytes),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
