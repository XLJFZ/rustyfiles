//! An app started from a dock opens on that dock's screen (Settings › Dock › "Open pinned apps on their Dock's screen", issue 5627).
//!
//! Windows is told the monitor at every start (`rf_win::shell::launch_monitor`), but a program that remembers its place, or hands
//! over to a copy that runs, opens where it likes. So its first new window is moved when it is there, once: a program that puts
//! itself back wins. A start that only brings an old window forward moves nothing, but a window the app opens within [`LIMIT`]
//! of it (another one the user asks for) is taken for the start's.
//!
//! With the switch off or with one dock nothing runs ([`wish`] answers `None`). With it, the thread the click starts the program
//! on anyway (`super::actions`) stays for the window: it sleeps until the docks' one watch of the task list says the list changed,
//! and gives up after [`LIMIT`]. Every call into the other program's window is made on that thread, never on the interface thread
//! (PR 4264): a program that hangs holds up its own start's thread and nothing else.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use gpui::App;
use rf_win::dock::winmove::{self, Opened};
use rf_win::dock::winops::WinRef;
use rf_win::dock::{DockApp, PinnedApp};

use super::host::{self, MonId};
use super::task_feed::Groups;
use crate::settings::Settings;

/// How long a start waits for its window: what the menu's "Open on monitor" waits.
const LIMIT: Duration = Duration::from_secs(20);

/// The app a start waits for: its pin, or the key of its running group when it has none.
pub enum Who {
    Pin(PinnedApp),
    Group(String),
    /// The program at this path, whatever its windows call themselves: rustyfiles, for the Dock's own places.
    Program(PathBuf),
}

/// A start that wants its window on a screen (that monitor's handle).
pub struct Wish {
    monitor: isize,
    who: Who,
}

fn wanted(on: bool, docks: usize) -> bool {
    on && docks > 1
}

/// Asked on the interface thread at the click on an app of the dock on `mon`. The monitor is the clicked dock's, not the pointer's:
/// a start by the keyboard is the main dock's.
pub fn wish(mon: MonId, app: &DockApp, cx: &App) -> Option<Wish> {
    wish_with(mon, app, || host::middle_island_on(mon, cx).and_then(|m| m.read(cx).pin_of(app)), cx)
}

/// [`wish`] for the middle island itself, which cannot be read while it handles its click: it gives its pin (`pin_of`), asked for
/// only when a window is wished for.
pub fn wish_with(mon: MonId, app: &DockApp, pin: impl FnOnce() -> Option<PinnedApp>, cx: &App) -> Option<Wish> {
    if !wanted(cx.try_global::<Settings>().is_some_and(|s| s.dock_open_on_clicked_monitor), host::dock_count(cx)) {
        return None;
    }
    let monitor = host::dock_monitors(cx).into_iter().find(|(id, _)| *id == mon)?.1.handle;
    Some(Wish { monitor, who: pin().map_or_else(|| Who::Group(app.key.clone()), Who::Pin) })
}

/// [`wish`] for the Recycle Bin and the Downloads button: the folder's window is rustyfiles' own (issue 5627).
pub fn wish_place(mon: MonId, cx: &App) -> Option<Wish> {
    if !wanted(cx.try_global::<Settings>().is_some_and(|s| s.dock_open_on_clicked_monitor), host::dock_count(cx)) {
        return None;
    }
    let monitor = host::dock_monitors(cx).into_iter().find(|(id, _)| *id == mon)?.1.handle;
    Some(Wish { monitor, who: Who::Program(std::env::current_exe().ok()?) })
}

/// What the starts that wait share.
struct Shared {
    /// One for each start that waits.
    wake: Vec<Sender<()>>,
    /// The windows a start has taken, so that of two clicks for one app each gets a window of its own. Forgotten when the last
    /// start is done.
    taken: Vec<isize>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { wake: Vec::new(), taken: Vec::new() });
/// How many starts wait.
static WAITING: AtomicUsize = AtomicUsize::new(0);

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|p| p.into_inner())
}

/// The task list changed (`task_feed::on_change`, the watch's thread). One atomic read when no start waits; a start that is done
/// has dropped its receiver and drops out here.
pub fn task_changed() {
    if WAITING.load(Ordering::Relaxed) != 0 {
        lock(&SHARED).wake.retain(|tx| tx.send(()).is_ok());
    }
}

/// A start that waits for its window. Dropped without [`Follow::run`] when the start failed.
pub struct Follow {
    wish: Wish,
    /// The windows that were there before the start, on every virtual desktop: none of them is ever moved.
    known: HashSet<isize>,
    news: Receiver<()>,
}

impl Wish {
    /// Right before the start, on its thread. It listens from here on, so a window that comes while the start still runs is not
    /// missed. Nothing here asks another program or waits for a lock: the start is not held up.
    pub fn begin(self) -> Follow {
        let known = winmove::windows_before_start();
        let (tx, news) = channel();
        let mut shared = lock(&SHARED);
        WAITING.fetch_add(1, Ordering::Relaxed);
        shared.wake.push(tx);
        Follow { wish: self, known, news }
    }
}

impl Drop for Follow {
    fn drop(&mut self) {
        let mut shared = lock(&SHARED);
        if WAITING.fetch_sub(1, Ordering::Relaxed) == 1 {
            shared.taken.clear();
        }
    }
}

impl Follow {
    /// After the start worked, on its thread.
    pub fn run(self) {
        let end = Instant::now() + LIMIT;
        while wait(&self.news, end) {
            // (the docks' own listing: the one the islands make for the same change, whoever asks first)
            let groups = super::task_feed::running_groups(true);
            match next(&self.wish.who, &groups, &self.known, &SHARED, |hwnd| winmove::opened(hwnd, self.wish.monitor)) {
                Step::Wait => {}
                Step::Stop => return,
                Step::Move(w, number) => {
                    if !winmove::move_to_screen(w, number) {
                        log::info!("dock: the new window was not moved to the clicked dock's monitor (it is gone, or Windows refused)");
                    }
                    return;
                }
            }
        }
    }
}

/// Sleeps until the task list changed. False when the time is up.
fn wait(news: &Receiver<()>, end: Instant) -> bool {
    if news.recv_timeout(end.saturating_duration_since(Instant::now())).is_err() {
        return false;
    }
    // (the changes that came while the last look ran are one look)
    while news.try_recv().is_ok() {}
    true
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// The app's window is not there yet.
    Wait,
    /// It is where it is wished, or it came full screen: left as it is.
    Stop,
    /// To the monitor of this number.
    Move(WinRef, u32),
}

/// What to do after a change of the task list: the app's windows, by the dock's own rule, that were not there before the start
/// and that no start has taken are taken and read (`opened`) in turn.
fn next(who: &Who, groups: &Groups, known: &HashSet<isize>, shared: &Mutex<Shared>, opened: impl Fn(isize) -> Opened) -> Step {
    let its = |key: &str, tasks: &[rf_win::tasklist::Task]| match who {
        Who::Pin(pin) => rf_win::dock::model::pin_matches(pin, key, tasks),
        Who::Group(group) => group == key,
        Who::Program(exe) => tasks.iter().any(|t| t.exe.as_ref().is_some_and(|e| e.as_os_str().eq_ignore_ascii_case(exe))),
    };
    for t in groups.iter().filter(|(key, tasks)| its(key, tasks)).flat_map(|(_, tasks)| tasks).filter(|t| !known.contains(&t.hwnd)) {
        // (taken under the lock and read outside it: the watch's thread takes the lock too)
        {
            let mut shared = lock(shared);
            if shared.taken.contains(&t.hwnd) {
                continue;
            }
            shared.taken.push(t.hwnd);
        }
        match opened(t.hwnd) {
            // (it stays taken, and the window after it is looked at)
            Opened::Passing => {}
            Opened::Move(number) => return Step::Move(WinRef { hwnd: t.hwnd, pid: t.pid }, number),
            Opened::Stay => return Step::Stop,
        }
    }
    Step::Wait
}

#[cfg(test)]
mod tests {
    use super::*;
    use rf_win::dock::{IconSource, Launch};
    use rf_win::tasklist::Task;

    const NOTES: &str = r"c:\apps\notes.exe";
    const OTHER: &str = r"c:\apps\other.exe";
    const PACKAGED: &str = "vendor.app_abcdefghjkmnp!app";
    const AWAY: Opened = Opened::Move(2);

    fn groups(tasks: &[(isize, &str, Option<&str>)]) -> Groups {
        let task = |&(hwnd, exe, id): &(isize, &str, Option<&str>)| Task { hwnd, title: String::new(), pid: 100, exe: Some(PathBuf::from(exe)), app_id: id.map(str::to_string), minimized: false, relaunch: None };
        rf_win::tasklist::grouped(tasks.iter().map(task).collect())
    }

    fn pin(aumid: Option<&str>, exe: Option<&str>) -> Who {
        Who::Pin(PinnedApp { name: "x".into(), aumid: aumid.map(str::to_string), exe: exe.map(str::to_string), launch: Launch::Packaged("x".into()), icon: IconSource::Packaged("x".into()) })
    }

    fn shared() -> Mutex<Shared> {
        Mutex::new(Shared { wake: Vec::new(), taken: Vec::new() })
    }

    fn moved(hwnd: isize) -> Step {
        Step::Move(WinRef { hwnd, pid: 100 }, 2)
    }

    #[test]
    fn off_or_with_one_dock_no_start_waits_for_a_window() {
        assert!(!Settings::default().dock_open_on_clicked_monitor, "off by default: issue 1644 asked for the opposite");
        assert!(!wanted(false, 4), "off: the start of before");
        assert!(!wanted(true, 1), "one dock: no other screen to click on");
        assert!(wanted(true, 2));
        // a settings file from before the switch still loads, with it off
        let old = Settings::parse_lenient("dock_all_monitors = true\ndock_places_main_only = true\n").unwrap();
        assert!(old.dock_places_main_only && !old.dock_open_on_clicked_monitor);
    }

    #[test]
    fn only_a_new_window_of_the_started_app_is_taken() {
        let (who, known, s) = (pin(None, Some(NOTES)), HashSet::from([1, 2]), shared());
        // its old window, and another app's new one
        assert_eq!(next(&who, &groups(&[(1, NOTES, None), (2, OTHER, None), (3, OTHER, None)]), &known, &s, |_| AWAY), Step::Wait);
        // a program that hands over to its running copy: the new window is the old process's, and is its all the same
        assert_eq!(next(&who, &groups(&[(1, NOTES, None), (2, OTHER, None), (4, NOTES, None)]), &known, &s, |_| AWAY), moved(4));
        // a packaged app is known by its id, an app without a pin by its group's key
        let list = groups(&[(5, r"C:\Host\host.exe", Some(PACKAGED)), (6, NOTES, None)]);
        assert_eq!(next(&pin(Some(PACKAGED), None), &list, &HashSet::new(), &shared(), |_| AWAY), moved(5));
        assert_eq!(next(&Who::Group(NOTES.into()), &list, &HashSet::new(), &shared(), |_| AWAY), moved(6));
    }

    #[test]
    fn a_places_window_is_the_programs_own_whatever_it_is_called() {
        let who = Who::Program(PathBuf::from(r"C:\Apps\Notes.exe"));
        let list = groups(&[(1, NOTES, Some("some.id")), (2, OTHER, None), (3, NOTES, Some("some.id"))]);
        assert_eq!(next(&who, &list, &HashSet::from([1]), &shared(), |_| AWAY), moved(3));
    }

    #[test]
    fn two_clicks_on_two_docks_get_a_window_each() {
        let (who, known, s) = (pin(None, Some(NOTES)), HashSet::new(), shared());
        let one = groups(&[(7, NOTES, None)]);
        assert_eq!(next(&who, &one, &known, &s, |_| AWAY), moved(7));
        assert_eq!(next(&who, &one, &known, &s, |_| AWAY), Step::Wait, "the second click does not take the first one's window");
        assert_eq!(next(&who, &groups(&[(7, NOTES, None), (8, NOTES, None)]), &known, &s, |_| AWAY), moved(8));
    }

    #[test]
    fn a_splash_screen_is_passed_over_and_a_window_that_is_not_to_move_ends_the_wait() {
        let (who, known, s) = (pin(None, Some(NOTES)), HashSet::new(), shared());
        let look = |hwnd| if hwnd == 9 { Opened::Passing } else { AWAY };
        assert_eq!(next(&who, &groups(&[(9, NOTES, None)]), &known, &s, look), Step::Wait, "a splash screen, or a window that is gone again, stays");
        assert_eq!(next(&who, &groups(&[(9, NOTES, None), (10, NOTES, None)]), &known, &s, look), moved(10), "the window after it is the one");
        assert_eq!(next(&who, &groups(&[(11, NOTES, None)]), &known, &shared(), |_| Opened::Stay), Step::Stop, "where it is wished, or a game");
    }

    #[test]
    fn a_start_sleeps_until_the_task_list_changes_or_its_time_is_up() {
        let (tx, news) = channel();
        assert!(!wait(&news, Instant::now() + Duration::from_millis(20)), "no change in its time: it gives up");
        tx.send(()).unwrap();
        tx.send(()).unwrap();
        assert!(wait(&news, Instant::now() + LIMIT), "a change: it looks");
        assert!(news.try_recv().is_err(), "several changes are one look");
    }
}
