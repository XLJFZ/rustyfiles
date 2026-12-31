//! The second way for a media key: to the player's window, when Windows cannot say who is playing (issue 7773).
//!
//! WHY. The first way (`appcmd.rs`) asks Windows' media sessions. On a stock Windows 10 with no Explorer that question ends with "Class
//! not registered" for every player: the "Now Playing Session Manager" service of Windows 11 is not there. The sound itself is known
//! without it: every program that plays has an audio session on the output device, with its process. The key goes to that program's
//! window as the same `WM_APPCOMMAND` it gets when it is in front.
//!
//! THE ECHO. A window that does not handle `WM_APPCOMMAND` hands it to `DefWindowProc`, which calls the shell hook, which is us: the key
//! would go round for ever. So the one command that comes back after an unhandled one is dropped ([`Echo`]).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::core::BOOL;

use super::appcmd::MediaAction;

/// How long the shell hook may take to bring an unhandled command back.
const ECHO_WITHIN: Duration = Duration::from_secs(1);
/// How long a player may take to answer; a hung one must not hold the keys.
const ANSWER_MS: u32 = 500;

/// The `APPCOMMAND_*` value of an action.
fn code_of(action: MediaAction) -> u16 {
    match action {
        MediaAction::Next => 11,
        MediaAction::Previous => 12,
        MediaAction::Stop => 13,
        MediaAction::PlayPause => 14,
    }
}

/// `WM_APPCOMMAND`'s `lParam` for a command from the keyboard (`FAPPCOMMAND_KEY` is 0).
fn lparam_of(code: u16) -> isize {
    (code as isize) << 16
}

/// The command that is expected back from the shell hook.
#[derive(Default)]
struct Echo(Option<(Instant, u16)>);

impl Echo {
    const fn none() -> Echo {
        Echo(None)
    }

    /// `code` was sent and nobody handled it.
    fn expect(&mut self, code: u16, now: Instant) {
        self.0 = Some((now, code));
    }

    /// Whether `code` is that one coming back. Only the first is: the next press of the same key counts again.
    fn is(&mut self, code: u16, now: Instant) -> bool {
        self.0.take().is_some_and(|(at, sent)| sent == code && now.saturating_duration_since(at) < ECHO_WITHIN)
    }
}

/// One program with an audio session on the output device.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sound {
    program: PathBuf,
    /// Sound is going out right now; a paused player keeps its session.
    active: bool,
}

/// The programs a key may go to, the best first: those that play now, then the one the last key went to (it was paused by that key, so
/// it is silent now), then the other silent ones. rustyfiles' own sounds are no player to skip a track in.
fn order(sounds: &[Sound], last: Option<&Path>, own: Option<&Path>) -> Vec<PathBuf> {
    let same = |a: &Path, b: &Path| a.as_os_str().eq_ignore_ascii_case(b.as_os_str());
    let playing = sounds.iter().filter(|s| s.active);
    let again = sounds.iter().filter(|s| last.is_some_and(|l| same(l, &s.program)));
    let mut out: Vec<PathBuf> = Vec::new();
    for s in playing.chain(again).chain(sounds.iter()) {
        if !own.is_some_and(|o| same(o, &s.program)) && !out.iter().any(|p| same(p, &s.program)) {
            out.push(s.program.clone());
        }
    }
    out
}

/// The programs with an audio session on the default output device, Windows' own sounds left out. Blocks (Core Audio).
fn sounds() -> windows::core::Result<Vec<Sound>> {
    use windows::Win32::Foundation::S_OK;
    use windows::Win32::Media::Audio::{
        AudioSessionStateActive, AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
    };
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    use windows::core::Interface;
    crate::sysstatus::init_mta();
    let mut out = Vec::new();
    // SAFETY: plain COM calls on interfaces owned here
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let manager: IAudioSessionManager2 = devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let all = manager.GetSessionEnumerator()?;
        for i in 0..all.GetCount()? {
            let Ok(s) = all.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>()) else { continue };
            let state = s.GetState().unwrap_or(AudioSessionStateExpired);
            if state == AudioSessionStateExpired || s.IsSystemSoundsSession() == S_OK {
                continue;
            }
            let Some(program) = s.GetProcessId().ok().filter(|p| *p != 0).and_then(crate::tasklist::process_exe_path) else { continue };
            out.push(Sound { program, active: state == AudioSessionStateActive });
        }
    }
    Ok(out)
}

/// The window of `program` a key goes to: its first window on the taskbar (a browser's sound comes from a helper process with the same
/// program file and no window, so windows are found by the file and not by the process), else the one it keeps hidden in the tray.
fn window_of(program: &Path) -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
    };
    struct Search<'a> {
        program: &'a Path,
        found: Option<HWND>,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the `Search` below, alive for the whole enumeration
        unsafe {
            let search = &mut *(l.0 as *mut Search<'_>);
            let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            let tool = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            if !IsWindowVisible(h).as_bool() || owned || tool || GetWindowTextLengthW(h) == 0 {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if crate::tasklist::process_exe_path(pid).is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(search.program.as_os_str())) {
                search.found = Some(h);
                return BOOL(0);
            }
            BOOL(1)
        }
    }
    let mut search = Search { program, found: None };
    // SAFETY: the callback gets the pointer of a value that outlives the call
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut Search<'_> as isize));
    }
    search.found.or_else(|| crate::tasklist::hidden_main_window_of(program).map(|h| HWND(h as *mut _)))
}

/// Sends the command to `window`; whether it handled it (`WM_APPCOMMAND` is answered with TRUE then).
fn send(window: HWND, code: u16) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_APPCOMMAND};
    let mut answer = 0usize;
    // SAFETY: `answer` outlives the call
    let sent = unsafe { SendMessageTimeoutW(window, WM_APPCOMMAND, WPARAM(window.0 as usize), LPARAM(lparam_of(code)), SMTO_ABORTIFHUNG, ANSWER_MS, Some(&mut answer)) };
    sent.0 != 0 && answer != 0
}

static ECHO: Mutex<Echo> = Mutex::new(Echo::none());
/// The program the last key went to.
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The key goes to the window of the program that plays. Blocks: from the shell hook's worker only.
pub(super) fn send_to_player(action: MediaAction) {
    let code = code_of(action);
    let mut echo = ECHO.lock().unwrap_or_else(|e| e.into_inner());
    if echo.is(code, Instant::now()) {
        return;
    }
    let sounds = match sounds() {
        Ok(s) => s,
        Err(e) => return log::warn!("media key: the programs that play cannot be listed: {e}"),
    };
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let own = std::env::current_exe().ok();
    // (only the first with a window: a key that went on to the next program after an unhandled one could start a second player)
    let Some((program, window)) = order(&sounds, last.as_deref(), own.as_deref()).into_iter().find_map(|p| window_of(&p).map(|w| (p, w))) else {
        return log::warn!("media key: no program with a window plays, {} have a sound session", sounds.len());
    };
    if !send(window, code) {
        echo.expect(code, Instant::now());
    }
    *last = Some(program);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(program: &str, active: bool) -> Sound {
        Sound { program: program.into(), active }
    }

    #[test]
    fn the_key_goes_to_the_program_that_plays() {
        let all = [sound(r"C:\a\game.exe", false), sound(r"C:\a\spotify.exe", true), sound(r"C:\a\chrome.exe", false)];
        assert_eq!(order(&all, None, None)[0], Path::new(r"C:\a\spotify.exe"));
        // also when the last key went to another one
        assert_eq!(order(&all, Some(Path::new(r"C:\a\chrome.exe")), None)[0], Path::new(r"C:\a\spotify.exe"));
    }

    /// Play/pause pressed twice: the first press makes the player silent, and the second has to find it again.
    #[test]
    fn a_player_paused_by_the_key_gets_the_next_one() {
        let all = [sound(r"C:\a\game.exe", false), sound(r"C:\A\Spotify.exe", false)];
        assert_eq!(order(&all, Some(Path::new(r"C:\a\spotify.exe")), None), [Path::new(r"C:\A\Spotify.exe"), Path::new(r"C:\a\game.exe")]);
        assert_eq!(order(&all, None, None)[0], Path::new(r"C:\a\game.exe"));
    }

    #[test]
    fn rustyfiles_itself_is_no_player_and_a_program_is_there_once() {
        let own = Path::new(r"C:\rf\rustyfiles.exe");
        let all = [sound(r"C:\RF\rustyfiles.exe", true), sound(r"C:\a\chrome.exe", true), sound(r"C:\a\chrome.exe", false)];
        assert_eq!(order(&all, None, Some(own)), [Path::new(r"C:\a\chrome.exe")]);
        assert!(order(&[], Some(own), Some(own)).is_empty());
    }

    /// A window that does not handle the command gives it back through the shell hook: dropped once, or it went round for ever.
    #[test]
    fn an_unhandled_command_is_dropped_once_when_it_comes_back() {
        let now = Instant::now();
        let mut echo = Echo::none();
        assert!(!echo.is(14, now), "nothing was sent");
        echo.expect(14, now);
        assert!(echo.is(14, now + Duration::from_millis(5)));
        assert!(!echo.is(14, now + Duration::from_millis(6)), "the user's next press counts");
        echo.expect(14, now);
        assert!(!echo.is(11, now), "another key is no echo");
        echo.expect(14, now);
        assert!(!echo.is(14, now + ECHO_WITHIN), "too late to be one");
    }

    #[test]
    fn the_command_reads_back_as_the_same_key() {
        for action in [MediaAction::Next, MediaAction::Previous, MediaAction::Stop, MediaAction::PlayPause] {
            let code = code_of(action);
            assert_eq!(super::super::appcmd::command_of_lparam(lparam_of(code)), code);
            assert_eq!(super::super::appcmd::decide(super::super::appcmd::AppCommand::from_code(code), super::super::appcmd::Shell::Nobody), super::super::appcmd::Do::Media(action));
        }
    }

    /// Reads only: the list is made on any PC, one without a sound device included, and sends nothing.
    #[test]
    fn the_programs_with_a_sound_session_are_listed() {
        match sounds() {
            Ok(all) => assert!(all.iter().all(|s| s.program.is_absolute())),
            Err(e) => eprintln!("no output device here: {e}"),
        }
    }
}
