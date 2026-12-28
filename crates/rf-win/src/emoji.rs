use std::collections::HashSet;
use windows::core::w;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
};

/// Query the face itself so fallback fonts cannot mask a missing emoji.
/// None leaves the panel usable if the system font collection is unavailable.
pub fn mapped(characters: impl Iterator<Item = char>) -> Option<HashSet<char>> {
    let mut points: Vec<u32> = characters.map(u32::from).collect();
    points.sort_unstable();
    points.dedup();
    let mut glyphs = vec![0u16; points.len()];
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut collection = None;
        factory.GetSystemFontCollection(&mut collection, false).ok()?;
        let collection = collection?;
        let mut index = 0;
        let mut exists = Default::default();
        collection.FindFamilyName(w!("Segoe UI Emoji"), &mut index, &mut exists).ok()?;
        if !exists.as_bool() { return None; }
        let family = collection.GetFontFamily(index).ok()?;
        let font = family.GetFirstMatchingFont(
            DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
        ).ok()?;
        let face = font.CreateFontFace().ok()?;
        face.GetGlyphIndices(points.as_ptr(), points.len() as u32, glyphs.as_mut_ptr()).ok()?;
    }
    Some(points.into_iter().zip(glyphs).filter(|&(_, glyph)| glyph != 0)
        .filter_map(|(point, _)| char::from_u32(point)).collect())
}
