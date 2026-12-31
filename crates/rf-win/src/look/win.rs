//! Önizleme penceresi için Win32 yardımcıları (üstte tut, konum, görev çubuğu, çalışma alanı).

use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GW_HWNDPREV, GWL_EXSTYLE, GWLP_HWNDPARENT, GetCursorPos, GetWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST,
    IsIconic, IsZoomed, MINMAXINFO, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindow, WINDOW_STYLE, WM_GETMINMAXINFO, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::core::PCWSTR;

fn h(hwnd: isize) -> HWND {
    HWND(hwnd as *mut _)
}

fn work_of(mon: windows::Win32::Graphics::Gdi::HMONITOR) -> [f32; 4] {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dx, mut dy) = (96u32, 96u32);
    unsafe {
        let _ = GetMonitorInfoW(mon, &mut mi);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    let s = dx.max(1) as f32 / 96.0;
    let r = mi.rcWork;
    [r.left as f32 / s, r.top as f32 / s, (r.right - r.left) as f32 / s, (r.bottom - r.top) as f32 / s]
}

/// İmlecin bulunduğu monitörün çalışma alanı, GPUI'nin mantıksal koordinatlarında (x, y, g, y).
pub fn work_area_at_cursor() -> [f32; 4] {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
        work_of(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST))
    }
}

/// Pencerenin bulunduğu monitörün çalışma alanı (mantıksal).
pub fn work_area_of(hwnd: isize) -> [f32; 4] {
    unsafe { work_of(MonitorFromWindow(h(hwnd), MONITOR_DEFAULTTONEAREST)) }
}

/// Başka bir sürecin (ör. DirectLook'tan çağrılan rustyfiles) pencereyi öne alabilmesine izin verir;
/// yoksa Windows ön plan kilidi yüzünden pencere yalnız görev çubuğunda yanıp söner.
pub fn allow_any_foreground() {
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

pub fn set_topmost(hwnd: isize, on: bool) {
    unsafe {
        let _ = SetWindowPos(h(hwnd), Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Brings the window to the top of the ordinary (not topmost) windows without activating it: in and straight out of the topmost
/// band, which Windows allows a process that does not have the foreground (a plain `HWND_TOP` from such a process leaves it where
/// it was). Issue 1197: a preview opened without focus (the default since 1.0.8) stayed under the rustyfiles window that opened it,
/// and a small one could not be seen at all. Also restores it without stealing focus if it was minimized (issue 4764).
pub fn raise_without_focus(hwnd: isize) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    unsafe {
        if IsIconic(h(hwnd)).as_bool() {
            let _ = ShowWindow(h(hwnd), SW_SHOWNOACTIVATE);
        }
        let _ = SetWindowPos(h(hwnd), Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        let _ = SetWindowPos(h(hwnd), Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
    }
}

/// Puts `popup` directly above `base` when it is under it, and says whether it was. A window made by another thread belongs above the one that owns it, but
/// Windows can leave it below when the owner is raised at that very moment ([`raise_without_focus`]).
pub fn put_above(popup: isize, base: isize) -> bool {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    unsafe {
        let next_up = |w: HWND| GetWindow(w, GW_HWNDPREV).ok();
        if std::iter::successors(next_up(h(base)), |w| next_up(*w)).any(|w| w == h(popup)) {
            return false;
        }
        let topmost = |w: HWND| GetWindowLongPtrW(w, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0;
        match next_up(h(base)) {
            Some(over) if topmost(over) == topmost(h(base)) => {
                let _ = SetWindowPos(h(popup), Some(over), 0, 0, 0, 0, flags);
            }
            // (nothing of its own kind is over `base`: directly above it is the top of them)
            _ if topmost(h(base)) => {
                let _ = SetWindowPos(h(popup), Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            }
            _ => {
                // Move the popup into and back out of the topmost band without reordering its
                // owner: without SWP_NOOWNERZORDER, Windows refuses to promote a cross-thread
                // owned popup while its owner is non-topmost, so HWND_NOTOPMOST clamps behind
                // the foreground window and drags the owner underneath it.
                let _ = SetWindowPos(h(popup), Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                let _ = SetWindowPos(h(popup), Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
            }
        }
    }
    true
}

/// Pencereyi mantıksal dikdörtgene taşır (`scale`: pencerenin DPI ölçeği).
pub fn set_rect(hwnd: isize, rect: [f32; 4], scale: f32) {
    let hwnd = h(hwnd);
    let p = |v: f32| (v * scale).round() as i32;
    unsafe {
        // A queued fit can reach the window after it has been maximized (issue 2002).
        if !IsZoomed(hwnd).as_bool() {
            let mut limits = MINMAXINFO::default();
            SendMessageW(hwnd, WM_GETMINMAXINFO, None, Some(LPARAM(&mut limits as *mut _ as isize)));
            let least = (limits.ptMinTrackSize.x, limits.ptMinTrackSize.y);
            let (x, w) = around((rect[0] + rect[2] / 2.0) * scale, p(rect[2]).max(least.0));
            let (y, h) = around((rect[1] + rect[3] / 2.0) * scale, p(rect[3]).max(least.1));
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// Where a side of `length` pixels begins that has `middle` in its middle, and the length. Pure.
///
/// WHY NOT THE ROUNDED CORNER: each file is placed around the middle of the window before it, so an error in one direction adds up and
/// stepping between wide and narrow pictures walked the window across the screen (seen with the window fitted to each file, issue
/// 4759). Windows makes a window that is asked to be smaller than it can be larger to the right and below only (20 pixels a step), and
/// a rounded corner gave a pixel every other step. An odd length has its middle between two pixels: it goes half a pixel back, and
/// the next even one half a pixel on again.
fn around(middle: f32, length: i32) -> (i32, i32) {
    let room = (middle * 2.0).round() as i32 - length;
    ((room + i32::from(length % 2 == 0)).div_euclid(2), length)
}

thread_local! {
    /// Görev çubuğunda görünmeyecek pencerelerin gizli sahibi (pencerenin iş parçacığında yaratılır).
    static OWNER: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

fn hidden_owner() -> isize {
    OWNER.with(|o| {
        if o.get() == 0 {
            let class = crate::wide::wide("STATIC");
            let hw = unsafe {
                CreateWindowExW(
                    Default::default(),
                    PCWSTR(class.as_ptr()),
                    PCWSTR::null(),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if let Ok(hw) = hw {
                o.set(hw.0 as isize);
            }
        }
        o.get()
    })
}

/// Görev çubuğunda görünsün mü. Gizlemek için pencereye gizli bir sahip verilir (araç penceresi
/// stili Windows'un küçük kapat düğmesini başlık çubuğunun altında belirginleştiriyor).
pub fn set_show_in_taskbar(hwnd: isize, show: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(h(hwnd), GWL_EXSTYLE) & !(WS_EX_TOOLWINDOW.0 as isize);
        if show {
            SetWindowLongPtrW(h(hwnd), GWLP_HWNDPARENT, 0);
            SetWindowLongPtrW(h(hwnd), GWL_EXSTYLE, ex | WS_EX_APPWINDOW.0 as isize);
        } else {
            let owner = hidden_owner();
            SetWindowLongPtrW(h(hwnd), GWL_EXSTYLE, ex & !(WS_EX_APPWINDOW.0 as isize));
            if owner != 0 {
                SetWindowLongPtrW(h(hwnd), GWLP_HWNDPARENT, owner);
            }
        }
        let _ = SetWindowPos(h(hwnd), None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Bu adla çalışan bir süreç var mı (ör. "QuickLook.exe"; büyük/küçük harf duyarsız).
pub fn process_running(exe: &str) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(exe) {
                found = true;
                break;
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Whether a point of a client area (device px) lies in the area's top `strip` rows. Pure.
pub fn in_top_strip(p: (i32, i32), width: i32, strip: i32) -> bool {
    p.0 >= 0 && p.0 < width && p.1 >= 0 && p.1 < strip
}

/// Whether the POINTER is over the top `strip` pixel rows of the window's client area right now. The pointer itself is asked: over a
/// caption area a window gets no ordinary mouse messages, and a pointer that leaves the window sends none.
pub fn pointer_in_top_strip(hwnd: isize, strip: i32) -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetCursorPos};
    let (mut p, mut r) = (POINT::default(), RECT::default());
    // SAFETY: plain reads of the pointer's place and of the window's client rectangle
    unsafe {
        if GetCursorPos(&mut p).is_err() || !ScreenToClient(h(hwnd), &mut p).as_bool() || GetClientRect(h(hwnd), &mut r).is_err() {
            return false;
        }
    }
    in_top_strip((p.x, p.y), r.right - r.left, strip)
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_placed_around_each_others_middle_do_not_walk() {
        assert_eq!(super::around(960.0, 418), (751, 418));
        assert_eq!(super::around(960.0, 1266), (327, 1266));
        assert_eq!(super::around(-960.0, 418), (-1169, 418), "a monitor on the left");
        for start in [960.0f32, 959.5, -320.0] {
            let mut middle = start;
            for (i, length) in [418, 1266, 1065, 641, 1065, 418, 641, 1266].into_iter().cycle().take(400).enumerate() {
                let (at, length) = super::around(middle, length);
                middle = at as f32 + length as f32 / 2.0;
                assert!((middle - start).abs() <= 0.5, "step {i}: {start} went to {middle}");
            }
        }
    }

    #[test]
    fn a_maximized_preview_keeps_its_bounds_when_a_fit_runs() {
        use super::{CreateWindowExW, IsZoomed, PCWSTR, set_rect};
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, GetWindowRect, WS_MAXIMIZE, WS_OVERLAPPEDWINDOW};

        // A hidden window can have the maximize style without taking focus from the desktop.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                windows::core::w!("STATIC"),
                PCWSTR::null(),
                WS_OVERLAPPEDWINDOW | WS_MAXIMIZE,
                32, 32, 320, 240,
                None, None, None, None,
            )
        }.expect("create a maximized preview window");
        let (mut before, mut after) = (RECT::default(), RECT::default());
        unsafe {
            let maximized = IsZoomed(hwnd).as_bool();
            let before_result = GetWindowRect(hwnd, &mut before);
            set_rect(hwnd.0 as isize, [52.0, 52.0, 400.0, 300.0], 1.0);
            let after_result = GetWindowRect(hwnd, &mut after);
            let _ = DestroyWindow(hwnd);
            assert!(maximized);
            before_result.unwrap();
            after_result.unwrap();
        }
        assert_eq!((before.left, before.top, before.right, before.bottom), (after.left, after.top, after.right, after.bottom));
    }

    #[test]
    fn the_top_strip_is_the_first_rows_of_the_client_area_and_nothing_outside_it() {
        use super::in_top_strip;
        assert!(in_top_strip((0, 0), 800, 36));
        assert!(in_top_strip((799, 35), 800, 36));
        assert!(!in_top_strip((400, 36), 800, 36), "the first row under the strip");
        assert!(!in_top_strip((800, 10), 800, 36), "right of the window");
        assert!(!in_top_strip((-1, 10), 800, 36));
        assert!(!in_top_strip((400, -1), 800, 36), "above the window");
        assert!(!in_top_strip((400, 10), 800, 0), "no strip");
    }

    #[test]
    fn finds_own_process() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy().into_owned();
        assert!(super::process_running(&name));
        assert!(!super::process_running("bu-surec-yok-123.exe"));
    }

    #[test]
    fn a_window_under_another_is_put_directly_above_it() {
        use super::{CreateWindowExW, GW_HWNDPREV, GetWindow, PCWSTR, put_above, set_topmost};
        use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, WS_POPUP};

        // (never shown: the order holds hidden windows too)
        let make = || unsafe { CreateWindowExW(Default::default(), windows::core::w!("STATIC"), PCWSTR::null(), WS_POPUP, 0, 0, 10, 10, None, None, None, None) }.unwrap();
        let (popup, base) = (make(), make());
        let above = || std::iter::successors(Some(base), |w| unsafe { GetWindow(*w, GW_HWNDPREV) }.ok()).any(|w| w == popup);
        let mut seen = Vec::new();
        for pinned in [false, true] {
            set_topmost(base.0 as isize, pinned);
            seen.push(above());
            assert!(put_above(popup.0 as isize, base.0 as isize));
            seen.push(above());
            assert!(!put_above(popup.0 as isize, base.0 as isize), "nothing left to do");
        }
        unsafe {
            let _ = DestroyWindow(popup);
            let _ = DestroyWindow(base);
        }
        assert_eq!(seen, [false, true, false, true], "under it, above it, and the same when the base is kept on top");
    }

    #[test]
    fn raise_without_focus_restores_a_minimized_window() {
        use super::{CreateWindowExW, IsIconic, PCWSTR, SW_SHOWNOACTIVATE, ShowWindow, raise_without_focus};
        use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, SW_MINIMIZE, WS_OVERLAPPEDWINDOW};

        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                windows::core::w!("STATIC"),
                PCWSTR::null(),
                WS_OVERLAPPEDWINDOW,
                40,
                40,
                240,
                160,
                None,
                None,
                None,
                None,
            )
        }
        .expect("create preview test window");
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
            assert!(IsIconic(hwnd).as_bool(), "window must start minimized");
            raise_without_focus(hwnd.0 as isize);
            let iconic_after = IsIconic(hwnd).as_bool();
            let _ = DestroyWindow(hwnd);
            assert!(!iconic_after, "raise_without_focus must restore a minimized preview");
        }
    }

    #[test]
    fn put_above_does_not_reorder_the_popups_owner() {
        use std::cell::Cell;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, mpsc};
        use super::{
            CreateWindowExW, GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, HWND, HWND_NOTOPMOST, HWND_TOPMOST, LPARAM, PCWSTR, SW_SHOWNOACTIVATE,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindow, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, put_above,
        };
        use windows::Win32::Foundation::{LRESULT, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_BOTTOM, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SW_SHOWNA, TranslateMessage,
            WINDOWPOS, WM_WINDOWPOSCHANGED, WNDCLASSW, WS_EX_NOACTIVATE, WS_POPUP,
        };

        thread_local! {
            static TRACK_ZORDER: Cell<bool> = const { Cell::new(false) };
            static OWNER_ZORDER_CHANGES: Cell<usize> = const { Cell::new(0) };
        }

        unsafe extern "system" fn owner_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            if msg == WM_WINDOWPOSCHANGED && TRACK_ZORDER.with(Cell::get) {
                let pos = unsafe { &*(lp.0 as *const WINDOWPOS) };
                if !pos.flags.contains(SWP_NOZORDER) {
                    OWNER_ZORDER_CHANGES.with(|n| n.set(n.get() + 1));
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
        }

        let pump = || unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        };

        let class = windows::core::w!("RF_TestPutAboveOwner");
        unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(owner_proc), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
        }

        let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let base = unsafe { CreateWindowExW(ex, class, PCWSTR::null(), WS_POPUP, -32000, -32000, 1, 1, None, None, None, None) }
            .expect("create off-screen owner test window");
        unsafe {
            let _ = ShowWindow(base, SW_SHOWNA);
        }
        pump();

        let (tx, rx) = mpsc::channel();
        let done = Arc::new(AtomicBool::new(false));
        let done_worker = done.clone();
        let base_raw = base.0 as isize;
        let worker = std::thread::spawn(move || {
            let popup = unsafe {
                CreateWindowExW(
                    ex,
                    windows::core::w!("STATIC"),
                    PCWSTR::null(),
                    WS_POPUP,
                    -32000,
                    -32000,
                    1,
                    1,
                    Some(HWND(base_raw as *mut _)),
                    None,
                    None,
                    None,
                )
            }
            .expect("create off-screen owned popup test window");
            unsafe {
                let _ = ShowWindow(popup, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(popup, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
            let _ = tx.send(popup.0 as isize);
            while !done_worker.load(Ordering::Acquire) {
                unsafe {
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            unsafe {
                let _ = DestroyWindow(popup);
            }
        });

        let popup_raw = rx.recv().expect("popup window handle");
        let popup = HWND(popup_raw as *mut _);
        // (the tests beside this one raise windows of their own: one that comes, goes or turns topmost in the middle of a try takes the
        // popup with it, so that try is made again. The owner moving is the fault this is about, and is never tried again)
        let (mut moved, mut owner_changes, mut popup_above, mut popup_topmost) = (false, 0, false, false);
        for _ in 0..20 {
            // Put `base` at the very top of the non-topmost band (leaving any hidden IME window below it)
            // while `popup` sits beneath it, so `put_above` takes its top-of-band path.
            let setup = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            for _ in 0..5 {
                unsafe {
                    let _ = SetWindowPos(base, Some(HWND_TOPMOST), 0, 0, 0, 0, setup);
                    let _ = SetWindowPos(base, Some(HWND_NOTOPMOST), 0, 0, 0, 0, setup);
                    let _ = SetWindowPos(popup, Some(HWND_BOTTOM), 0, 0, 0, 0, setup);
                }
                pump();
                let prev = unsafe { GetWindow(base, GW_HWNDPREV) }.ok();
                let prev_top = prev.is_some_and(|w| unsafe { GetWindowLongPtrW(w, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize != 0);
                if prev.is_none() || prev_top {
                    break;
                }
            }

            OWNER_ZORDER_CHANGES.with(|n| n.set(0));
            TRACK_ZORDER.with(|t| t.set(true));
            moved = put_above(popup_raw, base_raw);
            pump();
            TRACK_ZORDER.with(|t| t.set(false));

            owner_changes = OWNER_ZORDER_CHANGES.with(Cell::get);
            popup_above = std::iter::successors(Some(base), |w| unsafe { GetWindow(*w, GW_HWNDPREV) }.ok()).any(|w| w == popup);
            popup_topmost = unsafe { GetWindowLongPtrW(popup, GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize != 0;

            if owner_changes != 0 || (moved && popup_above && !popup_topmost) {
                break;
            }
        }

        done.store(true, Ordering::Release);
        let _ = worker.join();
        unsafe {
            let _ = DestroyWindow(base);
        }

        assert!(moved, "popup started under its owner and had to be moved");
        assert!(popup_above, "popup must end up above its owner");
        assert!(!popup_topmost, "popup must return to the non-topmost band");
        assert_eq!(owner_changes, 0, "putting an owned popup above its owner must not reorder the owner");
    }
}
