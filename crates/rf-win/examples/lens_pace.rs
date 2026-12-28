//! How evenly the glass engine draws a sliding lens in a window that never has the focus (the Alt+Tab panel): opens such a window for a
//! few seconds over a plate that is still or repaints all the time, moves the lens every 400 ms and prints the gaps between the draws.
//!   cargo run -p rf-win --example lens_pace -- [still|moving]
use std::time::{Duration, Instant};

use rf_win::glass::{self, GlassOptions, LensSpec};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, a, b) }
}

fn make(class: PCWSTR, x: i32, y: i32, wd: i32, ht: i32, ex: WINDOW_EX_STYLE) -> HWND {
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class, ..Default::default() });
        let h = CreateWindowExW(ex | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT, class, w!("lens pace"), WS_POPUP, x, y, wd, ht, None, None, None, None).unwrap();
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        h
    }
}

fn pump() {
    let mut m = MSG::default();
    while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe { DispatchMessageW(&m) };
    }
}

fn paint(h: HWND, i: u32) {
    unsafe {
        let dc = GetDC(Some(h));
        for k in 0..12i32 {
            let c = (i * 7 + k as u32 * 20) % 200;
            let b = CreateSolidBrush(COLORREF(c | (c << 9) | ((200 - c) << 16)));
            FillRect(dc, &RECT { left: k * 100, top: 0, right: k * 100 + 100, bottom: 300 }, b);
            let _ = DeleteObject(b.into());
        }
        ReleaseDC(Some(h), dc);
    }
}

fn main() {
    let moving = std::env::args().nth(1).as_deref() == Some("moving");
    let plate = make(w!("LensPacePlate"), 60, 60, 1200, 300, WINDOW_EX_STYLE(0));
    paint(plate, 0);
    let win = make(w!("LensPaceGlass"), 80, 80, 1160, 260, WS_EX_NOREDIRECTIONBITMAP);
    let id = win.0 as isize;
    glass::attach_with(id, GlassOptions::window(true));
    let lens = |k: usize| LensSpec { key: k as u64 + 1, rect: [20.0 + 280.0 * (k % 4) as f32, 20.0, 260.0, 220.0], clip: [0.0, 0.0, 1160.0, 260.0], radius: 12.0 };
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1200) {
        pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    glass::set_lens(id, 0, Some(lens(0)), false);
    std::thread::sleep(Duration::from_millis(300));
    let (mut gaps, mut firsts, mut seq, mut n) = (vec![], vec![], glass::present_seq(id), 0u32);
    for k in 1..15 {
        glass::set_lens(id, 0, Some(lens(k)), true);
        let start = Instant::now();
        let (mut last, mut first, mut painted) = (start, true, start);
        while start.elapsed() < Duration::from_millis(400) {
            pump();
            if moving && painted.elapsed() >= Duration::from_millis(7) {
                n += 1;
                paint(plate, n);
                painted = Instant::now();
            }
            let s = glass::present_seq(id);
            if s != seq {
                seq = s;
                let g = last.elapsed().as_secs_f64() * 1000.0;
                if first { firsts.push(g) } else { gaps.push(g) }
                first = false;
                last = Instant::now();
            }
            std::thread::sleep(Duration::from_micros(300));
        }
    }
    gaps.sort_by(f64::total_cmp);
    firsts.sort_by(f64::total_cmp);
    let at = |v: &[f64], q: f64| v.get(((v.len() as f64 - 1.0) * q) as usize).copied().unwrap_or(f64::NAN);
    println!("{} ({:?}): {} draws in 14 slides, gap median {:.1} ms, 90 % {:.1}, 99 % {:.1}, longest {:.1}; gaps over 12 ms: {}; first draw median {:.1}, longest {:.1}",
        if moving { "moving" } else { "still" }, glass::state(id), gaps.len(), at(&gaps, 0.5), at(&gaps, 0.9), at(&gaps, 0.99), at(&gaps, 1.0), gaps.iter().filter(|g| **g > 12.0).count(), at(&firsts, 0.5), at(&firsts, 1.0));
    glass::detach(id);
    unsafe {
        let _ = DestroyWindow(win);
        let _ = DestroyWindow(plate);
    }
}
