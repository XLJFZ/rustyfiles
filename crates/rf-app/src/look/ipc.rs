//! rustyfiles ↔ DirectLook iletileri (tek örnek borusu üzerinden, satır başına bir ileti).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::ShowOpts;

/// DirectLook'un tek örnek adı (boru ve kilit).
pub const APP: &str = "directlook";

/// The single-instance name. `RUSTYFILES_LOOK_INSTANCE=<x>` gives a test copy its own
/// ("directlook-<x>"), so it never talks to the user's running DirectLook.
pub fn app_name() -> String {
    match std::env::var("RUSTYFILES_LOOK_INSTANCE") {
        Ok(x) if !x.is_empty() => format!("{APP}-{x}"),
        _ => APP.to_string(),
    }
}
/// `--parent <pid>`: the rustyfiles process that started DirectLook.
pub const PARENT_ARG: &str = "--parent";
const PREFIX: &str = "\u{1}dl:";
const TO_APP_PREFIX: &str = "\u{1}directlook:";
/// Between the two paths of [`Msg::Compare`].
const PAIR: char = '\u{1F}';

pub(crate) type PhotoSequenceRevision = (u64, u64);
pub(crate) type PhotoRevisionEvent = (u64, u64);

#[cfg(windows)]
pub(crate) mod photo_event {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS, GetLastError, HANDLE, SetLastError, WAIT_TIMEOUT};
    use windows::Win32::System::Threading::{CreateEventW, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForSingleObject};
    use windows::core::PCWSTR;

    fn name(session: u64, request: Option<u64>) -> Vec<u16> {
        let name = match request {
            Some(request) => format!("Local\\RustyFiles.Look.PhotoRevision.{session:x}.{request:x}"),
            None => format!("Local\\RustyFiles.Look.PhotoSession.{session:x}"),
        };
        name.encode_utf16().chain(Some(0)).collect()
    }

    pub(crate) fn create(session: u64, request: Option<u64>) -> Option<OwnedHandle> {
        let name = name(session, request);
        // SAFETY: The string is NUL-terminated and a successful call returns an owned handle.
        unsafe {
            SetLastError(ERROR_SUCCESS);
            let event = CreateEventW(None, true, false, PCWSTR(name.as_ptr())).ok()?;
            let new = GetLastError() != ERROR_ALREADY_EXISTS;
            let handle = OwnedHandle::from_raw_handle(event.0);
            new.then_some(handle)
        }
    }

    pub(crate) fn open(session: u64, request: Option<u64>) -> Option<OwnedHandle> {
        let name = name(session, request);
        // SAFETY: The string is NUL-terminated and a successful call returns an owned handle.
        unsafe {
            let event = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(name.as_ptr())).ok()?;
            Some(OwnedHandle::from_raw_handle(event.0))
        }
    }

    pub(crate) fn current(handle: &OwnedHandle) -> bool {
        // SAFETY: The handle remains live for the call. A zero timeout does not block the UI.
        unsafe { WaitForSingleObject(HANDLE(handle.as_raw_handle()), 0) == WAIT_TIMEOUT }
    }

    pub(crate) struct Revision(pub(crate) super::PhotoRevisionEvent, pub(crate) OwnedHandle);

    impl Drop for Revision {
        fn drop(&mut self) {
            // SAFETY: This side owns the event's signalling handle until the end of Drop.
            let _ = unsafe { SetEvent(HANDLE(self.1.as_raw_handle())) };
        }
    }

    #[cfg(test)]
    #[test]
    fn listener_sees_revision_invalidated_after_reply() {
        let session = u64::from(std::process::id());
        let id = (session, 0);
        let source = Revision(id, create(session, Some(0)).unwrap());
        let listener = open(session, Some(0)).unwrap();
        assert!(current(&listener));
        drop(source);
        assert!(!current(&listener));
    }
}

/// A decoded candidate still belongs to the order in which it was requested.
pub(crate) fn candidate_is_current(revision: PhotoSequenceRevision, current: Option<PhotoSequenceRevision>) -> bool {
    current == Some(revision)
}

/// A pending or failed candidate is a stepping cursor only while it still belongs to the same order.
pub(crate) fn photo_cursor<'a>(
    shown: &'a Path,
    cursor: Option<&'a (PathBuf, PhotoSequenceRevision)>,
    revision: PhotoSequenceRevision,
) -> &'a Path {
    cursor.filter(|(_, at)| *at == revision).map_or(shown, |(path, _)| path.as_path())
}

/// DirectLook'a giden ileti.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg {
    /// Göster (komut satırı `--look`).
    Show(PathBuf, ShowOpts),
    /// Açıksa kapat, değilse göster (rustyfiles'ta Boşluk).
    Toggle(PathBuf),
    /// Seçim değişti: açıksa bu dosyaya geç, değilse bir şey yapma.
    Follow(PathBuf),
    /// Two files side by side (Space on two selected files): left, right.
    Compare(PathBuf, PathBuf),
    /// Start a photo comparison whose candidate order is owned by the file list.
    ComparePhotos(PathBuf, PathBuf, u64),
    /// Answer to a candidate request (comparison session, request, nearest path and list revision).
    PhotoCandidate(u64, u64, Option<(PathBuf, PhotoSequenceRevision, PhotoRevisionEvent)>),
    Close,
    /// Ayar dosyası değişti.
    Reload,
    Quit,
    /// Yalnız çalışsın (arka planda başlatma).
    Wake,
    /// The icon in the notification area is to be looked at again (rustyfiles' own came or went; see `app::sync_tray`).
    TrayAgain,
    /// The rustyfiles that started DirectLook has ended (see `app::watch_parent`).
    ParentGone,
    /// The shown file was deleted with Delete in DirectLook (`ToApp::Delete`): show this one, the next file of the list, with the
    /// keyboard (the list's window may have taken it for its question); `None`, no file is left, closes the preview.
    AfterDelete(Option<PathBuf>),
    /// A key pressed in the list, one of those the preview said it knows (`ToApp::Keys`): it does here what it does in the preview.
    Key(String),
}

impl Msg {
    /// Messages that may open or raise a preview window in the DirectLook process and need Windows
    /// foreground permission when "Focus the window when it opens" is on (issue 4445).
    pub fn grants_foreground(&self) -> bool {
        matches!(self, Msg::Show(..) | Msg::Toggle(..) | Msg::Compare(..) | Msg::ComparePhotos(..))
    }

    /// Messages that say what the preview shows now: the newest of them makes the ones before it void.
    fn says_what_shows(&self) -> bool {
        matches!(self, Msg::Show(..) | Msg::Toggle(..) | Msg::Follow(_) | Msg::Compare(..) | Msg::ComparePhotos(..) | Msg::Close | Msg::AfterDelete(_))
    }

    pub fn encode(&self) -> String {
        let opts = |o: &ShowOpts| [(o.topmost, "top"), (o.pin, "pin")].iter().filter(|(on, _)| *on).map(|(_, n)| *n).collect::<Vec<_>>().join(",");
        match self {
            Msg::Show(p, o) => format!("{PREFIX}show|{}|{}", opts(o), p.display()),
            Msg::Toggle(p) => format!("{PREFIX}toggle|{}", p.display()),
            Msg::Follow(p) => format!("{PREFIX}follow|{}", p.display()),
            // (U+001F, which no Windows path holds, parts the two)
            Msg::Compare(a, b) => format!("{PREFIX}compare|{}{PAIR}{}", a.display(), b.display()),
            Msg::ComparePhotos(a, b, session) => format!("{PREFIX}compare-photos|{}", serde_json::json!([a.to_string_lossy(), b.to_string_lossy(), session])),
            Msg::PhotoCandidate(session, request, candidate) => {
                let candidate = candidate.as_ref().map(|(path, revision, event)| (path.to_string_lossy(), revision, event));
                format!("{PREFIX}photo-candidate|{}", serde_json::json!([session, request, candidate]))
            }
            Msg::Close => format!("{PREFIX}close"),
            Msg::Reload => format!("{PREFIX}reload"),
            Msg::Quit => format!("{PREFIX}quit"),
            Msg::Wake => String::new(),
            Msg::TrayAgain => format!("{PREFIX}tray"),
            Msg::ParentGone => format!("{PREFIX}parent-gone"),
            Msg::AfterDelete(p) => format!("{PREFIX}after-delete|{}", p.as_ref().map(|p| p.display().to_string()).unwrap_or_default()),
            Msg::Key(k) => format!("{PREFIX}key|{k}"),
        }
    }

    pub fn decode(s: &str) -> Option<Msg> {
        if s.trim().is_empty() {
            return Some(Msg::Wake);
        }
        let rest = s.strip_prefix(PREFIX)?;
        let (verb, arg) = rest.split_once('|').unwrap_or((rest, ""));
        Some(match verb {
            "show" => {
                let (opts, path) = arg.split_once('|')?;
                let mut o = ShowOpts::default();
                for w in opts.split(',') {
                    match w {
                        "top" => o.topmost = true,
                        "pin" => o.pin = true,
                        _ => {}
                    }
                }
                Msg::Show(PathBuf::from(path), o)
            }
            "toggle" => Msg::Toggle(PathBuf::from(arg)),
            "follow" => Msg::Follow(PathBuf::from(arg)),
            "compare" => {
                let (a, b) = arg.split_once(PAIR)?;
                Msg::Compare(PathBuf::from(a), PathBuf::from(b))
            }
            "compare-photos" => {
                let (a, b, session) = serde_json::from_str(arg).ok()?;
                Msg::ComparePhotos(a, b, session)
            }
            "photo-candidate" => {
                let (session, request, path) = serde_json::from_str(arg).ok()?;
                Msg::PhotoCandidate(session, request, path)
            }
            "close" => Msg::Close,
            "reload" => Msg::Reload,
            "quit" => Msg::Quit,
            "tray" => Msg::TrayAgain,
            "parent-gone" => Msg::ParentGone,
            "after-delete" => Msg::AfterDelete((!arg.is_empty()).then(|| PathBuf::from(arg))),
            "key" if !arg.is_empty() => Msg::Key(arg.to_string()),
            _ => return None,
        })
    }
}

/// DirectLook'tan rustyfiles'a giden ileti.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToApp {
    /// Önizleme penceresi kapandı (rustyfiles "açık" bilgisini bırakır).
    LookClosed,
    /// Ayarlar → DirectLook sayfasını aç.
    OpenSettings,
    /// An arrow key in DirectLook: the list's selection moves to the next (true) or the previous item, and DirectLook shows that.
    Step(bool),
    /// Find a photo beside the candidate without changing the file list's selection.
    PhotoStep(u64, u64, PathBuf, Option<(PathBuf, PhotoSequenceRevision)>, bool),
    /// The comparison that was using the list is gone.
    PhotoEnd(u64),
    /// The preview was pressed with the pointer: letting go of the Space that opened it does not close it (issue 404).
    Used,
    /// Delete in DirectLook (Shift+Delete: `true`, for good): the shown file is deleted from the list it was opened from, the way
    /// Delete deletes it there (the same question, the Recycle Bin), and DirectLook goes on to the next file (`Msg::AfterDelete`).
    Delete(PathBuf, bool),
    /// The keys the preview on the screen knows, for the list that has the keyboard to pass on (`Msg::Key`). None: they are the list's.
    Keys(Vec<String>),
}

impl ToApp {
    pub fn encode(&self) -> String {
        match self {
            ToApp::LookClosed => format!("{TO_APP_PREFIX}closed"),
            ToApp::OpenSettings => format!("{TO_APP_PREFIX}settings"),
            ToApp::Step(true) => format!("{TO_APP_PREFIX}next"),
            ToApp::Step(false) => format!("{TO_APP_PREFIX}prev"),
            ToApp::PhotoStep(session, request, shown, cursor, forward) => {
                let cursor = cursor.as_ref().map(|(path, revision)| (path.to_string_lossy(), revision));
                format!("{TO_APP_PREFIX}photo-step|{}", serde_json::json!([session, request, shown.to_string_lossy(), cursor, forward]))
            }
            ToApp::PhotoEnd(session) => format!("{TO_APP_PREFIX}photo-end|{session}"),
            ToApp::Used => format!("{TO_APP_PREFIX}used"),
            ToApp::Delete(p, false) => format!("{TO_APP_PREFIX}delete|{}", p.display()),
            ToApp::Delete(p, true) => format!("{TO_APP_PREFIX}delete-permanently|{}", p.display()),
            ToApp::Keys(k) if k.is_empty() => format!("{TO_APP_PREFIX}keys"),
            ToApp::Keys(k) => format!("{TO_APP_PREFIX}keys|{}", k.join(",")),
        }
    }

    pub fn decode(s: &str) -> Option<ToApp> {
        let rest = s.strip_prefix(TO_APP_PREFIX)?;
        if let Some((verb, path)) = rest.split_once('|') {
            // (a message without a path deletes nothing)
            return match verb {
                _ if path.is_empty() => None,
                "photo-step" => {
                    let (session, request, shown, cursor, forward) = serde_json::from_str(path).ok()?;
                    Some(ToApp::PhotoStep(session, request, shown, cursor, forward))
                }
                "photo-end" => Some(ToApp::PhotoEnd(path.parse().ok()?)),
                "delete" => Some(ToApp::Delete(PathBuf::from(path), false)),
                "delete-permanently" => Some(ToApp::Delete(PathBuf::from(path), true)),
                "keys" => Some(ToApp::Keys(path.split(',').map(str::to_string).collect())),
                _ => None,
            };
        }
        match rest {
            "closed" => Some(ToApp::LookClosed),
            "settings" => Some(ToApp::OpenSettings),
            "keys" => Some(ToApp::Keys(Vec::new())),
            "next" => Some(ToApp::Step(true)),
            "prev" => Some(ToApp::Step(false)),
            "used" => Some(ToApp::Used),
            _ => None,
        }
    }
}

/// The program DirectLook runs in: rustyfiles itself, with `--directlook` first (`app::DISPATCH_ARG`). Started directly, not through
/// rf-launcher's directlook.exe stub, so a preview waits for no extra process. (On Linux the program is plain "rustyfiles", issue 2.)
pub fn exe() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?;
    let p = me.with_file_name(format!("rustyfiles{}", std::env::consts::EXE_SUFFIX));
    Some(if p.exists() { p } else { me })
}

/// What the "Start with Windows" entry of DirectLook starts: rf-launcher's directlook.exe stub next to the program when it is
/// there (Task Manager's startup list then says "DirectLook", not a second "rustyfiles", and older entries already point at it),
/// else the program itself with `--directlook` (Linux, a build without the stub).
pub fn start_with_windows_command() -> Option<(PathBuf, Vec<&'static str>)> {
    let me = std::env::current_exe().ok()?;
    let stub = me.with_file_name(format!("directlook{}", std::env::consts::EXE_SUFFIX));
    if cfg!(windows) && stub.exists() {
        return Some((stub, vec!["--background"]));
    }
    Some((exe()?, vec![super::app::DISPATCH_ARG, "--background"]))
}

/// How long after it was asked to start DirectLook may still not listen (a few hundredths of a second, longer on a busy PC).
const START_TIME: Duration = Duration::from_secs(10);
/// When DirectLook was last asked for by a message that starts it.
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
/// The number of the newest message that says what the preview shows.
static NEWEST: AtomicU64 = AtomicU64::new(0);

/// Tries `send` until it arrives, for as long as DirectLook is `starting` and no message newer than `turn` came. WHY: the next row,
/// or the key that closes the preview, pressed while DirectLook was still starting found nobody and was dropped, and the preview
/// then opened, and stayed, on the row before.
fn send_once_it_listens(turn: u64, newest: &AtomicU64, starting: impl Fn() -> bool, mut send: impl FnMut() -> bool) -> bool {
    while starting() && newest.load(Ordering::Relaxed) == turn {
        std::thread::sleep(Duration::from_millis(25));
        if newest.load(Ordering::Relaxed) == turn && send() {
            return true;
        }
    }
    false
}

/// İletiyi DirectLook'a gönderir; çalışmıyorsa (ve `start` ise) onu bu iletiyle başlatır.
/// Hiç beklemez: arka planda yapılır.
pub fn send(msg: Msg, start: bool) {
    if msg.grants_foreground() {
        // Grant foreground permission synchronously while rustyfiles still holds the foreground
        // lock so DirectLook can activate its window after a previous auto-close (issue 4445).
        rf_win::look::win::allow_any_foreground();
    }
    let turn = msg.says_what_shows().then(|| NEWEST.fetch_add(1, Ordering::Relaxed) + 1);
    if start {
        *ASKED.lock().unwrap() = Some(Instant::now());
    }
    std::thread::spawn(move || {
        let text = msg.encode();
        if rf_win::single_instance::send_to(&app_name(), &text) {
            return;
        }
        if !start {
            if let Some(turn) = turn {
                let starting = || ASKED.lock().unwrap().is_some_and(|at| at.elapsed() < START_TIME);
                send_once_it_listens(turn, &NEWEST, starting, || rf_win::single_instance::send_to(&app_name(), &text));
            }
            return;
        }
        let Some(exe) = exe() else {
            log::warn!("DirectLook: the program could not be found");
            return;
        };
        let mut cmd = std::process::Command::new(exe);
        cmd.arg(super::app::DISPATCH_ARG);
        if text.is_empty() {
            cmd.arg("--background");
        } else {
            cmd.args(["--msg", &text]);
        }
        // (DirectLook leaves with this process when nothing else needs it, a crash included: see `app::watch_parent`)
        cmd.args([PARENT_ARG, &std::process::id().to_string()]);
        match cmd.spawn() {
            // On Linux a child that ends stays a zombie until its parent waits for it, so a DirectLook that left (Quit from
            // Settings, a crash) stayed in the process list for as long as rustyfiles ran. This thread exists only for the start,
            // so it is the one that waits. (Windows keeps no such entry: dropping the handle is enough there.)
            #[cfg(unix)]
            Ok(mut child) => {
                let _ = child.wait();
            }
            #[cfg(not(unix))]
            Ok(_) => {}
            Err(e) => log::warn!("directlook başlatılamadı: {e}"),
        }
    });
}

/// Sends one key to the preview (`Msg::Key`). All keys go through one thread: [`send`] starts a thread for each message, and two keys
/// pressed quickly could arrive the other way round. DirectLook is not started for a key.
pub fn send_key(key: &str) {
    static KEYS: std::sync::OnceLock<std::sync::mpsc::Sender<String>> = std::sync::OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            for key in rx {
                let _ = rf_win::single_instance::send_to(&app_name(), &Msg::Key(key).encode());
            }
        });
        tx
    });
    let _ = keys.send(key.to_string());
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{AtomicU64, Msg, ToApp, send_once_it_listens};
    use crate::look::ShowOpts;

    #[test]
    fn messages_round_trip() {
        let p = PathBuf::from(r"C:\a b\ş|x.mp4");
        for m in [
            Msg::Show(p.clone(), ShowOpts { topmost: true, pin: false }),
            Msg::Toggle(p.clone()),
            Msg::Follow(p.clone()),
            Msg::Compare(p.clone(), PathBuf::from(r"D:\yedek\ş|x.mp4")),
            Msg::Close,
            Msg::Reload,
            Msg::Quit,
            Msg::Wake,
            Msg::TrayAgain,
            Msg::ParentGone,
            Msg::AfterDelete(Some(p.clone())),
            Msg::AfterDelete(None),
        ] {
            assert_eq!(Msg::decode(&m.encode()), Some(m.clone()), "{m:?}");
        }
        assert_eq!(Msg::decode(r"C:\klasör"), None);
        // a pair without its second path is no message
        assert_eq!(Msg::decode("\u{1}dl:compare|C:\\a.txt"), None);
        assert_eq!(Msg::decode(""), Some(Msg::Wake));
    }

    #[test]
    fn photo_steps_round_trip_with_their_session_and_request() {
        let path = PathBuf::from("img/看线井|edit\n1.png");
        let replies = [
            Msg::ComparePhotos(path.clone(), "img/ref.nef".into(), 8),
            Msg::PhotoCandidate(8, 13, Some((path.clone(), (4, 57), (8, 13)))),
            Msg::PhotoCandidate(8, 14, None),
        ];
        for reply in replies {
            let encoded = reply.encode();
            assert!(!encoded.contains('\n'));
            assert_eq!(Msg::decode(&encoded), Some(reply));
        }
        for request in [ToApp::PhotoStep(8, 13, path.clone(), Some((path, (4, 57))), true), ToApp::PhotoEnd(8)] {
            let encoded = request.encode();
            assert!(!encoded.contains('\n'));
            assert_eq!(ToApp::decode(&encoded), Some(request));
        }
    }

    #[test]
    fn opening_a_photo_pair_supersedes_pending_preview_messages() {
        let pair = Msg::ComparePhotos("left.jpg".into(), "right.jpg".into(), 8);
        assert!(pair.says_what_shows());
        assert!(pair.grants_foreground());
        assert!(!Msg::PhotoCandidate(8, 13, None).says_what_shows());
    }

    #[test]
    fn a_new_order_restarts_at_the_photo_still_on_screen() {
        let shown = PathBuf::from("shown.nef");
        let pending = (PathBuf::from("pending.tif"), (4, 57));
        assert_eq!(super::photo_cursor(&shown, Some(&pending), (4, 57)), pending.0.as_path());
        assert_eq!(super::photo_cursor(&shown, Some(&pending), (4, 58)), shown.as_path());
        assert_eq!(super::photo_cursor(&shown, Some(&pending), (5, 57)), shown.as_path());
    }

    #[test]
    fn a_message_waits_for_a_directlook_that_starts() {
        let newest = AtomicU64::new(5);
        let mut tries = 0;
        let mut third = || {
            tries += 1;
            tries == 3
        };
        assert!(send_once_it_listens(5, &newest, || true, &mut third));
        assert_eq!(tries, 3);
        // one that a newer message made void is not sent, nor one to a DirectLook nobody started
        assert!(!send_once_it_listens(4, &newest, || true, || panic!("void")));
        assert!(!send_once_it_listens(5, &newest, || false, || panic!("not starting")));
        // (void while it waited)
        assert!(!send_once_it_listens(5, &newest, || true, || {
            newest.store(6, super::Ordering::Relaxed);
            false
        }));
    }

    #[test]
    fn messages_to_rustyfiles() {
        let p = PathBuf::from(r"C:\a b\ş|x.jpg");
        for m in [ToApp::LookClosed, ToApp::OpenSettings, ToApp::Step(true), ToApp::Step(false), ToApp::Used, ToApp::Delete(p.clone(), false), ToApp::Delete(p, true)] {
            assert_eq!(ToApp::decode(&m.encode()), Some(m.clone()));
        }
        assert_eq!(ToApp::decode(r"C:\Windows"), None);
        assert_eq!(ToApp::decode("\u{1}directlook:delete|"), None, "no path, nothing to delete");
    }

    #[test]
    fn the_previews_keys_go_to_the_list_and_come_back_one_by_one() {
        for m in [ToApp::Keys(vec![]), ToApp::Keys(vec!["k".into()]), ToApp::Keys(vec!["k".into(), "pagedown".into()])] {
            assert_eq!(ToApp::decode(&m.encode()), Some(m.clone()));
        }
        let key = Msg::Key("pagedown".into());
        assert_eq!(Msg::decode(&key.encode()), Some(key.clone()));
        assert!(!key.grants_foreground(), "the keyboard stays in the list");
        assert_eq!(Msg::decode("\u{1}dl:key|"), None, "no key, nothing to do");
    }

    #[test]
    fn only_open_messages_grant_foreground() {
        let p = PathBuf::from(r"C:\a.jpg");
        assert!(Msg::Show(p.clone(), ShowOpts::default()).grants_foreground());
        assert!(Msg::Toggle(p.clone()).grants_foreground());
        assert!(Msg::Compare(p.clone(), p.clone()).grants_foreground());
        for m in [Msg::Follow(p), Msg::Close, Msg::Reload, Msg::Quit, Msg::Wake, Msg::TrayAgain, Msg::ParentGone] {
            assert!(!m.grants_foreground(), "{m:?} must not grant foreground");
        }
    }
}
