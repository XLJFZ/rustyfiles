//! DirectLook's rustdecoder route (AV1 past what the CPU plays, else opt-in: `RUSTYFILES_RUSTDECODER=1`): MP4 / MOV files with H.264
//! or HEVC play through `rustdecoder` (own container parser, GPU video decoder, WASAPI sound,
//! flip-model swap chain) in a popup window owned by the viewer window and placed over the video
//! area, the way the Media Foundation route does it. Whatever rustdecoder cannot open falls back
//! to the routes `video.rs` has always used.

use std::path::Path;

use rustdecoder::mp4::Codec;
#[cfg(windows)]
pub use rustdecoder::window::{WindowEvent, WindowState};
#[cfg(windows)]
use rustdecoder::window::{Placement, VideoWindow, WindowOptions};

#[cfg(not(windows))]
#[derive(Debug, Clone, Default)]
pub struct WindowState {
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub video_size: (u32, u32),
    pub ended: bool,
    // the preview pane's player stops on these, as with rustdecoder's own state on Windows
    pub error: Option<String>,
    pub closed: bool,
}

#[cfg(not(windows))]
#[derive(Debug, Clone, Copy)]
pub enum WindowEvent {
    Click,
    DoubleClick,
    Wheel(i32),
    MouseMove,
    Leave,
    Closed,
}

/// The route is on for every file only when `RUSTYFILES_RUSTDECODER=1`.
pub fn enabled() -> bool {
    std::env::var("RUSTYFILES_RUSTDECODER").is_ok_and(|v| v == "1")
}

/// What the container says about a file rustdecoder might play.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    /// Size as displayed (after the rotation).
    pub width: u32,
    pub height: u32,
    pub codec: &'static str,
}

/// Reads the container's index (no GPU): `Some` for an MP4 / MOV / MKV / WebM / MPEG-TS / PS / AVI / MXF whose first video
/// track is H.264, HEVC, VP9, AV1, ProRes, DNxHD / DNxHR or MPEG-2. Whether the stream itself is playable (4:2:0, 8 or 10 bit, a decoder in the graphics
/// card) is only known when the decoder opens; [`RdVideo::open`] fails then.
pub fn probe(path: &Path) -> Option<Probe> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "mp4" | "mov" | "m4v" | "mkv" | "webm" | "ts" | "m2ts" | "mts" | "avi" | "mxf" | "mpg" | "mpeg" | "vob" | "m2v") {
        return None;
    }
    let movie = rustdecoder::container::read(&mut std::fs::File::open(path).ok()?).ok()?;
    let t = movie.video()?;
    let codec = match t.codec {
        Codec::H264 { .. } => "H.264",
        Codec::Hevc { .. } => "HEVC",
        Codec::Vp9 { .. } => "VP9",
        Codec::Av1 { .. } => "AV1",
        _ if rustdecoder::prores::is_prores_fourcc(&t.fourcc) => "ProRes",
        _ if rustdecoder::dnx::is_dnx_fourcc(&t.fourcc) => "DNxHR",
        _ if &t.fourcc == b"mpg2" => "MPEG-2",
        _ => return None,
    };
    #[cfg(windows)]
    let (w, h) = rustdecoder::present::rotated_size(t.width, t.height, t.rotation);
    #[cfg(not(windows))]
    let (w, h) = if t.rotation == 90 || t.rotation == 270 { (t.height, t.width) } else { (t.width, t.height) };
    Some(Probe { width: w, height: h, codec })
}

/// What a playing rustdecoder window needs from the viewer.
pub struct Settings {
    /// 0..1.
    pub volume: f32,
    pub muted: bool,
    pub looping: bool,
}

/// A playing video in its popup. Dropping hides the window at once and takes it down on another
/// thread (joining the render thread can take a few milliseconds).
#[cfg(windows)]
pub struct RdVideo {
    win: Option<VideoWindow>,
}

/// The windows of the videos that are open, for the tooltips drawn under them ([`open_windows`]).
#[cfg(windows)]
static OPEN: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(Vec::new());

#[cfg(windows)]
pub fn open_windows() -> Vec<isize> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(windows)]
impl RdVideo {
    /// Opens `path` into a popup owned by `owner` (an HWND) at `rect` (left, top, right, bottom,
    /// screen pixels). Blocks while the decoder and the audio device start: run it off the UI
    /// thread. Fails when rustdecoder cannot play the file.
    pub fn open(path: &Path, owner: isize, rect: [i32; 4], s: &Settings) -> Result<RdVideo, String> {
        Self::open_popup(path, owner, rect, s, true)
    }

    /// A pane can change selection while the decoder opens. Keep its window hidden
    /// and silent until the pane confirms this is still the selected file.
    pub(crate) fn prepare_preview(path: &Path, owner: isize, rect: [i32; 4]) -> Result<RdVideo, String> {
        Self::open_popup(path, owner, rect, &Settings { volume: 1.0, muted: false, looping: false }, false)
    }

    pub(crate) fn show_preview(&self, rect: [i32; 4], from: Option<f64>) {
        self.reposition(rect);
        if let Some(seconds) = from {
            self.w().seek(seconds);
        }
        self.w().set_visible(true);
        self.w().play();
    }

    fn open_popup(path: &Path, owner: isize, rect: [i32; 4], s: &Settings, start: bool) -> Result<RdVideo, String> {
        let place = Placement::Popup { owner, x: rect[0], y: rect[1], width: (rect[2] - rect[0]).max(1) as u32, height: (rect[3] - rect[1]).max(1) as u32 };
        let muted = s.muted || std::env::var_os("RUSTYFILES_MUTE").is_some();
        let opts = WindowOptions { background: [0.0, 0.0, 0.0, 1.0], audio: true, muted, volume: s.volume, looping: s.looping, autoplay: start, visible: start, ring: 6 };
        let win = VideoWindow::open(path, place, opts).map_err(|e| e.to_string())?;
        // a file that plays without sound says why in the log (issue 660: silent on some headphones, nothing written down)
        let st = win.state();
        if !st.has_audio && !st.audio_note.is_empty() && st.audio_note != "no audio track" {
            log::warn!("directlook: no sound for {}: {}", path.display(), st.audio_note);
        }
        OPEN.lock().unwrap_or_else(|e| e.into_inner()).push(win.hwnd());
        Ok(RdVideo { win: Some(win) })
    }

    fn w(&self) -> &VideoWindow {
        self.win.as_ref().expect("window present until drop")
    }

    pub fn state(&self) -> WindowState {
        self.w().state()
    }

    pub fn toggle(&self) {
        self.w().toggle();
    }

    pub fn seek_fraction(&self, f: f64) {
        self.w().seek_fraction(f);
    }

    pub fn set_volume(&self, v: f32) {
        self.w().set_volume(v);
    }

    pub fn set_muted(&self, m: bool) {
        self.w().set_muted(m);
    }

    pub fn set_looping(&self, l: bool) {
        self.w().set_looping(l);
    }

    /// Follows the viewer window: `rect` as in [`RdVideo::open`].
    pub fn reposition(&self, rect: [i32; 4]) {
        self.w().set_rect(rect[0], rect[1], (rect[2] - rect[0]).max(1) as u32, (rect[3] - rect[1]).max(1) as u32);
    }

    pub fn take_events(&self) -> Vec<WindowEvent> {
        self.w().take_events()
    }

    /// The viewer window is raised while it opens, and the video's window, made on a thread of its own at the same time, could end
    /// up behind it: only black was seen. For the thread of the viewer window, so that it is not being raised meanwhile.
    pub fn stay_above(&self, owner: isize) {
        if rf_win::look::win::put_above(self.w().hwnd(), owner) {
            log::info!("look: the video's window was behind the viewer's; put above it");
        }
    }
}

#[cfg(windows)]
impl Drop for RdVideo {
    fn drop(&mut self) {
        if let Some(w) = self.win.take() {
            OPEN.lock().unwrap_or_else(|e| e.into_inner()).retain(|h| *h != w.hwnd());
            w.set_visible(false);
            let _ = std::thread::Builder::new().name("rd-video-teardown".into()).spawn(move || drop(w));
        }
    }
}

#[cfg(not(windows))]
pub struct RdVideo;

#[cfg(not(windows))]
impl RdVideo {
    pub fn open(_path: &Path, _owner: isize, _rect: [i32; 4], _s: &Settings) -> Result<RdVideo, String> {
        Err("rustdecoder video popup is Windows-only".into())
    }
    pub(crate) fn prepare_preview(_path: &Path, _owner: isize, _rect: [i32; 4]) -> Result<Self, String> {
        Err("rustdecoder video popup is Windows-only".into())
    }
    pub(crate) fn show_preview(&self, _rect: [i32; 4], _resume_at: Option<f64>) {}
    pub fn state(&self) -> WindowState { WindowState::default() }
    pub fn toggle(&self) {}
    pub fn seek_fraction(&self, _f: f64) {}
    pub fn set_volume(&self, _v: f32) {}
    pub fn set_muted(&self, _m: bool) {}
    pub fn set_looping(&self, _l: bool) {}
    pub fn reposition(&self, _rect: [i32; 4]) {}
    pub fn take_events(&self) -> Vec<WindowEvent> { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default() {
        // the variable is not set in the test environment unless somebody asked for it
        if std::env::var_os("RUSTYFILES_RUSTDECODER").is_none() {
            assert!(!enabled());
        }
    }

    #[test]
    fn other_containers_are_not_probed() {
        assert_eq!(probe(Path::new("clip.mkv")), None);
        assert_eq!(probe(Path::new("clip.avi")), None);
        assert_eq!(probe(Path::new("no-such-file.mp4")), None);
        assert_eq!(probe(Path::new("noextension")), None);
    }
}
