//! Video conversion on Linux, done by the `ffmpeg` program (the Windows build uses Media Foundation, see `rf_win::convert_video`).
//!
//! It takes the same [`VideoJob`] the Windows work takes (so the file manager's side, the menu, the options dialog and the helper
//! process's protocol stay as they are) and gives the same two things back: how far the work is, and a note or an error. No library
//! is linked and no dependency is added: `ffmpeg` and `ffprobe` are started as programs, and a PC without them gets a plain
//! "install ffmpeg" error instead of a button that does nothing.
//!
//! The new file is made (empty) by the caller; ffmpeg overwrites that one file (`-y`) and nothing else. The ffmpeg process asks the
//! kernel to be killed when its parent ends (`PR_SET_PDEATHSIG`): the file manager ends the helper process to cancel, and the
//! encoder must not go on writing after that.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};
use rf_convert::{VideoJob, VideoOptions, VideoQuality, VideoTarget};

/// What the work tells its caller (the same as the Windows work's).
pub trait Reporter {
    /// How far the work is (0 to 1). `false` asks the work to stop.
    fn progress(&mut self, done: f64) -> bool;
    /// Something that did not stop the work but the user should know.
    fn note(&mut self, _what: &str) {}
}

/// The stop of a conversion the caller asked for.
#[derive(Debug)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the conversion was stopped")
    }
}

impl std::error::Error for Stopped {}

/// What a PC without ffmpeg is told.
const NO_FFMPEG: &str = "ffmpeg is not installed. Install it (for example `sudo pacman -S ffmpeg` or `sudo apt install ffmpeg`) and try again";

/// Whether the programs the conversion needs are there.
pub fn available() -> bool {
    crate::on_path("ffmpeg")
}

/// CRF of the x264 encoder: lower is better.
fn crf(quality: VideoQuality) -> &'static str {
    match quality {
        VideoQuality::Low => "28",
        VideoQuality::Medium => "23",
        VideoQuality::High => "18",
    }
}

/// kbit/s of the AAC sound.
fn aac_kbps(quality: VideoQuality) -> u32 {
    match quality {
        VideoQuality::Low => 96,
        VideoQuality::Medium => 128,
        VideoQuality::High => 192,
    }
}

/// ffmpeg's `-q:v` (2 best to 31 worst) of a JPEG frame of the quality's percent.
fn jpeg_q(quality: VideoQuality) -> u32 {
    (31.0 - quality.jpeg_quality() as f64 / 100.0 * 29.0).round().clamp(2.0, 31.0) as u32
}

/// The filter that makes the picture at most `short_side` pixels on its shortest side (never bigger) and both sides even.
fn mp4_filter(short_side: Option<u32>) -> String {
    let even = "scale=w=trunc(iw/2)*2:h=trunc(ih/2)*2";
    match short_side {
        Some(n) if n >= 2 => format!("scale=w='if(gt(iw,ih),-2,min(iw,{n}))':h='if(gt(iw,ih),min(ih,{n}),-2)',{even}"),
        _ => even.to_string(),
    }
}

/// Makes the pixels square: a DVD's or a TV recording's picture is stored narrower than it is shown, which a GIF cannot say and most
/// programs do not read from a PNG or a JPEG.
const SQUARE: &str = "scale=w='if(eq(sar,1),iw,trunc(iw*sar+0.5))':h=ih,setsar=1";

/// The filter of a GIF: `fps` pictures a second, at most `side` pixels on the longest side, one palette made from the whole video.
fn gif_filter(fps: f64, side: u32) -> String {
    format!(
        "fps={fps:.3},{SQUARE},scale=w='if(gt(iw,ih),min(iw,{side}),-1)':h='if(gt(iw,ih),-1,min(ih,{side}))':flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse"
    )
}

/// The second a still picture is taken at: the asked one, or just before the end when that is past it.
fn frame_time(options: &VideoOptions, duration: Option<f64>) -> f64 {
    let at = options.at_secs.max(0.0);
    match duration {
        Some(d) if d > 0.0 && at >= d => (d - 0.1).max(0.0),
        _ => at,
    }
}

/// The command line of ffmpeg (without the program's name) for the job. `duration` is the video's length when it is known.
pub fn ffmpeg_args(job: &VideoJob, duration: Option<f64>) -> Result<Vec<OsString>> {
    let o = &job.options;
    let mut a: Vec<OsString> = Vec::new();
    let mut put = |items: &[&str]| a.extend(items.iter().map(OsString::from));
    put(&["-nostdin", "-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-y"]);
    let seek = (job.target.is_frame()).then(|| format!("{:.3}", frame_time(o, duration)));
    if let Some(at) = &seek {
        put(&["-ss", at]);
    }
    a.push("-i".into());
    a.push(job.source.clone().into_os_string());
    let mut put = |items: &[&str]| a.extend(items.iter().map(OsString::from));
    match job.target {
        VideoTarget::Mp4H264 => {
            let audio = format!("{}k", aac_kbps(o.quality));
            let filter = mp4_filter(o.short_side);
            put(&["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn", "-vf", &filter]);
            put(&["-c:v", "libx264", "-preset", "veryfast", "-crf", crf(o.quality), "-pix_fmt", "yuv420p"]);
            put(&["-c:a", "aac", "-b:a", &audio, "-movflags", "+faststart", "-f", "mp4"]);
        }
        VideoTarget::M4a => {
            let audio = format!("{}k", aac_kbps(o.quality));
            put(&["-vn", "-sn", "-dn", "-c:a", "aac", "-b:a", &audio, "-f", "ipod"]);
        }
        VideoTarget::Mp3 => {
            let audio = format!("{}k", rf_convert::video::mp3_kbps(o.quality));
            put(&["-vn", "-sn", "-dn", "-c:a", "libmp3lame", "-b:a", &audio, "-f", "mp3"]);
        }
        VideoTarget::Wav => put(&["-vn", "-sn", "-dn", "-c:a", "pcm_s16le", "-f", "wav"]),
        VideoTarget::Gif => {
            let fps = rf_convert::video::gif_fps(o.fps, duration.unwrap_or(0.0));
            let filter = gif_filter(fps, o.gif_side);
            put(&["-an", "-sn", "-dn", "-vf", &filter, "-loop", "0", "-f", "gif"]);
        }
        VideoTarget::FramePng => put(&["-an", "-sn", "-dn", "-vf", SQUARE, "-frames:v", "1", "-update", "1", "-c:v", "png", "-f", "image2"]),
        VideoTarget::FrameJpeg => {
            let q = jpeg_q(o.quality).to_string();
            put(&["-an", "-sn", "-dn", "-vf", SQUARE, "-frames:v", "1", "-update", "1", "-c:v", "mjpeg", "-q:v", &q, "-f", "image2"]);
        }
        VideoTarget::Mp4Hevc | VideoTarget::Mp4Av1 => bail!("{} is not offered on Linux yet", job.target.label()),
    }
    a.push(job.dest.clone().into_os_string());
    Ok(a)
}

/// The seconds of a `-progress` line (`out_time_us=1500000`), if it is one. `N/A` (nothing written yet) is none.
fn parse_progress(line: &str) -> Option<f64> {
    let us: i64 = line.strip_prefix("out_time_us=")?.trim().parse().ok()?;
    (us >= 0).then_some(us as f64 / 1e6)
}

/// Whether the line ends one of ffmpeg's blocks of `-progress` lines (`progress=continue`, or `progress=end` at the very end).
fn is_block_end(line: &str) -> bool {
    line.starts_with("progress=")
}

/// How long the video is, by `ffprobe`; `None` when it cannot tell.
fn duration_of(source: &Path) -> Option<f64> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(source)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let secs: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    (secs.is_finite() && secs > 0.0).then_some(secs)
}

/// Converts the job's video into the job's (already made, empty) new file.
pub fn run(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    ensure!(job.source != job.dest, "a video cannot be converted onto itself");
    ensure!(available(), "{NO_FFMPEG}");
    let duration = duration_of(&job.source);
    let mut job = job.clone();
    // A container's length can be longer than its pictures' (a longer sound), and a seek past the last picture writes nothing: for
    // a still picture the time is halved and tried again, down to the first picture.
    let mut tries = 0;
    loop {
        match run_once(&job, duration, rep) {
            Err(e) if job.target.is_frame() && tries < 8 && e.downcast_ref::<Stopped>().is_none() => {
                tries += 1;
                let at = frame_time(&job.options, duration);
                job.options.at_secs = if at < 0.05 { 0.0 } else { at / 2.0 };
                if tries > 1 && at == 0.0 {
                    return Err(e);
                }
            }
            other => return other,
        }
    }
}

fn run_once(job: &VideoJob, duration: Option<f64>, rep: &mut dyn Reporter) -> Result<()> {
    let args = ffmpeg_args(job, duration)?;
    let mut cmd = Command::new("ffmpeg");
    cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // SAFETY: only async-signal-safe calls (prctl, nice) run between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            // ends with the process that started it (a cancel ends the helper with a kill), and gives way to the rest
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            libc::nice(5);
            Ok(())
        });
    }
    let mut child = cmd.spawn().context("ffmpeg could not be started")?;
    let stdout = child.stdout.take().context("no pipe to ffmpeg")?;
    let mut stderr = child.stderr.take().context("no pipe to ffmpeg")?;
    // (read all the time: a full pipe would stop ffmpeg)
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = (&mut stderr).take(64 * 1024).read_to_string(&mut text);
        text
    });
    let mut stopped = false;
    // How far the work is, as far as ffmpeg has said (never back). ffmpeg ends a block of lines with `progress=continue` about twice
    // a second for as long as it works, also when it has no time to tell yet (a GIF's palette is made from the whole video before
    // the first picture comes out) or the video has no length. Each block is passed on as a sign of life: the file manager ends a
    // helper that says nothing for a few minutes, and a long conversion must not be taken for a hung one.
    let mut done = 0.0f64;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        if let (Some(secs), Some(total)) = (parse_progress(&line), duration) {
            done = done.max((secs / total).clamp(0.0, 1.0));
        }
        if is_block_end(&line) && !rep.progress(done) {
            stopped = true;
            break;
        }
    }
    if stopped {
        let _ = child.kill();
        let _ = child.wait();
        let _ = errors.join();
        return Err(Stopped.into());
    }
    let status = child.wait()?;
    let text = errors.join().unwrap_or_default();
    if !status.success() {
        let why = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("ffmpeg stopped without saying why");
        bail!("{why}");
    }
    ensure!(std::fs::metadata(&job.dest).is_ok_and(|m| m.len() > 0), "ffmpeg made an empty file");
    if !rep.progress(1.0) {
        return Err(Stopped.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn job(target: VideoTarget, options: VideoOptions) -> VideoJob {
        VideoJob { source: PathBuf::from("/tmp/in.mkv"), dest: PathBuf::from("/tmp/out.x"), target, options }
    }

    fn text(args: &[OsString]) -> Vec<String> {
        args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn has(args: &[String], pair: [&str; 2]) -> bool {
        args.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1])
    }

    #[test]
    fn the_command_line_of_each_target() {
        let o = VideoOptions { short_side: Some(720), quality: VideoQuality::High, ..VideoOptions::default() };
        let mp4 = text(&ffmpeg_args(&job(VideoTarget::Mp4H264, o), Some(10.0)).unwrap());
        assert!(has(&mp4, ["-c:v", "libx264"]) && has(&mp4, ["-crf", "18"]) && has(&mp4, ["-b:a", "192k"]));
        assert!(mp4.iter().any(|a| a.contains("min(ih,720)")), "the short side is limited");
        assert_eq!(mp4.last().unwrap(), "/tmp/out.x", "the new file comes last");
        assert!(mp4.contains(&"-y".to_string()) && has(&mp4, ["-i", "/tmp/in.mkv"]));

        let m4a = text(&ffmpeg_args(&job(VideoTarget::M4a, VideoOptions::default()), None).unwrap());
        assert!(m4a.contains(&"-vn".to_string()) && has(&m4a, ["-f", "ipod"]) && has(&m4a, ["-b:a", "128k"]));
        let wav = text(&ffmpeg_args(&job(VideoTarget::Wav, VideoOptions::default()), None).unwrap());
        assert!(has(&wav, ["-c:a", "pcm_s16le"]));
        let gif = text(&ffmpeg_args(&job(VideoTarget::Gif, VideoOptions::default()), Some(10.0)).unwrap());
        assert!(gif.iter().any(|a| a.starts_with("fps=10.000,") && a.contains("palettegen")) && has(&gif, ["-loop", "0"]));
        assert!(ffmpeg_args(&job(VideoTarget::Mp4Av1, VideoOptions::default()), None).is_err());
    }

    #[test]
    fn a_long_video_gets_a_gif_with_fewer_pictures_a_second() {
        let o = VideoOptions { fps: 20, ..VideoOptions::default() };
        let gif = text(&ffmpeg_args(&job(VideoTarget::Gif, o), Some(300.0)).unwrap());
        assert!(gif.iter().any(|a| a.starts_with("fps=2.000,")), "600 pictures at most: {gif:?}");
    }

    #[test]
    fn a_still_picture_is_taken_where_asked_and_never_past_the_end() {
        let at = |secs: f64, d: Option<f64>| frame_time(&VideoOptions { at_secs: secs, ..VideoOptions::default() }, d);
        assert_eq!(at(3.0, Some(10.0)), 3.0);
        assert!((at(99.0, Some(10.0)) - 9.9).abs() < 1e-9);
        assert_eq!(at(99.0, None), 99.0);
        assert_eq!(at(5.0, Some(0.05)), 0.0);
        let png = text(&ffmpeg_args(&job(VideoTarget::FramePng, VideoOptions { at_secs: 2.5, ..VideoOptions::default() }), Some(10.0)).unwrap());
        assert!(has(&png, ["-ss", "2.500"]) && has(&png, ["-frames:v", "1"]));
        let ss = png.iter().position(|a| a == "-ss").unwrap();
        let i = png.iter().position(|a| a == "-i").unwrap();
        assert!(ss < i, "the seek comes before the input, which makes it fast");
        assert!(jpeg_q(VideoQuality::High) < jpeg_q(VideoQuality::Low));
    }

    #[test]
    fn the_progress_lines_of_ffmpeg() {
        assert_eq!(parse_progress("out_time_us=1500000"), Some(1.5));
        assert_eq!(parse_progress("out_time_us=N/A"), None);
        assert_eq!(parse_progress("out_time_us=-9223372036854775807"), None);
        assert_eq!(parse_progress("out_time=00:00:01.500000"), None);
        assert_eq!(parse_progress("progress=end"), None);
        assert!(is_block_end("progress=continue") && is_block_end("progress=end"));
        assert!(!is_block_end("out_time_us=1") && !is_block_end("frame=3"));
    }

    // ---- with the real ffmpeg (skipped on a PC that has none) ----

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("rf-ffmpeg-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tools() -> bool {
        available() && crate::on_path("ffprobe")
    }

    fn has_encoder(name: &str) -> bool {
        Command::new("ffmpeg").args(["-hide_banner", "-encoders"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(name))
    }

    /// A 2 second 320x240 test video with a sound.
    fn sample(dir: &Path) -> PathBuf {
        let path = dir.join("sample.mkv");
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=10:duration=2", "-f", "lavfi", "-i", "sine=duration=2"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", "-y"])
            .arg(&path)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "the sample video could not be made");
        path
    }

    struct Watch {
        seen: Vec<f64>,
        stop_at: Option<f64>,
    }

    impl Reporter for Watch {
        fn progress(&mut self, done: f64) -> bool {
            self.seen.push(done);
            self.stop_at.is_none_or(|s| done < s)
        }
    }

    fn convert(dir: &Path, source: &Path, target: VideoTarget, options: VideoOptions) -> (Result<()>, PathBuf, Watch) {
        let dest = rf_convert::video::reserve_new(dir, &rf_convert::target_name(source, target.ext())).unwrap();
        let mut watch = Watch { seen: Vec::new(), stop_at: None };
        let r = run(&VideoJob { source: source.to_path_buf(), dest: dest.clone(), target, options }, &mut watch);
        (r, dest, watch)
    }

    fn probe(file: &Path, entries: &str) -> String {
        let out = Command::new("ffprobe").args(["-v", "error", "-show_entries", entries, "-of", "default=noprint_wrappers=1:nokey=1"]).arg(file).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().replace('\n', " ")
    }

    #[test]
    fn a_video_becomes_an_mp4_of_the_size_asked() {
        if !tools() {
            return;
        }
        let s = Scratch::new("mp4");
        let src = sample(&s.0);
        let (r, dest, watch) = convert(&s.0, &src, VideoTarget::Mp4H264, VideoOptions { short_side: Some(120), ..VideoOptions::default() });
        r.unwrap();
        assert_eq!(probe(&dest, "stream=codec_name,width,height"), "h264 160 120 aac");
        assert_eq!(watch.seen.last(), Some(&1.0));
        assert!(watch.seen.windows(2).all(|w| w[0] <= w[1]), "the progress only grows: {:?}", watch.seen);
        // a smaller limit than the video's own side leaves it as it is
        let (r, dest, _) = convert(&s.0, &src, VideoTarget::Mp4H264, VideoOptions { short_side: Some(1080), ..VideoOptions::default() });
        r.unwrap();
        assert!(probe(&dest, "stream=width,height").starts_with("320 240"));
    }

    #[test]
    fn the_sound_alone_and_the_animation_and_the_pictures() {
        if !tools() {
            return;
        }
        let s = Scratch::new("others");
        let src = sample(&s.0);
        let (r, wav, _) = convert(&s.0, &src, VideoTarget::Wav, VideoOptions::default());
        r.unwrap();
        assert_eq!(probe(&wav, "stream=codec_name"), "pcm_s16le");
        let (r, m4a, _) = convert(&s.0, &src, VideoTarget::M4a, VideoOptions::default());
        r.unwrap();
        assert_eq!(probe(&m4a, "stream=codec_name"), "aac");
        if has_encoder("libmp3lame") {
            let (r, mp3, _) = convert(&s.0, &src, VideoTarget::Mp3, VideoOptions::default());
            r.unwrap();
            assert_eq!(probe(&mp3, "stream=codec_name"), "mp3");
        }
        let (r, gif, _) = convert(&s.0, &src, VideoTarget::Gif, VideoOptions { gif_side: 160, fps: 5, ..VideoOptions::default() });
        r.unwrap();
        assert_eq!(probe(&gif, "stream=codec_name,width,height"), "gif 160 120");
        let (r, png, _) = convert(&s.0, &src, VideoTarget::FramePng, VideoOptions { at_secs: 1.0, ..VideoOptions::default() });
        r.unwrap();
        assert_eq!(probe(&png, "stream=codec_name,width,height"), "png 320 240");
        // a time past the end gives the last picture
        let (r, jpg, _) = convert(&s.0, &src, VideoTarget::FrameJpeg, VideoOptions { at_secs: 60.0, ..VideoOptions::default() });
        r.unwrap();
        assert_eq!(probe(&jpg, "stream=codec_name,width,height"), "mjpeg 320 240");
    }

    /// A DVD's widescreen video is stored as 720x576 and shown 1024 wide: its GIF and its pictures came out squeezed.
    #[test]
    fn a_widescreen_dvd_gives_pictures_of_the_shape_it_is_shown_in() {
        if !tools() {
            return;
        }
        let s = Scratch::new("dvd");
        let src = s.0.join("dvd.mpg");
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=720x576:rate=25:duration=1", "-vf", "setsar=64/45", "-c:v", "mpeg2video", "-y"])
            .arg(&src)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok);
        for (target, size) in [(VideoTarget::FramePng, "1024 576"), (VideoTarget::FrameJpeg, "1024 576"), (VideoTarget::Gif, "512 288")] {
            let (r, made, _) = convert(&s.0, &src, target, VideoOptions { gif_side: 512, ..VideoOptions::default() });
            r.unwrap();
            assert_eq!(probe(&made, "stream=width,height"), size, "{}", made.display());
        }
    }

    #[test]
    fn a_picture_past_the_last_one_gives_the_last_one_even_when_the_sound_is_longer() {
        if !tools() {
            return;
        }
        let s = Scratch::new("longsound");
        let src = s.0.join("long.mkv");
        let ok = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=320x240:rate=10:duration=2", "-f", "lavfi", "-i", "sine=duration=6"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-y"])
            .arg(&src)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok);
        let (r, jpg, _) = convert(&s.0, &src, VideoTarget::FrameJpeg, VideoOptions { at_secs: 5.0, ..VideoOptions::default() });
        r.unwrap();
        assert_eq!(probe(&jpg, "stream=codec_name,width,height"), "mjpeg 320 240");
    }

    /// A video whose length is not known still tells that it lives, and a GIF (whose palette needs the whole video first) too.
    #[test]
    fn the_work_tells_that_it_lives_also_when_it_cannot_tell_how_far_it_is() {
        if !tools() {
            return;
        }
        let s = Scratch::new("alive");
        let src = sample(&s.0);
        let dest = rf_convert::video::reserve_new(&s.0, "alive.gif").unwrap();
        let job = VideoJob { source: src, dest, target: VideoTarget::Gif, options: VideoOptions::default() };
        let mut watch = Watch { seen: Vec::new(), stop_at: None };
        // (the length is said to be unknown)
        run_once(&job, None, &mut watch).unwrap();
        assert!(watch.seen.len() >= 2, "a sign of life besides the end: {:?}", watch.seen);
        assert!(watch.seen.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn a_stop_ends_the_work_and_a_broken_file_says_so() {
        if !tools() {
            return;
        }
        let s = Scratch::new("stop");
        let src = sample(&s.0);
        let dest = rf_convert::video::reserve_new(&s.0, "stopped.mp4").unwrap();
        let mut watch = Watch { seen: Vec::new(), stop_at: Some(0.0) };
        let err = run(&VideoJob { source: src.clone(), dest, target: VideoTarget::Mp4H264, options: VideoOptions::default() }, &mut watch).unwrap_err();
        assert!(err.downcast_ref::<Stopped>().is_some(), "{err:#}");

        let bad = s.0.join("bad.mkv");
        std::fs::write(&bad, b"this is not a video").unwrap();
        let (r, _, _) = convert(&s.0, &bad, VideoTarget::Mp4H264, VideoOptions::default());
        let why = format!("{:#}", r.unwrap_err());
        assert!(!why.is_empty() && !why.contains("Stopped"), "{why}");
    }
}
