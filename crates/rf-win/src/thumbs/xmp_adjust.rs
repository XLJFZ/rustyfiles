//! Approximate global edits on the camera's sRGB preview. The sidecar does not
//! supply the original sensor data, Adobe profiles, masks or rendering engine.
use super::Bgra;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";

pub(super) fn settings(xml: &str) -> Option<[f32; 4]> {
    let options = roxmltree::ParsingOptions { nodes_limit: 65536, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(xml, options).ok()?;
    // Only the document's own description. Nested snapshots and masks can
    // contain the same property names with entirely different values.
    let root = doc.root_element();
    let rdf = if root.has_tag_name((RDF, "RDF")) {
        root
    } else {
        let mut packets = root.children().filter(|n| n.has_tag_name((RDF, "RDF")));
        let packet = packets.next()?;
        if packets.next().is_some() {
            return None;
        }
        packet
    };
    let mut descriptions = rdf.children().filter(|n| n.has_tag_name((RDF, "Description")));
    let desc = descriptions.next()?;
    if descriptions.next().is_some() || desc.attribute((RDF, "about")).is_some_and(|s| !s.is_empty()) {
        return None;
    }
    let property = |name: &str| {
        let mut value = desc.attribute((CRS, name));
        for node in desc.children().filter(|n| n.has_tag_name((CRS, name))) {
            if value.is_some() || node.children().count() != 1 {
                return None;
            }
            value = Some(node.text()?);
        }
        Some(value.map(str::trim))
    };
    if property("HasSettings")?.is_some_and(|s| !s.eq_ignore_ascii_case("true") && s != "1") {
        return None;
    }
    let slider = |name, limit| {
        let v = property(name)?.unwrap_or("0").parse::<f32>().ok()?;
        (v.abs() <= limit).then_some(v)
    };
    let values = [slider("Exposure2012", 5.)?, slider("Contrast2012", 100.)?,
        slider("Saturation", 100.)?, slider("Vibrance", 100.)?];
    (values != [0.; 4]).then_some(values)
}

#[cfg(test)]
pub(super) fn adjust(image: &mut Bgra, xml: &str) -> bool {
    let Some(values) = settings(xml) else { return false };
    apply(image, values);
    true
}

pub(super) fn apply(image: &mut Bgra, [ev, contrast, saturation, vibrance]: [f32; 4]) {
    // Exposure in linear light, contrast around mid-grey in display space.
    // Build once per image so the inner loop only needs three lookups.
    let gain = ev.exp2();
    let tone: [f32; 256] = std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        let linear = if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
        let y = (linear * gain).min(1.);
        let s = if y <= 0.0031308 { y * 12.92 } else { 1.055 * y.powf(1. / 2.4) - 0.055 };
        (s + (s - 0.5) * s * (1. - s) * (contrast / 50.)) * 255.
    });
    for pixel in image.data.chunks_exact_mut(4) {
        let [b, g, r] = [pixel[0], pixel[1], pixel[2]].map(|c| tone[c as usize]);
        let grey = r * 0.2126 + g * 0.7152 + b * 0.0722;
        // Give already vivid colours less of the vibrance adjustment.
        let spread = (r.max(g).max(b) - r.min(g).min(b)) / 255.;
        let scale = (1. + saturation / 100.) * (1. + vibrance / 100. * (1. - spread));
        for (channel, v) in pixel[..3].iter_mut().zip([b, g, r]) {
            *channel = (grey + (v - grey) * scale).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(attrs: &str, body: &str) -> String {
        format!(r#"<r:RDF xmlns:r="{RDF}" xmlns:c="{CRS}"><r:Description {attrs}>{body}</r:Description></r:RDF>"#)
    }

    #[test]
    fn exposure_doubles_linear_light_and_keeps_alpha() {
        let mut image = Bgra { width: 1, height: 1, data: vec![0, 128, 240, 123] };
        assert!(adjust(&mut image, &packet("c:HasSettings='True'", "<c:Exposure2012>+1.00</c:Exposure2012>")));
        assert_eq!(image.data, [0, 176, 255, 123]);
    }

    #[test]
    fn colour_sliders_respect_bgra_order_and_neutral_greys() {
        let mut image = Bgra { width: 1, height: 1, data: vec![0, 0, 255, 255] };
        assert!(adjust(&mut image, &packet("c:Saturation='-100' c:Vibrance='+75'", "")));
        assert_eq!(image.data, [54, 54, 54, 255]);
        assert!(adjust(&mut image, &packet("c:Contrast2012='+50'", "")));
        assert!(image.data[0] < 54 && image.data[0] == image.data[2]);
        image.data = vec![80, 90, 100, 255];
        assert!(adjust(&mut image, &packet("c:Vibrance='50'", "")));
        assert!(image.data[0] < 80 && image.data[2] > 100);
    }

    #[test]
    fn invalid_or_ambiguous_edits_leave_the_preview_alone() {
        let mut image = Bgra { width: 1, height: 1, data: vec![1, 2, 3, 4] };
        for xml in [
            packet("c:Exposure2012='1'", "<c:Exposure2012>2</c:Exposure2012>"),
            packet("c:Exposure2012='1'", "</r:Description><r:Description>"),
            packet("c:Exposure2012='1' c:HasSettings='False'", ""),
            packet("c:Contrast2012='101' c:Saturation='60'", ""),
            packet("c:Exposure2012='NaN'", ""),
            packet("c:Exposure2012='0'", "<c:Snapshots><r:Description c:Exposure2012='3'/></c:Snapshots>"),
            packet("xmlns:x='http://ns.adobe.com/xap/1.0/' x:Rating='5' x:Saturation='1'", ""),
            String::from("<invalid"),
        ] {
            assert!(!adjust(&mut image, &xml));
            assert_eq!(image.data, [1, 2, 3, 4]);
        }
    }
}
