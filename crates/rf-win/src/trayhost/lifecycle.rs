//! The life of the tray window, in an order that cannot be got wrong: start makes the window, the caller installs the lifecycle
//! where the window procedure can reach it, and only then does it ask programs to add their icons; stop destroys the window FIRST
//! and THEN broadcasts, so that the programs that answer the broadcast find Explorer's window
//! first and every one of them is back with Explorer. `Drop` is a stop. A stop that finds nothing to stop does nothing, not even the
//! broadcast.
//!
//! It also decides what the periodic tick (250 ms, on the host's own thread) does: keep ours the first `Shell_TrayWnd` a program
//! finds, copy Explorer's rectangles onto ours now and then, and say when it is time for the sweep of dead owners. The tick takes no
//! clock: the counts are the schedule.

use super::traits::{Broadcast, TrayWindow};

/// The tick period.
pub const TICK_MS: u32 = 250;
/// Mirror Explorer's rectangles every this many ticks (4 s).
pub const MIRROR_EVERY: u32 = 16;
/// Sweep for dead owners every this many ticks (5 s).
pub const SWEEP_EVERY: u32 = 20;
/// Maximum `TICK_MS` polls to wait for Explorer's taskbar at sign-in in beside-Explorer mode (30 s, issue 4145).
pub const EXPLORER_WAIT_MAX_POLLS: u32 = 120;

/// Result of waiting for Explorer's tray window before creating ours in beside-Explorer mode (issue 4145).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplorerWait {
    /// Explorer's `Shell_TrayWnd` is present and ready.
    Found(isize),
    /// The host was stopped (or gave up) before Explorer's taskbar appeared; no window should be created.
    Cancelled,
    /// Explorer's taskbar did not appear within the wait limit; proceed without it (e.g. Explorer closed manually).
    TimedOut,
}

/// Whether the host should wait for Explorer's `Shell_TrayWnd` before creating its own window (issue 4145).
/// In full shell mode Explorer is not expected to start; beside Explorer we avoid creating a competing `Shell_TrayWnd` before
/// Explorer has finished initializing its own taskbar at sign-in.
pub fn should_wait_for_explorer(shell_mode: bool, explorer_tray: Option<isize>) -> bool {
    !shell_mode && explorer_tray.is_none()
}

/// Polls up to `max_polls` times for Explorer's ready tray window, calling `on_poll` before each check (so the host heartbeat
/// keeps moving) and `wait_cancel` between polls (returning `true` when stopped). Pure over closures so every outcome is tested.
pub fn wait_for_explorer(
    max_polls: u32,
    mut probe: impl FnMut() -> Option<isize>,
    mut on_poll: impl FnMut(),
    mut wait_cancel: impl FnMut() -> bool,
) -> ExplorerWait {
    for _ in 0..max_polls {
        on_poll();
        if let Some(hwnd) = probe() {
            return ExplorerWait::Found(hwnd);
        }
        if wait_cancel() {
            return ExplorerWait::Cancelled;
        }
    }
    on_poll();
    match probe() {
        Some(hwnd) => ExplorerWait::Found(hwnd),
        None => ExplorerWait::TimedOut,
    }
}

/// Whether a window property of Explorer's `Shell_TrayWnd` is copied onto ours. Programs (and Windows' own parts) that find the
/// taskbar through the first `Shell_TrayWnd` read FACTS about it from these: the window of the taskbar buttons (`TaskbandHWND`, which
/// ITaskbarList progress and overlay messages are sent to), its monitor, whether it is shown or auto-hidden, its DPI. Everything else
/// on Explorer's window is its own state and means nothing, or something wrong, on ours: the OLE drop-target interface pointer and
/// end-point id, the accessibility (`MSAA_*`) marker, `SysSetRedraw`, the `WindowOnEdge:*` docking state, the focus-consent flag.
///
/// The names are the 21 that Explorer's window has on this machine (read-only probe, build 26300). A name this does not know is not
/// copied: a missing fact is better than a wrong one.
pub fn should_mirror_prop(name: &str) -> bool {
    matches!(name, "TaskbandHWND" | "TaskbarMonitor" | "TaskbarVisible" | "IsAutoHideEnabled" | "LastAutoHideBarStuckMonitor") || name.starts_with("TaskbarDPI_")
}

/// Whether a window of this class crashes its program when `TaskbarCreated` is sent to it. Windows' own broadcast never reaches a
/// message-only window, so such a window can hold a fault that only our direct send brings out. Logitech's Logi Plugin Service does: it
/// lets .NET free the callback of its `Loupedeck...MessageOnlyWindow_<number>` windows, and the next message ends the process with
/// "Unknown Hard Error" each time the Dock stops or starts, as in an update (issue 8034). They hold no tray icon.
pub fn announcement_crashes(class: &str) -> bool {
    class.starts_with("Loupedeck") && class.contains("MessageOnlyWindow")
}

/// Of the properties we copied onto our window (`ours`, names with their NUL), those Explorer's window no longer has: they are removed
/// from ours, or a fact Explorer withdrew (`TaskbarVisible`) would stay on ours for good. When Explorer's list is EMPTY nothing is
/// removed: no taskbar window has no properties, so an empty list means the enumeration failed, not that every fact went away.
pub fn props_to_remove(ours: &[Vec<u16>], explorer: &[Vec<u16>]) -> Vec<Vec<u16>> {
    if explorer.is_empty() {
        return Vec::new();
    }
    ours.iter().filter(|o| !explorer.contains(o)).cloned().collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TickWork {
    /// The window was not first and was raised.
    pub raised: bool,
    pub mirrored: bool,
    /// The caller should sweep for dead owners now.
    pub sweep: bool,
}

pub struct Lifecycle<W: TrayWindow, B: Broadcast> {
    window: W,
    broadcast: B,
    started: bool,
    announced: bool,
    ticks: u32,
    broadcast_on_start: bool,
}

impl<W: TrayWindow, B: Broadcast> Lifecycle<W, B> {
    pub fn new(window: W, broadcast: B, broadcast_on_start: bool) -> Lifecycle<W, B> {
        Lifecycle { window, broadcast, started: false, announced: false, ticks: 0, broadcast_on_start }
    }

    /// Makes and mirrors the window, without asking programs to add their icons again. That is [`Self::announcer`], called by the
    /// owner once this lifecycle is installed where the window procedure can reach it: a program answering the announcement can
    /// send its delete at once, Explorer raises its own window while handling it, and the procedure must be able to put ours back
    /// in front before the program's next request, its add, goes to Explorer instead (issue 7848). If the window cannot be made
    /// nothing is broadcast.
    pub fn start(&mut self, explorer_tray: Option<isize>) -> Result<(), String> {
        if self.started {
            return Ok(());
        }
        self.window.create()?;
        self.started = true;
        self.announced = false;
        self.window.mirror(explorer_tray);
        Ok(())
    }

    /// The start announcement to send, once, unless it is configured off or the window was never made. It is handed out rather
    /// than sent here so the owner can broadcast with no borrow of the lifecycle held: the answers arrive reentrantly in the
    /// window procedure, which needs that borrow to keep our window first (issue 7848).
    pub fn announcer(&mut self) -> Option<B>
    where
        B: Clone,
    {
        if !self.started || self.announced || !self.broadcast_on_start {
            return None;
        }
        self.announced = true;
        Some(self.broadcast.clone())
    }

    /// Destroys the window first, then broadcasts. Safe to call twice and when `start` failed: then nothing happens at all.
    pub fn stop(&mut self) {
        if !self.started {
            // (a window could still exist if `start` made it and failed afterwards; destroying it is always right)
            self.window.destroy();
            return;
        }
        self.started = false;
        self.announced = false;
        self.window.destroy();
        self.broadcast.taskbar_created();
    }

    pub fn is_started(&self) -> bool {
        self.started
    }

    pub fn window(&self) -> &W {
        &self.window
    }

    pub fn window_mut(&mut self) -> &mut W {
        &mut self.window
    }

    /// Whether the next [`Self::tick`] will mirror Explorer's tray window. Lets callers skip probing Explorer's handle on the
    /// `MIRROR_EVERY - 1` ticks that discard it.
    pub fn next_tick_mirrors(&self) -> bool {
        self.started && self.ticks.wrapping_add(1).is_multiple_of(MIRROR_EVERY)
    }

    /// One tick. `explorer_tray` is Explorer's tray window as the relay knows it.
    pub fn tick(&mut self, explorer_tray: Option<isize>) -> TickWork {
        if !self.started {
            return TickWork::default();
        }
        self.ticks = self.ticks.wrapping_add(1);
        let mut work = TickWork { raised: self.keep_first(), ..TickWork::default() };
        if self.ticks.is_multiple_of(MIRROR_EVERY) {
            self.window.mirror(explorer_tray);
            work.mirrored = true;
        }
        work.sweep = self.ticks.is_multiple_of(SWEEP_EVERY);
        work
    }

    /// Puts ours back in front of Explorer's when it is not the first `Shell_TrayWnd`; says whether it had to. Asked by the tick and
    /// after every request passed on to Explorer: Explorer raises its own window while it handles one, and a program that sends the
    /// next request at once (`NIM_DELETE` and then `NIM_ADD`, the way Electron and others answer `TaskbarCreated`) found Explorer's
    /// window first and talked past the host. The icon was Explorer's only and never showed in the dock (Discord, after the dock's
    /// switch was turned off and on).
    pub fn keep_first(&mut self) -> bool {
        if !self.started || self.window.is_first() {
            return false;
        }
        self.window.raise();
        true
    }

    /// Explorer made its taskbar again (`TaskbarCreated` reached us): its window may be on top now, and its rectangles are new.
    pub fn on_taskbar_created(&mut self, explorer_tray: Option<isize>) {
        if !self.started {
            return;
        }
        if !self.window.is_first() {
            self.window.raise();
        }
        self.window.mirror(explorer_tray);
    }
}

impl<W: TrayWindow, B: Broadcast> Drop for Lifecycle<W, B> {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::super::fakes::{CallLog, FakeBroadcast, FakeWindow, new_log};
    use super::*;

    fn make(log: &CallLog, broadcast_on_start: bool) -> (Lifecycle<FakeWindow, FakeBroadcast>, FakeWindow) {
        let w = FakeWindow::new(log.clone());
        (Lifecycle::new(w.clone(), FakeBroadcast { log: log.clone() }, broadcast_on_start), w)
    }

    #[test]
    fn only_logitechs_message_only_windows_miss_the_announcement() {
        // the class names on a PC with Logi Plugin Service 6.5.0
        assert!(announcement_crashes("LoupedeckDeviceManagementNotificationsMessageOnlyWindow_925066778"));
        assert!(announcement_crashes("LoupedeckNativeSystemEventsNotificationsMessageOnlyWindow_165453551"));
        // NVIDIA's icon is on a message-only window and needs it (issue 768)
        for class in ["NotificationIconWindowClass", "WindowsForms10.Window.8.app.0.29def35_r3_ad1", "OleMainThreadWndClass", ""] {
            assert!(!announcement_crashes(class), "{class}");
        }
    }

    #[test]
    fn only_facts_about_the_taskbar_are_copied() {
        // the property names Explorer's window has on the research machine
        let all = [
            "LastAutoHideBarStuckMonitor",
            "AllowConsentToStealFocus",
            "TaskbarDPI_NotificationArea",
            "TaskbarDPI_Deskband",
            "TaskbarDPI_AllTaskbars",
            "TaskbarMonitor",
            "TaskbarVisible",
            "IsAutoHideEnabled",
            "MSAA_*FCFFFFFF00000000",
            "TaskbandHWND",
            "SysSetRedraw",
            "OleEndPointID",
            "OleDropTargetInterface",
            "WindowOnEdge:03300e5f:3",
            "WindowOnEdge:306b21a5:0",
        ];
        let copied: Vec<&str> = all.iter().copied().filter(|n| should_mirror_prop(n)).collect();
        assert_eq!(
            copied,
            vec!["LastAutoHideBarStuckMonitor", "TaskbarDPI_NotificationArea", "TaskbarDPI_Deskband", "TaskbarDPI_AllTaskbars", "TaskbarMonitor", "TaskbarVisible", "IsAutoHideEnabled", "TaskbandHWND"]
        );
        assert!(should_mirror_prop("TaskbandHWND"), "the one that matters most");
        assert!(!should_mirror_prop("taskbandhwnd"), "names compare exactly");
        assert!(!should_mirror_prop(""));
    }

    #[test]
    fn a_property_explorer_withdrew_is_removed_from_ours() {
        let n = |t: &str| -> Vec<u16> { t.encode_utf16().chain([0]).collect() };
        let ours = vec![n("TaskbandHWND"), n("TaskbarVisible")];
        assert_eq!(props_to_remove(&ours, &[n("TaskbandHWND"), n("SysSetRedraw")]), vec![n("TaskbarVisible")]);
        assert!(props_to_remove(&ours, &[n("TaskbarVisible"), n("TaskbandHWND")]).is_empty());
        assert!(props_to_remove(&ours, &[]).is_empty(), "an empty list is a failed enumeration, not a withdrawal of everything");
        assert!(props_to_remove(&[], &[n("TaskbandHWND")]).is_empty());
    }

    #[test]
    fn start_makes_the_window_and_announce_asks_for_the_icons() {
        let log = new_log();
        let (mut l, _w) = make(&log, true);
        assert!(l.announcer().is_none(), "nothing to announce before the window exists");
        l.start(Some(5)).unwrap();
        assert_eq!(*log.lock(), vec!["window created", "window mirrored Some(5)"], "start alone asks nobody");
        assert!(l.is_started());
        // the owner installs the lifecycle first, then sends what this hands out, holding no borrow of it
        let mut announcer = l.announcer().expect("the start announcement");
        announcer.taskbar_created();
        assert_eq!(*log.lock(), vec!["window created", "window mirrored Some(5)", "broadcast TaskbarCreated"]);
        assert!(l.announcer().is_none(), "announced once");
    }

    #[test]
    fn stop_destroys_the_window_before_it_broadcasts() {
        let log = new_log();
        let (mut l, w) = make(&log, true);
        l.start(None).unwrap();
        log.lock().clear();
        l.stop();
        assert_eq!(*log.lock(), vec!["window destroyed", "broadcast TaskbarCreated"], "the order is the point");
        assert!(!w.exists());
        // a second stop does nothing at all
        log.lock().clear();
        l.stop();
        assert!(log.lock().is_empty());
    }

    #[test]
    fn drop_is_a_stop() {
        let log = new_log();
        let (mut l, w) = make(&log, false);
        l.start(None).unwrap();
        log.lock().clear();
        drop(l);
        assert_eq!(*log.lock(), vec!["window destroyed", "broadcast TaskbarCreated"]);
        assert!(!w.exists());
    }

    #[test]
    fn a_window_that_cannot_be_made_broadcasts_nothing_then_or_later() {
        let log = new_log();
        let (mut l, w) = make(&log, true);
        w.fail_create();
        assert!(l.start(None).is_err());
        assert!(!l.is_started());
        assert!(l.announcer().is_none());
        l.stop();
        drop(l);
        assert!(log.lock().is_empty(), "no window, no broadcast: {:?}", log.lock());
    }

    #[test]
    fn the_start_broadcast_can_be_left_out_but_the_stop_one_cannot() {
        let log = new_log();
        let (mut l, _w) = make(&log, false);
        l.start(None).unwrap();
        assert!(l.announcer().is_none());
        assert!(!log.lock().iter().any(|e| e.starts_with("broadcast")));
        l.stop();
        assert!(log.lock().iter().any(|e| e.starts_with("broadcast")));
    }

    #[test]
    fn start_twice_is_one_start() {
        let log = new_log();
        let (mut l, _w) = make(&log, true);
        l.start(None).unwrap();
        l.start(None).unwrap();
        assert_eq!(log.lock().iter().filter(|e| e.as_str() == "window created").count(), 1);
        let mut announcer = l.announcer().expect("the start announcement");
        announcer.taskbar_created();
        assert!(l.announcer().is_none());
        assert_eq!(log.lock().iter().filter(|e| e.starts_with("broadcast")).count(), 1);
    }

    #[test]
    fn the_tick_raises_only_when_ours_is_not_first() {
        let log = new_log();
        let (mut l, w) = make(&log, false);
        l.start(None).unwrap();
        log.lock().clear();
        assert_eq!(l.tick(None), TickWork::default());
        assert!(log.lock().is_empty());
        w.set_first(false);
        let t = l.tick(None);
        assert!(t.raised);
        assert_eq!(*log.lock(), vec!["window raised"]);
        assert!(l.tick(None) == TickWork::default(), "raised once, first now");
    }

    #[test]
    fn keeping_first_raises_only_a_started_window_that_lost_the_place() {
        let log = new_log();
        let (mut l, w) = make(&log, false);
        w.set_first(false);
        assert!(!l.keep_first(), "not started: nothing to keep in front");
        l.start(None).unwrap();
        log.lock().clear();
        w.set_first(true);
        assert!(!l.keep_first());
        assert!(log.lock().is_empty());
        w.set_first(false);
        assert!(l.keep_first());
        assert_eq!(*log.lock(), vec!["window raised"]);
        assert!(!l.keep_first(), "first again after the raise");
    }

    #[test]
    fn mirror_and_sweep_follow_their_counts() {
        let log = new_log();
        let (mut l, _w) = make(&log, false);
        l.start(None).unwrap();
        let mut mirrors = vec![];
        let mut sweeps = vec![];
        for n in 1..=80u32 {
            let t = l.tick(Some(9));
            if t.mirrored {
                mirrors.push(n);
            }
            if t.sweep {
                sweeps.push(n);
            }
        }
        assert_eq!(mirrors, vec![16, 32, 48, 64, 80]);
        assert_eq!(sweeps, vec![20, 40, 60, 80]);
    }

    #[test]
    fn next_tick_mirrors_matches_tick_schedule_across_cycles_and_resets() {
        let log = new_log();
        let (mut l, _w) = make(&log, false);
        assert!(!l.next_tick_mirrors(), "stopped lifecycle never mirrors");
        assert!(!l.tick(Some(9)).mirrored);

        l.start(None).unwrap();
        log.lock().clear();
        for _ in 1..=80u32 {
            let expected = l.next_tick_mirrors();
            let t = l.tick(expected.then_some(9));
            assert_eq!(t.mirrored, expected);
            let mirrored_now = log.lock().iter().any(|e| e == "window mirrored Some(9)");
            assert_eq!(mirrored_now, expected);
            log.lock().clear();
        }

        // wraparound: u32::MAX + 1 == 0, which is a multiple of MIRROR_EVERY
        l.ticks = u32::MAX;
        assert!(l.next_tick_mirrors());
        assert!(l.tick(Some(9)).mirrored);

        // stop suppresses mirroring; restarting resumes on the exact same schedule
        l.stop();
        assert!(!l.next_tick_mirrors());
        assert!(!l.tick(Some(9)).mirrored);

        l.start(None).unwrap();
        log.lock().clear();
        for _ in 1..=(MIRROR_EVERY * 2) {
            let expected = l.next_tick_mirrors();
            let t = l.tick(expected.then_some(9));
            assert_eq!(t.mirrored, expected);
        }
    }

    #[test]
    fn a_stopped_lifecycle_ticks_into_nothing() {
        let log = new_log();
        let (mut l, _w) = make(&log, false);
        assert_eq!(l.tick(None), TickWork::default());
        l.on_taskbar_created(None);
        assert!(log.lock().is_empty());
    }

    #[test]
    fn taskbar_created_raises_if_needed_and_mirrors() {
        let log = new_log();
        let (mut l, w) = make(&log, false);
        l.start(None).unwrap();
        log.lock().clear();
        w.set_first(false);
        l.on_taskbar_created(Some(3));
        assert_eq!(*log.lock(), vec!["window raised", "window mirrored Some(3)"]);
    }

    #[test]
    fn beside_mode_waits_only_when_explorer_tray_is_absent() {
        assert!(should_wait_for_explorer(false, None));
        assert!(!should_wait_for_explorer(false, Some(0x100)));
        assert!(!should_wait_for_explorer(true, None), "shell mode never waits for Explorer");
        assert!(!should_wait_for_explorer(true, Some(0x100)));
    }

    #[test]
    fn wait_for_explorer_returns_found_once_explorer_appears() {
        let polls = std::cell::Cell::new(0u32);
        let sleeps = std::cell::Cell::new(0u32);
        let res = wait_for_explorer(
            10,
            || if polls.get() >= 3 { Some(0x55) } else { None },
            || polls.set(polls.get() + 1),
            || {
                sleeps.set(sleeps.get() + 1);
                false
            },
        );
        assert_eq!(res, ExplorerWait::Found(0x55));
        assert_eq!(polls.get(), 3);
        assert_eq!(sleeps.get(), 2);
    }

    #[test]
    fn wait_for_explorer_stops_when_cancelled() {
        let polls = std::cell::Cell::new(0u32);
        let res = wait_for_explorer(10, || None, || polls.set(polls.get() + 1), || polls.get() >= 2);
        assert_eq!(res, ExplorerWait::Cancelled);
        assert_eq!(polls.get(), 2);
    }

    #[test]
    fn wait_for_explorer_times_out_after_limit_while_beating() {
        let mut polls = 0u32;
        let mut sleeps = 0u32;
        let res = wait_for_explorer(4, || None, || polls += 1, || {
            sleeps += 1;
            false
        });
        assert_eq!(res, ExplorerWait::TimedOut);
        assert_eq!(sleeps, 4);
        assert_eq!(polls, 5, "one final check after the last wait");
    }
}
