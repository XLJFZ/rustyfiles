//! Alt+F1 and Alt+F2, as in Total Commander: a list of the drives opens over the left pane (Alt+F1) or the right
//! one (Alt+F2) of a split tab; with one pane both open it over that pane. Each row says the drive's letter and its name ("C:  System"),
//! its icon and its free space; the phones and cameras under This PC come after the drives. The keyboard works as in any menu of
//! ours: Up and Down, Enter, Esc, and the drive's letter picks it at once. The pane goes to the drive's root and gets the keyboard.
//!
//! The drives are the ones the sidebar shows (`Places::drives`, read off this thread): nothing here asks the disk.

use rf_ui::IconName as L;
use gpui::*;
use rf_core::Location;
use rf_win::shellfolder::ShellChild;
use rf_win::Drive;

use crate::fluent_menu::{self, Item, Menu, MenuIcon};
use crate::t;

use super::Workspace;

/// One row of the list: what it says, the free space at its end, the letter that picks it, where it goes, its icon (and the name
/// the shell knows its picture by), and whether the pane is on it now.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PickerRow {
    pub label: String,
    pub hint: Option<String>,
    pub mnemonic: Option<char>,
    pub target: Location,
    pub icon: L,
    pub shell: Option<String>,
    pub current: bool,
}

/// The rows for `drives` and `devices`, the pane being on `cur`: the drives by letter, then the devices. Pure.
pub(super) fn drive_picker_rows(drives: &[Drive], devices: &[ShellChild], cur: &Location) -> Vec<PickerRow> {
    let drives = crate::places::sorted_by_letter(drives);
    let on_path = |root: &std::path::Path| match cur {
        Location::Path(p) | Location::Search { root: p, .. } => {
            let (p, r) = (p.to_string_lossy(), root.to_string_lossy());
            matches!((p.get(..2), r.get(..2)), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b))
        }
        _ => false,
    };
    let mut rows: Vec<PickerRow> = drives
        .into_iter()
        .map(|d| {
            let letter = d.letter.to_ascii_uppercase();
            PickerRow {
                label: crate::places::drive_name_letter_first(d),
                hint: (d.total > 0).then(|| super::drive_space_text(d.total, d.free, true)),
                mnemonic: letter.to_lowercase().next(),
                target: Location::Path(d.root.clone()),
                icon: crate::places::drive_icon(d),
                shell: Some(d.root.to_string_lossy().into_owned()),
                current: on_path(&d.root),
            }
        })
        .collect();
    rows.extend(devices.iter().map(|c| PickerRow {
        label: c.name.clone(),
        hint: Some(t!("Taşınabilir cihaz").to_string()),
        mnemonic: None,
        target: Location::Shell { parsing: c.parsing.clone(), name: c.name.clone() },
        icon: L::Usb,
        shell: Some(c.parsing.clone()),
        current: matches!(cur, Location::Shell { parsing, .. } if parsing.get(..c.parsing.len()).is_some_and(|head| head.eq_ignore_ascii_case(&c.parsing))),
    }));
    rows
}

/// Room a row needs besides its texts, at the usual text size: the tick column (22), the row's padding (24), the icon (16), three
/// gaps (36), the panel's padding and border (16) and some air (24), so the end of a name is never under the hint.
const ROW_EXTRA: f32 = 138.;

/// How wide the list is: the widest row's label and hint, as measured, plus [`ROW_EXTRA`], never less than `least` (the menu's
/// usual width) and never more than `most` (the window or screen less margins; only then are names cut with an ellipsis). Pure.
pub(super) fn picker_width(texts: &[(f32, f32)], extra: f32, least: f32, most: f32) -> f32 {
    let widest = texts.iter().map(|(label, hint)| label + hint).fold(0., f32::max);
    // (a window narrower than the usual width still gets a list that fits it)
    (widest + extra).max(least).min(most.max(120.)).ceil()
}

/// Is `path` rooted at a drive letter (`C:\x`, `\\?\C:\x`)? The segment that stands for such a volume is the one the drive list
/// opens under; a server, Home, This PC or a phone is not a drive. Pure.
pub(super) fn is_drive_path(path: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

/// Settings → `drive_menu_on_path_click`: does a click on a segment of the address bar (or of a pane's path strip) open the list of
/// drives? Only the segment that is the drive (`is_drive`; it is the first of the crumbs, also when the folders after it are
/// folded into "…"), only with the setting on, and never while the bar is a text box. Home, This PC and the like keep their own
/// click. Pure.
pub(super) fn path_click_opens_drives(setting: bool, editing_address: bool, index: usize, is_drive: bool) -> bool {
    setting && !editing_address && index == 0 && is_drive
}

impl Workspace {
    /// Alt+F1 (`right` false) or Alt+F2: the list of drives over that pane of the tab in front (its only pane when it is not split).
    pub(super) fn open_drive_picker(&mut self, right: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_drive_picker_at(Some(right), None, window, cx);
    }

    /// The list of drives for a pane: `right` None is the pane in front (the one the address bar shows). `anchor` is the list's top
    /// left corner in the window; None puts it over the pane's list, near its top left corner.
    pub(super) fn open_drive_picker_at(&mut self, right: Option<bool>, anchor: Option<Point<Pixels>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(self.active) else { return };
        let right = right.unwrap_or(tab.right_active) && tab.right.is_some();
        let view = if right { tab.right.clone() } else { Some(tab.left.clone()) };
        let Some(view) = view else { return };
        let (origin, cur) = {
            let v = view.read(cx);
            (v.content_origin(), v.location().clone())
        };
        let (drives, devices) = {
            let places = self.places.read(cx);
            (places.drives.clone(), places.devices.clone())
        };
        let rows = drive_picker_rows(&drives, &devices, &cur);
        log::debug!("drive picker: {} rows for the {} pane", rows.len(), if right { "right" } else { "left" });
        if rows.is_empty() {
            return;
        }
        let current = rows.iter().position(|r| r.current);
        // the width of the widest row, measured as the menu sets it (its text 14 px at the usual size, the hint 12), so no drive's
        // letter or name is cut short while there is room on the screen
        let width = {
            let scale = crate::settings::text_scale();
            let compact = crate::settings::compact_menus();
            let style = window.text_style();
            let (main, small) = (px(if compact { 12. * scale } else { 14. * scale }), px(12. * scale));
            let measure = |text: &str, size: Pixels| f32::from(window.text_system().layout_line(text, size, &[style.to_run(text.len())], None).width);
            let texts: Vec<(f32, f32)> = rows.iter().map(|r| (measure(&r.label, main), r.hint.as_deref().map_or(0., |h| measure(h, small)))).collect();
            let win = f32::from(window.bounds().size.width);
            let screen = window.display(cx).map(|d| f32::from(d.bounds().size.width)).unwrap_or(win);
            picker_width(&texts, (ROW_EXTRA * scale).round(), 300. * scale, win.min(screen) - 24.)
        };
        let ws = cx.entity().downgrade();
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let picture = row.shell.as_deref().and_then(|s| self.images.update(cx, |c, cx| c.shell_icon_ui(s, 16, cx)));
            let icon = match picture {
                Some(im) => MenuIcon::Image(im),
                None => MenuIcon::Lucide(row.icon),
            };
            let (ws, target) = (ws.clone(), row.target.clone());
            let mut item = Item::action(row.label, icon, move |window, cx| {
                let target = target.clone();
                let _ = ws.update(cx, |this, cx| this.drive_picked(right, target, window, cx));
            })
            .mnemonic(row.mnemonic)
            .checked(row.current);
            if let Some(h) = row.hint {
                item = item.hint(h);
            }
            items.push(item);
        }
        // (over the pane's list, near its top left corner, as Total Commander opens it over the panel)
        let menu = fluent_menu::show_wide(Menu { quick: Vec::new(), items }, anchor.unwrap_or(origin + point(px(12.), px(8.))), width, window, cx);
        // the row of the drive the pane is on has the keyboard: Up or Down go on from there
        if let Some(ix) = current {
            fluent_menu::highlight(&menu, ix, cx);
        }
    }

    /// A drive (or device) chosen in the list of Alt+F1 / Alt+F2: that pane goes to it and gets the keyboard.
    fn drive_picked(&mut self, right: bool, target: Location, window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("drive picker: {} pane to {target:?}", if right { "right" } else { "left" });
        self.set_active_pane(right, cx);
        self.navigate(target, window, cx);
        self.focus_active(window, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{drive_picker_rows, is_drive_path, path_click_opens_drives, picker_width};
    use rf_core::Location;
    use rf_win::shellfolder::ShellChild;
    use rf_win::{Drive, DriveKind};
    use std::path::PathBuf;

    fn drive(letter: char, label: &str, kind: DriveKind) -> Drive {
        Drive {
            root: PathBuf::from(format!("{letter}:\\")),
            letter,
            label: label.into(),
            kind,
            total: 500_000_000_000,
            free: 120_000_000_000,
            fs: "NTFS".into(),
            external: false,
            no_media: false,
        }
    }

    #[test]
    fn the_list_names_each_drive_by_letter_and_label_then_the_phones() {
        let drives = [drive('K', "Проекты", DriveKind::Fixed), drive('C', "Система", DriveKind::Fixed), drive('E', "", DriveKind::Removable)];
        let phone = ShellChild {
            name: "Galaxy A52s".into(),
            parsing: r"::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\\?\usb#vid_04e8&pid_6860".into(),
            is_folder: true,
            fs_path: None,
            size: None,
            modified_ms: None,
            created_ms: None,
        };
        let rows = drive_picker_rows(&drives, std::slice::from_ref(&phone), &Location::Path(PathBuf::from(r"k:\Hermes\cache")));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["C:  Система", "E:  USB Sürücü", "K:  Проекты", "Galaxy A52s"], "by letter, a drive with no label by its kind");
        assert_eq!(rows.iter().map(|r| r.mnemonic).collect::<Vec<_>>(), [Some('c'), Some('e'), Some('k'), None], "the letter picks it");
        assert_eq!(rows.iter().map(|r| r.current).collect::<Vec<_>>(), [false, false, true, false], "the pane is on K:, whatever the case");
        assert_eq!(rows[0].target, Location::Path(PathBuf::from(r"C:\")));
        assert!(rows[0].hint.as_deref().is_some_and(|h| h.contains('/')), "the free space of the whole");
        assert_eq!(rows[3].target, Location::Shell { parsing: phone.parsing.clone(), name: "Galaxy A52s".into() });
        // inside the phone, its row is the current one
        let inside = Location::Shell { parsing: format!(r"{}\SID-{{10001,,1}}\{{0009}}", phone.parsing), name: "DCIM".into() };
        let rows = drive_picker_rows(&drives, std::slice::from_ref(&phone), &inside);
        assert_eq!(rows.iter().map(|r| r.current).collect::<Vec<_>>(), [false, false, false, true]);
        assert!(drive_picker_rows(&[], &[], &Location::Home).is_empty());
    }

    #[test]
    fn the_list_is_as_wide_as_its_widest_row_but_not_wider_than_the_room() {
        // label and hint widths of three rows; extra 138, usual width 300
        let rows = [(60., 80.), (190., 90.), (40., 70.)];
        assert_eq!(picker_width(&rows, 138., 300., 1000.), 418., "the widest row (190 + 90) and the room around it");
        assert_eq!(picker_width(&[(20., 30.)], 138., 300., 1000.), 300., "never narrower than the usual menu");
        assert_eq!(picker_width(&rows, 138., 300., 380.), 380., "a narrow window: only then are the names cut short");
        assert_eq!(picker_width(&rows, 138., 300., 40.), 120., "a tiny window still gets a usable list");
        assert_eq!(picker_width(&[], 138., 300., 1000.), 300.);
    }

    #[test]
    fn the_drives_are_by_letter_with_the_letter_first_and_the_phones_last() {
        let drives = [drive('L', "Видео разное", DriveKind::Fixed), drive('k', "DOC PROJECTS", DriveKind::Fixed), drive('C', "SYSTEMA", DriveKind::Fixed), drive('A', "", DriveKind::Removable)];
        let phone = ShellChild { name: "Phone".into(), parsing: "::{x}-usb".into(), is_folder: true, fs_path: None, size: None, modified_ms: None, created_ms: None };
        let rows = drive_picker_rows(&drives, std::slice::from_ref(&phone), &Location::Home);
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["A:  USB Sürücü", "C:  SYSTEMA", "K:  DOC PROJECTS", "L:  Видео разное", "Phone"]);
    }

    #[test]
    fn only_the_first_segment_opens_the_drives_and_only_when_asked() {
        assert!(path_click_opens_drives(true, false, 0, true));
        assert!(!path_click_opens_drives(false, false, 0, true), "off by default: the click goes to the root as before");
        assert!(!path_click_opens_drives(true, true, 0, true), "a text box is left alone");
        assert!(!path_click_opens_drives(true, false, 1, true));
        assert!(!path_click_opens_drives(true, false, 5, true));
        assert!(!path_click_opens_drives(true, false, 0, false), "This PC, a server or a phone first: its own click");
    }

    #[test]
    fn only_a_drive_letter_path_is_a_drive_segment() {
        use std::path::Path;
        assert!(is_drive_path(Path::new(r"L:\")));
        assert!(is_drive_path(Path::new(r"C:\Users\x")));
        assert!(is_drive_path(Path::new(r"\\?\D:\a")));
        assert!(!is_drive_path(Path::new(r"\\server\share\a")));
        assert!(!is_drive_path(Path::new("ftp://host/a")));
        assert!(!is_drive_path(Path::new("")));
    }
}
