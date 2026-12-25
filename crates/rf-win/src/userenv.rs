//! The user's environment variables, read again when they change (issue 3818).
//!
//! A program started from here inherits this process's environment. Explorer reads the user's variables again when they are edited;
//! without that a script double-clicked in rustyfiles sees the values from the moment rustyfiles started, however often they are
//! changed. So the two registry keys that hold them are watched and what changed there is applied to this process.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{TOKEN_DUPLICATE, TOKEN_QUERY};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// name (upper case, variables are case-insensitive) -> (name as written, value)
type Vars = HashMap<String, (String, String)>;

/// Watches the variables for the rest of the process's life. Call once, at start.
pub fn follow() {
    let Some(start) = fresh() else { return };
    let last = Mutex::new(start);
    let watch = crate::desktop::regnotify::watch_hive_keys(
        &[(HKEY_CURRENT_USER, "Environment"), (HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")],
        false,
        Arc::new(move |_| {
            // the editor writes one value after another; take them together
            std::thread::sleep(std::time::Duration::from_millis(300));
            let Some(now) = fresh() else { return };
            let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
            for (name, value) in changes(&last, &now) {
                match value {
                    // (on Windows the process environment is behind the system's own lock)
                    Some(v) => unsafe { std::env::set_var(name, v) },
                    None => unsafe { std::env::remove_var(name) },
                }
            }
            *last = now;
        }),
    );
    std::mem::forget(watch);
}

/// What differs between two readings of the registry's variables, as (name, new value or removed). Only what changed there is
/// touched: a variable this process was started with (a longer PATH from a terminal, say) stays until the user edits that one.
fn changes(old: &Vars, new: &Vars) -> Vec<(String, Option<String>)> {
    let mut out: Vec<_> = new.iter().filter(|(k, (_, v))| old.get(*k).is_none_or(|(_, was)| was != v)).map(|(_, (n, v))| (n.clone(), Some(v.clone()))).collect();
    out.extend(old.iter().filter(|(k, _)| !new.contains_key(*k)).map(|(_, (n, _))| (n.clone(), None)));
    out
}

/// The environment Windows would give a program of this user started now.
fn fresh() -> Option<Vars> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &mut token).ok()?;
        let mut block = std::ptr::null_mut();
        let made = CreateEnvironmentBlock(&mut block, Some(token), false);
        let _ = CloseHandle(token);
        made.ok()?;
        let vars = parse(block as *const u16);
        let _ = DestroyEnvironmentBlock(block);
        Some(vars)
    }
}

/// `NAME=value\0NAME=value\0\0`. Names that start with `=` are cmd.exe's per-drive folders and are left alone.
unsafe fn parse(mut p: *const u16) -> Vars {
    let mut vars = Vars::new();
    unsafe {
        while *p != 0 {
            let mut len = 0;
            while *p.add(len) != 0 {
                len += 1;
            }
            let entry = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            if let Some((name, value)) = entry.split_once('=').filter(|(n, _)| !n.is_empty()) {
                vars.insert(name.to_uppercase(), (name.to_string(), value.to_string()));
            }
            p = p.add(len + 1);
        }
    }
    vars
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(list: &str) -> Vars {
        let block: Vec<u16> = list.split(';').map(|s| format!("{s}\0")).collect::<String>().encode_utf16().chain([0]).collect();
        unsafe { parse(block.as_ptr()) }
    }

    #[test]
    fn only_what_changed_in_the_registry_is_applied() {
        let old = vars("Path=a;XXVER=1;GONE=x;Same=s");
        let new = vars("PATH=a;XXVER=2;Same=s;NEW=n");
        let mut got = changes(&old, &new);
        got.sort();
        assert_eq!(got, [("GONE".to_string(), None), ("NEW".to_string(), Some("n".to_string())), ("XXVER".to_string(), Some("2".to_string()))]);
    }

    #[test]
    fn cmd_drive_entries_are_skipped_and_values_keep_their_equals_signs() {
        let v = vars("=C:=C:\\x;A=b=c");
        assert_eq!(v.len(), 1);
        assert_eq!(v["A"], ("A".to_string(), "b=c".to_string()));
    }

    #[test]
    fn the_users_environment_can_be_read() {
        assert!(fresh().is_some_and(|v| v.contains_key("PATH")));
    }
}
