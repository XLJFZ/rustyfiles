//! One line of text as a mask: how much each pixel is covered. For a picture that is made off the window (what follows the pointer in a
//! drag); everything on a window is drawn by GPUI.

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_RTLREADING,
    DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FONT_WEIGHT, FW_NORMAL, FW_SEMIBOLD, GdiFlush, GetTextFaceW, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};

/// Makes fonts that are not installed (the ones the program carries) known to [`line`], for this process only and until it ends. GPUI's
/// own list of them is DirectWrite's, which GDI does not see: the letters came out in another font.
pub fn add_fonts<'a>(faces: impl IntoIterator<Item = &'a [u8]>) {
    for face in faces {
        let mut count = 0u32;
        // SAFETY: Windows copies the bytes, which are readable for the length given.
        let added = unsafe { windows::Win32::Graphics::Gdi::AddFontMemResourceEx(face.as_ptr().cast(), face.len() as u32, None, &raw mut count) };
        if added.is_invalid() {
            log::warn!("a font of {} bytes could not be added for drawing off the window", face.len());
        }
    }
}

/// `text` in the middle of a `size` picture, letters `font_px` high: one byte per pixel, 0 = nothing there, 255 = covered. The letters
/// have one colour (an emoji comes out as its outline). `rtl`: the line reads right to left. GDI does not find that out by itself, and
/// put the ".apk" of an Arabic name at the other end. `semibold`: the family's semi-bold face, or its bold one when it has none.
pub fn line(text: &str, family: &str, font_px: u32, size: (u32, u32), rtl: bool, semibold: bool) -> Option<Vec<u8>> {
    let (w, h) = size;
    if text.is_empty() || !(1..=4096).contains(&w) || !(1..=1024).contains(&h) || !(1..=512).contains(&font_px) {
        return None;
    }
    let mut words: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: the bitmap's memory is read after GDI has written it and before the bitmap is deleted; every object made here is put back
    // or deleted on each way out.
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        // (grey smoothing: ClearType's coloured edges have no single coverage)
        let face = |family: &str, weight: FONT_WEIGHT| {
            let family = crate::wide::wide(std::ffi::OsStr::new(family));
            CreateFontW(
                -(font_px as i32), 0, 0, 0, weight.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0,
                windows::core::PCWSTR(family.as_ptr()),
            )
        };
        let old_bmp = SelectObject(dc, bmp.into());
        let mut font = face(family, if semibold { FW_SEMIBOLD } else { FW_NORMAL });
        let old_font = SelectObject(dc, font.into());
        if semibold {
            // GDI keeps a semi-bold face as a family of its own ("Segoe UI Semibold"). Asked for the plain family it takes the bold
            // one, whose lines are longer than those DirectWrite draws.
            let own = format!("{family} Semibold");
            let named = face(&own, FW_SEMIBOLD);
            SelectObject(dc, named.into());
            let mut got = [0u16; 64];
            let n = GetTextFaceW(dc, Some(&mut got)).max(0) as usize;
            // (the length counts the closing zero)
            let got = String::from_utf16_lossy(&got[..n.min(got.len())]);
            let unused = if got.trim_end_matches('\0').eq_ignore_ascii_case(&own) {
                std::mem::replace(&mut font, named)
            } else {
                SelectObject(dc, font.into());
                named
            };
            let _ = DeleteObject(unused.into());
        }
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00ff_ffff));
        let mut r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
        let reading = if rtl { DT_RTLREADING } else { Default::default() };
        DrawTextW(dc, &mut words, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | reading);
        let _ = GdiFlush();
        let mask = std::slice::from_raw_parts(bits as *const u8, w as usize * h as usize * 4).chunks_exact(4).map(|p| p[1]).collect();
        SelectObject(dc, old_font);
        SelectObject(dc, old_bmp);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        Some(mask)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_line_covers_pixels_in_the_middle_and_none_at_the_edges() {
        let (w, h) = (120usize, 20usize);
        let m = super::line("Resim & ğüş.png", "Segoe UI", 12, (w as u32, h as u32), false, false).expect("a mask");
        assert_eq!(m.len(), w * h);
        assert!(m.iter().any(|&a| a > 200), "letters");
        assert!((0..h).all(|y| m[y * w] == 0 && m[y * w + w - 1] == 0), "room on both sides");
        let (left, right) = (m.iter().enumerate().filter(|(i, a)| i % w < w / 2 && **a > 0).count(), m.iter().enumerate().filter(|(i, a)| i % w >= w / 2 && **a > 0).count());
        assert!(left > 20 && right > 20, "centred: {left} {right}");
        assert!(super::line("", "Segoe UI", 12, (10, 10), false, false).is_none() && super::line("a", "Segoe UI", 0, (10, 10), false, false).is_none());
    }

    /// Arabic letters and ".i": the letter at each end of the line tells where the extension stands.
    #[test]
    fn a_right_to_left_line_has_its_extension_at_the_left() {
        let (w, h) = (200usize, 24usize);
        let name = "\u{0633}\u{0633}\u{0633}\u{0633}.i";
        let ends = |rtl| {
            let m = super::line(name, "Segoe UI", 16, (w as u32, h as u32), rtl, false).expect("a mask");
            let ink: Vec<usize> = (0..w).filter(|x| (0..h).any(|y| m[y * w + x] > 100)).collect();
            // how high the letter at each end reaches: the "i" is taller than the dot or the Arabic letter
            let top = |x: usize| (0..h).find(|y| (x.saturating_sub(1)..=x + 1).any(|x| m[y * w + x] > 100)).unwrap();
            (top(ink[0]), top(*ink.last().unwrap()))
        };
        let (left, right) = ends(true);
        assert!(left < right, "right to left: {left} {right}");
        let (left, right) = ends(false);
        assert!(right < left, "left to right: {left} {right}");
    }
}
