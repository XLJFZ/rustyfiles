#![allow(dead_code)]
//! Pure, zero-allocation virtual-key constants, modifier tracking, and bitsets shared between
//! `rf-win` and `rf-elevate`.
//!
//! This module intentionally uses only `core`/`std` primitives (no locks, no allocation, no logging, no `windows` imports)
//! so `rf-elevate` can compile it directly via `#[path]` and `rf-win::winkey` hook-callback scans stay satisfied.

/// Unassigned virtual key used to suppress Windows' native Start menu or Alt menu bar activation.
pub const MASK_VK: u16 = 0xE8;

/// `dwExtraInfo` stamped onto every `SendInput` event from our keyboard layers ("RFKY").
pub const MASK_TAG: usize = 0x5246_4B59;

pub const VK_TAB: u32 = 0x09;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_SHIFT: u32 = 0x10;
pub const VK_CONTROL: u32 = 0x11;
pub const VK_MENU: u32 = 0x12;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_SPACE: u32 = 0x20;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;
pub const VK_DELETE: u32 = 0x2E;
pub const VK_A: u32 = 0x41;
pub const VK_D: u32 = 0x44;
pub const VK_E: u32 = 0x45;
pub const VK_I: u32 = 0x49;
pub const VK_N: u32 = 0x4E;
pub const VK_Q: u32 = 0x51;
pub const VK_R: u32 = 0x52;
pub const VK_S: u32 = 0x53;
pub const VK_W: u32 = 0x57;
pub const VK_X: u32 = 0x58;
pub const VK_LWIN: u32 = 0x5B;
pub const VK_RWIN: u32 = 0x5C;
pub const VK_LSHIFT: u32 = 0xA0;
pub const VK_RSHIFT: u32 = 0xA1;
pub const VK_LCONTROL: u32 = 0xA2;
pub const VK_RCONTROL: u32 = 0xA3;
pub const VK_LMENU: u32 = 0xA4;
pub const VK_RMENU: u32 = 0xA5;
pub const VK_OEM_PERIOD: u32 = 0xBE;

/// Physical scan code of the key above Tab (US backtick), independent of keyboard layout.
pub const SCAN_ABOVE_TAB: u32 = 0x29;

/// `KBDLLHOOKSTRUCT.flags`: Alt is down / the event was injected.
pub const LLKHF_ALTDOWN: u32 = 0x20;
pub const LLKHF_INJECTED: u32 = 0x10;

/// Keyboard virtual-key range probed for silent dual-hook drops (excludes mouse buttons `0x01..=0x06`, undefined `0x07`, and `0xFF`).
pub const KEYBOARD_VK_FIRST: u32 = 0x08;
pub const KEYBOARD_VK_LAST: u32 = 0xFE;

#[inline]
pub const fn is_win(vk: u32) -> bool {
    vk == VK_LWIN || vk == VK_RWIN
}

#[inline]
pub const fn is_shift(vk: u32) -> bool {
    vk == VK_SHIFT || vk == VK_LSHIFT || vk == VK_RSHIFT
}

#[inline]
pub const fn is_ctrl(vk: u32) -> bool {
    vk == VK_CONTROL || vk == VK_LCONTROL || vk == VK_RCONTROL
}

#[inline]
pub const fn is_modifier(vk: u32) -> bool {
    matches!(
        vk,
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU
    )
}

/// Zero-allocation 256-bit virtual-key bitset (`vk < 256`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyBits(pub [u64; 4]);

impl KeyBits {
    pub const fn new() -> Self {
        Self([0; 4])
    }

    #[inline]
    pub fn set(&mut self, vk: u32, down: bool) {
        if vk >= 256 {
            return;
        }
        let w = (vk >> 6) as usize;
        let b = 1u64 << (vk & 63);
        if down {
            self.0[w] |= b;
        } else {
            self.0[w] &= !b;
        }
    }

    #[inline]
    pub const fn has(&self, vk: u32) -> bool {
        if vk >= 256 {
            return false;
        }
        (self.0[(vk >> 6) as usize] & (1u64 << (vk & 63))) != 0
    }

    #[inline]
    pub fn clear(&mut self) {
        self.0 = [0; 4];
    }

    /// True when any bit is set in `self` that was clear in `prev`.
    #[inline]
    pub const fn has_new_from(&self, prev: &KeyBits) -> bool {
        ((self.0[0] & !prev.0[0])
            | (self.0[1] & !prev.0[1])
            | (self.0[2] & !prev.0[2])
            | (self.0[3] & !prev.0[3]))
            != 0
    }

    /// Builds a keyboard-only snapshot (`KEYBOARD_VK_FIRST..=KEYBOARD_VK_LAST`) from `is_down`.
    pub fn sample_keyboard<F: Fn(u32) -> bool>(is_down: F) -> Self {
        let mut bits = Self::new();
        let mut vk = KEYBOARD_VK_FIRST;
        while vk <= KEYBOARD_VK_LAST {
            if is_down(vk) {
                bits.set(vk, true);
            }
            vk += 1;
        }
        bits
    }

    pub fn prune<F: Fn(u32) -> bool>(&mut self, is_down: F) {
        for (i, word) in self.0.iter_mut().enumerate() {
            let mut w = *word;
            while w != 0 {
                let b = w.trailing_zeros();
                let vk = (i as u32) * 64 + b;
                if !is_down(vk) {
                    *word &= !(1u64 << b);
                }
                w &= w - 1;
            }
        }
    }
}

/// Detects keyboard activity that reached Windows (`gafAsyncKeyState`) while our `WH_KEYBOARD_LL`
/// hook saw zero events, without ever refreshing or reordering hooks on mouse movement or on keys
/// swallowed by an upstream third-party `WH_KEYBOARD_LL` hook.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SilentDropDetector {
    baseline: KeyBits,
    last_input: u32,
    seeded: bool,
}

impl SilentDropDetector {
    pub const fn new() -> Self {
        Self { baseline: KeyBits::new(), last_input: 0, seeded: false }
    }

    /// Clears the baseline whenever our hook heard events or the foreground window is out of reach / captured.
    #[inline]
    pub fn reset(&mut self) {
        self.seeded = false;
    }

    /// Evaluates one quiet heartbeat where our hook count did not advance.
    ///
    /// Returns `true` only when session input advanced, at least one keyboard key in `0x08..=0xFE`
    /// newly transitioned from up to down in `gafAsyncKeyState`, and `hook_moved()` remained `false`
    /// immediately after sampling.
    pub fn step<P, M>(&mut self, cur_input: u32, sample_down: P, hook_moved: M) -> bool
    where
        P: FnOnce() -> KeyBits,
        M: FnOnce() -> bool,
    {
        if !self.seeded {
            let down = sample_down();
            if hook_moved() {
                self.seeded = false;
                return false;
            }
            self.baseline = down;
            self.last_input = cur_input;
            self.seeded = true;
            return false;
        }
        if cur_input == self.last_input {
            return false;
        }
        self.last_input = cur_input;
        let down = sample_down();
        if hook_moved() {
            self.seeded = false;
            return false;
        }
        let newly_down = down.has_new_from(&self.baseline);
        self.baseline = down;
        newly_down
    }
}

/// Which Shift and Ctrl keys are down, kept from the hook's own key events and reconciled via `GetAsyncKeyState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    lshift: bool,
    rshift: bool,
    lctrl: bool,
    rctrl: bool,
}

impl Mods {
    /// The state when the hook starts (`GetAsyncKeyState` of each key, read by the caller).
    pub const fn seeded(lshift: bool, rshift: bool, lctrl: bool, rctrl: bool) -> Self {
        Self { lshift, rshift, lctrl, rctrl }
    }

    /// One key event. The generic codes (`VK_SHIFT`, `VK_CONTROL`) are not sent to a low-level hook, but count if they come.
    pub fn observe(&mut self, vk: u32, down: bool) {
        match vk {
            VK_LSHIFT | VK_SHIFT => self.lshift = down,
            VK_RSHIFT => self.rshift = down,
            VK_LCONTROL | VK_CONTROL => self.lctrl = down,
            VK_RCONTROL => self.rctrl = down,
            _ => {}
        }
    }

    pub const fn shift(&self) -> bool {
        self.lshift || self.rshift
    }

    pub const fn ctrl(&self) -> bool {
        self.lctrl || self.rctrl
    }

    pub fn clear_shift(&mut self) {
        self.lshift = false;
        self.rshift = false;
    }

    pub fn clear_ctrl(&mut self) {
        self.lctrl = false;
        self.rctrl = false;
    }

    pub fn reconcile<P: Fn(u32) -> bool>(&mut self, vk: u32, down: bool, probe: &P) {
        let shift_press = down && is_shift(vk);
        let ctrl_press = down && is_ctrl(vk);
        if self.shift() && !shift_press && !probe(VK_LSHIFT) && !probe(VK_RSHIFT) && !probe(VK_SHIFT) {
            self.clear_shift();
        }
        if self.ctrl() && !ctrl_press && !probe(VK_LCONTROL) && !probe(VK_RCONTROL) && !probe(VK_CONTROL) {
            self.clear_ctrl();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{KeyBits, SilentDropDetector, VK_A, VK_LWIN};

    #[test]
    fn silent_drop_detector_fires_only_on_new_keyboard_downs_without_hook_activity() {
        let mut d = SilentDropDetector::new();
        let mut stuck = KeyBits::new();
        stuck.set(0xFE, true); // stuck vendor OEM key present from the start

        // Initial seed records already-down keys without firing.
        assert!(!d.step(10, || stuck, || false));
        // Idle ticks and mouse-only ticks (cur_input changes, only stuck key remains down) never fire.
        assert!(!d.step(10, || stuck, || false));
        assert!(!d.step(20, || stuck, || false));

        // A newly pressed key while hook_moved is true resets instead of firing.
        let mut with_a = stuck;
        with_a.set(VK_A, true);
        assert!(!d.step(30, || with_a, || true));

        // Re-seed after reset, then press Win while hook_moved stays false: fires once for the new transition.
        assert!(!d.step(30, || stuck, || false));
        let mut with_win = stuck;
        with_win.set(VK_LWIN, true);
        assert!(d.step(40, || with_win, || false));
        // Holding the same key without new transitions does not double-count on the next mouse tick.
        assert!(!d.step(50, || with_win, || false));
    }
}
