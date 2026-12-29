//! One line of text as a mask: how much each pixel is covered. For a picture that is made off the window (what follows the pointer in a
//! drag); everything on a window is drawn by GPUI.

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FW_NORMAL, GdiFlush, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};

/// `text` in the middle of a `size` picture, letters `font_px` high: one byte per pixel, 0 = nothing there, 255 = covered. The letters
/// have one colour (an emoji comes out as its outline).
pub fn line(text: &str, family: &str, font_px: u32, size: (u32, u32)) -> Option<Vec<u8>> {
    let (w, h) = size;
    if text.is_empty() || !(1..=4096).contains(&w) || !(1..=1024).contains(&h) || !(1..=512).contains(&font_px) {
        return None;
    }
    let mut words: Vec<u16> = text.encode_utf16().collect();
    let family = crate::wide::wide(std::ffi::OsStr::new(family));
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
        let font = CreateFontW(
            -(font_px as i32), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0,
            windows::core::PCWSTR(family.as_ptr()),
        );
        let (old_bmp, old_font) = (SelectObject(dc, bmp.into()), SelectObject(dc, font.into()));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00ff_ffff));
        let mut r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
        DrawTextW(dc, &mut words, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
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
        let m = super::line("Resim & ğüş.png", "Segoe UI", 12, (w as u32, h as u32)).expect("a mask");
        assert_eq!(m.len(), w * h);
        assert!(m.iter().any(|&a| a > 200), "letters");
        assert!((0..h).all(|y| m[y * w] == 0 && m[y * w + w - 1] == 0), "room on both sides");
        let (left, right) = (m.iter().enumerate().filter(|(i, a)| i % w < w / 2 && **a > 0).count(), m.iter().enumerate().filter(|(i, a)| i % w >= w / 2 && **a > 0).count());
        assert!(left > 20 && right > 20, "centred: {left} {right}");
        assert!(super::line("", "Segoe UI", 12, (10, 10)).is_none() && super::line("a", "Segoe UI", 0, (10, 10)).is_none());
    }
}
