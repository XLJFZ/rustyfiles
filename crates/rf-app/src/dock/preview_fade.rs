//! The hover preview fades in and out instead of appearing and vanishing at once. The whole window is faded (`rf_win::dock::fade`),
//! so the live pictures DWM draws into it go with the cards. One preview window, so one fade at a time: a new one takes over from
//! where the last one was.
//!
//! No fade when animations are off (Settings → Appearance → Animations) or the dock runs in its performance mode.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::{App, BackgroundExecutor};
use rf_win::dock::fade;

use crate::settings::Settings;

const IN_MS: u64 = 140;
const OUT_MS: u64 = 110;
const SWAP_OUT_MS: u64 = 70;
const STEP: Duration = Duration::from_millis(8);

/// The fade that is running; a later one makes it stop.
static RUN: AtomicU64 = AtomicU64::new(0);
/// The window's opacity now (255 until the first fade: it is an ordinary window till then).
static NOW: AtomicU8 = AtomicU8::new(255);

pub fn wanted(cx: &App) -> bool {
    !cx.try_global::<Settings>().is_some_and(|s| s.dock_performance) && crate::settings::animations()
}

fn set(hwnd: isize, alpha: u8) {
    fade::set_alpha(hwnd, alpha);
    NOW.store(alpha, Ordering::SeqCst);
}

/// Before the window is shown. A hidden one starts from nothing; one that is still fading out goes on from where it is.
pub fn before_show(hwnd: isize, animate: bool) {
    RUN.fetch_add(1, Ordering::SeqCst);
    if !animate {
        if NOW.load(Ordering::SeqCst) != 255 {
            set(hwnd, 255);
        }
    } else if !fade::is_visible(hwnd) {
        set(hwnd, 0);
    }
}

pub async fn fade_in(hwnd: isize, exec: BackgroundExecutor) {
    go(hwnd, 255, IN_MS, exec).await;
}

/// Fades the window out. False when the preview was opened again meanwhile: the window is then not to be hidden.
pub async fn fade_out(hwnd: isize, animate: bool, exec: BackgroundExecutor) -> bool {
    if !animate {
        return true;
    }
    go(hwnd, 0, OUT_MS, exec).await
}

/// The open preview fades out to become another app's (shorter than a closing one: the next is waiting). Gives the fade's number
/// for [`recover`].
pub async fn dip(hwnd: isize, exec: BackgroundExecutor) -> u64 {
    go(hwnd, 0, SWAP_OUT_MS, exec).await;
    RUN.load(Ordering::SeqCst)
}

/// After a [`dip`] whose next preview did not come (nothing has faded since): the window is still open and must not stay unseen.
pub async fn recover(hwnd: isize, run: u64, exec: BackgroundExecutor) {
    exec.timer(Duration::from_millis(300)).await;
    if RUN.load(Ordering::SeqCst) == run && fade::is_visible(hwnd) && NOW.load(Ordering::SeqCst) != 255 {
        go(hwnd, 255, IN_MS, exec).await;
    }
}

async fn go(hwnd: isize, to: u8, full_ms: u64, exec: BackgroundExecutor) -> bool {
    let run = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    let from = NOW.load(Ordering::SeqCst);
    let span = fade::span_ms(from, to, full_ms);
    let started = Instant::now();
    loop {
        let t = if span == 0 { 1.0 } else { started.elapsed().as_millis() as f32 / span as f32 };
        let alpha = fade::alpha_at(from, to, t);
        if alpha != NOW.load(Ordering::SeqCst) {
            set(hwnd, alpha);
        }
        if t >= 1.0 {
            return true;
        }
        exec.timer(STEP).await;
        if RUN.load(Ordering::SeqCst) != run {
            return false;
        }
    }
}
