//! The middle island's pins, app side. The model, the file and the seeding are `rf_win::dock::ownpins`; this is the path, the reading the
//! island does and the pin / unpin the app menu asks for.
//!
//! WHICH LIST THE ISLAND SHOWS. Until the user pins or unpins from the dock's own menu, the apps pinned to the Windows taskbar (read
//! only, as always). The first such change copies the taskbar's pins into `dock-pins.json` and applies the change; from then on that
//! file is the list and the taskbar's pins are not read for the island. Windows' stores are never written, by this or by anything.
//!
//! THE LEFT ISLAND'S OWN LAUNCHERS. An app dropped on the left island (a file, an app of the Start panel, an icon dragged out of the
//! middle island) goes on a second list in the same file (`PinFile::left`). Those apps stand on the left island whether they run or
//! not and are not among the middle island's; an app is on one of the two lists. "Unpin" in a launcher's menu takes it off.
//!
//! A PIN OF ONE SCREEN. With a dock on every monitor a pin can be given to one of them ("Yalnızca bu ekrana sabitle" in the app's
//! menu, `OwnPin::screen`): only that monitor's dock holds it, the others leave it out. It is one list still, in one order.
//! A launcher of the left island is given to a screen by the same row, and a pin keeps its screen when it moves between the two. A pin
//! whose monitor has no dock of its own (it is the main one, it is not plugged in, or the docks on the other monitors are off)
//! stands on the main dock, so it is never on none.

use std::path::PathBuf;

use gpui::*;
use rf_win::dock::ownpins::{self, Changed};
use rf_win::dock::pinorder::Placed;
use rf_win::dock::{DockApp, PinnedApp};

use super::middle::MiddleIsland;

/// The pin file.
pub fn path() -> Option<PathBuf> {
    crate::settings::app_dir().map(|d| d.join(ownpins::FILE))
}

/// The pins the island shows: the dock's own list when it is in force, else the Windows taskbar's. Blocks (disk, the shell): a worker
/// thread.
pub fn effective_pins() -> Vec<PinnedApp> {
    // the list the island showed last; it stays while the file cannot be read for a moment
    static LAST_OWN: std::sync::Mutex<Option<Vec<PinnedApp>>> = std::sync::Mutex::new(None);
    let Some(p) = path() else { return taskbar_pins() };
    // (a pinned app that updated itself into a new version folder is followed there first, or it would drop off the island)
    ownpins::heal(&p);
    let mut last = LAST_OWN.lock().unwrap_or_else(|e| e.into_inner());
    match ownpins::effective(&p, |f| f.exists()) {
        ownpins::Effective::Own(own) => {
            *last = Some(own.clone());
            own
        }
        ownpins::Effective::Unreadable => {
            log::warn!("dock: {} could not be read; the pins shown before stay", p.display());
            last.clone().unwrap_or_else(taskbar_pins)
        }
        ownpins::Effective::Taskbar => {
            *last = None;
            taskbar_pins()
        }
    }
}

/// The Windows taskbar's pins, or the ones read last when the shell thread gave no answer in time. "No answer" was taken for "no
/// pins": the island dropped every app that was not running and kept only the running ones, until the dock was switched off and on
/// (a tester, with the merged glass bar: "around 20 icons ... reduced to 5-6, only the running ones").
fn taskbar_pins() -> Vec<PinnedApp> {
    static LAST: std::sync::Mutex<Option<Vec<PinnedApp>>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match rf_win::dock::pins::read_pins_checked() {
        Some(pins) => {
            *last = Some(pins.clone());
            pins
        }
        None => {
            log::warn!("dock: the taskbar's pins could not be read in time; the pins shown before stay");
            last.clone().unwrap_or_default()
        }
    }
}

/// The left island's own launchers (apps dropped on that island, `PinFile::left`), as it shows them. They are a list of their own,
/// in force whether the middle island follows the taskbar or its own file. Blocks (disk): a worker thread.
pub fn left_launchers() -> Vec<PinnedApp> {
    // (the list shown last stays while the file cannot be read for a moment, as the middle island's does)
    static LAST: std::sync::Mutex<Vec<PinnedApp>> = std::sync::Mutex::new(Vec::new());
    let Some(p) = path() else { return Vec::new() };
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let loaded = ownpins::load_checked(&p);
    // (the pins of one screen are taken from this read too, so the file is not read once more for them: issue 3636)
    note_screens(&loaded);
    match loaded {
        ownpins::Loaded::Found(f) => *last = f.left_alive(|f| f.exists()),
        ownpins::Loaded::Absent => last.clear(),
        ownpins::Loaded::Unreadable => {}
    }
    last.clone()
}

/// The pins and the left island's launchers that are given to one screen, each with its monitor's device path, as the pin file
/// last said. They stay while the file cannot be read for a moment, as the lists themselves do: else every dock showed them until
/// the next read. Kept with the monitor, not with a dock: which dock holds a pin is worked out anew every time.
static SCREENS: std::sync::Mutex<Vec<(PinnedApp, String)>> = std::sync::Mutex::new(Vec::new());

/// Takes [`SCREENS`] from the read of the pin file that [`left_launchers`] has just made.
fn note_screens(loaded: &ownpins::Loaded) {
    // (the disk is asked before the lock is taken: `screen_pins` takes it too, and must not wait for a drive that does not answer)
    let found = match loaded {
        ownpins::Loaded::Found(f) => f.alive_screens(|f| f.exists()),
        ownpins::Loaded::Absent => Vec::new(),
        ownpins::Loaded::Unreadable => return,
    };
    *SCREENS.lock().unwrap_or_else(|e| e.into_inner()) = found;
}

/// The pins and the left island's launchers that are given to one screen, each with the dock that holds it: the device name of
/// its monitor (`\\.\DISPLAY2`), or `None` for the main dock. `docks`: the monitors that have a dock of their own now. Reads no
/// file: it goes by what [`left_launchers`] has just read, so that is called FIRST (the island asks for both in one go, in that
/// order). Blocks only when there is such a pin (the monitors are asked for): a worker thread. The island also asks for this
/// alone, when the docks change and at each look: it waits for no file and for none of the locks the reads of the pins hold, so
/// a read that is slow or never comes back keeps no pin on the wrong screen.
pub fn screen_pins(docks: &[String]) -> Vec<(PinnedApp, Option<String>)> {
    static LAST: std::sync::Mutex<Vec<(PinnedApp, Option<String>)>> = std::sync::Mutex::new(Vec::new());
    let given = SCREENS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if given.is_empty() {
        return Vec::new();
    }
    let monitors = rf_win::desktop::monitors::list();
    sorted(given, &monitors, docks, &mut LAST.lock().unwrap_or_else(|e| e.into_inner()))
}

/// [`screen_pins`] for these pins, monitors and docks; `last` is its answer before. A list of monitors that lacks the monitor of
/// an open dock is a failed read (the system could not list them for a moment, as `monitors::reconcile` knows too): the answer
/// there is stays, where every pin of such a screen went to the main dock.
fn sorted(given: Vec<(PinnedApp, String)>, monitors: &[rf_win::desktop::monitors::MonitorInfo], docks: &[String], last: &mut Vec<(PinnedApp, Option<String>)>) -> Vec<(PinnedApp, Option<String>)> {
    if last.is_empty() || docks.iter().all(|dock| monitors.iter().any(|m| m.adapter_name == *dock)) {
        *last = given.into_iter().map(|(pin, screen)| (pin, dock_of(&path_now(screen, monitors), monitors, docks))).collect();
    }
    last.clone()
}

/// The device path a pin's monitor has now: its own while it is connected there; else that of the connected monitor that Windows
/// knows as the same one (`monitors::moved_to`). The path changes when the cable goes to another port, and the pins of that
/// screen were all on the main dock then. The pin file keeps the path it has. The registry is asked only for a pin whose path
/// is not connected.
fn path_now(screen: String, monitors: &[rf_win::desktop::monitors::MonitorInfo]) -> String {
    use rf_win::desktop::monitors::{kept_edid, moved_to};
    if monitors.iter().any(|m| m.device_key == screen) {
        return screen;
    }
    moved_to(&screen, monitors, kept_edid).map_or(screen, |m| m.device_key.clone())
}

/// The dock that holds a pin given to the monitor `screen` (its device path): that monitor's own, by its device name, when it is
/// connected and has one; else the main dock (`None`).
fn dock_of(screen: &str, monitors: &[rf_win::desktop::monitors::MonitorInfo], docks: &[String]) -> Option<String> {
    monitors.iter().find(|m| m.device_key == screen).map(|m| m.adapter_name.clone()).filter(|name| docks.contains(name))
}

/// The middle islands (one for each monitor's dock), so that a change of the list shows at once instead of at the island's next look
/// (every 20 s).
#[derive(Default)]
struct Islands(Vec<WeakEntity<MiddleIsland>>);

impl Global for Islands {}

/// A middle island tells where it is (called once, when it is made). Islands that are gone are forgotten.
pub fn register(island: WeakEntity<MiddleIsland>, cx: &mut App) {
    if !cx.has_global::<Islands>() {
        cx.set_global(Islands::default());
    }
    let list = &mut cx.global_mut::<Islands>().0;
    list.retain(|i| i.upgrade().is_some());
    list.push(island);
}

/// Every middle island that is still there reads the pins again.
pub(super) fn reload_islands(cx: &mut App) {
    let islands: Vec<WeakEntity<MiddleIsland>> = cx.try_global::<Islands>().map(|i| i.0.clone()).unwrap_or_default();
    for island in islands {
        let _ = island.update(cx, |me, cx| me.reload_pins(cx));
    }
}

/// Pins (`pin`) or unpins an app on the dock's own list, on a worker thread; the island reads the list again when it is written.
pub fn set_pinned(app: DockApp, pin: bool, cx: &mut App) {
    let keep_screen = cx.try_global::<crate::settings::Settings>().is_some_and(|s| s.dock_pins_main_only);
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply(&app, pin, keep_screen) }).await;
        match done {
            Ok(Changed::Written) => {
                log::info!("dock: {} {} the dock's own pin list", if pin { "pinned" } else { "took off" }, if pin { "to" } else { "from" });
                cx.update(reload_islands);
            }
            Ok(Changed::Same) => log::info!("dock: the pin list needed no change ({} for the app of the menu)", if pin { "it is already on it, or cannot be pinned" } else { "it is not on the dock's own list" }),
            Err(e) => log::warn!("dock: cannot change the pin list: {e:?}"),
        }
    })
    .detach();
}

/// The Properties of a pin's shortcut were opened from the dock: when the shortcut is written again in the next minutes, its pins take
/// the icon it names now (issue 8301: "Change icon" was saved in the shortcut and the dock kept the icon the app was pinned with).
/// WHY the file is looked at: nothing says when Windows' sheet is applied, and "Apply" may be pressed several times while it is open.
pub fn follow_link_icon(link: PathBuf, cx: &mut App) {
    const LOOK: std::time::Duration = std::time::Duration::from_secs(1);
    const LOOKS: usize = 300;
    if !link.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("url")) {
        return;
    }
    let written = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    cx.spawn(async move |cx| {
        let first = link.clone();
        let mut seen = cx.background_executor().spawn(async move { written(&first) }).await;
        for _ in 0..LOOKS {
            cx.background_executor().timer(LOOK).await;
            let (file, before) = (link.clone(), seen);
            let (now, done) = cx
                .background_executor()
                .spawn(async move {
                    let now = written(&file);
                    if now.is_none() || now == before {
                        return (before, None);
                    }
                    let name = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let read = file.clone();
                    let pin = rf_win::sta::call(std::time::Duration::from_secs(5), move || rf_win::dock::pins::pinned_from_shortcut(&read, &name)).flatten();
                    // (not readable just now, half written or the shell thread is busy: looked at again)
                    let Some(pin) = pin else { return (before, None) };
                    (now, Some(apply_with(|f| f.set_link_icon(&file, &pin.icon))))
                })
                .await;
            seen = now;
            match done {
                Some(Ok(Changed::Written)) => {
                    log::info!("dock: a pin took the new icon of its shortcut");
                    cx.update(reload_islands);
                }
                Some(Err(e)) => log::warn!("dock: a pin's new icon cannot be saved: {e:?}"),
                Some(Ok(Changed::Same)) | None => {}
            }
        }
    })
    .detach();
}

/// Gives an app's pin to the dock of one monitor only, pinning the app first when it is not pinned (`dock`: the device name of that
/// dock's monitor, `None` for the main dock), on a worker thread; the islands read the list again when it is written. Back to every
/// dock is [`set_pinned`].
pub fn pin_to_screen(app: DockApp, dock: Option<String>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx
            .background_executor()
            .spawn(async move {
                let monitors = rf_win::desktop::monitors::list();
                let screen = monitors.into_iter().find(|m| match &dock {
                    Some(name) => m.adapter_name == *name,
                    None => m.primary,
                });
                match screen {
                    Some(m) => apply_with(|f| f.pin_on(&app, Some(m.device_key), |p| p.exists())),
                    // (the monitor went while the menu was open: nothing is changed)
                    None => Ok(Changed::Same),
                }
            })
            .await;
        match done {
            Ok(Changed::Written) => {
                log::info!("dock: gave a pin to one screen's dock");
                cx.update(reload_islands);
            }
            Ok(Changed::Same) => log::info!("dock: the pin is that screen's already, or the app cannot be pinned"),
            Err(e) => log::warn!("dock: cannot give the pin to one screen: {e:?}"),
        }
    })
    .detach();
}

/// Writes the order the island shows its pinned apps in after an icon was dragged to a new place (`placed`: the pinned apps left to
/// right, by their position among the pins the island showed - `before` are those pins' names, which the file checks its list against -
/// and a running app that was dropped among them: it is pinned there), on a worker thread. The island reads the list again when this
/// is over, whatever came of it: after a write to show what is on disk, after a failure to put the icons back as they are there (the
/// island had already shown the new order, so that the drop does not flicker).
pub fn set_order(placed: Vec<Placed>, before: Vec<String>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply_with(|f| f.apply_order(&placed, &before, |p| p.exists())) }).await;
        match done {
            Ok(Changed::Written) => log::info!("dock: wrote the dragged order to the dock's own pin list"),
            Ok(Changed::Same) => log::info!("dock: the dragged order needed no change in the pin list"),
            Err(e) => log::warn!("dock: cannot write the dragged order to the pin list: {e:?}"),
        }
        cx.update(reload_islands);
    })
    .detach();
}

/// Returns `(can_pin, is_pinned)` for an app of the Start panel on the dock (the middle island's effective pins or the left island's
/// launchers). Blocks (disk, the shell): a worker thread.
pub fn start_app_dock_state(app: &rf_win::apps::App) -> (bool, bool) {
    use rf_win::dock::startdrag;
    let shortcut = startdrag::shortcut_of(app);
    let Some(pin) = startdrag::dock_pin_of(app, shortcut.as_deref()) else { return (false, false) };
    let pins = effective_pins();
    let left = left_launchers();
    (true, startdrag::on_dock_lists(&pins, &left, &pin))
}

/// An app of the Start panel was dropped on the dock: it is added to the END of the dock's own list (a drop at a chosen place among the
/// icons is not built), unless it is on it already, which is not said. On a worker thread; the island reads the list when it is written.
pub fn pin_start_app(app: rf_win::apps::App, cx: &mut App) {
    pin_start_app_then(app, cx, |_, _| {});
}

/// Same as [`pin_start_app`], invoking `on_done(pinned, cx)` once the write finishes so callers only report success when the pin was
/// actually added.
pub fn pin_start_app_then(app: rf_win::apps::App, cx: &mut App, on_done: impl FnOnce(bool, &mut App) + 'static) {
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply_start_app(&app) }).await;
        let pinned = match done {
            Ok(Changed::Written) => {
                log::info!("dock: an app of the Start panel was added to the dock's own pin list");
                cx.update(reload_islands);
                true
            }
            Ok(Changed::Same) => {
                log::info!("dock: the app dropped on the dock is on the pin list already, or cannot be started again");
                false
            }
            Err(e) => {
                log::warn!("dock: cannot add the dropped app to the pin list: {e:?}");
                false
            }
        };
        let _ = cx.update(|cx| on_done(pinned, cx));
    })
    .detach();
}

/// Removes an app of the Start panel from the dock's own pin list (seeding from the taskbar first if needed).
/// On a worker thread; the islands read the list when it is written.
pub fn unpin_start_app(app: rf_win::apps::App, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply_unpin_start_app(&app) }).await;
        match done {
            Ok(Changed::Written) => {
                log::info!("dock: an app of the Start panel was taken off the dock's own pin list");
                cx.update(reload_islands);
            }
            Ok(Changed::Same) => log::info!("dock: the app to unpin from the dock is not on the pin list"),
            Err(e) => log::warn!("dock: cannot remove the app from the dock's pin list: {e:?}"),
        }
    })
    .detach();
}

/// An app of the middle island was dragged onto the left island: it becomes one of that island's own launchers (its pin moves there,
/// or one is made for a running app). On a worker thread; the islands read the lists when the file is written.
pub fn pin_left_app(app: DockApp, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply_with(|f| f.pin_left_app(&app)) }).await;
        left_done(done, cx);
    })
    .detach();
}

/// A launcher of the left island was dragged to the place of another one there. On a worker thread; the islands read the lists again
/// when this is over, whatever came of it (the island had already shown the new order, as with [`set_order`]).
pub fn move_left(app: DockApp, target: DockApp, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply_with(|f| f.move_left(&app, &target)) }).await;
        match done {
            Ok(Changed::Written) => log::info!("dock: wrote the dragged order of the left island's launchers"),
            Ok(Changed::Same) => log::info!("dock: the dragged order of the left island's launchers needed no change"),
            Err(e) => log::warn!("dock: cannot write the order of the left island's launchers: {e:?}"),
        }
        cx.update(reload_islands);
    })
    .detach();
}

/// A launcher of the left island was dragged onto the middle island: it is a pin there again (at the end). On a worker thread.
pub fn unpin_left_to_middle(app: DockApp, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply_with(|f| f.pin_middle_app(&app)) }).await;
        match done {
            Ok(Changed::Written) => {
                log::info!("dock: a launcher of the left island went back to the middle island");
                let _ = cx.update(reload_islands);
            }
            Ok(Changed::Same) => log::info!("dock: the launcher let go over the middle island is not one of the left island's own"),
            Err(e) => log::warn!("dock: cannot move the launcher to the middle island: {e:?}"),
        }
    })
    .detach();
}

/// Files were dropped on the left island: every shortcut, program and folder among them becomes a launcher there (other files are
/// not launchers and are left out). On a worker thread.
pub fn pin_left_paths(paths: Vec<PathBuf>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx
            .background_executor()
            .spawn(async move {
                let mut last = Ok(Changed::Same);
                for path in paths {
                    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let is_dir = path.is_dir();
                    match add_left_path(&path, is_dir, name) {
                        Ok(Changed::Written) => last = Ok(Changed::Written),
                        Ok(Changed::Same) => {}
                        Err(e) => {
                            if !matches!(last, Ok(Changed::Written)) {
                                last = Err(e);
                            }
                        }
                    }
                }
                last
            })
            .await;
        left_done(done, cx);
    })
    .detach();
}

/// An app of the Start panel was let go over the left island (a packaged app; a classic app arrives as its shortcut file,
/// [`pin_left_paths`]). On a worker thread.
pub fn pin_left_start_app(app: rf_win::apps::App, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx
            .background_executor()
            .spawn(async move {
                use rf_win::dock::startdrag;
                let shortcut = startdrag::shortcut_of(&app);
                let Some(pin) = startdrag::dock_pin_of(&app, shortcut.as_deref()) else { return Ok(Changed::Same) };
                left_pin_added(pin)
            })
            .await;
        left_done(done, cx);
    })
    .detach();
}

fn left_done(done: Result<Changed, ownpins::ChangeError>, cx: &mut gpui::AsyncApp) {
    match done {
        Ok(Changed::Written) => {
            log::info!("dock: the left island got a launcher of its own");
            let _ = cx.update(reload_islands);
        }
        Ok(Changed::Same) => log::info!("dock: what was dropped on the left island is there already, or is nothing that can be started"),
        Err(e) => log::warn!("dock: cannot add what was dropped on the left island: {e:?}"),
    }
}

/// Adds a pin read from a shortcut or an app to the left island's list. Its shortcut is copied into the dock's own folder only when
/// the launcher is new to the dock (a pin the middle island holds moves over with the copy it already has).
fn left_pin_added(pin: PinnedApp) -> Result<Changed, ownpins::ChangeError> {
    let folder = path().and_then(|p| p.parent().map(|d| d.join(COPIES)));
    apply_with(move |f| {
        let mut tried = f.clone();
        if !tried.pin_left(ownpins::OwnPin::from_pinned(&pin)) {
            return false;
        }
        if tried.pins.len() < f.pins.len() {
            *f = tried;
            return true;
        }
        let own = match &folder {
            Some(dir) => rf_win::dock::startdrag::localized(pin, dir),
            None => pin,
        };
        f.pin_left(ownpins::OwnPin::from_pinned(&own))
    })
}

/// Makes a launcher of the left island from a dropped file: a shortcut as the taskbar's pins are read (its program and
/// AppUserModelID are what a running window is matched by, so the launcher shows that its app runs and a click brings the window
/// instead of starting a second copy), a program, or a folder (opened in rustyfiles). Any other file changes nothing.
fn add_left_path(path: &std::path::Path, is_dir: bool, name: String) -> Result<Changed, ownpins::ChangeError> {
    let is_link = !is_dir && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    if is_link {
        let (link, shown) = (path.to_path_buf(), name.clone());
        let read = rf_win::sta::call(std::time::Duration::from_secs(15), move || rf_win::dock::pins::pinned_from_shortcut(&link, &shown)).flatten();
        if let Some(pin) = read {
            return left_pin_added(pin);
        }
    }
    match desktop_path_pin(path, is_dir, name)? {
        Some(pin) => apply_with(|f| f.pin_left(pin)),
        None => Ok(Changed::Same),
    }
}

/// Pins a desktop virtual icon (e.g. This PC, Recycle Bin, User Files, Control Panel, Network) to the dock's pin list.
pub fn pin_desktop_virtual(kind: rf_core::desktop::virtuals::VirtualKind, name: String, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply_desktop_virtual(kind, name) }).await;
        match done {
            Ok(Changed::Written) => {
                log::info!("dock: pinned {kind:?} to the dock's own pin list");
                cx.update(reload_islands);
            }
            Ok(Changed::Same) => log::info!("dock: {kind:?} is already pinned on the dock"),
            Err(e) => log::warn!("dock: cannot pin {kind:?} to the dock: {e:?}"),
        }
    })
    .detach();
}

/// Pins a desktop shortcut (`.lnk`), executable (`.exe`), or folder to the dock's pin list.
pub fn pin_desktop_path(path: PathBuf, is_dir: bool, name: String, cx: &mut App) {
    cx.spawn(async move |cx| {
        let done = cx.background_executor().spawn(async move { apply_desktop_path(&path, is_dir, name) }).await;
        match done {
            Ok(Changed::Written) => {
                log::info!("dock: pinned desktop item to the dock's own pin list");
                cx.update(reload_islands);
            }
            Ok(Changed::Same) => log::info!("dock: desktop item is already pinned on the dock or cannot be pinned"),
            Err(e) => log::warn!("dock: cannot pin desktop item to the dock: {e:?}"),
        }
    })
    .detach();
}

fn windows_root() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
}

fn apply_desktop_virtual(kind: rf_core::desktop::virtuals::VirtualKind, name: String) -> Result<Changed, ownpins::ChangeError> {
    use ownpins::{IconRec, LaunchRec, OwnPin};
    use rf_core::desktop::virtuals::VirtualKind;
    let parsing = kind.parsing_name();
    let launch = match kind {
        VirtualKind::ControlPanel => LaunchRec::Exe { path: windows_root().join("System32").join("control.exe"), args: String::new() },
        VirtualKind::UserFiles => {
            let exe = std::env::current_exe().map_err(|e| ownpins::ChangeError::Disk(e.to_string()))?;
            let args = rf_win::desktop::items::profile_dir()
                .map(|p| format!("\"{}\"", p.display()))
                .unwrap_or_else(|| parsing.clone());
            LaunchRec::Exe { path: exe, args }
        }
        VirtualKind::Network => LaunchRec::Exe { path: windows_root().join("explorer.exe"), args: parsing.clone() },
        VirtualKind::ThisPc | VirtualKind::RecycleBin => {
            let exe = std::env::current_exe().map_err(|e| ownpins::ChangeError::Disk(e.to_string()))?;
            LaunchRec::Exe { path: exe, args: parsing.clone() }
        }
    };
    let pin = OwnPin {
        name,
        aumid: Some(format!("rustyfiles:virtual:{}", parsing.to_lowercase())),
        exe: None,
        launch,
        icon: IconRec::Shell { name: parsing },
        screen: None,
    };
    apply_with(|f| f.pin_custom(pin))
}

fn apply_desktop_path(path: &std::path::Path, is_dir: bool, name: String) -> Result<Changed, ownpins::ChangeError> {
    match desktop_path_pin(path, is_dir, name)? {
        Some(pin) => apply_with(|f| f.pin_custom(pin)),
        None => Ok(Changed::Same),
    }
}

/// The pin a shortcut (`.lnk` or `.url`), a program (`.exe`) or a folder makes; `None` for any other file. A shortcut is copied into
/// the dock's own folder here.
fn desktop_path_pin(path: &std::path::Path, is_dir: bool, name: String) -> Result<Option<ownpins::OwnPin>, ownpins::ChangeError> {
    use ownpins::{IconRec, LaunchRec, OwnPin};
    if is_dir {
        let exe = std::env::current_exe().map_err(|e| ownpins::ChangeError::Disk(e.to_string()))?;
        let pin = OwnPin {
            name,
            aumid: Some(format!("rustyfiles:folder:{}", path.to_string_lossy().to_lowercase())),
            exe: None,
            launch: LaunchRec::Exe { path: exe, args: format!("\"{}\"", path.display()) },
            icon: IconRec::File { path: path.to_path_buf() },
            screen: None,
        };
        return Ok(Some(pin));
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ext == "lnk" || ext == "url" {
        // The shortcut is read the way the taskbar pins are read (issue 3843). The pin keeps the program and the app id it
        // starts with and the icon location the shortcut names. Saved without them its running window had nothing to match
        // and stood beside the pin as a second icon.
        if let Some(parsed) = rf_win::dock::pins::pinned_from_shortcut(path, &name) {
            let Some(cfg_path) = self::path() else { return Err(ownpins::ChangeError::Disk("no config folder".into())) };
            let copies = cfg_path.parent().map(|d| d.join(COPIES));
            let pinned = match copies.as_deref() {
                Some(dir) => rf_win::dock::startdrag::localized(parsed, dir),
                None => parsed,
            };
            return Ok(Some(OwnPin::from_pinned(&pinned)));
        }
        if ext == "url" {
            return Ok(None);
        }
        // A shortcut that names no program and no app id still starts what it points at. It stays a plain launcher.
        let Some(cfg_path) = self::path() else { return Err(ownpins::ChangeError::Disk("no config folder".into())) };
        let copies = cfg_path.parent().map(|d| d.join(COPIES));
        let target = copies.as_deref().and_then(|dir| copy_shortcut(path, dir)).unwrap_or_else(|| path.to_path_buf());
        let pin = OwnPin {
            name,
            aumid: None,
            exe: None,
            launch: LaunchRec::Link { path: target.clone() },
            icon: IconRec::File { path: target },
            screen: None,
        };
        return Ok(Some(pin));
    }
    if ext == "exe" {
        let pin = OwnPin {
            name,
            aumid: None,
            exe: Some(path.to_string_lossy().to_lowercase()),
            launch: LaunchRec::Exe { path: path.to_path_buf(), args: String::new() },
            icon: IconRec::File { path: path.to_path_buf() },
            screen: None,
        };
        return Ok(Some(pin));
    }
    Ok(None)
}

fn apply_start_app(app: &rf_win::apps::App) -> Result<Changed, ownpins::ChangeError> {
    use rf_win::dock::startdrag;
    let Some(path) = path() else { return Err(ownpins::ChangeError::Disk("no config folder".into())) };
    // (the shortcut and the shell are asked for before the file is touched; an app that cannot be pinned changes nothing)
    let shortcut = startdrag::shortcut_of(app);
    let Some(pin) = startdrag::dock_pin_of(app, shortcut.as_deref()) else { return Ok(Changed::Same) };
    let folder = path.parent().map(|d| d.join(COPIES));
    let copy_links = {
        let folder = folder.clone();
        move |pins: Vec<PinnedApp>| match folder {
            Some(dir) => ownpins::localize_links(pins, |f| copy_shortcut(f, &dir)),
            None => pins,
        }
    };
    // (the app's own shortcut is copied into the dock's folder only once it is known to be added, and never over a file that is there)
    ownpins::change(&path, read_taskbar_for_seed, copy_links, |f| {
        startdrag::add_to_dock(f, &pin, |p| match &folder {
            Some(dir) => startdrag::localized(p, dir),
            None => p,
        })
    })
}

fn apply_unpin_start_app(app: &rf_win::apps::App) -> Result<Changed, ownpins::ChangeError> {
    use rf_win::dock::startdrag;
    let shortcut = startdrag::shortcut_of(app);
    let Some(pin) = startdrag::dock_pin_of(app, shortcut.as_deref()) else { return Ok(Changed::Same) };
    apply_with(|f| startdrag::remove_from_dock(f, &pin))
}

fn apply(app: &DockApp, pin: bool, keep_screen: bool) -> Result<Changed, ownpins::ChangeError> {
    apply_with(|f| if pin { pin_from_menu(f, app, keep_screen, |p| p.exists()) } else { f.unpin(app) })
}

/// "Pin to the dock" and "pin to every screen" of the app's menu: pinned from there it is every dock's, and a pin that was one
/// screen's is every dock's again. Not with the pins on the main screen only (`keep_screen`, issue 1644): the screens show nowhere
/// then, so an app that looks unpinned on another monitor's dock may have a screen (a launcher of the left island, running there),
/// and taking it away would be a change nobody sees. It is only pinned when it is not on the dock yet.
fn pin_from_menu(f: &mut ownpins::PinFile, app: &DockApp, keep_screen: bool, exists: impl Fn(&std::path::Path) -> bool) -> bool {
    if keep_screen { f.pin_with(app, exists) } else { f.pin_on(app, None, exists) }
}

fn apply_with(edit: impl FnOnce(&mut ownpins::PinFile) -> bool) -> Result<Changed, ownpins::ChangeError> {
    let Some(path) = path() else { return Err(ownpins::ChangeError::Disk("no config folder".into())) };
    // (the taskbar's pins are asked for only when the list has not been seeded yet; their shortcuts are copied into the dock's own
    // folder only after the change is known to be made, so that the list does not depend on Windows' pin folder any more and a change
    // that changes nothing leaves nothing behind)
    let folder = path.parent().map(|d| d.join(COPIES));
    let copy_links = move |pins: Vec<PinnedApp>| match folder {
        Some(dir) => ownpins::localize_links(pins, |f| copy_shortcut(f, &dir)),
        None => pins,
    };
    ownpins::change(&path, read_taskbar_for_seed, copy_links, edit)
}

/// How many times [`read_taskbar_for_seed`] asks the shell for the taskbar's pins before giving up (issue 3459).
const SEED_ATTEMPTS: usize = 3;
/// Pause between shell read attempts when the shell did not answer in time (issue 3459).
const SEED_RETRY_PAUSE: std::time::Duration = std::time::Duration::from_secs(1);

/// Calls `attempt` up to `attempts` times, running `pause` with the 1-based failed attempt number between tries, and returns the
/// first `Some` or `None` once every attempt gives `None`.
fn retry_attempts<T>(attempts: usize, mut attempt: impl FnMut() -> Option<T>, mut pause: impl FnMut(usize)) -> Option<T> {
    for n in 1..=attempts {
        if let Some(value) = attempt() {
            return Some(value);
        }
        if n < attempts {
            pause(n);
        }
    }
    None
}

/// The taskbar's pins for the seeding, `None` when the read cannot be believed: the shell did not answer, or it answered "no pins" while
/// the pin folder could not be listed or held shortcuts that could not be read (an empty answer like that would make an empty list the
/// dock's list for good). Shortcuts that still cannot be read when the folder is looked at again a second later are broken: they are
/// left out and the answer is believed.
fn read_taskbar_for_seed() -> Option<Vec<PinnedApp>> {
    use rf_win::dock::pins;
    // the shortcuts that could not be read at the look before, when there was one
    let mut unreadable_before: Option<Vec<String>> = None;
    loop {
        // (each outcome leaves a line: issue 1336, a Dock that began with only the Recycle Bin and Downloads left nothing in the log to
        // tell why; issue 3459, a single 15 s STA timeout left dock-pins.json unseeded until the user pinned again, so retry briefly)
        let Some(reports) = retry_attempts(
            SEED_ATTEMPTS,
            || rf_win::sta::call(std::time::Duration::from_secs(15), || pins::inspect_pins(&pins::RealDisk)),
            |attempt| {
                log::warn!("dock: the shell did not answer with the taskbar's pins in time (attempt {attempt}/{SEED_ATTEMPTS}); retrying");
                std::thread::sleep(SEED_RETRY_PAUSE);
            },
        ) else {
            log::warn!("dock: the shell did not answer with the taskbar's pins in time; nothing is seeded now");
            return None;
        };
        let apps: Vec<PinnedApp> = reports.iter().filter_map(|r| r.app.clone()).collect();
        if !apps.is_empty() {
            log::info!("dock: {} of the taskbar's {} pins are copied to the Dock", apps.len(), reports.len());
            return Some(apps);
        }
        let listed = match pins::pin_folder() {
            Some(dir) => match std::fs::read_dir(&dir) {
                Ok(_) => true,
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            },
            None => false,
        };
        let unreadable: Vec<String> = reports.iter().filter(|r| r.unreadable()).map(|r| r.file.clone()).collect();
        if ownpins::empty_read_is_believable(listed, unreadable.len()) {
            log::info!("dock: the taskbar has no pins that are apps ({} entries, folder listed: {listed}); the Dock begins with its places only", reports.len());
            return Some(apps);
        }
        // (a shortcut that still cannot be read a moment later is broken, not held: it is left out, as it is beside other pins. Without
        // this one broken shortcut and no other pin made every "Pin to the dock" fail for good - Discord, 1.3.4-beta.3)
        if listed && let Some(before) = &unreadable_before {
            if ownpins::unreadable_lasts(before, &unreadable) {
                log::warn!("dock: {} of the taskbar's shortcuts cannot be read twice in a row ({}); they are left out and the Dock begins with its places only", unreadable.len(), unreadable.join(", "));
                return Some(apps);
            }
        }
        if !listed || unreadable_before.is_some() {
            log::warn!("dock: the taskbar's pins came back empty but could not be read properly (folder listed: {listed}, unreadable shortcuts: {}); nothing is seeded", unreadable.len());
            return None;
        }
        unreadable_before = Some(unreadable);
        std::thread::sleep(SEED_RETRY_PAUSE);
    }
}

/// The folder next to the pin file that holds the copies of the shortcuts of the taskbar's pins.
const COPIES: &str = "dock-pins";

/// Copies one of Windows' pin shortcuts (read only) into the dock's own folder, under a free name when that name is taken:
/// a copy never replaces a file that is there (it may be another pin's own shortcut). `None` when it cannot be copied.
fn copy_shortcut(from: &std::path::Path, dir: &std::path::Path) -> Option<PathBuf> {
    rf_win::dock::startdrag::copy_link_unique(from, dir)
}

#[cfg(test)]
mod tests {
    use super::{copy_shortcut, dock_of, pin_from_menu, retry_attempts};

    #[test]
    fn pin_to_the_dock_takes_no_screen_away_while_the_pins_are_on_the_main_screen_only() {
        use rf_win::dock::ownpins::PinFile;
        use rf_win::dock::{DockApp, IconSource, Launch};
        // a launcher of the left island, given to a side screen: with the setting on its app, running there, looks like any running
        // app and its menu offers "pin to the dock"
        let tool = r"c:\apps\tool.exe";
        let app = DockApp { key: tool.into(), name: "Tool".into(), pinned: false, launch: Some(Launch::Exe { path: tool.into(), args: String::new() }), icon: IconSource::Window(1), windows: vec![1], active: false };
        let mut f = PinFile { seeded: true, ..PinFile::default() };
        assert!(f.pin_left_app(&app) && f.pin_on(&app, Some("side".into()), |_| true));
        assert!(!pin_from_menu(&mut f, &app, true, |_| true), "it is on the dock: nothing changes");
        assert_eq!(f.left[0].screen.as_deref(), Some("side"));
        // with the setting off the same row makes it every dock's, as "pin to every screen" does
        assert!(pin_from_menu(&mut f, &app, false, |_| true));
        assert_eq!(f.left[0].screen, None);
    }

    #[test]
    fn a_pin_of_one_screen_is_on_that_screens_dock_or_on_the_main_one() {
        use rf_win::desktop::monitors::MonitorInfo;
        let monitor = |key: &str, name: &str, primary: bool| MonitorInfo { device_key: key.into(), adapter_name: name.into(), rect: Default::default(), work: Default::default(), primary, dpi: 96, scale_percent: 100 };
        let monitors = [monitor("main", r"\\.\DISPLAY1", true), monitor("left", r"\\.\DISPLAY2", false)];
        let docks = [r"\\.\DISPLAY2".to_string()];
        assert_eq!(dock_of("left", &monitors, &docks).as_deref(), Some(r"\\.\DISPLAY2"));
        // the main screen's pin, an unplugged screen's, and any screen's while the other monitors have no dock: the main dock
        assert_eq!(dock_of("main", &monitors, &docks), None);
        assert_eq!(dock_of("gone", &monitors, &docks), None);
        assert_eq!(dock_of("left", &monitors, &[]), None);
        // plugged in again under another name, the monitor is the same one: the pin is on its dock
        let again = [monitor("main", r"\\.\DISPLAY1", true), monitor("left", r"\\.\DISPLAY5", false)];
        assert_eq!(dock_of("left", &again, &[r"\\.\DISPLAY5".to_string()]).as_deref(), Some(r"\\.\DISPLAY5"));
        // another monitor made the main one: the pins follow their monitors. The old main one has a dock of its own now and its
        // pins are there; the new main one's are on the main dock
        let swapped = [monitor("main", r"\\.\DISPLAY1", false), monitor("left", r"\\.\DISPLAY2", true)];
        let docks = [r"\\.\DISPLAY1".to_string()];
        assert_eq!(dock_of("main", &swapped, &docks).as_deref(), Some(r"\\.\DISPLAY1"));
        assert_eq!(dock_of("left", &swapped, &docks), None);
    }

    #[test]
    fn the_pins_read_once_are_sorted_for_the_docks_there_are_and_a_failed_list_changes_nothing() {
        use rf_win::desktop::monitors::MonitorInfo;
        use rf_win::dock::{IconSource, Launch, PinnedApp};
        let monitor = |key: &str, name: &str, primary: bool| MonitorInfo { device_key: key.into(), adapter_name: name.into(), rect: Default::default(), work: Default::default(), primary, dpi: 96, scale_percent: 100 };
        let pin = |id: &str| PinnedApp { name: id.into(), aumid: Some(id.into()), exe: None, launch: Launch::Packaged(id.into()), icon: IconSource::Packaged(id.into()) };
        let given = vec![(pin("a"), "left".to_string()), (pin("b"), "right".to_string()), (pin("c"), "main".to_string())];
        let monitors = [monitor("main", r"\\.\DISPLAY1", true), monitor("left", r"\\.\DISPLAY2", false), monitor("right", r"\\.\DISPLAY3", false)];
        let docks_of = |sorted: Vec<(PinnedApp, Option<String>)>| sorted.into_iter().map(|(_, dock)| dock).collect::<Vec<_>>();
        let (two, three) = (Some(r"\\.\DISPLAY2".to_string()), Some(r"\\.\DISPLAY3".to_string()));
        let mut last = Vec::new();
        // read while only the main dock was there (the other monitors came on late): every pin is on it
        assert_eq!(docks_of(super::sorted(given.clone(), &monitors, &[], &mut last)), [None, None, None]);
        // the other docks open, and no read of the file comes after: the same pins are sorted for them, each on its dock
        let docks = [r"\\.\DISPLAY2".to_string(), r"\\.\DISPLAY3".to_string()];
        assert_eq!(docks_of(super::sorted(given.clone(), &monitors, &docks, &mut last)), [two.clone(), three.clone(), None]);
        // the system lists no monitor for a moment, or not all: the docks are open, their pins stay where they are
        assert_eq!(docks_of(super::sorted(given.clone(), &[], &docks, &mut last)), [two.clone(), three.clone(), None]);
        assert_eq!(docks_of(super::sorted(given.clone(), &monitors[..2], &docks, &mut last)), [two.clone(), three, None]);
        // a monitor that is gone with its dock closed is no failed list: its pins are on the main dock
        assert_eq!(docks_of(super::sorted(given, &monitors[..2], &docks[..1], &mut last)), [two, None, None]);
    }

    #[test]
    fn a_shortcut_is_copied_beside_the_pin_file_and_the_original_is_left_alone() {
        let dir = std::env::temp_dir().join(format!("rf-dockpins-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let original = dir.join("Original.lnk");
        std::fs::write(&original, b"link bytes").unwrap();
        let copies = dir.join("dock-pins");
        let copy = copy_shortcut(&original, &copies).unwrap();
        assert_eq!(copy, copies.join("Original.lnk"));
        assert_eq!(std::fs::read(&copy).unwrap(), b"link bytes");
        assert_eq!(std::fs::read(&original).unwrap(), b"link bytes", "the original is untouched");
        assert!(copy_shortcut(&dir.join("missing.lnk"), &copies).is_none(), "a shortcut that is not there gives no copy");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_same_named_shortcut_does_not_replace_the_copy_that_is_there() {
        let dir = std::env::temp_dir().join(format!("rf-dockpins-copy-same-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = dir.join("one");
        let second = dir.join("two");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        std::fs::write(first.join("App.lnk"), b"first pin").unwrap();
        std::fs::write(second.join("App.lnk"), b"second pin").unwrap();
        let copies = dir.join("dock-pins");
        let first_copy = copy_shortcut(&first.join("App.lnk"), &copies).unwrap();
        let second_copy = copy_shortcut(&second.join("App.lnk"), &copies).unwrap();
        assert_eq!(first_copy, copies.join("App.lnk"));
        assert_eq!(second_copy, copies.join("App (2).lnk"));
        assert_eq!(std::fs::read(&first_copy).unwrap(), b"first pin", "the copy that was there is untouched");
        assert_eq!(std::fs::read(&second_copy).unwrap(), b"second pin");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retry_attempts_stops_on_success_and_only_pauses_between_failures() {
        let mut calls = 0usize;
        let mut pauses = Vec::new();
        let got = retry_attempts(
            3,
            || {
                calls += 1;
                Some(42)
            },
            |n| pauses.push(n),
        );
        assert_eq!(got, Some(42));
        assert_eq!(calls, 1, "a first-try answer does not retry");
        assert!(pauses.is_empty(), "a first-try answer does not pause");

        let mut calls = 0usize;
        let mut pauses = Vec::new();
        let got = retry_attempts(
            3,
            || {
                calls += 1;
                (calls == 2).then_some(7)
            },
            |n| pauses.push(n),
        );
        assert_eq!(got, Some(7));
        assert_eq!(calls, 2, "stops as soon as an attempt answers");
        assert_eq!(pauses, vec![1], "pauses once after the timed-out first attempt");

        let mut calls = 0usize;
        let mut pauses = Vec::new();
        let got: Option<i32> = retry_attempts(
            3,
            || {
                calls += 1;
                None
            },
            |n| pauses.push(n),
        );
        assert_eq!(got, None);
        assert_eq!(calls, 3, "tries up to the limit before giving up");
        assert_eq!(pauses, vec![1, 2], "does not pause after the last failed attempt");

        let mut calls = 0usize;
        let mut pauses = Vec::new();
        let got: Option<i32> = retry_attempts(
            0,
            || {
                calls += 1;
                Some(1)
            },
            |n| pauses.push(n),
        );
        assert_eq!(got, None);
        assert_eq!(calls, 0);
        assert!(pauses.is_empty());
    }
}
