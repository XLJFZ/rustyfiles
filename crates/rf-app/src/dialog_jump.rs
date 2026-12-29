//! Windows' own Open / Save windows go to the folder that is open in rustyfiles (`Settings::dialog_windows_jump`, off by default): by
//! themselves as they open (`Settings::dialog_windows_jump_at_start`), along when the user goes to another folder in rustyfiles
//! (`Settings::dialog_windows_follow`), and with the quick jump's keys (Ctrl+G) at any time. How the window is asked to:
//! `rf_win::dialog_jump`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui::App;
use rf_win::dialog_jump::Why;

use crate::settings::Settings;

/// The keys held now (None: none).
static HELD: Mutex<Option<String>> = Mutex::new(None);

/// The keys of the quick jump in rustyfiles' own windows, the user's own ones included. A command without keys keeps Ctrl+G here: this
/// has a switch of its own. Keys that are a letter with Shift or AltGr are not held where a file's name is typed: Ctrl+G there too.
pub fn keys(s: &Settings) -> String {
    s.keybindings.keys_of("QuickJump").filter(|k| rf_win::dialog_jump::takes(k)).unwrap_or("ctrl-g").to_string()
}

/// Settings applied.
pub fn sync(s: &Settings) {
    // (one process holds the keys, the one that has HyperSearch's)
    if !crate::quick_search::hotkey_owner() {
        return;
    }
    let want = s.dialog_windows_jump.then(|| keys(s));
    let mut held = HELD.lock().unwrap();
    if *held == want {
        return;
    }
    if !rf_win::dialog_jump::set(want.as_deref()) {
        log::warn!("the keys for Windows' Open / Save windows could not be set");
    }
    *held = want;
}

/// Routes a press to the app (call once at startup).
pub fn init(cx: &mut App) {
    if !crate::quick_search::hotkey_owner() {
        return;
    }
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<(isize, Why)>();
    rf_win::dialog_jump::set_handler(move |dialog, why| {
        let _ = tx.unbounded_send((dialog, why));
    });
    cx.spawn(async move |cx| {
        use futures::StreamExt;
        use futures::future::{Either, pending, select};
        let mut follow = Follow::default();
        loop {
            // (looked at only while such a window is open, and only with the switch on)
            let tick = match follow.dialog {
                0 => Either::Left(pending::<()>()),
                _ => Either::Right(cx.background_executor().timer(LOOK)),
            };
            let told = match select(rx.next(), Box::pin(tick)).await {
                Either::Left((None, _)) => return,
                Either::Left((told, _)) => told,
                Either::Right(_) => None,
            };
            let (at_start, along, folder, in_app) = cx.update(|cx| {
                let s = cx.global::<Settings>();
                (s.dialog_windows_jump_at_start, s.dialog_windows_follow, open_folder(cx), cx.active_window().is_some())
            });
            match told {
                Some((dialog, why @ (Why::Keys | Why::Opened(_)))) => {
                    let opened = if let Why::Opened(o) = why { Some(o) } else { None };
                    if opened.is_some() && !at_start {
                        continue;
                    }
                    let Some(folder) = folder else {
                        log::info!("Windows' Open / Save window: no folder is open");
                        continue;
                    };
                    follow.went(dialog, &folder);
                    take(dialog, folder, opened);
                }
                _ => {
                    let dialog = if along { rf_win::dialog_jump::used_last() } else { None };
                    let in_dialog = dialog.is_some_and(rf_win::dialog_jump::is_in_front);
                    if let Some(folder) = follow.look(dialog.unwrap_or(0), folder, in_app, in_dialog, Instant::now()) {
                        take_along(follow.dialog, folder);
                    }
                }
            }
        }
    })
    .detach();
}

/// Takes `dialog` to `folder`: the keys were pressed in it, or it has just opened.
fn take(dialog: isize, folder: PathBuf, opened: Option<rf_win::dialog_jump::Opened>) {
    // (one that was to go along to a folder before this one does not any more)
    ALONG.fetch_add(1, Ordering::AcqRel);
    // (a thread of its own, not one of the few the interface shares: a window that hangs is waited for)
    let took = std::thread::Builder::new().name("rf-dialog-go".into()).spawn(move || {
        // (a drive that sleeps gets the time to wake; a server that is gone is given up on. By itself the window goes at once or
        // not at all: a moment later the user may be in it, in a folder of their own choice)
        if !opens(&folder, opened.map_or(Duration::from_secs(5), |o| o.left())) {
            log::info!("Windows' Open / Save window: the open folder does not answer");
            return;
        }
        if opened.is_none() && !rf_win::dialog_jump::is_in_front(dialog) {
            log::info!("Windows' Open / Save window: another window came to the front meanwhile");
            return;
        }
        match rf_win::dialog_jump::go(dialog, &folder, opened) {
            Ok(went) => log::info!("Windows' Open / Save window: to the open folder: {went:?}"),
            Err(e) => log::warn!("Windows' Open / Save window could not be taken to the open folder: {e:#}"),
        }
    });
    if let Err(e) = took {
        log::warn!("Windows' Open / Save window: {e}");
    }
}

/// Counts the folders a window was to be taken to: only the last one is meant.
static ALONG: AtomicU64 = AtomicU64::new(0);

/// Takes `dialog`, wherever it lies, along to `folder`, where the user has gone in rustyfiles.
fn take_along(dialog: isize, folder: PathBuf) {
    let this = ALONG.fetch_add(1, Ordering::AcqRel) + 1;
    let took = std::thread::Builder::new().name("rf-dialog-along".into()).spawn(move || {
        let along = rf_win::dialog_jump::Along::new(dialog);
        if !opens(&folder, Duration::from_secs(5)) {
            log::info!("Windows' Open / Save window: the folder to go along to does not answer");
            return;
        }
        match along.go(&folder, || ALONG.load(Ordering::Acquire) == this) {
            Ok(went) => log::info!("Windows' Open / Save window: along to the folder: {went:?}"),
            Err(e) => log::warn!("Windows' Open / Save window could not be taken along: {e:#}"),
        }
    });
    if let Err(e) = took {
        log::warn!("Windows' Open / Save window: {e}");
    }
}

/// How often the folder open in rustyfiles is looked at while an Open / Save window is open. WHY looked at, and not told: the pane in use,
/// the tab, the window and the way through the folders each change it, in many places.
const LOOK: Duration = Duration::from_millis(100);
/// How long the user has to stay in a folder: on the way through several, the window does not go to each.
const STAYS: Duration = Duration::from_millis(400);

/// When the Open / Save window used last goes along with rustyfiles.
#[derive(Default)]
struct Follow {
    /// 0: none is open.
    dialog: isize,
    /// The folder that was open in rustyfiles when the user came to the window, or that it was taken to since.
    known: Option<PathBuf>,
    /// Another one the user has gone to since, and when.
    next: Option<(PathBuf, Instant)>,
}

impl Follow {
    /// The window was taken to `folder` another way.
    fn went(&mut self, dialog: isize, folder: &Path) {
        if self.dialog == dialog {
            (self.known, self.next) = (Some(folder.to_path_buf()), None);
        }
    }

    /// The folder to take the window to now. `dialog`: the one used last; `folder`: the one open in rustyfiles (none: Home, a server);
    /// `in_app`, `in_dialog`: where the user is. Pure.
    fn look(&mut self, dialog: isize, folder: Option<PathBuf>, in_app: bool, in_dialog: bool, now: Instant) -> Option<PathBuf> {
        if dialog != self.dialog {
            *self = Follow { dialog, known: folder, next: None };
            return None;
        }
        let same = |a: &Path, b: &Path| a.as_os_str().eq_ignore_ascii_case(b.as_os_str());
        let Some(folder) = folder.filter(|f| !self.known.as_ref().is_some_and(|k| same(k, f))) else {
            self.next = None;
            return None;
        };
        let since = match &self.next {
            Some((next, since)) if same(next, &folder) => *since,
            // (nobody went there: a drive was pulled out, or a window was closed and another one's folder counts now)
            _ if !in_app => {
                (self.known, self.next) = (Some(folder), None);
                return None;
            }
            _ => {
                self.next = Some((folder.clone(), now));
                now
            }
        };
        // (back in the window already: every moment later is one in which Enter may be pressed)
        if !in_dialog && now.saturating_duration_since(since) < STAYS {
            return None;
        }
        (self.known, self.next) = (Some(folder.clone()), None);
        Some(folder)
    }
}

/// The folder of the rustyfiles window used last, and only that one: going to another without a word, the file would be saved where
/// nobody looks for it.
fn open_folder(cx: &mut App) -> Option<PathBuf> {
    crate::workspace::active_folder(cx).filter(|p| !rf_win::ftp::is_remote(p))
}

/// Whether the files of `folder` can be listed, known within `limit` (a server that is gone takes far longer). WHY not only whether it is
/// there: the window answers a folder that may not be read with a message.
fn opens(folder: &Path, limit: Duration) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let folder = folder.to_path_buf();
    std::thread::spawn(move || {
        let _ = tx.send(std::fs::read_dir(folder).is_ok());
    });
    rx.recv_timeout(limit) == Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{Duration, Follow, Instant, PathBuf, Settings, keys};

    /// A window that is followed, with the user in rustyfiles (or in the window), told in milliseconds.
    struct Try(Follow, Instant);

    impl Try {
        fn new(dialog: isize, folder: &str) -> Try {
            let mut t = Try(Follow::default(), Instant::now());
            assert_eq!(t.0.look(dialog, Some(folder.into()), false, true, t.1), None, "it has just opened: nobody went anywhere");
            t
        }
        fn at(&mut self, ms: u64, folder: &str, in_app: bool) -> Option<PathBuf> {
            self.0.look(self.0.dialog, Some(folder.into()), in_app, !in_app, self.1 + Duration::from_millis(ms))
        }
        fn app(&mut self, ms: u64, folder: &str) -> Option<PathBuf> {
            self.at(ms, folder, true)
        }
    }

    #[test]
    fn a_window_goes_along_to_the_other_pane_and_back_once_each() {
        let mut t = Try::new(1, r"C:\left");
        assert_eq!(t.app(0, r"C:\right"), None);
        assert_eq!(t.app(399, r"C:\right"), None);
        assert_eq!(t.app(400, r"C:\right"), Some(r"C:\right".into()));
        assert_eq!(t.app(5000, r"C:\right"), None, "it is there");
        assert_eq!((t.app(5100, r"C:\left"), t.app(5500, r"C:\left")), (None, Some(r"C:\left".into())));
    }

    #[test]
    fn looking_into_rustyfiles_takes_no_window_along() {
        let mut t = Try::new(1, r"C:\left");
        assert_eq!(t.app(0, r"C:\left"), None);
        assert_eq!(t.app(9000, r"c:\LEFT"), None);
        // to the other pane and back before it went
        assert_eq!((t.app(9100, r"C:\right"), t.app(9200, r"C:\left"), t.app(9900, r"C:\left")), (None, None, None));
        // Home, and back to the same folder
        assert_eq!(t.0.look(1, None, true, false, t.1), None);
        assert_eq!(t.app(9950, r"C:\left"), None);
        assert_eq!(t.app(9990, r"C:\left"), None);
    }

    #[test]
    fn on_the_way_through_folders_only_the_last_one_counts() {
        let mut t = Try::new(1, r"C:\");
        for (ms, folder) in [(0, r"C:\a"), (300, r"C:\a\b"), (600, r"C:\a\b\c"), (900, r"C:\a\b\c")] {
            assert_eq!(t.app(ms, folder), None, "{folder}");
        }
        assert_eq!(t.app(1000, r"C:\a\b\c"), Some(r"C:\a\b\c".into()));
    }

    #[test]
    fn a_window_the_user_is_back_in_goes_at_once() {
        let mut t = Try::new(1, r"C:\left");
        assert_eq!(t.app(0, r"C:\right"), None);
        assert_eq!(t.at(100, r"C:\right", false), Some(r"C:\right".into()));
        assert_eq!(t.at(200, r"C:\right", false), None);
    }

    #[test]
    fn a_folder_nobody_went_to_takes_no_window_along() {
        // (its drive was pulled out while the user is in the window)
        let mut t = Try::new(1, r"E:\photos");
        assert_eq!(t.at(0, r"C:\", false), None);
        assert_eq!((t.app(100, r"C:\"), t.app(9000, r"C:\")), (None, None), "nor when they look into rustyfiles later");
        assert_eq!((t.app(9100, r"C:\work"), t.app(9500, r"C:\work")), (None, Some(r"C:\work".into())));
    }

    #[test]
    fn only_what_changes_while_a_window_is_the_one_used_last_counts() {
        let mut t = Try::new(1, r"C:\left");
        assert_eq!(t.app(0, r"C:\right"), None);
        let at = t.1 + Duration::from_millis(900);
        assert_eq!(t.0.look(2, Some(r"C:\right".into()), false, true, at), None, "another window came");
        assert_eq!(t.app(2000, r"C:\right"), None);
        // taken there with the keys
        t.0.went(2, std::path::Path::new(r"C:\left"));
        assert_eq!((t.app(2100, r"C:\left"), t.app(3000, r"C:\left")), (None, None));
        t.0.went(1, std::path::Path::new(r"C:\other"));
        assert_eq!(t.app(3100, r"C:\left"), None, "that was the other window");
    }

    #[test]
    fn the_keys_are_those_of_the_quick_jump() {
        let mut s = Settings::default();
        assert_eq!(keys(&s), "ctrl-g");
        s.keybindings.record("ctrl-shift-j", "QuickJump");
        assert_eq!(keys(&s), "ctrl-shift-j");
        s.keybindings.record(&crate::keymap_editor::cleared_key("QuickJump"), "QuickJump");
        assert_eq!(keys(&s), "ctrl-g", "its own switch turns it off, not the command's missing keys");
        s.keybindings.record("shift-j", "QuickJump");
        assert_eq!(keys(&s), "ctrl-g", "a capital J stays one in the file name box");
    }
}
