//! Window-specific thumbnail buttons sent to the dock's taskband. The app owns the icons
//! and the shared block, so keep only copies and never retain the incoming handles.
use super::winops::WinRef;
use crate::trayhost::IconBitmap;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, atomic::{AtomicBool, Ordering}};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_COMMAND, WM_USER};

pub const ADD: u32 = WM_USER + 76;
pub const UPDATE: u32 = WM_USER + 77;
const MAX: usize = 7;
// The shell serializes the icon as a DWORD even on x64, followed by 260 UTF-16 units.
const STRIDE: usize = 540;
pub const CAPACITY: usize = 4 + MAX * STRIDE;

#[derive(Clone, PartialEq, Eq, Default)]
pub struct Button {
    pub id: u32,
    pub icon: Option<Arc<IconBitmap>>,
    pub tip: String,
    flags: u32,
}

impl Button {
    pub fn enabled(&self) -> bool { self.flags & (1 | 8 | 16) == 0 }
    pub fn dismiss(&self) -> bool { self.flags & 2 != 0 }
}

#[derive(Default)]
struct Bar {
    pid: u32,
    buttons: Vec<Button>,
}

static ON: AtomicBool = AtomicBool::new(false);
static BARS: LazyLock<Mutex<HashMap<isize, Bar>>> = LazyLock::new(Default::default);

pub fn enabled() -> bool { ON.load(Ordering::Acquire) }
pub fn set_enabled(on: bool) {
    let was = ON.swap(on, Ordering::AcqRel);
    if was && !on { clear(); }
    if !was && on {
        // (as the shell the programs that are open send their buttons again, so none has to be started anew)
        let _ = std::thread::Builder::new().name("rf-taskbar-ready".into()).spawn(tell_all_buttons_are_there);
    }
}

/// Whether it is ours to say that a window's taskbar button is there: with no Explorer, and once our tray window can be found.
fn ours_to_say(explorer: bool, our_tray: bool) -> bool { !explorer && our_tray }

/// Tells `hwnd` that its taskbar button is there (`TaskbarButtonCreated`), as Explorer's taskbar does for every window it makes a
/// button for. Programs wait for it before they send their thumbnail buttons, and as the shell nobody said it: Spotify's never came
/// (reported on Discord for Windows 10, 2026-12-31). Nothing beside Explorer, which says it itself. Never waits for the program.
pub fn tell_button_is_there(hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, RegisterWindowMessageW, SendNotifyMessageW};
    static MESSAGE: LazyLock<u32> = LazyLock::new(|| unsafe { RegisterWindowMessageW(windows::core::w!("TaskbarButtonCreated")) });
    let explorer = unsafe { !GetShellWindow().0.is_null() };
    if *MESSAGE == 0 || !ours_to_say(explorer, crate::trayhost::win::first_tray_hwnd().is_some()) { return; }
    let h = HWND(hwnd as _);
    if !crate::trayhost::win::must_not_hear_announcement(h) {
        let _ = unsafe { SendNotifyMessageW(h, *MESSAGE, WPARAM(0), LPARAM(0)) };
    }
}

/// [`tell_button_is_there`] for every window that is open now: those that came before our tray window.
pub fn tell_all_buttons_are_there() {
    for t in crate::tasklist::tasks_on(true) { tell_button_is_there(t.hwnd); }
}
pub fn clear() { BARS.lock().unwrap_or_else(|e| e.into_inner()).clear(); }

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn merge(old: &[Button], add: bool, data: &[u8], mut icon: impl FnMut(isize) -> Option<IconBitmap>) -> Option<Vec<Button>> {
    if data.len() < 4 { return None; }
    let count = word(data, 0) as usize;
    if !(1..=MAX).contains(&count) { return None; }
    let mut out = if add { Vec::new() } else { old.to_vec() };
    for b in data.get(4..4 + count * STRIDE)?.chunks_exact(STRIDE) {
        let mask = word(b, 0);
        let id = word(b, 4);
        if mask & !15 != 0 || id > 0xffff { return None; }
        let item = match out.iter_mut().find(|x| x.id == id) {
            Some(_) if add => return None,
            Some(i) => i,
            None if !add => continue,
            None => {
                out.push(Button { id, ..Default::default() });
                out.last_mut()?
            }
        };
        if mask & 1 != 0 { item.icon = None; }
        if mask & 2 != 0 {
            let handle = word(b, 12) as i32 as isize;
            item.icon = (handle != 0).then(|| icon(handle)).flatten().map(Arc::new);
        }
        if mask & 4 != 0 {
            let units: Vec<_> = b[16..536].chunks_exact(2).map(|p| u16::from_le_bytes([p[0],p[1]])).take_while(|u| *u != 0).collect();
            item.tip = String::from_utf16_lossy(&units);
        }
        if mask & 8 != 0 { item.flags = word(b, 536); }
    }
    Some(out)
}

pub fn receive(hwnd: isize, add: bool, data: &[u8], icon: impl FnMut(isize) -> Option<IconBitmap>) {
    let Some(win) = WinRef::of(hwnd) else { return };
    let old = {
        let bars = BARS.lock().unwrap_or_else(|e| e.into_inner());
        bars.get(&hwnd).filter(|b| b.pid == win.pid).map(|b| b.buttons.clone()).unwrap_or_default()
    };
    let Some(buttons) = merge(&old, add, data, icon) else { return };
    if buttons.is_empty() { return; }
    let mut bars = BARS.lock().unwrap_or_else(|e| e.into_inner());
    if !enabled() { return; }
    if add {
        bars.retain(|&h, b| WinRef::of(h).is_some_and(|w| w.pid == b.pid));
        if bars.len() >= 256 && !bars.contains_key(&hwnd) { return; }
    }
    bars.insert(hwnd, Bar { pid: win.pid, buttons });
}

pub fn buttons(win: WinRef) -> Vec<Button> {
    let bars = BARS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(bar) = bars.get(&win.hwnd).filter(|b| b.pid == win.pid) else { return Vec::new() };
    bar.buttons.iter().filter(|b| b.flags & 8 == 0 && (b.icon.is_some() || !b.tip.is_empty())).cloned().collect()
}

pub fn click(win: WinRef, button: &Button) -> bool {
    if !enabled() || !win.is_still() || !button.enabled() || !buttons(win).contains(button) { return false; }
    // THBN_CLICKED in the high word, the application's own button ID in the low word.
    let command = WPARAM(0x1800_0000 | button.id as usize);
    unsafe { PostMessageW(Some(HWND(win.hwnd as _)), WM_COMMAND, command, LPARAM(0)).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_window_hears_of_its_button_from_us_only_as_the_shell() {
        assert!(ours_to_say(false, true));
        assert!(!ours_to_say(true, true), "Explorer's taskbar says it itself");
        assert!(!ours_to_say(false, false), "the program would look for a taskbar and find none");
    }
    #[test]
    fn toolbar_partial_update_keeps_the_other_fields_and_order() {
        let mut bytes = vec![0u8; 4 + 2 * STRIDE];
        bytes[0] = 2;
        bytes[4] = 4;
        bytes[8] = 9;
        bytes[20] = b'A';
        bytes[8 + STRIDE] = 3;
        let old = merge(&[], true, &bytes, |_| None).unwrap();
        bytes[0] = 1;
        bytes[4] = 8;
        bytes[540] = 3;
        let new = merge(&old, false, &bytes, |_| None).unwrap();
        assert_eq!(new[0].tip, "A");
        assert!(!new[0].enabled() && new[0].dismiss());
        assert_eq!(new[1].id, 3);
        assert!(merge(&[], true, &bytes[..543], |_| None).is_none());
        bytes[0] = 8;
        assert!(merge(&[], true, &bytes, |_| None).is_none());
    }
}
