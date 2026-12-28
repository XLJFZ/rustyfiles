//! Where the text cursor is, to put the clipboard panel next to it (issue 2920: Windows' own panel opens far from the field in shell
//! mode). Three tries, each only a better or worse position, never a reason not to open: the classic caret of the window in front
//! (`GetGUIThreadInfo`), then UI Automation's focused element (Chromium, Electron, WPF and Store apps draw their own caret), then the
//! pointer. The placement itself is a pure function with tests.

use std::time::Duration;

/// What UI Automation may take before it is given up on.
const UIA_BUDGET_MS: u64 = 150;
/// Gap between the anchor and the panel, in device pixels.
const GAP: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorKind {
    /// The caret's own rectangle.
    Caret,
    /// The focused field's rectangle (the panel goes under its left edge).
    Field,
    /// A point: the pointer.
    Pointer,
    /// Nothing is known: the panel goes to the middle of the work area.
    Unknown,
}

/// `rect` is `(left, top, right, bottom)` in device pixels, screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub rect: (i32, i32, i32, i32),
    pub kind: AnchorKind,
}

/// The top-left corner for a panel of `size` (width, height) next to `anchor`, inside `work` (the work area of the anchor's monitor,
/// `(left, top, right, bottom)`): below the anchor, above it when the bottom would leave the work area, clamped to the work area.
/// When nothing is known the panel is centred.
pub fn place(anchor: &Anchor, size: (i32, i32), work: (i32, i32, i32, i32)) -> (i32, i32) {
    let (wl, wt, wr, wb) = work;
    let (w, h) = size;
    let clamp_x = |x: i32| x.min(wr - w).max(wl);
    if anchor.kind == AnchorKind::Unknown {
        return (clamp_x(wl + (wr - wl - w) / 2), (wt + (wb - wt - h) / 2).max(wt));
    }
    let (l, t, _r, b) = anchor.rect;
    let mut y = b + GAP;
    if y + h > wb {
        let above = t - GAP - h;
        y = if above >= wt { above } else { wb - h };
    }
    (clamp_x(l), y.max(wt))
}

/// The scale (1.0 at 96 dpi) and the work area `(left, top, right, bottom)`, in device pixels, of the monitor that holds the point.
pub fn monitor_at(x: i32, y: i32) -> Option<(f32, (i32, i32, i32, i32))> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut mi).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let scale = if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 { dx as f32 / 96.0 } else { 1.0 };
        Some((scale, (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom)))
    }
}

/// Finds where to put the panel for the window in front. Never waits longer than about 200 ms.
pub fn find_anchor(foreground: isize) -> Anchor {
    let found = accessible(foreground);
    // (on a page being read, a caret is one left behind in a box the user has clicked away from)
    let reading = matches!(found, Some((_, AnchorKind::Pointer)));
    if !reading && let Some(rect) = classic_caret(foreground) {
        log::debug!("clipboard panel: placed by the system caret");
        return Anchor { rect, kind: AnchorKind::Caret };
    }
    if !reading && let Some((rect, kind)) = found {
        if kind == AnchorKind::Caret {
            log::debug!("clipboard panel: placed by the accessible caret");
            return Anchor { rect, kind };
        }
        // (issue 4352: with no text field focused the focused element is the desktop or the whole
        // window, and a panel placed under its left edge lands in the lower left corner. That is
        // not a field to sit next to, so the pointer below is the better anchor.)
        let screen_sized = monitor_at((rect.0 + rect.2) / 2, (rect.1 + rect.3) / 2).is_some_and(|(_, work)| covers_work_area(rect, work));
        if !screen_sized {
            log::debug!("clipboard panel: placed by the focused box");
            return Anchor { rect, kind };
        }
    }
    log::debug!("clipboard panel: placed by the pointer (nothing to type in: {reading})");
    use windows::Win32::Foundation::POINT;
    let mut p = POINT::default();
    if unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) }.is_ok() {
        return Anchor { rect: (p.x, p.y, p.x, p.y), kind: AnchorKind::Pointer };
    }
    Anchor { rect: (0, 0, 0, 0), kind: AnchorKind::Unknown }
}

/// Whether `rect` covers (nearly) the whole work area: the desktop or a maximised window standing
/// in for a focused field, rather than a field itself. A large editor area stays a field because
/// the window around it keeps it short of the full width or the full height.
fn covers_work_area(rect: (i32, i32, i32, i32), work: (i32, i32, i32, i32)) -> bool {
    let (w, h) = (i64::from(rect.2 - rect.0), i64::from(rect.3 - rect.1));
    let (ww, wh) = (i64::from(work.2 - work.0), i64::from(work.3 - work.1));
    ww > 0 && wh > 0 && w * 100 >= ww * 98 && h * 100 >= wh * 98
}

/// The caret of the window's UI thread, when the program uses the system caret (Notepad, the classic edit controls).
fn classic_caret(foreground: isize) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId};
    unsafe {
        let tid = GetWindowThreadProcessId(HWND(foreground as *mut _), None);
        if tid == 0 {
            return None;
        }
        let mut gti = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(tid, &mut gti).ok()?;
        let r = gti.rcCaret;
        if gti.hwndCaret.0.is_null() || (r.right <= r.left && r.bottom <= r.top) {
            return None;
        }
        let mut tl = POINT { x: r.left, y: r.top };
        let mut br = POINT { x: r.right, y: r.bottom };
        if !ClientToScreen(gti.hwndCaret, &mut tl).as_bool() || !ClientToScreen(gti.hwndCaret, &mut br).as_bool() {
            return None;
        }
        Some((tl.x, tl.y, br.x, br.y))
    }
}

/// What the accessibility interfaces know: the caret, for the programs that draw their own (browsers, editors, most new
/// controls), else the focused element's rectangle. On a thread of its own with a time budget: a program that does not answer
/// costs the budget and nothing more (the late answer is dropped).
fn accessible(foreground: isize) -> Option<((i32, i32, i32, i32), AnchorKind)> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("rf-clipcaret".into())
        .spawn(move || accessible_here(foreground, &tx))
        .ok()?;
    let deadline = std::time::Instant::now() + Duration::from_millis(UIA_BUDGET_MS);
    let mut field = None;
    // (the field comes first and stands in when the search for the caret takes too long)
    while let Ok((rect, kind)) = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
        if kind != AnchorKind::Field {
            return Some((rect, kind));
        }
        field = Some((rect, kind));
    }
    field
}

fn accessible_here(foreground: isize, tx: &std::sync::mpsc::Sender<((i32, i32, i32, i32), AnchorKind)>) {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    unsafe {
        let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        (|| {
            let window = window_rect(foreground)?;
            let auto: Option<IUIAutomation> = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
            let focused = auto.as_ref().and_then(|a| a.GetFocusedElement().ok());
            if focused.as_ref().is_some_and(only_for_reading) {
                let _ = tx.send(((0, 0, 0, 0), AnchorKind::Pointer));
                return Some(());
            }
            if let Some(rect) = msaa_caret(foreground).filter(|&r| plausible_caret(r, window)) {
                let _ = tx.send((rect, AnchorKind::Caret));
                return Some(());
            }
            let el = focused?;
            if let Ok(r) = el.CurrentBoundingRectangle() && r.right > r.left && r.bottom > r.top {
                let _ = tx.send(((r.left, r.top, r.right, r.bottom), AnchorKind::Field));
            }
            if let Some(rect) = text_caret(&el).filter(|&r| plausible_caret(r, window)) {
                let _ = tx.send((rect, AnchorKind::Caret));
            }
            Some(())
        })();
        if inited {
            CoUninitialize();
        }
    }
}

/// Whether the focused element is something being read and not typed in: a web page or its parts outside a text box.
fn only_for_reading(el: &windows::Win32::UI::Accessibility::IUIAutomationElement) -> bool {
    use windows::Win32::UI::Accessibility::{IUIAutomationValuePattern, UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_ValuePatternId};
    unsafe {
        let Ok(kind) = el.CurrentControlType() else { return false };
        let takes_text = kind == UIA_EditControlTypeId || kind == UIA_ComboBoxControlTypeId;
        let read_only = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()
            .and_then(|v| v.CurrentIsReadOnly().ok()).map(|r| r.as_bool());
        let chromium = el.CurrentFrameworkId().is_ok_and(|f| f.to_string() == "Chrome");
        reading_only(takes_text, kind == UIA_DocumentControlTypeId, read_only, chromium)
    }
}

/// A box takes text, and so does anything with a value that can be written. Otherwise a read-only document is for reading, and
/// in a browser (and the programs built on one) so is anything else. Elsewhere nothing is assumed. Pure.
fn reading_only(takes_text: bool, document: bool, read_only: Option<bool>, chromium: bool) -> bool {
    !takes_text && read_only != Some(false) && (chromium || document && read_only == Some(true))
}

/// Whether `rect` can be a text caret in `window`: the height of a line, and inside the window. Some programs answer with
/// nothing, or with a caret they left behind.
fn plausible_caret(rect: (i32, i32, i32, i32), window: (i32, i32, i32, i32)) -> bool {
    let (l, t, r, b) = rect;
    r >= l && b > t && b - t <= 200 && l >= window.0 && l <= window.2 && t >= window.1 && b <= window.3
}

fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut r).ok()? };
    Some((r.left, r.top, r.right, r.bottom))
}

/// The caret object of the focused window (Chrome, Edge and the programs built on them have it).
fn msaa_caret(foreground: isize) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
    use windows::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId, OBJID_CARET};
    use windows::core::Interface;
    unsafe {
        let tid = GetWindowThreadProcessId(HWND(foreground as *mut _), None);
        let mut gti = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(tid, &mut gti).ok()?;
        let focus = if gti.hwndFocus.0.is_null() { HWND(foreground as *mut _) } else { gti.hwndFocus };
        let mut raw = std::ptr::null_mut();
        AccessibleObjectFromWindow(focus, OBJID_CARET.0 as u32, &IAccessible::IID, &mut raw).ok()?;
        if raw.is_null() {
            return None;
        }
        let caret = IAccessible::from_raw(raw);
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        caret.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(0i32)).ok()?;
        (h > 0 && (x != 0 || y != 0)).then_some((x, y, x + w, y + h))
    }
}

/// The caret by the focused element's text (UI Automation): the selection, or the character the caret stands at.
fn text_caret(el: &windows::Win32::UI::Accessibility::IUIAutomationElement) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::UI::Accessibility::{IUIAutomationTextPattern, IUIAutomationTextPattern2, TextUnit_Character, UIA_TextPattern2Id, UIA_TextPatternId};
    unsafe {
        let range = match el.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) {
            Ok(text) => {
                let mut active = Default::default();
                text.GetCaretRange(&mut active).ok()?
            }
            Err(_) => el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?.GetSelection().ok()?.GetElement(0).ok()?,
        };
        first_rect(&range).or_else(|| {
            // (an empty range has no rectangle: the character at it has one)
            let wide = range.Clone().ok()?;
            wide.ExpandToEnclosingUnit(TextUnit_Character).ok()?;
            let (l, t, _, b) = first_rect(&wide)?;
            Some((l, t, l, b))
        })
    }
}

fn first_rect(range: &windows::Win32::UI::Accessibility::IUIAutomationTextRange) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData};
    unsafe {
        let array = range.GetBoundingRectangles().ok()?;
        if array.is_null() {
            return None;
        }
        // (x, y, width, height for every line of the range)
        let mut rect = None;
        if SafeArrayGetUBound(array, 1).is_ok_and(|last| last >= 3) {
            let mut data = std::ptr::null_mut();
            if SafeArrayAccessData(array, &mut data).is_ok() {
                let v = std::slice::from_raw_parts(data as *const f64, 4);
                rect = (v[3] > 0.).then(|| (v[0] as i32, v[1] as i32, (v[0] + v[2]) as i32, (v[1] + v[3]) as i32));
                let _ = SafeArrayUnaccessData(array);
            }
        }
        let _ = SafeArrayDestroy(array);
        rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: (i32, i32, i32, i32) = (0, 0, 1920, 1040);
    const PANEL: (i32, i32) = (360, 480);

    fn caret(l: i32, t: i32, r: i32, b: i32) -> Anchor {
        Anchor { rect: (l, t, r, b), kind: AnchorKind::Caret }
    }

    #[test]
    fn below_the_caret_when_there_is_room() {
        assert_eq!(place(&caret(500, 300, 502, 320), PANEL, WORK), (500, 324));
    }

    #[test]
    fn flips_above_at_the_bottom() {
        // 1000 + 4 + 480 would leave the work area: the panel goes above the caret's top
        assert_eq!(place(&caret(500, 980, 502, 1000), PANEL, WORK), (500, 980 - 4 - 480));
    }

    #[test]
    fn clamped_to_the_work_area_right_edge() {
        assert_eq!(place(&caret(1800, 300, 1802, 320), PANEL, WORK).0, 1920 - 360);
    }

    #[test]
    fn second_monitor_with_negative_origin() {
        let work = (-1920, 0, 0, 1040);
        assert_eq!(place(&caret(-100, 300, -98, 320), PANEL, work), (-360, 324));
        assert_eq!(place(&caret(-1900, 300, -1898, 320), PANEL, work).0, -1900);
        assert_eq!(place(&caret(-2000, 300, -1998, 320), PANEL, work).0, -1920, "an anchor left of the work area is pulled in");
    }

    #[test]
    fn a_web_page_being_read_is_not_a_place_to_type() {
        assert!(reading_only(false, true, Some(true), true), "a page's body");
        assert!(reading_only(false, false, None, true), "a focused part of a page");
        assert!(!reading_only(true, false, None, true), "a text box");
        assert!(!reading_only(false, false, Some(false), true), "a writable value");
        assert!(!reading_only(false, true, None, false), "a word processor's document");
        assert!(!reading_only(false, false, None, false), "a terminal");
    }

    #[test]
    fn a_caret_is_a_line_high_and_inside_its_window() {
        let window = (100, 100, 900, 700);
        assert!(plausible_caret((300, 200, 301, 220), window));
        assert!(!plausible_caret((0, 0, 0, 0), window), "nothing");
        assert!(!plausible_caret((300, 200, 800, 600), window), "a whole field");
        assert!(!plausible_caret((950, 200, 951, 220), window), "outside");
    }

    #[test]
    fn a_screen_sized_focused_element_is_not_a_field() {
        // the desktop itself, taller than the work area by the taskbar, and a maximised window
        assert!(covers_work_area((0, 0, 1920, 1080), WORK));
        assert!(covers_work_area((0, 0, 1920, 1040), WORK));
        // a large editor area inside a maximised window and an ordinary field stay fields
        assert!(!covers_work_area((300, 80, 1920, 1000), WORK));
        assert!(!covers_work_area((500, 300, 900, 330), WORK));
        // the same on a second monitor left of the first
        assert!(covers_work_area((-1920, 0, 0, 1080), (-1920, 0, 0, 1040)));
    }

    #[test]
    fn pointer_fallback_centres_on_the_work_area_when_nothing_is_known() {
        let a = Anchor { rect: (0, 0, 0, 0), kind: AnchorKind::Unknown };
        assert_eq!(place(&a, PANEL, WORK), ((1920 - 360) / 2, (1040 - 480) / 2));
    }

    #[test]
    fn a_pointer_anchor_goes_just_under_the_pointer_and_never_off_the_top() {
        let a = Anchor { rect: (700, 500, 700, 500), kind: AnchorKind::Pointer };
        assert_eq!(place(&a, PANEL, WORK), (700, 504));
        // no room above or below: the panel is held to the top of the work area, never above it
        let tiny = (0, 0, 1920, 300);
        let b = Anchor { rect: (700, 100, 700, 100), kind: AnchorKind::Pointer };
        assert_eq!(place(&b, PANEL, tiny).1, 0);
    }
}
