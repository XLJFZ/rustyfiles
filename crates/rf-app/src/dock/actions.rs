//! What the dock's clicks start. Each runs on a thread of its own: starting a program or asking the shell can take a moment and
//! the dock must not stall while it does.
//!
//! Opening rustyfiles things goes through the program itself (`rustyfiles.exe <argument>`): the running rustyfiles takes the
//! argument over its single-instance pipe (a new tab, the quick search), and when none runs this starts one, exactly as a shortcut
//! or the hotkey would.

use rf_win::dock::{ClickAction, DockApp, Launch, Place};

/// The command line that opens the quick search in rustyfiles.
pub fn quick_search_args() -> Vec<String> {
    vec![crate::quick_search::LAUNCH_ARG.to_string()]
}

/// The command line that opens a place in rustyfiles: the argument rustyfiles takes on its own command line.
pub fn place_args(place: Place) -> Vec<String> {
    vec![place.open_argument()]
}

pub(crate) fn run_rustyfiles(args: Vec<String>) {
    run_rustyfiles_here(args, None);
}

/// `here`: the screen its new window is to open on (`open_here::wish_place`).
fn run_rustyfiles_here(args: Vec<String>, here: Option<super::open_here::Wish>) {
    std::thread::spawn(move || {
        let exe = match std::env::current_exe() {
            Ok(e) => e,
            Err(e) => {
                log::warn!("dock: cannot find rustyfiles.exe: {e}");
                return;
            }
        };
        let follow = here.map(super::open_here::Wish::begin);
        if let Err(e) = std::process::Command::new(exe).args(&args).spawn() {
            log::warn!("dock: cannot start rustyfiles {args:?}: {e}");
            return;
        }
        if let Some(follow) = follow {
            follow.run();
        }
    });
}

pub fn open_quick_search() {
    run_rustyfiles(quick_search_args());
}

/// The command line that starts the main rustyfiles without a window (for the file index the dock's search asks it for).
pub fn background_main_args() -> Vec<String> {
    vec![crate::search_pipe::START_ARG.to_string()]
}

/// The user chose "start rustyfiles in the background" in the search results.
pub fn start_main_in_background() {
    run_rustyfiles(background_main_args());
}

/// The command line that opens rustyfiles' settings (the same one the main app's own tray menu leads to). `overview` is the new
/// layout's name for what `general` opened (design 4.13); the old name still works.
pub fn settings_args() -> Vec<String> {
    vec!["--settings=overview".to_string()]
}

/// The command line that opens a folder with `path` selected in it: Explorer's own `/select,` form, which rustyfiles takes.
pub fn show_in_folder_args(path: &std::path::Path) -> Vec<String> {
    vec![format!("/select,{}", path.display())]
}

pub fn open_place(place: Place, here: Option<super::open_here::Wish>) {
    match place {
        Place::TaskManager => open_task_manager(),
        _ => run_rustyfiles_here(place_args(place), here),
    }
}

/// The Dock's Recycle Bin menu: Windows empties the bin after its own question (discussion 1439). Off the interface thread.
pub fn empty_bin() {
    std::thread::spawn(|| {
        rf_win::shell::ensure_com();
        if let Err(e) = rf_win::recycle::empty(true) {
            log::warn!("dock: empty the Recycle Bin: {e:#}");
        }
    });
}

/// The Dock's Recycle Bin menu: the item deleted last goes back where it was, as the sidebar's Recycle Bin menu does it. Off the
/// interface thread.
pub fn restore_last_deleted() {
    std::thread::spawn(|| {
        rf_win::shell::ensure_com();
        match rf_win::recycle::latest_item() {
            Ok(Some(it)) => {
                if let Err(e) = rf_win::recycle::restore(std::slice::from_ref(&it)) {
                    log::warn!("dock: restore the last deleted item: {e:#}");
                }
            }
            Ok(None) => {}
            Err(e) => log::warn!("dock: list the Recycle Bin: {e:#}"),
        }
    });
}

/// Whether a start of Task Manager is under way or has just been made (a second right click in that moment must not start another).
static TASK_MANAGER: std::sync::Mutex<rf_win::dock::taskmgr::StartGate> = std::sync::Mutex::new(rf_win::dock::taskmgr::StartGate::new());

/// The clock the gate is timed on: milliseconds since the first look at it.
fn gate_ms() -> u64 {
    use std::sync::LazyLock;
    static START: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);
    START.elapsed().as_millis() as u64
}

/// A right click on the empty glass of an island: Windows' Task Manager, as a right click on Windows' taskbar offers it. Started
/// through the shell's "open" (no elevation is asked for by us: Task Manager's own manifest decides what it needs), once: a second
/// right click while it starts, or in the moment after, starts nothing. If Task Manager is already open, starting it again brings it
/// forward. The shell call is made on the shell thread (`rf_win::sta`), not on a thread of our own: a worker that calls the shell
/// becomes an apartment that never pumps, which that module's comment says the shell does not survive. The gate is opened from the
/// same job when the call returns, so it stays shut for as long as the call is held (an elevation prompt waiting for an answer).
///
/// With Settings › Dock › "Open HyperTask" on and the HyperTask add-on installed, HyperTask is started instead (issue 1096), with
/// rustyfiles' language and theme; a second start brings its window forward, as with Windows' one. If it cannot be started, Windows'
/// Task Manager is, so the click is never lost. A program chosen in Settings › Dock comes before both, with the same way out (issue
/// 4043).
pub fn open_task_manager() {
    open_task_manager_using(crate::settings::task_manager_program(), crate::settings::dock_hypertask());
}

/// [`open_task_manager`] with the choice made by the caller: Ctrl+Shift+Esc (`hypertask_key`) asks for HyperTask whatever the Dock's
/// own switch says, and still falls back to Windows' Task Manager when the add-on is gone or does not start.
pub fn open_task_manager_using(chosen: Option<std::path::PathBuf>, hypertask: bool) {
    let go = TASK_MANAGER.lock().map(|mut g| g.begin(gate_ms())).unwrap_or(false);
    if !go {
        return;
    }
    let is_chosen = chosen.is_some();
    let addon = if hypertask && !is_chosen { crate::addons::program(HYPERTASK_ADDON) } else { None };
    let addon = addon.map(|path| addon_launch(path, crate::i18n::active().code(), crate::settings::theme_override()));
    let other = chosen.map(|path| Launch::Exe { path, args: String::new() }).or(addon);
    let front = rf_win::dock::foreground_root();
    rf_win::sta::run(move |_| {
        let started = match other {
            Some(launch) => start_other(&launch, front).or_else(|e| {
                // (a no at the prompt of a chosen program is an answer, below: Windows' own does not open instead of it)
                if is_chosen && rf_win::dock::taskmgr::was_cancelled(&e) {
                    return Err(e);
                }
                log::warn!("dock: cannot start {}, starting Windows' Task Manager: {e:#}", if is_chosen { "the chosen task manager" } else { "HyperTask" });
                rf_win::dock::launch::start(&rf_win::dock::taskmgr::launch())
            }),
            None => rf_win::dock::launch::start(&rf_win::dock::taskmgr::launch()),
        };
        match started {
            Ok(()) => {}
            // the user said no at the prompt Task Manager's manifest asked for: an answer, not a fault
            Err(e) if rf_win::dock::taskmgr::was_cancelled(&e) => log::debug!("dock: Task Manager was not started: the prompt was declined"),
            Err(e) => log::warn!("dock: cannot start Task Manager: {e:#}"),
        }
        if let Ok(mut g) = TASK_MANAGER.lock() {
            g.finished(gate_ms());
        }
    });
}

/// Starts another task manager than Windows' own. A program that is gone is an error here: the shell would say it in a box of its own,
/// over the Task Manager that opens in its place.
fn start_other(launch: &Launch, front: isize) -> anyhow::Result<()> {
    if let Launch::Exe { path, .. } = launch {
        anyhow::ensure!(path.is_file(), "{} is not there", path.display());
    }
    rf_win::dock::launch::start_and_activate(launch, front)
}

/// HyperTask's id in `addons.json` (issue 1096).
const HYPERTASK_ADDON: &str = "hypertask";

/// The file name of the program the Dock's Task Manager place starts ([`open_task_manager`]).
pub fn task_manager_file_name() -> String {
    match crate::settings::task_manager_program() {
        Some(path) => path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        None if crate::settings::dock_hypertask() => format!("{HYPERTASK_ADDON}.exe"),
        None => rf_win::dock::taskmgr::PROGRAM.into(),
    }
}

/// The program whose icon the Task Manager place shows before Windows' own: the chosen one, or HyperTask's when that is what the
/// place opens. It kept Windows' icon until HyperTask was running (Discord, 2026-12-29).
pub fn task_manager_icon() -> Option<std::path::PathBuf> {
    crate::settings::task_manager_program().or_else(|| crate::settings::dock_hypertask().then(|| crate::addons::program(HYPERTASK_ADDON)).flatten())
}

/// How HyperTask is started: its program, with the language rustyfiles shows and its light/dark/black choice, so the
/// add-on's window matches from its first frame. Both are plain codes ("ru-RU", "dark"), never with a space or a quote.
fn addon_launch(path: std::path::PathBuf, lang: &str, theme: crate::settings::ThemePref) -> Launch {
    Launch::Exe { path, args: format!("--lang {lang} --theme {}", theme.code()) }
}

/// Whether a dock pin/app represents Windows File Explorer (its AUMID, its taskbar shortcut, or bare `explorer.exe`).
fn is_file_explorer_pin(key: &str, launch: Option<&Launch>) -> bool {
    if key.eq_ignore_ascii_case("microsoft.windows.explorer") {
        return true;
    }
    match launch {
        Some(Launch::Packaged(id)) => id.eq_ignore_ascii_case("microsoft.windows.explorer"),
        Some(Launch::Link(p)) => p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("file explorer.lnk")),
        Some(Launch::Exe { path, args }) => {
            args.trim().is_empty() && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
        }
        None => false,
    }
}

/// When `catch_explorer_windows` is enabled and the user launches the File Explorer dock pin, open rustyfiles at Home directly
/// instead of spawning `explorer.exe` only to veil and close it (zero flash).
fn effective_launch(action: ClickAction, key: &str, launch: Option<Launch>, catch_explorer_windows: bool, own_exe: Option<std::path::PathBuf>) -> Option<Launch> {
    if matches!(action, ClickAction::Start) && catch_explorer_windows && is_file_explorer_pin(key, launch.as_ref()) {
        if let Some(path) = own_exe {
            return Some(Launch::Exe { path, args: rf_core::history::HOME_SHELL_PARSING.to_string() });
        }
    }
    launch
}

fn catch_explorer_on() -> bool {
    crate::settings::CATCH_EXPLORER_WINDOWS.load(std::sync::atomic::Ordering::Relaxed)
}

/// What a click on `app` does now, as `rf_win::dock::model::click_action` decides.
pub fn click_action(app: &DockApp, cx: &gpui::App) -> ClickAction {
    let foreground = rf_win::dock::foreground_among(&app.windows);
    let next_window = cx.global::<crate::settings::Settings>().dock_click_next_window;
    rf_win::dock::model::click_action(&rf_win::switcher::mru::last_used_first(&app.windows), foreground, rf_win::window::is_minimized(foreground), next_window)
}

/// A click on an app: `action` is [`click_action`]'s.
pub fn click_app(app: &DockApp, action: ClickAction) {
    let cursor = rf_win::window::cursor_pos().unwrap_or((0, 0));
    if action == ClickAction::Start {
        rf_win::look::win::allow_any_foreground();
    }
    let launch = effective_launch(action, &app.key, app.launch.clone(), catch_explorer_on(), std::env::current_exe().ok());
    perform(action, launch, None, cursor, true, |_| {});
}

/// [`click_app`] that says how it went: `done` is called from the worker thread when the action is over, with `None` when it worked and
/// with the sentence for the user (`shellless::start_failure_text`, the one the Start panel shows) when it failed. The dock's icon shakes
/// on it. `here` is the clicked dock's screen when a started app's window is to open there (`open_here::wish`).
pub fn click_app_reporting(app: &DockApp, action: ClickAction, here: Option<super::open_here::Wish>, done: impl FnOnce(Option<String>) + Send + 'static) {
    let cursor = rf_win::window::cursor_pos().unwrap_or((0, 0));
    if action == ClickAction::Start {
        rf_win::look::win::allow_any_foreground();
    }
    let launch = effective_launch(action, &app.key, app.launch.clone(), catch_explorer_on(), std::env::current_exe().ok());
    perform(action, launch, here, cursor, true, done);
}

/// A middle click on an app, or Shift and a left click (issue 7126): another instance. `here` as for [`click_app_reporting`].
pub fn middle_click_app(app: &DockApp, here: Option<super::open_here::Wish>) {
    let action = rf_win::dock::model::middle_click_action();
    let cursor = rf_win::window::cursor_pos().unwrap_or((0, 0));
    rf_win::look::win::allow_any_foreground();
    let launch = effective_launch(action, &app.key, app.launch.clone(), catch_explorer_on(), std::env::current_exe().ok());
    perform(action, launch, here, cursor, false, |_| {});
}

/// A middle click on an app with `dock_middle_click_end_task` on: the app's task ends without being asked, as the app menu's "End
/// task" row ends it (issue 4209). Off the interface thread, and the windows are checked again there, so a handle that went to
/// another program meanwhile ends nothing; Explorer, the dock and rustyfiles itself are never ended (`winops::end_targets`).
pub fn end_task_app(windows: Vec<rf_win::dock::winops::WinRef>, name: String) {
    std::thread::spawn(move || {
        let (ended, refused) = rf_win::dock::winops::end_task(&windows);
        log::info!("dock: end task for {name:?}: {ended} process(es) ended, {refused} refused");
    });
}

/// A middle click on a running app's icon when Settings › Dock › "middle click closes" is on: asks the window used last to close,
/// as the app menu's "Close window" does. `app.windows` is last used first, and a handle that went to another program meanwhile is
/// not closed (`rf_win::dock::winops::WinRef`).
pub fn close_last_window(app: &DockApp) {
    if let Some(w) = rf_win::dock::winops::refs(&app.windows).first().copied() {
        rf_win::dock::winops::close_window(w);
    }
}

fn perform(action: ClickAction, launch: Option<Launch>, here: Option<super::open_here::Wish>, cursor: (i32, i32), allow_tray_restore: bool, done: impl FnOnce(Option<String>) + Send + 'static) {
    // Every action talks to another program: starting it, or sending a window of it a show / minimise request. A program that
    // hangs would hold up whichever thread asks, so none of it runs on the UI thread. Any thread of this process may bring a window
    // forward: what lets it is that the process has just received the user's click, not which thread handles it.
    std::thread::spawn(move || {
        // (issue 5627: only a start has a new window to wait for; the windows that are there are noted before it)
        let follow = here.filter(|_| action == ClickAction::Start && launch.is_some()).map(super::open_here::Wish::begin);
        match perform_in_app(action, launch.as_ref(), cursor, allow_tray_restore) {
            Ok(()) => {
                done(None);
                // (this thread, which has nothing else to do, waits for the window and moves it)
                if let Some(follow) = follow {
                    follow.run();
                }
            }
            Err(e) => {
                log::warn!("dock: {action:?} failed: {e:#}");
                done(Some(crate::shellless::start_failure_text(&e)));
            }
        }
    });
}

/// [`rf_win::dock::launch::perform`], with the Dock's own tray engine restoring already-running QQ/Weixin/WeChat instances via their
/// native tray callback before falling back to hidden-window restoration or a fresh start.
fn perform_in_app(action: ClickAction, launch: Option<&Launch>, cursor: (i32, i32), allow_tray_restore: bool) -> anyhow::Result<()> {
    if action == ClickAction::Start {
        let Some(l) = launch else { return Ok(()) };
        if allow_tray_restore
            && let Some(exe) = rf_win::dock::launch::resolve_tray_chat_program(l)
            && restore_tray_chat_program(&exe, cursor)
        {
            return Ok(());
        }
        return rf_win::dock::launch::start(l);
    }
    rf_win::dock::launch::perform(action, launch)
}

/// Brings back a running QQ/Weixin/WeChat client that closed to the system tray without starting a second copy (which opens a login screen).
/// Returns `true` if an already-running instance was restored (or already had a live tray icon handled), `false` if the app is not running.
fn restore_tray_chat_program(exe: &std::path::Path, cursor: (i32, i32)) -> bool {
    use rf_win::dock::tray_strip::ClickKind;
    use std::time::{Duration, Instant};

    // Tier 1: native tray callback through the Dock's tray host (preserves Electron/Qt internal window state).
    let mut clicked = crate::dock::tray_source::click_program(exe, ClickKind::Left, cursor);

    // Tier 2: if the tray host is running and the chat app already has windows, ask ONLY that app to re-register its tray icon
    // (recovers from sign-in startup races or missed TaskbarCreated announcements without disturbing any other app).
    if !clicked && crate::dock::tray_source::has_host() && rf_win::tasklist::has_running_windows_for_program(exe) {
        let told = rf_win::tasklist::request_tray_reregister_for_program(exe);
        if told > 0 {
            let deadline = Instant::now() + Duration::from_millis(300);
            while Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(30));
                if crate::dock::tray_source::click_program(exe, ClickKind::Left, cursor) {
                    clicked = true;
                    break;
                }
            }
        }
    }

    if clicked {
        if let Some(hwnd) = wait_for_chat_window(exe, Duration::from_millis(450)) {
            ensure_chat_window_front(hwnd);
            return true;
        }
        // Some configurations open only on double-click of the tray icon: retry once if no visible window appeared yet.
        if crate::dock::tray_source::click_program(exe, ClickKind::LeftDouble, cursor)
            && let Some(hwnd) = wait_for_chat_window(exe, Duration::from_millis(450))
        {
            ensure_chat_window_front(hwnd);
            return true;
        }
        // Final fallback if the tray callback did not unhide the window: restore the hidden main window rather than spawning a login screen.
        if let Some(hwnd) = rf_win::tasklist::hidden_main_window_of(exe) {
            rf_win::dock::launch::restore_hidden_main_window(hwnd);
        }
        return true;
    }

    // Tier 3: tray host unavailable (e.g. shell_tray_host = false) — restore hidden main window if one exists.
    if let Some(hwnd) = rf_win::tasklist::hidden_main_window_of(exe) {
        rf_win::dock::launch::restore_hidden_main_window(hwnd);
        return true;
    }

    false
}

fn wait_for_chat_window(exe: &std::path::Path, limit: std::time::Duration) -> Option<isize> {
    let deadline = std::time::Instant::now() + limit;
    loop {
        if let Some(hwnd) = rf_win::tasklist::window_for_program_matching(exe) {
            return Some(hwnd);
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

fn ensure_chat_window_front(hwnd: isize) {
    if rf_win::window::is_minimized(hwnd) || rf_win::dock::foreground_root() != hwnd {
        rf_win::dock::launch::activate(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_field_opens_the_quick_search_the_way_the_launch_argument_does() {
        assert_eq!(quick_search_args(), vec!["--quick-search".to_string()]);
    }

    #[test]
    fn the_start_panels_actions_use_the_command_lines_rustyfiles_understands() {
        assert_eq!(background_main_args(), vec!["--no-window".to_string()]);
        assert_eq!(settings_args(), vec!["--settings=overview".to_string()]);
        assert_eq!(show_in_folder_args(std::path::Path::new(r"C:\Users\x\a b\c.txt")), vec![r"/select,C:\Users\x\a b\c.txt".to_string()]);
    }

    #[test]
    fn task_manager_is_started_on_the_shell_thread_and_not_on_a_thread_of_our_own() {
        let src = include_str!("actions.rs");
        let body = src.split("pub fn open_task_manager_using(").nth(1).and_then(|rest| rest.split("\n}").next()).expect("the function is there");
        assert!(body.contains("rf_win::sta::run("), "the shell call belongs on the shell thread");
        assert!(!body.contains("thread::spawn"), "a worker that calls the shell becomes an apartment that never pumps");
    }

    #[test]
    fn a_task_manager_that_was_removed_is_an_error_and_not_a_box_of_the_shell() {
        let gone = std::env::temp_dir().join("rf-no-such-task-manager.exe");
        let e = start_other(&Launch::Exe { path: gone, args: String::new() }, 0).unwrap_err();
        assert!(e.to_string().contains("is not there"), "{e:#}");
        assert!(!rf_win::dock::taskmgr::was_cancelled(&e), "so Windows' Task Manager opens");
    }

    #[test]
    fn hypertask_gets_the_language_and_theme() {
        let path = std::path::PathBuf::from(r"C:\data\addons\hypertask\0.1.1\hypertask.exe");
        let launch = addon_launch(path.clone(), "ru-RU", crate::settings::ThemePref::Black);
        assert_eq!(launch, Launch::Exe { path, args: "--lang ru-RU --theme black".into() });
    }

    #[test]
    fn the_places_open_with_their_own_argument() {
        let bin = place_args(Place::RecycleBin);
        assert_eq!(bin, vec!["shell:RecycleBinFolder".to_string()]);
        let downloads = place_args(Place::Downloads);
        assert_eq!(downloads.len(), 1);
        assert!(!downloads[0].is_empty());
        let tm = place_args(Place::TaskManager);
        assert_eq!(tm, vec!["taskmgr".to_string()]);
    }

    #[test]
    fn file_explorer_pin_launches_rustyfiles_home_directly_when_catch_is_on() {
        let own = Some(std::path::PathBuf::from(r"C:\Apps\rustyfiles.exe"));
        let lnk = Some(Launch::Link(std::path::PathBuf::from(r"C:\Pins\File Explorer.lnk")));
        let expected = Some(Launch::Exe {
            path: std::path::PathBuf::from(r"C:\Apps\rustyfiles.exe"),
            args: rf_core::history::HOME_SHELL_PARSING.to_string(),
        });
        assert_eq!(effective_launch(ClickAction::Start, "microsoft.windows.explorer", lnk.clone(), true, own.clone()), expected);
        assert_eq!(effective_launch(ClickAction::Start, "other", lnk.clone(), true, own.clone()), expected);
        assert_eq!(effective_launch(ClickAction::Start, "microsoft.windows.explorer", lnk.clone(), false, own.clone()), lnk);
        assert_eq!(effective_launch(ClickAction::Raise(123), "microsoft.windows.explorer", lnk.clone(), true, own.clone()), lnk);
        let notepad = Some(Launch::Exe { path: std::path::PathBuf::from(r"C:\Windows\notepad.exe"), args: String::new() });
        assert_eq!(effective_launch(ClickAction::Start, "notepad", notepad.clone(), true, own), notepad);
    }
}
