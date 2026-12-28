//! Keyboard-layout helpers. GPUI turns Shift+digit/punctuation into the layout's shifted
//! character and drops Shift (Turkish Q: Shift+2 → `'`, US: Shift+2 → `@`), so a binding written
//! as `ctrl-shift-2` never matches. `shifted_char` tells the app which key to bind instead.

use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MAPVK_VK_TO_VSC, MapVirtualKeyW, ToUnicode, VK_SHIFT};

/// Whether the left mouse button is down right now (the button itself, not what a message says).
pub fn left_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000) != 0
}

/// Character the current keyboard layout produces for `vk` with Shift held, if printable.
pub fn shifted_char(vk: u16) -> Option<String> {
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) };
    let mut state = [0u8; 256];
    state[VK_SHIFT.0 as usize] = 0x80;
    let mut buf = [0u16; 8];
    // same flags as GPUI's own lookup (0x1: menu active, 0x4: don't touch the keyboard state,
    // so dead keys stay pending for the real typing). A dead key (Turkish Shift+3 = ^)
    // returns a negative length but GPUI still reports its character, so do the same.
    let n = unsafe { ToUnicode(vk as u32, scan, Some(&state), &mut buf, 0x5) };
    let len = n.unsigned_abs() as usize;
    if len == 0 || len > buf.len() {
        return None;
    }
    let s = String::from_utf16(&buf[..len]).ok()?;
    let c = s.chars().next()?;
    (!c.is_control() && !c.is_whitespace()).then(|| s.to_lowercase())
}

/// The key name GPUI gives `vk` pressed with Ctrl and without Shift on the current layout: the layout's unshifted character, read the
/// way GPUI reads it (`MapVirtualKeyW(MAPVK_VK_TO_CHAR)`, lower case). On French AZERTY the top row's 2 is `é`, not `2`.
pub fn unshifted_char(vk: u16) -> Option<String> {
    let data = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) };
    let c = char::from_u32(data & 0xFFFF).filter(|c| *c != '\0' && !c.is_control() && !c.is_whitespace())?;
    Some(c.to_ascii_lowercase().to_string())
}

/// Lets go of the modifier keys that this thread's key state takes for held while nobody holds them. `true` when there was one.
///
/// WHY (issue 6684: back from Paint, every click in rustyfiles selected one more file, as with Ctrl held, and only in rustyfiles). A
/// click reads Ctrl, Shift and Alt from the key state of the window's thread, and that state only hears of a key that is let go
/// while the thread gets the keyboard. The keys themselves (`GetAsyncKeyState`) are asked when the window comes to the front. What
/// leaves the state wrong is not known yet, so it is written to the log.
pub fn let_go_of_stale_modifiers() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyboardState, SetKeyboardState};
    let mut state = [0u8; 256];
    if unsafe { GetKeyboardState(&mut state) }.is_err() {
        return false;
    }
    let stale = stale_modifiers(&state, |vk| (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0);
    if stale.is_empty() {
        return false;
    }
    for vk in &stale {
        state[*vk as usize] &= !0x80;
    }
    let done = unsafe { SetKeyboardState(&state) }.is_ok();
    log::warn!("keys: the window came to the front with keys {stale:02x?} taken for held while nobody holds them (let go: {done})");
    done
}

/// The modifier keys (Shift, Ctrl, Alt, their left and right ones, Win) that are down in `state` and not `held`.
fn stale_modifiers(state: &[u8; 256], held: impl Fn(u16) -> bool) -> Vec<u16> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT};
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LSHIFT, VK_RSHIFT, VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN]
        .into_iter()
        .map(|k| k.0)
        .filter(|vk| state[*vk as usize] & 0x80 != 0 && !held(*vk))
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_modifiers_nobody_holds_are_let_go() {
        let mut state = [0u8; 256];
        for vk in [0x10, 0x11, 0xA2, 0x41, 0x01] {
            state[vk] = 0x80; // Shift, Ctrl, left Ctrl, A and the left mouse button
        }
        state[0x14] = 0x01; // Caps Lock is on, not held
        assert_eq!(super::stale_modifiers(&state, |vk| vk == 0x10), [0x11, 0xA2], "Shift is really held; A and the button are no modifiers");
        assert!(super::stale_modifiers(&state, |_| true).is_empty());
        assert!(super::stale_modifiers(&[0; 256], |_| false).is_empty());
    }

    #[test]
    fn digits_have_shifted_chars() {
        // every common layout puts a printable character on Shift+2: a symbol on US and Turkish Q ("@", "'"), the digit itself on
        // French AZERTY, where the digits are the shifted characters (issue 1202: the test asked for "not 2" and failed there)
        let c = super::shifted_char(0x32).expect("shift+2");
        assert_eq!(c.chars().count(), 1, "{c:?}");
    }
}
