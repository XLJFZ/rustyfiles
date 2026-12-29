//! Ctrl pressed twice as a global shortcut ([`crate::hotkey::DOUBLE_CTRL`]).
//!
//! WHY a keyboard hook: `RegisterHotKey` takes a key with modifiers and never a modifier alone. The hook only listens: every key goes
//! on untouched, nothing is recorded, and it exists only while this shortcut is the chosen one. It has a thread of its own, as every
//! hook here (a busy interface thread would hold up the keyboard of the whole system). It hears nothing while a program running as
//! administrator is in front; Windows keeps those keys from it.
//!
//! WHY no mouse hook beside it, for Ctrl+click: a mouse hook that stalls freezes the pointer (see `cursor_blur`). Windows remembers
//! that a button was pressed since it was last asked. A program that asks all the time can take that answer away, and then two quick
//! Ctrl+clicks look like two taps; the search that opens closes again with Esc, which is worth less than the pointer. Ctrl+wheel is told
//! apart by how long Ctrl is held: two short turns, Ctrl let go between them, still count.
//!
//! Windows takes a hook off without a word when it was late to answer (a computer busy to the limit, or just awake). This one is put
//! in anew every minute ([`RENEW_MS`]), so the shortcut is not dead until the next start.
//!
//! Keys sent by a program count as pressed ones: a Ctrl moved to another key by PowerToys or AutoHotkey comes that way.

use std::sync::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_LBUTTON, VK_LCONTROL, VK_LWIN, VK_MBUTTON, VK_MENU, VK_RBUTTON, VK_RCONTROL, VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, PeekMessageW, PostMessageW, SetTimer, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
};

use crate::switcher::hook::{Handshake, post_quit};

/// A press held longer than this is no tap: Ctrl held while deciding what to click, or while the wheel zooms.
const HOLD_MS: u32 = 300;
/// The longest wait between the two taps.
const GAP_MS: u32 = 300;

/// How often the hook is put in anew.
const RENEW_MS: u32 = 60_000;

/// One event of the keyboard, as far as the two taps care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    /// Ctrl went down, `alone`: no other modifier is held.
    CtrlDown { alone: bool },
    CtrlUp,
    /// Any other key went down.
    Other,
}

/// The two taps, pure. Times are the system's milliseconds, which wrap.
#[derive(Clone, Copy, Debug, Default)]
struct Taps {
    /// Ctrl is down: what comes next is its repeat.
    held: bool,
    /// When the Ctrl that is down went down, while it can still be a tap.
    down: Option<u32>,
    /// When the first tap was let go.
    first: Option<u32>,
}

impl Taps {
    /// `clicked`: whether a mouse button was pressed since it was last asked. True: this was the second of two taps.
    fn on(&mut self, ev: Event, now: u32, clicked: impl FnOnce() -> bool) -> bool {
        match ev {
            Event::CtrlDown { .. } if self.held => {}
            Event::CtrlDown { alone } => {
                self.held = true;
                // (asked in any case: it also forgets the clicks from before this press)
                let clicked = clicked();
                self.first = self.first.filter(|t| alone && !clicked && now.wrapping_sub(*t) <= GAP_MS);
                self.down = alone.then_some(now);
            }
            Event::CtrlUp => {
                self.held = false;
                let tap = self.down.take().is_some_and(|t| now.wrapping_sub(t) <= HOLD_MS) && !clicked();
                if tap && self.first.take().is_some() {
                    return true;
                }
                self.first = tap.then_some(now);
            }
            Event::Other => {
                self.down = None;
                self.first = None;
            }
        }
        false
    }
}

static TAPS: Mutex<Option<Taps>> = Mutex::new(None);
/// The window that is told (0: nobody listens), and the id it is told with.
static TELL: AtomicIsize = AtomicIsize::new(0);
/// The key that went down last, no Ctrl: held on (W in a game, Ctrl to crouch) it makes the taps no taps, and its repeat, which would
/// tell, ends when Ctrl goes down.
static LAST_KEY: AtomicU32 = AtomicU32::new(0);

fn key_state(vk: VIRTUAL_KEY) -> i16 {
    unsafe { GetAsyncKeyState(i32::from(vk.0)) }
}

fn clicked() -> bool {
    // (every one is asked: asking is what makes Windows forget the press)
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2].into_iter().fold(false, |any, b| key_state(b) != 0 || any)
}

fn event_of(msg: u32, vk: u32, others_held: impl FnOnce() -> bool) -> Option<Event> {
    let ctrl = vk == u32::from(VK_LCONTROL.0) || vk == u32::from(VK_RCONTROL.0);
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN if ctrl => Some(Event::CtrlDown { alone: !others_held() }),
        WM_KEYDOWN | WM_SYSKEYDOWN => Some(Event::Other),
        WM_KEYUP | WM_SYSKEYUP if ctrl => Some(Event::CtrlUp),
        _ => None,
    }
}

unsafe extern "system" fn hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp.0 != 0 {
        // SAFETY: what the system gives a low-level keyboard hook
        let kb = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        let others = || [VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VIRTUAL_KEY(LAST_KEY.load(Ordering::Relaxed) as u16)].into_iter().any(|k| k.0 != 0 && key_state(k) < 0);
        if let Some(ev) = event_of(wp.0 as u32, kb.vkCode, others) {
            if ev == Event::Other {
                LAST_KEY.store(kb.vkCode, Ordering::Relaxed);
            }
            let twice = TAPS.lock().unwrap_or_else(|p| p.into_inner()).as_mut().is_some_and(|t| t.on(ev, kb.time, clicked));
            let to = TELL.load(Ordering::Acquire);
            if twice && to != 0 {
                unsafe {
                    let _ = PostMessageW(Some(HWND(to as *mut _)), WM_HOTKEY, WPARAM(crate::hotkey::ID as usize), LPARAM(0));
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

struct Listener {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// INSTALLS A SYSTEM-WIDE KEYBOARD HOOK that swallows nothing. `None`: Windows refused it.
    fn start() -> Option<Listener> {
        let (tx, rx) = std::sync::mpsc::channel::<u32>();
        // (a starter that gave up waiting a moment too early would leave a hook that nobody takes off)
        let handshake = Arc::new(Handshake::default());
        let for_thread = handshake.clone();
        let thread = std::thread::Builder::new()
            .name("rf-double-ctrl".into())
            .spawn(move || {
                // (a hook that answers late holds up the keys of every hook after it in the chain)
                crate::switcher::hook::hook_thread_priority();
                let install = || unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) };
                let Ok(mut hook) = install() else { return };
                // the thread's queue exists before its id is handed out: a WM_QUIT posted at once is not lost
                let mut msg = MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                }
                let id = unsafe { GetCurrentThreadId() };
                let _ = tx.send(id);
                if for_thread.publish(id) {
                    // (it ends with the thread)
                    unsafe { SetTimer(None, 0, RENEW_MS, None) };
                    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
                        // (the new one first: no key goes by unheard, and none is heard twice, since keys are heard only in GetMessage)
                        if msg.message == WM_TIMER
                            && let Ok(anew) = install()
                        {
                            let _ = unsafe { UnhookWindowsHookEx(std::mem::replace(&mut hook, anew)) };
                        }
                        unsafe {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
                unsafe {
                    let _ = UnhookWindowsHookEx(hook);
                }
            })
            .ok()?;
        let Ok(thread_id) = rx.recv_timeout(std::time::Duration::from_secs(2)) else {
            if let Some(id) = handshake.abandon() {
                post_quit(id);
            }
            return None;
        };
        Some(Listener { thread_id, thread: Some(thread) })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        post_quit(self.thread_id);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// From now on `hwnd` gets the message of the first hotkey (`WM_HOTKEY`) when Ctrl is pressed twice; `None` ends that and takes the
/// hook off. False: Windows refused the hook.
pub(crate) fn listen(hwnd: Option<isize>) -> bool {
    static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);
    let mut l = LISTENER.lock().unwrap_or_else(|p| p.into_inner());
    TELL.store(hwnd.unwrap_or(0), Ordering::Release);
    *TAPS.lock().unwrap_or_else(|p| p.into_inner()) = hwnd.map(|_| Taps::default());
    if hwnd.is_none() {
        *l = None;
        return true;
    }
    if l.is_none() {
        *l = Listener::start();
    }
    l.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    enum E {
        Down,
        Up,
        /// Ctrl down with Shift, Alt or a Windows key held.
        DownWithOther,
        Key,
        Click,
    }
    use E::*;

    /// Runs `events` (each with the ms since the one before) and says how many times the shortcut was pressed.
    fn pressed(events: &[(u32, E)]) -> usize {
        // (the clock wraps in the middle of every one of them)
        let (mut now, mut taps, mut click, mut n) = (u32::MAX - 100, Taps::default(), false, 0);
        for (ms, e) in events {
            now = now.wrapping_add(*ms);
            let ev = match e {
                Down => Event::CtrlDown { alone: true },
                DownWithOther => Event::CtrlDown { alone: false },
                Up => Event::CtrlUp,
                Key => Event::Other,
                Click => {
                    click = true;
                    continue;
                }
            };
            n += usize::from(taps.on(ev, now, || std::mem::take(&mut click)));
        }
        n
    }

    #[test]
    fn two_quick_taps_are_one_press() {
        assert_eq!(pressed(&[(0, Down), (80, Up)]), 0, "one tap does nothing");
        assert_eq!(pressed(&[(0, Down), (80, Up), (120, Down), (80, Up)]), 1);
        assert_eq!(pressed(&[(0, Down), (80, Up), (120, Down), (80, Up), (120, Down), (80, Up)]), 1, "a third tap is a first one again");
        assert_eq!(pressed(&[(0, Click), (900, Down), (80, Up), (120, Down), (80, Up)]), 1, "a click from before is forgotten");
        assert_eq!(pressed(&[(0, Key), (20, Down), (80, Up), (120, Down), (80, Up)]), 1, "right after typing");
    }

    #[test]
    fn a_held_or_slow_ctrl_is_none() {
        // (a held key repeats)
        assert_eq!(pressed(&[(0, Down), (250, Down), (30, Down), (300, Up), (100, Down), (80, Up)]), 0, "the first was held");
        assert_eq!(pressed(&[(0, Down), (80, Up), (100, Down), (900, Up)]), 0, "the second was held");
        assert_eq!(pressed(&[(0, Down), (80, Up), (600, Down), (80, Up)]), 0, "too long between them");
        assert_eq!(pressed(&[(0, Down), (80, Up), (600, Down), (80, Up), (100, Down), (80, Up)]), 1, "the late one is a first tap");
    }

    #[test]
    fn ctrl_with_a_key_or_a_click_is_none() {
        assert_eq!(pressed(&[(0, Down), (50, Key), (50, Up), (50, Down), (50, Key), (50, Up)]), 0, "Ctrl+C, Ctrl+V");
        assert_eq!(pressed(&[(0, Down), (40, Up), (40, Down), (20, Key), (20, Up), (40, Down), (40, Up)]), 0, "Ctrl+C between two taps");
        assert_eq!(pressed(&[(0, Down), (50, Click), (50, Up), (50, Down), (50, Click), (50, Up)]), 0, "Ctrl+click twice");
        assert_eq!(pressed(&[(0, Down), (40, Up), (40, Click), (40, Down), (40, Up)]), 0, "a click between the taps");
        assert_eq!(pressed(&[(0, Down), (40, Up), (40, Key), (40, Down), (40, Up)]), 0, "a letter between the taps");
    }

    #[test]
    fn altgr_and_other_modifiers_are_none() {
        // AltGr is Ctrl and then Alt with it (ą, @, €)
        assert_eq!(pressed(&[(0, Down), (0, Key), (60, Up), (60, Down), (0, Key), (60, Up)]), 0);
        // Ctrl tapped twice with Shift held (Ctrl+Shift switches the keyboard layout)
        assert_eq!(pressed(&[(0, DownWithOther), (60, Up), (60, DownWithOther), (60, Up)]), 0);
    }

    #[test]
    fn a_release_that_was_never_seen_does_not_stop_it() {
        // (Ctrl went down here and up in a program running as administrator)
        assert_eq!(pressed(&[(0, Down), (5000, Down), (60, Up), (100, Down), (60, Up), (100, Down), (60, Up)]), 1);
    }

    #[test]
    fn the_messages_of_the_hook_are_read() {
        let (l, r, c) = (u32::from(VK_LCONTROL.0), u32::from(VK_RCONTROL.0), u32::from(b'C'));
        assert_eq!(event_of(WM_KEYDOWN, l, || false), Some(Event::CtrlDown { alone: true }));
        assert_eq!(event_of(WM_SYSKEYDOWN, r, || true), Some(Event::CtrlDown { alone: false }));
        assert_eq!(event_of(WM_KEYUP, r, || false), Some(Event::CtrlUp));
        assert_eq!(event_of(WM_KEYDOWN, c, || false), Some(Event::Other));
        assert_eq!(event_of(WM_KEYUP, c, || false), None, "a letter let go after the first tap began is no key between");
    }
}
