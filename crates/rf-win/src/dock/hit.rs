//! What of an island's window is the island's: the geometry that decides where the pointer is let through, and the one Win32 call that
//! carries it out.
//!
//! WHY A WINDOW REGION. An island's window is bigger than its glass (a transparent margin for the shadow, headroom for icons that grow,
//! room for the glass to widen), and the window is a DirectComposition one (no redirection bitmap) whose pixels the system does not
//! see, so it cannot tell a transparent pixel from an opaque one. The ways to let a click through to what lies below were weighed:
//!
//! * `WM_NCHITTEST` returning `HTTRANSPARENT`: documented to pass the message only on to windows of the SAME thread ("in a window
//!   currently covered by another window in the same thread"). A click on the margin would not reach another program's window (the
//!   Windows taskbar below the dock is Explorer's). Not enough.
//! * `WS_EX_LAYERED | WS_EX_TRANSPARENT`: passes everything through, to every process, but for the WHOLE window (the island would not get
//!   its own clicks), and a layered window's per pixel alpha is the one `UpdateLayeredWindow` gave, not what DirectComposition draws.
//! * A window region (`SetWindowRgn`): the system treats what lies outside the region as not being part of the window, for painting
//!   AND for hit testing. A click outside it goes to whatever is below, in any process, and the pointer's move and leave messages follow
//!   the region too. This is the one used. It is updated whenever the glass or an icon moves (a pure rectangle list, below).
//!
//! WHAT FOLLOWS FROM IT: the window shows nothing outside its region (the system's clip, not ours; `SetWindowRgn` is documented as the
//! area of the window where the system permits drawing). The region is therefore the glass (a rounded rectangle, the shape's own) plus
//! the boxes of the icons that stand out of it, grown by 1 px so that the glass's own anti aliased edge, which a region cannot have, is
//! not cut into. What lies outside lets the pointer through, and is not shown.
//!
//! THE SHADOW AND THE REGION EXCLUDE EACH OTHER. A shadow lies outside the glass, so a region of exactly the glass and the icons clips
//! it away; a region that includes the shadow's reach (22 px out, 26 px below the glass) would take the clicks meant for what lies
//! under it: the taskbar below the dock and the windows above it. The dock chooses the pointer: by default its windows keep only the
//! edge room the glass needs (`layout::EDGE_MARGIN`) and the glass draws no shadow. `RUSTYFILES_DOCK_SHADOW=1` gives the windows room
//! for the shadow and draws it, so that a first look at a real screen can see whether the system clips it (this has not been
//! seen). A shadow drawn in a window of its own that takes no input would have both; it is not built.

use super::layout::Rect;

/// How far the region goes beyond the glass's outline and the icons' boxes, device px: a region has hard, pixel-wide edges, and the
/// glass's own edge is one pixel of coverage wide, so the region must not start inside it.
pub const EDGE_SLACK: i32 = 1;

/// A rectangle with rounded corners, device px in the window's own coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundRect {
    pub rect: Rect,
    pub radius: i32,
}

/// One piece of the region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Round(RoundRect),
    Rect(Rect),
}

/// The pieces of the window that take the pointer: the glass (`glass` = x, y, w, h in the window's device px, `radius` its corner
/// radius) and the boxes `icons` (x, y, w, h each) that stand out of it, all grown by `EDGE_SLACK`; the boxes are cut to the window
/// (`window_w` x `window_h`). A glass or an icon that has no area contributes nothing. Pure: nothing here touches a window.
///
/// WHY THE GLASS IS NOT CUT: a grown panel's glass fills its window. Cut there, its outline lost the slack and kept the bigger radius,
/// so the region went through the smoothed pixels of the corners and left steps (seen with a solid Dock over a white page). The
/// system cuts a region to its window by itself.
pub fn parts(glass: [f32; 4], radius: f32, icons: &[[f32; 4]], window_w: i32, window_h: i32) -> Vec<Part> {
    let window = Rect::new(0, 0, window_w.max(0), window_h.max(0));
    let cut = |g: Rect| Rect::new(g.left.max(window.left), g.top.max(window.top), g.right.min(window.right), g.bottom.min(window.bottom));
    // outward to whole pixels, then the slack; `None` for what lies outside the window
    let grown = |r: [f32; 4]| -> Option<Rect> {
        if !r.iter().all(|v| v.is_finite()) || r[2] <= 0.0 || r[3] <= 0.0 {
            return None;
        }
        let g = Rect::new(
            r[0].floor() as i32 - EDGE_SLACK,
            r[1].floor() as i32 - EDGE_SLACK,
            (r[0] + r[2]).ceil() as i32 + EDGE_SLACK,
            (r[1] + r[3]).ceil() as i32 + EDGE_SLACK,
        );
        (cut(g).width() > 0 && cut(g).height() > 0).then_some(g)
    };
    let mut out = Vec::with_capacity(1 + icons.len());
    if let Some(r) = grown(glass) {
        // the radius belongs to the outline; the slack grows it by as much
        let max = (r.width().min(r.height()) / 2).max(0);
        let radius = if radius.is_finite() { (radius.max(0.0).round() as i32 + EDGE_SLACK).min(max) } else { 0 };
        out.push(Part::Round(RoundRect { rect: r, radius }));
    }
    out.extend(icons.iter().filter_map(|&i| grown(i)).map(|r| Part::Rect(cut(r))));
    out
}

/// Whether the pointer at (`x`, `y`) in the window's coordinates is over the island (a piece of the region) rather than over what the
/// window lets through. The same decision the system makes from the region, for tests and for the view's own checks.
pub fn takes_pointer(parts: &[Part], x: i32, y: i32) -> bool {
    parts.iter().any(|p| match p {
        Part::Rect(r) => r.contains(x, y),
        Part::Round(rr) => {
            let r = rr.rect;
            if !r.contains(x, y) {
                return false;
            }
            let k = rr.radius;
            // inside the corner squares the point must be within the corner's circle (pixel centres)
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = if px < (r.left + k) as f32 { Some((r.left + k) as f32) } else if px > (r.right - k) as f32 { Some((r.right - k) as f32) } else { None };
            let cy = if py < (r.top + k) as f32 { Some((r.top + k) as f32) } else if py > (r.bottom - k) as f32 { Some((r.bottom - k) as f32) } else { None };
            match (cx, cy) {
                (Some(cx), Some(cy)) => (px - cx).powi(2) + (py - cy).powi(2) <= (k as f32).powi(2),
                _ => true,
            }
        }
    })
}

/// The rectangle that holds every piece (what the window needs to have been drawn within), `None` for no pieces.
pub fn bounds(parts: &[Part]) -> Option<Rect> {
    parts
        .iter()
        .map(|p| match p {
            Part::Rect(r) => *r,
            Part::Round(rr) => rr.rect,
        })
        .reduce(|a, b| Rect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom)))
}

/// Makes `parts` the window's region (replacing the one it has): from now on the system shows and hit tests only these pieces of the
/// window. No pieces: an empty region, the window takes no pointer at all. Call it on the thread that owns the window and from outside
/// any update of the app (like every call that changes a GPUI window, see `rf-app`'s `dock/host.rs`). Returns whether the system took
/// it. The system owns the region from then on; a region it did not take is freed here.
pub fn set_region(hwnd: isize, parts: &[Part]) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, HRGN, OffsetRgn, RGN_OR, SetWindowRgn};
    // The pieces are in the client area's coordinates (where the app draws); a window region is in the WINDOW's, and the two differ:
    // the islands' windows keep the system's invisible resize frame (8 px left, right and below at 100 %), so the client area starts
    // 8 px in. Without the shift every piece sat 8 px left of what it belongs to: the right ends of the glass and of each grown icon
    // were cut off (seen in the first live run of the magnification, as a step in the corner of the icon under the pointer).
    let (dx, dy) = client_origin_in_window(hwnd);
    unsafe {
        let mut acc: Option<HRGN> = None;
        for p in parts {
            let piece = match p {
                // GDI's ellipse sizes are diameters; the region does not include the right and bottom edges, like a RECT
                Part::Rect(r) => CreateRectRgn(r.left, r.top, r.right, r.bottom),
                Part::Round(rr) => CreateRoundRectRgn(rr.rect.left, rr.rect.top, rr.rect.right + 1, rr.rect.bottom + 1, rr.radius * 2, rr.radius * 2),
            };
            if piece.is_invalid() {
                continue;
            }
            match acc {
                None => acc = Some(piece),
                Some(a) => {
                    CombineRgn(Some(a), Some(a), Some(piece), RGN_OR);
                    let _ = DeleteObject(piece.into());
                }
            }
        }
        let region = match acc {
            Some(r) => r,
            None => CreateRectRgn(0, 0, 0, 0),
        };
        if dx != 0 || dy != 0 {
            OffsetRgn(region, dx, dy);
        }
        // `false`: no repaint of the window's old area; the next frame the app draws covers it
        if SetWindowRgn(HWND(hwnd as *mut _), Some(region), false) == 0 {
            let _ = DeleteObject(region.into());
            return false;
        }
        true
    }
}

/// Where the client area's top-left corner is inside the window's own rectangle, device px ((0, 0) for a window with no frame, and
/// when the window cannot be asked).
pub fn client_origin_in_window(hwnd: isize) -> (i32, i32) {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let h = HWND(hwnd as *mut _);
    let mut wr = RECT::default();
    let mut pt = POINT::default();
    unsafe {
        if GetWindowRect(h, &mut wr).is_err() || !ClientToScreen(h, &mut pt).as_bool() {
            return (0, 0);
        }
    }
    (pt.x - wr.left, pt.y - wr.top)
}

/// Whether the OS pointer currently sits over `hwnd` (or a child of it), according to `GetCursorPos` and `WindowFromPoint`.
///
/// Returns `None` if `hwnd` is 0 or the cursor position cannot be queried. Used to reconcile dock magnification when Windows
/// drops `WM_MOUSELEAVE` mid-animation after `SetWindowRgn` updates under a moving pointer (issue 6338).
pub fn pointer_over_window(hwnd: isize) -> Option<bool> {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetCursorPos, WindowFromPoint};
    if hwnd == 0 {
        return None;
    }
    let mut pt = POINT::default();
    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let hit = WindowFromPoint(pt);
        if hit.0.is_null() {
            return Some(false);
        }
        let target = HWND(hwnd as *mut _);
        Some(hit == target || GetAncestor(hit, GA_ROOT) == target)
    }
}

/// Whether the magnification bell should collapse based on the island's state and the OS pointer's window (issue 6338).
///
/// Returns `true` only when the bell thinks the pointer is in, neither an icon reorder drag nor an external file drag is
/// active, and the OS reports the pointer is definitely over another window (`Some(false)`).
pub fn should_leave_magnify(presence_in: bool, dragging: bool, drag_over: bool, pointer_over: Option<bool>) -> bool {
    presence_in && !dragging && !drag_over && pointer_over == Some(false)
}

/// Whether a frozen magnification press state should be released because no mouse button is held anymore (issue 6338).
pub fn should_unfreeze(frozen: bool, dragging: bool, any_button_down: bool) -> bool {
    frozen && !dragging && !any_button_down
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The glass of a 720 x 72 island in a window with margins 68 / 28 (x, y, w, h).
    const GLASS: [f32; 4] = [68.0, 28.0, 720.0, 72.0];

    #[test]
    fn the_glass_alone_is_a_rounded_rectangle_a_pixel_larger_than_it() {
        let p = parts(GLASS, 24.0, &[], 856, 128);
        assert_eq!(p, vec![Part::Round(RoundRect { rect: Rect::new(67, 27, 789, 101), radius: 25 })]);
        // the margin lets the pointer through: 5 px left of the glass, above it, below it, and the window's corners
        for (x, y) in [(60, 60), (400, 10), (400, 110), (400, 127), (0, 0), (855, 127), (855, 0)] {
            assert!(!takes_pointer(&p, x, y), "({x}, {y}) is margin");
        }
        // the glass takes it, also at its edge row and column
        for (x, y) in [(400, 60), (68, 64), (787, 64), (400, 28), (400, 99)] {
            assert!(takes_pointer(&p, x, y), "({x}, {y}) is glass");
        }
        // the corners are round: a pixel just inside the corner of the bounding box is not the island's
        assert!(!takes_pointer(&p, 68, 28));
        assert!(!takes_pointer(&p, 787, 99));
        assert!(takes_pointer(&p, 68 + 24, 28 + 1));
    }

    #[test]
    fn an_icon_standing_out_of_the_glass_takes_the_pointer_over_its_box() {
        // an icon 68 px wide at x 300, whose top is 8 px above the glass's top edge (y 28)
        let icon = [300.0, 20.0, 68.0, 68.0];
        let p = parts(GLASS, 24.0, &[icon], 856, 128);
        assert_eq!(p.len(), 2);
        assert!(takes_pointer(&p, 330, 22), "over the glass's top edge, on the icon");
        assert!(takes_pointer(&p, 300, 20) && takes_pointer(&p, 367, 87));
        assert!(!takes_pointer(&p, 330, 17), "above the icon: the margin");
        assert!(!takes_pointer(&p, 290, 22), "beside the icon, above the glass: the margin");
        assert!(!takes_pointer(&p, 372, 22));
        // beside the icon but level with the glass: the glass
        assert!(takes_pointer(&p, 380, 40));
        assert_eq!(bounds(&p), Some(Rect::new(67, 19, 789, 101)));
    }

    /// At every moment of the animation what the pointer is let through to is decided by the pieces alone: a sweep of icons growing
    /// shows the region following them, with no point of the margin ever taken that is not within the slack of a piece.
    #[test]
    fn the_margin_stays_open_at_every_moment_of_the_growth() {
        for step in 0..=20 {
            let grow = step as f32 / 20.0;
            let size = 44.0 + 24.2 * grow;
            // an icon that stands 12 px above the island's bottom (glass bottom y = 100): its top is 100 - 12 - size
            let icon = [300.0, 100.0 - 12.0 - size, size, size];
            let p = parts(GLASS, 24.0, &[icon], 856, 128);
            for y in 0..128 {
                for x in 0..856 {
                    let in_glass_bbox = (66..=789).contains(&x) && (26..=101).contains(&y);
                    let in_icon = (x as f32) >= icon[0] - 2.0 && (x as f32) <= icon[0] + icon[2] + 2.0 && (y as f32) >= icon[1] - 2.0 && (y as f32) <= icon[1] + icon[3] + 2.0;
                    if takes_pointer(&p, x, y) {
                        assert!(in_glass_bbox || in_icon, "({x}, {y}) takes the pointer but is margin (growth {grow})");
                    }
                }
            }
            // and the whole box of the icon is the island's, so a grown icon is never half dead
            assert!(takes_pointer(&p, (icon[0] + 1.0) as i32, (icon[1] + 1.0) as i32), "the top left of the icon (growth {grow})");
            assert!(takes_pointer(&p, (icon[0] + icon[2] - 2.0) as i32, (icon[1] + 1.0) as i32), "the top right of the icon (growth {grow})");
        }
    }

    #[test]
    fn pieces_are_cut_to_the_window_and_bad_ones_dropped() {
        // a box sticking out of the window is cut to it
        let p = parts([0.0; 4], 8.0, &[[-10.0, -10.0, 50.0, 50.0]], 100, 100);
        assert_eq!(p, [Part::Rect(Rect::new(0, 0, 41, 41))]);
        // empty, negative, not a number, outside: nothing
        assert!(parts([0.0, 0.0, 0.0, 10.0], 8.0, &[], 100, 100).is_empty());
        assert!(parts([f32::NAN, 0.0, 10.0, 10.0], 8.0, &[[0.0, 0.0, f32::INFINITY, 4.0], [5.0, 5.0, -3.0, 3.0], [500.0, 500.0, 10.0, 10.0]], 100, 100).is_empty());
        assert!(parts(GLASS, 24.0, &[], 0, 0).is_empty());
        assert_eq!(bounds(&[]), None);
        assert!(!takes_pointer(&[], 5, 5));
        // a radius larger than the piece is a capsule, a radius that is not a number is square
        let capsule = parts([0.0, 0.0, 100.0, 40.0], 90.0, &[], 200, 200);
        assert!(matches!(capsule[0], Part::Round(RoundRect { radius: 21, .. })), "{capsule:?}");
        let square = parts([10.0, 10.0, 100.0, 40.0], f32::NAN, &[], 200, 200);
        assert!(matches!(square[0], Part::Round(RoundRect { radius: 0, .. })));
        assert!(takes_pointer(&square, 9, 9), "no rounding: the corner is taken");
    }

    /// A panel that has grown fills its window: the region must leave every pixel that the rounded outline touches, however little.
    #[test]
    fn a_glass_as_big_as_its_window_keeps_its_smooth_corners() {
        for radius in [8.0_f32, 10.0, 12.0, 24.0] {
            let p = parts([0.0, 0.0, 200.0, 120.0], radius, &[], 200, 120);
            for y in 0..radius as i32 {
                for x in 0..radius as i32 {
                    // (the pixel's corner nearest the circle's centre: inside the circle, so the pixel is drawn, at least in part)
                    let near = ((radius - (x + 1) as f32).powi(2) + (radius - (y + 1) as f32).powi(2)).sqrt();
                    if near < radius - 0.3 {
                        assert!(takes_pointer(&p, x, y), "radius {radius}: ({x}, {y}) is part of the edge");
                    }
                }
            }
            assert!(!takes_pointer(&p, 0, 0), "radius {radius}: the corner itself is let through");
        }
    }

    #[test]
    fn a_side_island_in_a_small_window_is_all_glass_but_its_margin() {
        // the 48 px high capsule of a left island: window margins [12, 28, 28, 28]
        let p = parts([12.0, 28.0, 330.0, 48.0], 24.0, &[], 370, 104);
        assert!(takes_pointer(&p, 12 + 24, 28 + 24), "the middle of the left end");
        assert!(!takes_pointer(&p, 12, 28), "the capsule's corner");
        assert!(!takes_pointer(&p, 5, 52), "left of the glass, in the margin");
        assert!(!takes_pointer(&p, 100, 90), "below it");
        assert!(takes_pointer(&p, 100, 52));
    }

    #[test]
    fn a_non_window_is_refused_without_a_crash() {
        assert!(!set_region(0, &parts(GLASS, 24.0, &[], 856, 128)));
        assert!(!set_region(0, &[]));
    }

    #[test]
    fn pointer_over_window_returns_none_for_null_handle() {
        assert_eq!(pointer_over_window(0), None);
    }

    #[test]
    fn leave_magnify_reconciles_missed_leave_without_breaking_hover_or_drags() {
        // pointer left mid-animation while bell is up and no drag is active: collapse
        assert!(should_leave_magnify(true, false, false, Some(false)));
        // pointer still over the dock window, or unknown handle/cursor: stay up
        assert!(!should_leave_magnify(true, false, false, Some(true)));
        assert!(!should_leave_magnify(true, false, false, None));
        // already away: nothing to do
        assert!(!should_leave_magnify(false, false, false, Some(false)));
        // icon reorder drag or external file drag keeps magnification up even outside the island
        assert!(!should_leave_magnify(true, true, false, Some(false)));
        assert!(!should_leave_magnify(true, false, true, Some(false)));
    }

    #[test]
    fn unfreeze_clears_stale_press_when_no_button_is_held() {
        assert!(should_unfreeze(true, false, false));
        assert!(!should_unfreeze(true, false, true));
        assert!(!should_unfreeze(true, true, false));
        assert!(!should_unfreeze(false, false, false));
    }

    #[test]
    fn mid_animation_leave_collapses_presence_back_to_rest() {
        let mut p = super::super::magnify::Presence::new(super::super::magnify::FADE_MS);
        p.enter(0);
        assert!(p.is_in());
        let mid = p.value(60);
        assert!(mid > 0.2 && mid < 0.9, "mid-animation height: {mid}");
        // pointer leaves mid-animation (e.g. clicking another window)
        assert!(should_leave_magnify(p.is_in(), false, false, Some(false)));
        p.leave(60);
        assert!(!p.is_in());
        assert!(p.at_rest(1000) && p.value(1000) == 0.0);
    }
}
