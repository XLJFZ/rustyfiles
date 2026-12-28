//! The picture under the pointer while a dock icon is carried from one island to another.
//!
//! WHY A WINDOW OF ITS OWN. An island draws the icon in the hand itself while the pointer is over that island; outside the island's
//! window nothing of it can be drawn, so on the way to another island the pointer carried nothing and the icon stood at its island's
//! edge (the user, 2026-12-18: "we cannot see what we are dragging"). The picture is a small layered window that only shows: it is
//! topmost, is never activated, and lets every click and every hit test through (`WS_EX_TRANSPARENT`), so the window under the
//! pointer is still the island the icon is let go over.
//!
//! One `UpdateLayeredWindow` puts the picture on it; after that it is only moved. Made, moved and dropped on the interface thread
//! (whose message loop serves it): each is a single call that does not wait on anything.

use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    HGDIOBJ, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_TOPMOST, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

/// How opaque the carried picture is (of 255): a little see-through, so what lies under the pointer can still be read.
const OPACITY: u8 = 224;
/// The biggest picture taken, a side in px: an icon, never a screenful.
const MAX_SIDE: u32 = 512;

/// Straight-alpha BGRA bytes as the premultiplied pixels a layered window wants. `None` when the bytes are not `w` x `h` pixels.
pub fn premultiplied(bgra: &[u8], w: u32, h: u32) -> Option<Vec<u32>> {
    if w == 0 || h == 0 || bgra.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    Some(
        bgra.chunks_exact(4)
            .map(|p| {
                let a = u32::from(p[3]);
                let mul = |c: u8| (u32::from(c) * a + 127) / 255;
                (a << 24) | (mul(p[2]) << 16) | (mul(p[1]) << 8) | mul(p[0])
            })
            .collect(),
    )
}

/// The window's top left corner for a picture centred on the pointer.
pub fn corner(at: (i32, i32), w: u32, h: u32) -> (i32, i32) {
    (at.0 - (w / 2) as i32, at.1 - (h / 2) as i32)
}

/// The carried picture, on the screen until it is dropped.
pub struct Ghost {
    win: isize,
    size: (u32, u32),
}

impl Ghost {
    /// Shows `bgra` (straight alpha, `w` x `h`, top row first) centred on `at` (screen device px). `None` when the picture is empty or
    /// too big, or Windows gives no window: the drag then goes on without a picture, as it did before.
    pub fn show(bgra: &[u8], w: u32, h: u32, at: (i32, i32)) -> Option<Ghost> {
        if w > MAX_SIDE || h > MAX_SIDE {
            return None;
        }
        let pixels = premultiplied(bgra, w, h)?;
        let (x, y) = corner(at, w, h);
        unsafe {
            let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            let win = CreateWindowExW(ex, w!("Static"), w!(""), WS_POPUP, x, y, w as i32, h as i32, None, None, None, None).ok()?;
            let ghost = Ghost { win: win.0 as isize, size: (w, h) };
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let mut ok = false;
            if !bits.is_null() {
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
                let old = SelectObject(dc, HGDIOBJ(bmp.0));
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: OPACITY, AlphaFormat: AC_SRC_ALPHA as u8 };
                let (dst, size, src) = (POINT { x, y }, SIZE { cx: w as i32, cy: h as i32 }, POINT { x: 0, y: 0 });
                ok = UpdateLayeredWindow(win, None, Some(&dst), Some(&size), Some(dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA).is_ok();
                SelectObject(dc, old);
            }
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(dc);
            if !ok {
                return None;
            }
            // (the glass of the panel or island under it would show it too, as a blurred spot that trails behind the pointer)
            crate::glass::exclude_from_capture(ghost.win, true);
            let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
            Some(ghost)
        }
    }

    /// Follows the pointer (`at`: screen device px).
    pub fn move_to(&self, at: (i32, i32)) {
        let (x, y) = corner(at, self.size.0, self.size.1);
        unsafe {
            let _ = SetWindowPos(HWND(self.win as *mut _), Some(HWND_TOPMOST), x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

impl Drop for Ghost {
    fn drop(&mut self) {
        crate::glass::exclude_from_capture(self.win, false);
        unsafe {
            let _ = DestroyWindow(HWND(self.win as *mut _));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colours_are_multiplied_by_their_alpha_and_a_wrong_size_is_refused() {
        // one opaque blue-ish pixel, one half-transparent white, one fully transparent with colour left in it
        let bgra = [200u8, 100, 50, 255, 255, 255, 255, 128, 90, 90, 90, 0];
        let px = premultiplied(&bgra, 3, 1).unwrap();
        assert_eq!(px[0], 0xFF_32_64_C8, "opaque: as it is (A R G B from B G R A)");
        assert_eq!(px[1], 0x80_80_80_80, "half: every colour halved");
        assert_eq!(px[2], 0, "transparent: nothing left of its colour");
        assert!(premultiplied(&bgra, 2, 2).is_none());
        assert!(premultiplied(&[], 0, 0).is_none());
    }

    /// The real window, far off the screen: it is made, moved and taken away again, and a picture too big is refused.
    #[test]
    fn a_picture_gets_its_window_and_gives_it_back() {
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        let bgra = vec![255u8; 8 * 8 * 4];
        let ghost = Ghost::show(&bgra, 8, 8, (-30_000, -30_000)).expect("a window for the picture");
        let hwnd = HWND(ghost.win as *mut _);
        assert!(unsafe { IsWindow(Some(hwnd)) }.as_bool());
        ghost.move_to((-30_100, -30_100));
        drop(ghost);
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool(), "the window goes with the picture");
        assert!(Ghost::show(&vec![0u8; 4], 600, 600, (0, 0)).is_none());
    }

    #[test]
    fn the_picture_is_centred_on_the_pointer() {
        assert_eq!(corner((100, 200), 48, 48), (76, 176));
        assert_eq!(corner((10, 10), 64, 32), (-22, -6), "it may hang over the screen's edge");
    }
}
