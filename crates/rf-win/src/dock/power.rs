//! The Start panel's power button: lock, sleep, hibernate and switch user (where Windows offers them), sign out, restart, shut down,
//! and the name of the user shown beside it.
//!
//! Nothing here runs by itself. [`perform`] makes the real call and is reached only from the user's click on the item (restart and
//! shut down after the "Emin misiniz?" step has been answered with yes); every decision around it is in [`Menu`], which is pure and
//! tested with no call at all. None of the calls needs administrator rights.
//!
//! Notes from the research: `ExitWindowsEx` and `SetSuspendState` need `SeShutdownPrivilege`, which the user's token holds but
//! disabled, so it is enabled first (a token privilege, not elevation). `ExitWindowsEx` is asynchronous (a true answer only means
//! the request was accepted) and gets a planned reason code, never 0.

/// What the power menu can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Lock,
    Sleep,
    /// Only where Windows' own power menu has it: see [`hibernate_offered`]. Issue 129.
    Hibernate,
    /// To the sign-in screen, with this user's programs left running. Only where Windows offers it: see [`switch_user_offered`].
    /// Issue 5826.
    SwitchUser,
    SignOut,
    Restart,
    Shutdown,
}

impl Action {
    /// Every item the menu can have, top to bottom ([`items`] leaves out what this PC does not offer).
    pub const ALL: [Action; 7] =
        [Action::Lock, Action::Sleep, Action::Hibernate, Action::SwitchUser, Action::SignOut, Action::Restart, Action::Shutdown];

    /// Restart and shut down close every program: they ask first. Lock, sleep and sign out are what the user asked for with the
    /// click (a sign out asks for unsaved work through the programs themselves).
    pub fn needs_confirmation(self) -> bool {
        matches!(self, Action::Restart | Action::Shutdown)
    }
}

/// The items of the menu on this PC, top to bottom: Hibernate only when `hibernate` (see [`hibernate_offered`]), Switch user only when
/// `switch_user` (see [`switch_user_offered`]).
pub fn items(hibernate: bool, switch_user: bool) -> Vec<Action> {
    Action::ALL.into_iter().filter(|a| (hibernate || *a != Action::Hibernate) && (switch_user || *a != Action::SwitchUser)).collect()
}

/// The place of "Shut down" in a menu of `items`; the last row where it is missing. Pure.
pub fn shut_down_row(items: &[Action]) -> usize {
    items.iter().position(|a| *a == Action::Shutdown).unwrap_or(items.len().saturating_sub(1))
}

/// Whether Windows itself offers Switch user here: not when the policy "Hide entry points for Fast User Switching" is on
/// (`hidden_by_policy`), and not in a remote session, where the same call only ends the connection.
fn can_switch_user(hidden_by_policy: bool, remote: bool) -> bool {
    !hidden_by_policy && !remote
}

/// [`can_switch_user`] of this session. Read-only, quick: asked when the menu opens.
pub fn switch_user_offered() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
    let hidden = windows_registry::LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System")
        .and_then(|k| k.get_u32("HideFastUserSwitching"))
        .is_ok_and(|v| v == 1);
    can_switch_user(hidden, unsafe { GetSystemMetrics(SM_REMOTESESSION) } != 0)
}

/// Whether Windows' own power menu shows Hibernate: the PC can hibernate (a hibernation file is there) and Control Panel's "Show in
/// Power menu: Hibernate" is ticked (`ShowHibernateOption` under `Explorer\FlyoutMenuSettings`). Read-only, quick: asked when the menu
/// opens.
pub fn hibernate_offered() -> bool {
    use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    let can = unsafe { GetPwrCapabilities(&mut caps) } && caps.SystemS4 && caps.HiberFilePresent;
    let shown = [windows_registry::LOCAL_MACHINE, windows_registry::CURRENT_USER].iter().any(|hive| {
        hive.open(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FlyoutMenuSettings").and_then(|k| k.get_u32("ShowHibernateOption")).is_ok_and(|v| v == 1)
    });
    can && shown
}

/// What the panel shows of the power button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Menu {
    #[default]
    Closed,
    /// The five items.
    Open,
    /// "Emin misiniz?" for this action.
    Confirming(Action),
}

/// What the click on an item leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Make the call now.
    Run(Action),
    /// Nothing happens yet; the menu changed.
    Asking,
}

/// An "Evet" that comes this soon after the question appeared is not an answer. The question appears under the pointer that chose
/// "Yeniden başlat" or "Bilgisayarı kapat", and the second click of a double click would otherwise answer a question nobody has read.
pub const CONFIRM_GRACE_MS: u64 = 600;

/// Whether an "Evet" (a click or Enter on it) counts, `shown_for_ms` after the question appeared. "Hayır" always counts.
pub fn yes_counts(shown_for_ms: u64) -> bool {
    shown_for_ms >= CONFIRM_GRACE_MS
}

impl Menu {
    /// The power button itself: opens the menu, or closes it (also from the question).
    pub fn toggled(self) -> Menu {
        match self {
            Menu::Closed => Menu::Open,
            Menu::Open | Menu::Confirming(_) => Menu::Closed,
        }
    }

    /// An item was clicked (or chosen with Enter). Returns the new state of the menu and what to do.
    /// When `skip_confirmation` is true (issue 3196), Restart and Shut down run at once with no confirmation step.
    pub fn choose(self, action: Action, skip_confirmation: bool) -> (Menu, Step) {
        let ask = !skip_confirmation && action.needs_confirmation();
        match self {
            Menu::Closed => (Menu::Closed, Step::Asking),
            Menu::Open if ask => (Menu::Confirming(action), Step::Asking),
            Menu::Open => (Menu::Closed, Step::Run(action)),
            // the question is only answered by its own buttons; a click on an item meanwhile asks about that one
            Menu::Confirming(_) if ask => (Menu::Confirming(action), Step::Asking),
            Menu::Confirming(_) => (Menu::Closed, Step::Run(action)),
        }
    }

    /// The answer to the question: yes runs the action, no goes back to the items.
    pub fn answer(self, yes: bool) -> (Menu, Step) {
        match self {
            Menu::Confirming(a) if yes => (Menu::Closed, Step::Run(a)),
            Menu::Confirming(_) => (Menu::Open, Step::Asking),
            other => (other, Step::Asking),
        }
    }

    /// Escape: leaves the question for the items, the items for nothing. False when the menu was already closed (Escape then belongs
    /// to the panel).
    pub fn escape(self) -> (Menu, bool) {
        match self {
            Menu::Closed => (Menu::Closed, false),
            Menu::Open => (Menu::Closed, true),
            Menu::Confirming(_) => (Menu::Open, true),
        }
    }
}

use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
use windows::Win32::Security::{AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::w;

/// Switches on `SeShutdownPrivilege` in this process's token (the user's token has it, switched off).
fn enable_shutdown_privilege() -> anyhow::Result<()> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token)?;
        let mut luid = LUID::default();
        let looked = LookupPrivilegeValueW(None, w!("SeShutdownPrivilege"), &mut luid);
        let result = looked.and_then(|_| {
            let tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
            AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None)
        });
        let _ = CloseHandle(token);
        result?;
    }
    Ok(())
}

/// Whether sleep here is Modern Standby: the PC has S0 low power idle (`aoac`) and none of the classic states S1 to S3 (`classic`).
/// `SetSuspendState` asks for a classic state and is refused on such a PC. Issue 4201.
fn sleeps_by_modern_standby(aoac: bool, classic: [bool; 3]) -> bool {
    aoac && !classic.contains(&true)
}

/// [`sleeps_by_modern_standby`] of this PC. Read-only; false when Windows does not say.
fn modern_standby_only() -> bool {
    use windows::Win32::System::Power::{GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES};
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    (unsafe { GetPwrCapabilities(&mut caps) }) && sleeps_by_modern_standby(caps.AoAc, [caps.SystemS1, caps.SystemS2, caps.SystemS3])
}

/// Puts a Modern Standby PC to sleep: there, switching the display off is what starts standby. The request goes to a hidden window of
/// our own (its default procedure carries it out), not to every window on the desktop, where one that hangs would hold it up.
fn enter_modern_standby() -> anyhow::Result<()> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, SC_MONITORPOWER, SendMessageW, WM_SYSCOMMAND, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP};
    // the release of the Enter that chose Sleep is input too, and would switch the display straight back on
    std::thread::sleep(std::time::Duration::from_millis(300));
    unsafe {
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        // 2: off (1 is low power, -1 is on)
        SendMessageW(hwnd, WM_SYSCOMMAND, Some(WPARAM(SC_MONITORPOWER as usize)), Some(LPARAM(2)));
        let _ = DestroyWindow(hwnd);
    }
    Ok(())
}

/// Makes the call. ONLY from the user's click (see the module docs); never from a test or a probe. Blocks briefly: a worker thread.
pub fn perform(action: Action) -> anyhow::Result<()> {
    use windows::Win32::System::Power::SetSuspendState;
    use windows::Win32::System::RemoteDesktop::{WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSDisconnectSession};
    use windows::Win32::System::Shutdown::{EWX_LOGOFF, EWX_REBOOT, EWX_SHUTDOWN, EXIT_WINDOWS_FLAGS, ExitWindowsEx, LockWorkStation, SHUTDOWN_REASON};
    // SHTDN_REASON_FLAG_PLANNED | major "other" | minor "other": a planned, ordinary request
    let planned = SHUTDOWN_REASON(0x8000_0000);
    match action {
        Action::Lock => unsafe { LockWorkStation()? },
        Action::Sleep if modern_standby_only() => enter_modern_standby()?,
        Action::Sleep => {
            enable_shutdown_privilege()?;
            anyhow::ensure!(unsafe { SetSuspendState(false, false, false) }, "the system refused to sleep");
        }
        Action::Hibernate => {
            enable_shutdown_privilege()?;
            anyhow::ensure!(unsafe { SetSuspendState(true, false, false) }, "the system refused to hibernate");
        }
        // (disconnecting this session is what Windows' own Switch user does: the sign-in screen comes, the programs stay)
        Action::SwitchUser => unsafe { WTSDisconnectSession(Some(WTS_CURRENT_SERVER_HANDLE), WTS_CURRENT_SESSION, false)? },
        Action::SignOut => unsafe { ExitWindowsEx(EWX_LOGOFF, planned)? },
        Action::Restart => {
            enable_shutdown_privilege()?;
            unsafe { ExitWindowsEx(EWX_REBOOT, planned)? }
        }
        Action::Shutdown => {
            enable_shutdown_privilege()?;
            // EWX_HYBRID_SHUTDOWN: what Windows' own button does (fast start-up where it is on)
            unsafe { ExitWindowsEx(EXIT_WINDOWS_FLAGS(EWX_SHUTDOWN.0 | 0x0040_0000), planned)? }
        }
    }
    Ok(())
}

/// Windows' own "Shut Down Windows" box, as Alt+F4 on Explorer's desktop shows it (the shell's `IShellDispatch::ShutdownWindows`). It
/// needs Explorer as the shell; it shows the box, and the user's choice in it is the system's, not ours. Call it from a thread of its
/// own (COM; the call can stay in the box until it is answered, and this waits a moment for the box to come up). Issue 4166.
///
/// On one PC (reported on Discord, Windows 11 26200) the call came back without a box, while Alt+F4 on Explorer's own desktop showed
/// it. So when no window of Explorer comes up, its desktop window is asked to close: that is what the key itself ends in there, and
/// Explorer answers it with the box.
pub fn windows_shutdown_box() -> windows::core::Result<()> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::UI::Shell::{IShellDispatch, Shell};
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, GetShellWindow, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};
    let desktop = unsafe { GetShellWindow() };
    let mut explorer = 0u32;
    unsafe { GetWindowThreadProcessId(desktop, Some(&mut explorer)) };
    let before = visible_windows_of(explorer);
    if explorer != 0 {
        // (the box is Explorer's, and the key press was ours)
        let _ = unsafe { AllowSetForegroundWindow(explorer) };
    }
    // (a thread of its own: the call below may stay until the box is answered)
    if explorer != 0 {
        let before = before.clone();
        let _ = std::thread::Builder::new().name("rf-shutdown-front".into()).spawn(move || bring_box_forward(explorer, &before));
    }
    let asked = std::time::Instant::now();
    let answer = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance::<_, IShellDispatch>(&Shell, None, CLSCTX_INPROC_SERVER).and_then(|shell| shell.ShutdownWindows())
    };
    if stayed_in_the_box(asked.elapsed()) {
        return answer;
    }
    for _ in 0..10 {
        if visible_windows_of(explorer).iter().any(|w| !before.contains(w)) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // (asked again here: the window must still be Explorer's, never our own desktop as the shell)
    if explorer == 0 || crate::shellhost::mode::detect() != crate::shellhost::mode::ShellMode::Beside {
        return answer;
    }
    log::warn!("alt+f4: Windows' shut down box did not come up ({answer:?}), asking Explorer's desktop for it");
    unsafe { PostMessageW(Some(desktop), WM_CLOSE, WPARAM(0), LPARAM(0)) }
}

/// Puts the shut down box in front once it is up: asked for from our own desktop, it can open under the other windows (issue 8270).
/// Only a dialog of Explorer's that was not there before is touched, and only once. Two seconds without one: nothing is done.
fn bring_box_forward(explorer: u32, before: &[isize]) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, HWND_TOP, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos};
    for _ in 0..40 {
        for w in visible_windows_of(explorer).into_iter().filter(|w| !before.contains(w)) {
            let h = HWND(w as *mut _);
            let mut class = [0u16; 16];
            let n = unsafe { GetClassNameW(h, &mut class) }.max(0) as usize;
            if String::from_utf16_lossy(&class[..n]) != "#32770" {
                continue;
            }
            if !unsafe { SetForegroundWindow(h) }.as_bool() {
                let _ = unsafe { SetWindowPos(h, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE) };
            }
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Whether the call to the shell took so long that the box was up and has been answered: it must not be opened a second time then.
fn stayed_in_the_box(took: std::time::Duration) -> bool {
    took >= std::time::Duration::from_millis(500)
}

/// The visible top-level windows of process `pid` (none for 0).
fn visible_windows_of(pid: u32) -> Vec<isize> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible};
    use windows::core::BOOL;
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        // SAFETY: `lp` is the pair below, alive for the whole of `EnumWindows`, which calls this on the same thread
        let (pid, out) = unsafe { &mut *(lp.0 as *mut (u32, Vec<isize>)) };
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut owner)) };
        if owner == *pid && unsafe { IsWindowVisible(h) }.as_bool() {
            out.push(h.0 as isize);
        }
        true.into()
    }
    let mut found = (pid, Vec::new());
    if pid != 0 {
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
    }
    found.1
}

/// The name of the signed-in user as Windows shows it ("Ad Soyad"), else the account name.
pub fn display_name() -> String {
    use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
    let mut buf = [0u16; 256];
    let mut n = buf.len() as u32;
    let got = unsafe { GetUserNameExW(NameDisplay, Some(windows::core::PWSTR(buf.as_mut_ptr())), &mut n) };
    if got && n > 0 {
        let s = String::from_utf16_lossy(&buf[..n as usize]);
        if !s.trim().is_empty() {
            return s;
        }
    }
    std::env::var("USERNAME").unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: Menu, a: Action) -> (Menu, Step) {
        m.choose(a, false)
    }

    #[test]
    fn a_shut_down_box_that_was_answered_is_not_opened_again() {
        assert!(!stayed_in_the_box(std::time::Duration::from_millis(40)), "the call came back at once: look for the box");
        assert!(stayed_in_the_box(std::time::Duration::from_secs(3)));
        assert!(visible_windows_of(0).is_empty(), "no Explorer");
    }

    #[test]
    fn lock_sleep_and_sign_out_run_at_once_restart_and_shutdown_ask_first() {
        for a in [Action::Lock, Action::Sleep, Action::SwitchUser, Action::SignOut] {
            assert!(!a.needs_confirmation());
            assert_eq!(run(Menu::Open, a), (Menu::Closed, Step::Run(a)));
        }
        for a in [Action::Restart, Action::Shutdown] {
            assert!(a.needs_confirmation());
            assert_eq!(run(Menu::Open, a), (Menu::Confirming(a), Step::Asking), "nothing runs before the answer");
        }
    }

    #[test]
    fn restart_and_shutdown_run_at_once_when_confirmation_is_skipped_and_other_actions_are_unaffected() {
        for skip in [false, true] {
            for a in [Action::Lock, Action::Sleep, Action::Hibernate, Action::SwitchUser, Action::SignOut] {
                assert!(!a.needs_confirmation());
                assert_eq!(Menu::Open.choose(a, skip), (Menu::Closed, Step::Run(a)));
                assert_eq!(Menu::Confirming(Action::Restart).choose(a, skip), (Menu::Closed, Step::Run(a)));
                assert_eq!(Menu::Closed.choose(a, skip), (Menu::Closed, Step::Asking));
            }
        }
        for a in [Action::Restart, Action::Shutdown] {
            assert!(a.needs_confirmation());
            assert_eq!(Menu::Open.choose(a, false), (Menu::Confirming(a), Step::Asking));
            assert_eq!(Menu::Confirming(Action::Shutdown).choose(a, false), (Menu::Confirming(a), Step::Asking));
            assert_eq!(Menu::Open.choose(a, true), (Menu::Closed, Step::Run(a)));
            assert_eq!(Menu::Confirming(Action::Shutdown).choose(a, true), (Menu::Closed, Step::Run(a)));
            assert_eq!(Menu::Closed.choose(a, true), (Menu::Closed, Step::Asking));
        }
    }

    #[test]
    fn the_question_runs_the_action_only_on_yes() {
        let asking = Menu::Confirming(Action::Shutdown);
        assert_eq!(asking.answer(true), (Menu::Closed, Step::Run(Action::Shutdown)));
        assert_eq!(asking.answer(false), (Menu::Open, Step::Asking));
        // an answer with no question runs nothing
        assert_eq!(Menu::Open.answer(true), (Menu::Open, Step::Asking));
        assert_eq!(Menu::Closed.answer(true), (Menu::Closed, Step::Asking));
    }

    #[test]
    fn a_click_on_another_item_while_asking_asks_about_that_one_and_never_runs_the_old_one() {
        let asking = Menu::Confirming(Action::Restart);
        assert_eq!(asking.choose(Action::Shutdown, false), (Menu::Confirming(Action::Shutdown), Step::Asking));
        assert_eq!(asking.choose(Action::Lock, false), (Menu::Closed, Step::Run(Action::Lock)));
        // a menu that is closed runs nothing whatever arrives
        for a in Action::ALL {
            assert_eq!(Menu::Closed.choose(a, false).1, Step::Asking);
        }
    }

    #[test]
    fn a_yes_in_the_moment_after_the_question_appears_is_not_an_answer() {
        // the second click of a double click on "Yeniden başlat" lands on the question that the first click opened
        assert!(!yes_counts(0));
        assert!(!yes_counts(120));
        assert!(!yes_counts(CONFIRM_GRACE_MS - 1));
        assert!(yes_counts(CONFIRM_GRACE_MS));
        assert!(yes_counts(5_000));
    }

    #[test]
    fn escape_steps_back_one_level_and_leaves_the_panel_alone_until_the_menu_is_closed() {
        assert_eq!(Menu::Confirming(Action::Restart).escape(), (Menu::Open, true));
        assert_eq!(Menu::Open.escape(), (Menu::Closed, true));
        assert_eq!(Menu::Closed.escape(), (Menu::Closed, false));
    }

    #[test]
    fn the_button_opens_and_closes_the_menu() {
        assert_eq!(Menu::Closed.toggled(), Menu::Open);
        assert_eq!(Menu::Open.toggled(), Menu::Closed);
        assert_eq!(Menu::Confirming(Action::Restart).toggled(), Menu::Closed);
    }

    #[test]
    fn the_items_in_the_order_of_the_menu_hibernate_only_where_windows_offers_it() {
        assert_eq!(items(false, false), [Action::Lock, Action::Sleep, Action::SignOut, Action::Restart, Action::Shutdown]);
        assert_eq!(items(true, false), [Action::Lock, Action::Sleep, Action::Hibernate, Action::SignOut, Action::Restart, Action::Shutdown]);
        assert!(!Action::Hibernate.needs_confirmation(), "Windows' own Hibernate does not ask either");
        // read-only
        eprintln!("hibernate offered here: {}", hibernate_offered());
    }

    /// Issue 5826: Switch user, above Sign out as in Windows' own box, unless a policy hides it or the session is a remote one.
    #[test]
    fn switch_user_is_there_only_where_windows_offers_it() {
        assert_eq!(items(false, true), [Action::Lock, Action::Sleep, Action::SwitchUser, Action::SignOut, Action::Restart, Action::Shutdown]);
        assert_eq!(items(true, true), Action::ALL);
        assert_eq!((shut_down_row(&items(true, true)), shut_down_row(&items(false, false)), shut_down_row(&[])), (6, 4, 0));
        assert!(can_switch_user(false, false));
        assert!(!can_switch_user(true, false), "an administrator hid it");
        assert!(!can_switch_user(false, true), "it would only end the remote connection");
        // read-only
        eprintln!("switch user offered here: {}", switch_user_offered());
    }

    /// Issue 4201: `SetSuspendState` is refused where S0 low power idle is the only kind of sleep.
    #[test]
    fn sleep_is_modern_standby_only_where_no_classic_state_is_there() {
        assert!(sleeps_by_modern_standby(true, [false, false, false]));
        assert!(!sleeps_by_modern_standby(true, [false, false, true]), "a classic state is there: SetSuspendState takes it");
        assert!(!sleeps_by_modern_standby(false, [false, false, true]));
        assert!(!sleeps_by_modern_standby(false, [false, false, false]), "no sleep at all: the refusal is shown");
    }

    /// Read-only: the name Windows shows for the user.
    #[test]
    fn the_user_has_a_display_name() {
        let n = display_name();
        eprintln!("display name: {} characters", n.chars().count());
        assert!(!n.trim().is_empty());
    }
}
