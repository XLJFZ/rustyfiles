//! The dock's app menu (shell plan increment B8): what a right click on an app's icon offers, in which order, how the keyboard moves
//! through it and how tall it is. Pure: the facts about the app are arguments. The app side (`rf-app/src/dock/app_menu.rs`) draws it.
//!
//! TOP TO BOTTOM, like the taskbar's jump list: the sections the app's jump list has (Tasks, the app's own categories, Pinned, Recent
//! or Frequent; the source orders and names them), then the FIXED part: the app's name (starts a new instance), "pin to the dock" or
//! "remove from the dock" (the dock's own pin list, never Windows'), and, for a running app, "close the window" (one window) or "close
//! all windows (n)".
//!
//! The menu opens at once with the fixed part; the sections are read on a worker thread and appear when they arrive
//! ([`Menu::set_sections`]). A highlighted row stays highlighted when they do.

/// A row of the fixed part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fixed {
    /// The app's name: starts a new instance.
    Open,
    /// Start a new instance as administrator (Windows asks for consent). Issue 29: "the most useful add Properties or insta
    /// button - open file directory and open with admin rights", with Windows' own menu of a taskbar icon as the picture.
    RunAsAdmin,
    /// Open the folder the program is in, with the program selected (a shortcut's target, as its Properties page's button does).
    OpenLocation,
    /// Pin the app to the dock.
    Pin,
    /// Take the app off the dock.
    Unpin,
    /// Give the app's pin to the dock of the screen the menu is on, and to no other; an app that is not pinned is pinned there.
    PinHere,
    /// Give a pin that is one screen's back to every dock.
    PinEverywhere,
    /// Pin the app in rustyfiles' Start (issue 174: an app pinned from the dock did not show in Start).
    PinStart,
    /// Take the app off rustyfiles' Start.
    UnpinStart,
    /// Take an idle app out of the dock's recent apps list (issue 6561).
    RemoveRecent,
    /// Windows' own Properties of the shortcut or the program.
    Properties,
    /// "Open on monitor N". A running app: its window (the one used last) is moved to the monitor of this number and brought
    /// forward. An app with no window: it is started, and its new window is moved there when it shows (`winmove`).
    MoveToMonitor(u32),
    /// Bring the app's window inside the work area of the monitor it is on (`winmove::fitted_rect`).
    FitToScreen,
    /// Ask the app's one window to close.
    CloseWindow,
    /// Ask all of the app's windows (the count) to close.
    CloseAll(usize),
    /// End the app's processes without asking them (Windows' "End task"): for a program that does not answer its close button.
    EndTask,
}

/// Which fixed rows an app gets. `can_start`: the app can be started (it has a launch command); `can_pin`: it can be put on the dock's
/// pin list (the same condition for an app that is not pinned yet); `pinned`: it is on the list; `windows`: how many windows it has;
/// `can_end`: there is a process of its own to end (`winops::end_targets`: not the shell's, not the host of every Store app).
///
/// `on_disk`: the app is started from a file (a shortcut or a program, `model::Launch::file`), not a packaged app: only then are
/// there a folder to show and Properties to open. A packaged app can still be started as administrator through its place in
/// "All apps" (issue 8108: Notepad had no such row in the Dock while the Start panel offered one). The order follows Windows' own menu of a
/// taskbar icon (open, as administrator, the pin, properties), with the folder beside the two ways to start.
///
/// "End task" stands right above the close row, as in Windows 11: the last row is the easiest to hit and "Close window" is the one
/// people reach for, while "End task" loses unsaved work (issue 7135).
pub fn fixed_rows(can_start: bool, on_disk: bool, can_pin: bool, pinned: bool, windows: usize, can_end: bool) -> Vec<Fixed> {
    let mut rows = Vec::new();
    if can_start {
        rows.push(Fixed::Open);
    }
    if can_start {
        rows.push(Fixed::RunAsAdmin);
    }
    if on_disk {
        rows.push(Fixed::OpenLocation);
    }
    if pinned {
        rows.push(Fixed::Unpin);
    } else if can_pin {
        rows.push(Fixed::Pin);
    }
    if on_disk {
        rows.push(Fixed::Properties);
    }
    if windows > 0 && can_end {
        rows.push(Fixed::EndTask);
    }
    match windows {
        0 => {}
        1 => rows.push(Fixed::CloseWindow),
        n => rows.push(Fixed::CloseAll(n)),
    }
    rows
}

/// The fixed rows with "Remove from recent apps" put in right after the dock's pin row when `recent` is true (issue 6561).
pub fn with_recent_row(mut rows: Vec<Fixed>, recent: bool) -> Vec<Fixed> {
    if !recent {
        return rows;
    }
    let at = rows.iter().position(|r| matches!(r, Fixed::Pin | Fixed::Unpin)).or_else(|| rows.iter().position(|r| matches!(r, Fixed::Open)));
    rows.insert(at.map_or(0, |i| i + 1), Fixed::RemoveRecent);
    rows
}

/// The fixed rows with Start's pin row put in, under the dock's own pin row (or under the first row when there is none). `start`:
/// whether the app is pinned in rustyfiles' Start; `None` when it cannot be (Windows' own Start is in use, or the app is not in
/// "All apps").
pub fn with_start_row(mut rows: Vec<Fixed>, start: Option<bool>) -> Vec<Fixed> {
    let Some(pinned) = start else { return rows };
    let row = if pinned { Fixed::UnpinStart } else { Fixed::PinStart };
    let at = rows.iter().position(|r| matches!(r, Fixed::Pin | Fixed::Unpin)).or_else(|| rows.iter().position(|r| matches!(r, Fixed::Open)));
    rows.insert(at.map_or(0, |i| i + 1), row);
    rows
}

/// The fixed rows with the row for this dock's screen put in, with the dock's own pin row: under "pin to the dock", above "remove
/// from the dock". `here`: whether the app's pin is this screen's only ("pin to every screen" is offered) or not ("pin to this
/// screen only"); `None` when there is nothing to choose (one dock). No row for an app that cannot be pinned.
pub fn with_screen_row(mut rows: Vec<Fixed>, here: Option<bool>) -> Vec<Fixed> {
    let Some(here) = here else { return rows };
    let row = if here { Fixed::PinEverywhere } else { Fixed::PinHere };
    if let Some(at) = rows.iter().position(|r| matches!(r, Fixed::Pin | Fixed::Unpin)) {
        let at = if rows[at] == Fixed::Pin { at + 1 } else { at };
        rows.insert(at, row);
    }
    rows
}

/// The fixed rows with the rows for a monitor put in. `monitors`: the numbers to offer (none with one monitor).
/// * An app with a window (a close row is there): one "open on monitor N" for every monitor the window is not on, and "fit to the
///   screen", before "End task" and the close rows.
/// * An app with no window that can be started: one "open on monitor N" for every monitor, after everything else: a start with a
///   place. (The caller offers none for an app whose window could not be told from others: `winmove::program_of`.)
pub fn with_window_rows(mut rows: Vec<Fixed>, monitors: &[u32]) -> Vec<Fixed> {
    let on_monitors = monitors.iter().map(|n| Fixed::MoveToMonitor(*n));
    match rows.iter().position(|r| matches!(r, Fixed::EndTask | Fixed::CloseWindow | Fixed::CloseAll(_))) {
        Some(at) => {
            rows.splice(at..at, on_monitors.chain(std::iter::once(Fixed::FitToScreen)));
        }
        None if rows.contains(&Fixed::Open) => rows.extend(on_monitors),
        None => {}
    }
    rows
}

/// A fixed row the user can take out of the menu (Settings > Dock, `dock_app_menu_hidden`). Two rows that stand in the same place (pin
/// and remove, close one and close all) are one choice. The app's name is not among them: it is what says whose menu this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hideable {
    RunAsAdmin,
    OpenLocation,
    DockPin,
    StartPin,
    Properties,
    Monitor,
    Fit,
    Close,
    EndTask,
}

impl Hideable {
    /// In the menu's order.
    pub const ALL: [Hideable; 9] = [
        Hideable::RunAsAdmin,
        Hideable::OpenLocation,
        Hideable::DockPin,
        Hideable::StartPin,
        Hideable::Properties,
        Hideable::Monitor,
        Hideable::Fit,
        Hideable::EndTask,
        Hideable::Close,
    ];

    /// Its name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Hideable::RunAsAdmin => "admin",
            Hideable::OpenLocation => "location",
            Hideable::DockPin => "dock_pin",
            Hideable::StartPin => "start_pin",
            Hideable::Properties => "properties",
            Hideable::Monitor => "monitor",
            Hideable::Fit => "fit",
            Hideable::Close => "close",
            Hideable::EndTask => "end_task",
        }
    }

    /// The choice a row belongs to; `None` for the app's name, which always stays.
    pub fn of(row: Fixed) -> Option<Hideable> {
        match row {
            Fixed::Open => None,
            Fixed::RunAsAdmin => Some(Hideable::RunAsAdmin),
            Fixed::OpenLocation => Some(Hideable::OpenLocation),
            Fixed::Pin | Fixed::Unpin | Fixed::PinHere | Fixed::PinEverywhere => Some(Hideable::DockPin),
            Fixed::PinStart | Fixed::UnpinStart => Some(Hideable::StartPin),
            Fixed::RemoveRecent => None,
            Fixed::Properties => Some(Hideable::Properties),
            Fixed::MoveToMonitor(_) => Some(Hideable::Monitor),
            Fixed::FitToScreen => Some(Hideable::Fit),
            Fixed::CloseWindow | Fixed::CloseAll(_) => Some(Hideable::Close),
            Fixed::EndTask => Some(Hideable::EndTask),
        }
    }
}

/// The fixed rows without the ones the user hid (`hidden`: names of [`Hideable::key`]; one this version does not know hides nothing).
/// Goes LAST, after [`with_start_row`] and [`with_window_rows`]: those find their place by the pin and close rows, hidden or not.
/// An app with no name row (it cannot be started) may have only hidden rows: it keeps them all, as an empty menu says nothing.
pub fn without_hidden(rows: Vec<Fixed>, hidden: &[String]) -> Vec<Fixed> {
    let is_hidden = |row: Fixed| Hideable::of(row).is_some_and(|h| hidden.iter().any(|k| k == h.key()));
    let shown: Vec<Fixed> = rows.iter().copied().filter(|r| !is_hidden(*r)).collect();
    if shown.is_empty() { rows } else { shown }
}

/// The settings' list of hidden rows with `row` hidden or shown again: each name once, in the menu's order; a name this version does
/// not know is kept at the end.
pub fn with_hidden(list: &[String], row: Hideable, hide: bool) -> Vec<String> {
    let order = |k: &str| Hideable::ALL.iter().position(|h| h.key() == k).unwrap_or(usize::MAX);
    let mut out: Vec<String> = list.iter().filter(|k| k.as_str() != row.key()).cloned().collect();
    if hide {
        out.push(row.key().to_string());
    }
    out.sort_by_key(|k| order(k));
    out.dedup();
    out
}

/// One row of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowId {
    /// Entry `.1` of section `.0` of the jump list.
    Entry(usize, usize),
    Fixed(Fixed),
}

/// What one jump-list section looks like to the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub titled: bool,
    pub entries: usize,
}

/// A thing in the menu's column, top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// The title of section `.0`.
    Header(usize),
    Row(RowId),
    Separator,
}

pub const WIDTH: f32 = 272.0;
pub const ROW_H: f32 = 32.0;
pub const HEADER_H: f32 = 26.0;
pub const SEPARATOR_H: f32 = 9.0;
/// Space inside the menu's edge.
pub const PAD: f32 = 6.0;

/// Most lines one section of the jump list shows (a long Recent list is cut here, as the taskbar's is).
pub const MAX_ENTRIES: usize = 10;

/// How many lines of each section the menu shows (same order and length as `sections`, a count may be 0): at most [`MAX_ENTRIES`] of a
/// section, and fewer when the whole menu would be taller than `room` (logical px; the room above the dock). Lines are dropped from the
/// END of the LAST section first (the least important: Recent comes after Tasks), so the fixed part is never cut off and the keyboard
/// never moves onto a row that is not on the screen.
pub fn fit_entries(sections: &[Shape], fixed: &[Fixed], room: f32) -> Vec<usize> {
    let mut counts: Vec<usize> = sections.iter().map(|s| s.entries.min(MAX_ENTRIES)).collect();
    let height = |counts: &[usize]| {
        let mut m = Menu::new(fixed.to_vec());
        m.set_sections(sections.iter().zip(counts).map(|(s, &n)| Shape { titled: s.titled, entries: n }).collect());
        m.height()
    };
    while height(&counts) > room {
        match counts.iter().rposition(|&n| n > 0) {
            Some(i) => counts[i] -= 1,
            None => break,
        }
    }
    counts
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    shapes: Vec<Shape>,
    fixed: Vec<Fixed>,
    hi: Option<RowId>,
}

impl Menu {
    /// A menu with the fixed part only (the sections have not arrived).
    pub fn new(fixed: Vec<Fixed>) -> Menu {
        Menu { shapes: Vec::new(), fixed, hi: None }
    }

    /// The sections arrived. Empty ones are the caller's to leave out. A highlighted fixed row stays highlighted; one in a section
    /// that was replaced does not (there was none the first time they arrived).
    pub fn set_sections(&mut self, shapes: Vec<Shape>) {
        self.shapes = shapes.into_iter().filter(|s| s.entries > 0).collect();
        if matches!(self.hi, Some(RowId::Entry(..))) {
            self.hi = None;
        }
    }

    pub fn fixed(&self) -> &[Fixed] {
        &self.fixed
    }

    pub fn sections(&self) -> usize {
        self.shapes.len()
    }

    /// The highlighted row, if the keyboard or the pointer has chosen one.
    pub fn highlighted(&self) -> Option<RowId> {
        self.hi
    }

    /// Every row the keyboard can reach, top to bottom.
    pub fn rows(&self) -> Vec<RowId> {
        let mut rows = Vec::new();
        for (s, shape) in self.shapes.iter().enumerate() {
            rows.extend((0..shape.entries).map(|e| RowId::Entry(s, e)));
        }
        rows.extend(self.fixed.iter().map(|f| RowId::Fixed(*f)));
        rows
    }

    /// The column, top to bottom: each section (its header when it has a title, its rows), a separator between sections and before the
    /// fixed part, the fixed rows.
    pub fn items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        for (s, shape) in self.shapes.iter().enumerate() {
            if s > 0 {
                items.push(Item::Separator);
            }
            if shape.titled {
                items.push(Item::Header(s));
            }
            items.extend((0..shape.entries).map(|e| Item::Row(RowId::Entry(s, e))));
        }
        if !self.shapes.is_empty() && !self.fixed.is_empty() {
            items.push(Item::Separator);
        }
        items.extend(self.fixed.iter().map(|f| Item::Row(RowId::Fixed(*f))));
        items
    }

    /// The menu's height, logical px.
    pub fn height(&self) -> f32 {
        2.0 * PAD
            + self
                .items()
                .iter()
                .map(|i| match i {
                    Item::Header(_) => HEADER_H,
                    Item::Row(_) => ROW_H,
                    Item::Separator => SEPARATOR_H,
                })
                .sum::<f32>()
    }

    /// Down (`1`) or up (`-1`) one row, wrapping round; from nothing, down chooses the first row and up the last.
    pub fn step(&mut self, dir: i32) {
        let rows = self.rows();
        if rows.is_empty() {
            self.hi = None;
            return;
        }
        let n = rows.len() as i32;
        let at = self.hi.and_then(|h| rows.iter().position(|r| *r == h));
        let next = match (at, dir.signum()) {
            (None, d) if d < 0 => n - 1,
            (None, _) => 0,
            (Some(i), d) => (i as i32 + d).rem_euclid(n),
        };
        self.hi = Some(rows[next as usize]);
    }

    pub fn home(&mut self) {
        self.hi = self.rows().first().copied();
    }

    pub fn end(&mut self) {
        self.hi = self.rows().last().copied();
    }

    /// The pointer is over a row (`Some`) or over none (`None`).
    pub fn hover(&mut self, row: Option<RowId>) {
        if row.is_some() || self.hi.is_some() {
            self.hi = row.filter(|r| self.rows().contains(r));
        }
    }
}

/// The longest text taken for an app's name from a program's file description. Descriptions run from "Notepad" to whole sentences
/// ("Microsoft (R) Windows Based Script Host"); a menu row truncates anyway, and a sentence is not a name.
pub const MAX_DESCRIPTION_NAME: usize = 40;

/// The bold name line of the menu. `current` is the name the dock holds for the app. Order of trust: a PINNED app keeps its pin's name
/// (what the dock shows for it); else the name the shell shows for the app in "All apps" (`display`, which is what the Start panel
/// shows: "Terminal" for Windows Terminal, whose program is called `WindowsTerminal`); else the program file's description (what Explorer's
/// taskbar shows for a classic program); else `current`, which for a running app that nobody pinned is the bare file name.
pub fn menu_name(pinned: bool, current: &str, display: Option<&str>, description: Option<&str>) -> String {
    if pinned && !current.trim().is_empty() {
        return current.to_string();
    }
    let usable = |s: Option<&str>, max: usize| s.map(str::trim).filter(|s| !s.is_empty() && s.chars().count() <= max).map(str::to_string);
    usable(display, 80).or_else(|| usable(description, MAX_DESCRIPTION_NAME)).unwrap_or_else(|| current.to_string())
}

/// [`menu_name`] when it says something other than `current`, else `None` (keep the dock's name).
pub fn better_name(pinned: bool, current: &str, display: Option<&str>, description: Option<&str>) -> Option<String> {
    let name = menu_name(pinned, current, display, description);
    (name != current).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "End task" is offered for a running app that has a process of its own to end, above the close row, and for nothing else.
    /// An app that is started from a file gets the three rows of the file, in Windows' order; a packaged app gets the administrator row alone.
    /// The window's rows: before "End task" and the close rows, one per other monitor and "fit", and none for an app with no window.
    #[test]
    fn a_window_can_be_sent_to_another_monitor_and_fitted_from_the_menu() {
        let two = with_window_rows(fixed_rows(true, false, true, true, 1, true), &[2]);
        assert_eq!(two, vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Unpin, Fixed::MoveToMonitor(2), Fixed::FitToScreen, Fixed::EndTask, Fixed::CloseWindow]);
        let three = with_window_rows(fixed_rows(true, false, true, false, 3, false), &[1, 3]);
        assert_eq!(three, vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Pin, Fixed::MoveToMonitor(1), Fixed::MoveToMonitor(3), Fixed::FitToScreen, Fixed::CloseAll(3)]);
        // one monitor: nothing to move to, the fit row alone
        assert_eq!(with_window_rows(fixed_rows(true, false, true, true, 1, false), &[]), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Unpin, Fixed::FitToScreen, Fixed::CloseWindow]);
        // no window: where a new one is to open, after everything else, and nothing to fit
        assert_eq!(
            with_window_rows(fixed_rows(true, true, true, true, 0, false), &[1, 2]),
            vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::OpenLocation, Fixed::Unpin, Fixed::Properties, Fixed::MoveToMonitor(1), Fixed::MoveToMonitor(2)]
        );
        // an app that cannot be started and has no window: nothing
        assert_eq!(with_window_rows(fixed_rows(false, false, false, true, 0, false), &[1, 2]), vec![Fixed::Unpin]);
    }

    #[test]
    fn an_app_on_disk_can_be_started_as_administrator_shown_in_its_folder_and_asked_for_its_properties() {
        assert_eq!(
            fixed_rows(true, true, true, true, 1, true),
            vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::OpenLocation, Fixed::Unpin, Fixed::Properties, Fixed::EndTask, Fixed::CloseWindow]
        );
        assert_eq!(fixed_rows(true, true, true, false, 0, false), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::OpenLocation, Fixed::Pin, Fixed::Properties]);
        // (a packaged app: no folder and no Properties, but the administrator row stands, issue 8108)
        assert_eq!(fixed_rows(true, false, true, true, 2, true), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Unpin, Fixed::EndTask, Fixed::CloseAll(2)]);
        // (a file that cannot be started is still a file to show)
        assert_eq!(fixed_rows(false, true, false, true, 0, false), vec![Fixed::OpenLocation, Fixed::Unpin, Fixed::Properties]);
    }

    #[test]
    fn end_task_stands_above_the_close_row_of_a_running_app_that_can_be_ended() {
        assert_eq!(fixed_rows(true, false, true, false, 1, true), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Pin, Fixed::EndTask, Fixed::CloseWindow]);
        assert_eq!(fixed_rows(true, false, true, true, 3, true), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Unpin, Fixed::EndTask, Fixed::CloseAll(3)]);
        // not running: nothing to end, whatever the caller says
        assert_eq!(fixed_rows(true, false, true, true, 0, true), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Unpin]);
        // running, but its windows are the shell's or a Store app's frame with nothing inside: no such row
        assert_eq!(fixed_rows(true, false, true, true, 2, false), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Unpin, Fixed::CloseAll(2)]);
        // the keyboard reaches it like any fixed row
        let m = Menu::new(fixed_rows(true, false, true, false, 1, true));
        assert!(m.rows().ends_with(&[RowId::Fixed(Fixed::EndTask), RowId::Fixed(Fixed::CloseWindow)]));
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// The menu of a running app on disk, on a PC with two monitors: every kind of row there is.
    fn full(windows: usize, pinned: bool) -> Vec<Fixed> {
        with_window_rows(with_start_row(fixed_rows(true, true, true, pinned, windows, true), Some(pinned)), &[1])
    }

    #[test]
    fn a_hidden_row_is_left_out_and_the_others_keep_their_order() {
        assert_eq!(without_hidden(full(1, true), &[]), full(1, true), "nothing hidden: the menu as it was");
        assert_eq!(
            without_hidden(full(1, true), &names(&["admin", "start_pin", "properties", "fit"])),
            vec![Fixed::Open, Fixed::OpenLocation, Fixed::Unpin, Fixed::MoveToMonitor(1), Fixed::EndTask, Fixed::CloseWindow]
        );
        // hiding the row the monitors are placed by does not take them along
        assert_eq!(
            without_hidden(full(1, true), &names(&["close", "end_task"])),
            vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::OpenLocation, Fixed::Unpin, Fixed::UnpinStart, Fixed::Properties, Fixed::MoveToMonitor(1), Fixed::FitToScreen]
        );
        assert_eq!(without_hidden(full(1, true), &names(&["gelecek"])), full(1, true), "a name of a later version hides nothing");
    }

    #[test]
    fn every_choice_hides_its_rows_in_both_their_forms_and_the_name_always_stays() {
        for h in Hideable::ALL {
            for rows in [full(1, true), full(3, false)] {
                assert!(rows.iter().any(|r| Hideable::of(*r) == Some(h)), "{h:?} is in the full menu");
                let left = without_hidden(rows.clone(), &names(&[h.key()]));
                assert_eq!(left, rows.into_iter().filter(|r| Hideable::of(*r) != Some(h)).collect::<Vec<_>>(), "{h:?}");
            }
        }
        let all: Vec<String> = Hideable::ALL.iter().map(|h| h.key().to_string()).collect();
        assert_eq!(without_hidden(full(1, true), &all), vec![Fixed::Open]);
    }

    #[test]
    fn a_menu_is_never_emptied() {
        // (an app that cannot be started has no name row: with its only row hidden, a click would open a bare piece of glass)
        assert_eq!(without_hidden(fixed_rows(false, false, false, false, 2, false), &names(&["close"])), vec![Fixed::CloseAll(2)]);
        assert!(without_hidden(Vec::new(), &names(&["close"])).is_empty());
    }

    #[test]
    fn the_hidden_rows_are_kept_once_and_in_the_menus_order() {
        assert_eq!(with_hidden(&[], Hideable::Fit, true), names(&["fit"]));
        assert_eq!(with_hidden(&names(&["fit"]), Hideable::RunAsAdmin, true), names(&["admin", "fit"]));
        assert_eq!(with_hidden(&names(&["admin", "fit"]), Hideable::Fit, true), names(&["admin", "fit"]), "hidden twice is hidden once");
        assert_eq!(with_hidden(&names(&["admin", "fit"]), Hideable::RunAsAdmin, false), names(&["fit"]));
        assert_eq!(with_hidden(&names(&["fit"]), Hideable::Close, false), names(&["fit"]), "shown again when it was not hidden: nothing");
        assert_eq!(with_hidden(&names(&["gelecek", "fit", "fit"]), Hideable::Close, true), names(&["fit", "close", "gelecek"]), "a name of a later version is kept");
    }

    #[test]
    fn a_running_app_with_one_window_gets_open_pin_and_close() {
        assert_eq!(fixed_rows(true, false, true, false, 1, false), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Pin, Fixed::CloseWindow]);
    }

    #[test]
    fn a_pinned_app_offers_to_be_removed_and_several_windows_close_together() {
        assert_eq!(fixed_rows(true, false, true, true, 3, false), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Unpin, Fixed::CloseAll(3)]);
    }

    #[test]
    fn an_app_that_is_not_running_has_no_close_row() {
        assert_eq!(fixed_rows(true, false, true, true, 0, false), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Unpin]);
        assert_eq!(fixed_rows(true, false, true, false, 0, false), vec![Fixed::Open, Fixed::RunAsAdmin, Fixed::Pin]);
    }

    #[test]
    fn an_app_that_cannot_be_started_again_still_closes_and_a_pinned_one_can_always_be_unpinned() {
        assert_eq!(fixed_rows(false, false, false, false, 2, false), vec![Fixed::CloseAll(2)]);
        assert_eq!(fixed_rows(false, false, false, true, 0, false), vec![Fixed::Unpin]);
        assert!(fixed_rows(false, false, false, false, 0, false).is_empty());
    }

    fn shapes() -> Vec<Shape> {
        vec![Shape { titled: false, entries: 2 }, Shape { titled: true, entries: 1 }]
    }

    #[test]
    fn the_menu_before_the_sections_arrive_is_the_fixed_part_alone() {
        let m = Menu::new(fixed_rows(true, false, true, false, 1, false));
        assert_eq!(m.items(), vec![Item::Row(RowId::Fixed(Fixed::Open)), Item::Row(RowId::Fixed(Fixed::RunAsAdmin)), Item::Row(RowId::Fixed(Fixed::Pin)), Item::Row(RowId::Fixed(Fixed::CloseWindow))]);
        assert_eq!(m.height(), 2.0 * PAD + 4.0 * ROW_H);
        assert_eq!(m.sections(), 0);
    }

    #[test]
    fn sections_come_first_with_a_separator_between_them_and_before_the_fixed_part() {
        let mut m = Menu::new(vec![Fixed::Open, Fixed::Pin]);
        m.set_sections(shapes());
        assert_eq!(
            m.items(),
            vec![
                Item::Row(RowId::Entry(0, 0)),
                Item::Row(RowId::Entry(0, 1)),
                Item::Separator,
                Item::Header(1),
                Item::Row(RowId::Entry(1, 0)),
                Item::Separator,
                Item::Row(RowId::Fixed(Fixed::Open)),
                Item::Row(RowId::Fixed(Fixed::Pin)),
            ]
        );
        assert_eq!(m.height(), 2.0 * PAD + 5.0 * ROW_H + HEADER_H + 2.0 * SEPARATOR_H);
    }

    #[test]
    fn empty_sections_are_dropped_and_no_separator_hangs_loose() {
        let mut m = Menu::new(vec![Fixed::Open]);
        m.set_sections(vec![Shape { titled: true, entries: 0 }, Shape { titled: false, entries: 0 }]);
        assert_eq!(m.sections(), 0);
        assert_eq!(m.items(), vec![Item::Row(RowId::Fixed(Fixed::Open))]);
        // sections but nothing fixed: no trailing separator
        let mut m = Menu::new(vec![]);
        m.set_sections(vec![Shape { titled: false, entries: 1 }]);
        assert_eq!(m.items(), vec![Item::Row(RowId::Entry(0, 0))]);
    }

    #[test]
    fn a_long_section_is_cut_to_the_most_a_section_shows() {
        let long = vec![Shape { titled: true, entries: 25 }, Shape { titled: true, entries: 3 }];
        assert_eq!(fit_entries(&long, &[Fixed::Open, Fixed::Pin], 10_000.0), vec![MAX_ENTRIES, 3]);
    }

    #[test]
    fn when_the_room_is_short_lines_go_from_the_end_of_the_last_section_and_the_fixed_part_stays() {
        let fixed = [Fixed::Open, Fixed::Pin, Fixed::CloseWindow];
        let shapes = vec![Shape { titled: true, entries: 4 }, Shape { titled: true, entries: 10 }];
        // 4 + 10 lines, two headers, two separators and 3 fixed rows are far taller than a 400 px room
        let counts = fit_entries(&shapes, &fixed, 400.0);
        let mut m = Menu::new(fixed.to_vec());
        m.set_sections(shapes.iter().zip(&counts).map(|(s, &n)| Shape { titled: s.titled, entries: n }).collect());
        assert!(m.height() <= 400.0, "the menu fits: {}", m.height());
        assert_eq!(counts[0], 4, "the first section keeps all its lines while the last one can give");
        assert!(counts[1] < 10);
        // one more line would not have fitted
        let mut more = counts.clone();
        more[1] += 1;
        let mut m2 = Menu::new(fixed.to_vec());
        m2.set_sections(shapes.iter().zip(&more).map(|(s, &n)| Shape { titled: s.titled, entries: n }).collect());
        assert!(m2.height() > 400.0);
        // the fixed rows are all still rows the keyboard reaches
        assert!(fixed.iter().all(|f| m.rows().contains(&RowId::Fixed(*f))));
        assert_eq!(m.rows().len(), counts.iter().sum::<usize>() + fixed.len());
    }

    #[test]
    fn a_room_that_holds_only_the_fixed_part_drops_every_line() {
        let fixed = [Fixed::Open, Fixed::Pin];
        let counts = fit_entries(&[Shape { titled: false, entries: 5 }, Shape { titled: true, entries: 5 }], &fixed, 2.0 * PAD + 2.0 * ROW_H);
        assert_eq!(counts, vec![0, 0]);
        // and a room smaller than that ends the loop instead of looking for more to drop
        assert_eq!(fit_entries(&[Shape { titled: false, entries: 5 }], &fixed, 1.0), vec![0]);
    }

    #[test]
    fn the_arrows_walk_the_rows_top_to_bottom_and_wrap() {
        let mut m = Menu::new(vec![Fixed::Open, Fixed::Pin]);
        m.set_sections(vec![Shape { titled: false, entries: 1 }]);
        assert_eq!(m.highlighted(), None);
        m.step(1);
        assert_eq!(m.highlighted(), Some(RowId::Entry(0, 0)));
        m.step(1);
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::Open)));
        m.step(1);
        m.step(1);
        assert_eq!(m.highlighted(), Some(RowId::Entry(0, 0)), "wrapped from the last to the first");
        m.step(-1);
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::Pin)), "and back");
    }

    #[test]
    fn up_from_nothing_chooses_the_last_row_and_home_and_end_go_to_the_ends() {
        let mut m = Menu::new(vec![Fixed::Open, Fixed::Pin, Fixed::CloseWindow]);
        m.step(-1);
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::CloseWindow)));
        m.home();
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::Open)));
        m.end();
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::CloseWindow)));
    }

    #[test]
    fn the_sections_arriving_keep_a_highlighted_fixed_row() {
        let mut m = Menu::new(vec![Fixed::Open, Fixed::Pin]);
        m.step(1);
        m.step(1);
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::Pin)));
        m.set_sections(shapes());
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::Pin)), "the row the user moved to is still the one");
        m.step(-1);
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::Open)));
        m.step(-1);
        assert_eq!(m.highlighted(), Some(RowId::Entry(1, 0)), "up from the first fixed row reaches the last entry");
    }

    #[test]
    fn the_name_line_is_the_display_name_then_the_description_then_the_file_name() {
        // Windows Terminal, running and not pinned: the dock only has the program's file name
        assert_eq!(menu_name(false, "WindowsTerminal", Some("Terminal"), None), "Terminal");
        assert_eq!(menu_name(false, "WindowsTerminal", Some("Terminal"), Some("Windows Terminal")), "Terminal", "the Start panel's name wins");
        // a classic program: its description
        assert_eq!(menu_name(false, "Code", None, Some("Visual Studio Code")), "Visual Studio Code");
        // nothing known: the bare file name stays
        assert_eq!(menu_name(false, "Code", None, None), "Code");
        assert_eq!(menu_name(false, "Code", Some("  "), Some("")), "Code", "blank answers are no answers");
    }

    #[test]
    fn a_better_name_is_one_that_differs() {
        assert_eq!(better_name(false, "WindowsTerminal", Some("Terminal"), None).as_deref(), Some("Terminal"));
        assert_eq!(better_name(false, "Terminal", Some("Terminal"), None), None);
        assert_eq!(better_name(false, "Code", None, None), None);
        assert_eq!(better_name(true, "Chrome", Some("Google Chrome"), None), None);
    }

    #[test]
    fn a_pinned_app_keeps_the_name_the_dock_shows_for_it() {
        assert_eq!(menu_name(true, "Chrome", Some("Google Chrome"), Some("Google Chrome")), "Chrome");
        // (a pin with no name at all has nothing to keep)
        assert_eq!(menu_name(true, " ", Some("Google Chrome"), None), "Google Chrome");
    }

    #[test]
    fn a_description_that_is_a_sentence_is_not_a_name_but_a_display_name_may_be_longer() {
        let sentence = "Microsoft (R) Windows Based Script Host for the console";
        assert!(sentence.chars().count() > MAX_DESCRIPTION_NAME);
        assert_eq!(menu_name(false, "Cscript", None, Some(sentence)), "Cscript");
        let at_limit = "x".repeat(MAX_DESCRIPTION_NAME);
        assert_eq!(menu_name(false, "A", None, Some(&at_limit)), at_limit);
        assert_eq!(menu_name(false, "A", Some("Microsoft Edge Beta Preview Channel Browser"), None), "Microsoft Edge Beta Preview Channel Browser");
        // surrounding blanks are not part of a name
        assert_eq!(menu_name(false, "A", Some("  Paint "), None), "Paint");
    }

    #[test]
    fn a_menu_with_no_rows_has_nothing_to_highlight() {
        let mut m = Menu::new(vec![]);
        m.step(1);
        m.home();
        m.end();
        assert_eq!(m.highlighted(), None);
        assert_eq!(m.height(), 2.0 * PAD);
    }

    #[test]
    fn the_pointer_highlights_the_row_under_it_and_none_when_it_leaves() {
        let mut m = Menu::new(vec![Fixed::Open, Fixed::Pin]);
        m.hover(Some(RowId::Fixed(Fixed::Pin)));
        assert_eq!(m.highlighted(), Some(RowId::Fixed(Fixed::Pin)));
        m.hover(None);
        assert_eq!(m.highlighted(), None);
        // a row that is not in the menu is not highlighted
        m.hover(Some(RowId::Entry(5, 5)));
        assert_eq!(m.highlighted(), None);
    }

    #[test]
    fn starts_pin_row_goes_under_the_docks_own() {
        assert_eq!(with_start_row(vec![Fixed::Open, Fixed::Pin, Fixed::CloseWindow], Some(false)), vec![Fixed::Open, Fixed::Pin, Fixed::PinStart, Fixed::CloseWindow]);
        assert_eq!(with_start_row(vec![Fixed::Open, Fixed::Unpin], Some(true)), vec![Fixed::Open, Fixed::Unpin, Fixed::UnpinStart]);
        assert_eq!(with_recent_row(vec![Fixed::Open, Fixed::Pin], false), vec![Fixed::Open, Fixed::Pin]);
        assert_eq!(with_recent_row(vec![Fixed::Open, Fixed::Pin], true), vec![Fixed::Open, Fixed::Pin, Fixed::RemoveRecent]);
        assert_eq!(with_start_row(vec![Fixed::Open, Fixed::CloseWindow], Some(false)), vec![Fixed::Open, Fixed::PinStart, Fixed::CloseWindow]);
        assert_eq!(with_start_row(vec![Fixed::Open, Fixed::Pin], None), vec![Fixed::Open, Fixed::Pin], "not offered");
    }

    #[test]
    fn the_screen_row_stands_with_the_docks_own_pin_row() {
        // not pinned: every dock, or this screen only
        assert_eq!(with_screen_row(vec![Fixed::Open, Fixed::Pin, Fixed::PinStart, Fixed::CloseWindow], Some(false)), vec![Fixed::Open, Fixed::Pin, Fixed::PinHere, Fixed::PinStart, Fixed::CloseWindow]);
        // pinned on every dock: it can be made this screen's; pinned on this screen only: it can go back to every dock
        assert_eq!(with_screen_row(vec![Fixed::Open, Fixed::Unpin, Fixed::UnpinStart], Some(false)), vec![Fixed::Open, Fixed::PinHere, Fixed::Unpin, Fixed::UnpinStart]);
        assert_eq!(with_screen_row(vec![Fixed::Open, Fixed::Unpin], Some(true)), vec![Fixed::Open, Fixed::PinEverywhere, Fixed::Unpin]);
        // one dock, or an app that cannot be pinned: no row
        assert_eq!(with_screen_row(vec![Fixed::Open, Fixed::Pin], None), vec![Fixed::Open, Fixed::Pin]);
        assert_eq!(with_screen_row(vec![Fixed::CloseAll(2)], Some(false)), vec![Fixed::CloseAll(2)]);
        // they are the dock's pin rows: hidden with them, by the same choice
        let hidden = ["dock_pin".to_string()];
        assert_eq!(without_hidden(with_screen_row(vec![Fixed::Open, Fixed::Pin], Some(false)), &hidden), vec![Fixed::Open]);
        assert_eq!(without_hidden(with_screen_row(vec![Fixed::Open, Fixed::Unpin], Some(true)), &hidden), vec![Fixed::Open]);
    }
}
