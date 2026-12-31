//! The process that reads and plays the sounds of the grid's tiles (`sound_tiles`): `rustyfiles.exe --sound-helper`.
//!
//! WHY A PROCESS. The release profile aborts on a panic, and tiles open files while a folder is merely browsed: a damaged sound may
//! end this process, never the file manager (as with the video thumbnails, `video_thumb`). The playing is in it too: it decodes the
//! same files.
//!
//! PROTOCOL (the child's stdin and stdout, which no other process can reach): messages of a kind u8, a length u32 (little endian) and
//! that many bytes. Asked: `WAVE` path; `PLAY` volume f32, path; `SEEK` place f32 (0 the start, 1 the end); `STOP`. Told: `WAVE`
//! seconds f32 and the peaks, or nothing for a file without one; `PLACE` f32 and the sound's seconds f32 while one plays. Anything
//! that does not fit is an error on the reading side.
//!
//! LIFETIME. Waveforms are read by `READERS` helpers and one more plays, each started when it is first needed. A helper ends when its
//! stdin closes (this process gone) and after `IDLE_EXIT` with nothing asked and nothing playing; the next request starts a new one.

use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rf_player::{AudioSink, Player};

use crate::sound_waves::{Kept, PEAKS};

pub const ARG: &str = "--sound-helper";
/// Files read at the same time.
pub const READERS: usize = 2;

const WAVE: u8 = 1;
const PLAY: u8 = 2;
const SEEK: u8 = 3;
const STOP: u8 = 4;
const PLACE: u8 = 5;
/// More than the longest path takes.
const LONGEST: usize = 128 * 1024;
/// A file that takes longer (a slow share, a decoder that hangs) is given up, and its helper ended.
const LIMIT: Duration = Duration::from_secs(8);
const IDLE_EXIT: Duration = Duration::from_secs(2 * 60);
/// How often the place of a playing sound is told.
const TOLD_EVERY: Duration = Duration::from_millis(33);

fn write_message(w: &mut impl Write, kind: u8, body: &[u8]) -> io::Result<()> {
    let mut out = Vec::with_capacity(5 + body.len());
    out.push(kind);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    w.write_all(&out)?;
    w.flush()
}

fn read_message(r: &mut impl Read) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0u8; 5];
    r.read_exact(&mut head)?;
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len > LONGEST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message length"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok((head[0], body))
}

fn number(body: &[u8]) -> Option<f32> {
    let bytes: [u8; 4] = body.get(..4)?.try_into().ok()?;
    Some(f32::from_le_bytes(bytes)).filter(|v| v.is_finite())
}

fn wave_body(wave: Option<&Kept>) -> Vec<u8> {
    let Some(w) = wave else { return Vec::new() };
    let mut body = w.seconds.to_le_bytes().to_vec();
    body.extend_from_slice(&w.peaks);
    body
}

fn wave_of(body: &[u8]) -> Option<Kept> {
    let seconds = number(body)?;
    let peaks = &body[4..];
    (peaks.len() == PEAKS).then(|| Kept { seconds, peaks: peaks.into() })
}

// ---------- the helper's own side ----------

pub fn is_arg(first: Option<&str>) -> bool {
    first == Some(ARG)
}

/// Runs the helper; the exit code of the process.
pub fn run() -> i32 {
    let (tx, rx) = channel();
    let reader = std::thread::Builder::new().name("rf-sound-helper-in".into()).spawn(move || {
        let mut stdin = BufReader::new(io::stdin());
        while let Ok(message) = read_message(&mut stdin) {
            if tx.send(message).is_err() {
                return;
            }
        }
        // the parent is gone: end now, also while a file is being decoded
        std::process::exit(0);
    });
    if reader.is_err() {
        return 1;
    }
    let mut out = io::stdout().lock();
    let mut player: Option<Player> = None;
    loop {
        let told = match rx.recv_timeout(if player.is_some() { TOLD_EVERY } else { IDLE_EXIT }) {
            Ok((WAVE, body)) => {
                let wave = asked_path(&body).and_then(|path| rf_player::wave(&path, PEAKS)).map(|w| Kept::of(&w));
                write_message(&mut out, WAVE, &wave_body(wave.as_ref()))
            }
            Ok((PLAY, body)) => {
                drop(player.take());
                player = number(&body).zip(asked_path(body.get(4..).unwrap_or_default())).and_then(|(volume, path)| open_player(&path, volume));
                Ok(())
            }
            Ok((SEEK, body)) => {
                if let (Some(p), Some(place)) = (player.as_mut(), number(&body)) {
                    p.seek(f64::from(place) * p.state().duration);
                    p.play();
                }
                Ok(())
            }
            Ok((STOP, _)) => {
                player = None;
                Ok(())
            }
            Ok(_) => return 1,
            Err(RecvTimeoutError::Timeout) if player.is_some() => player.as_ref().map_or(Ok(()), |p| tell_place(&mut out, p)),
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => return 0,
        };
        if told.is_err() {
            return 1;
        }
    }
}

fn tell_place(out: &mut impl Write, player: &Player) -> io::Result<()> {
    let state = player.state();
    if state.duration <= 0.0 {
        return Ok(());
    }
    let mut body = ((state.position / state.duration).clamp(0.0, 1.0) as f32).to_le_bytes().to_vec();
    body.extend_from_slice(&(state.duration as f32).to_le_bytes());
    write_message(out, PLACE, &body)
}

/// The helper opens only a file (not a device or a pipe) given by its full path, of a type the player reads.
fn asked_path(body: &[u8]) -> Option<PathBuf> {
    let text = std::str::from_utf8(body).ok()?;
    let path = PathBuf::from(text);
    let fits = path.is_absolute()
        && rf_player::can_open(&path)
        && !text.starts_with(r"\\.\")
        && !text.starts_with(r"\\?\GLOBALROOT")
        && std::fs::metadata(&path).is_ok_and(|m| m.is_file());
    fits.then_some(path)
}

fn open_player(path: &Path, volume: f32) -> Option<Player> {
    let media = rf_player::open(path).ok()?;
    let mut player = Player::new(media, output()?);
    player.set_volume(volume);
    player.play();
    Some(player)
}

fn output() -> Option<Box<dyn AudioSink>> {
    if std::env::var_os("RUSTYFILES_MUTE").is_some() {
        return Some(Box::new(rf_player::NullSink::new(48000, 2)));
    }
    rf_player::wasapi_sink().ok()
}

// ---------- the file manager's side ----------

/// What became of a file whose waveform was asked for.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Wave(Kept),
    /// It has none, or it ended the helper: it is not tried again.
    Nothing,
    /// The helper could not be asked, or took too long: that says nothing about the file.
    NotRead,
}

struct Helper {
    child: Child,
    stdin: std::process::ChildStdin,
    told: Receiver<(u8, Vec<u8>)>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start() -> io::Result<Helper> {
    let mut command = Command::new(std::env::current_exe()?);
    command.arg(ARG).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("no pipes"));
    };
    let (tx, told) = channel();
    let helper = Helper { child, stdin, told };
    std::thread::Builder::new().name("rf-sound-helper-out".into()).spawn(move || {
        let mut stdout = BufReader::new(stdout);
        while let Ok(message) = read_message(&mut stdout) {
            if tx.send(message).is_err() {
                return;
            }
        }
    })?;
    Ok(helper)
}

/// Helpers at rest, for the next file.
static AT_REST: Mutex<Vec<Helper>> = Mutex::new(Vec::new());

/// Reads a sound's waveform in a helper. Blocking.
pub fn wave(path: &Path) -> Answer {
    let Some(asked) = path.to_str() else { return Answer::Nothing };
    let at_rest = AT_REST.lock().unwrap_or_else(|e| e.into_inner()).pop();
    // (one at rest may have ended by itself since it was last used)
    let ready = at_rest.and_then(|mut h| matches!(h.child.try_wait(), Ok(None)).then_some(h));
    let mut helper = match ready.map_or_else(start, Ok) {
        Ok(h) => h,
        Err(e) => {
            log::warn!("sound helper: could not be started ({e})");
            return Answer::NotRead;
        }
    };
    if write_message(&mut helper.stdin, WAVE, asked.as_bytes()).is_err() {
        return Answer::NotRead;
    }
    match helper.told.recv_timeout(LIMIT) {
        Ok((_, body)) => {
            AT_REST.lock().unwrap_or_else(|e| e.into_inner()).push(helper);
            wave_of(&body).map_or(Answer::Nothing, Answer::Wave)
        }
        Err(RecvTimeoutError::Disconnected) => {
            log::warn!("sound helper: ended on {}", path.display());
            Answer::Nothing
        }
        Err(RecvTimeoutError::Timeout) => {
            log::warn!("sound helper: took over {LIMIT:?} on {}", path.display());
            Answer::NotRead
        }
    }
}

enum Ask {
    Play(PathBuf, f32, Arc<Heard>),
    Seek(f32, Arc<Heard>),
    Stop(Arc<Heard>),
}

/// What the helper tells about the sound it plays.
#[derive(Default)]
struct Heard {
    place: AtomicU32,
    seconds: AtomicU32,
    begun: AtomicBool,
    /// Nothing more is told of it: another sound took its place, or the helper ended.
    over: AtomicBool,
}

/// A sound that plays in the helper until this is let go. None of its calls waits.
pub struct Playing {
    ask: Sender<Ask>,
    heard: Arc<Heard>,
}

impl Playing {
    /// Where the sound is (0 to 1); `None` until it has begun.
    pub fn place(&self) -> Option<f32> {
        self.heard.begun.load(Ordering::Acquire).then(|| f32::from_bits(self.heard.place.load(Ordering::Relaxed)))
    }

    /// How long the sound is; 0 until it has begun.
    pub fn seconds(&self) -> f32 {
        f32::from_bits(self.heard.seconds.load(Ordering::Relaxed))
    }

    /// Whether it was ended by another sound or with the helper.
    pub fn over(&self) -> bool {
        self.heard.over.load(Ordering::Acquire)
    }

    pub fn seek(&self, place: f32) {
        let _ = self.ask.send(Ask::Seek(place, self.heard.clone()));
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        let _ = self.ask.send(Ask::Stop(self.heard.clone()));
    }
}

/// Plays `path` from its start, at `volume`. Whatever played before stops.
pub fn play(path: PathBuf, volume: f32) -> Option<Playing> {
    static ASK: Mutex<Option<Sender<Ask>>> = Mutex::new(None);
    let mut kept = ASK.lock().unwrap_or_else(|e| e.into_inner());
    if kept.is_none() {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("rf-sound-player".into()).spawn(move || pass_on(&rx)).ok()?;
        *kept = Some(tx);
    }
    let ask = kept.as_ref()?.clone();
    let heard = Arc::new(Heard::default());
    ask.send(Ask::Play(path, volume, heard.clone())).ok()?;
    Some(Playing { ask, heard })
}

/// The thread between the tiles and the helper that plays: it writes what is asked and keeps what is told.
fn pass_on(asked: &Receiver<Ask>) {
    let mut helper: Option<Helper> = None;
    let mut heard: Option<Arc<Heard>> = None;
    loop {
        // (while nothing plays there is nothing to be told)
        let next = if heard.is_some() {
            asked.recv_timeout(TOLD_EVERY / 2)
        } else {
            asked.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let sent = match next {
            Ok(Ask::Play(path, volume, h)) => {
                if let Some(before) = heard.replace(h) {
                    before.over.store(true, Ordering::Release);
                }
                begin(&mut helper, &path, volume)
            }
            // (one let go late must not stop the sound that plays after it)
            Ok(Ask::Seek(_, of) | Ask::Stop(of)) if !heard.as_ref().is_some_and(|h| Arc::ptr_eq(h, &of)) => true,
            Ok(Ask::Seek(place, _)) => send(&mut helper, SEEK, &place.to_le_bytes()),
            Ok(Ask::Stop(_)) => {
                heard = None;
                send(&mut helper, STOP, &[])
            }
            Err(RecvTimeoutError::Timeout) => true,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let alive = sent && helper.as_ref().is_some_and(|h| keep_told(h, heard.as_deref()));
        if !alive {
            helper = None;
            if let Some(h) = heard.take() {
                h.over.store(true, Ordering::Release);
            }
        }
    }
}

fn begin(helper: &mut Option<Helper>, path: &Path, volume: f32) -> bool {
    let Some(path) = path.to_str() else { return false };
    let mut body = volume.to_le_bytes().to_vec();
    body.extend_from_slice(path.as_bytes());
    if let Some(h) = helper {
        // (what the sound before said is not this one's)
        while h.told.try_recv().is_ok() {}
        if matches!(h.child.try_wait(), Ok(None)) && send(helper, PLAY, &body) {
            return true;
        }
    }
    *helper = start().map_err(|e| log::warn!("sound helper: could not be started ({e})")).ok();
    send(helper, PLAY, &body)
}

fn send(helper: &mut Option<Helper>, kind: u8, body: &[u8]) -> bool {
    helper.as_mut().is_some_and(|h| write_message(&mut h.stdin, kind, body).is_ok())
}

/// Takes in what the helper told so far; `false` once it has ended.
fn keep_told(helper: &Helper, heard: Option<&Heard>) -> bool {
    loop {
        match helper.told.try_recv() {
            Ok((PLACE, body)) => {
                if let (Some(heard), Some(place)) = (heard, number(&body)) {
                    heard.place.store(place.to_bits(), Ordering::Relaxed);
                    let seconds = body.get(4..).and_then(number).unwrap_or_default();
                    heard.seconds.store(seconds.to_bits(), Ordering::Relaxed);
                    heard.begun.store(true, Ordering::Release);
                }
            }
            Ok(_) => {}
            Err(std::sync::mpsc::TryRecvError::Empty) => return true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_comes_back_as_it_was_sent() {
        let mut pipe = Vec::new();
        write_message(&mut pipe, SEEK, &0.5f32.to_le_bytes()).unwrap();
        write_message(&mut pipe, STOP, &[]).unwrap();
        let mut r = pipe.as_slice();
        let (kind, body) = read_message(&mut r).unwrap();
        assert_eq!((kind, number(&body)), (SEEK, Some(0.5)));
        assert_eq!(read_message(&mut r).unwrap(), (STOP, Vec::new()));
        assert!(read_message(&mut r).is_err(), "the end of the pipe");
    }

    #[test]
    fn a_cut_or_a_wrong_message_is_an_error() {
        assert!(read_message(&mut [WAVE, 9, 0, 0, 0, 1].as_slice()).is_err(), "cut");
        assert!(read_message(&mut [WAVE, 255, 255, 255, 255].as_slice()).is_err(), "too long");
        assert_eq!(number(&f32::NAN.to_le_bytes()), None);
        assert_eq!(number(&[1, 2]), None);
    }

    #[test]
    fn a_waveform_is_told_whole_or_not_at_all() {
        let wave = Kept { seconds: 1.5, peaks: vec![9; PEAKS].into() };
        assert_eq!(wave_of(&wave_body(Some(&wave))), Some(wave));
        assert_eq!(wave_of(&wave_body(None)), None);
        assert_eq!(wave_of(&[0; 10]), None);
    }

    #[test]
    fn only_a_sound_file_by_its_full_path_is_opened() {
        let file = std::env::temp_dir().join(format!("rf-sound-helper-{}.wav", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(asked_path(file.to_str().unwrap().as_bytes()), Some(file.clone()));
        let _ = std::fs::remove_file(&file);
        assert_eq!(asked_path(file.to_str().unwrap().as_bytes()), None, "gone");
        assert_eq!(asked_path(b"a.wav"), None);
        assert_eq!(asked_path(br"\\.\pipe\a.wav"), None);
        assert_eq!(asked_path(&[0xff, 0xfe]), None);
    }
}
