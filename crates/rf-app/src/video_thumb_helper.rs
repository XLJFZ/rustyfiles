//! The helper process of the video thumbnails: `rustyfiles.exe --thumb-helper` (the file manager's side and the protocol are in
//! `video_thumb`). It decodes a video's first picture on the graphics card and answers with the thumbnail's pixels.
//!
//! WHY ITS OWN PROCESS. The release profile aborts on a panic, and a graphics driver can crash outright: whichever of them happens
//! while a file is decoded ends only this process, and the file manager shows the shell's thumbnail for that file.
//!
//! It also makes the thumbnails of picture types that Windows has none for (EXR, HDR, TGA…), and
//! asks the shell for the picture of a folder or a file, so that another program's thumbnail provider is loaded here and not into
//! the file manager (issues 5483 and 7052).
//!
//! WHAT IT CAN DO. Only what its parent asks on stdin, one request after another: read the named file (read only), answer on stdout.
//! It writes no file, opens no window, makes no connection, and logs nothing (stdout is the protocol). Nobody else can talk to it: its
//! stdin and stdout are the anonymous pipes of the process that started it. It still looks at what it is asked: an absolute path of a
//! file (not a device or a pipe) with the extension of a container or a picture it reads, or for the shell's picture an absolute path
//! of a file or folder that is there, and a size within limits.
//!
//! LIFETIME. It keeps its GPU device and compiled shaders between requests (the point of a helper over a process per file). It ends
//! when stdin closes or holds a request it cannot read (the reading thread ends the process even while a decode hangs), and after
//! `IDLE_EXIT` with no request (`NETWORK_EXIT` once it drew a folder on the network).

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use rf_win::thumbs::Bgra;
use rustdecoder::VideoDecoder;
use rustdecoder::present::{Colorimetry, Converter, Params, Source};

use crate::video_thumb::Request;

pub const ARG: &str = "--thumb-helper";

/// With no request for this long the helper ends by itself (the file manager closes an idle one sooner; this is for the case it cannot).
const IDLE_EXIT: Duration = Duration::from_secs(5 * 60);
/// A video whose pictures are asked for one after another stays open this long after the last.
const HELD: Duration = Duration::from_secs(2);
/// Decoding on from the picture where a seek can land to the place asked for stops here, and shows how far it got: a clip can have a
/// single such picture, its first.
const SEEK_LIMIT: Duration = Duration::from_millis(200);
/// A thumbnail whose mean brightness (0-255) is below this is a black frame.
const BLACK: f64 = 10.0;
/// Where a video that starts black is looked at instead (0 the start, 1 the end), the first that is not black.
const FURTHER_IN: [f64; 3] = [0.1, 0.25, 0.5];
/// No further place is tried this long after the file was opened: the file manager waits for one answer 5 s at most, then ends the helper.
const FURTHER_LIMIT: Duration = Duration::from_millis(1500);

pub fn is_arg(first: Option<&str>) -> bool {
    first == Some(ARG)
}

/// Runs the helper; the exit code of the process.
pub fn run() -> i32 {
    // The helper's work gives way to the rest (the user, 2026-12-06: "the PC stutters" while a folder of 4K clips got its first
    // thumbnails): its CPU priority goes below normal and each GPU device it uses gets the lowest GPU priority (`low_gpu_priority`).
    // Measured on 207 and 159 cold clips scrolled through (notes/perf-2026-12-06.md): below normal 5.6 s / 4.1 s; Windows' background
    // mode 15.3 s / 8.1 s (it starved for CPU beside other busy programs), so not that one.
    lower_priority();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::Builder::new().name("rf-thumb-helper-in".into()).spawn(move || {
        let mut stdin = std::io::BufReader::new(std::io::stdin());
        loop {
            match crate::video_thumb::read_request(&mut stdin) {
                Ok(Some(req)) => {
                    if tx.send(req).is_err() {
                        return;
                    }
                }
                // the parent is gone (or sent what is no request): end now, also when a decode is hanging
                Ok(None) => std::process::exit(0),
                Err(_) => std::process::exit(1),
            }
        }
    });
    if reader.is_err() {
        return 1;
    }
    let mut out = std::io::stdout().lock();
    let mut converters: HashMap<usize, Converter> = HashMap::new();
    let mut held: Option<Held> = None;
    // (from the first folder on the network on: Windows holds a file open in it until this process ends, issue 7439)
    let mut idle = IDLE_EXIT;
    loop {
        let Request { path, size, place, shell } = match rx.recv_timeout(if held.is_some() { HELD } else { idle }) {
            Ok(r) => r,
            Err(RecvTimeoutError::Timeout) if held.is_some() => {
                held = None;
                continue;
            }
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => return 0,
        };
        let size = size.clamp(16, 1024);
        if shell && rf_win::thumbs::network_folder(&path) {
            idle = crate::video_thumb::NETWORK_EXIT;
        }
        let work = || match place {
            Some(place) => frame(&mut converters, &mut held, &path, size, place),
            None if shell => rf_win::thumbs::shell_picture_here(&path, size),
            None if crate::video_thumb::is_for_picture(&path) => rf_win::thumbs::own_picture_here(&path, size),
            None => make(&mut converters, &path, size),
        };
        let pic = if allowed(&path, shell) { std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(None) } else { None };
        if crate::video_thumb::write_reply(&mut out, pic.as_ref()).is_err() || out.flush().is_err() {
            return 1;
        }
    }
}

/// What the helper agrees to open: a file (not a device name or a pipe) given by a full path, of a container it reads; or for the
/// shell's picture a file or folder that is there, of whatever type its provider answers for.
fn allowed(path: &Path, shell: bool) -> bool {
    path.is_absolute()
        && !path.to_string_lossy().starts_with(r"\\.\")
        && !path.to_string_lossy().starts_with(r"\\?\GLOBALROOT")
        && if shell {
            std::fs::metadata(path).is_ok_and(|m| m.is_file() || m.is_dir())
        } else {
            (crate::video_thumb::is_video_file(path) || crate::video_thumb::is_for_picture(path)) && std::fs::metadata(path).is_ok_and(|m| m.is_file())
        }
}

/// Opens the file, decodes its first picture and makes the thumbnail on the GPU. A video that starts black (a fade, a film's or an
/// episode's titles) gives its cover, or without one a picture from further in: left to Windows, a folder of episodes showed the streaming service's intro on
/// every one, or only the player's icon where Windows has no decoder for the codec.
fn make(converters: &mut HashMap<usize, Converter>, path: &Path, size: u32) -> Option<Bgra> {
    // (counted from here: opening a long film and its first picture take from the same 5 s)
    let until = Instant::now() + FURTHER_LIMIT;
    // (only the start of a Matroska file is indexed: its whole table of a long film took over 5 s, issue 2116)
    let mut dec = rustdecoder::mkv::with_head_only(|| rustdecoder::VideoDecoder::open(path)).ok()?;
    let frame = dec.next_frame().ok()??;
    let pic = shrink(converters, &dec, &frame, size)?;
    if is_empty_green(&pic.data) {
        return None;
    }
    if !is_black(&pic.data) {
        return Some(pic);
    }
    // The cover the file carries, before a picture from further in: Windows showed it for these until 1.3.5 (issue 7677).
    if let Some(pic) = std::fs::File::open(path).ok().and_then(|f| rustdecoder::cover::read(&mut std::io::BufReader::new(f))).and_then(|b| rf_win::thumbs::picture_of_bytes(&b, size)) {
        return Some(pic);
    }
    // (a Matroska file's table is only its start here: it is opened again at each place, the others have their whole table)
    let mut whole = (!is_matroska(path)).then_some(dec);
    for place in FURTHER_IN {
        if Instant::now() >= until {
            break;
        }
        let pic = match &mut whole {
            Some(dec) => key_picture(converters, dec, size, |s| {
                let (first, last) = (s.iter().map(|s| s.pts).min()?, s.iter().map(|s| s.pts).max()?);
                Some(seek_point(s.iter().map(|s| (s.key, s.pts)), first + ((last - first) as f64 * place) as i64).0)
            }),
            None => rustdecoder::mkv::with_part_at(place, || VideoDecoder::open(path))
                .ok()
                .and_then(|mut dec| key_picture(converters, &mut dec, size, part_key)),
        };
        if let Some(pic) = pic.filter(|p| !is_black(&p.data) && !is_empty_green(&p.data)) {
            return Some(pic);
        }
    }
    None
}

/// The picture at the sync sample `pick` chooses.
fn key_picture(converters: &mut HashMap<usize, Converter>, dec: &mut VideoDecoder, size: u32, pick: impl FnOnce(&[rustdecoder::mp4::Sample]) -> Option<usize>) -> Option<Bgra> {
    let key = pick(&dec.track().samples)?;
    dec.seek_to_sample(key);
    let frame = dec.next_frame().ok()??;
    shrink(converters, dec, &frame, size)
}

/// The sync sample to show from the part of a Matroska file that was read: its first, or its last when the file has no index and the
/// part is the file's start, whose first picture is known to be black.
fn part_key(samples: &[rustdecoder::mp4::Sample]) -> Option<usize> {
    let first = samples.iter().position(|s| s.key)?;
    if samples[first].pts > 0 { Some(first) } else { samples.iter().rposition(|s| s.key) }
}

/// Whether the file is Matroska / WebM by its first bytes (its name can say something else).
fn is_matroska(path: &Path) -> bool {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(1024).read_to_end(&mut head)).is_ok() && rustdecoder::mkv::is_ebml(&head)
}

/// A video opened for its pictures, and the last one shown.
struct Held {
    path: PathBuf,
    /// `None`: a large Matroska file, opened again at each place (`by_parts`).
    dec: Option<VideoDecoder>,
    at: Option<i64>,
}

/// From this size on a Matroska file is opened at each place instead of indexed whole.
const PARTS_FROM: u64 = 64 << 20;

/// Whether the pictures come from the few clusters at each place, found through the file's own index (Cues).
///
/// WHY (issue 7608): the table of the whole file needs a look at every block. Read from the disk for the first time that took 2.4 s for
/// an episode of 750 MB and 12 s for a film of 3.7 GB, and after 5 s the helper is ended: the pointer moved over the video and nothing
/// came. A small file is read at once, and keeps the way that finds the exact picture between two sync samples.
fn by_parts(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() >= PARTS_FROM)
        && is_matroska(path)
        // (a file without an index gives its start wherever it is asked)
        && rustdecoder::mkv::with_part_at(0.5, || VideoDecoder::open(path)).is_ok_and(|d| d.track().samples.first().is_some_and(|s| s.pts > 0))
}

/// The picture at `place` (0 to 1) of the video.
fn frame(converters: &mut HashMap<usize, Converter>, held: &mut Option<Held>, path: &Path, size: u32, place: f32) -> Option<Bgra> {
    if held.as_ref().is_none_or(|h| h.path != path) {
        *held = None;
        let dec = if by_parts(path) { None } else { Some(VideoDecoder::open(path).ok()?) };
        *held = Some(Held { path: path.to_path_buf(), dec, at: None });
    }
    let h = held.as_mut()?;
    let Some(dec) = &mut h.dec else {
        let mut part = rustdecoder::mkv::with_part_at(f64::from(place), || VideoDecoder::open(path)).ok()?;
        return key_picture(converters, &mut part, size, |s| s.iter().position(|s| s.key));
    };
    let samples = &dec.track().samples;
    let (first, last) = (samples.iter().map(|s| s.pts).min()?, samples.iter().map(|s| s.pts).max()?);
    let wanted = first + ((last - first) as f64 * f64::from(place)) as i64;
    let (key, key_pts) = seek_point(samples.iter().map(|s| (s.key, s.pts)), wanted);
    // (sliding on to the right decodes on from where it is, unless a later seek point is nearer)
    if h.at.is_none_or(|at| at > wanted || at < key_pts) {
        dec.seek_to_sample(key);
        h.at = None;
    }
    let until = Instant::now() + SEEK_LIMIT;
    let mut best = None;
    while best.is_none() || (h.at.is_some_and(|at| at < wanted) && Instant::now() < until) {
        let Some(f) = dec.next_frame().ok()? else { break };
        h.at = Some(f.pts);
        best = Some(f);
    }
    // (past the last picture: the next question starts from a seek point again)
    let Some(f) = best else {
        h.at = None;
        return None;
    };
    shrink(converters, dec, &f, size)
}

/// The sample to start decoding at for the picture shown at `wanted`: the last one before it that needs no other, and its time.
fn seek_point(samples: impl Iterator<Item = (bool, i64)>, wanted: i64) -> (usize, i64) {
    samples.enumerate().filter(|(_, (key, pts))| *key && *pts <= wanted).map(|(i, (_, pts))| (i, pts)).max_by_key(|(_, pts)| *pts).unwrap_or((0, i64::MIN))
}

/// A decoded picture made small on the GPU.
fn shrink(converters: &mut HashMap<usize, Converter>, dec: &VideoDecoder, frame: &rustdecoder::Frame, size: u32) -> Option<Bgra> {
    let info = dec.info().clone();
    let params = Params { colour: Colorimetry::from_vui(&info.vui, info.width, info.height), rotation: info.rotation, flip: false };
    let gpu = dec.gpu();
    // (a device taken from rustdecoder's idle pool comes back as itself, so its converter is found again by the device's address)
    let key = windows::core::Interface::as_raw(&gpu.device) as usize;
    let mut conv = match converters.remove(&key) {
        Some(c) => c,
        None => {
            // (the first use of this device: from now on its work waits for the other programs' GPU work)
            low_gpu_priority(&gpu.device);
            Converter::new(&gpu.device, &gpu.context).ok()?
        }
    };
    let r = conv.thumbnail(&Source::from_frame(frame), &params, size);
    // (kept for the next picture on this device: only a converter that worked is)
    if r.is_ok() {
        converters.insert(key, conv);
    }
    let (w, h, mut data) = r.ok()?;
    if w == 0 || h == 0 || w > crate::video_thumb::MAX_SIDE || h > crate::video_thumb::MAX_SIDE || data.len() != (w * h * 4) as usize {
        return None;
    }
    // (the picture of a video is opaque)
    for p in data.chunks_exact_mut(4) {
        p[3] = 255;
    }
    Some(Bgra { width: w, height: h, data })
}

/// This process's CPU priority below normal (see `run`). Nothing happens when Windows refuses. `RUSTYFILES_VIDEO_PRIORITY` =
/// `normal` or `background` (Windows' background mode) instead, for measuring the choice.
fn lower_priority() {
    use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, PROCESS_MODE_BACKGROUND_BEGIN, SetPriorityClass};
    let how = std::env::var("RUSTYFILES_VIDEO_PRIORITY").unwrap_or_default();
    unsafe {
        let _ = match how.trim() {
            "normal" => return,
            "background" => SetPriorityClass(GetCurrentProcess(), PROCESS_MODE_BACKGROUND_BEGIN),
            _ => SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS),
        };
    }
}

/// The lowest GPU scheduling priority (-7) for `device`'s work: the desktop's compositor and the game in front are served first.
fn low_gpu_priority(device: &windows::Win32::Graphics::Direct3D11::ID3D11Device) {
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::core::Interface;
    // (`RUSTYFILES_VIDEO_GPU=normal`: left as it is, for measuring the choice)
    if std::env::var("RUSTYFILES_VIDEO_GPU").is_ok_and(|v| v.trim() == "normal") {
        return;
    }
    if let Ok(dxgi) = device.cast::<IDXGIDevice>() {
        let _ = unsafe { dxgi.SetGPUThreadPriority(-7) };
    }
}

/// Whether BGRA pixels are the green of an empty decoded picture (issue 4224): the decoder hands back a surface
/// with nothing in it and the colour conversion turns that into one flat green with almost no blue or red in it.
/// A real picture keeps some blue or red somewhere or varies across the frame. Every 7th pixel is looked at and
/// nearly all of them have to be that green, so a green scene is still a thumbnail and only the empty picture is
/// left to Windows like a black one.
fn is_empty_green(bgra: &[u8]) -> bool {
    let (mut green, mut n) = (0u64, 0u64);
    for p in bgra.chunks_exact(4).step_by(7) {
        let (b, g, r) = (p[0] as u32, p[1] as u32, p[2] as u32);
        if (40..=190).contains(&g) && r < 32 && b < 32 && g > r + 40 && g > b + 40 {
            green += 1;
        }
        n += 1;
    }
    n > 0 && green * 10 >= n * 9
}

/// Whether BGRA pixels are (nearly) black: the mean of the blue, green and red values below `BLACK`. Every 7th pixel is looked at.
fn is_black(bgra: &[u8]) -> bool {
    let (mut sum, mut n) = (0u64, 0u64);
    for p in bgra.chunks_exact(4).step_by(7) {
        sum += (p[0] as u64 + p[1] as u64 + p[2] as u64) / 3;
        n += 1;
    }
    n > 0 && (sum as f64 / n as f64) < BLACK
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A black picture is not a thumbnail; a dark but not black one is.
    #[test]
    fn a_place_is_decoded_from_the_seek_point_before_it() {
        let samples = [(true, 0), (false, 10), (true, 20), (false, 30)];
        let at = |wanted| super::seek_point(samples.into_iter(), wanted).0;
        assert_eq!((at(0), at(19), at(20), at(99)), (0, 0, 2, 2));
        assert_eq!(super::seek_point(samples.into_iter(), -5), (0, i64::MIN), "a clip that starts late begins at its start");
    }

    #[test]
    fn a_black_first_picture_is_told_from_a_dark_one() {
        assert!(is_black(&vec![0u8; 4 * 64]));
        assert!(is_black(&[4u8, 6, 5, 255].repeat(64)));
        assert!(!is_black(&[30u8, 30, 30, 255].repeat(64)));
        assert!(!is_black(&[200u8, 200, 200, 255].repeat(64)));
        assert!(!is_black(&[]), "nothing to look at is not black");
    }

    /// The part of a film further in shows its first sync sample; the start of one without an index, its last.
    #[test]
    fn a_part_of_a_film_shows_a_sync_sample_that_is_not_the_first_picture() {
        let of = |v: &[(bool, i64)]| v.iter().map(|&(key, pts)| rustdecoder::mp4::Sample { offset: 0, size: 1, dts: pts, pts, key }).collect::<Vec<_>>();
        assert_eq!(part_key(&of(&[(false, 90), (true, 100), (false, 110), (true, 120)])), Some(1));
        assert_eq!(part_key(&of(&[(true, 0), (false, 10), (true, 20), (false, 30)])), Some(2));
        assert_eq!(part_key(&of(&[(false, 5)])), None);
    }

    /// An empty green picture is not a thumbnail; a green scene with blue and red in it is.
    #[test]
    fn an_empty_green_first_picture_is_told_from_a_green_scene() {
        assert!(is_empty_green(&[0u8, 77, 0, 255].repeat(64)));
        assert!(is_empty_green(&[2u8, 110, 3, 255].repeat(64)));
        assert!(!is_empty_green(&[40u8, 160, 60, 255].repeat(64)), "grass keeps its blue and red");
        assert!(!is_empty_green(&[200u8, 200, 200, 255].repeat(64)));
        assert!(!is_empty_green(&[0u8, 20, 0, 255].repeat(64)), "a dark green picture is a picture");
        assert!(!is_empty_green(&[]), "nothing to look at is not green");
    }

    /// The helper opens full paths of real video files, and asks the shell about files and folders that are there, only.
    #[test]
    fn the_helper_refuses_what_is_not_a_file_of_a_container_it_reads() {
        let dir = std::env::temp_dir().join(format!("rf-video-helper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ok = dir.join("a.mp4");
        std::fs::write(&ok, b"x").unwrap();
        std::fs::create_dir_all(dir.join("folder.mp4")).unwrap();
        assert!(allowed(&ok, false));
        // (a folder is the shell's to draw, whatever its name; never opened as a video. Issue 5483)
        assert!(allowed(&dir.join("folder.mp4"), true) && !allowed(&dir.join("folder.mp4"), false));
        // (a file of a type the shell draws through another program's provider. Issue 7052)
        let clip = dir.join("a.insv");
        std::fs::write(&clip, b"x").unwrap();
        assert!(allowed(&clip, true) && !allowed(&clip, false));
        assert!(!allowed(&dir.join("missing.pdf"), true) && !allowed(Path::new(r"\\.\pipe\x.pdf"), true) && !allowed(Path::new("a.pdf"), true));
        assert!(!allowed(&dir.join("missing.mp4"), false));
        assert!(!allowed(Path::new("a.mp4"), false), "not a full path");
        assert!(!allowed(Path::new(r"\\.\pipe\x.mp4"), false));
        assert!(!allowed(Path::new(r"C:\Windows\notepad.exe"), false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file that is no video gives nothing and never a panic.
    #[test]
    fn a_file_that_is_no_video_gives_none() {
        let dir = std::env::temp_dir().join(format!("rf-video-helper-b-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("broken.mp4");
        std::fs::write(&p, b"this is not a movie").unwrap();
        let mut c = HashMap::new();
        assert!(make(&mut c, &p, 256).is_none());
        assert!(make(&mut c, &dir.join("missing.mp4"), 256).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
