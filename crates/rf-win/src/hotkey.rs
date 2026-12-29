//! Two global keyboard shortcuts (RegisterHotKey) on one hidden window: the first for the quick
//! search, the second for stopping/resuming a USB drive (#3065). Each works whichever app is in
//! front. They live on a thread of their own, because a hotkey belongs to the thread that
//! registered it and arrives as WM_HOTKEY in that thread's queue.

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey, VkKeyScanW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PostMessageW, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE,
    WM_APP, WM_HOTKEY, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::w;

/// Ctrl pressed twice, as the first hotkey can be ([`set`]): written as two strokes, so it is no shortcut [`parse`] knows.
pub const DOUBLE_CTRL: &str = "ctrl ctrl";

pub(crate) const ID: i32 = 0x5251; // "RQ"
const ID_SECOND: i32 = 0x5252; // "RR"
const ID_THIRD: i32 = 0x5253; // "RS"
/// The chords of the Windows key held for the shell ([`set_chords`]): the id is this plus the virtual key.
const ID_CHORDS: i32 = 0x5300;
const WM_SET_CHORDS: u32 = WM_APP + 34;
const WM_SET: u32 = WM_APP + 31;
const WM_SET_SECOND: u32 = WM_APP + 32;
const WM_SET_THIRD: u32 = WM_APP + 33;

/// Why a shortcut can't be the hotkey.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    /// Not a shortcut we can register (no modifier, unknown key).
    Invalid,
    /// Another app (or Windows) has it.
    Taken,
}

struct Hotkey {
    hwnd: isize,
    /// Commands for the hotkey thread: the shortcut to hold (None: none) and where to answer.
    pending: Mutex<Option<(Option<(HOT_KEY_MODIFIERS, u32)>, Sender<Result<(), HotkeyError>>)>>,
    on_press: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// The same pair for the second hotkey, kept apart so setting one never disturbs the other.
    pending_second: Mutex<Option<(Option<(HOT_KEY_MODIFIERS, u32)>, Sender<Result<(), HotkeyError>>)>>,
    on_press_second: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// The third: Win+Shift+S held for the screen snip while no Explorer is the shell, for the times the keyboard hook cannot
    /// see it (a program running as administrator is in front).
    pending_third: Mutex<Option<(Option<(HOT_KEY_MODIFIERS, u32)>, Sender<Result<(), HotkeyError>>)>>,
    on_press_third: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// The keys wanted together with the Windows key, and the ones Windows has given us.
    chords: Mutex<(Vec<u32>, Vec<u32>)>,
    on_chord: Mutex<Option<Box<dyn Fn(u32) + Send>>>,
}

fn hotkey() -> &'static Hotkey {
    static H: OnceLock<Hotkey> = OnceLock::new();
    H.get_or_init(|| {
        let (tx, rx) = channel::<isize>();
        std::thread::Builder::new()
            .name("rf-hotkey".into())
            .spawn(move || unsafe {
                let inst = GetModuleHandleW(None).unwrap_or_default();
                let class = w!("rustyfiles.Hotkey");
                let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, ..Default::default() };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0), class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
                    .map(|h| h.0 as isize)
                    .unwrap_or(0);
                let _ = tx.send(hwnd);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            })
            .expect("spawn hotkey thread");
        Hotkey {
            hwnd: rx.recv().unwrap_or(0),
            pending: Mutex::new(None),
            on_press: Mutex::new(None),
            pending_second: Mutex::new(None),
            on_press_second: Mutex::new(None),
            pending_third: Mutex::new(None),
            on_press_third: Mutex::new(None),
            chords: Mutex::new((Vec::new(), Vec::new())),
            on_chord: Mutex::new(None),
        }
    })
}

/// Applies one pending "hold this shortcut (or none)" command for hotkey `id`.
fn apply_pending(hwnd: HWND, id: i32, pending: &Mutex<Option<(Option<(HOT_KEY_MODIFIERS, u32)>, Sender<Result<(), HotkeyError>>)>>) {
    if let Some((keys, reply)) = pending.lock().take() {
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
        let r = match keys {
            None => Ok(()),
            Some((mods, vk)) => unsafe { RegisterHotKey(Some(hwnd), id, mods | MOD_NOREPEAT, vk) }.map_err(|_| HotkeyError::Taken),
        };
        let _ = reply.send(r);
    }
}

/// What to let go of and what to ask Windows for, so that `held` becomes `wanted`.
fn chord_changes(wanted: &[u32], held: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let not_in = |a: &[u32], b: &[u32]| a.iter().copied().filter(|v| !b.contains(v)).collect::<Vec<u32>>();
    (not_in(held, wanted), not_in(wanted, held))
}

fn apply_chords(hwnd: HWND) {
    let mut chords = hotkey().chords.lock();
    let (drop, take) = chord_changes(&chords.0, &chords.1);
    for vk in drop {
        // SAFETY: the window belongs to this thread, which registered the hotkey
        let _ = unsafe { UnregisterHotKey(Some(hwnd), ID_CHORDS + vk as i32) };
        chords.1.retain(|v| *v != vk);
    }
    for vk in take {
        // SAFETY: as above
        match unsafe { RegisterHotKey(Some(hwnd), ID_CHORDS + vk as i32, MOD_WIN | MOD_NOREPEAT, vk) } {
            Ok(()) => chords.1.push(vk),
            // (no fault: Windows' host for Store apps may hold some of them)
            Err(e) => log::info!("the Windows key with key {vk:#x} could not be registered as a hotkey: {e}"),
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY if wp.0 as i32 == ID => {
            if let Some(f) = hotkey().on_press.lock().as_ref() {
                f();
            }
            LRESULT(0)
        }
        WM_HOTKEY if wp.0 as i32 == ID_SECOND => {
            if let Some(f) = hotkey().on_press_second.lock().as_ref() {
                f();
            }
            LRESULT(0)
        }
        WM_HOTKEY if wp.0 as i32 == ID_THIRD => {
            if let Some(f) = hotkey().on_press_third.lock().as_ref() {
                f();
            }
            LRESULT(0)
        }
        WM_HOTKEY if (ID_CHORDS..ID_CHORDS + 256).contains(&(wp.0 as i32)) => {
            if let Some(f) = hotkey().on_chord.lock().as_ref() {
                f((wp.0 as i32 - ID_CHORDS) as u32);
            }
            LRESULT(0)
        }
        WM_SET_CHORDS => {
            apply_chords(hwnd);
            LRESULT(0)
        }
        WM_SET_THIRD => {
            apply_pending(hwnd, ID_THIRD, &hotkey().pending_third);
            LRESULT(0)
        }
        WM_SET => {
            apply_pending(hwnd, ID, &hotkey().pending);
            LRESULT(0)
        }
        WM_SET_SECOND => {
            apply_pending(hwnd, ID_SECOND, &hotkey().pending_second);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Where a press goes (called on the hotkey thread; the newest caller wins).
pub fn set_handler(f: impl Fn() + Send + 'static) {
    *hotkey().on_press.lock() = Some(Box::new(f));
}

/// Where a press of the second hotkey goes (called on the hotkey thread; the newest caller wins).
pub fn set_second_handler(f: impl Fn() + Send + 'static) {
    *hotkey().on_press_second.lock() = Some(Box::new(f));
}

fn set_on(pending: &Mutex<Option<(Option<(HOT_KEY_MODIFIERS, u32)>, Sender<Result<(), HotkeyError>>)>>, wm_set: u32, keys: Option<&str>) -> Result<(), HotkeyError> {
    let parsed = match keys {
        None => None,
        Some(k) => Some(parse(k).ok_or(HotkeyError::Invalid)?),
    };
    let h = hotkey();
    if h.hwnd == 0 {
        return Err(HotkeyError::Taken);
    }
    let (tx, rx) = channel();
    *pending.lock() = Some((parsed, tx));
    unsafe {
        let _ = PostMessageW(Some(HWND(h.hwnd as *mut _)), wm_set, WPARAM(0), LPARAM(0));
    }
    rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(Err(HotkeyError::Taken))
}

/// Makes `keys` (GPUI's syntax, as the shortcut editor records it: "alt-space",
/// "ctrl-shift-k") the hotkey, or drops it (`None`). Waits for the answer: `Taken` when another
/// app holds the shortcut. [`DOUBLE_CTRL`] is heard in another way (`double_ctrl`) and no app can hold it.
pub fn set(keys: Option<&str>) -> Result<(), HotkeyError> {
    let twice = keys.is_some_and(|k| k.trim() == DOUBLE_CTRL);
    let r = set_on(&hotkey().pending, WM_SET, keys.filter(|_| !twice));
    if !crate::double_ctrl::listen(twice.then(|| hotkey().hwnd)) {
        log::warn!("hotkey: Windows refused the keyboard hook that hears Ctrl pressed twice");
        // (no other app has it: "can't be used" is what Settings say to this one)
        return Err(HotkeyError::Invalid);
    }
    r
}

/// The second hotkey (USB stop/resume): makes `keys` the hotkey, or drops it (`None` unregisters
/// it). Same answer as [`set`].
pub fn set_second(keys: Option<&str>) -> Result<(), HotkeyError> {
    set_on(&hotkey().pending_second, WM_SET_SECOND, keys)
}

/// Where a press of the third hotkey (the snip's Win+Shift+S) goes (called on the hotkey thread; the newest caller wins).
pub fn set_third_handler(f: impl Fn() + Send + 'static) {
    *hotkey().on_press_third.lock() = Some(Box::new(f));
}

/// The third hotkey (the snip's Win+Shift+S while no Explorer is the shell): makes `keys` the hotkey, or drops it. Same answer as
/// [`set`].
pub fn set_third(keys: Option<&str>) -> Result<(), HotkeyError> {
    set_on(&hotkey().pending_third, WM_SET_THIRD, keys)
}

/// Where a press of one of the [`set_chords`] goes, with its virtual key (called on the hotkey thread; the newest caller wins).
pub fn set_chord_handler(f: impl Fn(u32) + Send + 'static) {
    *hotkey().on_chord.lock() = Some(Box::new(f));
}

/// Holds the Windows key together with each of these virtual keys as hotkeys, and lets go of the others. Does not wait for Windows:
/// one that another program has is written to the log.
pub fn set_chords(vks: &[u32]) {
    let h = hotkey();
    if h.hwnd == 0 {
        return;
    }
    h.chords.lock().0 = vks.iter().copied().filter(|v| (1..256).contains(v)).collect();
    // SAFETY: a message to a window of this process
    let _ = unsafe { PostMessageW(Some(HWND(h.hwnd as *mut _)), WM_SET_CHORDS, WPARAM(0), LPARAM(0)) };
}

/// A `VkKeyScanW` result as the modifiers and key to register: the low byte is the virtual key,
/// the high byte the modifiers that type the character (1 Shift, 2 Ctrl, 4 Alt). They have to join
/// the ones written in the shortcut, because GPUI records Shift+digit as the character it types,
/// without Shift ("ctrl-@" for Ctrl+Shift+2 on a US layout): keeping only the key would register
/// Ctrl+2 and take it from every program. AltGr types as Ctrl+Alt, so a character that needs it
/// keeps both. A bit with no `RegisterHotKey` modifier (hankaku, 8, or a layout driver's reserved
/// bits) is refused rather than registered as different keys, and so is -1, no key types it.
fn scanned_key(scan: i16, mods: HOT_KEY_MODIFIERS) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    if scan == -1 {
        return None;
    }
    let needed = (scan as u16 >> 8) as u8;
    if needed & !0b111 != 0 {
        return None;
    }
    let mut mods = mods;
    if needed & 1 != 0 {
        mods |= MOD_SHIFT;
    }
    if needed & 2 != 0 {
        mods |= MOD_CONTROL;
    }
    if needed & 4 != 0 {
        mods |= MOD_ALT;
    }
    Some((mods, (scan & 0xFF) as u32))
}

/// "alt-space" → (MOD_ALT, VK_SPACE). A modifier is required (a bare key would be taken from
/// every app).
pub fn parse(keys: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let keys = keys.trim().to_ascii_lowercase();
    let (mods_part, key) = match keys.strip_suffix("--") {
        Some(m) => (m.to_string(), "-".to_string()),
        None => match keys.rsplit_once('-') {
            Some((m, k)) => (m.to_string(), k.to_string()),
            None => (String::new(), keys.clone()),
        },
    };
    let mut mods = HOT_KEY_MODIFIERS(0);
    for m in mods_part.split('-').filter(|m| !m.is_empty()) {
        mods |= match m {
            "ctrl" => MOD_CONTROL,
            "alt" => MOD_ALT,
            "shift" => MOD_SHIFT,
            "win" => MOD_WIN,
            _ => return None,
        };
    }
    if mods.0 == 0 {
        return None;
    }
    let vk = match key.as_str() {
        "space" => 0x20,
        "enter" => 0x0D,
        "tab" => 0x09,
        "backspace" => 0x08,
        "escape" => return None,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        k if k.len() >= 2 && k.starts_with('f') && k[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => 0x6F + k[1..].parse::<u32>().ok()?,
        k if k.chars().count() == 1 => {
            let c = k.chars().next()?;
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase() as u32
            } else {
                // a punctuation key: where it sits on the current keyboard layout
                let (scanned_mods, vk) = scanned_key(unsafe { VkKeyScanW(c as u16) }, mods)?;
                mods = scanned_mods;
                vk
            }
        }
        _ => return None,
    };
    Some((mods, vk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_registered_or_let_go() {
        use super::chord_changes;
        assert_eq!(chord_changes(&[0x41, 0x4E], &[]), (vec![], vec![0x41, 0x4E]));
        assert_eq!(chord_changes(&[0x41], &[0x41, 0x4E]), (vec![0x4E], vec![]));
        assert_eq!(chord_changes(&[0x41], &[0x41]), (vec![], vec![]));
        assert_eq!(chord_changes(&[], &[0x41]), (vec![0x41], vec![]));
    }

    #[test]
    fn parses_shortcuts() {
        assert_eq!(parse(DOUBLE_CTRL), None, "no key to register");
        assert_eq!(parse("alt-space"), Some((MOD_ALT, 0x20)));
        assert_eq!(parse("ctrl-shift-k"), Some((MOD_CONTROL | MOD_SHIFT, 0x4B)));
        assert_eq!(parse("win-alt-f5"), Some((MOD_WIN | MOD_ALT, 0x74)));
        assert_eq!(parse("ctrl-1"), Some((MOD_CONTROL, 0x31)));
        // no modifier, or not a key
        assert_eq!(parse("space"), None);
        assert_eq!(parse("ctrl-nothing"), None);
        assert_eq!(parse("ctrl-escape"), None);
        // a typed character alone is still no shortcut: it does not become Shift+2
        assert_eq!(parse("@"), None);
    }

    /// Ctrl+Shift+2 is recorded as the character Shift+2 types ("ctrl-@" on a US layout), so the
    /// scan of that character has to give Shift back, or Ctrl+2 alone would fire the hotkey.
    #[test]
    fn a_scanned_character_keeps_the_modifiers_that_type_it() {
        // Shift (1) over the 2 key (0x32), with Ctrl written in the shortcut
        assert_eq!(scanned_key(0x132, MOD_CONTROL), Some((MOD_CONTROL | MOD_SHIFT, 0x32)));
        // a character typed with no modifier adds none
        assert_eq!(scanned_key(0x0BD, MOD_CONTROL), Some((MOD_CONTROL, 0xBD)));
        // AltGr types as Ctrl+Alt (6): both stay, and one already written is not lost or doubled
        assert_eq!(scanned_key(0x645, MOD_ALT), Some((MOD_CONTROL | MOD_ALT, 0x45)));
        assert_eq!(scanned_key(0x645, MOD_CONTROL | MOD_ALT), Some((MOD_CONTROL | MOD_ALT, 0x45)));
        // no key types it, or it needs a key RegisterHotKey has no modifier for (hankaku, 8)
        assert_eq!(scanned_key(-1, MOD_CONTROL), None);
        assert_eq!(scanned_key(0x832, MOD_CONTROL), None);
    }

    /// Registers a shortcut nobody uses, then takes it back (no key is pressed).
    #[test]
    fn registers_and_drops() {
        assert_eq!(set(Some("ctrl-alt-shift-f23")), Ok(()));
        assert_eq!(set(None), Ok(()));
        assert_eq!(set(Some("space")), Err(HotkeyError::Invalid));
    }

    /// The second hotkey registers and unregisters on its own, without touching the first.
    #[test]
    fn registers_and_drops_the_second() {
        assert_eq!(set_second(Some("ctrl-alt-shift-f22")), Ok(()));
        assert_eq!(set_second(None), Ok(()));
        assert_eq!(set_second(Some("space")), Err(HotkeyError::Invalid));
    }
}
