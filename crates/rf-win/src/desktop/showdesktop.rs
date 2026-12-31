//! Show Desktop and Minimize All, carried out. The decisions (which windows, what to remember, in which order to restore) are
//! `rf_core::desktop::cover::showdesktop`; this file asks the system what windows there are, minimizes and restores them, and raises
//! or lowers the cover windows. The system is behind the [`WindowOps`] trait, so that the whole sequence is tested over a fake.
//!
//! NOT BOUND TO A KEY in this increment: nothing calls [`Driver`] yet but the tests. The real [`SystemOps`] is compiled and never run
//! against the user's windows.

use rf_core::desktop::cover::Hwnd;
use rf_core::desktop::cover::showdesktop::{Action, Kind, Now, State, Win, is_candidate};

/// What the driver needs of the system.
pub trait WindowOps {
    /// The top-level windows from the top of the z-order to the bottom.
    fn z_order(&self) -> Vec<Win>;
    /// What is true of these windows now.
    fn now(&self, windows: &[Hwnd]) -> Vec<Now>;
    /// Waits for the asynchronous window requests to settle before the next desktop toggle.
    fn wait_for(&self, windows: &[Hwnd], minimized: bool);
    /// Minimizes without activating anything.
    fn minimize(&self, hwnd: Hwnd);
    /// Brings a minimized window back, without activating it.
    fn restore(&self, hwnd: Hwnd);
    /// Puts windows that were brought back in this order, the first on top and active (issue 461: restored one by one and each
    /// in its own time, they came back in a random order).
    fn order(&self, top_to_bottom: &[Hwnd]);
    /// The cover windows go above the windows that stayed (`true`) or back to their place (`false`).
    fn raise_desktop(&self, raised: bool);
}

/// Show Desktop / Minimize All over some [`WindowOps`].
pub struct Driver<O: WindowOps> {
    pub ops: O,
    state: State,
    /// The remembered batch was minimized by Explorer's Minimize All, so its undo is the restore. A batch we minimized
    /// ourselves is restored by us: Explorer's undo would undo someone else's minimize instead.
    explorer_batch: bool,
}

impl<O: WindowOps> Driver<O> {
    pub fn new(ops: O) -> Driver<O> {
        Driver { ops, state: State::default(), explorer_batch: false }
    }

    /// Something we minimized has not been brought back.
    pub fn showing(&self) -> bool {
        self.state.showing()
    }

    fn run(&self, action: Action) {
        match action {
            Action::Minimize { windows, raise_desktop } => {
                for &h in &windows {
                    self.ops.minimize(h);
                }
                self.ops.wait_for(&windows, true);
                if raise_desktop {
                    self.ops.raise_desktop(true);
                }
            }
            Action::Restore { windows, lower_desktop } => {
                // (the desktop goes down first, so that the windows come back above it and not under it)
                if lower_desktop {
                    self.ops.raise_desktop(false);
                }
                for &h in &windows {
                    self.ops.restore(h);
                }
                self.ops.wait_for(&windows, false);
                // (restored from the bottom up: the order they had is that list read backwards)
                let top_to_bottom: Vec<Hwnd> = windows.iter().rev().copied().collect();
                if !top_to_bottom.is_empty() {
                    self.ops.order(&top_to_bottom);
                }
            }
            Action::Nothing => {}
        }
    }

    /// Win+D and the dock's Show desktop strip over our own cover.
    pub fn toggle_show_desktop(&mut self) {
        let z = self.ops.z_order();
        let now = self.ops.now(self.state.remembered());
        let action = self.state.toggle_show_desktop(&z, &now);
        self.explorer_batch = false;
        self.run(action);
        self.settled();
    }

    /// The same toggle decided from the screen, for Explorer's desktop: the caller carries the action out with Explorer's
    /// Minimize All / Undo Minimize All, which are not toggles, so a stale flag inside Explorer cannot invert the click.
    /// The state here remembers the batch, so the restore happens only when nothing changed since our minimize. The second
    /// value says whether Explorer's Minimize All can carry a minimize out: it leaves a window without a minimize box up
    /// (the game launcher of issue 1811), so when such a window is up and the click minimizes, we carry it out ourselves,
    /// as over our own cover, and restore the batch ourselves too. Such a window over an Explorer batch that is already
    /// down does not block the restore click.
    pub fn decide_toggle_show_desktop(&mut self) -> (Action, bool) {
        let z = self.ops.z_order();
        let now = self.ops.now(self.state.remembered());
        let minimizable_up = z.iter().any(|w| is_candidate(w, Kind::MinimizeAll));
        let without_box_up = z.iter().any(|w| is_candidate(w, Kind::ShowDesktop) && !w.minimizable);
        let ours = without_box_up && (minimizable_up || self.state.remembered().is_empty());
        let action = if ours {
            self.state.toggle_show_desktop(&z, &now)
        } else {
            self.state.toggle_show_desktop_minimizable_only(&z, &now)
        };
        if let Action::Minimize { windows, .. } = &action {
            if !windows.is_empty() {
                // a fresh batch is Explorer's to undo; windows added to a batch that is already down are a second Minimize
                // All inside Explorer, whose undo may bring back only those, so the whole list is restored by us instead
                self.explorer_batch = !ours && self.state.remembered() == windows.as_slice();
            }
        }
        (action, !ours)
    }

    /// Whether the remembered batch is Explorer's to undo. Peeked, not taken: the minimize click must leave it standing
    /// for the restore click, which clears it with [`Driver::clear_explorer_batch`] once the undo is asked for.
    pub fn explorer_batch(&self) -> bool {
        self.explorer_batch
    }

    /// The batch is no longer Explorer's to undo: it was restored, or we carried the action out ourselves.
    pub fn clear_explorer_batch(&mut self) {
        self.explorer_batch = false;
    }

    /// Carries an action out ourselves, when Explorer did not answer.
    pub fn apply(&mut self, action: Action) {
        self.run(action);
        self.settled();
    }

    /// Win+M.
    pub fn minimize_all(&mut self) {
        self.explorer_batch = false;
        let z = self.ops.z_order();
        let action = self.state.minimize_all(&z);
        self.run(action);
        self.settled();
    }

    /// Explorer carried the minimize out, so the driver did not: wait for it to settle, then tell the rules which
    /// windows did not go (issue 7448), or the next click would take a stayed window for one brought back by hand.
    pub fn settled_after_explorer(&mut self, windows: &[Hwnd]) {
        self.ops.wait_for(windows, true);
        self.settled();
    }

    /// Tells the rules which windows did not go (nothing is remembered after a restore: then this asks for nothing).
    fn settled(&mut self) {
        let now = self.ops.now(self.state.remembered());
        self.state.settled(&now);
    }

    /// Shift+Win+M.
    pub fn undo_minimize_all(&mut self) {
        self.explorer_batch = false;
        let now = self.ops.now(self.state.remembered());
        let action = self.state.undo(&now);
        self.run(action);
    }
}

/// Whether Explorer runs as the shell (its taskbar maybe hidden by the dock).
///
/// WHY not "is there a `Shell_TrayWnd`": in shell mode that window is OURS (the tray host makes one, so that programs find a taskbar
/// for their icons). It was taken for Explorer's, and Alt+F4 on the desktop asked for Windows' box, which only Explorer can show:
/// nothing came up. An explorer.exe that only shows folders does not count either: it is not the shell.
pub fn explorer_running() -> bool {
    use crate::shellhost::mode;
    mode::detect() == mode::ShellMode::Beside
}

/// Explorer's own Minimize All: every program with a minimize box goes, and it is not a toggle, so it can never bring
/// windows back instead. Over Explorer's desktop the toggle is decided from the screen (see
/// [`Driver::decide_toggle_show_desktop`]) and carried out with this and its undo, instead of Explorer's ToggleDesktop,
/// whose remembered state goes stale. Only with Explorer as the shell; call from a thread of its own (COM).
pub fn explorer_minimize_all() -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellDispatch, Shell};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
        shell.MinimizeAll()
    }
}

/// The undo of Explorer's Minimize All, for the toggle's restore click. Only ever called when our own last click did the
/// minimizing and nothing changed since, so it cannot undo a minimize of someone else's.
pub fn explorer_undo_minimize_all() -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellDispatch, Shell};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellDispatch = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)?;
        shell.UndoMinimizeALL()
    }
}

/// Whether a window stays out of Show Desktop and Minimize All as our own shell or dock window.
/// Main file manager windows still minimize even when they share the worker's process.
fn is_own_non_file_manager(same_process: bool, is_cover: bool, is_file_manager: bool) -> bool {
    (same_process && !is_file_manager) || is_cover
}

/// The real system. COMPILED, NEVER RUN: it would minimize and restore the user's windows.
pub struct SystemOps;

impl WindowOps for SystemOps {
    fn z_order(&self) -> Vec<Win> {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows::Win32::System::Threading::GetCurrentProcessId;
        use windows::Win32::UI::WindowsAndMessaging::{
            GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_MINIMIZEBOX,
        };
        let own_pid = unsafe { GetCurrentProcessId() };
        super::cover::visible_order()
            .into_iter()
            .map(|h| {
                let w = HWND(h as *mut _);
                let (ex, style) = unsafe { (GetWindowLongPtrW(w, GWL_EXSTYLE) as u32, GetWindowLongPtrW(w, GWL_STYLE) as u32) };
                let mut cloaked = 0u32;
                let _ = unsafe { DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, size_of::<u32>() as u32) };
                let mut pid = 0u32;
                unsafe { GetWindowThreadProcessId(w, Some(&mut pid)) };
                let mut class = [0u16; 128];
                let n = unsafe { GetClassNameW(w, &mut class) };
                let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
                let owned = unsafe { GetWindow(w, GW_OWNER) }.is_ok_and(|o| !o.0.is_null());
                let app = ex & WS_EX_APPWINDOW.0 != 0;
                Win {
                    hwnd: h,
                    visible: unsafe { IsWindowVisible(w) }.as_bool(),
                    cloaked: cloaked != 0,
                    tool_window: !app && (ex & WS_EX_TOOLWINDOW.0 != 0 || owned),
                    minimizable: style & WS_MINIMIZEBOX.0 != 0,
                    minimized: unsafe { IsIconic(w) }.as_bool(),
                    // Main file manager windows can share the Show Desktop worker's process (Role::Main),
                    // so only desktop covers and other windows of this process stay excluded (#7753).
                    ours: is_own_non_file_manager(pid == own_pid, super::cover::is_cover(h), crate::window::is_file_manager(h)),
                    shell: crate::dock::fullscreen::is_shell_class(&class),
                    // (the same measure as the Dock's running apps and Alt+Tab use, see `switcher::rules::is_speck`)
                    speck: crate::window::rect(h).is_some_and(|(r, _)| crate::switcher::rules::is_speck(r[2] - r[0], r[3] - r[1])),
                }
            })
            .collect()
    }

    /// WHY A HIDDEN WINDOW COUNTS AS GONE (issue 7448): a program that goes to the tray when it is minimized hides its window. That one is
    /// neither minimized nor on the screen, and was taken for a window the user had brought back by hand: the next press then began
    /// anew, and all the other windows stayed away. It is not brought back either: it is in the tray, where its program put it.
    fn now(&self, windows: &[Hwnd]) -> Vec<Now> {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible};
        windows
            .iter()
            .map(|&h| {
                let w = HWND(h as *mut _);
                let exists = unsafe { IsWindow(Some(w)).as_bool() && IsWindowVisible(w).as_bool() };
                Now { hwnd: h, exists, minimized: exists && unsafe { IsIconic(w) }.as_bool() }
            })
            .collect()
    }

    fn wait_for(&self, windows: &[Hwnd], minimized: bool) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, IsWindowVisible};
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(750);
        loop {
            let settled = windows.iter().all(|&h| {
                let w = HWND(h as *mut _);
                !unsafe { IsWindow(Some(w)).as_bool() && IsWindowVisible(w).as_bool() } || unsafe { IsIconic(w) }.as_bool() == minimized
            });
            if settled || std::time::Instant::now() >= deadline {
                if !settled {
                    log::warn!("show desktop: some windows did not settle after the state change");
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn minimize(&self, hwnd: Hwnd) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, ShowWindowAsync};
        // (asynchronous: a window that does not answer must not hold the others up)
        let _ = unsafe { ShowWindowAsync(HWND(hwnd as *mut _), SW_SHOWMINNOACTIVE) };
    }

    fn restore(&self, hwnd: Hwnd) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindowAsync};
        // (not SW_RESTORE: it activates, and the windows, each restored by its own thread when it gets to it, then came up in the
        // order those threads happened to answer; `order` sets it afterwards)
        let _ = unsafe { ShowWindowAsync(HWND(hwnd as *mut _), SW_SHOWNOACTIVATE) };
    }

    fn order(&self, top_to_bottom: &[Hwnd]) {
        order_now(top_to_bottom);
    }

    fn raise_desktop(&self, raised: bool) {
        super::cover::set_raised(raised);
        super::cover::reinsert_all();
    }
}

/// Puts `top_to_bottom` in that order and activates the first. Windows that are gone or hung are passed over
/// (`SWP_ASYNCWINDOWPOS`: a window that does not answer holds nothing up).
pub fn order_now(top_to_bottom: &[Hwnd]) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};
    let hwnds: Vec<HWND> = top_to_bottom.iter().map(|&h| HWND(h as *mut _)).filter(|&h| unsafe { IsWindow(Some(h)) }.as_bool()).collect();
    let Some(&top) = hwnds.first() else { return };
    stack(&hwnds);
    let _ = unsafe { SetForegroundWindow(top) };
}

/// Puts the windows under one another, the always-on-top ones and the others each among themselves.
///
/// WHY APART (issue 8032): Windows changes a window that is placed next to one of the other kind. A normal window right under an
/// always-on-top one, with another such window (the Dock) further down, becomes always-on-top itself and stays so until its program
/// is started again; an always-on-top one placed under a normal one stops being it. `HWND_TOP` keeps each in its own kind.
fn stack(top_to_bottom: &[windows::Win32::Foundation::HWND]) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOP, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_EX_TOPMOST,
    };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let (above, normal): (Vec<_>, Vec<_>) =
        top_to_bottom.iter().partition(|&&h| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0);
    for kind in [above, normal] {
        let mut under = HWND_TOP;
        for h in kind {
            let _ = unsafe { SetWindowPos(h, Some(under), 0, 0, 0, 0, flags) };
            under = h;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// To be run where rustyfiles is the shell: its own taskbar window is there, and it is not Explorer's.
    #[test]
    #[ignore = "needs a session with rustyfiles as the shell"]
    fn our_own_taskbar_window_is_not_explorer() {
        use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
        let tray = unsafe { FindWindowW(windows::core::w!("Shell_TrayWnd"), None) };
        assert!(tray.is_ok_and(|h| !h.0.is_null()), "the tray host's window is there");
        assert!(!explorer_running());
    }

    /// A window its program hid (gone to the tray when it was minimized) is not one the user brought back (issue 7448).
    #[test]
    fn a_window_hidden_by_its_program_counts_as_gone() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_OVERLAPPEDWINDOW};
        // (never shown: made without WS_VISIBLE)
        let made = unsafe { CreateWindowExW(Default::default(), windows::core::w!("STATIC"), None, WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None) };
        let hwnd = made.expect("a window");
        let h = hwnd.0 as Hwnd;
        assert_eq!(SystemOps.now(&[h]), [Now { hwnd: h, exists: false, minimized: false }]);
        let started = std::time::Instant::now();
        SystemOps.wait_for(&[h], true);
        assert!(started.elapsed() < std::time::Duration::from_millis(500), "nobody waits for it to be minimized");
        let _ = unsafe { DestroyWindow(hwnd) };
    }

    /// Issue 8032: a game window beside an always-on-top one came back always-on-top itself.
    #[test]
    fn a_window_keeps_its_kind_when_the_order_is_set() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GWL_EXSTYLE, GetWindowLongPtrW, WINDOW_EX_STYLE, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW,
        };
        // (never shown: made without WS_VISIBLE)
        let made = |ex: WINDOW_EX_STYLE| {
            unsafe { CreateWindowExW(ex, windows::core::w!("STATIC"), None, WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None) }.expect("a window")
        };
        let is_topmost = |h| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0 != 0;
        // the Dock's stand-in: an always-on-top window that is not in the list and stands below `above`
        let dock = made(WS_EX_TOPMOST);
        let (above, normal, below, last) = (made(WS_EX_TOPMOST), made(WINDOW_EX_STYLE(0)), made(WS_EX_TOPMOST), made(WINDOW_EX_STYLE(0)));
        stack(&[above, normal, below, last]);
        assert_eq!([above, normal, below, last].map(is_topmost), [true, false, true, false]);
        for h in [dock, above, normal, below, last] {
            let _ = unsafe { DestroyWindow(h) };
        }
    }

    /// A fake desktop: windows with a state, and a log of what was done to them.
    struct Fake {
        z: RefCell<Vec<Win>>,
        log: RefCell<Vec<String>>,
        settles: RefCell<Vec<(Vec<Hwnd>, bool)>>,
        /// Does not let itself be minimized.
        stubborn: Option<Hwnd>,
    }

    impl Fake {
        fn new(handles: &[Hwnd]) -> Fake {
            let z = handles.iter().map(|&h| Win { hwnd: h, visible: true, cloaked: false, tool_window: false, minimizable: true, minimized: false, ours: false, shell: false, speck: false }).collect();
            Fake { z: RefCell::new(z), log: RefCell::new(Vec::new()), settles: RefCell::new(Vec::new()), stubborn: None }
        }
        fn set(&self, h: Hwnd, f: impl FnOnce(&mut Win)) {
            if let Some(w) = self.z.borrow_mut().iter_mut().find(|w| w.hwnd == h) {
                f(w);
            }
        }
        fn log(&self) -> Vec<String> {
            self.log.borrow().clone()
        }
    }

    impl WindowOps for Fake {
        fn z_order(&self) -> Vec<Win> {
            self.z.borrow().clone()
        }
        fn now(&self, windows: &[Hwnd]) -> Vec<Now> {
            let z = self.z.borrow();
            windows.iter().map(|&h| z.iter().find(|w| w.hwnd == h).map_or(Now { hwnd: h, exists: false, minimized: false }, |w| Now { hwnd: h, exists: true, minimized: w.minimized })).collect()
        }
        fn wait_for(&self, windows: &[Hwnd], minimized: bool) {
            self.settles.borrow_mut().push((windows.to_vec(), minimized));
        }
        fn minimize(&self, hwnd: Hwnd) {
            self.log.borrow_mut().push(format!("min {hwnd}"));
            self.set(hwnd, |w| w.minimized = Some(hwnd) != self.stubborn);
        }
        fn restore(&self, hwnd: Hwnd) {
            self.log.borrow_mut().push(format!("restore {hwnd}"));
            self.set(hwnd, |w| w.minimized = false);
        }
        fn order(&self, top_to_bottom: &[Hwnd]) {
            self.log.borrow_mut().push(format!("order {top_to_bottom:?}"));
        }
        fn raise_desktop(&self, raised: bool) {
            self.log.borrow_mut().push(format!("desktop {}", if raised { "up" } else { "down" }));
        }
    }

    #[test]
    fn asynchronous_window_changes_settle_before_the_next_toggle() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        d.toggle_show_desktop();
        d.toggle_show_desktop();
        assert_eq!(*d.ops.settles.borrow(), [(vec![10, 20], true), (vec![20, 10], false)]);
    }

    /// Issue 7448: one window that stays must not make the next press forget the others.
    #[test]
    fn a_window_that_does_not_go_leaves_the_way_back_for_the_others() {
        let mut d = Driver::new(Fake { stubborn: Some(20), ..Fake::new(&[10, 20, 30]) });
        d.toggle_show_desktop();
        d.toggle_show_desktop();
        assert_eq!(d.ops.log()[4..], ["desktop down", "restore 30", "restore 10", "order [10, 30]"]);
        assert!(!d.showing());
        // a window the user brings back by hand still begins a new round
        d.toggle_show_desktop();
        d.ops.set(10, |w| w.minimized = false);
        let before = d.ops.log().len();
        d.toggle_show_desktop();
        assert_eq!(d.ops.log()[before..], ["min 10", "min 20", "desktop up"]);
        // alone on the screen: the desktop goes up and comes down again
        let mut d = Driver::new(Fake { stubborn: Some(5), ..Fake::new(&[5]) });
        d.toggle_show_desktop();
        d.toggle_show_desktop();
        assert_eq!(d.ops.log(), ["min 5", "desktop up", "desktop down"]);
    }

    #[test]
    fn show_desktop_then_show_desktop_again_puts_everything_back_in_reverse_order() {
        let mut d = Driver::new(Fake::new(&[10, 20, 30]));
        d.toggle_show_desktop();
        assert_eq!(d.ops.log(), ["min 10", "min 20", "min 30", "desktop up"]);
        assert!(d.showing());
        d.toggle_show_desktop();
        assert_eq!(d.ops.log()[4..], ["desktop down", "restore 30", "restore 20", "restore 10", "order [10, 20, 30]"]);
        assert!(!d.showing());
        assert!(d.ops.z_order().iter().all(|w| !w.minimized));
    }

    #[test]
    fn a_new_window_up_means_minimize_not_restore() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        d.toggle_show_desktop();
        assert_eq!(d.ops.log(), ["min 10", "min 20", "desktop up"]);
        // a new window appeared while the desktop was showing: the click puts it away, it does not restore the others
        d.ops.z.borrow_mut().insert(0, Win { hwnd: 30, visible: true, cloaked: false, tool_window: false, minimizable: true, minimized: false, ours: false, shell: false, speck: false });
        d.toggle_show_desktop();
        assert_eq!(d.ops.log()[3..], ["min 30", "desktop up"]);
        assert!(d.ops.z_order().iter().all(|w| w.minimized));
        // nothing up now and the batch unchanged: the next click brings them all back
        d.toggle_show_desktop();
        assert!(d.ops.z_order().iter().all(|w| !w.minimized));
        assert!(!d.showing());
    }

    #[test]
    fn minimize_all_leaves_the_desktop_alone_and_its_undo_restores() {
        let mut d = Driver::new(Fake::new(&[1, 2]));
        d.minimize_all();
        assert_eq!(d.ops.log(), ["min 1", "min 2"]);
        d.undo_minimize_all();
        assert_eq!(d.ops.log()[2..], ["restore 2", "restore 1", "order [1, 2]"]);
    }

    #[test]
    fn a_window_that_was_restored_by_hand_or_closed_in_between_is_not_touched_again() {
        let mut d = Driver::new(Fake::new(&[1, 2, 3]));
        d.minimize_all();
        d.ops.set(2, |w| w.minimized = false); // the user brought it back
        d.ops.z.borrow_mut().retain(|w| w.hwnd != 3); // the user closed it
        d.undo_minimize_all();
        assert_eq!(d.ops.log()[3..], ["restore 1", "order [1]"]);
    }

    #[test]
    fn windows_that_cannot_or_should_not_be_minimized_are_left_out() {
        let f = Fake::new(&[1, 2, 3, 4]);
        f.set(2, |w| w.minimizable = false);
        f.set(3, |w| w.ours = true);
        f.set(4, |w| w.shell = true);
        let mut d = Driver::new(f);
        d.minimize_all();
        assert_eq!(d.ops.log(), ["min 1"]);
    }

    #[test]
    fn main_file_manager_window_is_not_excluded_from_show_desktop() {
        assert!(!is_own_non_file_manager(true, false, true), "a main file manager window in the same process should minimize");
        assert!(is_own_non_file_manager(true, true, true), "a desktop cover should stay excluded");
        assert!(is_own_non_file_manager(true, false, false), "other windows in the same process should stay excluded");
        assert!(is_own_non_file_manager(false, true, false), "desktop covers in another process should stay excluded");
        assert!(!is_own_non_file_manager(false, false, false), "another app's window should minimize");
        assert!(!is_own_non_file_manager(false, false, true), "a main file manager window in another process should minimize");
    }

    #[test]
    fn an_explorer_batch_stays_explorers_until_the_restore_click() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        // the minimize click over Explorer's desktop: decided here, carried out by Explorer, so the flag stands
        let (action, by_explorer) = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Minimize { ref windows, .. } if windows == &[10, 20]));
        assert!(by_explorer);
        assert!(d.explorer_batch(), "peeking on the minimize click must not clear the flag");
        d.ops.set(10, |w| w.minimized = true);
        d.ops.set(20, |w| w.minimized = true);
        // the restore click still sees whose batch it is, and clears it once the undo is asked for
        let (action, _) = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Restore { ref windows, .. } if windows == &[20, 10]));
        assert!(d.explorer_batch());
        d.clear_explorer_batch();
        assert!(!d.explorer_batch());
    }

    #[test]
    fn a_window_added_to_an_explorer_batch_is_restored_with_the_whole_list_by_us() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        let _ = d.decide_toggle_show_desktop();
        d.ops.set(10, |w| w.minimized = true);
        d.ops.set(20, |w| w.minimized = true);
        // a new window appeared over the shown desktop: the click puts it away with the batch, but a second Minimize All
        // inside Explorer would make its undo bring back only that one, so the batch stops being Explorer's to undo
        d.ops.z.borrow_mut().insert(0, Win { hwnd: 30, visible: true, cloaked: false, tool_window: false, minimizable: true, minimized: false, ours: false, shell: false, speck: false });
        let (action, by_explorer) = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Minimize { ref windows, .. } if windows == &[30]));
        assert!(by_explorer);
        assert!(!d.explorer_batch());
        d.ops.set(30, |w| w.minimized = true);
        let (action, _) = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Restore { ref windows, .. } if windows == &[20, 10, 30]));
        assert!(!d.explorer_batch(), "the restore is ours, over the whole list");
    }

    #[test]
    fn over_explorer_a_window_without_a_minimize_box_is_put_away_by_us() {
        // the game launcher of issue 1811 as the only window up: Explorer's Minimize All would leave it and the click
        // would do nothing, so the minimize and its restore are ours, as over our own cover
        let f = Fake::new(&[99]);
        f.set(99, |w| w.minimizable = false);
        let mut d = Driver::new(f);
        let (action, by_explorer) = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Minimize { ref windows, .. } if windows == &[99]));
        assert!(!by_explorer);
        assert!(!d.explorer_batch());
        d.apply(action);
        assert_eq!(d.ops.log(), ["min 99", "desktop up"]);
        d.toggle_show_desktop();
        assert_eq!(d.ops.log()[2..], ["desktop down", "restore 99", "order [99]"]);
        // beside ordinary windows the same: the whole click is ours, so nothing is left up
        let f = Fake::new(&[10, 99]);
        f.set(99, |w| w.minimizable = false);
        let mut d = Driver::new(f);
        let (action, by_explorer) = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Minimize { ref windows, .. } if windows == &[10, 99]));
        assert!(!by_explorer);
        assert!(!d.explorer_batch());
    }

    #[test]
    fn a_window_without_a_minimize_box_over_an_explorer_batch_does_not_block_the_restore() {
        let mut d = Driver::new(Fake::new(&[10, 20]));
        let _ = d.decide_toggle_show_desktop();
        d.ops.set(10, |w| w.minimized = true);
        d.ops.set(20, |w| w.minimized = true);
        // the launcher appeared over the shown desktop: the click is still the restore, and it is Explorer's undo
        d.ops.z.borrow_mut().insert(0, Win { hwnd: 99, visible: true, cloaked: false, tool_window: false, minimizable: false, minimized: false, ours: false, shell: false, speck: false });
        let (action, _) = d.decide_toggle_show_desktop();
        assert!(matches!(action, Action::Restore { ref windows, .. } if windows == &[20, 10]));
        assert!(d.explorer_batch());
    }

    #[test]
    fn the_real_system_can_be_asked_what_windows_there_are() {
        // read-only: nothing is minimized or restored here
        let z = SystemOps.z_order();
        assert!(!z.is_empty());
        let _ = SystemOps.now(&z.iter().map(|w| w.hwnd).take(3).collect::<Vec<_>>());
    }
}
