//! A pop-up's opacity as a whole (the dock's hover preview fades in and out with it): the window is made a layered one and Windows
//! blends everything it shows, what the app draws and what DWM draws into it alike, at the given strength.

use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, IsWindowVisible, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW, WS_EX_LAYERED};

/// Shows the whole window at `alpha` of 255. The window becomes a layered one the first time (it stays one: a layered window at 255
/// looks as it did before).
pub fn set_alpha(hwnd: isize, alpha: u8) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_LAYERED.0 == 0 {
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as isize);
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA);
    }
}

/// The window is on the screen (shown, whatever its opacity).
pub fn is_visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(HWND(hwnd as *mut _)).as_bool() }
}

/// The opacity `t` of the way (0..=1) from `from` to `to`, slowing down towards the end.
pub fn alpha_at(from: u8, to: u8, t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - t).powi(3);
    (from as f32 + (to as f32 - from as f32) * eased).round().clamp(0.0, 255.0) as u8
}

/// How long a fade of `full_ms` takes when it starts at `from` instead of at the far end: a fade that turns round half way takes
/// half the time.
pub fn span_ms(from: u8, to: u8, full_ms: u64) -> u64 {
    full_ms * (from as i32 - to as i32).unsigned_abs() as u64 / 255
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_starts_and_ends_on_its_ends_and_never_turns_back() {
        assert_eq!(alpha_at(0, 255, 0.0), 0);
        assert_eq!(alpha_at(0, 255, 1.0), 255);
        assert_eq!(alpha_at(255, 0, 1.0), 0);
        assert_eq!(alpha_at(0, 255, 7.0), 255);
        let up: Vec<u8> = (0..=20).map(|i| alpha_at(0, 255, i as f32 / 20.0)).collect();
        assert!(up.windows(2).all(|w| w[0] <= w[1]), "{up:?}");
        let down: Vec<u8> = (0..=20).map(|i| alpha_at(255, 0, i as f32 / 20.0)).collect();
        assert!(down.windows(2).all(|w| w[0] >= w[1]), "{down:?}");
    }

    #[test]
    fn a_fade_that_turns_round_takes_its_share_of_the_time() {
        assert_eq!(span_ms(0, 255, 140), 140);
        assert_eq!(span_ms(255, 255, 140), 0);
        assert!((span_ms(128, 255, 140) as i64 - 70).abs() <= 1);
        assert!((span_ms(128, 0, 110) as i64 - 55).abs() <= 1);
    }
}
