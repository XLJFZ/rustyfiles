//! Windows that change their own icon while they are in the dock, and windows that were too busy to say which one they have.
//!
//! WHY. The dock asks a window for its icon (`WM_GETICON`) when the window comes, and kept that answer. A game that is still loading
//! does not answer in time, so it stood in the dock under the icon of `javaw.exe` for good; and one that sets its icon later (a
//! Minecraft mod pack with its own) was never asked again. Windows' taskbar shows both.
//!
//! HOW. Whoever asks a window for its icon says here what came back ([`read`]). Windows sends `HSHELL_REDRAW` to every shell hook window
//! when a window's title or icon changes (seen on Windows 11 26300 for `WM_SETICON`), and `HSHELL_WINDOWDESTROYED` when it is gone;
//! `attention`'s hook hands both on ([`redrawn`], [`destroyed`]).
//! A worker then asks the window again, at most once a second however often a title changes, and only a window that now has another icon
//! is news. A window that did not answer is asked again every few seconds, for a while. Nothing runs when no window waits.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Changes that come within this time are looked at together.
const GATHER: Duration = Duration::from_secs(1);
/// How often, and how many times, a window that does not answer is asked again (about three minutes, a large mod pack's start).
const ASK_AGAIN: Duration = Duration::from_secs(4);
const MAX_ASKS: u32 = 45;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Seen {
    /// The icon's handle (0: it has none). `None`: the window did not answer.
    icon: Option<isize>,
    asks: u32,
    /// Counts the changes; the dock loads an app's icon again when its window's number is another one.
    generation: u64,
}

static SEEN: Mutex<Option<HashMap<isize, Seen>>> = Mutex::new(None);
static WAKE: OnceLock<Sender<isize>> = OnceLock::new();

fn with<R>(f: impl FnOnce(&mut HashMap<isize, Seen>) -> R) -> R {
    f(SEEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// A window was asked for its icon and the picture drawn is made from this answer (`None`: no answer in time).
pub(super) fn read(hwnd: isize, icon: Option<isize>) {
    with(|m| m.entry(hwnd).or_default().icon = icon);
    if icon.is_none() {
        wake(hwnd);
    }
}

/// Windows says that the title or the icon of `hwnd` changed. Called on the hook's thread: nothing is asked here.
pub(super) fn redrawn(hwnd: isize) {
    if with(|m| m.contains_key(&hwnd)) {
        wake(hwnd);
    }
}

/// Windows says `hwnd` is gone: drop its entry so closed windows do not stay in `SEEN` and a recycled handle starts fresh.
pub(super) fn destroyed(hwnd: isize) {
    with(|m| {
        m.remove(&hwnd);
    });
}

/// How many times the icon of `hwnd` was found changed (0: never).
pub fn generation(hwnd: isize) -> u64 {
    with(|m| m.get(&hwnd).map_or(0, |s| s.generation))
}

fn wake(hwnd: isize) {
    if let Some(tx) = WAKE.get() {
        let _ = tx.send(hwnd);
    }
}

/// Starts the worker (once per process). `changed` is called on it when a window has another icon than the one that was read.
pub fn start(changed: impl Fn() + Send + 'static) {
    let (tx, rx) = channel();
    if WAKE.set(tx).is_err() {
        return;
    }
    if let Err(e) = std::thread::Builder::new().name("rf-dock-iconwatch".into()).spawn(move || run(&rx, changed)) {
        log::warn!("dock: cannot follow the windows' icons: {e}");
    }
}

fn run(rx: &Receiver<isize>, changed: impl Fn()) {
    let mut silent: HashSet<isize> = HashSet::new();
    let mut asked = Instant::now();
    loop {
        let first = if silent.is_empty() {
            match rx.recv() {
                Ok(h) => Some(h),
                Err(_) => return,
            }
        } else {
            match rx.recv_timeout(ASK_AGAIN.saturating_sub(asked.elapsed())) {
                Ok(h) => Some(h),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        let mut due: HashSet<isize> = first.into_iter().collect();
        if !due.is_empty() {
            std::thread::sleep(GATHER);
            due.extend(rx.try_iter());
        }
        // (by the clock, not by a pause in the news: another program's title may change all the time)
        if asked.elapsed() >= ASK_AGAIN {
            due.extend(silent.drain());
            asked = Instant::now();
        }
        let mut any = false;
        for hwnd in due {
            if !with(|m| m.contains_key(&hwnd)) {
                silent.remove(&hwnd);
                continue;
            }
            let answer = super::icons::asked_icon(hwnd);
            let alive = answer.is_some() || super::winops::WinRef::of(hwnd).is_some();
            match with(|m| looked(m, hwnd, answer, alive)) {
                Look::Changed => any = true,
                Look::AskAgain => {
                    silent.insert(hwnd);
                }
                Look::Same => {
                    silent.remove(&hwnd);
                }
            }
        }
        if any {
            log::debug!("dock: a window has another icon");
            changed();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Same,
    Changed,
    AskAgain,
}

/// What an answer means for what is known of the window. Pure.
fn looked(m: &mut HashMap<isize, Seen>, hwnd: isize, answer: Option<isize>, alive: bool) -> Look {
    let Some(s) = m.get_mut(&hwnd) else { return Look::Same };
    if !alive {
        m.remove(&hwnd);
        return Look::Same;
    }
    match answer {
        None if s.asks >= MAX_ASKS => Look::Same,
        None => {
            s.asks += 1;
            Look::AskAgain
        }
        Some(_) if s.icon == answer => {
            s.asks = 0;
            Look::Same
        }
        // (a window that has no icon of its own now keeps the picture it had, unless that was drawn without its answer)
        Some(_) => {
            s.icon = answer;
            s.asks = 0;
            s.generation += 1;
            Look::Changed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(icon: Option<isize>) -> HashMap<isize, Seen> {
        HashMap::from([(7, Seen { icon, ..Seen::default() })])
    }

    #[test]
    fn a_window_that_answers_later_is_news_once() {
        let mut m = seen(None);
        assert_eq!(looked(&mut m, 7, None, true), Look::AskAgain);
        assert_eq!(m[&7].generation, 0);
        assert_eq!(looked(&mut m, 7, Some(100), true), Look::Changed);
        assert_eq!(m[&7].generation, 1);
        assert_eq!(looked(&mut m, 7, Some(100), true), Look::Same, "a new title under the same icon");
    }

    #[test]
    fn another_icon_is_news_and_a_busy_moment_is_not() {
        let mut m = seen(Some(100));
        assert_eq!(looked(&mut m, 7, None, true), Look::AskAgain);
        assert_eq!(looked(&mut m, 7, Some(100), true), Look::Same);
        assert_eq!(looked(&mut m, 7, Some(200), true), Look::Changed);
    }

    #[test]
    fn a_window_that_never_answers_is_left_alone_in_the_end() {
        let mut m = seen(None);
        for _ in 0..MAX_ASKS {
            assert_eq!(looked(&mut m, 7, None, true), Look::AskAgain);
        }
        assert_eq!(looked(&mut m, 7, None, true), Look::Same);
    }

    #[test]
    fn a_closed_window_is_forgotten_and_an_unknown_one_is_not_looked_at() {
        let mut m = seen(Some(100));
        assert_eq!(looked(&mut m, 8, Some(1), true), Look::Same);
        assert_eq!(looked(&mut m, 7, None, false), Look::Same);
        assert!(m.is_empty());
    }

    #[test]
    fn a_destroyed_window_is_forgotten_before_its_handle_is_reused() {
        const HWND: isize = -0x4283_0001;
        read(HWND, None);
        with(|m| {
            let s = m.get_mut(&HWND).unwrap();
            s.asks = MAX_ASKS;
            s.generation = 2;
        });
        destroyed(HWND);
        assert_eq!(generation(HWND), 0);
        assert!(!with(|m| m.contains_key(&HWND)));
        // Windows recycles the handle for a new window that is busy at startup.
        read(HWND, None);
        assert_eq!(generation(HWND), 0);
        assert_eq!(with(|m| looked(m, HWND, None, true)), Look::AskAgain);
        destroyed(HWND);
    }
}
