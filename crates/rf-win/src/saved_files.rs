//! Files chosen in Windows' own Open and Save dialogs, for the recent items while Explorer is not the shell.
//!
//! WHY. Every program's `SHAddToRecentDocs` posts the file to the shell's desktop window, and Explorer writes the shortcut. In shell mode
//! that window belongs to Windows' ShellAppRuntime, which writes nothing, so a file saved from a program with Windows' dialog never
//! reached Home's Recent. The dialog also keeps a list of its own, `ComDlg32\OpenSavePidlMRU` (one key per file type), and it writes that
//! one inside the program, with or without Explorer. That list is watched here. Programs that get rustyfiles' dialog are not in it: the
//! picker notes their files itself.
//!
//! COST. One thread that waits on the registry; nothing is read until a dialog is answered. Only the newest entry of a file type is read,
//! and what was in the list before the start is never taken for new. No name or path is logged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::desktop::regnotify::{RegWatch, watch_keys};

const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\ComDlg32\OpenSavePidlMRU";

/// The newest entry of each file type, as the item ID list the dialog wrote.
type Newest = HashMap<String, Vec<u8>>;

/// Starts watching; the watch ends when the answer is dropped.
pub fn watch() -> RegWatch {
    let seen = Mutex::new(newest());
    watch_keys(
        &[LIST],
        Arc::new(move |_| {
            let now = newest();
            let mut seen = seen.lock().unwrap_or_else(|p| p.into_inner());
            let chosen = changed(&seen, &now);
            *seen = now;
            drop(seen);
            if crate::shell_switch::explorer_is_shell() {
                return;
            }
            for path in chosen.iter().filter_map(|list| path_of(list)) {
                note_when_there(path);
            }
        }),
    )
}

/// The entries of `now` that are new at the top of their file type's list, each once (a file is under its own type and under `*`). Pure.
fn changed(before: &Newest, now: &Newest) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for (kind, list) in now {
        if before.get(kind) != Some(list) && !out.contains(list) {
            out.push(list.clone());
        }
    }
    out
}

fn newest() -> Newest {
    let Ok(root) = windows_registry::CURRENT_USER.open(LIST) else { return Newest::new() };
    let Ok(kinds) = root.keys() else { return Newest::new() };
    kinds
        .filter_map(|kind| {
            let key = root.open(&kind).ok()?;
            let order = key.get_value("MRUListEx").ok()?;
            let first = first_of(&order)?;
            let list = key.get_value(first.to_string()).ok()?;
            Some((kind, list.to_vec()))
        })
        .collect()
}

/// The newest entry's number in an `MRUListEx` value: little-endian numbers, newest first, ended by -1. Pure.
fn first_of(order: &[u8]) -> Option<u32> {
    let n = u32::from_le_bytes(order.get(..4)?.try_into().ok()?);
    (n != u32::MAX).then_some(n)
}

/// Whether `list` is a whole item ID list: each item's length leads to the next, and an empty one ends it inside the value. The shell
/// reads such a list without knowing how long the value is. Pure.
fn whole_id_list(list: &[u8]) -> bool {
    let mut at = 0usize;
    loop {
        let Some(size) = list.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize) else { return false };
        match size {
            0 => return at > 0,
            1 => return false,
            _ => at += size,
        }
    }
}

/// The file an entry names (`None`: no file of a disk or a share).
fn path_of(list: &[u8]) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{GPFIDL_DEFAULT, SHGetPathFromIDListEx};
    if !whole_id_list(list) {
        return None;
    }
    let mut buf = vec![0u16; 32768];
    // SAFETY: the list was checked to end inside the value; an item ID list needs no alignment.
    let ok = unsafe { SHGetPathFromIDListEx(list.as_ptr() as *const ITEMIDLIST, &mut buf, GPFIDL_DEFAULT) }.as_bool();
    let path = crate::wide::from_wide(&buf);
    (ok && !path.is_empty()).then(|| path.into())
}

/// How long a file chosen in a Save dialog is waited for: the program writes it after the dialog closed, an export or a download much
/// later.
const WAIT_FOR_FILE: Duration = Duration::from_secs(60 * 60);
const LONGEST_PAUSE: Duration = Duration::from_secs(15);

/// Notes `path` as recent once it is on the disk, on a thread of its own (it ends by itself when the file never comes).
fn note_when_there(path: PathBuf) {
    let _ = std::thread::Builder::new().name("rf-saved-file".into()).spawn(move || {
        if comes(&path, |p| p.is_file(), |d| std::thread::sleep(d)) {
            crate::shell::note_recent(&path);
        }
    });
}

/// Whether the file is there, now or within [`WAIT_FOR_FILE`]; asked less and less often.
fn comes(path: &Path, mut there: impl FnMut(&Path) -> bool, mut pause: impl FnMut(Duration)) -> bool {
    let (mut waited, mut next) = (Duration::ZERO, Duration::from_millis(500));
    loop {
        if there(path) {
            return true;
        }
        if waited >= WAIT_FOR_FILE {
            return false;
        }
        pause(next);
        waited += next;
        next = (next * 2).min(LONGEST_PAUSE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_new_at_the_top_is_taken_and_once() {
        let list = |l: &[(&str, &[u8])]| l.iter().map(|(k, v)| (k.to_string(), v.to_vec())).collect::<Newest>();
        let before = list(&[("*", b"a"), ("pdf", b"a"), ("txt", b"t")]);
        assert!(changed(&before, &before).is_empty(), "what was there before the start is not new");
        assert_eq!(changed(&before, &list(&[("*", b"b"), ("pdf", b"b"), ("txt", b"t")])), [b"b".to_vec()]);
        assert_eq!(changed(&before, &list(&[("*", b"a"), ("pdf", b"a"), ("txt", b"t"), ("dwg", b"d")])), [b"d".to_vec()], "a type seen for the first time");
    }

    #[test]
    fn the_newest_number_and_the_id_list_are_read_with_care() {
        assert_eq!(first_of(&[7, 0, 0, 0, 1, 0, 0, 0, 255, 255, 255, 255]), Some(7));
        assert_eq!(first_of(&[255; 4]), None);
        assert_eq!(first_of(&[1, 0]), None);
        assert!(whole_id_list(&[4, 0, 9, 9, 3, 0, 9, 0, 0]));
        for broken in [&[][..], &[0, 0], &[1, 0, 0], &[4, 0, 9, 9], &[200, 0, 9, 9, 0, 0]] {
            assert!(!whole_id_list(broken), "{broken:?}");
        }
    }

    #[test]
    fn a_file_is_waited_for_but_not_for_ever() {
        let mut looks = 0;
        assert!(comes(Path::new("x"), |_| { looks += 1; looks == 4 }, |_| {}));
        let mut waited = Duration::ZERO;
        assert!(!comes(Path::new("x"), |_| false, |d| { assert!(d <= LONGEST_PAUSE); waited += d }));
        assert!(waited >= WAIT_FOR_FILE && waited < WAIT_FOR_FILE + LONGEST_PAUSE);
    }

    /// This PC's list, read only.
    #[test]
    fn reads_this_pcs_list_without_changing_anything() {
        for list in newest().values() {
            let _ = path_of(list);
        }
    }
}
