//! The decision of the keyboard layer: for each key event the hook gives, swallow it or not, and what to tell the interface. This is
//! the CALLBACK of the one hook; it runs on the hook thread and obeys the hook's rules:
//!
//! * it never blocks, allocates, logs, takes a lock or touches COM: it reads and writes the atomics of [`Shared`], its own `Copy`
//!   fields, and posts to the queue. Panel presses carry the mask request to the dispatcher.
//! * it decides from the event alone and from state it keeps itself, so it cannot be held up by the interface thread;
//! * a test scans this file for allocation, locks and logging (`mod.rs`).
//!
//! THE RULES, each pinned by a test below with a name that says it:
//! 1. FAIL OPEN: when the interface's heartbeat is stale or was never made, or a full-screen program is in front, every key passes
//!    and nothing is posted for a new press.
//! 2. A key-up follows its key-down: a release is swallowed if and only if the press was (the chord's set of swallowed keys decides,
//!    and it is consulted for every release, also while the layer stands down, and by the key's own identity: Ctrl pressed in between
//!    does not change which key a release is).
//! 3. Alt and the modifiers themselves are never swallowed, neither pressed nor released, and a Windows key press is never swallowed.
//!    A physical Windows key release is swallowed ONLY on a clean tap (`WinOutcome::Tap`) when `send_tap_mask` succeeds (atomically
//!    replaced by `[0xE8 down, 0xE8 up, Win up]`); if `send_tap_mask` fails or in log-only mode, the physical release passes too.
//!    Win+anything passes (for the Windows key itself).
//! 4. Injected events pass except for Win+E and Win+Space when rustyfiles owns the shortcut. The dock's Start tap and the mask key still pass.
//! 5. When the switcher could not be opened the chord is given up at once: Alt+Tab goes to Windows until Alt is released.
//! 6. LOG ONLY (`RUSTYFILES_KEYS_LOG_ONLY=1`): the layer decides and posts, so that the interface can log, but swallows nothing and
//!    sends no mask key.
//! 7. Stood down (or switched off) in the middle of a chord: the chord is closed and the interface is told (`Lost`) so that it closes
//!    the switcher; the releases of what was swallowed are still swallowed.
//! 8. Win+E, Win+D, Win+R, Win+I, Win+., Win+V, Win+H and Win+Shift+S (`Shared::combos_on`, only while no Explorer is the shell): the press of E, D, . or V, with a Windows key
//!    alone down before it (or of S, with Shift also down and nothing else), is swallowed and posted; its auto-repeats are swallowed; its release is swallowed because its press was (also after the
//!    layer stood down); ONE mask key is sent for the hold, so that Windows' own Start does not open when the Windows key comes up
//!    (the system never saw a key between the press and the release). Beside Explorer only the enabled panel shortcuts use this route.
//!    Win+V waits for the listener.
//! 9. While the clipboard panel is open (`Shared::clip_open`, a lease the interface renews at each beat): Up, Down, Home, End, PageUp,
//!    PageDown, Enter, Esc and Delete, pressed with no Ctrl, Shift, Alt or Windows key held, are swallowed and posted as `ClipKey`
//!    (Enter, Esc and Delete once per press; the moves repeat). Every other key passes, so typing goes to the program in front;
//!    a key typed there with no Ctrl, Alt or Windows key held also closes the panel (it is posted as `ClipKey::Esc`): the user has
//!    moved on, and the next Enter must be a line break in what they write, not a paste.
//!    A release of a taken key is swallowed because its press was, also after the panel closed or the layer stood down; injected
//!    events and events told late pass.
//!    The tabbed panel tags every key with its session and adds Left, Right and Tab. Only Clipboard takes Delete. Its visible
//!    window renews the lease, so a heartbeat alone cannot revive a stalled or hidden grid.
//!    Only Emoji takes printable keys and Backspace. Its worker translates the fixed snapshots.
//! 10. Ctrl+Shift+Esc (`Shared::task_manager_on`, a setting; the interface only sets it while the HyperTask add-on is installed): the press
//!    of Esc with Ctrl and Shift both down and no Alt or Windows key is swallowed and posted as `TaskManager`; its auto-repeats are
//!    swallowed and not posted again; its release is swallowed because its press was (also after Ctrl or Shift came up, or the layer
//!    stood down). Ctrl and Shift themselves pass (rule 3). Not while the layer stands down (rule 1); injected and late events pass.
//! 11. The volume keys (`Shared::volume_on`, a setting; only beside Explorer): Explorer shows its pop-up for the KEY, not for the change of
//!    the volume, so the key is swallowed and posted as `Volume`, each auto-repeat too, and the interface changes the volume. Also in a
//!    full-screen program (there is nothing to open over it), and also for a key another program sends (a mouse's or a touchpad's own
//!    software; but not one of a lower integrity). With Alt or a Windows key down it passes, as it does with a stale heartbeat and with
//!    a remote PC's window in front, whose volume it is then. A release follows its press.
//! 12. Ctrl+Esc, Windows' other key for Start, is `StartTap` as well while the Windows key opens our Start and no Explorer is the shell
//!    (issue 7996: it brought up Windows' Start there). Beside Explorer it stays the way to Windows' own Start. Otherwise as rule 10.

use std::sync::Arc;

use super::keys::KeyBits;
use super::machine::{VK_D, VK_E, VK_H, VK_I, VK_LWIN, VK_X, VK_OEM_PERIOD, VK_R, VK_RWIN, VK_S, VK_SPACE, VK_V, WinMachine, WinOutcome, is_shift, is_win};
use super::mask::MaskSender;
use super::shared::PanelMode;
use super::queue::{ClipKey, EmojiEdit, EmojiKey, Posted};
use super::service::KeyProbe;
use super::shared::{Shared, Tracked};
use crate::switcher::chord::{Chord, Effect, Key};
use crate::switcher::hook::{
    LLKHF_ALTDOWN, Mods, RawKey, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_SHIFT, translate,
};

/// Mute, volume down, volume up.
const VK_VOLUME_MUTE: u32 = 0xAD;
const VK_VOLUME_UP: u32 = 0xAF;

/// The Esc key.
const VK_ESCAPE: u32 = 0x1B;

/// Which tracked keys reached the system, one flag each.
#[derive(Clone, Copy, Debug, Default)]
struct Held {
    lwin: bool,
    rwin: bool,
    lalt: bool,
    ralt: bool,
}

impl Held {
    fn tracked(&self) -> Tracked {
        Tracked { win: self.lwin || self.rwin, alt: self.lalt || self.ralt }
    }
}

pub struct KeyLayer {
    shared: Arc<Shared>,
    mask: Arc<dyn MaskSender>,
    win: WinMachine,
    chord: Chord,
    /// The number of the current opening of the switcher (0: none yet).
    seq: u16,
    /// The switcher could not be opened: Alt+Tab passes until Alt is released.
    given_up: bool,
    held: Held,
    /// Physical keys currently believed down (`!k.injected() && k.vk < 256`).
    phys_down: KeyBits,
    /// Snapshot of `phys_down` (excluding `Win`) taken when the first `Win` key goes down: auto-repeats of these pre-held keys
    /// neither spoil `combo_ok` nor trigger `Combo(...)` until released and pressed anew.
    pre_win_down: KeyBits,
    // Mouse Without Borders injects both keys. Keep these separate from physical presses and Start taps.
    remote_win: [bool; 2],
    /// None while up, otherwise whether we took the first press. Repeats and release follow it.
    remote_keys: [Option<bool>; 5],
    /// The keys whose press was swallowed and whose release is still to come, indexed by `combo_slot`.
    combo_down: [bool; 24],
    /// The mask key was sent for the current Windows-key hold because a chord of ours took a key.
    combo_masked: bool,
    /// The clipboard panel's keys whose press was swallowed and whose release is still to come, indexed by `ClipKey::index`.
    clip_down: [Option<u16>; ClipKey::ALL.len()],
    /// True when the held `clip_down` key was taken as a non-repeating edit chord (issue 5981).
    clip_once: [bool; ClipKey::ALL.len()],
    text_down: [u16; 256],
    /// True when the held `text_down` key was taken as a non-repeating shortcut like Ctrl+A/C/V/X (issue 5981).
    text_once: [bool; 256],
    locks: [bool; 2],
    lock_down: [bool; 2],
    /// The Esc of Ctrl+Shift+Esc was swallowed and its release is still to come (rule 10).
    task_manager_down: bool,
    /// The Esc of Ctrl+Esc was swallowed and its release is still to come (rule 12).
    start_esc_down: bool,
    /// The volume keys whose press was swallowed and whose release is still to come (rule 11), by their distance from the mute key.
    volume_down: [bool; 3],
    /// The keyboard's own state, asked once at the press of E or D (see `on_event`); `None` in the layer's unit tests that do not need it.
    probe: Option<Arc<dyn KeyProbe>>,
}

impl KeyLayer {
    /// A layer for a hook that has just come up; `win_left` and `win_right` say which Windows keys are down at this moment.
    pub fn new(shared: Arc<Shared>, mask: Arc<dyn MaskSender>, win_left: bool, win_right: bool) -> KeyLayer {
        let mut phys_down = KeyBits::default();
        phys_down.set(VK_LWIN, win_left);
        phys_down.set(VK_RWIN, win_right);
        KeyLayer {
            shared,
            mask,
            win: WinMachine::seeded(win_left, win_right),
            chord: Chord::new(),
            seq: 0,
            given_up: false,
            held: Held { lwin: win_left, rwin: win_right, ..Held::default() },
            phys_down,
            pre_win_down: KeyBits::default(),
            remote_win: [false; 2],
            remote_keys: [None; 5],
            combo_down: [false; 24],
            combo_masked: false,
            clip_down: [None; ClipKey::ALL.len()],
            clip_once: [false; ClipKey::ALL.len()],
            text_down: [0; 256],
            text_once: [false; 256],
            locks: [false; 2],
            lock_down: [false; 2],
            task_manager_down: false,
            start_esc_down: false,
            volume_down: [false; 3],
            probe: None,
        }
    }

    /// Seeds which Alt keys are already down when the hook starts, so their later release clears
    /// `shared.believed` instead of leaving Alt believed-down. When either Alt key is already held,
    /// the press was not seen by this layer (for example after a reinstall during an Alt+Tab hold
    /// started in a window the hook could not see), so give the rest of this hold to Windows until
    /// Alt is released instead of opening our switcher on top of Windows' own.
    pub fn with_alt_held(mut self, alt_left: bool, alt_right: bool) -> KeyLayer {
        self.held.lalt = alt_left;
        self.held.ralt = alt_right;
        self.phys_down.set(VK_LMENU, alt_left);
        self.phys_down.set(VK_RMENU, alt_right);
        if alt_left || alt_right {
            self.given_up = true;
        }
        self
    }

    /// The layer confirms a Windows key is really down (the keyboard's own state) before it takes E or D: a belief the hook's events
    /// left stale (a release it never saw: the secure desktop, a stalled hook) must not make it swallow a typed letter.
    pub fn with_probe(mut self, probe: Arc<dyn KeyProbe>) -> KeyLayer {
        self.probe = Some(probe);
        self
    }

    pub(super) fn seed_locks(&mut self, caps: bool, num: bool) {
        self.locks = [caps, num];
    }

    /// Reconciles `k.mods` against the keyboard probe when available: a Shift or Ctrl released over an
    /// elevated window (such as HyperTask after Ctrl+Shift+Esc) or the secure desktop never reaches the
    /// low-level hook and would otherwise leave `modifier_held` stuck true, breaking bare Win Start taps,
    /// Win+D/Win+E chords, and Alt+Tab.
    fn live_mods(&self, k: &RawKey) -> Mods {
        let mut mods = k.mods;
        let Some(p) = &self.probe else { return mods };
        // On a modifier's own press, GetAsyncKeyState has not updated yet until the hook callback returns.
        let shift_press = k.down && is_shift(k.vk);
        let ctrl_press = k.down && matches!(k.vk, VK_CONTROL | VK_LCONTROL | VK_RCONTROL);
        if mods.shift() && !shift_press && !p.down(VK_LSHIFT) && !p.down(VK_RSHIFT) && !p.down(VK_SHIFT) {
            mods.clear_shift();
        }
        if mods.ctrl() && !ctrl_press && !p.down(VK_LCONTROL) && !p.down(VK_RCONTROL) && !p.down(VK_CONTROL) {
            mods.clear_ctrl();
        }
        mods
    }

    fn snapshot_pre_win(&mut self) {
        self.phys_down.set(VK_LWIN, false);
        self.phys_down.set(VK_RWIN, false);
        if let Some(p) = &self.probe {
            self.phys_down.prune(|vk| p.down(vk));
        }
        self.pre_win_down = self.phys_down;
    }

    fn forget_win_held(&mut self) {
        self.win.forget_held();
        self.held.lwin = false;
        self.held.rwin = false;
        self.shared.set_believed(self.held.tracked());
        self.combo_masked = false;
        self.combo_down = [false; 24];
        self.phys_down.clear();
        self.pre_win_down.clear();
    }

    /// One key event. True: the key is swallowed.
    pub fn on_event(&mut self, k: &RawKey) -> bool {
        let mut raw = *k;
        raw.mods = self.live_mods(k);
        let k = &raw;
        if matches!(k.vk, 0x14 | 0x90) {
            let i = usize::from(k.vk == 0x90);
            if k.down && !self.lock_down[i] {
                self.locks[i] = !self.locks[i];
            }
            self.lock_down[i] = k.down;
        }
        if self.shared.take_forget_alt() {
            self.held.lalt = false;
            self.held.ralt = false;
            self.given_up = false;
        }
        if self.shared.take_forget_win() {
            self.forget_win_held();
        }
        // the switcher closed by itself, or could not be opened: the chord of that opening is over
        if let Some(r) = self.shared.take_reset()
            && r.seq == self.seq
        {
            self.chord.closed_elsewhere();
            if r.give_up {
                self.given_up = true;
            }
        }
        // (the switcher stands down for a stale beat and for an exclusive full-screen program; the Windows key only for a stale beat)
        let stand_down = self.shared.standing_down();
        let stale = self.shared.stale();
        let log_only = self.shared.log_only();

        if !k.injected() {
            if !k.down {
                self.phys_down.set(k.vk, false);
                self.pre_win_down.set(k.vk, false);
            } else if !is_win(k.vk) {
                self.phys_down.set(k.vk, true);
            }
        }

        // A remote keyboard is indistinguishable from other software input. Do not accept
        // lower-integrity events or route injected keys through the general shortcut machine.
        const LLKHF_LOWER_IL_INJECTED: u32 = 0x02;
        if let Some(taken) = self.volume_step(k, stale, log_only, k.flags & LLKHF_LOWER_IL_INJECTED != 0) {
            return taken;
        }
        if !k.injected() {
            // A physical Win hold cannot confirm a remote hold whose release was lost.
            match k.vk {
                VK_LWIN => self.remote_win[0] = false,
                VK_RWIN => self.remote_win[1] = false,
                _ => {}
            }
        } else if k.flags & LLKHF_LOWER_IL_INJECTED == 0 {
            match k.vk {
                VK_LWIN => self.remote_win[0] = k.down,
                VK_RWIN => self.remote_win[1] = k.down,
                // (Win+Tab too: a mouse's button that sends it, as its software does, opened nothing in shell mode, issue 5946)
                VK_E | VK_SPACE | super::machine::VK_TAB => {
                    // An injected pulse still cancels a pending physical Win tap.
                    self.win.feed(k.vk, k.down, true, false);
                    let (slot, combo) = match k.vk {
                        VK_E => (0, super::machine::Combo::Explorer),
                        VK_SPACE => (1, super::machine::Combo::NextLayout),
                        _ => (2, super::machine::Combo::TaskView),
                    };
                    if !k.down {
                        return self.remote_keys[slot].take().unwrap_or(false);
                    }
                    if let Some(taken) = self.remote_keys[slot] {
                        return taken;
                    }
                    self.remote_keys[slot] = Some(false);
                    if stale || !self.remote_win.contains(&true)
                        || k.mods.shift() || k.mods.ctrl() || k.flags & LLKHF_ALTDOWN != 0 {
                        return false;
                    }
                    let owns_combo = (self.shared.win_on() && self.shared.combos_on())
                        || (k.vk == VK_E && self.shared.win_e_on());
                    if !owns_combo {
                        return false;
                    }
                    // A lost remote Win release must not turn ordinary typing into shortcuts.
                    if let Some(probe) = &self.probe {
                        self.remote_win[0] = self.remote_win[0] && probe.down(VK_LWIN);
                        self.remote_win[1] = self.remote_win[1] && probe.down(VK_RWIN);
                    }
                    if self.remote_win.contains(&true) {
                        self.remote_keys[slot] = Some(!log_only);
                        self.send_mask(log_only);
                        self.shared.post(Posted::WinCombo(combo));
                        return !log_only;
                    }
                }
                // Win+. and Win+V from a mouse's button, as its software sends them: Windows' own panel came up (issue 6166). Only while
                // such a Windows key is down, or for the release of a press seen then: a period or V a program types goes its usual way.
                VK_OEM_PERIOD | VK_V if self.remote_win.contains(&true) || self.remote_keys[3 + usize::from(k.vk == VK_V)].is_some() => {
                    use crate::shellhost::input_panel::View;
                    self.win.feed(k.vk, k.down, true, false);
                    let (slot, view, on) = match k.vk {
                        VK_V => (4, View::Clipboard, self.shared.history_on()),
                        _ => (3, View::Emoji, self.shared.emoji_on()),
                    };
                    if !k.down {
                        return self.remote_keys[slot].take().unwrap_or(false);
                    }
                    if let Some(taken) = self.remote_keys[slot] {
                        return taken;
                    }
                    self.remote_keys[slot] = Some(false);
                    let ours = on && ((self.shared.win_on() && self.shared.combos_on()) || self.shared.panel_available(view));
                    if !ours || stand_down || log_only || self.shared.remote_in_front()
                        || k.mods.shift() || k.mods.ctrl() || k.flags & LLKHF_ALTDOWN != 0 {
                        return false;
                    }
                    if let Some(probe) = &self.probe {
                        self.remote_win[0] = self.remote_win[0] && probe.down(VK_LWIN);
                        self.remote_win[1] = self.remote_win[1] && probe.down(VK_RWIN);
                    }
                    // (a post that fails leaves the shortcut to Windows, as for the keyboard's own)
                    if !self.remote_win.contains(&true) || !self.shared.try_post_with_mask(Posted::WinCombo(super::machine::Combo::InputPanel(view)), true) {
                        return false;
                    }
                    self.remote_keys[slot] = Some(true);
                    return true;
                }
                _ => {}
            }
        }

        // If we believed a Windows key was held from an earlier chord, confirm with the keyboard probe before letting
        // a stale `combo_down` entry swallow a newly typed letter (for example when focus moved to an elevated window
        // or secure desktop before Win and D were released).
        if k.down && !k.injected() && !k.late && let Some(slot) = combo_slot(k.vk) && self.combo_down[slot] && self.win.any_down()
            && let Some(p) = &self.probe && !p.down(VK_LWIN) && !p.down(VK_RWIN)
        {
            self.forget_win_held();
            self.phys_down.set(k.vk, true);
        }
        // A fresh physical Windows-key hold cannot still carry an unreleased shortcut key from a previous hold whose
        // release was lost (for example over an elevated window): clear any leftover slot so Win+D/Win+E fires cleanly.
        if k.down && !k.injected() && !k.late && is_win(k.vk) && !self.win.any_down() {
            self.combo_down = [false; 24];
        }

        // ---- the keys of Win+E / Win+D that were taken: their repeats and their release follow their press, whatever state the layer is in
        if let Some(slot) = combo_slot(k.vk)
            && self.combo_down[slot]
        {
            // (an event a program sent is not the user's key: it is never ours to take, and it is not tracked here. A synthetic key-up
            // of E, sent by a remote-input tool or an IME while the real key is still held, must not end the tracking: the real key's
            // repeats and release would then reach the focused program after the press was swallowed)
            if !k.injected() {
                if !k.down {
                    self.combo_down[slot] = false;
                    // the machine has to see the release too, or the next press of the same key (Windows key still held) is taken for
                    // an auto-repeat of this one and passes to the focused program
                    self.win.feed(k.vk, false, false, false);
                }
                return !log_only;
            }
        }

        // ---- the Windows key
        let mut taken = false;
        // (with only Win+E or Win+X wanted the Windows key is watched for that chord alone: its tap stays Windows')
        let win_key = self.shared.win_on();
        let win_active = (win_key || self.shared.win_e_on() || self.shared.system_menu_on() || self.shared.emoji_on() || self.shared.history_on())
            && !stale
            && !self.shared.remote_in_front();
        // A Windows key that came in while the callback sat in its own SendInput passed to the system long ago, with no mask between
        // its press and release. Acting on it now (a tap: a second Start toggle and a mask that comes too late) would open OUR Start
        // on top of the Windows one that has opened already (issue 3238): it must never arm StartTap, though if Win went down while
        // the layer is active a subsequent Win+D / Win+E chord on this hold still works.
        if k.late {
            if win_active && !k.injected() && is_win(k.vk) && k.down {
                if !self.win.any_down() {
                    self.combo_down = [false; 24];
                    self.snapshot_pre_win();
                }
                self.phys_down.set(k.vk, true);
                let alt = (k.flags & LLKHF_ALTDOWN != 0) || self.chord.is_open();
                let modifier_held = k.mods.shift() || k.mods.ctrl() || alt;
                let shift_only = k.mods.shift() && !k.mods.ctrl() && !alt;
                self.win.observe_late_win_down(k.vk, modifier_held, shift_only);
            } else {
                self.win.observe_unseen(k.vk, k.down, k.injected());
                if !self.win.any_down() {
                    self.combo_masked = false;
                }
            }
        } else if win_active {
            let shell_combos = win_key && self.shared.combos_on();
            // A permission for one key must never enable the other, Win+Tab or Win+Space.
            use crate::shellhost::input_panel::View;
            let own_panel = match k.vk {
                VK_OEM_PERIOD => self.shared.emoji_on() && (shell_combos || self.shared.panel_available(View::Emoji)),
                VK_V => self.shared.history_on() && (shell_combos || self.shared.panel_available(View::Clipboard)),
                _ => false,
            };
            let panel_key = if own_panel { !stand_down } else { shell_combos };
            // About to decide on a chord with a Windows key believed down: ask the keyboard once.
            // If neither Windows key is down, the belief is stale, so let the typing pass.
            if k.down && !k.injected() && combo_slot(k.vk).is_some() && (panel_key || !matches!(k.vk, VK_OEM_PERIOD | VK_V | VK_H | VK_SPACE | super::machine::VK_TAB)) &&
                self.win.any_down() && let Some(p) = &self.probe && !p.down(VK_LWIN) && !p.down(VK_RWIN) {
                self.forget_win_held();
                self.phys_down.set(k.vk, true);
            }
            if !k.injected() && k.down && is_win(k.vk) {
                if !self.win.any_down() {
                    self.snapshot_pre_win();
                }
                self.phys_down.set(k.vk, true);
            }
            if !k.injected() && k.down && !is_win(k.vk) && self.win.any_down() && self.pre_win_down.has(k.vk) {
                self.win.note_pre_held_repeat();
            } else {
                let alt = (k.flags & LLKHF_ALTDOWN != 0) || self.chord.is_open();
                let modifier_held = k.mods.shift() || k.mods.ctrl() || alt;
                // (Win+Shift+S needs to know that Shift is the ONLY modifier held)
                let shift_only = k.mods.shift() && !k.mods.ctrl() && !alt;
                let outcome = self.win.feed_ex(k.vk, k.down, k.injected(), modifier_held, shift_only, panel_key);
                // A chord the user keeps for another program (issue 4296): it is still followed, so that the hold is no tap and its repeats
                // are no second chord, but nothing is swallowed, masked or posted.
                let left = |c: super::machine::Combo| match c {
                    super::machine::Combo::Snip => self.shared.snip_left(),
                    super::machine::Combo::InputPanel(View::Clipboard) => !own_panel && self.shared.win_v_left(),
                    _ => false,
                };
                match outcome {
                    // At key-up the async state still reflects the preceding down. If a later hook
                    // kept that down for another desktop, let it receive the matching up as well.
                    WinOutcome::Tap if win_key && self.probe.as_ref().is_none_or(|p| p.down(k.vk)) => {
                        if log_only {
                            self.shared.post(Posted::StartTap);
                        } else if self.mask.send_tap_mask(k.vk as u16) {
                            if k.vk == VK_LWIN {
                                self.held.lwin = false;
                            } else if k.vk == VK_RWIN {
                                self.held.rwin = false;
                            }
                            self.shared.set_believed(self.held.tracked());
                            self.shared.post(Posted::StartTap);
                            taken = true;
                        } else {
                            self.shared.note_mask_failed();
                            self.shared.post(Posted::StartTap);
                        }
                    }
                    WinOutcome::Combo(c) if left(c) => {}
                    WinOutcome::Combo(c)
                        if own_panel
                            || (shell_combos
                                && !matches!(c, super::machine::Combo::Search | super::machine::Combo::ControlCentre | super::machine::Combo::Notifications))
                            || (c == super::machine::Combo::Explorer && self.shared.win_e_on())
                            || (matches!(c, super::machine::Combo::App(_)) && win_key && self.shared.digits_on())
                            || (c == super::machine::Combo::Search && win_key && self.shared.search_on())
                            || (c == super::machine::Combo::SystemMenu && self.shared.system_menu_on())
                            || (win_key && self.shared.panel_on(c)) =>
                    {
                        // A failed post must leave both halves of the shortcut to Windows.
                        let panel = matches!(c, super::machine::Combo::InputPanel(_));
                        let already_masked = self.combo_masked;
                        if panel && !self.shared.try_post_with_mask(Posted::WinCombo(c), !already_masked) {
                            self.shared.revoke_emoji(self.shared.emoji_session());
                            return false;
                        }
                        // one mask for the hold: the system will see the Windows key go down and up with nothing between
                        if !already_masked && !panel {
                            self.send_mask(log_only);
                        }
                        self.combo_masked = true;
                        if let Some(slot) = combo_slot(k.vk) {
                            self.combo_down[slot] = true;
                        }
                        if !panel {
                            self.shared.post(Posted::WinCombo(c));
                        }
                        taken = true;
                    }
                    _ => {}
                }
            }
            if !self.win.any_down() {
                self.combo_masked = false;
            }
        } else {
            if !k.injected() && k.down && is_win(k.vk) {
                self.phys_down.set(k.vk, true);
            }
            // (not looking, but the held Windows keys are still tracked: see the method)
            self.win.observe_unseen(k.vk, k.down, k.injected());
            if !self.win.any_down() {
                self.combo_masked = false;
            }
        }
        if taken {
            // the press is swallowed (in log-only mode nothing is: the layer only says what it would do)
            return !log_only;
        }

        // A shortcut left to Explorer must not leave our search field taking its typing.
        if k.down && !k.late && !k.injected() && self.win.any_down() && matches!(k.vk, VK_OEM_PERIOD | VK_V) {
            let session = self.shared.emoji_session();
            if session != 0 {
                self.shared.revoke_emoji(session);
            }
        }

        // ---- the clipboard panel's keys
        if let Some(taken) = self.clip_step(k, stale, log_only) {
            return taken;
        }

        // ---- Ctrl+Shift+Esc
        if let Some(taken) = self.task_manager_step(k, stand_down, log_only) {
            return taken;
        }

        // ---- Ctrl+Esc
        if let Some(taken) = self.start_esc_step(k, stand_down, log_only) {
            return taken;
        }

        // ---- Alt+Tab
        let swallow = self.chord_step(k, stand_down, log_only);
        let swallow = swallow && !log_only;
        self.note(k, swallow);
        self.shared.set_chord_held(self.chord.is_open_held());
        swallow
    }

    /// The clipboard panel's keys (rule 9). `Some(swallow)` when the event is one of its keys and was decided here, `None` otherwise.
    fn clip_step(&mut self, k: &RawKey, stale: bool, log_only: bool) -> Option<bool> {
        if k.injected() {
            return None;
        }
        let key = ClipKey::from_vk(k.vk);
        let (session, mode) = self.shared.panel_route();
        let no_alt = k.flags & LLKHF_ALTDOWN == 0 && !self.held.lalt && !self.held.ralt;
        let search_edit = if mode == PanelMode::Search {
            search_text_edit(k.vk, k.mods.ctrl(), k.mods.shift(), no_alt)
        } else {
            None
        };
        if matches!(k.vk, 0x08 | 0x20 | 0x30..=0x39 | 0x41..=0x5a | 0x60..=0x6f | 0xba..=0xc2 | 0xdb..=0xdf | 0xe2)
            || (k.vk == 0x2d && (self.text_down[0x2d] != 0 || search_edit.is_some()))
        {
            let slot = &mut self.text_down[k.vk as usize];
            let once = &mut self.text_once[k.vk as usize];
            let held = *slot;
            if held != 0 && !k.down {
                *slot = 0;
                *once = false;
                return Some(!log_only);
            }
            if held != 0 && *once {
                // Swallow auto-repeats of a non-repeating edit chord even if Ctrl came up first (issue 5981).
                return Some(!log_only);
            }
            let altgr = self.held.ralt && !self.held.lalt && k.mods.ctrl();
            let plain = !k.mods.ctrl() && no_alt;
            if session != 0 && mode == PanelMode::Search && !log_only && !stale && !k.late && k.down && !self.shared.standing_down()
                && !self.win.any_down() && (held == 0 || held == session)
            {
                if let Some(edit) = search_edit {
                    if self.shared.try_post(Posted::EmojiKey { key: EmojiKey::Edit(edit), session }) {
                        *slot = session;
                        *once = !edit.repeats();
                        return Some(true);
                    }
                    return Some(held != 0);
                }
                if k.vk != 0x2d && (plain || (altgr && k.vk != 0x08)) {
                    let key = if k.vk == 0x08 {
                        EmojiKey::Backspace
                    } else {
                        EmojiKey::Text { vk: k.vk as u8, scan: k.scan as u16, extended: k.flags & 1 != 0,
                            shift: k.mods.shift(), altgr, caps: self.locks[0], num: self.locks[1] }
                    };
                    if self.shared.try_post(Posted::EmojiKey { key, session }) {
                        *slot = session;
                        return Some(true);
                    }
                    return Some(held != 0);
                }
            }
            if held != 0 {
                return Some(!log_only);
            }
        }
        if session != 0 && k.down && !k.late && matches!(k.vk, 0x15..=0x1a | 0x1c..=0x1f | 0xe5) {
            // Give IME mode changes and composition back to the document immediately.
            self.shared.revoke_emoji(session);
            return None;
        }
        let clean = !stale && !k.late && no_alt && !self.win.any_down();
        let plain = clean && !k.mods.ctrl();
        if let Some(key) = key && let Some(held) = self.clip_down[key.index()] {
            if !k.down {
                self.clip_down[key.index()] = None;
                self.clip_once[key.index()] = false;
            } else if !self.clip_once[key.index()] && held == session && clean {
                if session != 0 && !self.shared.standing_down() {
                    if mode == PanelMode::Search && let Some(edit) = search_nav_edit(key, k.mods.ctrl(), k.mods.shift()) {
                        if edit.repeats() {
                            self.shared.post(Posted::EmojiKey { key: EmojiKey::Edit(edit), session });
                        }
                    } else if !k.mods.ctrl() && !k.mods.shift() && key.repeats() {
                        self.shared.post(Posted::EmojiKey { key: EmojiKey::Nav(key), session });
                    }
                } else if session == 0 && plain && !k.mods.shift() && key.repeats() && self.shared.clip_open() {
                    self.shared.post(Posted::ClipKey(key));
                }
            }
            return Some(!log_only);
        }
        if session != 0 && mode == PanelMode::Search && clean && k.down && !self.shared.standing_down()
            && let Some(key) = key && let Some(edit) = search_nav_edit(key, k.mods.ctrl(), k.mods.shift())
        {
            if !self.shared.try_post(Posted::EmojiKey { key: EmojiKey::Edit(edit), session }) {
                return None;
            }
            self.clip_down[key.index()] = Some(session);
            self.clip_once[key.index()] = !edit.repeats();
            return Some(!log_only);
        }
        if !plain || !k.down {
            return None;
        }
        let emoji = session != 0;
        if (emoji && self.shared.standing_down()) || (!emoji && !self.shared.clip_open()) {
            return None;
        }
        let post = |key| if emoji {
            let key = if key == ClipKey::Tab && k.mods.shift() { EmojiKey::BackTab } else { EmojiKey::Nav(key) };
            Posted::EmojiKey { key, session }
        } else { Posted::ClipKey(key) };
        let Some(key) = key.filter(|key| match key {
            ClipKey::Left | ClipKey::Right | ClipKey::Tab => emoji,
            ClipKey::Delete => !emoji || mode == PanelMode::Clipboard,
            _ => true,
        }) else {
            if !matches!(k.vk, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0x90 | 0x91 | 0xA0..=0xA5) {
                if emoji {
                    self.shared.revoke_emoji(session);
                } else {
                    self.shared.post(post(ClipKey::Esc));
                }
            }
            return None;
        };
        if k.mods.shift() && key != ClipKey::Tab || !self.shared.try_post(post(key)) {
            return None;
        }
        self.clip_down[key.index()] = Some(session);
        Some(!log_only)
    }

    /// Ctrl+Shift+Esc (rule 10). `Some(swallow)` when the event is the Esc of that chord (or the follow-up of one taken) and was decided
    /// here, `None` otherwise.
    fn task_manager_step(&mut self, k: &RawKey, stand_down: bool, log_only: bool) -> Option<bool> {
        if k.vk != VK_ESCAPE {
            return None;
        }
        if !k.down {
            // a release follows its press, whatever state the layer is in
            if self.task_manager_down && !k.injected() {
                self.task_manager_down = false;
                return Some(!log_only);
            }
            return None;
        }
        if k.injected() || k.late {
            return None;
        }
        if self.task_manager_down {
            // an auto-repeat of the press we took: swallowed quietly, not posted again
            return Some(!log_only);
        }
        let alt = k.flags & LLKHF_ALTDOWN != 0;
        if stand_down || !self.shared.task_manager_on() || !k.mods.ctrl() || !k.mods.shift() || alt || self.win.any_down() {
            return None;
        }
        self.task_manager_down = true;
        self.shared.post(Posted::TaskManager);
        Some(!log_only)
    }

    /// Ctrl+Esc (rule 12). `Some(swallow)` as in [`Self::task_manager_step`].
    fn start_esc_step(&mut self, k: &RawKey, stand_down: bool, log_only: bool) -> Option<bool> {
        if k.vk != VK_ESCAPE || k.injected() {
            return None;
        }
        if !k.down {
            return std::mem::take(&mut self.start_esc_down).then_some(!log_only);
        }
        if k.late {
            return None;
        }
        if self.start_esc_down {
            return Some(!log_only);
        }
        let alt = k.flags & LLKHF_ALTDOWN != 0;
        let ours = self.shared.win_on() && self.shared.combos_on();
        // (an open Alt+Tab list takes Esc itself)
        if stand_down || !ours || !k.mods.ctrl() || k.mods.shift() || alt || self.win.any_down() || self.chord.is_open() {
            return None;
        }
        self.start_esc_down = true;
        self.shared.post(Posted::StartTap);
        Some(!log_only)
    }

    /// The volume keys (rule 11). `Some(swallow)` when the event is one of them and was taken here, `None` when it goes its usual way.
    fn volume_step(&mut self, k: &RawKey, stale: bool, log_only: bool, untrusted: bool) -> Option<bool> {
        use crate::shellhost::appcmd::VolumeAction;
        if !(VK_VOLUME_MUTE..=VK_VOLUME_UP).contains(&k.vk) {
            return None;
        }
        let i = (k.vk - VK_VOLUME_MUTE) as usize;
        if !k.down {
            return std::mem::take(&mut self.volume_down[i]).then_some(!log_only);
        }
        let other = k.flags & LLKHF_ALTDOWN != 0 || self.win.any_down();
        if stale || k.late || untrusted || other || !self.shared.volume_on() || self.shared.remote_in_front() {
            // (an auto-repeat of a press that was taken while this changed goes to Windows, and its release with it)
            self.volume_down[i] = false;
            return None;
        }
        // (a held mute key toggles once; the other two go on for as long as they are held, as Windows' do)
        let repeat = std::mem::replace(&mut self.volume_down[i], true);
        let action = [VolumeAction::ToggleMute, VolumeAction::Down, VolumeAction::Up][i];
        if !(repeat && action == VolumeAction::ToggleMute) {
            self.shared.post(Posted::Volume(action));
        }
        Some(!log_only)
    }

    fn chord_step(&mut self, k: &RawKey, stand_down: bool, log_only: bool) -> bool {
        let mut input = translate(k.vk, k.scan, k.flags, k.down, k.mods);
        // Alt+` left to the program in front (a setting, issue 4712): its press opens nothing and is not swallowed. Only the press of a
        // closed chord: a release still follows its press (rule 2), and an open switcher still steps with the key.
        if k.down && input.key == Key::Grave && !self.chord.is_open() && self.shared.grave_left() {
            input.key = Key::Other;
        }
        if !k.down {
            // A release always goes through the chord, whatever the layer's state: it is swallowed exactly when its press was.
            let r = self.chord.feed(input);
            if input.key == Key::Alt && !input.injected {
                self.given_up = false;
            }
            if r.mask_alt {
                self.send_mask(log_only);
            }
            if let Some(e) = r.effect {
                self.post_effect(e);
            }
            return r.swallow;
        }
        // If Alt is down (LLKHF_ALTDOWN) on a Tab press while no chord is open and the hook never saw Alt go down,
        // Alt+Tab started in a window our hook could not see (such as an elevated app under UIPI), so Windows' own
        // switcher is already open. Give the rest of this hold to Windows until Alt is released (issue 4128).
        if !self.chord.is_open()
            && !self.held.lalt
            && !self.held.ralt
            && input.key == Key::Tab
            && k.flags & LLKHF_ALTDOWN != 0
            && !input.injected
        {
            self.given_up = true;
            return false;
        }
        if self.shared.alt_on() && !stand_down && !self.given_up {
            let r = self.chord.feed(input);
            // (a key swallowed under Alt+Shift: Windows must see one between them, or Shift's release changes the keyboard language)
            if r.mask_alt {
                self.send_mask(log_only);
            }
            if let Some(e) = r.effect {
                if matches!(e, Effect::Open { .. }) {
                    self.seq = self.shared.next_seq();
                }
                self.post_effect(e);
            }
            return r.swallow;
        }
        // A Tab that went to Windows because the switcher stood down (a full-screen program in front) gives the whole chord to
        // Windows, until Alt is released. Without this the next Tab of the same hold was ours: by then Windows' own switcher is the
        // window in front, the stand-down is over, and our switcher opened behind Windows' and took the keys from it (reported on
        // Windows 10, 2026-12-18: "on the second press rustyfiles' Alt+Tab appears behind Windows'").
        // A stale heartbeat also passes the first Tab to Windows. Keep that choice until Alt is released.
        if stand_down && input.key == Key::Tab && k.flags & LLKHF_ALTDOWN != 0 && !input.injected {
            self.given_up = true;
        }
        // A press while the chord is not ours to run: it passes. If a chord was open, it ends here.
        if self.chord.is_open() {
            self.chord.closed_elsewhere();
            self.shared.post(Posted::Lost);
        }
        false
    }

    fn post_effect(&self, effect: Effect) {
        self.shared.post(Posted::Chord { effect, seq: self.seq });
    }

    fn send_mask(&self, log_only: bool) {
        if !log_only && !self.mask.send() {
            self.shared.note_mask_failed();
        }
    }

    /// Keeps what the layer believes about the tracked keys (the Windows keys and Alt, which are never swallowed). The keyboard's own
    /// state, which the heartbeat compares this with, follows every one of their events, injected ones too.
    fn note(&mut self, k: &RawKey, swallowed: bool) {
        if swallowed {
            return;
        }
        let slot = match k.vk {
            VK_LWIN => &mut self.held.lwin,
            VK_RWIN => &mut self.held.rwin,
            VK_LMENU | VK_MENU => &mut self.held.lalt,
            VK_RMENU => &mut self.held.ralt,
            _ => return,
        };
        if *slot != k.down {
            *slot = k.down;
            self.shared.set_believed(self.held.tracked());
        }
    }
}

/// Where a taken virtual key's press is tracked.
fn combo_slot(vk: u32) -> Option<usize> {
    match vk {
        VK_E => Some(0),
        VK_D => Some(1),
        VK_S => Some(2),
        // (Win+1 .. Win+9)
        0x31..=0x39 => Some(3 + (vk - 0x31) as usize),
        // (Win+0, issue 2701)
        0x30 => Some(19),
        VK_OEM_PERIOD => Some(12),
        VK_V => Some(13),
        // (Win+R, issue 1075)
        VK_R => Some(14),
        // (Win+Space: the next keyboard layout)
        VK_SPACE => Some(15),
        // (Win+I: Windows Settings, issue 2279)
        VK_I => Some(16),
        // (Win+X: the system tools menu)
        VK_X => Some(17),
        // (Win+Q, with Win+S: the dock's search)
        super::machine::VK_Q => Some(18),
        // (Win+Tab with no Explorer: the switcher, issue 2731)
        super::machine::VK_TAB => Some(20),
        // (Win+A and Win+N: the dock's control centre and notifications)
        super::machine::VK_A => Some(21),
        super::machine::VK_N => Some(22),
        // (Win+H with no Explorer: voice typing, issue 8314)
        VK_H => Some(23),
        _ => None,
    }
}

/// Editing shortcuts belonging to the Emoji search box when Alt and Win are up (issue 5981).
fn search_text_edit(vk: u32, ctrl: bool, shift: bool, no_alt: bool) -> Option<EmojiEdit> {
    if !no_alt {
        return None;
    }
    match (vk, ctrl, shift) {
        (0x08, true, false) => Some(EmojiEdit::WordBackspace),
        (0x41, true, false) => Some(EmojiEdit::SelectAll),
        (0x43, true, false) | (0x2D, true, false) => Some(EmojiEdit::Copy),
        (0x56, true, _) | (0x2D, false, true) => Some(EmojiEdit::Paste),
        (0x58, true, false) => Some(EmojiEdit::Cut),
        _ => None,
    }
}

/// Cursor-movement, selection, and delete keys belonging to the Emoji search box (issue 5981).
fn search_nav_edit(key: ClipKey, ctrl: bool, shift: bool) -> Option<EmojiEdit> {
    match key {
        ClipKey::Left if ctrl || shift => Some(EmojiEdit::MoveLeft { word: ctrl, extend: shift }),
        ClipKey::Right if ctrl || shift => Some(EmojiEdit::MoveRight { word: ctrl, extend: shift }),
        ClipKey::Home if ctrl || shift => Some(EmojiEdit::MoveHome { extend: shift }),
        ClipKey::End if ctrl || shift => Some(EmojiEdit::MoveEnd { extend: shift }),
        ClipKey::Delete => match (ctrl, shift) {
            (false, false) => Some(EmojiEdit::Delete),
            (true, false) => Some(EmojiEdit::WordDelete),
            (false, true) => Some(EmojiEdit::Cut),
            (true, true) => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::switcher::chord::Scope;
    use crate::switcher::hook::{FakeFeed, KeyFeed, LLKHF_INJECTED, VK_LCONTROL, VK_LSHIFT, VK_TAB};
    use crate::winkey::fakes::FakeMask;
    use crate::winkey::shared::{Clock, STALE_AFTER_MS};

    const A: u32 = 0x41;
    const LEFT: u32 = 0x25;
    const ESC: u32 = 0x1B;
    const GRAVE: u32 = 0xC0;
    const SCAN_TAB: u32 = 0x0F;
    const SCAN_ALT: u32 = 0x38;
    const SCAN_GRAVE: u32 = 0x29;
    const ALT_DOWN: u32 = LLKHF_ALTDOWN;

    /// A layer behind a fake feed, with a clock the test moves and a mask that counts.
    struct Rig {
        feed: FakeFeed,
        shared: Arc<Shared>,
        clock: Arc<Clock>,
        mask: Arc<FakeMask>,
    }

    fn rig_with(win: bool, alt: bool, log_only: bool) -> Rig {
        rig_probing(win, alt, log_only, None)
    }

    /// [`rig_with`] whose layer also asks a fake keyboard whether a Windows key is really down (what the service gives the real layer).
    fn rig_probing(win: bool, alt: bool, log_only: bool, probe: Option<Arc<crate::winkey::fakes::FakeProbe>>) -> Rig {
        let clock = Arc::new(Clock::manual());
        clock.set(10_000);
        let shared = Arc::new(Shared::new(clock.clone(), log_only));
        shared.set_wanted(win, alt);
        shared.beat(false);
        let mask = Arc::new(FakeMask::default());
        let mut layer = KeyLayer::new(shared.clone(), mask.clone(), false, false);
        if let Some(p) = probe {
            layer = layer.with_probe(p);
        }
        let mut feed = FakeFeed::default();
        feed.start_raw(Box::new(move |k| layer.on_event(k))).unwrap();
        Rig { feed, shared, clock, mask }
    }

    fn rig() -> Rig {
        rig_with(true, true, false)
    }

    impl Rig {
        fn key(&mut self, vk: u32, scan: u32, down: bool, alt: bool) -> bool {
            self.feed.push_raw(vk, scan, if alt { ALT_DOWN } else { 0 }, down)
        }
        fn win_down(&mut self, vk: u32) -> bool {
            self.feed.push_raw(vk, 0x5B, 0, true)
        }
        fn win_up(&mut self, vk: u32) -> bool {
            self.feed.push_raw(vk, 0x5B, 0, false)
        }
        fn alt_down(&mut self) -> bool {
            self.feed.push_raw(VK_LMENU, SCAN_ALT, ALT_DOWN, true)
        }
        fn alt_up(&mut self) -> bool {
            self.feed.push_raw(VK_LMENU, SCAN_ALT, 0, false)
        }
        fn tab_down(&mut self) -> bool {
            self.key(VK_TAB, SCAN_TAB, true, true)
        }
        fn tab_up(&mut self) -> bool {
            self.key(VK_TAB, SCAN_TAB, false, true)
        }
        fn posted(&self) -> Vec<Posted> {
            std::iter::from_fn(|| self.shared.dispatch(self.mask.as_ref())).collect()
        }
    }

    // ---------------------------------------------------------------- the Windows key

    #[test]
    fn a_clean_tap_of_the_windows_key_sends_the_mask_once_posts_one_start_toggle_and_replaces_the_release() {
        let mut r = rig();
        assert!(!r.win_down(VK_LWIN), "the press is never swallowed");
        assert_eq!(r.mask.sent(), 0, "nothing is sent on the press");
        assert!(r.win_up(VK_LWIN), "the physical release is swallowed and replaced atomically by the tap mask batch");
        assert!(!r.shared.believed().win, "believed Win state is cleared immediately");
        assert_eq!(r.mask.sent(), 1, "the atomic mask + Win-up batch went in during the release's callback");
        assert_eq!(r.posted(), vec![Posted::StartTap]);
    }

    #[test]
    fn a_tap_told_late_is_not_acted_on_and_the_next_tap_still_is() {
        // the second tap of a double tap came in while the first one's mask was inside SendInput: it passed already, so no Start
        // toggle and no mask now (issue 3238)
        let mut r = rig();
        r.feed.push_raw_late(VK_LWIN, 0x5B, 0, true);
        r.feed.push_raw_late(VK_LWIN, 0x5B, 0, false);
        assert_eq!(r.mask.sent(), 0, "a mask after the release has passed would be too late");
        assert_eq!(r.posted(), vec![]);
        // and the layer's belief is back in step: the next ordinary tap is a tap
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
        assert_eq!(r.mask.sent(), 1);
    }

    #[test]
    fn the_right_windows_key_taps_too() {
        let mut r = rig();
        assert!(!r.win_down(VK_RWIN));
        assert!(r.win_up(VK_RWIN));
        assert!(!r.shared.believed().win);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
        assert_eq!(r.mask.sent(), 1);
    }

    #[test]
    fn win_plus_anything_is_never_touched_nothing_swallowed_nothing_sent_nothing_posted() {
        let mut r = rig();
        for letter in [A, 0x45 /* E */, 0x44 /* D */, 0x4C /* L */, 0x09 /* Tab */, 0x31 /* 1 */] {
            assert!(!r.win_down(VK_LWIN));
            assert!(!r.feed.push_raw(letter, 0x1E, 0, true), "the chord's key passes");
            assert!(!r.feed.push_raw(letter, 0x1E, 0, false));
            assert!(!r.win_up(VK_LWIN));
        }
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn win_with_shift_or_ctrl_held_is_not_a_tap() {
        let mut r = rig();
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, true);
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, false);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn a_held_key_with_auto_repeat_released_is_one_tap_and_a_double_tap_is_two() {
        let mut r = rig();
        r.win_down(VK_LWIN);
        r.win_down(VK_LWIN);
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::StartTap, Posted::StartTap]);
        assert_eq!(r.mask.sent(), 2);
    }

    #[test]
    fn a_windows_key_that_was_already_down_when_the_hook_came_up_does_not_tap_on_its_release() {
        let clock = Arc::new(Clock::manual());
        clock.set(1);
        let shared = Arc::new(Shared::new(clock, false));
        shared.set_wanted(true, true);
        shared.beat(false);
        let mask = Arc::new(FakeMask::default());
        let mut layer = KeyLayer::new(shared.clone(), mask.clone(), true, false);
        let mut feed = FakeFeed::default();
        feed.start_raw(Box::new(move |k| layer.on_event(k))).unwrap();
        assert!(!feed.push_raw(VK_LWIN, 0x5B, 0, false));
        assert_eq!(mask.sent(), 0);
        assert!(shared.pop().is_none());
    }

    #[test]
    fn injected_windows_key_events_are_ignored_the_docks_own_start_button_goes_to_windows() {
        let mut r = rig();
        assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, false));
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn with_the_windows_key_setting_off_a_tap_passes_untouched() {
        let mut r = rig_with(false, true, false);
        r.win_down(VK_LWIN);
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn the_windows_key_setting_switched_on_in_the_middle_of_a_hold_does_not_tap_on_that_release() {
        let mut r = rig_with(false, false, false);
        r.win_down(VK_LWIN);
        r.shared.set_wanted(true, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![], "its press was not seen with the setting on");
    }

    // ---------------------------------------------------------------- Alt+Tab

    #[test]
    fn alt_tab_swallows_the_tab_and_its_release_posts_the_opening_and_masks_the_alt_release() {
        let mut r = rig();
        assert!(!r.alt_down(), "Alt itself is never swallowed");
        assert!(r.tab_down(), "the Tab is swallowed");
        assert!(r.tab_up(), "and its release is");
        assert!(!r.alt_up(), "the Alt release passes");
        assert_eq!(r.mask.sent(), 1, "a lone Alt release would light up the menu bar of the program in front");
        assert_eq!(
            r.posted(),
            vec![
                Posted::Chord { effect: Effect::Open { scope: Scope::AllWindows, backwards: false }, seq: 1 },
                Posted::Chord { effect: Effect::Choose, seq: 1 },
            ]
        );
    }

    /// The mask key of Alt+Shift+Tab goes in with the swallowed Tab, before Shift comes up: with nothing between Alt+Shift's press and
    /// release Windows changes the keyboard language. Alt+Shift alone sends nothing, so there it still does (issue 3569).
    #[test]
    fn stepping_back_masks_shift_and_a_plain_alt_shift_is_left_to_windows() {
        let mut r = rig();
        r.alt_down();
        r.feed.push_raw(VK_LSHIFT, 0x2A, ALT_DOWN, true);
        r.feed.push_raw(VK_LSHIFT, 0x2A, ALT_DOWN, false);
        assert_eq!(r.mask.sent(), 0, "no switcher: the language is Windows' to change");
        r.feed.push_raw(VK_LSHIFT, 0x2A, ALT_DOWN, true);
        assert!(r.tab_down());
        assert_eq!(r.mask.sent(), 1, "with the Tab");
        r.tab_up();
        assert!(!r.feed.push_raw(VK_LSHIFT, 0x2A, ALT_DOWN, false), "Shift's release is never swallowed");
        assert_eq!(r.mask.sent(), 1);
    }

    #[test]
    fn tab_shift_tab_the_key_above_tab_the_arrows_enter_and_escape_drive_the_switcher() {
        let mut r = rig();
        r.alt_down();
        assert!(r.tab_down());
        assert!(r.tab_up());
        assert!(r.tab_down(), "Tab again steps");
        r.tab_up();
        r.feed.push_raw(VK_LSHIFT, 0x2A, ALT_DOWN, true);
        assert!(r.key(VK_TAB, SCAN_TAB, true, true), "Shift+Tab steps back");
        r.key(VK_TAB, SCAN_TAB, false, true);
        r.feed.push_raw(VK_LSHIFT, 0x2A, ALT_DOWN, false);
        assert!(r.key(GRAVE, SCAN_GRAVE, true, true), "the key above Tab steps within the app");
        r.key(GRAVE, SCAN_GRAVE, false, true);
        assert!(r.key(LEFT, 0x4B, true, true), "an arrow moves");
        r.key(LEFT, 0x4B, false, true);
        assert!(r.key(ESC, 0x01, true, true), "Escape cancels");
        r.key(ESC, 0x01, false, true);
        let effects: Vec<Effect> = r
            .posted()
            .into_iter()
            .filter_map(|p| match p {
                Posted::Chord { effect, .. } => Some(effect),
                _ => None,
            })
            .collect();
        assert_eq!(
            effects,
            vec![
                Effect::Open { scope: Scope::AllWindows, backwards: false },
                Effect::Step { backwards: false },
                Effect::Step { backwards: true },
                Effect::Step { backwards: false },
                Effect::Move(crate::switcher::chord::Dir::Left),
                Effect::Cancel,
            ]
        );
    }

    #[test]
    fn alt_and_the_windows_keys_are_never_swallowed_in_any_state_of_the_chord() {
        let mut r = rig();
        for _ in 0..2 {
            assert!(!r.alt_down());
            assert!(r.tab_down());
            // while the chord is open
            assert!(!r.alt_down(), "Alt auto-repeat");
            assert!(!r.win_down(VK_LWIN));
            assert!(!r.win_up(VK_LWIN));
            assert!(!r.feed.push_raw(VK_RMENU, SCAN_ALT, ALT_DOWN, true));
            assert!(!r.feed.push_raw(VK_RMENU, SCAN_ALT, 0, false));
            r.tab_up();
            assert!(!r.alt_up());
        }
    }

    #[test]
    fn a_key_that_passed_down_has_its_release_passed_not_swallowed() {
        let mut r = rig();
        // Tab typed without Alt passes, and so does its release, wherever the chord is by then
        assert!(!r.key(VK_TAB, SCAN_TAB, true, false));
        r.alt_down();
        assert!(!r.key(VK_TAB, SCAN_TAB, false, true), "the Tab went down before Alt: its release is not ours");
        // an arrow pressed with no switcher open passes, and so does its release
        assert!(!r.key(LEFT, 0x4B, true, false));
        assert!(!r.key(LEFT, 0x4B, false, false));
        r.alt_up();
    }

    #[test]
    fn a_key_that_was_swallowed_down_has_its_release_swallowed_even_after_the_layer_stood_down() {
        let mut r = rig();
        r.alt_down();
        assert!(r.tab_down());
        // the interface stops answering
        r.clock.set(10_000 + STALE_AFTER_MS + 500);
        assert!(r.tab_up(), "the press never reached the program, so its release must not either");
        assert!(!r.alt_up());
    }

    #[test]
    fn a_press_while_the_layer_stands_down_passes_and_its_release_passes_after_the_layer_comes_back() {
        let mut r = rig();
        r.alt_down();
        r.tab_down();
        r.tab_up();
        r.clock.set(10_000 + STALE_AFTER_MS + 500); // stale
        assert!(!r.key(LEFT, 0x4B, true, true), "the chord was open: the arrow passes now");
        r.shared.beat(false); // the interface is back
        assert!(!r.key(LEFT, 0x4B, false, true), "the press passed, so the release passes");
        r.alt_up();
    }

    #[test]
    fn stale_heartbeat_fails_open_every_key_passes_and_nothing_is_swallowed_sent_or_posted() {
        let mut r = rig();
        r.clock.set(10_000 + STALE_AFTER_MS + 1);
        r.alt_down();
        assert!(!r.tab_down(), "Alt+Tab goes to Windows");
        assert!(!r.key(GRAVE, SCAN_GRAVE, true, true));
        r.tab_up();
        r.alt_up();
        r.win_down(VK_LWIN);
        assert!(!r.win_up(VK_LWIN), "Windows' own Start opens");
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn a_heartbeat_that_was_never_stamped_passes_every_key() {
        let clock = Arc::new(Clock::manual());
        let shared = Arc::new(Shared::new(clock, false));
        shared.set_wanted(true, true);
        let mask = Arc::new(FakeMask::default());
        let mut layer = KeyLayer::new(shared.clone(), mask.clone(), false, false);
        let mut feed = FakeFeed::default();
        feed.start_raw(Box::new(move |k| layer.on_event(k))).unwrap();
        feed.push_raw(VK_LMENU, SCAN_ALT, ALT_DOWN, true);
        assert!(!feed.push_raw(VK_TAB, SCAN_TAB, ALT_DOWN, true));
        feed.push_raw(VK_LWIN, 0x5B, 0, true);
        feed.push_raw(VK_LWIN, 0x5B, 0, false);
        assert_eq!(mask.sent(), 0);
        assert!(shared.pop().is_none());
    }

    #[test]
    fn after_a_stale_heartbeat_the_switcher_returns_on_the_next_alt_hold() {
        let mut r = rig();
        r.clock.set(10_000 + STALE_AFTER_MS + 1);
        r.alt_down();
        assert!(!r.tab_down());
        r.tab_up();
        r.shared.beat(false);
        assert!(!r.tab_down(), "Windows still owns this Alt hold");
        r.tab_up();
        assert!(r.posted().is_empty());
        r.alt_up();
        r.alt_down();
        assert!(r.tab_down(), "Alt+Tab is ours again on the next hold");
    }

    #[test]
    fn a_full_screen_program_in_front_stands_the_switcher_down_but_the_windows_key_stays_ours() {
        let mut r = rig();
        r.shared.beat(true);
        // Alt+Tab is Windows' own over a game
        r.alt_down();
        assert!(!r.tab_down());
        r.tab_up();
        r.alt_up();
        assert_eq!(r.posted(), vec![], "the switcher was not asked for");
        // the Windows key opens OUR Start there too: the mask keeps Windows' Start shut, the tap is posted
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.mask.sent(), 1);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
        // and nothing changes for it when the program leaves
        r.shared.beat(false);
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
        r.alt_down();
        assert!(r.tab_down(), "the switcher is back when the program leaves");
    }

    #[test]
    fn a_remote_desktop_client_in_front_keeps_alt_tab_and_the_windows_key_for_the_remote_pc() {
        // issue 4182: Chrome Remote Desktop / mstsc in front, the keys belong to the remote session
        let mut r = rig();
        r.shared.set_remote(true);
        r.alt_down();
        assert!(!r.tab_down(), "Alt+Tab passes to the remote client");
        r.tab_up();
        r.alt_up();
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![], "neither our switcher nor our Start was asked for");
        assert_eq!(r.mask.sent(), 0, "the Windows key was not masked, the client gets a plain tap");
        // the client leaves the front: both are ours again
        r.shared.set_remote(false);
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
        r.alt_down();
        assert!(r.tab_down());
    }

    #[test]
    fn a_chord_that_began_while_the_switcher_stood_down_stays_windows_own_until_alt_is_released() {
        let mut r = rig();
        r.shared.beat(true);
        r.alt_down();
        assert!(!r.tab_down(), "a full-screen program in front: Windows' switcher answers");
        r.tab_up();
        // Windows' switcher is the window in front now, so the stand-down is over, with Alt still held
        r.shared.beat(false);
        assert!(!r.tab_down(), "the same hold: the second Tab is Windows' too");
        r.tab_up();
        assert!(!r.tab_down());
        r.tab_up();
        r.alt_up();
        assert_eq!(r.posted(), vec![], "our switcher was never asked for");
        // the next chord is ours again
        r.alt_down();
        assert!(r.tab_down());
    }

    #[test]
    fn log_only_decides_and_posts_but_swallows_nothing_and_sends_nothing() {
        let mut r = rig_with(true, true, true);
        r.win_down(VK_LWIN);
        assert!(!r.win_up(VK_LWIN));
        r.alt_down();
        assert!(!r.tab_down(), "log-only: the Tab reaches Windows");
        assert!(!r.tab_up());
        assert!(!r.alt_up());
        assert_eq!(r.mask.sent(), 0, "no mask key in log-only mode");
        let p = r.posted();
        assert_eq!(p[0], Posted::StartTap, "the decision is posted, so that it can be logged");
        assert!(matches!(p[1], Posted::Chord { effect: Effect::Open { .. }, .. }));
    }

    #[test]
    fn when_the_switcher_could_not_be_opened_the_chord_is_given_up_at_once() {
        let mut r = rig();
        r.alt_down();
        assert!(r.tab_down());
        let seq = match r.posted()[0] {
            Posted::Chord { seq, .. } => seq,
            other => panic!("{other:?}"),
        };
        // the interface says: could not open
        r.shared.give_up(seq);
        assert!(r.tab_up(), "the press was swallowed: its release is too");
        assert!(!r.tab_down(), "and from now on the Tab goes to Windows");
        assert!(!r.key(GRAVE, SCAN_GRAVE, true, true));
        r.tab_up();
        assert!(!r.alt_up());
        assert_eq!(r.mask.sent(), 1, "the Tab that was swallowed still needs the Alt release masked");
        assert_eq!(r.posted(), vec![], "nothing more is posted");
        // after Alt is let go the next Alt+Tab is ours again
        r.alt_down();
        assert!(r.tab_down());
    }

    #[test]
    fn alt_tab_started_behind_uipi_gives_the_hold_to_windows_until_alt_is_released() {
        let mut r = rig();
        // Alt down and the first Tab were hidden by UIPI (elevated foreground window); Windows' own Alt+Tab opened
        // and took focus, so the hook sees the second Tab with LLKHF_ALTDOWN while neither Alt key is tracked as held.
        assert!(!r.tab_down(), "second Tab passes to Windows' switcher");
        assert!(!r.tab_up());
        assert!(!r.tab_down(), "further Tabs in the same hold also pass");
        assert!(!r.tab_up());
        assert_eq!(r.posted(), vec![], "our switcher is never opened");
        assert_eq!(r.mask.sent(), 0);
        // once Alt is released, the next ordinary Alt+Tab is ours again
        assert!(!r.alt_up());
        r.alt_down();
        assert!(r.tab_down());
        assert!(matches!(r.posted().as_slice(), [Posted::Chord { effect: Effect::Open { .. }, .. }]));
    }

    #[test]
    fn a_layer_seeded_with_alt_held_gives_the_hold_to_windows_until_alt_is_released() {
        let clock = Arc::new(Clock::manual());
        clock.set(10_000);
        let shared = Arc::new(Shared::new(clock, false));
        shared.set_wanted(true, true);
        shared.beat(false);
        let mask = Arc::new(FakeMask::default());
        let mut layer = KeyLayer::new(shared.clone(), mask.clone(), false, false).with_alt_held(true, false);
        let mut feed = FakeFeed::default();
        feed.start_raw(Box::new(move |k| layer.on_event(k))).unwrap();
        // Alt was already down when the hook started/reinstalled (e.g. an Alt+Tab hold already in Windows' own switcher).
        assert!(!feed.push_raw(VK_TAB, SCAN_TAB, ALT_DOWN, true), "Tab passes to Windows while the seeded Alt stays held");
        assert!(!feed.push_raw(VK_TAB, SCAN_TAB, ALT_DOWN, false));
        assert!(!feed.push_raw(VK_TAB, SCAN_TAB, ALT_DOWN, true), "further Tabs in the same hold also pass");
        assert!(!feed.push_raw(VK_TAB, SCAN_TAB, ALT_DOWN, false));
        assert!(shared.pop().is_none(), "our switcher is never opened");
        assert_eq!(mask.sent(), 0);
        // Once Alt is released, the next ordinary Alt+Tab is ours again.
        assert!(!feed.push_raw(VK_LMENU, SCAN_ALT, 0, false));
        assert!(!shared.believed().alt);
        feed.push_raw(VK_LMENU, SCAN_ALT, ALT_DOWN, true);
        assert!(feed.push_raw(VK_TAB, SCAN_TAB, ALT_DOWN, true));
        assert!(matches!(shared.pop(), Some(Posted::Chord { effect: Effect::Open { .. }, .. })));
    }

    #[test]
    fn forgetting_a_seeded_alt_after_an_unseen_release_restores_the_next_alt_tab() {
        let clock = Arc::new(Clock::manual());
        clock.set(10_000);
        let shared = Arc::new(Shared::new(clock, false));
        shared.set_wanted(true, true);
        shared.beat(false);
        let mask = Arc::new(FakeMask::default());
        let mut layer = KeyLayer::new(shared.clone(), mask, false, false).with_alt_held(true, false);
        let mut feed = FakeFeed::default();
        feed.start_raw(Box::new(move |k| layer.on_event(k))).unwrap();
        // Alt came up where the hook could not see it, so the heartbeat cleared it via forget_alt.
        shared.close_current_chord();
        feed.push_raw(VK_LMENU, SCAN_ALT, ALT_DOWN, true);
        assert!(feed.push_raw(VK_TAB, SCAN_TAB, ALT_DOWN, true), "the next fresh Alt+Tab is ours again");
        assert!(matches!(shared.pop(), Some(Posted::Chord { effect: Effect::Open { .. }, .. })));
    }

    #[test]
    fn a_switcher_that_closes_by_itself_ends_the_chord_and_the_next_tab_opens_a_new_one() {
        let mut r = rig();
        r.alt_down();
        r.tab_down();
        r.tab_up();
        let seq = match r.posted()[0] {
            Posted::Chord { seq, .. } => seq,
            other => panic!("{other:?}"),
        };
        r.shared.chord_closed(seq); // a click chose a card
        assert!(r.tab_down(), "still Alt+Tab, and it is a new opening");
        let p = r.posted();
        assert!(matches!(p[0], Posted::Chord { effect: Effect::Open { .. }, seq: 2 }), "{p:?}");
    }

    #[test]
    fn a_late_close_of_an_older_opening_does_not_end_the_newer_one() {
        let mut r = rig();
        r.alt_down();
        r.tab_down();
        r.tab_up();
        r.key(ESC, 0x01, true, true); // cancelled: the chord is closed
        r.key(ESC, 0x01, false, true);
        r.tab_down(); // a second opening, number 2
        r.tab_up();
        r.shared.chord_closed(1); // the first switcher's "closed" arrives late
        assert!(r.key(LEFT, 0x4B, true, true), "the second opening is still ours: the arrow moves in it");
    }

    #[test]
    fn switching_the_setting_off_in_the_middle_of_a_chord_closes_it_tells_the_interface_and_passes_new_keys() {
        let mut r = rig();
        r.alt_down();
        r.tab_down();
        r.tab_up();
        let _ = r.posted();
        r.shared.set_wanted(true, false);
        assert!(!r.key(LEFT, 0x4B, true, true));
        assert_eq!(r.posted(), vec![Posted::Lost]);
        assert!(!r.alt_up());
        assert_eq!(r.mask.sent(), 1, "the Tab that was swallowed still needs the mask");
    }

    #[test]
    fn altgr_and_ctrl_alt_tab_are_not_the_chord() {
        let mut r = rig();
        // AltGr: a right Alt with a Ctrl Windows makes up
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        r.feed.push_raw(VK_RMENU, SCAN_ALT, ALT_DOWN, true);
        assert!(!r.key(GRAVE, SCAN_GRAVE, true, true), "AltGr + the key above Tab types its character");
        assert!(!r.key(VK_TAB, SCAN_TAB, true, true), "Ctrl+Alt+Tab is Windows' own");
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn injected_alt_tab_is_ignored() {
        let mut r = rig();
        assert!(!r.feed.push_raw(VK_TAB, SCAN_TAB, ALT_DOWN | LLKHF_INJECTED, true));
        assert_eq!(r.posted(), vec![]);
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn a_plain_alt_press_and_release_is_left_alone() {
        let mut r = rig();
        r.alt_down();
        assert!(!r.alt_up());
        assert_eq!(r.mask.sent(), 0, "no Tab was swallowed: the program's own menu-bar behaviour stays");
    }

    #[test]
    fn a_swallowed_keys_release_is_swallowed_also_when_ctrl_went_down_in_between_and_the_next_plain_press_and_release_pass() {
        // Ctrl pressed in the middle of the chord turns a PRESS into another key for the chord (Ctrl+Alt+Tab is Windows' own), but a
        // release must be found by the key it is: otherwise the release of a swallowed press passes (the system gets a release with
        // no press) and the stale mark swallows the release of a later, plain press (the system believes the key is held).
        for (vk, scan) in [(VK_TAB, SCAN_TAB), (LEFT, 0x4B), (ESC, 0x01)] {
            let mut r = rig();
            r.alt_down();
            assert!(r.tab_down(), "Alt+Tab opens the chord");
            if vk != VK_TAB {
                r.tab_up();
                assert!(r.key(vk, scan, true, true), "the open chord swallows its key");
            }
            r.feed.push_raw(VK_LCONTROL, 0x1D, ALT_DOWN, true);
            assert!(r.key(vk, scan, false, true), "its press never reached the program: neither may its release, Ctrl or not");
            r.feed.push_raw(VK_LCONTROL, 0x1D, ALT_DOWN, false);
            r.alt_up();
            assert!(!r.key(vk, scan, true, false), "a later plain press passes");
            assert!(!r.key(vk, scan, false, false), "and its release passes: the system must not believe the key is still held");
        }
    }

    #[test]
    fn a_windows_key_held_across_a_stand_down_is_not_a_tap_when_it_is_released_after_the_layer_is_back() {
        // Win+arrow (snapping) with the key's auto-repeat: the layer stood down in the middle (stale beat), so the arrow was never
        // seen; the first auto-repeat after it came back must not look like a fresh clean press.
        let mut r = rig();
        r.win_down(VK_LWIN);
        r.clock.set(10_000 + STALE_AFTER_MS + 500);
        r.win_down(VK_LWIN); // auto-repeat while standing down
        r.key(LEFT, 0x4B, true, false);
        r.key(LEFT, 0x4B, false, false);
        r.shared.beat(false); // the interface is back
        r.win_down(VK_LWIN); // auto-repeat
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.mask.sent(), 0, "no mask: Windows' own Start is not ours to touch for a chord");
        assert_eq!(r.posted(), vec![]);
        // and the layer is usable at once
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
    }

    #[test]
    fn a_windows_key_pressed_while_the_layer_stands_down_and_released_after_it_is_back_is_not_a_tap() {
        let mut r = rig();
        r.clock.set(10_000 + STALE_AFTER_MS + 500); // the interface is stuck: standing down
        r.win_down(VK_LWIN);
        r.shared.beat(false); // and back
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.posted(), vec![], "its press was not ours to see");
        assert_eq!(r.mask.sent(), 0);
    }

    // ---------------------------------------------------------------- what the layer believes (for the watchdog)

    #[test]
    fn the_belief_follows_the_keys_that_reached_the_system_and_not_the_swallowed_ones() {
        let mut r = rig();
        r.alt_down();
        assert_eq!(r.shared.believed(), Tracked { win: false, alt: true });
        r.tab_down();
        r.tab_up();
        r.alt_up();
        assert_eq!(r.shared.believed(), Tracked::default());
        r.win_down(VK_RWIN);
        assert!(r.shared.believed().win);
        r.win_up(VK_RWIN);
        assert!(!r.shared.believed().win);
    }

    #[test]
    fn injected_keys_count_for_the_belief_because_the_keyboards_state_follows_them() {
        let mut r = rig();
        r.feed.push_raw(VK_LMENU, SCAN_ALT, LLKHF_INJECTED | ALT_DOWN, true);
        assert!(r.shared.believed().alt);
        r.feed.push_raw(VK_LMENU, SCAN_ALT, LLKHF_INJECTED, false);
        assert!(!r.shared.believed().alt);
    }

    #[test]
    fn a_mask_the_system_refuses_is_counted_and_the_layer_goes_on() {
        let mut r = rig();
        r.mask.refuse.store(true, std::sync::atomic::Ordering::Relaxed);
        r.win_down(VK_LWIN);
        assert!(!r.win_up(VK_LWIN), "when send_tap_mask fails the physical release is NOT swallowed");
        assert!(!r.shared.believed().win);
        assert_eq!(r.shared.mask_failures(), 1);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
    }

    #[test]
    fn a_layer_is_plain_data_and_ids_and_codes_are_the_only_state_it_keeps() {
        fn is_send<T: Send>() {}
        is_send::<KeyLayer>();
    }

    // ---------------------------------------------------------------- Win+E and Win+D (rule 8)

    const KEY_E: u32 = 0x45;
    const KEY_D: u32 = 0x44;
    const SCAN_E: u32 = 0x12;
    const SCAN_D: u32 = 0x20;

    fn combo_rig(log_only: bool) -> Rig {
        let r = rig_with(true, false, log_only);
        r.shared.set_combos(true);
        r
    }

    #[test]
    fn win_and_tab_opens_the_switcher_only_with_no_explorer() {
        // issue 2731: with no Explorer, Task View is not there and Win+Tab did nothing
        use crate::winkey::Combo;
        for shell in [false, true] {
            let mut r = combo_rig(false);
            r.shared.set_combos(shell);
            assert!(!r.win_down(VK_LWIN));
            assert_eq!(r.feed.push_raw(0x09, 0x0F, 0, true), shell, "the press of Tab is taken in shell mode only");
            assert_eq!(r.feed.push_raw(0x09, 0x0F, 0, false), shell);
            assert!(!r.win_up(VK_LWIN));
            if shell {
                assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::TaskView)]);
            } else {
                assert!(r.posted().is_empty(), "beside Explorer Win+Tab stays Task View");
            }
        }
    }

    #[test]
    fn emoji_alone_never_claims_start_clipboard_or_layout() {
        use crate::shellhost::input_panel::View;
        use crate::winkey::Combo;

        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        for vk in [VK_V, VK_SPACE, VK_TAB, VK_E] {
            r.win_down(VK_LWIN);
            assert!(!r.key(vk, 0, true, false));
            assert!(!r.key(vk, 0, false, false));
            r.win_up(VK_LWIN);
        }
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert!(r.posted().is_empty());
        r.win_down(VK_RWIN);
        assert!(r.key(VK_OEM_PERIOD, 0x34, true, false));
        assert!(r.key(VK_OEM_PERIOD, 0x34, true, false));
        r.shared.set_emoji(false);
        assert!(r.key(VK_OEM_PERIOD, 0x34, false, false));
        r.win_up(VK_RWIN);
        assert_eq!(r.mask.sent(), 0, "the hook only posts");
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::InputPanel(View::Emoji))]);
        assert_eq!(r.mask.sent(), 1);
    }

    #[test]
    fn emoji_fails_open_for_remote_stale_and_injected_input() {
        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        for case in 0..5 {
            r.shared.beat(case == 0);
            r.shared.set_remote(case == 1);
            if case == 2 {
                r.clock.set(r.clock.now_ms() + STALE_AFTER_MS + 1);
            }
            if case == 4 {
                r.shared.delivery_failed();
            }
            r.win_down(VK_LWIN);
            let flags = if case == 3 { LLKHF_INJECTED } else { 0 };
            assert!(!r.feed.push_raw(VK_OEM_PERIOD, 0x34, flags, true));
            assert!(!r.feed.push_raw(VK_OEM_PERIOD, 0x34, flags, false));
            r.win_up(VK_LWIN);
        }
        assert_eq!(r.mask.sent(), 0);
        assert!(r.posted().is_empty());
    }

    #[test]
    fn an_injected_win_period_or_v_opens_our_panel_once_per_press() {
        // issue 6166: a mouse button whose software sends Win+. brought up Windows' panel
        use crate::shellhost::input_panel::View;
        use crate::winkey::Combo;
        for (vk, scan, view) in [(VK_OEM_PERIOD, 0x34, View::Emoji), (VK_V, 0x2F, View::Clipboard)] {
            for on in [false, true] {
                let mut r = rig_with(false, false, false);
                r.shared.set_emoji(on && vk == VK_OEM_PERIOD);
                r.shared.set_history(on && vk == VK_V);
                assert!(!r.feed.push_raw(vk, scan, LLKHF_INJECTED, true), "typed by a program, with no Windows key");
                assert!(!r.feed.push_raw(vk, scan, LLKHF_INJECTED, false));
                assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, true));
                assert_eq!(r.feed.push_raw(vk, scan, LLKHF_INJECTED, true), on);
                assert_eq!(r.feed.push_raw(vk, scan, LLKHF_INJECTED, true), on, "a repeat follows its press");
                assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, false));
                assert_eq!(r.feed.push_raw(vk, scan, LLKHF_INJECTED, false), on, "the release too, also after the Windows key's");
                assert!(!r.feed.push_raw(vk, scan, LLKHF_INJECTED, true));
                assert_eq!(r.posted(), if on { vec![Posted::WinCombo(Combo::InputPanel(view))] } else { vec![] });
            }
        }
    }

    #[test]
    fn an_undeliverable_period_passes_without_masking() {
        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        for _ in 0..super::super::queue::CAPACITY {
            assert!(r.shared.try_post(Posted::StartTap));
        }
        r.win_down(VK_LWIN);
        assert!(!r.key(VK_OEM_PERIOD, 0x34, true, false));
        assert!(!r.key(VK_OEM_PERIOD, 0x34, false, false));
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn clipboard_only_can_search_after_selecting_emoji_without_claiming_win_period() {
        use super::PanelMode;
        let mut r = rig_with(false, false, false);
        r.shared.set_panel_session(1, PanelMode::Clipboard);
        assert!(!r.shared.emoji_on());
        assert!(r.key(0x2e, 0, true, false));
        assert!(r.shared.switch_panel(1, 2, PanelMode::Search));
        assert!(r.key(0x2e, 0, false, false));
        assert!(r.key(A, 0, true, false));
        assert!(r.shared.switch_panel(2, 3, PanelMode::Browse));
        assert!(r.shared.renew_emoji(3));
        assert!(r.key(A, 0, true, false));
        assert!(r.key(A, 0, false, false));
        assert!(!r.key(A, 0, true, false));
        assert_eq!(r.shared.emoji_session(), 0);
        assert!(!r.shared.switch_panel(3, 4, PanelMode::Search));
        assert!(matches!(r.posted().as_slice(), [
            Posted::EmojiKey { key: EmojiKey::Nav(ClipKey::Delete), session: 1 },
            Posted::EmojiKey { key: EmojiKey::Text { .. }, session: 2 }
        ]));
        r.shared.set_panel_session(5, PanelMode::Clipboard);
        assert!(!r.key(0x08, 0, true, false));
        assert!(!r.shared.renew_emoji(5));
    }

    #[test]
    fn only_tab_accepts_shift_in_the_grid() {
        use super::PanelMode;
        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        r.shared.set_panel_session(9, PanelMode::Browse);
        assert!(!r.key(VK_LSHIFT, 0x2A, true, false));
        assert!(!r.key(LEFT, 0x4B, true, false));
        assert!(!r.key(LEFT, 0x4B, false, false));
        assert!(r.key(VK_TAB, SCAN_TAB, true, false));
        assert!(!r.key(VK_LSHIFT, 0x2A, false, false));
        r.shared.set_emoji_session(0);
        assert!(r.key(VK_TAB, SCAN_TAB, false, false));
        assert_eq!(r.posted(), vec![Posted::EmojiKey { key: EmojiKey::BackTab, session: 9 }]);
    }

    #[test]
    fn emoji_takes_altgr_but_leaves_unrelated_shortcuts_and_ime_keys_alone() {
        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        r.shared.set_emoji_session(3);
        // Unrelated Ctrl shortcuts (e.g. Ctrl+F) and Ctrl+Alt+A still pass through.
        assert!(!r.key(VK_LCONTROL, 0, true, false));
        assert!(!r.key(0x46, 0, true, false));
        assert!(!r.key(0x46, 0, false, false));
        assert!(!r.alt_down());
        assert!(!r.key(A, 0, true, true));
        assert!(!r.key(A, 0, false, true));
        assert!(!r.alt_up());
        assert!(!r.key(VK_RMENU, SCAN_ALT, true, true));
        assert!(r.key(A, 0x1e, true, true));
        assert!(r.key(A, 0x1e, true, true));
        let posts = r.posted();
        assert_eq!(posts.len(), 2);
        assert!(matches!(posts[0], Posted::EmojiKey { key: EmojiKey::Text { altgr: true, .. }, session: 3 }));
        assert!(!r.key(0xe5, 0, true, false));
        assert!(!r.shared.renew_emoji(3));
        assert!(r.key(A, 0x1e, false, false));
    }

    #[test]
    fn emoji_search_swallows_edit_shortcuts_and_selection_keys_without_leaking() {
        use super::super::queue::EmojiEdit;
        use super::PanelMode;
        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        r.shared.set_emoji_session(5);

        // Ctrl+A/C/V/X and Ctrl+Backspace are swallowed in Search mode; repeats of Ctrl+A do not re-post
        // even if Ctrl is released while A is still held.
        assert!(!r.key(VK_LCONTROL, 0x1D, true, false));
        assert!(r.key(A, 0x1E, true, false));
        assert!(r.key(A, 0x1E, true, false));
        assert!(!r.key(VK_LCONTROL, 0x1D, false, false));
        assert!(r.key(A, 0x1E, true, false), "held A after Ctrl+A must not start typing plain 'a'");
        assert!(r.key(A, 0x1E, false, false));

        assert!(!r.key(VK_LCONTROL, 0x1D, true, false));
        for (vk, scan) in [(0x43, 0x2E), (0x56, 0x2F), (0x58, 0x2D), (0x08, 0x0E)] {
            assert!(r.key(vk, scan, true, false));
            assert!(r.key(vk, scan, false, false));
        }
        // Ctrl+Left, Ctrl+Shift+Right, Ctrl+Delete
        assert!(r.key(LEFT, 0x4B, true, false));
        assert!(r.key(LEFT, 0x4B, false, false));
        assert!(!r.key(VK_LSHIFT, 0x2A, true, false));
        assert!(r.key(0x27, 0x4D, true, false));
        assert!(r.key(0x27, 0x4D, false, false));
        assert!(!r.key(VK_LSHIFT, 0x2A, false, false));
        assert!(r.key(DELETE, 0x53, true, false));
        assert!(r.key(DELETE, 0x53, false, false));
        assert!(!r.key(VK_LCONTROL, 0x1D, false, false));

        // Plain Delete, Shift+Left, Shift+Home, Shift+End, Shift+Insert, Ctrl+Insert
        assert!(r.key(DELETE, 0x53, true, false));
        assert!(r.key(DELETE, 0x53, false, false));
        assert!(!r.key(VK_LSHIFT, 0x2A, true, false));
        assert!(r.key(LEFT, 0x4B, true, false));
        assert!(r.key(LEFT, 0x4B, true, false), "Shift+Left repeats");
        assert!(r.key(LEFT, 0x4B, false, false));
        assert!(r.key(0x24, 0x47, true, false));
        assert!(r.key(0x24, 0x47, false, false));
        assert!(r.key(0x23, 0x4F, true, false));
        assert!(r.key(0x23, 0x4F, false, false));
        assert!(r.key(0x2D, 0x52, true, false));
        assert!(r.key(0x2D, 0x52, false, false));
        assert!(!r.key(VK_LSHIFT, 0x2A, false, false));

        assert_eq!(r.posted(), vec![
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::SelectAll), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::Copy), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::Paste), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::Cut), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::WordBackspace), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::MoveLeft { word: true, extend: false }), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::MoveRight { word: true, extend: true }), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::WordDelete), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::Delete), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::MoveLeft { word: false, extend: true }), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::MoveLeft { word: false, extend: true }), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::MoveHome { extend: true }), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::MoveEnd { extend: true }), session: 5 },
            Posted::EmojiKey { key: EmojiKey::Edit(EmojiEdit::Paste), session: 5 },
        ]);

        // On non-search tabs (Browse / Clipboard), Ctrl+A/C/V/X pass through untouched.
        r.shared.set_panel_session(6, PanelMode::Browse);
        assert!(!r.key(VK_LCONTROL, 0x1D, true, false));
        assert!(!r.key(A, 0x1E, true, false));
        assert!(!r.key(A, 0x1E, false, false));
        assert!(!r.key(VK_LCONTROL, 0x1D, false, false));
        assert!(r.posted().is_empty());
    }

    #[test]
    fn text_releases_follow_their_press_and_overflow_stops_capture() {
        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        r.shared.set_emoji_session(3);
        assert!(!r.feed.push_raw(A, 0, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw_late(A, 0, 0, true));
        assert!(r.key(A, 0, true, false));
        r.shared.set_emoji_session(4);
        assert!(r.key(A, 0, true, false));
        assert!(r.key(A, 0, false, false));
        assert_eq!(r.posted().len(), 1);
        for _ in 0..super::super::queue::CAPACITY {
            assert!(r.key(0x08, 0, true, false));
        }
        assert!(!r.key(A, 0, true, false));
        assert_eq!(r.shared.emoji_session(), 0);
        assert!(!r.shared.renew_emoji(4));
        assert!(r.key(0x08, 0, false, false));
    }

    #[test]
    fn emoji_navigation_is_leased_and_repeats_stay_with_their_opening() {
        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        r.shared.set_emoji_session(7);
        assert!(r.key(LEFT, 0, true, false));
        r.shared.set_emoji_session(8);
        assert!(r.key(LEFT, 0, true, false));
        assert!(r.key(LEFT, 0, false, false));
        assert!(r.key(VK_TAB, SCAN_TAB, true, false));
        assert!(r.key(VK_TAB, SCAN_TAB, false, false));
        assert!(r.key(A, 0, true, false));
        assert_eq!(r.posted(), vec![
            Posted::EmojiKey { key: EmojiKey::Nav(ClipKey::Left), session: 7 },
            Posted::EmojiKey { key: EmojiKey::Nav(ClipKey::Tab), session: 8 },
            Posted::EmojiKey { key: EmojiKey::Text { vk: 65, scan: 0, extended: false, shift: false, altgr: false, caps: false, num: false }, session: 8 },
        ]);
        r.clock.set(r.clock.now_ms() + super::super::shared::CLIP_LEASE_MS);
        r.shared.beat(false);
        assert_eq!(r.shared.emoji_session(), 0);
        assert!(!r.key(LEFT, 0, true, false));
    }

    #[test]
    fn explorer_shortcuts_are_independent_and_a_release_follows_its_press() {
        use crate::shellhost::input_panel::View;
        use crate::winkey::Combo;
        for emoji in [false, true] {
            for history in [false, true] {
                for (vk, take, view) in [(VK_OEM_PERIOD, emoji, View::Emoji), (VK_V, history, View::Clipboard)] {
                    let mut r = rig_with(false, false, false);
                    r.shared.set_emoji(emoji);
                    r.shared.set_history(history);
                    assert!(!r.win_down(VK_LWIN));
                    assert_eq!(r.key(vk, 0, true, false), take);
                    r.shared.set_history(false);
                    r.shared.set_emoji(false);
                    assert_eq!(r.key(vk, 0, true, false), take);
                    assert_eq!(r.key(vk, 0, false, false), take);
                    assert!(!r.win_up(VK_LWIN));
                    let expected = take.then_some(Posted::WinCombo(Combo::InputPanel(view)));
                    assert_eq!(r.posted(), expected.into_iter().collect::<Vec<_>>());
                    assert_eq!(r.mask.sent(), u32::from(take));
                }
            }
        }
    }

    #[test]
    fn clipboard_beside_explorer_passes_when_delivery_is_unsafe() {
        for case in 0..5 {
            let mut r = rig_with(false, false, case == 0);
            r.shared.set_history(true);
            match case {
                1 => r.shared.set_remote(true),
                2 => r.shared.beat(true),
                3 => r.clock.set(r.clock.now_ms() + STALE_AFTER_MS + 1),
                4 => r.shared.delivery_failed(),
                _ => {}
            }
            r.win_down(VK_LWIN);
            assert!(!r.key(VK_V, 0, true, false));
            assert!(!r.key(VK_V, 0, false, false));
            r.win_up(VK_LWIN);
            assert_eq!(r.posted().len(), usize::from(case == 0));
            assert_eq!(r.mask.sent(), 0);
        }
    }

    #[test]
    fn a_failed_fallback_yields_only_its_own_shortcut_and_ends_capture() {
        use crate::shellhost::input_panel::View;
        let mut r = rig_with(false, false, false);
        r.shared.set_emoji(true);
        r.shared.set_history(true);
        r.shared.panel_failed(View::Emoji);
        r.shared.set_emoji_session(4);
        r.win_down(VK_LWIN);
        assert!(!r.key(VK_OEM_PERIOD, 0, true, false));
        assert!(!r.key(VK_OEM_PERIOD, 0, false, false));
        assert!(!r.shared.renew_emoji(4));
        r.win_up(VK_LWIN);
        r.win_down(VK_LWIN);
        assert!(r.key(VK_V, 0, true, false));
        assert!(r.key(VK_V, 0, false, false));
    }

    #[test]
    fn without_overrides_only_the_shell_takes_the_panel_shortcuts() {
        use crate::shellhost::input_panel::View;
        use crate::winkey::Combo;

        for (key, scan, view) in [(VK_OEM_PERIOD, 0x34, View::Emoji), (VK_V, 0x2F, View::Clipboard)] {
            for shell in [false, true] {
                let mut r = combo_rig(false);
                r.shared.set_combos(shell);
                assert!(!r.win_down(VK_LWIN));
                assert_eq!(r.feed.push_raw(key, scan, 0, true), shell);
                assert_eq!(r.feed.push_raw(key, scan, 0, true), shell, "repeat follows the press");
                assert_eq!(r.feed.push_raw(key, scan, 0, false), shell, "release follows the press");
                if !shell {
                    r.shared.set_digits(true);
                    assert!(!r.feed.push_raw(0x33, 0x04, 0, true), "the same Windows-key hold cannot start a dock chord");
                    assert!(!r.feed.push_raw(0x33, 0x04, 0, false));
                }
                assert!(!r.win_up(VK_LWIN));
                if shell {
                    assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::InputPanel(view))]);
                } else {
                    assert!(r.posted().is_empty());
                }
                assert_eq!(r.mask.sent(), u32::from(shell));
            }
        }
    }

    #[test]
    fn win_and_e_takes_the_e_posts_the_chord_masks_once_and_never_opens_start() {
        let mut r = combo_rig(false);
        assert!(!r.win_down(VK_LWIN));
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true), "the press of E is swallowed");
        assert_eq!(r.mask.sent(), 1, "the mask goes in while the Windows key is down, so Windows' Start does not open on its release");
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true), "the auto-repeat is swallowed too");
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, false), "the release follows the press");
        assert!(!r.win_up(VK_LWIN), "the Windows key itself always passes");
        assert_eq!(r.posted(), vec![Posted::WinCombo(crate::winkey::machine::Combo::Explorer)], "one chord, and no StartTap");
        assert_eq!(r.mask.sent(), 1);
        // the next ordinary tap is a tap again
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
        assert_eq!(r.mask.sent(), 2);
    }

    /// rustyfiles is the default file manager and no other key setting is on (issue 44): Win+E alone is taken, the Windows key's tap and
    /// the other chords stay Windows'.
    #[test]
    fn with_win_e_alone_only_win_e_is_taken_and_the_tap_and_win_d_stay_windows() {
        let mut r = rig_with(false, false, false);
        r.shared.set_win_e(true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true), "the press of E is swallowed");
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        assert!(!r.win_up(VK_LWIN), "the Windows key itself passes");
        assert_eq!(r.posted(), vec![Posted::WinCombo(crate::winkey::machine::Combo::Explorer)]);
        assert_eq!(r.mask.sent(), 1, "masked, so Windows' Start does not open on the release");
        // a tap alone: Windows' Start, untouched (no mask, no post)
        r.win_down(VK_LWIN);
        assert!(!r.win_up(VK_LWIN));
        assert!(r.posted().is_empty(), "no StartTap");
        assert_eq!(r.mask.sent(), 1);
        // Win+D is Windows'
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true), "the press of D passes");
        r.feed.push_raw(KEY_D, SCAN_D, 0, false);
        r.win_up(VK_LWIN);
        assert!(r.posted().is_empty());
    }

    /// Win+1 .. Win+9 open the dock's apps when the dock stands in for the taskbar (issue 91), beside Explorer too: with the digits on,
    /// Win+3 is taken and the release of 3 with it; with them off it is Windows'.
    #[test]
    fn win_and_a_digit_is_taken_only_while_the_digits_are_on() {
        use crate::winkey::machine::Combo;
        let (key_3, scan_3) = (0x33, 0x04);
        let mut r = rig_with(true, false, false);
        r.shared.set_digits(true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(key_3, scan_3, 0, true), "the press of 3 is swallowed");
        assert!(r.feed.push_raw(key_3, scan_3, 0, false), "and its release");
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::App(2))]);
        // Win+0 is the tenth app (issue 2701)
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(0x30, 0x0B, 0, true), "the press of 0 is swallowed");
        assert!(r.feed.push_raw(0x30, 0x0B, 0, false));
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::App(9))]);
        r.shared.set_digits(false);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(key_3, scan_3, 0, true), "off: the press of 3 passes");
        r.feed.push_raw(key_3, scan_3, 0, false);
        r.win_up(VK_LWIN);
        assert!(r.posted().is_empty());
    }

    /// Win+S and Win+Q open the dock's search when Settings asks for it, beside Explorer too; otherwise they are Windows' search,
    /// also while the other chords are ours (no Explorer).
    #[test]
    fn win_s_and_win_q_are_taken_only_while_the_search_is_on() {
        use crate::winkey::machine::{Combo, VK_Q};
        const SCAN_Q: u32 = 0x10;
        let mut r = combo_rig(false);
        for (key, scan) in [(KEY_S, SCAN_S), (VK_Q, SCAN_Q)] {
            r.win_down(VK_LWIN);
            assert!(!r.feed.push_raw(key, scan, 0, true), "off: {key:#x} passes");
            r.feed.push_raw(key, scan, 0, false);
            r.win_up(VK_LWIN);
        }
        assert!(r.posted().is_empty());
        r.shared.set_search(true);
        for (key, scan) in [(KEY_S, SCAN_S), (VK_Q, SCAN_Q)] {
            r.win_down(VK_LWIN);
            assert!(r.feed.push_raw(key, scan, 0, true), "on: the press of {key:#x} is swallowed");
            assert!(r.feed.push_raw(key, scan, 0, false), "and its release");
            r.win_up(VK_LWIN);
        }
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Search), Posted::WinCombo(Combo::Search)]);
        // Win+Shift+S stays the snip
        r.win_down(VK_LWIN);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, true));
        r.feed.push_raw(KEY_S, SCAN_S, 0, false);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Snip)]);
    }

    /// Issue 4296: with the chords ours, Win+Shift+S and Win+V can each be left to another program: press, repeat and release pass,
    /// nothing is posted or masked, and the hold does not open Start. The other chords stay ours.
    #[test]
    fn the_snip_and_win_v_can_each_be_left_to_another_program() {
        use crate::winkey::Combo;
        for (snip, win_v) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut r = combo_rig(false);
            r.shared.set_chords_left(snip, win_v);
            r.win_down(VK_LWIN);
            r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
            for down in [true, true, false] {
                assert_eq!(r.feed.push_raw(KEY_S, SCAN_S, 0, down), !snip, "S, left: {snip}");
            }
            r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
            r.win_up(VK_LWIN);
            r.win_down(VK_LWIN);
            for down in [true, true, false] {
                assert_eq!(r.feed.push_raw(VK_V, 0x2F, 0, down), !win_v, "V, left: {win_v}");
            }
            r.win_up(VK_LWIN);
            let mut expected = Vec::new();
            if !snip {
                expected.push(Posted::WinCombo(Combo::Snip));
            }
            if !win_v {
                expected.push(Posted::WinCombo(Combo::InputPanel(crate::shellhost::input_panel::View::Clipboard)));
            }
            assert_eq!(r.posted(), expected);
            assert_eq!(r.mask.sent(), expected.len() as u32, "a chord that passes is not masked");
            r.win_down(VK_LWIN);
            assert!(r.feed.push_raw(VK_E, 0x12, 0, true), "Win+E stays ours");
            r.feed.push_raw(VK_E, 0x12, 0, false);
            r.win_up(VK_LWIN);
            assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Explorer)]);
        }
    }

    /// Our own clipboard history has its own switch: while that is on, Win+V is its key (issue 4296).
    #[test]
    fn our_own_clipboard_history_keeps_win_v() {
        use crate::winkey::Combo;
        let mut r = combo_rig(false);
        r.shared.set_chords_left(false, true);
        r.shared.set_history(true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(VK_V, 0x2F, 0, true));
        assert!(r.feed.push_raw(VK_V, 0x2F, 0, false));
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::InputPanel(crate::shellhost::input_panel::View::Clipboard))]);
    }

    /// Win+A and Win+N open the dock's control centre and notifications while the dock says so (each on its own), and are Windows'
    /// otherwise, also while the other chords are ours (no Explorer: nothing answers them then, but that is the dock's setting to make).
    #[test]
    fn win_a_and_win_n_are_taken_only_while_their_panel_is_the_docks() {
        use crate::winkey::machine::{Combo, VK_A, VK_N};
        const SCAN_A: u32 = 0x1E;
        const SCAN_N: u32 = 0x31;
        let mut r = combo_rig(false);
        for (key, scan) in [(VK_A, SCAN_A), (VK_N, SCAN_N)] {
            r.win_down(VK_LWIN);
            assert!(!r.feed.push_raw(key, scan, 0, true), "off: {key:#x} passes");
            r.feed.push_raw(key, scan, 0, false);
            r.win_up(VK_LWIN);
        }
        assert!(r.posted().is_empty());
        r.shared.set_panels(true, false);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(VK_A, SCAN_A, 0, true), "the control centre is ours: Win+A is swallowed");
        assert!(r.feed.push_raw(VK_A, SCAN_A, 0, false), "and its release");
        r.win_up(VK_LWIN);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(VK_N, SCAN_N, 0, true), "the notifications are not: Win+N passes");
        r.feed.push_raw(VK_N, SCAN_N, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::ControlCentre)]);
        r.shared.set_panels(false, true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(VK_N, SCAN_N, 0, true));
        assert!(r.feed.push_raw(VK_N, SCAN_N, 0, false));
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Notifications)]);
    }

    #[test]
    fn a_second_chord_in_the_same_hold_is_taken_with_no_second_mask() {
        let mut r = combo_rig(false);
        r.win_down(VK_RWIN);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        r.feed.push_raw(KEY_E, SCAN_E, 0, false);
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true));
        r.feed.push_raw(KEY_D, SCAN_D, 0, false);
        r.win_up(VK_RWIN);
        use crate::winkey::machine::Combo;
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Explorer), Posted::WinCombo(Combo::Desktop)]);
        assert_eq!(r.mask.sent(), 1, "one mask for the hold");
    }

    #[test]
    fn the_release_of_a_taken_key_is_swallowed_even_after_the_layer_stood_down() {
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        r.clock.set(10_000 + STALE_AFTER_MS + 10);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, false), "a key that was swallowed down never comes up in the program");
        // the next E is not tracked any more: while standing down it passes
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        r.win_up(VK_LWIN);
    }

    #[test]
    fn with_the_chords_not_ours_every_key_passes_and_nothing_is_masked() {
        // the setting for the chords is off (an Explorer shell answers them itself)
        let mut r = rig_with(true, false, false);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        r.win_up(VK_LWIN);
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![]);
        // and with the Windows-key setting off altogether, the chords are not looked at either
        let mut r = rig_with(false, true, false);
        r.shared.set_combos(true);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn other_chords_a_shifted_chord_and_a_programs_own_key_are_not_ours() {
        let mut r = combo_rig(false);
        // Win+Shift+E
        r.win_down(VK_LWIN);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, true);
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        r.feed.push_raw(KEY_E, SCAN_E, 0, false);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, false);
        r.win_up(VK_LWIN);
        // Win+L, Win+K (Win+Tab is ours with no Explorer since issue 2731: see `win_and_tab_opens_the_switcher_only_with_no_explorer`)
        for key in [0x4C, 0x4B] {
            r.win_down(VK_LWIN);
            assert!(!r.feed.push_raw(key, 0x1E, 0, true));
            r.feed.push_raw(key, 0x1E, 0, false);
            r.win_up(VK_LWIN);
        }
        // an E a program sent while the Windows key is held
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, true));
        r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, false);
        r.win_up(VK_LWIN);
        // (a key a program sent while the Windows key is held makes the hold a chord, as it does for Windows' own Start: a hotkey
        // daemon sends one in place of the key it took, issue 2308; it is still not answered as a chord of ours)
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn in_log_only_mode_the_chord_is_posted_and_nothing_is_swallowed_or_sent() {
        let mut r = combo_rig(true);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        r.win_up(VK_LWIN);
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![Posted::WinCombo(crate::winkey::machine::Combo::Explorer)]);
    }

    #[test]
    fn a_mask_the_system_refused_is_counted_and_the_chord_still_works() {
        let mut r = combo_rig(false);
        r.mask.refuse.store(true, std::sync::atomic::Ordering::Relaxed);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        r.feed.push_raw(KEY_E, SCAN_E, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.shared.mask_failures(), 1);
        assert_eq!(r.posted().len(), 1);
    }

    #[test]
    fn the_same_chord_key_pressed_again_while_the_windows_key_is_still_held_is_taken_again() {
        // Hold Win, press E (a window opens), let go of E, press E again: the second press is a second chord, not an auto-repeat
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true), "its auto-repeat is swallowed");
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true), "the second press is taken, not passed to the focused program");
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        r.win_up(VK_LWIN);
        use crate::winkey::machine::Combo;
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Explorer), Posted::WinCombo(Combo::Explorer)]);
        assert_eq!(r.mask.sent(), 1, "still one mask for the hold");
    }

    #[test]
    fn a_key_up_a_program_sent_does_not_end_the_tracking_of_a_taken_key() {
        // A remote-input tool or an IME injects an E key-up while the user still holds E: the real repeats and the real release must
        // keep being swallowed (the press was)
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, false);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true), "the real auto-repeat after the synthetic key-up is still swallowed");
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, false), "and the real release");
        // after the real release the key is free again
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, false), "a stray release now is nobody's to swallow");
        r.win_up(VK_LWIN);
    }

    #[test]
    fn a_windows_key_the_keyboard_says_is_up_does_not_make_a_typed_e_a_chord() {
        // The layer believes Win is down (its release was never seen: secure desktop, a stalled hook), the keyboard says it is up.
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut r = rig_probing(true, false, false, Some(probe.clone()));
        r.shared.set_combos(true);
        probe.set(VK_LWIN, true);
        r.win_down(VK_LWIN);
        probe.set(VK_LWIN, false); // released where the hook could not see it
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, true), "a typed e passes");
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        assert_eq!(r.mask.sent(), 0, "no mask is sent for a chord that never was");
        assert_eq!(r.posted(), vec![], "nothing is opened");
        // the belief was repaired: the hold is over for the layer, and the next tap is a tap
        r.win_down(VK_LWIN);
        probe.set(VK_LWIN, true);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
    }

    #[test]
    fn a_windows_key_the_keyboard_says_is_down_still_makes_the_chord() {
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut r = rig_probing(true, false, false, Some(probe.clone()));
        r.shared.set_combos(true);
        probe.set(VK_LWIN, true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        r.feed.push_raw(KEY_E, SCAN_E, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(crate::winkey::machine::Combo::Explorer)]);
    }

    // ---------------------------------------------------------------- Win+Shift+S (rule 8)

    const KEY_S: u32 = 0x53;
    const SCAN_S: u32 = 0x1F;
    const SCAN_SHIFT: u32 = 0x2A;

    #[test]
    fn win_shift_s_takes_the_s_posts_the_snip_masks_once_lets_the_shift_and_the_windows_key_pass_and_never_opens_start() {
        use crate::winkey::machine::Combo;
        let mut r = combo_rig(false);
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true), "the Shift is never swallowed");
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, true), "the press of S is swallowed");
        assert_eq!(r.mask.sent(), 1, "one mask while the Windows key is down, so Windows' Start does not open on its release");
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, true), "the auto-repeat is swallowed too");
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, false), "the release follows the press");
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false));
        assert!(!r.win_up(VK_LWIN), "the Windows key itself always passes");
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Snip)], "one snip, and no StartTap");
        assert_eq!(r.mask.sent(), 1);
        // the next plain tap is a tap
        r.win_down(VK_LWIN);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
    }

    #[test]
    fn shift_held_before_the_windows_key_is_the_snip_too() {
        use crate::winkey::machine::Combo;
        let mut r = combo_rig(false);
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true));
        r.win_down(VK_RWIN);
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, true));
        r.feed.push_raw(KEY_S, SCAN_S, 0, false);
        r.win_up(VK_RWIN);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Snip)]);
        assert_eq!(r.mask.sent(), 1);
    }

    #[test]
    fn win_s_and_win_shift_e_and_win_ctrl_shift_s_pass_untouched() {
        let mut r = combo_rig(false);
        // Win+S: Windows' search
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, true));
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, false));
        r.win_up(VK_LWIN);
        // Win+Shift+E
        r.win_down(VK_LWIN);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, true));
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        r.win_up(VK_LWIN);
        // Win+Ctrl+Shift+S
        r.win_down(VK_LWIN);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, true));
        r.feed.push_raw(KEY_S, SCAN_S, 0, false);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn beside_explorer_win_shift_s_is_explorers_and_passes() {
        // the chords are not ours (an Explorer shell answers them itself): no swallow, no mask, no post
        let mut r = rig_with(true, false, false);
        r.win_down(VK_LWIN);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, true));
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, false));
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![]);
        // and with the Windows-key setting off altogether it is not looked at either
        let mut off = rig_with(false, false, false);
        off.shared.set_combos(true);
        off.win_down(VK_LWIN);
        off.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(!off.feed.push_raw(KEY_S, SCAN_S, 0, true));
        assert_eq!(off.posted(), vec![]);
    }

    #[test]
    fn log_only_decides_the_snip_and_posts_it_but_swallows_and_sends_nothing() {
        use crate::winkey::machine::Combo;
        let mut r = combo_rig(true);
        r.win_down(VK_LWIN);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, true), "log only swallows nothing");
        r.feed.push_raw(KEY_S, SCAN_S, 0, false);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.mask.sent(), 0);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Snip)]);
    }

    #[test]
    fn the_release_of_a_swallowed_s_is_swallowed_even_after_the_layer_stood_down() {
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, true));
        r.clock.set(10_000 + STALE_AFTER_MS + 10);
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, false), "a key that was swallowed down never comes up in the program");
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, true), "while standing down the next S passes");
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, false));
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        r.win_up(VK_LWIN);
    }

    #[test]
    fn an_injected_s_with_win_and_shift_down_is_not_the_users_chord() {
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, LLKHF_INJECTED, false));
        assert_eq!(r.posted(), vec![]);
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn win_i_opens_windows_settings_only_with_no_explorer_as_the_shell() {
        // (issue 2279: Explorer is the one that answers Win+I, so with no Explorer Settings never opened from the keyboard)
        use crate::winkey::machine::{Combo, VK_I};
        const SCAN_I: u32 = 0x17;
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(VK_I, SCAN_I, 0, true), "I press is swallowed");
        assert!(r.feed.push_raw(VK_I, SCAN_I, 0, true), "I auto-repeat is swallowed");
        assert!(r.feed.push_raw(VK_I, SCAN_I, 0, false), "I release follows its press");
        assert!(!r.win_up(VK_LWIN), "the Windows key itself always passes");
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Settings)]);
        assert_eq!(r.mask.sent(), 1);

        // Beside Explorer: Win+I stays Explorer's
        let mut beside = rig_with(true, false, false);
        beside.shared.set_win_e(true);
        beside.shared.set_digits(true);
        beside.win_down(VK_LWIN);
        assert!(!beside.feed.push_raw(VK_I, SCAN_I, 0, true));
        assert!(!beside.feed.push_raw(VK_I, SCAN_I, 0, false));
        beside.win_up(VK_LWIN);
        assert_eq!(beside.posted(), vec![]);
        assert_eq!(beside.mask.sent(), 0);
    }

    #[test]
    fn win_x_opens_the_system_tools_menu_only_with_no_explorer_as_the_shell() {
        // (Explorer is the one that answers Win+X, so with no Explorer the system tools menu never opened from the keyboard)
        use crate::winkey::machine::{Combo, VK_X};
        const SCAN_X: u32 = 0x2D;
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(VK_X, SCAN_X, 0, true), "X press is swallowed");
        assert!(r.feed.push_raw(VK_X, SCAN_X, 0, false), "X release follows its press");
        assert!(!r.win_up(VK_LWIN), "the Windows key itself always passes");
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::SystemMenu)]);
        assert_eq!(r.mask.sent(), 1);

        // Beside Explorer: Win+X stays Explorer's
        let mut beside = rig_with(true, false, false);
        beside.shared.set_win_e(true);
        beside.win_down(VK_LWIN);
        assert!(!beside.feed.push_raw(VK_X, SCAN_X, 0, true));
        assert!(!beside.feed.push_raw(VK_X, SCAN_X, 0, false));
        beside.win_up(VK_LWIN);
        assert_eq!(beside.posted(), vec![]);
        // with Explorer's taskbar hidden its menu does not come up, so ours does (issue 8067); the other chords stay Explorer's
        beside.shared.set_system_menu(true);
        beside.win_down(VK_LWIN);
        assert!(beside.feed.push_raw(VK_X, SCAN_X, 0, true));
        assert!(beside.feed.push_raw(VK_X, SCAN_X, 0, false));
        beside.win_up(VK_LWIN);
        assert_eq!(beside.posted(), vec![Posted::WinCombo(Combo::SystemMenu)]);
        beside.win_down(VK_LWIN);
        assert!(!beside.feed.push_raw(VK_R, 0x13, 0, true));
        assert!(!beside.feed.push_raw(VK_R, 0x13, 0, false));
        beside.win_up(VK_LWIN);
        assert_eq!(beside.posted(), vec![]);
    }

    #[test]
    fn win_x_opens_the_system_tools_menu_with_windows_start_kept() {
        // Issue 8067: when `dock_own_start` is off, `win_on` is false so bare Windows taps stay Windows',
        // while `system_menu_on` still takes Win+X while the Dock hides Windows' taskbar.
        use crate::winkey::machine::{Combo, VK_X};
        const SCAN_X: u32 = 0x2D;
        let mut r = rig_with(false, false, false);
        r.shared.set_system_menu(true);

        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(VK_X, SCAN_X, 0, true), "X press is swallowed with win_on off");
        assert!(r.feed.push_raw(VK_X, SCAN_X, 0, true), "X repeat is swallowed");
        assert!(r.feed.push_raw(VK_X, SCAN_X, 0, false), "X release follows its press");
        assert!(!r.win_up(VK_LWIN), "the Windows key itself always passes");
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::SystemMenu)]);
        assert_eq!(r.mask.sent(), 1);

        // Bare Windows-key tap stays Windows'.
        r.win_down(VK_LWIN);
        assert!(!r.win_up(VK_LWIN), "Windows tap passes when win_on is off");
        assert_eq!(r.posted(), vec![]);
        assert_eq!(r.mask.sent(), 1);

        // Other Explorer chords stay untouched.
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(VK_R, 0x13, 0, true), "Win+R passes beside Explorer");
        assert!(!r.feed.push_raw(VK_R, 0x13, 0, false));
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn win_r_swallows_r_masks_once_and_posts_only_when_combos_are_on() {
        use crate::winkey::machine::Combo;
        const SCAN_R: u32 = 0x13;
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(VK_R, SCAN_R, 0, true), "R press is swallowed");
        assert!(r.feed.push_raw(VK_R, SCAN_R, 0, true), "R auto-repeat is swallowed");
        assert!(r.feed.push_raw(VK_R, SCAN_R, 0, false), "R release follows its press");
        assert!(!r.win_up(VK_LWIN), "the Windows key itself always passes");
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Run)]);
        assert_eq!(r.mask.sent(), 1);

        // Beside Explorer (`combos` off, even with `win_e` and `digits` on): Win+R is left untouched
        let mut beside = rig_with(true, false, false);
        beside.shared.set_win_e(true);
        beside.shared.set_digits(true);
        beside.win_down(VK_LWIN);
        assert!(!beside.feed.push_raw(VK_R, SCAN_R, 0, true));
        assert!(!beside.feed.push_raw(VK_R, SCAN_R, 0, false));
        beside.win_up(VK_LWIN);
        assert_eq!(beside.posted(), vec![]);
        assert_eq!(beside.mask.sent(), 0);

        // A stale Windows-key belief must not swallow a plain typed `r`
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut stale = rig_probing(true, false, false, Some(probe));
        stale.shared.set_combos(true);
        stale.win_down(VK_LWIN);
        assert!(!stale.feed.push_raw(VK_R, SCAN_R, 0, true), "probe says Win is up: R passes as typing");
        assert!(!stale.feed.push_raw(VK_R, SCAN_R, 0, false));
        assert_eq!(stale.posted(), vec![]);
    }

    #[test]
    fn injected_win_space_switches_once_per_press_only_as_the_shell() {
        use crate::winkey::Combo;
        for shell in [false, true] {
            let mut r = rig();
            r.shared.set_combos(shell);
            assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, true));
            for _ in 0..2 {
                assert_eq!(r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, true), shell);
                assert_eq!(r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, true), shell, "repeat");
                assert_eq!(r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, false), shell);
                assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::NextLayout); usize::from(shell)]);
            }
            assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, false));
            assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, true));
            assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, false));
            assert!(r.posted().is_empty());
        }
    }

    #[test]
    fn injected_space_already_down_passes_until_release_and_a_lost_win_up_does_not_take_spaces() {
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut r = rig_probing(true, true, false, Some(probe.clone()));
        r.shared.set_combos(true);
        assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw(VK_RWIN, 0x5C, LLKHF_INJECTED, true));
        probe.set(VK_RWIN, true);
        for down in [true, false] {
            assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, down));
        }
        assert!(r.posted().is_empty());
        for down in [true, false] {
            assert!(r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, down));
        }
        assert_eq!(r.posted(), vec![Posted::WinCombo(crate::winkey::Combo::NextLayout)]);
        probe.set(VK_RWIN, false);
        for down in [true, false] {
            assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, down));
        }
        assert!(r.posted().is_empty());
    }

    #[test]
    fn injected_win_space_leaves_modified_lower_integrity_and_stale_input_alone() {
        let mut r = rig();
        r.shared.set_combos(true);
        assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, true));
        for extra in [ALT_DOWN, 0x02] {
            for down in [true, false] {
                assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED | extra, down));
            }
        }
        for modifier in [VK_LSHIFT, VK_LCONTROL] {
            assert!(!r.feed.push_raw(modifier, 0, LLKHF_INJECTED, true));
            for down in [true, false] {
                assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, down));
            }
            assert!(!r.feed.push_raw(modifier, 0, LLKHF_INJECTED, false));
        }
        r.clock.set(10_000 + STALE_AFTER_MS + 1);
        assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, false));
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn injected_win_r_still_passes_without_opening_run_or_start() {
        let mut r = rig();
        r.shared.set_combos(true);
        assert!(!r.feed.push_raw(VK_RWIN, 0x5C, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw(VK_R, 0x13, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw(VK_R, 0x13, LLKHF_INJECTED, false));
        assert!(!r.feed.push_raw(VK_RWIN, 0x5C, LLKHF_INJECTED, false));
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn injected_e_cancels_a_physical_win_tap_without_opening_a_window() {
        let mut r = rig();
        r.shared.set_win_e(true);
        assert!(!r.win_down(VK_LWIN));
        for down in [true, false] {
            assert!(!r.feed.push_raw(VK_E, 0x12, LLKHF_INJECTED, down));
        }
        assert!(!r.win_up(VK_LWIN));
        assert!(r.posted().is_empty());
    }

    #[test]
    fn injected_win_e_opens_one_window_per_press_only_when_we_own_the_shortcut() {
        use crate::winkey::machine::Combo;
        for (default_manager, shell, taken) in [(false, false, false), (true, false, true), (false, true, true)] {
            let mut r = rig_with(shell, false, false);
            r.shared.set_combos(shell);
            r.shared.set_win_e(default_manager);
            assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, true));
            for _ in 0..2 {
                for down in [true, true, false] {
                    assert_eq!(r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, down), taken);
                }
                assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Explorer); usize::from(taken)]);
            }
            assert!(!r.feed.push_raw(VK_LWIN, 0x5B, LLKHF_INJECTED, false));
            assert!(r.posted().is_empty());
        }
    }

    #[test]
    fn injected_e_held_before_win_and_injected_modified_chords_pass() {
        let mut r = rig_with(false, false, false);
        r.shared.set_win_e(true);
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw(VK_RWIN, 0x5C, LLKHF_INJECTED, true));
        for down in [true, false] {
            assert!(!r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, down));
        }
        for modifier in [VK_LSHIFT, VK_LCONTROL] {
            assert!(!r.feed.push_raw(modifier, 0, LLKHF_INJECTED, true));
            for down in [true, false] {
                assert!(!r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, down));
            }
            assert!(!r.feed.push_raw(modifier, 0, LLKHF_INJECTED, false));
        }
        for extra in [ALT_DOWN, 0x02] {
            for down in [true, false] {
                assert!(!r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED | extra, down));
            }
        }
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn injected_e_passes_after_a_missed_win_release_or_a_stale_heartbeat() {
        use crate::winkey::machine::Combo;
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut r = rig_probing(false, false, false, Some(probe.clone()));
        r.shared.set_win_e(true);
        assert!(!r.feed.push_raw(VK_RWIN, 0x5C, LLKHF_INJECTED, true));
        probe.set(VK_RWIN, true);
        for down in [true, false] {
            assert!(r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, down));
        }
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Explorer)]);
        probe.set(VK_RWIN, false);
        for down in [true, false] {
            assert!(!r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, down));
        }
        assert!(!r.feed.push_raw(VK_RWIN, 0x5C, LLKHF_INJECTED, true));
        probe.set(VK_RWIN, true);
        r.clock.set(10_000 + STALE_AFTER_MS + 1);
        for down in [true, false] {
            assert!(!r.feed.push_raw(KEY_E, SCAN_E, LLKHF_INJECTED, down));
        }
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 1);
    }

    #[test]
    fn injected_space_cancels_a_physical_win_tap_without_switching_layout() {
        let mut r = rig();
        r.shared.set_combos(true);
        assert!(!r.win_down(VK_LWIN));
        for down in [true, false] {
            assert!(!r.feed.push_raw(VK_SPACE, 0x39, LLKHF_INJECTED, down));
        }
        assert!(!r.win_up(VK_LWIN));
        assert!(r.posted().is_empty());
    }

    #[test]
    fn injected_e_and_space_have_independent_repeats_and_releases() {
        use crate::winkey::Combo;
        let mut r = rig();
        r.shared.set_combos(true);
        r.shared.set_win_e(true);
        assert!(!r.feed.push_raw(VK_LWIN, 0x5b, LLKHF_INJECTED, true));
        for (vk, scan) in [(VK_E, 0x12), (VK_SPACE, 0x39), (VK_E, 0x12), (VK_SPACE, 0x39)] {
            assert!(r.feed.push_raw(vk, scan, LLKHF_INJECTED, true));
        }
        for (vk, scan) in [(VK_SPACE, 0x39), (VK_E, 0x12)] {
            assert!(r.feed.push_raw(vk, scan, LLKHF_INJECTED, false));
        }
        assert!(!r.feed.push_raw(VK_LWIN, 0x5b, LLKHF_INJECTED, false));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Explorer), Posted::WinCombo(Combo::NextLayout)]);
    }

    #[test]
    fn an_injected_win_tab_opens_the_switcher_only_in_shell_mode() {
        // issue 5946: a mouse button whose software sends Win+Tab opened nothing with no Explorer
        use crate::winkey::Combo;
        for shell in [false, true] {
            let mut r = rig();
            r.shared.set_combos(shell);
            assert!(!r.feed.push_raw(VK_LWIN, 0x5b, LLKHF_INJECTED, true));
            assert_eq!(r.feed.push_raw(0x09, 0x0F, LLKHF_INJECTED, true), shell, "the press is taken in shell mode only");
            assert_eq!(r.feed.push_raw(0x09, 0x0F, LLKHF_INJECTED, false), shell, "and so is its release");
            assert!(!r.feed.push_raw(VK_LWIN, 0x5b, LLKHF_INJECTED, false));
            if shell {
                assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::TaskView)]);
            } else {
                assert!(r.posted().is_empty(), "beside Explorer Win+Tab stays Task View");
            }
        }
    }

    #[test]
    fn physical_win_hold_cannot_confirm_a_lost_remote_win_release() {
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut r = rig_probing(true, true, false, Some(probe.clone()));
        r.shared.set_combos(true);
        r.shared.set_win_e(true);
        assert!(!r.feed.push_raw(VK_LWIN, 0x5b, LLKHF_INJECTED, true));
        assert!(!r.win_down(VK_LWIN));
        probe.set(VK_LWIN, true);
        for (vk, scan) in [(VK_E, 0x12), (VK_SPACE, 0x39)] {
            assert!(!r.feed.push_raw(vk, scan, LLKHF_INJECTED, true));
            assert!(!r.feed.push_raw(vk, scan, LLKHF_INJECTED, false));
        }
        assert!(!r.win_up(VK_LWIN));
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);
    }

    // ---------------------------------------------------------------- the clipboard panel's keys (rule 9)

    const UP: u32 = 0x26;
    const DOWN: u32 = 0x28;
    const ENTER: u32 = 0x0D;
    const DELETE: u32 = 0x2E;

    fn open_panel(r: &Rig) {
        r.shared.set_clip_open(true, r.clock.now_ms() + 100_000);
    }

    // ---------------------------------------------------------------- Alt+` left to the program in front (issue 4712)

    #[test]
    fn alt_grave_passes_and_opens_nothing_while_it_is_left_to_the_program_in_front() {
        let mut r = rig();
        r.shared.set_grave_left(true);
        r.alt_down();
        assert!(!r.key(GRAVE, SCAN_GRAVE, true, true), "the press reaches the program in front");
        assert!(!r.key(GRAVE, SCAN_GRAVE, false, true), "and so does its release");
        r.alt_up();
        assert_eq!(r.posted(), vec![], "no switcher opened");
        assert_eq!(r.mask.sent(), 0, "nothing was swallowed, so Alt needs no mask");
    }

    #[test]
    fn alt_grave_opens_the_switcher_for_the_front_app_while_the_setting_is_off() {
        let mut r = rig();
        r.alt_down();
        assert!(r.key(GRAVE, SCAN_GRAVE, true, true));
        assert!(r.key(GRAVE, SCAN_GRAVE, false, true), "its release follows its press");
        assert!(matches!(r.posted().as_slice(), [Posted::Chord { effect: Effect::Open { scope: Scope::ThisApp, .. }, .. }]));
    }

    #[test]
    fn the_key_above_tab_still_steps_a_switcher_alt_tab_opened_while_alt_grave_is_left() {
        let mut r = rig();
        r.shared.set_grave_left(true);
        r.alt_down();
        assert!(r.tab_down());
        r.tab_up();
        assert!(r.key(GRAVE, SCAN_GRAVE, true, true), "inside the open switcher the key still steps");
        assert!(r.key(GRAVE, SCAN_GRAVE, false, true));
        let effects: Vec<Effect> = r.posted().into_iter().filter_map(|p| match p { Posted::Chord { effect, .. } => Some(effect), _ => None }).collect();
        assert!(matches!(effects.as_slice(), [Effect::Open { scope: Scope::AllWindows, .. }, Effect::Step { backwards: false }]), "{effects:?}");
    }

    // ---------------------------------------------------------------- Ctrl+Shift+Esc

    fn task_manager_rig() -> Rig {
        let r = rig();
        r.shared.set_task_manager(true);
        r
    }

    fn ctrl_shift_down(r: &mut Rig) {
        assert!(!r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true), "Ctrl is never swallowed");
        assert!(!r.feed.push_raw(VK_LSHIFT, 0x2A, 0, true), "Shift is never swallowed");
    }

    fn ctrl_shift_up(r: &mut Rig) {
        assert!(!r.feed.push_raw(VK_LCONTROL, 0x1D, 0, false));
        assert!(!r.feed.push_raw(VK_LSHIFT, 0x2A, 0, false));
    }

    #[test]
    fn ctrl_shift_esc_is_swallowed_and_posted_once_with_its_release() {
        let mut r = task_manager_rig();
        ctrl_shift_down(&mut r);
        assert!(r.feed.push_raw(ESC, 0x01, 0, true), "the press is swallowed");
        assert!(r.feed.push_raw(ESC, 0x01, 0, true), "so is an auto-repeat");
        assert!(r.feed.push_raw(ESC, 0x01, 0, false), "and the release");
        ctrl_shift_up(&mut r);
        assert_eq!(r.posted(), vec![Posted::TaskManager], "posted once, not for the repeat");
        assert!(!r.feed.push_raw(ESC, 0x01, 0, false), "a release with no press of ours passes");
    }

    #[test]
    fn ctrl_shift_esc_passes_while_the_setting_is_off() {
        let mut r = rig();
        ctrl_shift_down(&mut r);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true));
        assert!(!r.feed.push_raw(ESC, 0x01, 0, false));
        ctrl_shift_up(&mut r);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn ctrl_shift_esc_needs_exactly_ctrl_and_shift() {
        let mut r = task_manager_rig();
        // Esc alone, Ctrl+Esc and Shift+Esc are Windows' (Ctrl+Esc is the Start menu)
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true));
        r.feed.push_raw(ESC, 0x01, 0, false);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true));
        r.feed.push_raw(ESC, 0x01, 0, false);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, false);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, true);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true));
        r.feed.push_raw(ESC, 0x01, 0, false);
        // with Alt too (Ctrl+Shift+Alt+Esc)
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        assert!(!r.feed.push_raw(ESC, 0x01, ALT_DOWN, true));
        r.feed.push_raw(ESC, 0x01, ALT_DOWN, false);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, false);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, false);
        // with the Windows key too
        ctrl_shift_down(&mut r);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true));
        r.feed.push_raw(ESC, 0x01, 0, false);
        r.win_up(VK_LWIN);
        ctrl_shift_up(&mut r);
        assert_eq!(r.posted().iter().filter(|p| **p == Posted::TaskManager).count(), 0);
    }

    /// Our Start on the Windows key and no Explorer (rule 12).
    fn shell_rig() -> Rig {
        let r = rig();
        r.shared.set_combos(true);
        r
    }

    #[test]
    fn ctrl_esc_opens_our_start_when_no_explorer_is_the_shell() {
        for ctrl in [VK_LCONTROL, 0xA3] {
            let mut r = shell_rig();
            assert!(!r.feed.push_raw(ctrl, 0x1D, 0, true), "Ctrl is never swallowed");
            assert!(r.feed.push_raw(ESC, 0x01, 0, true), "the press is swallowed");
            assert!(r.feed.push_raw(ESC, 0x01, 0, true), "so is an auto-repeat");
            assert!(!r.feed.push_raw(ctrl, 0x1D, 0, false));
            assert!(r.feed.push_raw(ESC, 0x01, 0, false), "and the release, also after Ctrl came up");
            assert_eq!(r.posted(), vec![Posted::StartTap], "posted once, not for the repeat");
            assert!(!r.feed.push_raw(ESC, 0x01, 0, true), "Esc alone passes");
            assert!(!r.feed.push_raw(ESC, 0x01, 0, false));
        }
    }

    #[test]
    fn ctrl_esc_stays_windows_beside_explorer_and_with_other_modifiers() {
        let mut r = rig();
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true), "beside Explorer");
        assert!(!r.feed.push_raw(ESC, 0x01, 0, false));
        assert_eq!(r.posted(), vec![]);

        let mut r = shell_rig();
        ctrl_shift_down(&mut r);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true), "Ctrl+Shift+Esc is the Task Manager's");
        assert!(!r.feed.push_raw(ESC, 0x01, 0, false));
        ctrl_shift_up(&mut r);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        assert!(!r.feed.push_raw(ESC, 0x01, ALT_DOWN, true), "with Alt");
        assert!(!r.feed.push_raw(ESC, 0x01, ALT_DOWN, false));
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn ctrl_shift_esc_works_with_the_right_hand_keys_too() {
        let mut r = task_manager_rig();
        r.feed.push_raw(0xA3, 0x1D, 0, true);
        r.feed.push_raw(0xA1, 0x36, 0, true);
        assert!(r.feed.push_raw(ESC, 0x01, 0, true));
        assert!(r.feed.push_raw(ESC, 0x01, 0, false));
        r.feed.push_raw(0xA1, 0x36, 0, false);
        r.feed.push_raw(0xA3, 0x1D, 0, false);
        assert_eq!(r.posted(), vec![Posted::TaskManager]);
    }

    #[test]
    fn ctrl_shift_esc_release_follows_its_press_after_ctrl_came_up_or_the_layer_stood_down() {
        let mut r = task_manager_rig();
        ctrl_shift_down(&mut r);
        assert!(r.feed.push_raw(ESC, 0x01, 0, true));
        ctrl_shift_up(&mut r);
        r.clock.set(r.clock.now_ms() + STALE_AFTER_MS + 1);
        assert!(r.feed.push_raw(ESC, 0x01, 0, false), "the release of a taken press is swallowed though the layer stood down");
        assert!(!r.feed.push_raw(ESC, 0x01, 0, false), "and only once");
    }

    #[test]
    fn ctrl_shift_esc_fails_open_on_a_stale_heartbeat() {
        let mut r = task_manager_rig();
        r.clock.set(r.clock.now_ms() + STALE_AFTER_MS + 1);
        ctrl_shift_down(&mut r);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true), "no beat for a second: Windows gets the key");
        r.feed.push_raw(ESC, 0x01, 0, false);
        ctrl_shift_up(&mut r);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn ctrl_shift_esc_passes_while_the_switcher_stands_down_for_a_full_screen_program() {
        let mut r = task_manager_rig();
        r.shared.beat(true);
        ctrl_shift_down(&mut r);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true));
        r.feed.push_raw(ESC, 0x01, 0, false);
        ctrl_shift_up(&mut r);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn ctrl_shift_esc_sent_by_a_program_passes() {
        let mut r = task_manager_rig();
        ctrl_shift_down(&mut r);
        assert!(!r.feed.push_raw(ESC, 0x01, LLKHF_INJECTED, true));
        assert!(!r.feed.push_raw(ESC, 0x01, LLKHF_INJECTED, false));
        ctrl_shift_up(&mut r);
        assert_eq!(r.posted(), vec![]);
    }

    #[test]
    fn ctrl_shift_esc_in_log_only_mode_posts_but_swallows_nothing() {
        let mut r = rig_with(true, true, true);
        r.shared.set_task_manager(true);
        ctrl_shift_down(&mut r);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true));
        assert!(!r.feed.push_raw(ESC, 0x01, 0, false));
        ctrl_shift_up(&mut r);
        assert_eq!(r.posted(), vec![Posted::TaskManager]);
    }

    // ---------------------------------------------------------------- the volume keys (rule 11)

    #[test]
    fn the_volume_keys_are_taken_only_while_the_switch_is_on() {
        use crate::shellhost::appcmd::VolumeAction::{Down, ToggleMute, Up};
        let mut r = rig();
        assert!(!r.feed.push_raw(0xAF, 0x30, 0, true) && !r.feed.push_raw(0xAF, 0x30, 0, false), "off: Windows' own");
        r.shared.set_volume(true);
        assert!(r.feed.push_raw(0xAF, 0x30, 0, true) && r.feed.push_raw(0xAF, 0x30, 0, true) && r.feed.push_raw(0xAF, 0x30, 0, false));
        assert!(!r.feed.push_raw(0xAF, 0x30, 0, false), "a release with no press of ours passes");
        assert!(r.feed.push_raw(0xAE, 0x2E, 0, true) && r.feed.push_raw(0xAE, 0x2E, 0, false));
        assert!(r.feed.push_raw(0xAD, 0x20, 0, true) && r.feed.push_raw(0xAD, 0x20, 0, true) && r.feed.push_raw(0xAD, 0x20, 0, false));
        assert!(!r.feed.push_raw(0xB3, 0x22, 0, true), "play/pause is not a volume key");
        assert_eq!(r.posted(), vec![Posted::Volume(Up), Posted::Volume(Up), Posted::Volume(Down), Posted::Volume(ToggleMute)], "a held mute toggles once");
    }

    #[test]
    fn the_volume_keys_pass_when_nobody_answers_and_with_the_windows_key() {
        let mut r = rig();
        r.shared.set_volume(true);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(0xAF, 0x30, 0, true));
        r.feed.push_raw(0xAF, 0x30, 0, false);
        r.win_up(VK_LWIN);
        assert!(r.feed.push_raw(0xAE, 0x2E, 0, true));
        r.clock.set(r.clock.now_ms() + STALE_AFTER_MS + 1);
        assert!(r.feed.push_raw(0xAE, 0x2E, 0, false), "the release of a taken press");
        assert!(!r.feed.push_raw(0xAE, 0x2E, 0, true), "no beat for a second: Windows changes the volume");
        assert!(!r.feed.push_raw(0xAE, 0x2E, 0, false));
        assert_eq!(r.posted().iter().filter(|p| matches!(p, Posted::Volume(_))).count(), 1);
    }

    #[test]
    fn a_volume_key_sent_by_a_mouses_software_and_one_in_a_full_screen_game_are_taken_too() {
        let mut r = rig();
        r.shared.set_volume(true);
        r.shared.beat(true);
        assert!(r.feed.push_raw(0xAF, 0x30, LLKHF_INJECTED, true) && r.feed.push_raw(0xAF, 0x30, LLKHF_INJECTED, false));
        assert!(!r.feed.push_raw(0xAF, 0x30, LLKHF_INJECTED | 0x02, true), "not from a program of a lower integrity");
        assert_eq!(r.posted().len(), 1);
    }

    #[test]
    fn clip_keys_are_swallowed_only_while_open() {
        let mut r = rig();
        assert!(!r.feed.push_raw(DOWN, 0x50, 0, true), "closed: the key passes");
        r.feed.push_raw(DOWN, 0x50, 0, false);
        assert_eq!(r.posted(), vec![]);
        open_panel(&r);
        for (key, k) in [(UP, ClipKey::Up), (DOWN, ClipKey::Down), (ENTER, ClipKey::Enter), (ESC, ClipKey::Esc), (DELETE, ClipKey::Delete)] {
            assert!(r.feed.push_raw(key, 0x50, 0, true), "open: the press is swallowed");
            assert!(r.feed.push_raw(key, 0x50, 0, false), "and so is the release");
            assert_eq!(r.posted(), vec![Posted::ClipKey(k)]);
        }
    }

    #[test]
    fn clip_open_never_swallows_with_ctrl_alt_shift_or_win_held() {
        let mut r = rig();
        open_panel(&r);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        assert!(!r.feed.push_raw(DOWN, 0x50, 0, true));
        r.feed.push_raw(DOWN, 0x50, 0, false);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, false);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, true);
        assert!(!r.feed.push_raw(DOWN, 0x50, 0, true));
        r.feed.push_raw(DOWN, 0x50, 0, false);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, false);
        assert!(!r.feed.push_raw(DOWN, 0x50, ALT_DOWN, true), "Alt held");
        r.feed.push_raw(DOWN, 0x50, ALT_DOWN, false);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(DOWN, 0x50, 0, true), "Windows key held");
        r.feed.push_raw(DOWN, 0x50, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted().iter().filter(|p| matches!(p, Posted::ClipKey(_))).count(), 0);
    }

    #[test]
    fn clip_key_up_follows_its_down_after_the_panel_closed() {
        let mut r = rig();
        open_panel(&r);
        assert!(r.feed.push_raw(ENTER, 0x1C, 0, true));
        r.shared.set_clip_open(false, 0);
        assert!(r.feed.push_raw(ENTER, 0x1C, 0, false), "the release of a taken press is swallowed though the panel is closed");
        assert!(!r.feed.push_raw(ENTER, 0x1C, 0, false), "and only once");
        assert!(!r.feed.push_raw(ENTER, 0x1C, 0, true), "a new press passes now");
        r.feed.push_raw(ENTER, 0x1C, 0, false);
    }

    #[test]
    fn clip_open_fails_open_on_a_stale_heartbeat() {
        let mut r = rig();
        open_panel(&r);
        r.clock.set(r.clock.now_ms() + STALE_AFTER_MS + 1);
        assert!(!r.feed.push_raw(DOWN, 0x50, 0, true), "no beat for a second: every key passes");
        r.feed.push_raw(DOWN, 0x50, 0, false);
        assert_eq!(r.posted().iter().filter(|p| matches!(p, Posted::ClipKey(_))).count(), 0);
    }

    #[test]
    fn clip_open_expires_at_its_deadline() {
        let mut r = rig();
        let now = r.clock.now_ms();
        r.shared.set_clip_open(true, now + 500);
        r.clock.set(now + 499);
        assert!(r.shared.clip_open());
        assert!(r.feed.push_raw(DOWN, 0x50, 0, true), "before the deadline the key is ours");
        r.feed.push_raw(DOWN, 0x50, 0, false);
        r.clock.set(now + 500);
        r.shared.beat(false); // (keeps the heartbeat fresh; the lease is renewed by it, so close it first to look at the bare deadline)
        assert!(r.shared.clip_open(), "a beat renews the lease");
        r.shared.set_clip_open(true, now + 600);
        r.clock.set(now + 600);
        assert!(!r.shared.clip_open(), "at the deadline it is over");
        assert!(!r.feed.push_raw(UP, 0x48, 0, true), "so the key passes again");
        r.feed.push_raw(UP, 0x48, 0, false);
    }

    #[test]
    fn letters_and_digits_pass_while_the_panel_is_open() {
        let mut r = rig();
        open_panel(&r);
        for vk in [A, 0x42, 0x31, 0x39, 0x20, 0x08, GRAVE, 0x25, 0x27] {
            assert!(!r.feed.push_raw(vk, 0x1E, 0, true), "{vk:#x} passes");
            assert!(!r.feed.push_raw(vk, 0x1E, 0, false));
        }
        // each of them also asks the panel to close: the user is typing in the program in front (one request per press)
        assert_eq!(r.posted(), vec![Posted::ClipKey(ClipKey::Esc); 9]);
    }

    #[test]
    fn shortcuts_and_modifier_keys_leave_the_panel_open() {
        let mut r = rig();
        open_panel(&r);
        // Ctrl+C: the copy lands in the open list
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        assert!(!r.feed.push_raw(0x43, 0x2E, 0, true));
        r.feed.push_raw(0x43, 0x2E, 0, false);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, false);
        // Shift alone, and Alt+letter
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, true);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, false);
        assert!(!r.feed.push_raw(A, 0x1E, ALT_DOWN, true));
        r.feed.push_raw(A, 0x1E, ALT_DOWN, false);
        assert_eq!(r.posted().iter().filter(|p| matches!(p, Posted::ClipKey(_))).count(), 0);
        // closed: typing asks for nothing
        r.shared.set_clip_open(false, 0);
        assert!(!r.feed.push_raw(A, 0x1E, 0, true));
        r.feed.push_raw(A, 0x1E, 0, false);
        assert_eq!(r.posted().iter().filter(|p| matches!(p, Posted::ClipKey(_))).count(), 0);
    }

    #[test]
    fn an_injected_clip_key_passes_and_the_moves_repeat_but_delete_does_not() {
        let mut r = rig();
        open_panel(&r);
        assert!(!r.feed.push_raw(DOWN, 0x50, LLKHF_INJECTED, true), "a program's key is never ours");
        r.feed.push_raw(DOWN, 0x50, LLKHF_INJECTED, false);
        assert!(r.feed.push_raw(DOWN, 0x50, 0, true));
        assert!(r.feed.push_raw(DOWN, 0x50, 0, true), "the auto-repeat is swallowed too");
        assert!(r.feed.push_raw(DELETE, 0x53, 0, true));
        assert!(r.feed.push_raw(DELETE, 0x53, 0, true));
        assert_eq!(r.posted(), vec![Posted::ClipKey(ClipKey::Down), Posted::ClipKey(ClipKey::Down), Posted::ClipKey(ClipKey::Delete)]);
    }

    #[test]
    fn win_v_still_posts_the_combo() {
        use crate::winkey::Combo;
        use crate::shellhost::input_panel::View;
        let mut r = rig();
        r.shared.set_combos(true);
        open_panel(&r);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(VK_V, 0x2F, 0, true), "Win+V is swallowed as before");
        r.feed.push_raw(VK_V, 0x2F, 0, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::InputPanel(View::Clipboard))]);
    }

    #[test]
    fn typing_modifier_rollover_still_triggers_win_d_once_modifier_is_released() {
        use crate::winkey::machine::Combo;
        for modifier in [VK_LSHIFT, VK_LCONTROL] {
            let mut r = combo_rig(false);
            // User is typing with Shift or Ctrl and presses Win a few ms before releasing that modifier.
            assert!(!r.feed.push_raw(modifier, 0x2A, 0, true));
            assert!(!r.win_down(VK_LWIN));
            assert!(!r.feed.push_raw(modifier, 0x2A, 0, false));
            // Modifier is now up; pressing D must still trigger Win+D cleanly.
            assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "D press after modifier rollover is swallowed");
            assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false), "D release follows its press");
            assert!(!r.win_up(VK_LWIN));
            assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
            assert_eq!(r.mask.sent(), 1);
        }
        // Modifier held throughout D still does not fire plain Win+D.
        let mut r = combo_rig(false);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, true);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true));
        r.feed.push_raw(KEY_D, SCAN_D, 0, false);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, false);
        r.win_up(VK_LWIN);
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn late_d_release_during_mask_send_input_clears_combo_tracking_for_subsequent_typing_and_win_d() {
        use crate::winkey::machine::Combo;
        let mut r = combo_rig(false);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "first Win+D taken");
        // D up (and Win up) arrived while SendInput(0xE8) was running through another hook and are replayed late.
        r.feed.push_raw_late(KEY_D, SCAN_D, 0, false);
        r.feed.push_raw_late(VK_LWIN, 0x5B, 0, false);
        // Ordinary typing of 'd' must pass untouched (not swallowed by a stuck combo_down slot).
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true), "typed 'd' passes");
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        // Second Win+D must trigger immediately.
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "second Win+D taken");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop), Posted::WinCombo(Combo::Desktop)]);
        assert_eq!(r.mask.sent(), 2);
    }

    #[test]
    fn stale_ctrl_and_shift_after_elevated_window_do_not_break_start_tap_win_d_or_esc() {
        use crate::winkey::machine::Combo;
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut r = rig_probing(true, true, false, Some(probe.clone()));
        r.shared.set_combos(true);
        r.shared.set_task_manager(true);

        // User opens elevated HyperTask via Ctrl+Shift+Esc.
        probe.set(VK_LCONTROL, true);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        probe.set(VK_LSHIFT, true);
        r.feed.push_raw(VK_LSHIFT, 0x2A, 0, true);
        assert!(r.feed.push_raw(ESC, 0x01, 0, true));
        assert!(r.feed.push_raw(ESC, 0x01, 0, false));
        assert_eq!(r.posted(), vec![Posted::TaskManager]);

        // Elevated HyperTask takes focus: Ctrl and Shift are released there, so the hook never sees their key-ups!
        probe.set(VK_LCONTROL, false);
        probe.set(VK_LSHIFT, false);

        // Back in a normal window: plain Esc must pass and NOT re-trigger TaskManager.
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true), "plain Esc passes");
        assert!(!r.feed.push_raw(ESC, 0x01, 0, false));
        assert!(r.posted().is_empty());

        // Bare Win tap must still open our Start panel and send the mask key.
        r.win_down(VK_LWIN);
        probe.set(VK_LWIN, true); // Async state changes after the hook returns.
        r.win_up(VK_LWIN);
        probe.set(VK_LWIN, false);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
        assert_eq!(r.mask.sent(), 1);

        // Win+D must still trigger Show Desktop.
        probe.set(VK_LWIN, true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "Win+D taken despite stale tracker mods");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        probe.set(VK_LWIN, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
        assert_eq!(r.mask.sent(), 2);

        // Alt+Tab must still open our switcher (stale Ctrl must not turn it into Ctrl+Alt+Tab).
        probe.set(VK_LMENU, true);
        r.alt_down();
        assert!(r.tab_down(), "Alt+Tab taken despite stale tracker Ctrl");
        assert!(r.tab_up());
        probe.set(VK_LMENU, false);
        r.alt_up();
        assert!(matches!(
            r.posted().as_slice(),
            [Posted::Chord { effect: Effect::Open { .. }, .. }, Posted::Chord { effect: Effect::Choose, .. }]
        ));
    }

    #[test]
    fn lost_d_and_win_releases_over_elevated_window_recover_for_typing_and_next_win_d() {
        use crate::winkey::machine::Combo;
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut r = rig_probing(true, false, false, Some(probe.clone()));
        r.shared.set_combos(true);

        // Case 1: both Win up and D up are lost (e.g. elevated window grabbed focus after Win+D).
        probe.set(VK_LWIN, true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
        probe.set(VK_LWIN, false); // released out of reach; hook never saw Win up or D up
        // Next typed 'd' heals the stale hold and passes instead of being swallowed.
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true), "typed 'd' passes after lost Win+D release");
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(r.posted().is_empty());

        // Case 2: Win up was seen, only D up was lost before focus shifted; fresh Win+D still fires.
        probe.set(VK_LWIN, true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
        probe.set(VK_LWIN, false);
        r.win_up(VK_LWIN);
        // D up never arrived; user presses Win+D again.
        probe.set(VK_LWIN, true);
        r.win_down(VK_LWIN);
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "fresh Win hold clears stale combo_down");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        probe.set(VK_LWIN, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
    }

    #[test]
    fn typing_letter_rollover_and_probed_win_shift_s_both_work() {
        use crate::winkey::machine::Combo;
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut r = rig_probing(true, false, false, Some(probe.clone()));
        r.shared.set_combos(true);

        // Regular typing rollover: a letter is still releasing when Win goes down, then D is pressed.
        assert!(!r.feed.push_raw(A, 0x1E, 0, true));
        probe.set(VK_LWIN, true);
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(A, 0x1E, 0, false));
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "Win+D fires after letter rollover");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        probe.set(VK_LWIN, false);
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);

        // Real Win+Shift+S with probe: live_mods must preserve genuinely held Shift (even before probe updates on Shift down).
        probe.set(VK_LWIN, true);
        r.win_down(VK_LWIN);
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true));
        probe.set(VK_LSHIFT, true);
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, true), "Win+Shift+S still triggers Snip");
        assert!(r.feed.push_raw(KEY_S, SCAN_S, 0, false));
        probe.set(VK_LSHIFT, false);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        probe.set(VK_LWIN, false);
        r.win_up(VK_LWIN);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Snip)]);
    }

    #[test]
    fn typematic_repeat_of_pre_held_key_or_modifier_allows_win_d_but_disarms_start_tap() {
        use crate::winkey::machine::Combo;
        // 1. Pre-held typing key ('a') repeating while Win is held does not spoil Win+D.
        let mut r = combo_rig(false);
        assert!(!r.feed.push_raw(A, 0x1E, 0, true));
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(A, 0x1E, 0, true), "auto-repeat of pre-held 'a' passes");
        assert!(!r.feed.push_raw(A, 0x1E, 0, false));
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "Win+D fires after pre-held repeat");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);

        // 2. Pre-held modifier (Shift) repeating while Win is held does not spoil Win+D once Shift is released.
        let mut r = combo_rig(false);
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true));
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true), "auto-repeat of pre-held Shift passes");
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false));
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "Win+D fires after pre-held Shift repeat");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);

        // 3. Releasing Win without a chord after a pre-held repeat never fires StartTap.
        let mut r = combo_rig(false);
        assert!(!r.feed.push_raw(A, 0x1E, 0, true));
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(A, 0x1E, 0, true));
        assert!(!r.feed.push_raw(A, 0x1E, 0, false));
        assert!(!r.win_up(VK_LWIN), "disarmed by pre-held repeat");
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);
    }

    #[test]
    fn typematic_repeat_of_pre_held_combo_key_passes_until_released_and_pressed_anew() {
        use crate::winkey::machine::Combo;
        let mut r = combo_rig(false);
        // 'd' is already held while typing when Win goes down.
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true));
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true), "repeat of pre-held 'd' must not trigger Win+D or be swallowed");
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true));
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);
        // Releasing 'd' clears pre_win_down; pressing 'd' freshly now triggers Win+D.
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "fresh D press triggers Win+D");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
        assert_eq!(r.mask.sent(), 1);

        // If 'd' was actually released out-of-reach before Win went down, probe prunes phys_down at Win down
        // (without querying probe.down(VK_LWIN) on Win's own down event).
        let probe = Arc::new(crate::winkey::fakes::FakeProbe::default());
        let mut p = rig_probing(true, false, false, Some(probe.clone()));
        p.shared.set_combos(true);
        probe.set(KEY_D, true);
        assert!(!p.feed.push_raw(KEY_D, SCAN_D, 0, true));
        probe.set(KEY_D, false); // released out of reach
        probe.set(VK_LWIN, false); // GetAsyncKeyState not yet updated during Win down callback
        assert!(!p.win_down(VK_LWIN));
        probe.set(VK_LWIN, true);
        assert!(p.feed.push_raw(KEY_D, SCAN_D, 0, true), "pruned stale 'd' allows Win+D");
        assert!(p.feed.push_raw(KEY_D, SCAN_D, 0, false));
        probe.set(VK_LWIN, false);
        assert!(!p.win_up(VK_LWIN));
        assert_eq!(p.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
    }

    #[test]
    fn fresh_non_combo_key_after_win_down_still_blocks_subsequent_combo() {
        let mut r = combo_rig(false);
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(0x42 /* B */, 0x30, 0, true));
        assert!(!r.feed.push_raw(0x42 /* B */, 0x30, 0, false));
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, true), "Win+B+E stays ignored");
        assert!(!r.feed.push_raw(KEY_E, SCAN_E, 0, false));
        assert!(!r.win_up(VK_LWIN));
        assert!(r.posted().is_empty());
    }

    #[test]
    fn late_win_down_when_active_allows_win_d_while_late_tap_never_starts_and_late_release_clears_pre_held() {
        use crate::winkey::machine::Combo;
        // 1. Late Win down followed by D triggers Win+D.
        let mut r = combo_rig(false);
        assert!(!r.feed.push_raw_late(VK_LWIN, 0x5B, 0, true));
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "Win+D still fires after late Win down");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);

        // 2. Late Win down followed by Win up does not fire StartTap.
        let mut r = combo_rig(false);
        assert!(!r.feed.push_raw_late(VK_LWIN, 0x5B, 0, true));
        assert!(!r.win_up(VK_LWIN), "late Win hold never becomes StartTap");
        assert!(r.posted().is_empty());
        assert_eq!(r.mask.sent(), 0);

        // 3. Late physical release of a pre-held combo key clears pre_win_down so fresh press fires Win+D.
        let mut r = combo_rig(false);
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true));
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw_late(KEY_D, SCAN_D, 0, false));
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true), "fresh D after late D release fires Win+D");
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(!r.win_up(VK_LWIN));
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
    }

    #[test]
    fn deferred_injected_win_release_after_atomic_tap_mask_is_an_idempotent_noop() {
        let mut r = rig();
        assert!(!r.win_down(VK_LWIN));
        assert!(r.win_up(VK_LWIN), "physical Win up swallowed on StartTap");
        assert!(!r.shared.believed().win);
        assert_eq!(r.mask.sent(), 1);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
        // The injected Win up from send_tap_mask arrives re-entrantly via DEFERRED (late + injected).
        assert!(!r.feed.push_raw_late(VK_LWIN, 0x5B, LLKHF_INJECTED, false));
        assert!(!r.shared.believed().win);
        assert!(r.posted().is_empty());
        // Next physical tap still works cleanly.
        assert!(!r.win_down(VK_LWIN));
        assert!(r.win_up(VK_LWIN));
        assert_eq!(r.mask.sent(), 2);
        assert_eq!(r.posted(), vec![Posted::StartTap]);
    }

    #[test]
    fn shortcuts_swallowed_by_a_later_hook_pass_untouched_and_local_shortcuts_recover_immediately() {
        // When a later WH_KEYBOARD_LL hook (e.g. a software KVM like Deskflow/Input Leap/Mouse Without Borders,
        // or a key remapper) swallows modifier presses before Windows updates `gafAsyncKeyState`, our layer sees
        // `probe.down(mod) == false` and `LLKHF_ALTDOWN == 0` regardless of foreground window or cursor state.
        // Bare Win taps (LWin and RWin), Win+D, Win+Shift+S, Alt+Tab, and Ctrl+Shift+Esc must all pass untouched
        // with zero mask injections, and the very next local press must work immediately without waiting for a beat.
        use crate::winkey::fakes::FakeProbe;
        use crate::winkey::machine::Combo;
        let probe = Arc::new(FakeProbe::default());
        let mut r = rig_probing(true, true, false, Some(probe.clone()));
        r.shared.set_combos(true);
        r.shared.set_task_manager(true);

        // Bare LWin and RWin taps whose down was swallowed by a later hook pass both edges.
        for (vk, scan) in [(VK_LWIN, 0x5B), (VK_RWIN, 0x5C)] {
            assert!(!r.key(vk, scan, true, false));
            assert!(!r.key(vk, scan, false, false), "forwarded Win release passes without tap mask");
        }
        // Win+D and Win+Shift+S whose Win/Shift downs were swallowed pass untouched.
        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, true), "Win+D passes when later hook swallowed Win down");
        assert!(!r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(!r.win_up(VK_LWIN));

        assert!(!r.win_down(VK_LWIN));
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true));
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, true), "Win+Shift+S passes when later hook swallowed Win/Shift");
        assert!(!r.feed.push_raw(KEY_S, SCAN_S, 0, false));
        assert!(!r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false));
        assert!(!r.win_up(VK_LWIN));

        // Alt+Tab when later hook swallowed Alt down (`LLKHF_ALTDOWN` stays 0) passes untouched.
        assert!(!r.alt_down());
        assert!(!r.key(VK_TAB, SCAN_TAB, true, false), "Alt+Tab passes when later hook swallowed Alt down");
        assert!(!r.key(VK_TAB, SCAN_TAB, false, false));
        assert!(!r.alt_up());

        // Ctrl+Shift+Esc when later hook swallowed Ctrl/Shift downs passes untouched.
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, true);
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, true);
        assert!(!r.feed.push_raw(ESC, 0x01, 0, true), "Ctrl+Shift+Esc passes when later hook swallowed Ctrl/Shift");
        assert!(!r.feed.push_raw(ESC, 0x01, 0, false));
        r.feed.push_raw(VK_LSHIFT, SCAN_SHIFT, 0, false);
        r.feed.push_raw(VK_LCONTROL, 0x1D, 0, false);
        assert_eq!(r.mask.sent(), 0);
        assert!(r.posted().is_empty());

        // Returning locally: the very next Win tap and Win+D work immediately with zero heartbeat delay.
        for (vk, scan) in [(VK_LWIN, 0x5B), (VK_RWIN, 0x5C)] {
            assert!(!r.key(vk, scan, true, false));
            probe.set(vk, true);
            assert!(r.key(vk, scan, false, false), "local Win tap opens Start");
            probe.set(vk, false);
        }
        assert_eq!(r.posted(), vec![Posted::StartTap, Posted::StartTap]);

        assert!(!r.win_down(VK_LWIN));
        probe.set(VK_LWIN, true);
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, true));
        assert!(r.feed.push_raw(KEY_D, SCAN_D, 0, false));
        assert!(!r.win_up(VK_LWIN));
        probe.set(VK_LWIN, false);
        assert_eq!(r.posted(), vec![Posted::WinCombo(Combo::Desktop)]);
    }
}
