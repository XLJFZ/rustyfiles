//! The shell host's opt-in keyboard layer, the app's side (shell plan increment B7; the rules and the design are in
//! `docs/design/shell-keys.md`, the hook and its callback are `rf_win::winkey`).
//!
//! Two settings, both OFF by default, each one switch on the dock's Settings page:
//! * `shell_win_key`: a tap of the Windows key alone toggles OUR Start panel (`dock::toggle_start`) instead of Windows' Start;
//!   with `quick_search_win_key` (HyperSearch's page, issue 5062) the tap opens HyperSearch, also with this switch off or no Dock at all;
//! * `shell_own_switcher`: Alt+Tab opens OUR switcher (`shell::switcher::open` with `hooked: true`) and the chord's effects drive it
//!   (`apply_effect`); `on_closed` tells the chord when the switcher closes by itself.
//!
//! The Dock and the primary file manager share the same service implementation. The elected host
//! also runs it for either panel shortcut alone. The UI owns permissions and the heartbeat while a
//! worker starts, checks and joins the hook. Dropping the host stops both tasks and the service.
//!
//! FAIL OPEN. The beat is what proves this thread is alive: when it stops (this thread stuck for a second) the hook passes every key
//! (`rf_win::winkey::shared`). An exclusive full-screen program in front stands the switcher down too (`dock::is_fullscreen` plus
//! exclusive Direct3D, stamped with the beat), but only while Explorer is there to answer Alt+Tab: as the shell there is no other
//! switcher (`windows_switcher_takes_full_screen`). A borderless full-screen window does not stand it down, because our switcher can
//! open over one, and choosing a window in it takes the game out of focus.
//!
//! WIN+E, WIN+D AND WIN+SHIFT+S (same switch as the Windows key, `shell_win_key`): Explorer answers these chords, and without it they are
//! dead. While the shell host runs with NO Explorer owning the shell window (`live::current()` is `Shell`), Win+E opens a rustyfiles
//! window (This PC / Home), Win+D shows the desktop (our Show Desktop, `rf_win::desktop::showdesktop`) and Win+Shift+S starts our own
//! screen snip (`crate::snip`). Win+. and Win+V fall back to the Windows input panel (issue 1097).
//! Beside Explorer the two input shortcuts have independent switches and one owner across both processes.
//!
//! LOGGING. Lines say what was DECIDED ("start: toggled", "switcher: opened"), never a key code. `RUSTYFILES_KEYS_LOG_ONLY=1` makes
//! the layer decide and log but swallow nothing, send nothing and open nothing: the first thing to try (the log says "would ...").
//!
//! The decision of what to do with a post is [`handle`], over the [`Actions`] trait; the tests drive it with a fake and with the real
//! service over a fake feed. The real [`GpuiActions`] is exercised only in a live run.

use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use futures::StreamExt as _;
use gpui::*;
use rf_win::shellhost::ShellMode;
use rf_win::shellhost::appcmd::VolumeAction;
use rf_win::shellhost::input_panel::{self, View};
use rf_win::switcher::chord::{Effect, Scope};
use rf_win::winkey::{Beat, ClipKey, Combo, Deliver, EmojiKey, HEARTBEAT_EVERY_MS, KeyService, Posted, Shared};

use super::switcher::{self, Closing, OpenRequest};
use crate::dock::parts::Part;
use crate::settings::Settings;

/// `RUSTYFILES_KEYS_LOG_ONLY=1`: decide and log, swallow nothing, send nothing, open nothing.
pub const ENV_LOG_ONLY: &str = "RUSTYFILES_KEYS_LOG_ONLY";

/// Whether the value of [`ENV_LOG_ONLY`] switches log-only mode on: exactly "1".
pub fn log_only_from(value: Option<&str>) -> bool {
    value.map(str::trim) == Some("1")
}

/// Which of the two layers the settings ask for: (Windows key, Alt+Tab).
pub fn wanted(s: &Settings) -> (bool, bool) {
    // (the dock switch and each part's own value: `dock::parts`; the Windows key opens OUR Start only while our Start is on: with it
    // off the key is Windows' own, as the Start button's click is (issue 155: the key still opened ours))
    (crate::dock::parts::runs(s, Part::WinKey) && s.dock_own_start, crate::dock::parts::runs(s, Part::Switcher))
}

/// Whether this process takes the tap of the Windows key for HyperSearch (issue 5062). With no dock in charge the file manager's
/// process takes it, as it takes Win+E, so that one process does and never both.
pub fn search_tap_wanted(role: Role, s: &Settings, dock_enabled: bool) -> bool {
    tap_opens_search(s) && (role == Role::Dock || !dock_enabled)
}

fn tap_opens_search(s: &Settings) -> bool {
    s.quick_search && s.quick_search_win_key
}

/// What a tap of the Windows key opens.
#[derive(Debug, PartialEq, Eq)]
enum Tap {
    Search,
    Start,
    Windows,
}

/// HyperSearch when the tap is set to open it (`search`), but not over a full-screen program (issue 4248). The tap went back to
/// Windows there, whose own Start then came up over the game, also for those who use ours (`own_start`) and with rustyfiles as the
/// shell (issues 7541 and 7569): it opens our Start, and the next tap closes that one again.
fn tap_target(search: bool, own_start: bool, full_screen: impl FnOnce() -> bool, start_open: impl FnOnce() -> bool) -> Tap {
    if !search || (own_start && start_open()) {
        Tap::Start
    } else if !full_screen() {
        Tap::Search
    } else if own_start {
        Tap::Start
    } else {
        Tap::Windows
    }
}

/// Whether Win+1 .. Win+0 open the dock's apps: the dock stands in for the taskbar, unless they are left to other programs.
pub fn digits_wanted(role: Role, win_key: bool, dock_enabled: bool, leave: bool) -> bool {
    role == Role::Dock && win_key && dock_enabled && !leave
}

/// Whether the replacement-shell chords are ours: the Windows-key switch is on and Explorer is absent
/// (`mode` is what the host last saw; `None` leaves them to Windows).
pub fn combos_wanted(win_key: bool, mode: Option<ShellMode>) -> bool {
    win_key && mode == Some(ShellMode::Shell)
}

/// The mode the registered hotkeys go by: with no Explorer they are ours only in a session where rustyfiles is the shell (`ours`: the
/// guard started this host as one). WHY (issue 8455): beside Explorer the mode is `Shell` too for the moment Explorer takes to start
/// again. The chords were registered in that moment, Explorer could not register its own when it came back, and they were given up a
/// moment later: Win+D, Win+Shift+S and the like then answered nowhere until Explorer was started once more with rustyfiles closed.
fn hotkeys_mode(mode: Option<ShellMode>, ours: bool) -> Option<ShellMode> {
    mode.filter(|m| ours || *m != ShellMode::Shell)
}

/// The chords of the Windows key that are also held as registered hotkeys while no Explorer is the shell, with the key of each. WHY: the
/// keyboard hook sees no key pressed over a program running as administrator, and with no Explorer nothing answers most of them there.
/// When the hook does see the chord it swallows the key, and Windows never matches the hotkey, so the two never both answer. Windows
/// 11 gave E, D, R, S and N on 2026-12-27; A, I, X and Tab were held already with no Explorer running (error 1409). Those stay as
/// they are, and are asked for all the same: another Windows may have them free. Win+. and Win+V are among them since PowerToys' "Grab
/// and Move" kept the Windows key from our hook: the emoji panel stayed shut and a "." was typed. `win_v` is off while Win+V is left to
/// other programs.
fn backup_chords(shell: bool, search: bool, control_centre: bool, notifications: bool, digits: bool, win_v: bool) -> Vec<(u32, Combo)> {
    use rf_win::winkey::machine as m;
    if !shell {
        return Vec::new();
    }
    let mut v = vec![(m::VK_E, Combo::Explorer), (m::VK_D, Combo::Desktop), (m::VK_R, Combo::Run), (m::VK_I, Combo::Settings), (m::VK_X, Combo::SystemMenu), (m::VK_TAB, Combo::TaskView), (m::VK_OEM_PERIOD, Combo::InputPanel(View::Emoji)), (m::VK_H, Combo::InputPanel(View::Dictation)), (m::VK_SPACE, Combo::NextLayout)];
    v.extend(win_v.then_some((m::VK_V, Combo::InputPanel(View::Clipboard))));
    v.extend(search.then_some((m::VK_S, Combo::Search)));
    v.extend(control_centre.then_some((m::VK_A, Combo::ControlCentre)));
    v.extend(notifications.then_some((m::VK_N, Combo::Notifications)));
    // Win+1 .. Win+9 and Win+0, the tenth (the keys '0' to '9')
    v.extend((0..10u8).filter(|_| digits).map(|n| (0x30 + (u32::from(n) + 1) % 10, Combo::App(n))));
    v
}

/// Holds exactly these chords. A press goes the same way as one from the hook.
fn hold_backup_chords(chords: &[(u32, Combo)], cx: &mut App) {
    static ROUTED: std::sync::Once = std::sync::Once::new();
    static HELD: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
    let vks: Vec<u32> = chords.iter().map(|c| c.0).collect();
    if std::mem::replace(&mut *HELD.lock().unwrap_or_else(|e| e.into_inner()), vks.clone()) == vks {
        return;
    }
    ROUTED.call_once(|| {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<u32>();
        rf_win::hotkey::set_chord_handler(move |vk| {
            let _ = tx.unbounded_send(vk);
        });
        cx.spawn(async move |cx| {
            while let Some(vk) = rx.next().await {
                let Some((_, combo)) = backup_chords(true, true, true, true, true, true).into_iter().find(|c| c.0 == vk) else { continue };
                log::info!("keys: a registered hotkey answered (the keyboard hook did not see the chord)");
                cx.update(|cx| on_posted(Posted::WinCombo(combo), cx));
            }
        })
        .detach();
    });
    // (starting the hotkey thread waits for its window, so not on the interface thread)
    cx.background_executor().spawn(async move { rf_win::hotkey::set_chords(&vks) }).detach();
}

/// Whether the registered `Win+Shift+S` backup hotkey should be held: always in Shell mode (unless left to other programs), and also
/// beside Explorer when both our desktop cover and hidden taskbar are running, since Explorer stops answering `Win+Shift+S` there
/// (issue 6350). If Explorer still owns the chord in Beside mode, Windows refuses the duplicate registration without conflict.
pub fn snip_backup_wanted(role: Role, win_key: bool, mode: Option<ShellMode>, s: &Settings) -> bool {
    if role != Role::Dock || !win_key || s.dock_leave_win_shift_s {
        return false;
    }
    match mode {
        Some(ShellMode::Shell) => true,
        Some(ShellMode::Beside) => {
            crate::dock::parts::runs(s, crate::dock::parts::Part::Desktop)
                && crate::dock::parts::runs(s, crate::dock::parts::Part::Taskbar)
        }
        None => false,
    }
}

/// Whether Win+X is ours beside Explorer: the taskbar we hide is where Explorer opens its own menu, so the chord did nothing there
/// (issue 8067). Depends on the Windows key part and hidden taskbar, not on `dock_own_start`. With no Explorer it is among the chords
/// of [`combos_wanted`].
fn system_menu_wanted(role: Role, dock_enabled: bool, mode: Option<ShellMode>, s: &Settings) -> bool {
    role == Role::Dock
        && dock_enabled
        && mode == Some(ShellMode::Beside)
        && crate::dock::parts::runs(s, Part::WinKey)
        && crate::dock::parts::runs(s, Part::Taskbar)
}

/// Whether Windows' own Alt+Tab switcher should handle the foreground window instead of ours.
/// Exclusive D3D apps stand down only beside Explorer; full-screen Store (UWP) apps in immersive
/// bands stand down in Shell mode too, because a Store app can only enter immersive full screen
/// while Explorer or ShellAppRuntime.exe is running (and both host Windows' native switcher),
/// whereas a desktop-band switcher cannot paint over or take focus from Band 8/10.
fn windows_switcher_takes_full_screen(exclusive_d3d: bool, immersive_fullscreen: bool, mode: Option<ShellMode>) -> bool {
    immersive_fullscreen || (exclusive_d3d && mode != Some(ShellMode::Shell))
}

/// Beside Explorer a history switch is enough. As the shell we still require our Start shortcut.
pub fn clip_panel_takes(view: View, switch_on: bool, win_key: bool, mode: Option<ShellMode>) -> bool {
    view == View::Clipboard && switch_on && (mode == Some(ShellMode::Beside) || combos_wanted(win_key, mode))
}

/// The two chords of the shell that a setting leaves to other programs (issue 4296; design 6.11, M33): (Win+Shift+S, Win+V). Only while the
/// shell's chords are ours (`combos`: beside Explorer both keys are Windows' anyway); Win+V stays ours while our own clipboard history
/// takes it (`history`, the switch that the leave switch is dimmed under).
pub fn keys_left(s: &Settings, combos: bool, history: bool) -> (bool, bool) {
    (combos && s.dock_leave_win_shift_s, combos && s.dock_leave_win_v && !history)
}

/// The one line the host writes when the layer is ready (or its state changed): what each key now does. Never names a key code.
pub fn ready_line(win_key: bool, own_switcher: bool, combos: bool, log_only: bool) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if win_key {
        parts.push("a tap of the Windows key opens our Start panel");
        parts.push(if combos {
            "Win+E opens a file window, Win+D shows the desktop, Win+R opens Run, Win+Shift+S starts the screen snip, and Win+. and Win+V ask for the Windows input panel"
        } else {
            "Win+E, Win+D, Win+R, Win+Shift+S, Win+. and Win+V are left to Explorer"
        });
    }
    if own_switcher {
        parts.push("Alt+Tab opens our switcher");
    }
    let tail = if log_only { " (log only: nothing is swallowed, sent or opened)" } else { "" };
    format!("keys: ready - {}{}", parts.join("; "), tail)
}

// ---------------------------------------------------------------- what a post does (pure over a trait)

/// What the host can be asked to do with a post.
pub trait Actions {
    /// Opens the Start panel, or closes it when it is open. False when it could not be opened.
    fn toggle_start(&mut self) -> bool;
    /// Asks Windows to open ITS Start (a tap of the Windows key, sent as an injected event, which the layer ignores). The way out when
    /// our panel could not open after the layer had already kept Windows' Start shut for this tap.
    fn windows_start(&mut self);
    /// Whether Windows' own Start (or its search) is the window in front.
    fn windows_start_in_front(&mut self) -> bool;
    /// Opens the switcher for the opening numbered `seq`. False when it could not be opened.
    fn open_switcher(&mut self, scope: Scope, backwards: bool, seq: u16) -> bool;
    /// Win+E: a rustyfiles file window.
    fn open_files_window(&mut self);
    /// Win+D: our Show Desktop (minimizes the windows, or brings them back).
    fn show_desktop(&mut self);
    /// Win+R: Windows' native Run dialog (issue 1075). False when it could not be opened.
    fn open_run_dialog(&mut self) -> bool;
    /// Fallback when Windows' native Run dialog cannot open without Explorer (issue 1075).
    fn open_quick_search(&mut self);
    /// Win+I: Windows Settings, which only Explorer opens for that key (issue 2279).
    fn open_windows_settings(&mut self);
    /// Win+X: the Start button's menu of system tools, which only Explorer opens for that key. False when there is no Dock to open it.
    fn open_system_menu(&mut self) -> bool;
    /// Win+Tab with no Explorer: our window switcher, open until a window is chosen (Explorer's Task View is not there). False when
    /// it could not be opened.
    fn open_task_view(&mut self) -> bool;
    /// Win+Shift+S: our screen snip.
    fn start_snip(&mut self);
    /// Win+. or Win+V: open our panel if enabled, otherwise the corresponding Windows view.
    fn show_input_panel(&mut self, view: View);
    /// A key of our clipboard panel's list (only posted while the panel is open): moves the selection, pastes, closes or deletes.
    fn clip_key(&mut self, key: ClipKey);
    fn emoji_key(&mut self, key: EmojiKey, session: u16);
    /// Win+Space: the window in front switches to the next keyboard layout.
    fn next_layout(&mut self);
    /// Win+1 .. Win+9: the dock's n-th app (0-based), as a click on its icon.
    fn dock_app(&mut self, n: u8);
    /// Win+S or Win+Q: the dock's search, as a click on it. False when it could not be opened.
    fn open_search(&mut self) -> bool;
    /// Win+A: the dock's control centre, as a click on its network or volume symbol. False when it could not be opened.
    fn toggle_control_centre(&mut self) -> bool;
    /// Win+N: the dock's notification panel, as a click on the bell. False when it could not be opened.
    fn toggle_notifications(&mut self) -> bool;
    /// Ctrl+Shift+Esc: the HyperTask add-on, or Windows' Task Manager when it cannot be had.
    fn open_task_manager(&mut self);
    /// A volume key: the volume goes a step up or down, or is muted.
    fn volume(&mut self, action: VolumeAction);
    /// An effect of the chord, for the open switcher.
    fn apply(&mut self, effect: Effect);
    /// Closes the switcher if one is open and says whether there was one.
    fn close_switcher(&mut self) -> bool;
    /// A log line (what was decided).
    fn log(&mut self, line: &str);
}

/// Does what a post asks. In log-only mode nothing is done and the line says what would have been.
pub fn handle(p: Posted, log_only: bool, shared: &Shared, a: &mut dyn Actions) {
    match p {
        Posted::StartTap => {
            if log_only {
                a.log("start: would toggle (log only)");
            } else if a.windows_start_in_front() {
                // Windows' Start can be up all the same (it opens over some games, issue 8240). The mask key kept this tap from
                // closing it, and ours opened behind it: there was no way out with the keyboard. The tap goes to Windows.
                a.windows_start();
                a.log("start: Windows' own Start was in front; the tap went to Windows, which closes it");
            } else if a.toggle_start() {
                a.log("start: toggled");
            } else {
                // the mask key already kept Windows' Start shut for this tap: without this the Windows key would do nothing at all
                a.windows_start();
                a.log("start: our panel could not be opened; Windows' Start was asked for");
            }
        }
        Posted::Chord { effect: Effect::Open { scope, backwards }, seq } => {
            if log_only {
                a.log("switcher: would open (log only)");
            } else if a.open_switcher(scope, backwards, seq) {
                a.log("switcher: opened");
            } else {
                // the swallowed chord is given up at once: Alt+Tab goes to Windows until Alt is released
                shared.give_up(seq);
                a.log("switcher: could not be opened; the chord was given up");
            }
        }
        Posted::Chord { effect, .. } => {
            // (what is said about the two effects that end a chord: the verb for log-only, the verb for done)
            let what = match effect {
                Effect::Choose => Some(("choose", "chose")),
                Effect::Cancel => Some(("cancel", "cancelled")),
                _ => None,
            };
            if log_only {
                if let Some((would, _)) = what {
                    a.log(&format!("switcher: would {would} (log only)"));
                }
                return;
            }
            a.apply(effect);
            if let Some((_, done)) = what {
                a.log(&format!("switcher: {done}"));
            }
        }
        Posted::WinCombo(Combo::Explorer) => {
            if log_only {
                a.log("win+e: would open a file window (log only)");
            } else {
                a.open_files_window();
                a.log("win+e: opened a file window");
            }
        }
        Posted::WinCombo(Combo::Desktop) => {
            if log_only {
                a.log("win+d: would show the desktop (log only)");
            } else {
                a.show_desktop();
                a.log("win+d: show desktop toggled");
            }
        }
        Posted::WinCombo(Combo::Run) => {
            if log_only {
                a.log("win+r: would open the Run dialog (log only)");
            } else if a.open_run_dialog() {
                a.log("win+r: opened the Run dialog");
            } else {
                a.open_quick_search();
                a.log("win+r: Windows' Run dialog could not be opened; quick search was opened");
            }
        }
        Posted::WinCombo(Combo::Settings) => {
            if log_only {
                a.log("win+i: would open Windows Settings (log only)");
            } else {
                a.open_windows_settings();
                a.log("win+i: opened Windows Settings");
            }
        }
        Posted::WinCombo(Combo::App(n)) => {
            if log_only {
                a.log(&format!("win+{}: would open the dock's app (log only)", n + 1));
            } else {
                a.dock_app(n);
                a.log(&format!("win+{}: the dock's app", n + 1));
            }
        }
        Posted::WinCombo(Combo::SystemMenu) => {
            if log_only {
                a.log("win+x: would open the system tools menu (log only)");
            } else if a.open_system_menu() {
                a.log("win+x: the system tools menu");
            } else {
                a.log("win+x: no Dock to open the system tools menu on");
            }
        }
        Posted::WinCombo(Combo::TaskView) => {
            if log_only {
                a.log("win+tab: would open the window switcher (log only)");
            } else if a.open_task_view() {
                a.log("win+tab: the window switcher");
            } else {
                a.log("win+tab: the window switcher could not be opened");
            }
        }
        Posted::WinCombo(Combo::Search) => {
            if log_only {
                a.log("win+s: would open the dock's search (log only)");
            } else if a.open_search() {
                a.log("win+s: the dock's search");
            } else {
                a.log("win+s: the dock's search could not be opened");
            }
        }
        Posted::WinCombo(Combo::ControlCentre) => {
            if log_only {
                a.log("win+a: would open the dock's control centre (log only)");
            } else if a.toggle_control_centre() {
                a.log("win+a: the dock's control centre");
            } else {
                a.log("win+a: the dock's control centre could not be opened");
            }
        }
        Posted::WinCombo(Combo::Notifications) => {
            if log_only {
                a.log("win+n: would open the dock's notifications (log only)");
            } else if a.toggle_notifications() {
                a.log("win+n: the dock's notifications");
            } else {
                a.log("win+n: the dock's notifications could not be opened");
            }
        }
        Posted::WinCombo(Combo::Snip) => {
            if log_only {
                a.log("win+shift+s: would start the screen snip (log only)");
            } else {
                a.start_snip();
                a.log("win+shift+s: screen snip started");
            }
        }
        Posted::WinCombo(Combo::InputPanel(view)) => {
            if log_only {
                a.log(&format!("{}: would ask for the Windows input panel (log only)", view.shortcut()));
            } else {
                a.show_input_panel(view);
            }
        }
        Posted::WinCombo(Combo::NextLayout) => {
            if log_only {
                a.log("win+space: would switch to the next keyboard layout (log only)");
            } else {
                a.next_layout();
            }
        }
        Posted::EmojiKey { key, session } => {
            if !log_only && session != 0 && session == shared.emoji_session() {
                a.emoji_key(key, session);
            }
        }
        Posted::ClipKey(key) => {
            if log_only {
                a.log("clipboard panel: would take a key (log only)");
            } else {
                a.clip_key(key);
            }
        }
        Posted::TaskManager => {
            if log_only {
                a.log("ctrl+shift+esc: would open the task manager (log only)");
            } else {
                a.open_task_manager();
                a.log("ctrl+shift+esc: the task manager");
            }
        }
        Posted::Volume(action) => {
            // (no line for each press: a held key would fill the log)
            if log_only {
                a.log("a volume key: would change the volume (log only)");
            } else {
                a.volume(action);
            }
        }
        Posted::Lost => {
            if !log_only && a.close_switcher() {
                a.log("switcher: closed (the keyboard layer lost track of the chord)");
            }
        }
    }
}

// ---------------------------------------------------------------- the real actions

/// How long after a tap of the Windows key the window in front is looked at (Windows' Start needs a moment to come up), and how often
/// in that time: with one look at the end, a Start that a second press had closed by then was missed.
const AFTER_TAP_MS: u64 = 700;
const AFTER_TAP_STEP_MS: u64 = 100;

/// Whether a window's description (`rf_win::window::describe`: handle, program, class, title) is Windows' own Start menu or its
/// search, which is what a tap of the Windows key opens when nothing holds it shut. Pure.
pub fn is_windows_start(described: &str) -> bool {
    let d = described.to_ascii_lowercase();
    d.contains("startmenuexperiencehost.exe") || d.contains("searchhost.exe")
}

struct GpuiActions<'a> {
    cx: &'a mut App,
    shared: Arc<Shared>,
}

impl Actions for GpuiActions<'_> {
    fn toggle_start(&mut self) -> bool {
        let (search, own_start) = self.cx.try_global::<Settings>().map_or((false, true), |s| (tap_opens_search(s), s.dock_enabled && s.dock_own_start));
        let done = match tap_target(search, own_start, || rf_win::dock::fullscreen::foreground_is_fullscreen(), || crate::dock::start_open(self.cx)) {
            Tap::Search => {
                self.open_quick_search();
                true
            }
            Tap::Start => crate::dock::toggle_start(self.cx),
            Tap::Windows => false,
        };
        // Windows' own Start is asked for then (see `handle`): without this line the log showed only the warning below, which blamed
        // the mask key for a Start that may have been asked for (issue 7541).
        if !done {
            log::warn!("start: our panel could not be opened (full-screen program: {})", rf_win::dock::fullscreen::foreground_is_fullscreen());
            return false;
        }
        // Whether the mask key kept Windows' own Start shut cannot be seen from the hook: only from what is in front a moment later
        // (`rf_win::winkey::mask`: "whether that holds on this Windows build is the first thing the live test looks at"). One line
        // for each tap that was taken; another window's title is written only when it is Windows' Start.
        self.cx
            .spawn(async move |cx| {
                let mut last = 0;
                for ms in (AFTER_TAP_STEP_MS..=AFTER_TAP_MS).step_by(AFTER_TAP_STEP_MS as usize) {
                    cx.background_executor().timer(std::time::Duration::from_millis(AFTER_TAP_STEP_MS)).await;
                    // (a window is described only when it is another one than at the last look: that opens its process)
                    let now = rf_win::window::foreground();
                    if std::mem::replace(&mut last, now) == now {
                        continue;
                    }
                    let front = rf_win::window::describe(now);
                    if is_windows_start(&front) {
                        log::warn!("start: Windows' own Start is in front {ms} ms after the tap ({front}): the mask key did not keep it shut");
                        return;
                    }
                }
                log::info!("start: Windows' own Start did not come to the front within {AFTER_TAP_MS} ms of the tap");
            })
            .detach();
        done
    }

    fn windows_start(&mut self) {
        // (the dock's own helper for the logo when our Start is switched off; injected, so the layer does not answer it)
        rf_win::dock::triggers::start_menu();
    }

    fn windows_start_in_front(&mut self) -> bool {
        is_windows_start(&rf_win::window::describe(rf_win::window::foreground()))
    }

    fn open_switcher(&mut self, scope: Scope, backwards: bool, seq: u16) -> bool {
        let shared = self.shared.clone();
        let req = OpenRequest {
            scope,
            backwards,
            hooked: true,
            // (however the switcher closes, the chord of this opening is over: without this it would go on swallowing Tab, the arrows,
            // Enter and Escape for a switcher that is gone)
            on_closed: Some(Rc::new(move |_how: Closing, _cx: &mut App| shared.chord_closed(seq))),
        };
        switcher::open(req, self.cx)
    }

    fn open_files_window(&mut self) {
        // in the file manager's own process: a window of its own, at the start place; in the dock: the program itself, as the dock's
        // places do (the running rustyfiles takes it, none running starts one; "This PC" is a place we show ourselves, so this never
        // goes to Explorer)
        if ROLE.get() == Some(&Role::Main) {
            // With Settings › "Open folders from other programs in a new window" off, a window that is open takes it as a tab, as it
            // does when the dock hands Win+E over: the same way in, so the setting holds whichever process caught the key (it was
            // a new window every time here).
            let prefs = self.cx.global::<crate::settings::Settings>();
            if !prefs.launch_in_new_window || (crate::workspace::can_restore_win_e_session(prefs) && !crate::workspace::has_browser_window(self.cx)) {
                crate::workspace::route_ipc_shown(crate::workspace::WIN_E_ARG.to_string(), self.cx);
                return;
            }
            // (in front: this program is not the one in front when the key comes, issue 367)
            if let Some(rf_win::switcher::activate::Outcome::Flashed) = crate::open_main_window_in_front(None, self.cx) {
                log::info!("win+e: Windows would not let the new window come to the front; its taskbar button flashes");
            }
            return;
        }
        crate::dock::actions::run_rustyfiles(vec![crate::workspace::WIN_E_ARG.to_string()]);
    }

    fn show_desktop(&mut self) {
        toggle_show_desktop();
    }

    fn open_run_dialog(&mut self) -> bool {
        rf_win::shell::open_run_dialog()
    }

    fn open_quick_search(&mut self) {
        // (in the file manager's own process it is here already)
        if ROLE.get() == Some(&Role::Main) {
            crate::quick_search::toggle(self.cx);
            return;
        }
        crate::dock::actions::run_rustyfiles(vec![crate::quick_search::LAUNCH_ARG.to_string()]);
    }

    fn open_system_menu(&mut self) -> bool {
        crate::dock::open_system_menu(self.cx)
    }

    fn open_task_view(&mut self) -> bool {
        crate::shell::switcher::open_task_view(self.cx)
    }

    fn open_windows_settings(&mut self) {
        // (as the Start menu's Settings: lets Settings come to the front, opens on a thread of its own)
        crate::dock::panel_parts::open_uri("ms-settings:");
    }

    fn start_snip(&mut self) {
        crate::snip::start(self.cx);
    }

    fn show_input_panel(&mut self, view: View) {
        let ours = match view {
            View::Emoji => emoji_enabled(self.cx),
            // voice typing is Windows' own panel: there is no panel of ours for it (issue 8314)
            View::Dictation => false,
            View::Clipboard => crate::clip_panel::status(self.cx) == crate::clip_panel::Status::Ready,
        };
        crate::emoji_panel::toggle(view, ours, self.shared.clone(), self.cx);
    }
    fn clip_key(&mut self, key: ClipKey) {
        self.emoji_key(EmojiKey::Nav(key), self.shared.emoji_session());
    }
    fn emoji_key(&mut self, key: EmojiKey, session: u16) {
        crate::emoji_panel::key(key, session, self.cx);
    }
    fn next_layout(&mut self) {
        // (a message to another program's window: off the UI thread, like the input panel)
        self.cx.background_executor().spawn(async move {
            if !input_panel::next_keyboard_layout() {
                log::info!("win+space: no window in front to switch the keyboard layout of");
            }
        }).detach();
    }

    fn dock_app(&mut self, n: u8) {
        crate::dock::open_app_number(usize::from(n), self.cx);
    }

    fn open_search(&mut self) -> bool {
        crate::dock::open_search(self.cx)
    }

    fn toggle_control_centre(&mut self) -> bool {
        crate::dock::toggle_control_centre(self.cx)
    }

    fn toggle_notifications(&mut self) -> bool {
        crate::dock::toggle_notifications(self.cx)
    }

    fn open_task_manager(&mut self) {
        // (off the interface thread: the call is made on the shell thread inside; HyperTask first, Windows' Task Manager if it fails)
        crate::dock::actions::open_task_manager_using(None, true);
    }

    fn volume(&mut self, action: VolumeAction) {
        rf_win::shellhost::appcmd::volume_key(action);
    }

    fn apply(&mut self, effect: Effect) {
        switcher::apply_effect(effect, self.cx);
    }

    fn close_switcher(&mut self) -> bool {
        if !switcher::is_open(self.cx) {
            return false;
        }
        switcher::close(Closing::Cancelled, self.cx);
        true
    }

    fn log(&mut self, line: &str) {
        log::info!("{line}");
    }
}

// ---------------------------------------------------------------- the host

/// Our Show Desktop. The driver remembers which windows it minimized, so it lives as long as the process; the work is done on a thread
/// of its own (it enumerates every window and asks each to minimize or restore, without waiting).
pub(crate) fn toggle_show_desktop() {
    use rf_win::desktop::showdesktop::{Driver, SystemOps};
    static QUEUE: OnceLock<Option<std::sync::mpsc::Sender<()>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new().name("rf-show-desktop".into()).spawn(move || {
            let mut driver = Driver::new(SystemOps);
            while rx.recv().is_ok() {
                toggle_show_desktop_once(&mut driver);
            }
        });
        match spawned {
            Ok(_) => Some(tx),
            Err(e) => {
                log::warn!("win+d: the worker did not start: {e}");
                None
            }
        }
    });
    if queue.as_ref().is_some_and(|tx| tx.send(()).is_err()) {
        log::warn!("win+d: the worker stopped before handling the request");
    }
}

fn toggle_show_desktop_once(driver: &mut rf_win::desktop::showdesktop::Driver<rf_win::desktop::showdesktop::SystemOps>) {
    use rf_core::desktop::cover::showdesktop::Action;
    // Keep toggles on one worker: Explorer's operation and ours both invert desktop state, so overlapping requests can undo each
    // other out of order (issue 1811).
    // Over Explorer's own desktop (no cover of ours): the toggle is decided from what is on the screen, in the driver, but
    // carried out by Explorer's Minimize All and its undo. Explorer's own ToggleDesktop decides from its remembered state,
    // which goes stale when windows are minimized or restored by other means, and then the first click brought every window
    // back instead of showing the desktop (a user report, 2026-12-18). Minimize All is not a toggle, and the undo is asked
    // for only when our own last click did the minimizing and nothing changed since. A program with no minimize box stays up
    // through Minimize All, where ToggleDesktop put the desktop above it (issue 1811), so a minimize with such a window up
    // is carried out by the driver itself; over a batch that is already down it does not block the restore click.
    let driver_busy = driver.showing() && !driver.explorer_batch();
    if !driver_busy && !rf_win::desktop::cover::has_covers() && rf_win::desktop::showdesktop::explorer_running() {
        let (action, by_explorer) = driver.decide_toggle_show_desktop();
        // (the flag is only peeked here: taking it on the minimize click would clear it before the restore click could ask
        // Explorer for the undo; it is cleared once the batch is restored or carried out by us instead)
        let asked = match &action {
            Action::Minimize { windows, .. } if !windows.is_empty() && by_explorer => Some(rf_win::desktop::showdesktop::explorer_minimize_all()),
            Action::Minimize { windows, .. } if !windows.is_empty() => None,
            Action::Restore { windows, .. } if !windows.is_empty() && driver.explorer_batch() => Some(rf_win::desktop::showdesktop::explorer_undo_minimize_all()),
            Action::Restore { windows, .. } if !windows.is_empty() => None,
            _ => return,
        };
        match asked {
            Some(Ok(())) => {
                if let Action::Minimize { windows, .. } = &action {
                    driver.settled_after_explorer(windows);
                }
                if matches!(action, Action::Restore { .. }) {
                    driver.clear_explorer_batch();
                }
            }
            Some(Err(e)) => {
                log::info!("show desktop: Explorer's did not answer ({e}), ours instead");
                driver.clear_explorer_batch();
                driver.apply(action);
            }
            None => driver.apply(action),
        }
        return;
    }
    driver.toggle_show_desktop();
}

struct KeysHost {
    shared: Option<Arc<Shared>>,
    installed: bool,
    log_only: bool,
    /// The last "ready" line written, so that the same state is not written again at every reload of the settings.
    last_ready: String,
    // (kept alive: dropping a task stops it)
    _beat: Task<()>,
    _posts: Task<()>,
}

impl Global for KeysHost {}

/// The primary file manager can host the input panel when there is no Dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Dock,
    Main,
}

static ROLE: std::sync::OnceLock<Role> = std::sync::OnceLock::new();

/// Whether this process takes Win+E alone: rustyfiles is the default file manager, and (in the file manager's process) no dock runs.
///
/// WHY (issue 44): Windows 11 26H2 and 25H2 are given a new Win+E path that starts File Explorer directly,
/// without the registry key the default-file-manager setting writes (Directory Opus has the same trouble; their forum names a feature
/// flag, 63202390). Catching the chord with the keyboard layer is what still works, as long as a rustyfiles process runs.
pub fn win_e_wanted(role: Role, default_fm: bool, dock_enabled: bool) -> bool {
    default_fm && (role == Role::Dock || !dock_enabled)
}

/// Whether this process takes Ctrl+Shift+Esc for HyperTask: the setting is on, the add-on is installed, and (in the file manager's
/// process) no dock runs, so that one process takes it and never both. Needs no Windows key or Alt+Tab switch.
pub fn task_manager_wanted(role: Role, setting: bool, installed: bool, dock_enabled: bool) -> bool {
    setting && installed && (role == Role::Dock || !dock_enabled)
}

/// Whether the Dock takes the volume keys so that Windows' volume pop-up stays away (`dock_hide_volume_popup`): only beside Explorer, which
/// is whose pop-up it is. As the shell the keys come through the shell hook (`rf_win::shellhost::appcmd`).
pub fn volume_keys_wanted(role: Role, setting: bool, dock_enabled: bool, mode: Option<ShellMode>) -> bool {
    setting && role == Role::Dock && dock_enabled && mode == Some(ShellMode::Beside)
}

static VOLUME_KEYS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the volume keys are ours at the moment: then nobody else shows the level (HyperIsland asks).
pub fn volume_keys_ours() -> bool {
    VOLUME_KEYS.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Probes {
    default_fm: bool,
    hypertask: bool,
    dock_answers: bool,
    mode: Option<ShellMode>,
}
impl Global for Probes {}

struct PanelOwner { _claim: rf_win::single_instance::InstanceGuard }
impl Global for PanelOwner {}

/// The dock setting as the file manager's process acts on it: on only while a dock answers too.
fn dock_in_charge(role: Role, dock_enabled: bool, dock_answers: bool) -> bool {
    dock_enabled && (role == Role::Dock || dock_answers)
}

/// Whether the background watcher should check disk for the HyperTask add-on: only while its shortcut setting is on.
fn should_probe_hypertask(hypertask_key: bool) -> bool {
    hypertask_key
}

/// Whether the primary file manager needs to ping the Dock's named pipe: only when the Dock is enabled and at least one
/// shortcut or input panel could fall back to Main if the Dock stopped answering.
fn should_probe_dock(
    role: Role,
    dock_enabled: bool,
    default_fm: bool,
    hypertask_ready: bool,
    emoji_panel: bool,
    shell_clip_panel: bool,
) -> bool {
    role == Role::Main && dock_enabled && (default_fm || hypertask_ready || emoji_panel || shell_clip_panel)
}

/// Whether the primary file manager needs to inspect the shell window owner: only when an input panel shortcut is enabled and
/// the Dock is not already in charge of hosting it.
fn should_probe_mode(role: Role, dock_in_charge: bool, emoji_panel: bool, shell_clip_panel: bool) -> bool {
    role == Role::Main && !dock_in_charge && (emoji_panel || shell_clip_panel)
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct ProbeFlags {
    dock_enabled: bool,
    hypertask_key: bool,
    emoji_panel: bool,
    shell_clip_panel: bool,
}

impl ProbeFlags {
    fn from_settings(s: &Settings) -> Self {
        Self {
            dock_enabled: crate::dock::parts::host_wanted(s),
            hypertask_key: s.hypertask_key,
            emoji_panel: s.emoji_panel,
            shell_clip_panel: s.shell_clip_panel,
        }
    }
}

pub fn on_settings(cx: &mut App) {
    apply(cx, Role::Dock);
    wake_watch_if_needed(cx);
}

struct Watch {
    _poll: Task<()>,
    _settings: Option<Subscription>,
    wake: futures::channel::mpsc::UnboundedSender<()>,
    last_flags: ProbeFlags,
}
impl Global for Watch {}

fn wake_watch_if_needed(cx: &mut App) {
    let Some(flags) = cx.try_global::<Settings>().map(ProbeFlags::from_settings) else { return };
    if cx.has_global::<Watch>() {
        let w = cx.global_mut::<Watch>();
        if w.last_flags != flags {
            w.last_flags = flags;
            let _ = w.wake.unbounded_send(());
        }
    }
}

pub fn watch_main(cx: &mut App) {
    watch(cx, Role::Main);
    cx.on_app_quit(|cx| {
        stop(cx);
        std::future::ready(())
    }).detach();
}

pub fn watch(cx: &mut App, role: Role) {
    let (wake, mut wakes) = futures::channel::mpsc::unbounded::<()>();
    let last_flags = cx.try_global::<Settings>().map(ProbeFlags::from_settings).unwrap_or_default();
    // The Dock already applies each settings reload. Only the promoted primary
    // needs an observer to release a local switch without waiting for the pipe.
    let settings = (role == Role::Main).then(|| {
        cx.observe_global::<Settings>(|cx| {
            apply(cx, Role::Main);
            wake_watch_if_needed(cx);
        })
    });
    let poll = cx.spawn(async move |cx| {
        loop {
            let flags = cx.update(|cx| cx.try_global::<Settings>().map(ProbeFlags::from_settings).unwrap_or_default());
            let now = cx.background_executor().spawn(async move {
                let default_fm = rf_win::default_fm::is_enabled(rf_win::default_fm::CLASSES);
                // (Win+E's twin on the taskbar, which an Explorer that was started again takes back: issue 7365. Not from a test copy)
                if default_fm && std::env::var_os("RUSTYFILES_CONFIG_DIR").is_none() && rf_win::default_fm::take_taskbar_icon() {
                    log::info!("default file manager: the File Explorer icon on Windows' taskbar opens rustyfiles");
                }
                let hypertask = should_probe_hypertask(flags.hypertask_key) && crate::addons::program("hypertask").is_some();
                let dock_answers = !should_probe_dock(
                    role,
                    flags.dock_enabled,
                    default_fm,
                    hypertask,
                    flags.emoji_panel,
                    flags.shell_clip_panel,
                ) || crate::dock::control::is_running();
                let mode = should_probe_mode(
                    role,
                    dock_in_charge(role, flags.dock_enabled, dock_answers),
                    flags.emoji_panel,
                    flags.shell_clip_panel,
                )
                .then(rf_win::shellhost::mode::detect);
                Probes { default_fm, hypertask, dock_answers, mode }
            }).await;
            cx.update(|cx| {
                let changed = cx.try_global::<Probes>() != Some(&now);
                cx.set_global(now);
                // A previous owner can still be disarming when we first see a handover.
                if changed || (!cx.has_global::<PanelOwner>() && cx.try_global::<Settings>().is_some_and(|s| s.emoji_panel || s.shell_clip_panel)) {
                    apply(cx, role);
                }
            });
            let timer = std::pin::pin!(cx.background_executor().timer(Duration::from_secs(4)));
            match futures::future::select(timer, wakes.next()).await {
                futures::future::Either::Left(_) => {}
                futures::future::Either::Right((None, _)) => break,
                futures::future::Either::Right((Some(()), _)) => {
                    while wakes.try_recv().is_ok() {}
                }
            }
        }
    });
    cx.set_global(Watch { _poll: poll, _settings: settings, wake, last_flags });
}

fn eligible(role: Role, dock: bool, mode: Option<ShellMode>) -> bool {
    match role {
        Role::Dock => mode.is_some(),
        Role::Main => !dock && mode == Some(ShellMode::Beside),
    }
}

fn panel_live(cx: &App) -> bool {
    cx.has_global::<PanelOwner>() && cx.try_global::<KeysHost>().is_some_and(|h|
        h.installed && !h.log_only && h.shared.as_ref().is_some_and(|s| s.delivery_available()))
}

pub(crate) fn emoji_enabled(cx: &App) -> bool {
    panel_live(cx) && cx.global::<Settings>().emoji_panel
}

pub(crate) fn history_enabled(cx: &App) -> bool {
    if !panel_live(cx) { return false; }
    let s = cx.global::<Settings>();
    let mode = if ROLE.get() == Some(&Role::Dock) { super::live::current() } else { Some(ShellMode::Beside) };
    clip_panel_takes(View::Clipboard, s.shell_clip_panel, wanted(s).0, mode)
}

pub(crate) fn history_changed(cx: &App) {
    if let Some(shared) = cx.try_global::<KeysHost>().and_then(|h| h.shared.as_ref()) {
        shared.set_history(crate::clip_panel::status(cx) == crate::clip_panel::Status::Ready);
    }
}

fn release_panel(cx: &mut App) {
    if !cx.has_global::<PanelOwner>() { return; }
    if let Some(shared) = cx.try_global::<KeysHost>().and_then(|h| h.shared.as_ref()) {
        shared.set_emoji(false);
        shared.set_history(false);
    }
    crate::emoji_panel::cancel(cx);
    let claim = cx.remove_global::<PanelOwner>();
    crate::clip_panel::sync(cx);
    drop(claim);
}

fn apply(cx: &mut App, role: Role) {
    let _ = ROLE.set(role);
    let Some(s) = cx.try_global::<Settings>() else { return };
    let probes = cx.try_global::<Probes>().copied().unwrap_or_default();
    let (win, alt) = if role == Role::Dock { wanted(s) } else { (false, false) };
    let mode = if role == Role::Dock { super::live::current() } else { probes.mode };
    let dock_enabled = dock_in_charge(role, crate::dock::parts::host_wanted(s), probes.dock_answers);
    let win_e = win_e_wanted(role, probes.default_fm, dock_enabled);
    let system_menu = system_menu_wanted(role, dock_enabled, mode, s);
    let task_manager = task_manager_wanted(role, s.hypertask_key, probes.hypertask, dock_enabled);
    let search_tap = search_tap_wanted(role, s, dock_enabled);
    // (desktop only: there is no Dock to show the volume, so Windows' pop-up stays)
    let volume = volume_keys_wanted(role, s.dock_hide_volume_popup && !s.desktop_only, dock_enabled, mode);
    let combos = role == Role::Dock && combos_wanted(win, mode);
    let emoji = s.emoji_panel;
    let history = clip_panel_takes(View::Clipboard, s.shell_clip_panel, win, mode);
    if !eligible(role, dock_enabled, mode) || !(emoji || history) {
        release_panel(cx);
    } else if !cx.has_global::<PanelOwner>() && let Some(claim) = input_panel::try_claim() {
        cx.set_global(PanelOwner { _claim: claim });
    }
    let owner = cx.has_global::<PanelOwner>();
    if !win && !alt && !win_e && !system_menu && !task_manager && !search_tap && !volume && !owner {
        stop_because(cx, "no shortcuts wanted");
        if role == Role::Dock { note_hook(win, alt, true); }
        return;
    }
    if !cx.has_global::<KeysHost>() {
        start(cx, role);
    }
    let (emoji, history) = (owner && emoji, owner && history);
    let win_search = cx.try_global::<Settings>().is_some_and(|s| s.dock_win_search);
    let (snip_left, win_v_left) = cx.try_global::<Settings>().map_or((false, false), |s| keys_left(s, combos, history));
    // (the same chord as a registered hotkey: the hook does not see keys pressed over a program running as administrator, and beside
    // Explorer with desktop cover and hidden taskbar Explorer leaves Win+Shift+S unregistered, issue 6350; not while left to other
    // programs, design 6.11)
    let hotkeys = hotkeys_mode(mode, super::started_as_shell());
    let snip_backup = cx.try_global::<Settings>().is_some_and(|s| snip_backup_wanted(role, win, hotkeys, s));
    crate::snip::set_backup_hotkey(snip_backup, cx);
    // (Alt+` left to the program in front: issue 4712)
    let grave_left = cx.try_global::<Settings>().is_some_and(|s| s.dock_switcher_leave_grave);
    let (own_cc, own_notes) = cx.try_global::<Settings>().map_or((false, false), |s| (s.dock_own_control_centre, s.dock_own_notifications));
    // (a window manager's workspaces on Win+1 .. Win+0: discussion 1622)
    let leave_digits = cx.try_global::<Settings>().is_some_and(|s| s.dock_leave_digits);
    let answers = cx.global::<KeysHost>().shared.is_some() && !cx.global::<KeysHost>().log_only;
    let dock_shell = combos_wanted(win, hotkeys) && role == Role::Dock && dock_enabled && answers;
    hold_backup_chords(&backup_chords(dock_shell, win_search, own_cc, own_notes, digits_wanted(role, win, dock_enabled, leave_digits), !win_v_left), cx);
    let host = cx.global_mut::<KeysHost>();
    let Some(shared) = &host.shared else { return };
    shared.set_combos(combos);
    shared.set_win_e(win_e && host.installed);
    shared.set_emoji(emoji && host.installed);
    if !history || !host.installed { shared.set_history(false); }
    shared.set_task_manager(task_manager && host.installed);
    shared.set_volume(volume && host.installed);
    VOLUME_KEYS.store(volume && host.installed && !host.log_only, std::sync::atomic::Ordering::Relaxed);
    shared.set_grave_left(grave_left);
    shared.set_chords_left(snip_left, win_v_left);
    let dock_keys = role == Role::Dock && win && dock_enabled;
    shared.set_digits(digits_wanted(role, win, dock_enabled, leave_digits));
    shared.set_search(dock_keys && win_search);
    shared.set_system_menu(system_menu && host.installed);
    shared.set_panels(dock_keys && own_cc, dock_keys && own_notes);
    // (the chords above each have a switch of their own: only the tap comes with `search_tap`)
    shared.set_wanted((win || search_tap) && host.installed, alt && host.installed);
    if host.installed {
        // the one line that says the layer is ready and what it does now (again when that changes, e.g. Explorer came back)
        let mut line = ready_line(win, alt, combos, host.log_only);
        if win_e && !combos {
            // (with Win+E taken for the default file manager, only the other three chords are left to Explorer)
            line = line.replace("Win+E, Win+D", "Win+D");
            line = if win || alt { format!("{line}; Win+E opens rustyfiles (the default file manager)") } else { "keys: ready - Win+E opens rustyfiles (the default file manager)".to_string() };
        }
        if system_menu {
            let what = "Win+X opens the dock's system tools menu";
            line = if win || alt || win_e { format!("{line}; {what}") } else { format!("keys: ready - {what}") };
        }
        if task_manager {
            // (Ctrl+Shift+Esc needs no other switch: the line says it, whatever else is on)
            line = if win || alt || win_e || system_menu { format!("{line}; Ctrl+Shift+Esc opens HyperTask") } else { "keys: ready - Ctrl+Shift+Esc opens HyperTask".to_string() };
        }
        if emoji || history {
            let routes = match (emoji, history) {
                (true, true) => "Win+. and Win+V open our input panel when ready",
                (false, true) => "Win+. asks Windows and Win+V opens our clipboard history when ready",
                _ => "Win+. opens our emoji panel and Win+V asks Windows",
            };
            if combos {
                line = line.replace("Win+. and Win+V ask for the Windows input panel", routes);
            } else {
                line = line.replace(", Win+Shift+S, Win+. and Win+V are left to Explorer", " and Win+Shift+S are left to Explorer");
                if win || alt || win_e || system_menu || task_manager { line.push_str("; "); }
                line.push_str(routes);
            }
        }
        if search_tap {
            line = if win {
                line.replace("a tap of the Windows key opens our Start panel", "a tap of the Windows key opens HyperSearch")
            } else if alt || win_e || system_menu || task_manager || emoji || history {
                format!("{line}; a tap of the Windows key opens HyperSearch")
            } else {
                "keys: ready - a tap of the Windows key opens HyperSearch".to_string()
            };
        }
        if combos {
            // (issue 4296)
            if snip_left { line.push_str("; Win+Shift+S is left to other programs"); }
            if win_v_left && !history { line.push_str("; Win+V is left to other programs"); }
        }
        if volume {
            let what = "the volume keys are ours, without Windows' pop-up";
            line = if win || alt || win_e || system_menu || task_manager || emoji || history || search_tap { format!("{line}; {what}") } else { format!("keys: ready - {what}") };
        }
        if line != host.last_ready {
            log::info!("{line}");
            host.last_ready = line;
        }
        if role == Role::Dock {
            note_hook(win || system_menu, alt, true);
        }
    } else if role == Role::Dock {
        note_hook(win || system_menu, alt, false);
    }
    crate::emoji_panel::settings_changed(cx);
    crate::clip_panel::sync(cx);
    history_changed(cx);
}

/// Tells the Dock page whether the hook of the parts that want it could be had (one hook serves both).
fn note_hook(win: bool, alt: bool, ok: bool) {
    use crate::dock::parts::Why;
    for (part, wanted) in [(Part::WinKey, win), (Part::Switcher, alt)] {
        crate::dock::parts_status::note(part, (wanted && !ok).then_some(Why::HookRefused));
    }
}

/// The shell window came or went (`live::on_shell_changed`): Win+E and Win+D follow who owns it.
pub fn shell_changed(cx: &mut App) {
    if ROLE.get() == Some(&Role::Dock) {
        on_settings(cx);
    }
}

/// Removes the hook and everything that served it, because the host ends. Safe to call at any time.
pub fn stop(cx: &mut App) {
    // A pending probe must not retake the claim during Dock shutdown.
    if cx.has_global::<Watch>() { cx.remove_global::<Watch>(); }
    release_panel(cx);
    stop_because(cx, "the host is ending");
}

/// Disarm before dropping the tasks. The service can still be joining its threads.
fn stop_because(cx: &mut App, why: &str) {
    if !cx.has_global::<KeysHost>() {
        return;
    }
    crate::emoji_panel::cancel(cx);
    let host = cx.remove_global::<KeysHost>();
    if let Some(shared) = &host.shared {
        shared.set_wanted(false, false);
        shared.set_win_e(false);
        shared.set_system_menu(false);
        shared.set_task_manager(false);
        shared.set_volume(false);
    }
    VOLUME_KEYS.store(false, std::sync::atomic::Ordering::Relaxed);
    drop(host);
    log::info!("keys: stopping the layer ({why})");
    crate::snip::set_backup_hotkey(false, cx);
    hold_backup_chords(&[], cx);
    // (the panel's keys went with the layer: the panel goes too, and the history stops listening, since nothing can open it now)
    crate::clip_panel::sync(cx);
}

fn start(cx: &mut App, role: Role) {
    let log_only = log_only_from(std::env::var(ENV_LOG_ONLY).ok().as_deref());
    if log_only {
        log::info!("keys: log-only mode ({ENV_LOG_ONLY}): decisions are logged, no key is swallowed or sent, nothing is opened");
    }
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<Posted>();
    let deliver: Deliver = Arc::new(move |p| {
        let _ = tx.unbounded_send(p);
    });
    let posts = cx.spawn(async move |cx| {
        while let Some(p) = rx.next().await {
            cx.update(|cx| on_posted(p, cx));
        }
    });
    // Starting, reinstalling and joining the hook can wait on Windows. Only the UI
    // stamps the heartbeat. The worker gets one request per reply and exits when
    // the host drops its task, even if the first install is still in progress.
    let (tick, mut ticks) = futures::channel::mpsc::unbounded::<()>();
    let (report, mut reports) = futures::channel::mpsc::unbounded::<(Arc<Shared>, bool, bool, bool, Beat)>();
    cx.background_executor().spawn(async move {
        let mut service = KeyService::system(deliver, log_only);
        if let Err(e) = service.start_disarmed() {
            log::warn!("keys: the keyboard layer could not start: {e:#}");
        }
        let Some(shared) = service.shared() else { return };
        let mut result = Beat::Idle;
        loop {
            shared.set_remote(rf_win::winkey::remote::foreground_is_remote_client());
            let exclusive_d3d = rf_win::dock::fullscreen::exclusive_d3d();
            let immersive_fullscreen = rf_win::dock::fullscreen::foreground_is_immersive_fullscreen();
            let live = service.installed() && shared.delivery_available();
            if report.unbounded_send((shared.clone(), live, exclusive_d3d, immersive_fullscreen, result)).is_err() || ticks.next().await.is_none() {
                break;
            }
            result = service.check_hook();
        }
    }).detach();
    let beat = cx.spawn(async move |cx| {
        while let Some((shared, live, exclusive_d3d, immersive_fullscreen, result)) = reports.next().await {
            cx.update(|cx| {
                shared.beat(windows_switcher_takes_full_screen(exclusive_d3d, immersive_fullscreen, super::live::current()));
                let host = cx.global_mut::<KeysHost>();
                let changed = host.shared.is_none() || host.installed != live;
                host.shared = Some(shared);
                host.installed = live;
                if changed || matches!(result, Beat::Reinstalled(_)) {
                    apply(cx, role);
                }
            });
            cx.background_executor().timer(Duration::from_millis(HEARTBEAT_EVERY_MS)).await;
            if tick.unbounded_send(()).is_err() { break; }
        }
    });
    cx.set_global(KeysHost { shared: None, installed: false, log_only, last_ready: String::new(), _beat: beat, _posts: posts });
}

fn on_posted(p: Posted, cx: &mut App) {
    let Some((log_only, shared)) = cx.try_global::<KeysHost>().and_then(|h| h.shared.clone().map(|s| (h.log_only, s))) else { return };
    if p == Posted::Lost && !log_only {
        crate::emoji_panel::cancel(cx);
    }
    let mut actions = GpuiActions { cx, shared: shared.clone() };
    handle(p, log_only, &shared, &mut actions);
}

#[cfg(test)]
mod win_e_tests {
    use super::{Role, Settings, search_tap_wanted, win_e_wanted};

    /// Issue 5062: HyperSearch on the Windows key, in one process and never both.
    #[test]
    fn hypersearch_takes_the_tap_only_when_asked_and_in_one_process() {
        let off = Settings { quick_search: true, ..Default::default() };
        assert!(!search_tap_wanted(Role::Main, &off, false) && !search_tap_wanted(Role::Dock, &off, true), "off by default");
        let on = Settings { quick_search_win_key: true, ..off };
        assert!(search_tap_wanted(Role::Main, &on, false), "no Dock: the file manager's process");
        assert!(search_tap_wanted(Role::Dock, &on, true) && !search_tap_wanted(Role::Main, &on, true), "with the Dock: the Dock's");
        assert!(!search_tap_wanted(Role::Main, &Settings { quick_search: false, ..on }, false), "HyperSearch itself is off");
    }

    #[test]
    fn win_e_is_taken_by_one_process_only_and_only_for_the_default_file_manager() {
        assert!(!win_e_wanted(Role::Dock, false, true) && !win_e_wanted(Role::Main, false, false), "not the default file manager: never");
        assert!(win_e_wanted(Role::Dock, true, true), "the dock runs: the dock takes it");
        assert!(!win_e_wanted(Role::Main, true, true), "... and the file manager leaves it to the dock");
        assert!(win_e_wanted(Role::Main, true, false), "no dock: the file manager takes it");
        // the Dock switched on but its process gone: the file manager acts as if there were none
        assert!(!super::dock_in_charge(Role::Main, true, false) && super::dock_in_charge(Role::Main, true, true));
        assert!(super::dock_in_charge(Role::Dock, true, false), "the dock itself never waits for itself");
        assert!(!super::dock_in_charge(Role::Main, false, true));
    }

    #[test]
    fn idle_probes_are_gated_to_features_that_need_them() {
        use super::{should_probe_dock, should_probe_hypertask, should_probe_mode};

        // HyperTask disk probe only runs while its shortcut setting is on.
        assert!(!should_probe_hypertask(false));
        assert!(should_probe_hypertask(true));

        // Dock pipe ping never runs in the Dock itself or when the Dock is disabled.
        assert!(!should_probe_dock(Role::Dock, true, true, true, true, true));
        assert!(!should_probe_dock(Role::Main, false, true, true, true, true));

        // In Main with Dock enabled, ping only if at least one feature could fall back to Main.
        assert!(!should_probe_dock(Role::Main, true, false, false, false, false), "all fallback features off: skip pipe ping");
        assert!(should_probe_dock(Role::Main, true, true, false, false, false), "default_fm needs Win+E failover");
        assert!(should_probe_dock(Role::Main, true, false, true, false, false), "installed HyperTask needs Ctrl+Shift+Esc failover");
        assert!(should_probe_dock(Role::Main, true, false, false, true, false), "emoji_panel needs Win+. failover");
        assert!(should_probe_dock(Role::Main, true, false, false, false, true), "shell_clip_panel needs Win+V failover");

        // Shell mode probe in Main only runs when an input panel is enabled and the Dock is not in charge.
        assert!(!should_probe_mode(Role::Dock, false, true, true));
        assert!(!should_probe_mode(Role::Main, false, false, false));
        assert!(!should_probe_mode(Role::Main, true, true, true), "dock in charge: Main is not eligible for the panel");
        assert!(should_probe_mode(Role::Main, false, true, false));
        assert!(should_probe_mode(Role::Main, false, false, true));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_dock_takes_win_and_a_digit_unless_they_are_left_to_others() {
        use super::{Role, digits_wanted};
        assert!(digits_wanted(Role::Dock, true, true, false));
        assert!(!digits_wanted(Role::Dock, true, true, true), "left to other programs");
        assert!(!digits_wanted(Role::Dock, false, true, false));
        assert!(!digits_wanted(Role::Dock, true, false, false));
    }

    // (explicit names: `super::*` would bring in the toolkit's own `test` attribute, which replaces the standard one)
    use super::{Actions, Settings, clip_panel_takes, combos_wanted, handle, is_windows_start, keys_left, log_only_from, ready_line, snip_backup_wanted, wanted, windows_switcher_takes_full_screen};
    use rf_win::shellhost::ShellMode;
    use rf_win::shellhost::appcmd::VolumeAction;
    use rf_win::shellhost::input_panel::View;
    use rf_win::switcher::chord::{Effect, Scope};
    use rf_win::winkey::fakes::FakeCanary;
    use rf_win::winkey::{ClipKey, Combo, Deliver, EmojiKey, KeyService, Posted, Shared};
    use std::sync::Arc;
    use std::time::Duration;
    use rf_win::switcher::chord::Dir;
    use rf_win::switcher::hook::{FakeFeed, LLKHF_ALTDOWN, VK_LMENU, VK_TAB};
    use rf_win::winkey::fakes::{FakeMask, FakeProbe};
    use rf_win::winkey::{Clock, KeyProbe};

    #[derive(Default)]
    struct Fake {
        started: u32,
        windows_started: u32,
        /// Whether our Start panel can open.
        start_works: bool,
        /// Whether Windows' own Start is in front.
        windows_start_up: bool,
        opened: Vec<(Scope, bool, u16)>,
        applied: Vec<Effect>,
        closed: u32,
        lines: Vec<String>,
        can_open: bool,
        switcher_up: bool,
        files: u32,
        desktops: u32,
        runs: u32,
        settings: u32,
        run_works: bool,
        quick_searches: u32,
        task_views: u32,
        snips: u32,
        input_panels: Vec<View>,
        clip_keys: Vec<ClipKey>,
        task_managers: u32,
        volumes: Vec<VolumeAction>,
        layouts: u32,
        apps: Vec<u8>,
        searches: u32,
    }

    impl Actions for Fake {
        fn toggle_start(&mut self) -> bool {
            self.started += 1;
            self.start_works
        }
        fn windows_start(&mut self) {
            self.windows_started += 1;
        }
        fn windows_start_in_front(&mut self) -> bool {
            self.windows_start_up
        }
        fn open_switcher(&mut self, scope: Scope, backwards: bool, seq: u16) -> bool {
            self.opened.push((scope, backwards, seq));
            self.switcher_up = self.can_open;
            self.can_open
        }
        fn open_files_window(&mut self) {
            self.files += 1;
        }
        fn show_desktop(&mut self) {
            self.desktops += 1;
        }
        fn open_run_dialog(&mut self) -> bool {
            self.runs += 1;
            self.run_works
        }
        fn open_quick_search(&mut self) {
            self.quick_searches += 1;
        }
        fn open_system_menu(&mut self) -> bool {
            true
        }
        fn open_task_view(&mut self) -> bool {
            self.task_views += 1;
            true
        }

        fn open_windows_settings(&mut self) {
            self.settings += 1;
        }
        fn dock_app(&mut self, n: u8) {
            self.apps.push(n);
        }
        fn start_snip(&mut self) {
            self.snips += 1;
        }
        fn emoji_key(&mut self, key: EmojiKey, _: u16) {
            if let EmojiKey::Nav(key) = key { self.clip_key(key); }
        }
        fn show_input_panel(&mut self, view: View) {
            self.input_panels.push(view);
        }
        fn clip_key(&mut self, key: ClipKey) {
            self.clip_keys.push(key);
        }
        fn next_layout(&mut self) {
            self.layouts += 1;
        }
        fn open_search(&mut self) -> bool {
            self.searches += 1;
            true
        }
        fn toggle_control_centre(&mut self) -> bool {
            true
        }
        fn toggle_notifications(&mut self) -> bool {
            true
        }
        fn open_task_manager(&mut self) {
            self.task_managers += 1;
        }
        fn volume(&mut self, action: VolumeAction) {
            self.volumes.push(action);
        }
        fn apply(&mut self, effect: Effect) {
            self.applied.push(effect);
        }
        fn close_switcher(&mut self) -> bool {
            self.closed += 1;
            std::mem::take(&mut self.switcher_up)
        }
        fn log(&mut self, line: &str) {
            self.lines.push(line.to_string());
        }
    }

    fn shared() -> Shared {
        Shared::new(Arc::new(Clock::manual()), false)
    }

    #[test]
    fn one_host_applies_for_the_panel_across_dock_and_explorer_changes() {
        use super::{Role, eligible, dock_in_charge};
        use rf_win::shellhost::ShellMode::{Beside, Shell};
        let main = |enabled, answers, mode| eligible(Role::Main, dock_in_charge(Role::Main, enabled, answers), mode);
        assert!(main(false, false, Some(Beside)));
        assert!(main(true, false, Some(Beside)));
        assert!(!main(true, true, Some(Beside)));
        assert!(!main(false, false, Some(Shell)));
        assert!(!main(false, false, None));
        assert!(eligible(Role::Dock, true, Some(Shell)));
        assert!(eligible(Role::Dock, true, Some(Beside)));
        assert!(!eligible(Role::Dock, true, None));
    }

    #[test]
    fn history_beside_explorer_needs_no_start_switch() {
        use rf_win::shellhost::ShellMode;
        // on, shell mode, Windows key switch on: ours, for the clipboard view only
        assert!(clip_panel_takes(View::Clipboard, true, true, Some(ShellMode::Shell)));
        assert!(!clip_panel_takes(View::Emoji, true, true, Some(ShellMode::Shell)), "Win+. stays Windows'");
        // As the shell we keep the existing Windows key gate.
        assert!(!clip_panel_takes(View::Clipboard, false, true, Some(ShellMode::Shell)));
        assert!(!clip_panel_takes(View::Clipboard, true, false, Some(ShellMode::Shell)));
        assert!(!clip_panel_takes(View::Clipboard, true, true, None));
        for win in [false, true] {
            assert!(clip_panel_takes(View::Clipboard, true, win, Some(ShellMode::Beside)));
            assert!(!clip_panel_takes(View::Clipboard, false, win, Some(ShellMode::Beside)));
            assert!(!clip_panel_takes(View::Emoji, true, win, Some(ShellMode::Beside)));
        }
    }

    #[test]
    fn a_stale_emoji_choice_never_reaches_the_next_grid() {
        let mut actions = Fake::default();
        let shared = shared();
        shared.set_emoji(true);
        shared.set_emoji_session(2);
        let choose = |session| Posted::EmojiKey { key: EmojiKey::Nav(ClipKey::Enter), session };
        handle(choose(1), false, &shared, &mut actions);
        handle(choose(2), true, &shared, &mut actions);
        assert!(actions.clip_keys.is_empty());
        handle(choose(2), false, &shared, &mut actions);
        assert_eq!(actions.clip_keys, vec![ClipKey::Enter]);
    }

    #[test]
    fn a_clip_key_post_reaches_the_panel_and_respects_log_only() {
        let mut actions = Fake::default();
        let shared = shared();
        handle(Posted::ClipKey(ClipKey::Down), true, &shared, &mut actions);
        assert!(actions.clip_keys.is_empty(), "log only opens and moves nothing");
        handle(Posted::ClipKey(ClipKey::Down), false, &shared, &mut actions);
        handle(Posted::ClipKey(ClipKey::Enter), false, &shared, &mut actions);
        assert_eq!(actions.clip_keys, vec![ClipKey::Down, ClipKey::Enter]);
    }

    #[test]
    fn input_panel_posts_keep_the_requested_view_and_respect_log_only() {
        let mut actions = Fake::default();
        let shared = shared();
        for view in [View::Emoji, View::Clipboard] {
            let post = Posted::WinCombo(Combo::InputPanel(view));
            handle(post, true, &shared, &mut actions);
            assert!(actions.lines.last().unwrap().starts_with(view.shortcut()));
        }
        assert!(actions.input_panels.is_empty());

        for view in [View::Emoji, View::Clipboard] {
            handle(Posted::WinCombo(Combo::InputPanel(view)), false, &shared, &mut actions);
        }
        assert_eq!(actions.input_panels, [View::Emoji, View::Clipboard]);
    }

    /// Design 6.11 (M33): the two keys are left only as the shell, where the chords are ours, and only when asked; our own clipboard
    /// history keeps Win+V whatever its leave switch says.
    #[test]
    fn the_keys_left_to_other_programs_follow_the_shell_and_the_switches() {
        use rf_win::shellhost::ShellMode;
        let on = Settings { dock_enabled: true, dock_leave_win_shift_s: true, dock_leave_win_v: true, ..Default::default() };
        let win = wanted(&on).0;
        for (mode, shell) in [(None, false), (Some(ShellMode::Beside), false), (Some(ShellMode::Shell), true)] {
            let combos = combos_wanted(win, mode);
            assert_eq!(combos, shell);
            let history = clip_panel_takes(View::Clipboard, on.shell_clip_panel, win, mode);
            assert_eq!(keys_left(&on, combos, history), (shell, shell), "{mode:?}");
        }
        // off by default: nothing is left
        let d = Settings { dock_enabled: true, ..Default::default() };
        assert_eq!(keys_left(&d, true, false), (false, false));
        // our history takes Win+V as the shell, the leave switch does not stop it; Win+Shift+S is still left
        let mine = Settings { shell_clip_panel: true, ..on.clone() };
        let history = clip_panel_takes(View::Clipboard, mine.shell_clip_panel, true, Some(ShellMode::Shell));
        assert!(history);
        assert_eq!(keys_left(&mine, true, history), (true, false));
    }

    #[test]
    fn both_layers_come_with_the_dock_switch_unless_their_own_values_hold_them_off() {
        let d = Settings::default();
        assert_eq!(wanted(&d), (false, false), "the dock is off: no hook");
        assert_eq!(wanted(&Settings::parse_lenient_pub("theme = \"dark\"\n").unwrap()), (false, false));
        let on = Settings { dock_enabled: true, ..Default::default() };
        assert_eq!(wanted(&on), (true, true));
        let text = toml::to_string(&on).unwrap();
        let back = Settings::parse_lenient_pub(&text).unwrap();
        assert_eq!(wanted(&back), (true, true));
        // wrong values hold the layer off (a typo must not install a keyboard hook); a false does too
        assert_eq!(wanted(&Settings::parse_lenient_pub("dock_enabled = true\nshell_win_key = \"evet\"\nshell_own_switcher = 3\n").unwrap()), (false, false));
        let own_off = Settings { dock_enabled: true, shell_win_key: true, dock_own_start: false, ..Default::default() };
        assert!(!wanted(&own_off).0, "our Start off: the Windows key is Windows' own (issue 155)");
        let one = Settings { dock_enabled: true, shell_win_key: false, ..Default::default() };
        assert_eq!(wanted(&one), (false, true));
        // the file an older build saved: every part false, the dock on: no hook is installed by the update
        let old = Settings::parse_lenient_pub("dock_enabled = true\nshell_win_key = false\nshell_own_switcher = false\n").unwrap();
        assert_eq!(wanted(&old), (false, false));
    }

    #[test]
    fn only_a_one_switches_log_only_mode_on() {
        assert!(log_only_from(Some("1")));
        assert!(log_only_from(Some(" 1 ")));
        assert!(!log_only_from(Some("0")));
        assert!(!log_only_from(Some("true")));
        assert!(!log_only_from(Some("")));
        assert!(!log_only_from(None));
    }

    #[test]
    fn windows_own_start_is_told_from_any_other_window_in_front() {
        assert!(is_windows_start("0x1a2b StartMenuExperienceHost.exe[4120] Windows.UI.Core.CoreWindow 'Başlat'"));
        assert!(is_windows_start("0x77 SearchHost.exe[991] Windows.UI.Core.CoreWindow 'Ara'"));
        assert!(!is_windows_start("0x5 rustyfiles.exe[10] Zed::Window ''"));
        assert!(!is_windows_start("0x9 chrome.exe[7] Chrome_WidgetWin_1 'start menu experience host - Google'"), "a title does not make it Start");
        assert!(!is_windows_start("none"));
    }

    #[test]
    fn over_a_full_screen_program_the_tap_for_hypersearch_opens_our_start() {
        use super::{Tap, tap_target};
        let to = |search, own, full, open| tap_target(search, own, || full, || open);
        assert_eq!(to(true, true, false, false), Tap::Search);
        assert_eq!(to(true, true, true, false), Tap::Start, "not Windows' own over the game");
        assert_eq!(to(true, true, false, true), Tap::Start, "that Start is closed by the next tap");
        assert_eq!(to(true, false, true, false), Tap::Windows, "our Start is off");
        assert_eq!(to(true, false, false, false), Tap::Search);
        assert_eq!(to(false, true, true, false), Tap::Start);
        assert_eq!(to(false, false, false, false), Tap::Start, "as before: what `toggle_start` says");
    }

    #[test]
    fn a_tap_toggles_the_start_panel_and_says_so() {
        let mut f = Fake { start_works: true, ..Default::default() };
        handle(Posted::StartTap, false, &shared(), &mut f);
        assert_eq!((f.started, f.windows_started), (1, 0));
        assert_eq!(f.lines, vec!["start: toggled"]);
    }

    #[test]
    fn a_tap_over_windows_own_start_closes_it_and_opens_nothing_of_ours() {
        let mut f = Fake { start_works: true, windows_start_up: true, ..Default::default() };
        handle(Posted::StartTap, false, &shared(), &mut f);
        assert_eq!((f.started, f.windows_started), (0, 1));
    }

    #[test]
    fn a_tap_whose_panel_could_not_open_asks_windows_for_its_start_and_does_not_say_toggled() {
        // the mask key had already kept Windows' Start shut for this tap
        let mut f = Fake { start_works: false, ..Default::default() };
        handle(Posted::StartTap, false, &shared(), &mut f);
        assert_eq!((f.started, f.windows_started), (1, 1));
        assert_eq!(f.lines, vec!["start: our panel could not be opened; Windows' Start was asked for"]);
    }

    #[test]
    fn in_log_only_mode_nothing_is_done_and_the_lines_say_would() {
        let mut f = Fake::default();
        let s = shared();
        handle(Posted::StartTap, true, &s, &mut f);
        handle(Posted::Chord { effect: Effect::Open { scope: Scope::AllWindows, backwards: false }, seq: 1 }, true, &s, &mut f);
        handle(Posted::Chord { effect: Effect::Step { backwards: false }, seq: 1 }, true, &s, &mut f);
        handle(Posted::Chord { effect: Effect::Choose, seq: 1 }, true, &s, &mut f);
        handle(Posted::Chord { effect: Effect::Cancel, seq: 1 }, true, &s, &mut f);
        handle(Posted::Lost, true, &s, &mut f);
        assert_eq!((f.started, f.windows_started, f.opened.len(), f.applied.len(), f.closed), (0, 0, 0, 0, 0), "log-only opens, toggles and applies nothing");
        assert!(f.lines.iter().all(|l| l.contains("would")), "{:?}", f.lines);
        assert_eq!(f.lines.len(), 4);
        assert_eq!(s.take_reset(), None, "and gives nothing up");
    }

    #[test]
    fn the_chord_opens_the_switcher_then_drives_it() {
        let mut f = Fake { can_open: true, ..Default::default() };
        let s = shared();
        handle(Posted::Chord { effect: Effect::Open { scope: Scope::ThisApp, backwards: true }, seq: 4 }, false, &s, &mut f);
        assert_eq!(f.opened, vec![(Scope::ThisApp, true, 4)]);
        handle(Posted::Chord { effect: Effect::Step { backwards: false }, seq: 4 }, false, &s, &mut f);
        handle(Posted::Chord { effect: Effect::Move(Dir::Left), seq: 4 }, false, &s, &mut f);
        handle(Posted::Chord { effect: Effect::Choose, seq: 4 }, false, &s, &mut f);
        assert_eq!(f.applied, vec![Effect::Step { backwards: false }, Effect::Move(Dir::Left), Effect::Choose]);
        assert_eq!(f.lines, vec!["switcher: opened", "switcher: chose"]);
        assert_eq!(s.take_reset(), None);
    }

    #[test]
    fn a_switcher_that_could_not_be_opened_gives_the_chord_up_at_once() {
        let mut f = Fake { can_open: false, ..Default::default() };
        let s = shared();
        handle(Posted::Chord { effect: Effect::Open { scope: Scope::AllWindows, backwards: false }, seq: 9 }, false, &s, &mut f);
        assert_eq!(s.take_reset(), Some(rf_win::winkey::shared::Reset { seq: 9, give_up: true }));
        assert_eq!(f.lines, vec!["switcher: could not be opened; the chord was given up"]);
    }

    #[test]
    fn a_layer_that_lost_track_closes_the_switcher_only_if_one_is_open() {
        let mut f = Fake { switcher_up: true, ..Default::default() };
        let s = shared();
        handle(Posted::Lost, false, &s, &mut f);
        assert_eq!(f.lines, vec!["switcher: closed (the keyboard layer lost track of the chord)"]);
        handle(Posted::Lost, false, &s, &mut f);
        assert_eq!(f.closed, 2);
        assert_eq!(f.lines.len(), 1, "no switcher was open the second time: nothing to say");
    }

    #[test]
    fn no_log_line_names_a_key() {
        // every line this module can write, from the code that writes them
        let src = include_str!("keylayer.rs");
        let code: String = src.split("#[cfg(test)]").next().unwrap_or(src).lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        for stmt in code.split("a.log(").skip(1).chain(code.split("log::").skip(1)) {
            let line = stmt.split(';').next().unwrap_or("");
            for banned in ["vk", "scan", "flags", "Key::", "RawKey", "KeyInput", "{p", "{effect", "{:?}"] {
                assert!(!line.contains(banned), "a log line mentions `{banned}`: {line}");
            }
        }
    }

    /// The whole path but the window: the real service over a fake feed, its posts into `handle`, a fake in place of GPUI.
    struct SharedProbe(Arc<FakeProbe>);
    impl KeyProbe for SharedProbe {
        fn down(&self, vk: u32) -> bool {
            self.0.down(vk)
        }
    }

    #[test]
    fn alt_tab_through_the_service_the_dispatcher_and_the_handler_opens_chooses_and_masks() {
        let got: Arc<parking_lot::Mutex<Vec<Posted>>> = Default::default();
        let g = got.clone();
        let deliver: Deliver = Arc::new(move |p| g.lock().push(p));
        let clock = Arc::new(Clock::manual());
        clock.set(50);
        let mask = Arc::new(FakeMask::default());
        let mut svc = KeyService::new(FakeFeed::default(), mask.clone(), Box::new(SharedProbe(Arc::new(FakeProbe::default()))), Box::new(FakeCanary::default()), deliver, clock, false);
        svc.set_wanted(false, true).unwrap();
        let shared = svc.shared().unwrap();
        let f = svc.feed_mut();
        f.push_raw(VK_LMENU, 0x38, LLKHF_ALTDOWN, true);
        assert!(f.push_raw(VK_TAB, 0x0F, LLKHF_ALTDOWN, true));
        f.push_raw(VK_TAB, 0x0F, LLKHF_ALTDOWN, false);
        f.push_raw(VK_LMENU, 0x38, 0, false);
        for _ in 0..400 {
            if got.lock().len() >= 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let posts = got.lock().clone();
        let mut fake = Fake { can_open: true, ..Default::default() };
        for p in posts {
            handle(p, false, &shared, &mut fake);
        }
        assert_eq!(fake.opened.len(), 1);
        assert_eq!(fake.applied, vec![Effect::Choose]);
        assert_eq!(mask.sent(), 1, "the Alt release was masked");
    }

    #[test]
    fn when_the_switcher_cannot_open_the_next_tab_goes_to_windows_through_the_whole_path() {
        let got: Arc<parking_lot::Mutex<Vec<Posted>>> = Default::default();
        let g = got.clone();
        let deliver: Deliver = Arc::new(move |p| g.lock().push(p));
        let clock = Arc::new(Clock::manual());
        clock.set(50);
        let mut svc = KeyService::new(FakeFeed::default(), Arc::new(FakeMask::default()), Box::new(SharedProbe(Arc::new(FakeProbe::default()))), Box::new(FakeCanary::default()), deliver, clock, false);
        svc.set_wanted(true, true).unwrap();
        let shared = svc.shared().unwrap();
        svc.feed_mut().push_raw(VK_LMENU, 0x38, LLKHF_ALTDOWN, true);
        assert!(svc.feed_mut().push_raw(VK_TAB, 0x0F, LLKHF_ALTDOWN, true), "swallowed first");
        for _ in 0..400 {
            if !got.lock().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let first = got.lock()[0];
        let mut fake = Fake { can_open: false, ..Default::default() };
        handle(first, false, &shared, &mut fake);
        svc.feed_mut().push_raw(VK_TAB, 0x0F, LLKHF_ALTDOWN, false);
        assert!(!svc.feed_mut().push_raw(VK_TAB, 0x0F, LLKHF_ALTDOWN, true), "given up: the next Tab is Windows'");
    }

    #[test]
    fn the_keyboard_layer_calls_no_window_function_of_its_own() {
        // the file asks the switcher and the dock for everything, and never touches a window handle or a hook itself
        let src = include_str!("keylayer.rs");
        let code: String = src.split("#[cfg(test)]").next().unwrap_or(src).lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        for banned in ["SetWindowsHookEx", "SendInput", "RegisterHotKey", "SetWindowPos", "ShowWindow", "PostMessage", "SendMessage"] {
            assert!(!code.contains(banned), "{banned}");
        }
    }

    /// Issue 8455: Explorer starting again beside us must find its own hotkeys free.
    #[test]
    fn no_hotkey_is_taken_while_explorer_starts_again() {
        use super::{combos_wanted, hotkeys_mode};
        use rf_win::shellhost::ShellMode::{Beside, Shell};
        assert_eq!(hotkeys_mode(Some(Shell), false), None, "no Explorer for a moment, but the session is its");
        assert_eq!(hotkeys_mode(Some(Shell), true), Some(Shell));
        assert_eq!((hotkeys_mode(Some(Beside), false), hotkeys_mode(Some(Beside), true)), (Some(Beside), Some(Beside)));
        assert!(!combos_wanted(true, hotkeys_mode(Some(Shell), false)));
        assert!(!snip_backup_wanted(super::Role::Dock, true, hotkeys_mode(Some(Shell), false), &Settings::default()));
    }

    #[test]
    fn the_registered_chords_are_held_only_as_the_shell_and_only_for_what_we_answer() {
        use super::backup_chords;
        use rf_win::winkey::{Combo, machine as m};
        assert!(backup_chords(false, true, true, true, true, true).is_empty(), "beside Explorer they are Explorer's");
        let has = |v: &[(u32, Combo)], c| v.iter().any(|x| x.1 == c);
        let some = backup_chords(true, false, true, false, false, false);
        assert!(has(&some, Combo::InputPanel(View::Emoji)) && !has(&some, Combo::InputPanel(View::Clipboard)), "Win+V can be left to another program");
        assert!(has(&some, Combo::ControlCentre) && has(&some, Combo::Explorer) && has(&some, Combo::NextLayout));
        assert!(!has(&some, Combo::Notifications) && !has(&some, Combo::Search) && !has(&some, Combo::App(0)));
        let all = backup_chords(true, true, true, true, true, true);
        assert!(all.contains(&(m::VK_OEM_PERIOD, Combo::InputPanel(View::Emoji))) && all.contains(&(m::VK_V, Combo::InputPanel(View::Clipboard))));
        assert!(all.contains(&(m::VK_H, Combo::InputPanel(View::Dictation))), "Win+H is held too: voice typing with no Explorer");
        assert!(all.contains(&(0x31, Combo::App(0))) && all.contains(&(0x39, Combo::App(8))) && all.contains(&(0x30, Combo::App(9))), "Win+0 is the tenth app");
        let mut keys: Vec<u32> = all.iter().map(|c| c.0).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), all.len(), "one chord for a key");
    }

    #[test]
    fn win_e_opens_a_file_window_and_win_d_shows_the_desktop_and_each_says_so() {
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::Explorer), false, &shared(), &mut f);
        handle(Posted::WinCombo(rf_win::winkey::Combo::Desktop), false, &shared(), &mut f);
        assert_eq!((f.files, f.desktops), (1, 1));
        assert_eq!(f.lines, vec!["win+e: opened a file window", "win+d: show desktop toggled"]);
    }

    #[test]
    fn win_space_switches_the_layout_and_nothing_in_log_only_mode() {
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::NextLayout), true, &shared(), &mut f);
        assert_eq!(f.layouts, 0);
        assert!(f.lines.last().unwrap().contains("would"));
        handle(Posted::WinCombo(rf_win::winkey::Combo::NextLayout), false, &shared(), &mut f);
        assert_eq!(f.layouts, 1);
    }

    #[test]
    fn win_shift_s_starts_the_screen_snip_and_says_so() {
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::Snip), false, &shared(), &mut f);
        assert_eq!((f.snips, f.files, f.desktops), (1, 0, 0));
        assert_eq!(f.lines, vec!["win+shift+s: screen snip started"]);
    }

    #[test]
    fn win_r_opens_the_run_dialog_or_falls_back_to_quick_search() {
        let mut ok = Fake { run_works: true, ..Default::default() };
        handle(Posted::WinCombo(rf_win::winkey::Combo::Run), false, &shared(), &mut ok);
        assert_eq!((ok.runs, ok.quick_searches), (1, 0));
        assert_eq!(ok.lines, vec!["win+r: opened the Run dialog"]);

        let mut fb = Fake { run_works: false, ..Default::default() };
        handle(Posted::WinCombo(rf_win::winkey::Combo::Run), false, &shared(), &mut fb);
        assert_eq!((fb.runs, fb.quick_searches), (1, 1));
        assert_eq!(fb.lines, vec!["win+r: Windows' Run dialog could not be opened; quick search was opened"]);
    }

    #[test]
    fn win_i_opens_windows_settings_and_nothing_in_log_only_mode() {
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::Settings), true, &shared(), &mut f);
        assert_eq!(f.settings, 0);
        assert!(f.lines.last().unwrap().contains("would"));
        handle(Posted::WinCombo(rf_win::winkey::Combo::Settings), false, &shared(), &mut f);
        assert_eq!(f.settings, 1);
        assert_eq!(f.lines.last().unwrap(), "win+i: opened Windows Settings");
    }

    #[test]
    fn ctrl_shift_esc_opens_the_task_manager_and_says_so() {
        let mut f = Fake::default();
        handle(Posted::TaskManager, false, &shared(), &mut f);
        assert_eq!(f.task_managers, 1);
        assert_eq!(f.lines, vec!["ctrl+shift+esc: the task manager"]);
        let mut f = Fake::default();
        handle(Posted::TaskManager, true, &shared(), &mut f);
        assert_eq!(f.task_managers, 0, "log only: nothing opens");
    }

    #[test]
    fn ctrl_shift_esc_is_taken_by_one_process_only_and_only_with_the_add_on() {
        use super::{Role, task_manager_wanted};
        assert!(!task_manager_wanted(Role::Dock, false, true, true), "the setting is off: never");
        assert!(!task_manager_wanted(Role::Dock, true, false, true) && !task_manager_wanted(Role::Main, true, false, false), "no add-on: Windows keeps the key");
        assert!(task_manager_wanted(Role::Dock, true, true, true), "the dock runs: the dock takes it");
        assert!(!task_manager_wanted(Role::Main, true, true, true), "... and the file manager leaves it to the dock");
        assert!(task_manager_wanted(Role::Main, true, true, false), "no dock: the file manager takes it");
    }

    #[test]
    fn win_s_opens_the_docks_search_and_says_so() {
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::Search), false, &shared(), &mut f);
        assert_eq!((f.searches, f.snips), (1, 0));
        assert_eq!(f.lines, vec!["win+s: the dock's search"]);
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::Search), true, &shared(), &mut f);
        assert_eq!(f.searches, 0, "log only: nothing opens");
    }

    #[test]
    fn the_volume_keys_are_the_docks_only_beside_explorer_and_change_the_volume() {
        use super::{Role, volume_keys_wanted};
        assert!(volume_keys_wanted(Role::Dock, true, true, Some(ShellMode::Beside)));
        assert!(!volume_keys_wanted(Role::Dock, false, true, Some(ShellMode::Beside)), "off: Windows' own keys and pop-up");
        assert!(!volume_keys_wanted(Role::Dock, true, true, Some(ShellMode::Shell)), "no Explorer, no pop-up of its");
        assert!(!volume_keys_wanted(Role::Dock, true, true, None) && !volume_keys_wanted(Role::Main, true, true, Some(ShellMode::Beside)));
        let mut f = Fake::default();
        handle(Posted::Volume(VolumeAction::Up), false, &shared(), &mut f);
        handle(Posted::Volume(VolumeAction::Up), true, &shared(), &mut f);
        assert_eq!(f.volumes, vec![VolumeAction::Up], "log only: the volume stays");
    }

    #[test]
    fn win_a_and_win_n_open_the_docks_panels_and_say_so() {
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::ControlCentre), false, &shared(), &mut f);
        handle(Posted::WinCombo(rf_win::winkey::Combo::Notifications), false, &shared(), &mut f);
        assert_eq!(f.lines, vec!["win+a: the dock's control centre", "win+n: the dock's notifications"]);
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::ControlCentre), true, &shared(), &mut f);
        handle(Posted::WinCombo(rf_win::winkey::Combo::Notifications), true, &shared(), &mut f);
        assert_eq!(f.lines, vec!["win+a: would open the dock's control centre (log only)", "win+n: would open the dock's notifications (log only)"]);
    }

    #[test]
    fn in_log_only_mode_the_chords_open_and_toggle_nothing() {
        let mut f = Fake::default();
        handle(Posted::WinCombo(rf_win::winkey::Combo::Explorer), true, &shared(), &mut f);
        handle(Posted::WinCombo(rf_win::winkey::Combo::Desktop), true, &shared(), &mut f);
        handle(Posted::WinCombo(rf_win::winkey::Combo::Run), true, &shared(), &mut f);
        handle(Posted::WinCombo(rf_win::winkey::Combo::Snip), true, &shared(), &mut f);
        assert_eq!((f.files, f.desktops, f.runs, f.quick_searches, f.snips), (0, 0, 0, 0, 0));
        assert!(f.lines.iter().all(|l| l.contains("would")), "{:?}", f.lines);
    }

    #[test]
    fn the_chords_are_ours_only_with_the_switch_on_and_no_explorer_as_the_shell() {
        use rf_win::shellhost::ShellMode::{Beside, Shell};
        assert!(combos_wanted(true, Some(Shell)));
        assert!(!combos_wanted(true, Some(Beside)), "Explorer answers them itself");
        assert!(!combos_wanted(true, None), "the host has not looked yet: left to Windows");
        assert!(!combos_wanted(false, Some(Shell)), "the switch is off");
    }

    #[test]
    fn win_x_is_ours_beside_explorer_only_while_its_taskbar_is_hidden() {
        use super::{Role, system_menu_wanted};
        use rf_win::shellhost::ShellMode::{Beside, Shell};
        let hidden = Settings { dock_enabled: true, shell_hide_taskbar: true, shell_win_key: true, ..Default::default() };
        let windows_start = Settings { dock_own_start: false, ..hidden.clone() };
        let win_key_off = Settings { shell_win_key: false, ..hidden.clone() };
        let shown = Settings { shell_hide_taskbar: false, ..hidden.clone() };
        let desktop_only = Settings { desktop_only: true, ..hidden.clone() };
        assert!(system_menu_wanted(Role::Dock, true, Some(Beside), &hidden));
        assert!(system_menu_wanted(Role::Dock, true, Some(Beside), &windows_start), "still ours with Windows' own Start kept");
        assert!(!system_menu_wanted(Role::Dock, true, Some(Beside), &win_key_off), "Windows key part is off");
        assert!(!system_menu_wanted(Role::Dock, true, Some(Beside), &shown), "Explorer opens its own");
        assert!(!system_menu_wanted(Role::Dock, true, Some(Beside), &desktop_only), "no Dock in desktop-only mode");
        assert!(!system_menu_wanted(Role::Dock, true, Some(Shell), &hidden), "one of the shell's chords there");
        assert!(!system_menu_wanted(Role::Main, true, Some(Beside), &hidden));
        assert!(!system_menu_wanted(Role::Dock, true, None, &hidden));
    }

    #[test]
    fn win_shift_s_backup_hotkey_covers_beside_with_cover_and_hidden_taskbar() {
        use super::Role;
        use rf_win::shellhost::ShellMode::{Beside, Shell};
        let cover_and_bar = Settings { dock_enabled: true, shell_desktop_cover: true, shell_hide_taskbar: true, ..Default::default() };
        let cover_only = Settings { dock_enabled: true, shell_desktop_cover: true, shell_hide_taskbar: false, ..Default::default() };
        let bar_only = Settings { dock_enabled: true, shell_desktop_cover: false, shell_hide_taskbar: true, ..Default::default() };
        let left = Settings { dock_leave_win_shift_s: true, ..cover_and_bar.clone() };
        assert!(snip_backup_wanted(Role::Dock, true, Some(Shell), &Settings::default()));
        assert!(!snip_backup_wanted(Role::Dock, true, Some(Shell), &left));
        assert!(snip_backup_wanted(Role::Dock, true, Some(Beside), &cover_and_bar));
        assert!(!snip_backup_wanted(Role::Dock, true, Some(Beside), &cover_only));
        assert!(!snip_backup_wanted(Role::Dock, true, Some(Beside), &bar_only));
        assert!(!snip_backup_wanted(Role::Dock, true, Some(Beside), &left));
        assert!(!snip_backup_wanted(Role::Dock, false, Some(Beside), &cover_and_bar));
        assert!(!snip_backup_wanted(Role::Dock, true, None, &cover_and_bar));
        assert!(!snip_backup_wanted(Role::Main, true, Some(Beside), &cover_and_bar));
    }

    #[test]
    fn an_exclusive_full_screen_program_keeps_alt_tab_for_windows_only_while_explorer_is_there() {
        use rf_win::shellhost::ShellMode::{Beside, Shell};
        assert!(windows_switcher_takes_full_screen(true, false, Some(Beside)), "Explorer's switcher takes an exclusive full-screen program out of full screen");
        assert!(windows_switcher_takes_full_screen(true, false, None), "the host has not looked yet: left to Windows, as before");
        assert!(!windows_switcher_takes_full_screen(true, false, Some(Shell)), "as the shell nothing else answers Alt+Tab for exclusive D3D: ours opens");
        assert!(!windows_switcher_takes_full_screen(false, false, Some(Beside)) && !windows_switcher_takes_full_screen(false, false, Some(Shell)), "a borderless full-screen window (not exclusive) never takes Alt+Tab for Windows");
    }

    #[test]
    fn a_fullscreen_store_app_keeps_alt_tab_for_windows_in_both_beside_and_shell_mode() {
        use rf_win::shellhost::ShellMode::{Beside, Shell};
        assert!(windows_switcher_takes_full_screen(false, true, Some(Beside)), "Beside mode hands off to Explorer's switcher");
        assert!(windows_switcher_takes_full_screen(false, true, Some(Shell)), "Shell mode hands off to ShellAppRuntime's native switcher");
        assert!(windows_switcher_takes_full_screen(false, true, None), "before mode is known: left to Windows");
    }

    #[test]
    fn the_ready_line_says_what_each_key_does_and_names_no_key_code() {
        assert_eq!(ready_line(true, false, true, false), "keys: ready - a tap of the Windows key opens our Start panel; Win+E opens a file window, Win+D shows the desktop, Win+R opens Run, Win+Shift+S starts the screen snip, and Win+. and Win+V ask for the Windows input panel");
        assert_eq!(ready_line(true, true, false, false), "keys: ready - a tap of the Windows key opens our Start panel; Win+E, Win+D, Win+R, Win+Shift+S, Win+. and Win+V are left to Explorer; Alt+Tab opens our switcher");
        assert_eq!(ready_line(false, true, false, true), "keys: ready - Alt+Tab opens our switcher (log only: nothing is swallowed, sent or opened)");
    }
}
