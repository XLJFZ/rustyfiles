//! A theme chosen while rustyfiles is the Windows shell gets its wallpaper (issue 905). Windows' theme engine writes `CurrentTheme`
//! and then asks Explorer for the picture; with no Explorer the picture never changed. Here `CurrentTheme` and
//! `Explorer\Wallpapers\BackgroundType` are watched (registry notifications, no polling) and the theme's wallpaper is put on the
//! desktop with `rf_win::desktop::themewall`. Its `[Slideshow]` list is rotated only while Windows reports slideshow mode (issue 5427).
//!
//! Only in a host the guard started as the shell, and only while no Explorer owns the shell window (Explorer does it itself then).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{RecvTimeoutError, Receiver};
use rf_win::desktop::regnotify::{RegWatch, watch_keys_with};
use rf_win::desktop::themewall::{self, ThemeSlideshow};
use rf_win::shellhost::ShellMode;

const THEMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes";
const WALLPAPERS: &str = rf_core::desktop::wallpaper::KEY_WALLPAPERS;

static WATCH: Mutex<Option<RegWatch>> = Mutex::new(None);

/// How long after a theme was chosen its slideshow may still put its first picture up: Windows writes the theme and the background's
/// type one after the other, so the type can be the old one when the theme is seen.
const THEME_SETTLES: Duration = Duration::from_secs(10);

struct ActiveSlideshow {
    theme: PathBuf,
    slideshow: ThemeSlideshow,
    next_at: Instant,
}

/// Starts the watch for the rest of the process. Call once, in a host the guard started as the shell.
pub fn watch() {
    let initial = themewall::current_theme();
    let last: Arc<Mutex<Option<PathBuf>>> = Arc::new(Mutex::new(initial.clone()));
    let (tx, rx) = crossbeam_channel::unbounded();
    let changed_tx = tx.clone();
    let w = watch_keys_with(
        &[THEMES, WALLPAPERS],
        false,
        Arc::new(move |key| {
            let now = themewall::current_theme();
            let changed = key == THEMES;
            if changed {
                let mut seen = last.lock().unwrap_or_else(|e| e.into_inner());
                if *seen == now {
                    return;
                }
                seen.clone_from(&now);
            }
            if let Err(e) = changed_tx.send((now, changed)) {
                log::warn!("shell: theme wallpaper update was not queued: {e}");
            }
        }),
    );
    *WATCH.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
    if let Err(e) = tx.send((initial, false)) {
        log::warn!("shell: initial theme wallpaper was not queued: {e}");
    }
    if let Err(e) = std::thread::Builder::new().name("rf-theme-wallpaper".into()).spawn(move || follow_theme(rx)) {
        log::warn!("shell: theme wallpaper follower could not start: {e}");
    }
}

fn follow_theme(rx: Receiver<(Option<PathBuf>, bool)>) {
    let mut active: Option<ActiveSlideshow> = None;
    let mut chosen_at: Option<Instant> = None;
    loop {
        let wait = active
            .as_ref()
            .map(|s| s.next_at.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_secs(24 * 60 * 60));
        match rx.recv_timeout(wait) {
            Ok((theme, changed)) => {
                if changed {
                    chosen_at = Some(Instant::now());
                }
                let fresh = chosen_at.is_some_and(|t| t.elapsed() < THEME_SETTLES);
                active = theme.and_then(|theme| configure_theme(theme, changed, fresh));
                if active.is_some() {
                    chosen_at = None;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let Some(slideshow) = active.as_mut() else { continue };
                if !themewall::windows_slideshow_active() {
                    log::info!("shell: theme slideshow stopped because Windows is no longer using a slideshow background");
                    active = None;
                    continue;
                }
                match themewall::slideshow(&slideshow.theme) {
                    Ok(Some(latest)) => slideshow.slideshow = latest,
                    Ok(None) => {
                        log::warn!("shell: the active theme no longer has a slideshow");
                        active = None;
                        continue;
                    }
                    Err(why) => {
                        log::warn!("shell: the active theme slideshow could not be reread: {why}");
                        active = None;
                        continue;
                    }
                }
                // (a picture the user chose meanwhile stays; the turns go on once a picture of the slideshow is back)
                if super::live::current() == Some(ShellMode::Shell)
                    && themewall::shows_slideshow(&slideshow.slideshow, themewall::current_wallpaper().as_deref())
                {
                    if let Err(why) = advance(&slideshow.theme, &slideshow.slideshow) {
                        log::warn!("shell: slideshow did not advance: {why}");
                    }
                }
                slideshow.next_at = Instant::now() + Duration::from_millis(slideshow.slideshow.interval_ms);
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// `changed`: this call is about a theme chosen now. `fresh`: one was chosen a moment ago and its slideshow has not started yet.
fn configure_theme(theme: PathBuf, changed: bool, fresh: bool) -> Option<ActiveSlideshow> {
    if super::live::current() != Some(ShellMode::Shell) {
        return None;
    }
    match themewall::slideshow(&theme) {
        Ok(Some(slideshow)) => {
            if !themewall::windows_slideshow_active() {
                log::info!("shell: theme slideshow was not started because Windows is not using a slideshow background");
                return None;
            }
            // Only a theme chosen just now puts its picture up at once: at a start, or when Windows writes the background's type, the
            // picture that is there may be one the user chose.
            if fresh {
                let Some(picture) = themewall::next_picture(&slideshow, None, random_seed()) else { return None };
                if let Err(why) = themewall::apply_slideshow_picture(&theme, &picture) {
                    log::info!("shell: slideshow was left as it is: {why}");
                    return None;
                }
            }
            log::info!("shell: the theme slideshow is running");
            Some(ActiveSlideshow { theme, next_at: Instant::now() + Duration::from_millis(slideshow.interval_ms), slideshow })
        }
        Ok(None) => {
            if !changed {
                return None;
            }
            match themewall::apply(&theme) {
                Ok(_) => log::info!("shell: a theme was chosen, its wallpaper is on the desktop"),
                Err(why) => log::info!("shell: a theme was chosen, its wallpaper was left as it is: {why}"),
            }
            None
        }
        Err(why) => {
            log::info!("shell: a theme was chosen, its wallpaper was left as it is: {why}");
            None
        }
    }
}

fn advance(theme: &std::path::Path, slideshow: &ThemeSlideshow) -> Result<(), String> {
    if !themewall::windows_slideshow_active() {
        return Err("Windows is no longer using a slideshow background".into());
    }
    let Some(picture) = themewall::next_picture(slideshow, themewall::current_wallpaper().as_deref(), random_seed()) else {
        return Err("the theme slideshow has no pictures".into());
    };
    themewall::apply_slideshow_picture(theme, &picture).map(|_| ())
}

fn random_seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0)
}

/// Advances a theme slideshow while RustyFiles owns the shell (issue 5384).
/// `false` means the current theme has no slideshow definition.
pub fn advance_slideshow() -> anyhow::Result<bool> {
    if super::live::current() != Some(ShellMode::Shell) {
        return Ok(false);
    }
    if !themewall::windows_slideshow_active() {
        // WHY (PR #5427): do not let the caller fall through to Explorer's slideshow service after Windows switches to a picture.
        return Ok(true);
    }
    let Some(theme) = themewall::current_theme() else { return Ok(false) };
    let Some(slideshow) = themewall::slideshow(&theme).map_err(|e| anyhow::anyhow!("{e}"))? else { return Ok(false) };
    advance(&theme, &slideshow).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(true)
}
