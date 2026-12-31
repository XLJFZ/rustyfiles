//! The converter's video work on Windows: Media Foundation (the system's own Source Reader and Sink Writer, with its hardware
//! encoders when the PC has them) turns a video into MP4 (H.264, HEVC or AV1 with AAC), into its sound alone (M4A, MP3, WAV), into an
//! animated GIF or into one picture. No outside program is used; WAV, MP3 and GIF files are written by our own code.
//!
//! WHERE IT RUNS. [`run`] is called by the helper process (`rustyfiles.exe --convert-video-helper`, see rf-app `convert_video`): a
//! driver or a decoder that crashes ends that process and the conversion fails, the file manager lives on. The file to write is
//! made (empty) by the caller; this code only fills it, and never picks a name.
//!
//! The entry points of `mfreadwrite.dll` are looked up when first used (as `preview_host` does for `mfplat.dll`): linking them
//! would make every start of the program load the DLL.

use std::ffi::c_void;
use std::io::{Seek, SeekFrom, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Once, OnceLock};

use anyhow::{Context, Result, anyhow, ensure};
use rf_convert::audio::{Mp3Sink, PcmSink};
use rf_convert::video::{self, GifWriter, VideoJob, VideoOptions, VideoTarget};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, HRESULT, HSTRING, Interface, PCWSTR};

/// What the work tells its caller.
pub trait Reporter {
    /// How far the work is (0 to 1). `false` asks the work to stop.
    fn progress(&mut self, done: f64) -> bool;
    /// Something that did not stop the work but the user should know (a sound that could not be taken along).
    fn note(&mut self, _what: &str) {}
}

/// The stop of a conversion the caller asked for.
#[derive(Debug)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stopped")
    }
}

impl std::error::Error for Stopped {}

static START: Once = Once::new();

/// COM (multithreaded) on this thread and Media Foundation in this process. The latter once; it is never shut down (the process ends).
fn startup() {
    START.call_once(|| unsafe {
        let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
    });
    // an apartment of another kind that is there already is fine
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// mfreadwrite.dll, found when first used
// ---------------------------------------------------------------------------------------------------------------------------------

type CreateReader = unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT;
type CreateWriter = unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
type CreateStreamReader = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;

fn readwrite_proc(name: &'static [u8]) -> Result<unsafe extern "system" fn() -> isize> {
    use windows::Win32::System::LibraryLoader::GetProcAddress;
    use windows::core::{PCSTR, w};
    static LIB: OnceLock<usize> = OnceLock::new();
    let lib = *LIB.get_or_init(|| unsafe { crate::load_system_dll(w!("mfreadwrite.dll")).map_or(0, |h| h.0 as usize) });
    ensure!(lib != 0, "Media Foundation's reader and writer (mfreadwrite.dll) are not on this PC");
    let proc = unsafe { GetProcAddress(windows::Win32::Foundation::HMODULE(lib as *mut c_void), PCSTR(name.as_ptr())) };
    proc.ok_or_else(|| anyhow!("mfreadwrite.dll has no {}", String::from_utf8_lossy(&name[..name.len() - 1])))
}

fn attributes(n: u32) -> Result<IMFAttributes> {
    let mut a: Option<IMFAttributes> = None;
    unsafe { MFCreateAttributes(&mut a, n)? };
    a.ok_or_else(|| anyhow!("no attributes"))
}

/// Whether Media Foundation finds nothing under the path as it is.
fn past_max_path(path: &Path) -> bool {
    path.as_os_str().encode_wide().count() >= 260
}

fn create_reader(path: &Path, attrs: &IMFAttributes) -> Result<IMFSourceReader> {
    let mut out: *mut c_void = std::ptr::null_mut();
    if past_max_path(path) {
        // the reader takes no such path, with `\\?\` or without: it gets a byte stream of the file, which does take that form
        let f: CreateStreamReader = unsafe { std::mem::transmute(readwrite_proc(b"MFCreateSourceReaderFromByteStream\0")?) };
        let long = crate::wide::long_path(path);
        let stream = unsafe { MFCreateFile(MF_ACCESSMODE_READ, MF_OPENMODE_FAIL_IF_NOT_EXIST, MF_FILEFLAGS_NONE, PCWSTR(long.as_ptr()))? };
        unsafe { f(stream.as_raw(), attrs.as_raw(), &mut out).ok()? };
    } else {
        let f: CreateReader = unsafe { std::mem::transmute(readwrite_proc(b"MFCreateSourceReaderFromURL\0")?) };
        let url = HSTRING::from(path.as_os_str());
        unsafe { f(PCWSTR(url.as_ptr()), attrs.as_raw(), &mut out).ok()? };
    }
    ensure!(!out.is_null(), "no reader");
    Ok(unsafe { IMFSourceReader::from_raw(out) })
}

fn create_writer(path: &Path, attrs: &IMFAttributes) -> Result<IMFSinkWriter> {
    let f: CreateWriter = unsafe { std::mem::transmute(readwrite_proc(b"MFCreateSinkWriterFromURL\0")?) };
    // (past 260 characters the writer finds the file in the `\\?\` form)
    let url = if past_max_path(path) { crate::wide::long_path(path) } else { crate::wide::wide(path) };
    let mut out: *mut c_void = std::ptr::null_mut();
    unsafe { f(PCWSTR(url.as_ptr()), std::ptr::null_mut(), attrs.as_raw(), &mut out).ok()? };
    ensure!(!out.is_null(), "no writer");
    Ok(unsafe { IMFSinkWriter::from_raw(out) })
}

// ---------------------------------------------------------------------------------------------------------------------------------
// small helpers
// ---------------------------------------------------------------------------------------------------------------------------------

const ALL_STREAMS: u32 = 0xFFFF_FFFE;
const ANY_STREAM: u32 = 0xFFFF_FFFE;
const FLAG_ERROR: u32 = 0x1;
const FLAG_END_OF_STREAM: u32 = 0x2;
const FLAG_STREAM_TICK: u32 = 0x100;

fn pack(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | lo as u64
}

fn unpack(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

/// What a media type says about a video.
#[derive(Clone, Copy, Debug)]
struct VideoInfo {
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
    /// Degrees the picture is to be turned clockwise to show upright (0 when not said).
    rotation: u32,
    /// The pixel's shape, as numerator and denominator (1:1 for square pixels).
    par: (u32, u32),
}

impl VideoInfo {
    fn fps(&self) -> f64 {
        self.fps_num as f64 / self.fps_den.max(1) as f64
    }

    /// The picture's size as it is SHOWN: a wide pixel (a DVD) makes the picture wider.
    fn shown(&self) -> (u32, u32) {
        let (n, d) = self.par;
        if n > d && d > 0 { ((self.width as u64 * n as u64 / d as u64) as u32, self.height) } else { (self.width, self.height) }
    }

    /// [`Self::shown`] turned the way the Source Reader gives the pictures: upright (a clip filmed sideways is taller than wide).
    fn upright(&self) -> (u32, u32) {
        let (w, h) = self.shown();
        if self.rotation == 90 || self.rotation == 270 { (h, w) } else { (w, h) }
    }
}

fn video_info(t: &IMFMediaType) -> Result<VideoInfo> {
    let (width, height) = unpack(unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE) }.context("the video has no size")?);
    ensure!(width > 0 && height > 0, "the video has no size");
    let (mut fps_num, mut fps_den) = unpack(unsafe { t.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or(0));
    if fps_num == 0 || fps_den == 0 {
        (fps_num, fps_den) = (30, 1);
    }
    let rotation = unsafe { t.GetUINT32(&MF_MT_VIDEO_ROTATION) }.unwrap_or(0) % 360;
    let par = unpack(unsafe { t.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO) }.unwrap_or(pack(1, 1)));
    Ok(VideoInfo { width, height, fps_num, fps_den, rotation, par })
}

/// Which stream of the reader is the first video and the first audio.
#[derive(Default, Clone, Copy)]
struct Streams {
    video: Option<u32>,
    audio: Option<u32>,
}

fn find_streams(reader: &IMFSourceReader) -> Streams {
    let mut s = Streams::default();
    for i in 0..64u32 {
        match unsafe { reader.GetNativeMediaType(i, 0) } {
            Ok(t) => {
                let major = unsafe { t.GetGUID(&MF_MT_MAJOR_TYPE) }.unwrap_or_default();
                if major == MFMediaType_Video && s.video.is_none() {
                    s.video = Some(i);
                } else if major == MFMediaType_Audio && s.audio.is_none() {
                    s.audio = Some(i);
                }
            }
            Err(e) if e.code() == MF_E_INVALIDSTREAMNUMBER => break,
            Err(_) => {}
        }
    }
    s
}

fn duration_100ns(reader: &IMFSourceReader) -> u64 {
    unsafe { reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) }
        .ok()
        .and_then(|v| u64::try_from(&v).ok())
        .unwrap_or(0)
}

/// Opens `source`. The reader does the colour conversion and the resizing itself (the "advanced video processing" of the Source
/// Reader), and keeps the decoders on the CPU: the samples come back as plain memory.
fn open(source: &Path) -> Result<(IMFSourceReader, Streams)> {
    startup();
    ensure!(source.is_file(), "{} is not a file", source.display());
    let attrs = attributes(4)?;
    unsafe {
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        attrs.SetUINT32(&MF_SOURCE_READER_DISABLE_DXVA, 1)?;
    }
    let reader = create_reader(source, &attrs).with_context(|| format!("Windows cannot open {} as a video", source.display()))?;
    let streams = find_streams(&reader);
    Ok((reader, streams))
}

/// Selects only the given streams of the reader.
fn select_only(reader: &IMFSourceReader, keep: &[u32]) -> Result<()> {
    unsafe {
        reader.SetStreamSelection(ALL_STREAMS, false)?;
        for &i in keep {
            reader.SetStreamSelection(i, true)?;
        }
    }
    Ok(())
}

/// A video type of `info`'s frame rate. The rate matters on the reader's side too: the Source Reader's video processor makes the
/// pictures come at the rate it is told, dropping the ones that are too many. So `info` must hold the rate they really come at.
fn video_type(subtype: &GUID, w: u32, h: u32, info: &VideoInfo) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pack(info.fps_num, info.fps_den))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        Ok(t)
    }
}

fn pcm_type(rate: u32, channels: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * channels * 2)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        Ok(t)
    }
}

/// The sound of the stream as the reader is set to give it: 16-bit PCM, in a rate and a channel count the encoders take.
#[derive(Clone, Copy, Debug)]
struct Pcm {
    rate: u32,
    channels: u32,
}

/// Sets the reader's audio stream to PCM that the AAC and MP3 encoders take (44.1 or 48 kHz, mono or stereo), or to the stream's own
/// rate and channels when Windows refuses that. `Err`: the sound cannot be decoded at all.
fn setup_audio(reader: &IMFSourceReader, idx: u32, max_channels: u32) -> Result<Pcm> {
    let native = unsafe { reader.GetNativeMediaType(idx, 0)? };
    let n_rate = unsafe { native.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }.unwrap_or(48_000).max(8_000);
    let n_ch = unsafe { native.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }.unwrap_or(2).max(1);
    let rate = if n_rate == 44_100 || n_rate == 48_000 { n_rate } else { 48_000 };
    let channels = n_ch.min(max_channels);
    let mut last = None;
    for (r, c) in [(rate, channels), (n_rate, channels), (n_rate, n_ch)] {
        match unsafe { reader.SetCurrentMediaType(idx, None, &pcm_type(r, c)?) } {
            Ok(()) => {
                // (what the reader really gives)
                let cur = unsafe { reader.GetCurrentMediaType(idx)? };
                let rate = unsafe { cur.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }.unwrap_or(r);
                let channels = unsafe { cur.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }.unwrap_or(c);
                return Ok(Pcm { rate, channels });
            }
            Err(e) => last = Some(e),
        }
    }
    Err(anyhow!("the sound of this video cannot be decoded by Windows: {}", last.map(|e| e.message()).unwrap_or_default()))
}

// ---------------------------------------------------------------------------------------------------------------------------------
// the entry point
// ---------------------------------------------------------------------------------------------------------------------------------

/// Does `job`: reads `job.source`, writes `job.dest` (an existing, empty file made by the caller). On an error the caller removes the
/// file. [`Stopped`] (downcast it) is the end the reporter asked for.
pub fn run(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    ensure!(job.source != job.dest, "a video cannot be converted onto itself");
    match job.target {
        VideoTarget::Mp4H264 | VideoTarget::Mp4Hevc | VideoTarget::Mp4Av1 => transcode(job, rep),
        VideoTarget::M4a => audio_m4a(job, rep),
        VideoTarget::Mp3 => audio_mp3(job, rep),
        VideoTarget::Wav => audio_wav(job, rep),
        VideoTarget::Gif => gif(job, rep),
        VideoTarget::FramePng | VideoTarget::FrameJpeg => frame(job, rep),
    }
}

fn check(rep: &mut dyn Reporter, done: f64) -> Result<()> {
    if rep.progress(done.clamp(0.0, 1.0)) { Ok(()) } else { Err(Stopped.into()) }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// the loop that carries samples from the reader to the writer
// ---------------------------------------------------------------------------------------------------------------------------------

struct Lane {
    reader_idx: u32,
    sink_idx: u32,
    video: bool,
    ended: bool,
    /// The pictures are turned and resized here rather than by the reader.
    reshape: Option<Reshape>,
    /// The pictures are encoded here rather than by the writer.
    encoder: Option<OwnEncoder>,
}

/// Turning and resizing pictures the reader gives at the video's own size.
struct Reshape {
    stride: usize,
    coded_height: usize,
    visible: (u32, u32),
    rotation: u32,
    to: (u32, u32),
}

impl Reshape {
    /// Sets `reader` to give NV12 pictures at the video's own size, and says how to make the wanted ones from them.
    fn at_native_size(reader: &IMFSourceReader, idx: u32, info: &VideoInfo, short_side: Option<u32>) -> Result<Reshape> {
        unsafe {
            let t = video_type(&MFVideoFormat_NV12, 1, 1, info)?;
            t.DeleteItem(&MF_MT_FRAME_SIZE)?;
            reader.SetCurrentMediaType(idx, None, &t).context("Windows cannot read this video's pictures")?;
            let now = reader.GetCurrentMediaType(idx)?;
            let (cw, ch) = unpack(now.GetUINT64(&MF_MT_FRAME_SIZE)?);
            let stride = now.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(cw) as i32;
            ensure!(stride > 0, "Windows gives this video's pictures upside down");
            // (a 1080p video is decoded into 1088 rows: the picture itself is the display aperture, which the file's own type names)
            let mut area = [0u8; std::mem::size_of::<MFVideoArea>()];
            let visible = match reader.GetNativeMediaType(idx, 0)?.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None) {
                Ok(()) => {
                    let a: MFVideoArea = std::ptr::read_unaligned(area.as_ptr().cast());
                    ((a.Area.cx as u32).min(cw), (a.Area.cy as u32).min(ch))
                }
                Err(_) => (cw, ch),
            };
            let shown = VideoInfo { width: visible.0, height: visible.1, ..*info };
            let (uw, uh) = shown.upright();
            let to = video::fit_short_side(uw, uh, short_side);
            Ok(Reshape { stride: stride as usize, coded_height: ch as usize, visible, rotation: info.rotation, to })
        }
    }

    fn apply(&self, sample: &IMFSample) -> Result<IMFSample> {
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut p, mut len) = (std::ptr::null_mut::<u8>(), 0u32);
            buffer.Lock(&mut p, None, Some(&mut len))?;
            let src = video::Nv12 {
                data: std::slice::from_raw_parts(p, len as usize),
                stride: self.stride,
                coded_height: self.coded_height,
                width: self.visible.0 as usize,
                height: self.visible.1 as usize,
            };
            let picture = video::reshape_nv12(&src, self.rotation, self.to.0 as usize, self.to.1 as usize);
            buffer.Unlock()?;
            let picture = picture.ok_or_else(|| anyhow!("Windows gave a picture of an unexpected size"))?;
            let out = MFCreateMemoryBuffer(picture.len() as u32)?;
            let mut to = std::ptr::null_mut::<u8>();
            out.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(picture.as_ptr(), to, picture.len());
            out.Unlock()?;
            out.SetCurrentLength(picture.len() as u32)?;
            let made = MFCreateSample()?;
            made.AddBuffer(&out)?;
            made.SetSampleTime(sample.GetSampleTime()?)?;
            made.SetSampleDuration(sample.GetSampleDuration().unwrap_or(0))?;
            Ok(made)
        }
    }
}

/// Says in `picture` how many bytes it holds, when the decoder did not. Windows' AV1 decoder fills its buffers and leaves their length
/// at 0, and the encoders refuse such a picture with E_INVALIDARG (0x80070057, issue 4334). Only pictures that Windows' processor had
/// to turn or resize on the way came with a length.
fn say_length(picture: &IMFSample) -> Result<()> {
    unsafe {
        if picture.GetTotalLength()? == 0 {
            for i in 0..picture.GetBufferCount()? {
                let buffer = picture.GetBufferByIndex(i)?;
                buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            }
        }
    }
    Ok(())
}

/// Whether the reader's processor, asked for `w` x `h` NV12, gives pictures with an all-zero colour plane (that is solid green, which
/// no real picture is). Looked at through a reader of its own.
fn colour_is_lost(source: &Path, w: u32, h: u32, info: &VideoInfo) -> bool {
    let look = || -> Option<bool> {
        let (reader, streams) = open(source).ok()?;
        let vidx = streams.video?;
        select_only(&reader, &[vidx]).ok()?;
        unsafe { reader.SetCurrentMediaType(vidx, None, &video_type(&MFVideoFormat_NV12, w, h, info).ok()?) }.ok()?;
        for _ in 0..16 {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            unsafe { reader.ReadSample(vidx, 0, None, Some(&mut flags), None, Some(&mut sample)) }.ok()?;
            if flags & (FLAG_ERROR | FLAG_END_OF_STREAM) != 0 {
                return None;
            }
            if let Some(s) = sample {
                unsafe {
                    let buffer = s.ConvertToContiguousBuffer().ok()?;
                    let (mut p, mut len) = (std::ptr::null_mut::<u8>(), 0u32);
                    buffer.Lock(&mut p, None, Some(&mut len)).ok()?;
                    let data = std::slice::from_raw_parts(p, len as usize);
                    // the colour plane is the last third
                    let lost = data[data.len() / 3 * 2..].iter().all(|&b| b == 0);
                    buffer.Unlock().ok()?;
                    return Some(lost);
                }
            }
        }
        None
    };
    look() == Some(true)
}

/// An encoder of the graphics card run by us instead of by the Sink Writer, for Intel's AV1 one. That gives every frame wrapped as IVF,
/// and the Sink Writer hands it to the MP4 file like that: there the wrapping is read as AV1, and what comes of it is chance (the file
/// is refused at its end with 0xC00D4A45, or one is made that nothing can play). Issue 7741.
struct OwnEncoder {
    activate: IMFActivate,
    encoder: IMFTransform,
    events: IMFMediaEventGenerator,
    /// The pictures the encoder has asked for and not got.
    wanted: u32,
    /// Whether its output is IVF; not known before the first piece.
    ivf: Option<bool>,
}

impl OwnEncoder {
    /// The encoder the Sink Writer chose for its stream `sink`, when it is one whose output has to be unwrapped: its class.
    fn needed(writer: &IMFSinkWriter, sink: u32) -> Option<GUID> {
        let writer: IMFSinkWriterEx = writer.cast().ok()?;
        for i in 0.. {
            let (mut category, mut transform) = (GUID::zeroed(), None);
            unsafe { writer.GetTransformForStream(sink, i, Some(&mut category), &mut transform) }.ok()?;
            if category == MFT_CATEGORY_VIDEO_ENCODER {
                let about = unsafe { transform?.GetAttributes() }.ok()?;
                let mut vendor = [0u16; 32];
                unsafe { about.GetString(&MFT_ENUM_HARDWARE_VENDOR_ID_Attribute, &mut vendor, None) }.ok()?;
                let intel = String::from_utf16_lossy(&vendor).starts_with("VEN_8086");
                return if intel { unsafe { about.GetGUID(&MFT_TRANSFORM_CLSID_Attribute) }.ok() } else { None };
            }
        }
        None
    }

    /// Starts the encoder of class `clsid`, from pictures of type `from` to video of type `to`.
    fn start(clsid: GUID, from: &IMFMediaType, to: &IMFMediaType) -> Result<OwnEncoder> {
        let activate = list_encoders(MFT_CATEGORY_VIDEO_ENCODER, MFMediaType_Video, MFVideoFormat_AV1)
            .into_iter()
            .find(|a| unsafe { a.GetGUID(&MFT_TRANSFORM_CLSID_Attribute) }.is_ok_and(|c| c == clsid))
            .ok_or_else(|| anyhow!("the encoder is gone"))?;
        unsafe {
            let encoder: IMFTransform = activate.ActivateObject()?;
            encoder.GetAttributes()?.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            // (without it Intel's encoder now and then never returns from being given its first pictures: 3 of 10 runs, none of 110 with
            // it, at the same quality and size)
            if let Ok(settings) = encoder.cast::<ICodecAPI>() {
                let _ = settings.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
            }
            encoder.SetOutputType(0, to, 0)?;
            encoder.SetInputType(0, from, 0)?;
            encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let events = encoder.cast()?;
            Ok(OwnEncoder { activate, encoder, events, wanted: 0, ivf: None })
        }
    }

    /// Gives the encoder a picture once it asks for one, and `write` the frames that are ready by then.
    fn encode(&mut self, picture: &IMFSample, mut write: impl FnMut(&IMFSample) -> Result<()>) -> Result<()> {
        while self.wanted == 0 {
            self.step(&mut write)?;
        }
        self.wanted -= 1;
        Ok(unsafe { self.encoder.ProcessInput(0, picture, 0)? })
    }

    /// Gives `write` the frames the encoder still holds: there are no more pictures.
    fn finish(&mut self, mut write: impl FnMut(&IMFSample) -> Result<()>) -> Result<()> {
        unsafe {
            self.encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.encoder.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        }
        while !self.step(&mut write)? {}
        Ok(())
    }

    /// Waits for the encoder's next event and does what it is about. `true` when the encoder has given everything it had. (A driver that
    /// never says another word is ended by the caller of this process, see rf-app `convert_video`.)
    fn step(&mut self, write: &mut impl FnMut(&IMFSample) -> Result<()>) -> Result<bool> {
        let kind = unsafe {
            let event = self.events.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0))?;
            event.GetStatus()?.ok()?;
            MF_EVENT_TYPE(event.GetType()? as i32)
        };
        if kind == METransformNeedInput {
            self.wanted += 1;
        } else if kind == METransformHaveOutput {
            let mut out = [MFT_OUTPUT_DATA_BUFFER::default()];
            let mut status = 0u32;
            let done = unsafe { self.encoder.ProcessOutput(0, &mut out, &mut status) };
            let [out] = out;
            drop(std::mem::ManuallyDrop::into_inner(out.pEvents));
            let sample = std::mem::ManuallyDrop::into_inner(out.pSample);
            done?;
            write(&self.plain(sample.ok_or_else(|| anyhow!("the encoder gave no frame"))?)?)?;
        }
        Ok(kind == METransformDrainComplete)
    }

    /// The frame without its IVF wrapping, if it has one.
    fn plain(&mut self, sample: IMFSample) -> Result<IMFSample> {
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut p, mut len) = (std::ptr::null_mut::<u8>(), 0u32);
            buffer.Lock(&mut p, None, Some(&mut len))?;
            let piece = if p.is_null() { &[][..] } else { std::slice::from_raw_parts(p, len as usize) };
            let made = if *self.ivf.get_or_insert_with(|| video::is_ivf(piece)) {
                video::ivf_frame(piece).ok_or_else(|| anyhow!("the encoder gave a frame of an unexpected form")).and_then(memory_buffer).map(Some)
            } else {
                Ok(None)
            };
            buffer.Unlock()?;
            let Some(frame) = made? else { return Ok(sample) };
            let out = MFCreateSample()?;
            // (its time, its length and whether it is a key frame stay)
            sample.CopyAllItems(&out)?;
            out.SetSampleTime(sample.GetSampleTime()?)?;
            out.SetSampleDuration(sample.GetSampleDuration().unwrap_or(0))?;
            out.AddBuffer(&frame)?;
            Ok(out)
        }
    }
}

impl Drop for OwnEncoder {
    fn drop(&mut self) {
        let _ = unsafe { self.activate.ShutdownObject() };
    }
}

fn memory_buffer(data: &[u8]) -> Result<IMFMediaBuffer> {
    unsafe {
        let out = MFCreateMemoryBuffer(data.len() as u32)?;
        let mut to = std::ptr::null_mut::<u8>();
        out.Lock(&mut to, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
        out.Unlock()?;
        out.SetCurrentLength(data.len() as u32)?;
        Ok(out)
    }
}

fn pump(reader: &IMFSourceReader, writer: &IMFSinkWriter, lanes: &mut [Lane], duration: u64, rep: &mut dyn Reporter) -> Result<()> {
    while lanes.iter().any(|l| !l.ended) {
        let (mut actual, mut flags, mut ts) = (0u32, 0u32, 0i64);
        let mut sample: Option<IMFSample> = None;
        unsafe { reader.ReadSample(ANY_STREAM, 0, Some(&mut actual), Some(&mut flags), Some(&mut ts), Some(&mut sample))? };
        ensure!(flags & FLAG_ERROR == 0, "Windows could not read the video to its end");
        let Some(lane) = lanes.iter_mut().find(|l| l.reader_idx == actual) else {
            // (a stream that was not asked for: nothing to do, and no sample to keep)
            continue;
        };
        if flags & FLAG_END_OF_STREAM != 0 {
            lane.ended = true;
            if let Some(e) = &mut lane.encoder {
                let sink = lane.sink_idx;
                e.finish(|frame| Ok(unsafe { writer.WriteSample(sink, frame)? })).context(REFUSED)?;
            }
            unsafe { writer.NotifyEndOfSegment(lane.sink_idx)? };
            continue;
        }
        // (our own encoder's frames come later than the pictures: a tick now would be out of their order, and their times show the gap)
        if flags & FLAG_STREAM_TICK != 0 && lane.encoder.is_none() {
            unsafe { writer.SendStreamTick(lane.sink_idx, ts)? };
        }
        if let Some(mut s) = sample {
            if lane.video {
                say_length(&s)?;
            }
            if let Some(r) = &lane.reshape {
                s = r.apply(&s)?;
            }
            let sink = lane.sink_idx;
            match &mut lane.encoder {
                Some(e) => e.encode(&s, |frame| Ok(unsafe { writer.WriteSample(sink, frame)? })).context(REFUSED)?,
                None => unsafe { writer.WriteSample(sink, &s).context(REFUSED)? },
            }
            if lane.video || lanes.len() == 1 {
                if duration > 0 {
                    check(rep, ts.max(0) as f64 / duration as f64 * 0.98)?;
                } else {
                    check(rep, 0.0)?;
                }
            }
        }
    }
    Ok(())
}

const REFUSED: &str = "Windows' encoder refused a picture or a piece of sound";

fn finish(writer: &IMFSinkWriter, rep: &mut dyn Reporter) -> Result<()> {
    check(rep, 0.98)?;
    unsafe { writer.Finalize().context("Windows could not finish the file")? };
    check(rep, 1.0)
}

fn writer_attributes(container: &GUID, hardware: bool) -> Result<IMFAttributes> {
    let a = attributes(4)?;
    unsafe {
        a.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, container)?;
        // the graphics card's encoder when there is one (the Sink Writer picks a software one itself otherwise)
        a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, hardware as u32)?;
        a.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
    }
    Ok(a)
}

// ---------------------------------------------------------------------------------------------------------------------------------
// video to MP4
// ---------------------------------------------------------------------------------------------------------------------------------

/// Names a video codec whose Windows decoder is often missing (HEVC/AV1/VP9) from `MF_MT_SUBTYPE` (issue 7133).
fn optional_decoder_name(subtype: &GUID) -> Option<&'static str> {
    if *subtype == MFVideoFormat_HEVC || *subtype == MFVideoFormat_HEVC_ES {
        return Some("HEVC");
    }
    if *subtype == MFVideoFormat_AV1 {
        return Some("AV1");
    }
    if *subtype == MFVideoFormat_VP90 {
        return Some("VP9");
    }
    None
}

/// Gives a clearer message when `SetCurrentMediaType` rejects a codec that has no working Windows decoder (issue 7133).
fn decode_error_context(subtype: Option<&GUID>, fallback: &'static str) -> String {
    match subtype.and_then(optional_decoder_name) {
        Some(name) => format!("Windows cannot decode this {name} video (the {name} Video Extensions may be missing)"),
        None => fallback.to_string(),
    }
}

fn transcode(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    let hevc = job.target == VideoTarget::Mp4Hevc;
    let av1 = job.target == VideoTarget::Mp4Av1;
    let (reader, streams) = open(&job.source)?;
    let vidx = streams.video.ok_or_else(|| anyhow!("this file has no picture"))?;
    let native = unsafe { reader.GetNativeMediaType(vidx, 0)? };
    let info = real_rate(&job.source, video_info(&native)?);
    let duration = duration_100ns(&reader);
    let (sw, sh) = info.upright();
    let (mut w, mut h) = video::fit_short_side(sw, sh, job.options.short_side);
    let fps = info.fps();

    // the sound: taken along when Windows can decode it, said when not
    let mut audio = None;
    if let Some(aidx) = streams.audio {
        match select_only(&reader, &[vidx, aidx]).and_then(|_| setup_audio(&reader, aidx, 2)) {
            Ok(pcm) => audio = Some((aidx, pcm)),
            Err(e) => rep.note(&format!("the video is made without its sound: {e:#}")),
        }
    }
    if audio.is_none() {
        select_only(&reader, &[vidx])?;
    }
    let subtype = unsafe { native.GetGUID(&MF_MT_SUBTYPE) }.ok();
    unsafe { reader.SetCurrentMediaType(vidx, None, &video_type(&MFVideoFormat_NV12, w, h, &info)?) }
        .with_context(|| decode_error_context(subtype.as_ref(), "Windows cannot change this video's size and colours for the encoder"))?;
    // (10-bit video turned or resized by the processor comes without its colour: issue 3479)
    let mut reshape = None;
    if colour_is_lost(&job.source, w, h, &info) {
        let r = Reshape::at_native_size(&reader, vidx, &info, job.options.short_side)?;
        (w, h) = (r.to.0, r.to.1);
        reshape = Some(r);
    }

    let mut writer = create_writer(&job.dest, &writer_attributes(&MFTranscodeContainerType_MPEG4, true)?)?;
    let share = if av1 {
        video::AV1_SHARE
    } else if hevc {
        video::HEVC_SHARE
    } else {
        1.0
    };
    let bitrate = video::video_bitrate_share(w, h, fps, job.options.quality, share);
    let mut lanes = Vec::new();
    unsafe {
        let out = video_type(if av1 { &MFVideoFormat_AV1 } else if hevc { &MFVideoFormat_HEVC } else { &MFVideoFormat_H264 }, w, h, &info)?;
        out.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
        if !hevc && !av1 {
            // (High profile: what a phone or a TV plays, and what the encoders do best)
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, 100)?;
        }
        let mut sink_v = writer.AddStream(&out)?;
        let pictures = video_type(&MFVideoFormat_NV12, w, h, &info)?;
        writer
            .SetInputMediaType(sink_v, &pictures, None)
            .with_context(|| if av1 { "this PC's AV1 encoder does not take this video" } else if hevc { "this PC's HEVC encoder does not take this video" } else { "Windows' H.264 encoder does not take this video" })?;
        let mut encoder = None;
        if let Some(clsid) = OwnEncoder::needed(&writer, sink_v).filter(|_| av1) {
            // (a new writer, which gets the finished frames: the first one is let go of before, with its file and its encoder)
            drop(writer);
            encoder = Some(OwnEncoder::start(clsid, &pictures, &out).context("this PC's AV1 encoder does not take this video")?);
            writer = create_writer(&job.dest, &writer_attributes(&MFTranscodeContainerType_MPEG4, true)?)?;
            sink_v = writer.AddStream(&out)?;
            writer.SetInputMediaType(sink_v, &out, None)?;
        }
        lanes.push(Lane { reader_idx: vidx, sink_idx: sink_v, video: true, ended: false, reshape: reshape.take(), encoder });
        if let Some((aidx, pcm)) = audio {
            let sink_a = writer.AddStream(&aac_type(pcm, job.options.quality)?)?;
            writer.SetInputMediaType(sink_a, &pcm_type(pcm.rate, pcm.channels)?, None).context("Windows' AAC encoder does not take this sound")?;
            lanes.push(Lane { reader_idx: aidx, sink_idx: sink_a, video: false, ended: false, reshape: None, encoder: None });
        }
        writer.BeginWriting().context("Windows' encoder would not start")?;
    }
    check(rep, 0.0)?;
    pump(&reader, &writer, &mut lanes, duration, rep)?;
    finish(&writer, rep)
}

/// `info` with the frame rate the pictures really come at, when the file's own statement is far from it (see
/// `rf_convert::video::rate_from_times`: an MKV through Windows' source says 15 for a 30 pictures-a-second video, and the reader and
/// the encoder then drop every other picture to meet the 15).
fn real_rate(source: &Path, mut info: VideoInfo) -> VideoInfo {
    if let Some(real) = measure_rate(source) {
        if (real - info.fps()).abs() > info.fps() * 0.03 {
            (info.fps_num, info.fps_den) = video::nice_rate(real);
        }
    }
    info
}

/// The times of the first 24 pictures of the video, looked at through a reader of its own, as a frame rate.
fn measure_rate(source: &Path) -> Option<f64> {
    let (reader, streams) = open(source).ok()?;
    let vidx = streams.video?;
    select_only(&reader, &[vidx]).ok()?;
    let mut times = Vec::new();
    while times.len() < 24 {
        let (mut flags, mut ts) = (0u32, 0i64);
        let mut sample: Option<IMFSample> = None;
        unsafe { reader.ReadSample(vidx, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample)) }.ok()?;
        if flags & (FLAG_ERROR | FLAG_END_OF_STREAM) != 0 {
            break;
        }
        if sample.is_some() {
            times.push(ts);
        }
    }
    video::rate_from_times(&times)
}

fn aac_type(pcm: Pcm, quality: video::VideoQuality) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, pcm.rate)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, pcm.channels)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, video::aac_bytes_per_sec(quality))?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 1)?;
        t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        t.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
        Ok(t)
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------
// the sound alone
// ---------------------------------------------------------------------------------------------------------------------------------

fn audio_m4a(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    let (reader, streams) = open(&job.source)?;
    let aidx = streams.audio.ok_or_else(|| anyhow!("this video has no sound"))?;
    let duration = duration_100ns(&reader);
    select_only(&reader, &[aidx])?;
    let pcm = setup_audio(&reader, aidx, 2)?;
    // (an encoder for sound only is a CPU one)
    let writer = create_writer(&job.dest, &writer_attributes(&MFTranscodeContainerType_MPEG4, false)?)?;
    let sink = unsafe {
        let sink = writer.AddStream(&aac_type(pcm, job.options.quality)?)?;
        writer.SetInputMediaType(sink, &pcm_type(pcm.rate, pcm.channels)?, None).context("Windows' AAC encoder does not take this sound")?;
        writer.BeginWriting().context("Windows' encoder would not start")?;
        sink
    };
    check(rep, 0.0)?;
    let mut lanes = [Lane { reader_idx: aidx, sink_idx: sink, video: false, ended: false, reshape: None, encoder: None }];
    pump(&reader, &writer, &mut lanes, duration, rep)?;
    finish(&writer, rep)
}

/// The sound as an MP3 file, by our own encoder (not every Windows has one).
fn audio_mp3(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    let (reader, streams) = open(&job.source)?;
    let aidx = streams.audio.ok_or_else(|| anyhow!("this video has no sound"))?;
    let duration = duration_100ns(&reader);
    select_only(&reader, &[aidx])?;
    let pcm = setup_audio(&reader, aidx, 2)?;
    let file = std::fs::OpenOptions::new().write(true).truncate(true).open(&job.dest)?;
    let mut sink = Mp3Sink::new(std::io::BufWriter::new(file), pcm.rate, pcm.channels as u16, video::mp3_kbps(job.options.quality))?;
    let mut samples = Vec::new();
    read_pcm(&reader, aidx, duration, rep, |bytes| {
        samples.clear();
        samples.extend(bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b) as f32 / 32768.0));
        sink.write(&samples)
    })?;
    Box::new(sink).finish()?;
    check(rep, 1.0)
}

/// Reads the sound of stream `aidx` to its end, set to 16-bit PCM by [`setup_audio`], and gives it to `take` as it comes.
fn read_pcm(reader: &IMFSourceReader, aidx: u32, duration: u64, rep: &mut dyn Reporter, mut take: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    check(rep, 0.0)?;
    loop {
        let (mut flags, mut ts) = (0u32, 0i64);
        let mut sample: Option<IMFSample> = None;
        unsafe { reader.ReadSample(aidx, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))? };
        ensure!(flags & FLAG_ERROR == 0, "Windows could not read the sound to its end");
        if let Some(s) = sample {
            let buf = unsafe { s.ConvertToContiguousBuffer()? };
            let (mut p, mut len) = (std::ptr::null_mut::<u8>(), 0u32);
            unsafe { buf.Lock(&mut p, None, Some(&mut len))? };
            let r = if p.is_null() { Ok(()) } else { take(unsafe { std::slice::from_raw_parts(p, len as usize) }) };
            unsafe { buf.Unlock()? };
            r?;
            if duration > 0 {
                check(rep, ts.max(0) as f64 / duration as f64 * 0.98)?;
            }
        }
        if flags & FLAG_END_OF_STREAM != 0 {
            return Ok(());
        }
    }
}

/// The sound as a WAV file of 16-bit PCM, written by us (Windows has no WAV writer in the Sink Writer's reach, and the format is a
/// header and the samples).
fn audio_wav(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    let (reader, streams) = open(&job.source)?;
    let aidx = streams.audio.ok_or_else(|| anyhow!("this video has no sound"))?;
    let duration = duration_100ns(&reader);
    select_only(&reader, &[aidx])?;
    let pcm = setup_audio(&reader, aidx, 2)?;
    let file = std::fs::OpenOptions::new().write(true).truncate(true).open(&job.dest)?;
    let mut out = std::io::BufWriter::with_capacity(1 << 20, file);
    out.write_all(&wav_header(pcm.rate, pcm.channels, 0))?;
    let mut bytes: u64 = 0;
    read_pcm(&reader, aidx, duration, rep, |data| {
        out.write_all(data)?;
        bytes += data.len() as u64;
        // (a WAV file counts its data in 32 bits)
        ensure!(bytes < u32::MAX as u64 - 64, "the sound is too long for a WAV file (4 GB)");
        Ok(())
    })?;
    out.flush()?;
    let mut file = out.into_inner().map_err(|e| e.into_error())?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&wav_header(pcm.rate, pcm.channels, bytes as u32))?;
    file.flush()?;
    check(rep, 1.0)
}

/// The 44 bytes that begin a WAV file of 16-bit PCM holding `data` bytes of samples.
pub fn wav_header(rate: u32, channels: u32, data: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    let block = (channels * 2) as u16;
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&data.saturating_add(36).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&(channels as u16).to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * block as u32).to_le_bytes());
    h[32..34].copy_from_slice(&block.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

// ---------------------------------------------------------------------------------------------------------------------------------
// pictures out of the video: one frame, and the animated GIF
// ---------------------------------------------------------------------------------------------------------------------------------

/// A reader that gives the video's frames as RGB32 at `w` x `h` (what the Source Reader makes of them), and how to take them apart.
struct Frames {
    reader: IMFSourceReader,
    vidx: u32,
    info: VideoInfo,
    duration: u64,
    width: u32,
    height: u32,
    /// Whether the rows are stored bottom-up (the way RGB is by default in Media Foundation).
    bottom_up: bool,
}

/// `size` decides the picture's size from the shown size of the video.
fn open_frames(source: &Path, size: impl Fn(u32, u32) -> (u32, u32)) -> Result<Frames> {
    let (reader, streams) = open(source)?;
    let vidx = streams.video.ok_or_else(|| anyhow!("this file has no picture"))?;
    let native = unsafe { reader.GetNativeMediaType(vidx, 0)? };
    let info = real_rate(source, video_info(&native)?);
    let duration = duration_100ns(&reader);
    select_only(&reader, &[vidx])?;
    let (sw, sh) = info.upright();
    // (Measured on Windows 11 with a clip carrying a 90 degree "turn it upright" note: the Source Reader's video processor turns the
    // pictures upright by itself, so the size asked for is the upright one and nothing is turned here or noted again in an MP4.)
    let (w, h) = size(sw, sh);
    let subtype = unsafe { native.GetGUID(&MF_MT_SUBTYPE) }.ok();
    unsafe { reader.SetCurrentMediaType(vidx, None, &video_type(&MFVideoFormat_RGB32, w, h, &info)?) }
        .with_context(|| decode_error_context(subtype.as_ref(), "Windows cannot give this video's pictures as colours"))?;
    let cur = unsafe { reader.GetCurrentMediaType(vidx)? };
    let (width, height) = unpack(unsafe { cur.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(pack(w, h)));
    // (measured on Windows 11 with a picture that has a clock in its top corner: the reader's RGB32 comes top-down and says no stride;
    // it is bottom-up only when it says a negative one)
    let bottom_up = unsafe { cur.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.is_ok_and(|s| (s as i32) < 0);
    Ok(Frames { reader, vidx, info, duration, width, height, bottom_up })
}

impl Frames {
    /// The sample's picture as upright RGBA: `(width, height, pixels)`.
    fn rgba(&self, sample: &IMFSample) -> Result<(u32, u32, Vec<u8>)> {
        let (w, h) = (self.width as usize, self.height as usize);
        let buf = unsafe { sample.ConvertToContiguousBuffer()? };
        let (mut p, mut len) = (std::ptr::null_mut::<u8>(), 0u32);
        unsafe { buf.Lock(&mut p, None, Some(&mut len))? };
        let result = (|| {
            ensure!(!p.is_null() && len as usize >= w * h * 4, "a picture of the video came back too short");
            let src = unsafe { std::slice::from_raw_parts(p, w * h * 4) };
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                let from = if self.bottom_up { h - 1 - y } else { y };
                let (s, d) = (&src[from * w * 4..(from + 1) * w * 4], &mut out[y * w * 4..(y + 1) * w * 4]);
                for (sp, dp) in s.chunks_exact(4).zip(d.chunks_exact_mut(4)) {
                    // (BGRX to RGBA, solid)
                    dp.copy_from_slice(&[sp[2], sp[1], sp[0], 255]);
                }
            }
            Ok(out)
        })();
        unsafe { buf.Unlock()? };
        let pixels = result?;
        Ok((self.width, self.height, pixels))
    }

    /// The next sample of the video: `(time, sample)`, `None` at its end.
    fn next(&self) -> Result<Option<(i64, IMFSample)>> {
        loop {
            let (mut flags, mut ts) = (0u32, 0i64);
            let mut sample: Option<IMFSample> = None;
            unsafe { self.reader.ReadSample(self.vidx, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))? };
            ensure!(flags & FLAG_ERROR == 0, "Windows could not read the video");
            if let Some(s) = sample {
                return Ok(Some((ts, s)));
            }
            if flags & FLAG_END_OF_STREAM != 0 {
                return Ok(None);
            }
        }
    }
}

fn frame(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    let limit = job.options.short_side;
    // (the picture keeps the video's own size unless a size was asked for: no evening-out for a still)
    let frames = open_frames(&job.source, |w, h| match limit {
        Some(l) if l >= 2 && l < w.min(h) => video::fit_short_side(w, h, limit),
        _ => (w, h),
    })?;
    check(rep, 0.0)?;
    let target = (job.options.at_secs.max(0.0) * 1e7) as i64;
    // a time past the end gives the last picture
    let target = if frames.duration > 0 { target.min(frames.duration as i64) } else { target };
    if target > 0 {
        // (the reader goes to the key picture before the time; the loop below reads on to the time)
        let pos = PROPVARIANT::from(target);
        unsafe { frames.reader.SetCurrentPosition(&GUID::zeroed(), &pos)? };
    }
    let mut last = None;
    let mut found = None;
    // (a long GOP takes some hundreds of pictures from its key picture; this stops a file that never ends)
    for _ in 0..50_000 {
        match frames.next()? {
            Some((ts, s)) => {
                if ts >= target.saturating_sub(10_000) {
                    found = Some(s);
                    break;
                }
                last = Some(s);
            }
            None => break,
        }
    }
    let sample = found.or(last).ok_or_else(|| anyhow!("the video has no picture at that time"))?;
    check(rep, 0.5)?;
    let (w, h, rgba) = frames.rgba(&sample)?;
    let format = if job.target == VideoTarget::FrameJpeg { rf_convert::PictureFormat::Jpeg } else { rf_convert::PictureFormat::Png };
    let options = rf_convert::PictureOptions { quality: job.options.quality.jpeg_quality(), max_side: None, ..Default::default() };
    let bytes = rf_convert::encode_picture(rf_convert::Picture { width: w, height: h, rgba: &rgba }, format, &options)?;
    std::fs::write(&job.dest, bytes)?;
    check(rep, 1.0)
}

fn gif(job: &VideoJob, rep: &mut dyn Reporter) -> Result<()> {
    let side = job.options.gif_side;
    let frames = open_frames(&job.source, |w, h| video::fit_long_side(w, h, side))?;
    let secs = frames.duration as f64 / 1e7;
    let fps = video::gif_fps(job.options.fps, secs);
    let step = 1e7 / fps;
    let (w, h) = (frames.width, frames.height);
    let file = std::fs::OpenOptions::new().write(true).truncate(true).open(&job.dest)?;
    let mut gif = GifWriter::new(std::io::BufWriter::new(file), w, h)?;
    check(rep, 0.0)?;
    let mut base: Option<i64> = None;
    let mut next_cell = 0u64;
    // the frame waiting for the next one, to know how long it is shown: (its cell, pixels)
    let mut pending: Option<(u64, Vec<u8>)> = None;
    let cs = |n: u64| (100.0 * n as f64 / fps).round() as u64;
    while let Some((ts, sample)) = frames.next()? {
        let base = *base.get_or_insert(ts);
        let cell = ((ts - base).max(0) as f64 / step).floor() as u64;
        if cell < next_cell {
            continue;
        }
        let (fw, fh, pixels) = frames.rgba(&sample)?;
        ensure!((fw, fh) == (w, h), "the video changed its size in the middle");
        if let Some((prev_cell, mut prev)) = pending.take() {
            gif.push(&mut prev, (cs(cell) - cs(prev_cell)).clamp(2, 65_535) as u16)?;
        }
        pending = Some((cell, pixels));
        next_cell = cell + 1;
        if frames.duration > 0 {
            check(rep, (ts - base) as f64 / frames.duration as f64 * 0.98)?;
        }
    }
    if let Some((cell, mut last)) = pending {
        gif.push(&mut last, video::gif_delay(cell, fps))?;
    }
    ensure!(gif.frames() > 0, "the video has no pictures");
    let mut out = gif.finish()?;
    out.flush()?;
    check(rep, 1.0)
}

// ---------------------------------------------------------------------------------------------------------------------------------
// what this PC can encode
// ---------------------------------------------------------------------------------------------------------------------------------

/// The encoders of `category` for `subtype` Windows lists on this PC.
fn list_encoders(category: GUID, major: GUID, subtype: GUID) -> Vec<IMFActivate> {
    startup();
    let output = MFT_REGISTER_TYPE_INFO { guidMajorType: major, guidSubtype: subtype };
    let flags = MFT_ENUM_FLAG(MFT_ENUM_FLAG_SYNCMFT.0 | MFT_ENUM_FLAG_ASYNCMFT.0 | MFT_ENUM_FLAG_HARDWARE.0 | MFT_ENUM_FLAG_LOCALMFT.0);
    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut n = 0u32;
    let ok = unsafe { MFTEnumEx(category, flags, None, Some(&output), &mut list, &mut n) }.is_ok();
    let mut found = Vec::new();
    if !list.is_null() {
        // (each entry is ours to release; taking it out makes it so)
        found.extend((0..n as usize).filter_map(|i| unsafe { std::ptr::read(list.add(i)) }));
        unsafe { CoTaskMemFree(Some(list as *const c_void)) };
    }
    if ok { found } else { Vec::new() }
}

/// Whether Windows lists an encoder of `category` for `subtype` on this PC.
fn encoder_listed(category: GUID, major: GUID, subtype: GUID) -> bool {
    !list_encoders(category, major, subtype).is_empty()
}

/// The encoders this PC has that not every PC has: HEVC video (the graphics card's, or the HEVC Video Extensions') and AV1 video (a
/// recent graphics card's).
/// Asks the system (some tens of milliseconds the first time): call it off the interface thread, or use [`encoders_cached`].
pub fn encoders() -> rf_convert::Encoders {
    rf_convert::Encoders {
        hevc: encoder_listed(MFT_CATEGORY_VIDEO_ENCODER, MFMediaType_Video, MFVideoFormat_HEVC),
        av1: encoder_listed(MFT_CATEGORY_VIDEO_ENCODER, MFMediaType_Video, MFVideoFormat_AV1),
    }
}

/// [`encoders`] without waiting: the answer once known, none until then. The first call starts the asking on a thread of its own, so
/// the app calls this once soon after it starts: a menu that asks first is built without its HEVC and AV1 entries.
pub fn encoders_cached() -> rf_convert::Encoders {
    static ANSWER: OnceLock<rf_convert::Encoders> = OnceLock::new();
    static ASKED: Once = Once::new();
    if let Some(a) = ANSWER.get() {
        return *a;
    }
    ASKED.call_once(|| {
        let _ = std::thread::Builder::new().name("rf-encoder-probe".into()).spawn(|| {
            let _ = ANSWER.set(encoders());
        });
    });
    rf_convert::Encoders::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_header_counts_its_bytes() {
        let h = wav_header(48_000, 2, 1000);
        assert_eq!(&h[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(h[4..8].try_into().unwrap()), 1036);
        assert_eq!(u32::from_le_bytes(h[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u32::from_le_bytes(h[28..32].try_into().unwrap()), 192_000, "bytes a second");
        assert_eq!(u16::from_le_bytes(h[32..34].try_into().unwrap()), 4, "bytes a sample frame");
        assert_eq!(u32::from_le_bytes(h[40..44].try_into().unwrap()), 1000);
    }

    #[test]
    fn the_pcs_encoders_are_listed() {
        let e = encoders();
        println!("encoders on this PC: {e:?}");
    }

    #[test]
    fn a_size_packs_and_unpacks() {
        assert_eq!(unpack(pack(1920, 1080)), (1920, 1080));
        let info = VideoInfo { width: 720, height: 480, fps_num: 30000, fps_den: 1001, rotation: 0, par: (32, 27) };
        assert_eq!(info.shown(), (853, 480), "a DVD's wide pixels make the shown picture wider");
        assert!((info.fps() - 29.97).abs() < 0.01);
    }

    /// Issue 4334: a picture as Windows' AV1 decoder gives it, with a length of 0.
    #[test]
    fn a_picture_without_a_length_gets_its_own() {
        startup();
        unsafe {
            let buffer = MFCreate2DMediaBuffer(64, 48, u32::from_le_bytes(*b"NV12"), false).unwrap();
            buffer.SetCurrentLength(0).unwrap();
            let picture = MFCreateSample().unwrap();
            picture.AddBuffer(&buffer).unwrap();
            assert_eq!(picture.GetTotalLength().unwrap(), 0);
            say_length(&picture).unwrap();
            assert_eq!(picture.GetTotalLength().unwrap(), 64 * 48 * 3 / 2);
            buffer.SetCurrentLength(100).unwrap();
            say_length(&picture).unwrap();
            assert_eq!(picture.GetTotalLength().unwrap(), 100, "a length that is said is left alone");
        }
    }

    /// A live probe, off unless `RF_VIDEO_SAMPLES` names a folder of videos: every one is converted to every target into
    /// `RF_VIDEO_OUT` (a folder of its own), and what happened is printed (`--nocapture`).
    #[test]
    fn live_probe_on_a_folder_of_samples() {
        let (Some(src), Some(out)) = (std::env::var_os("RF_VIDEO_SAMPLES"), std::env::var_os("RF_VIDEO_OUT")) else { return };
        let out = std::path::PathBuf::from(out);
        std::fs::create_dir_all(&out).unwrap();
        struct Print;
        impl Reporter for Print {
            fn progress(&mut self, _: f64) -> bool {
                true
            }
            fn note(&mut self, what: &str) {
                println!("  note: {what}");
            }
        }
        let only = std::env::var("RF_VIDEO_TARGETS").unwrap_or_default();
        let mut failures = 0;
        for entry in std::fs::read_dir(src).unwrap().flatten() {
            let path = entry.path();
            if !rf_convert::is_video(&rf_convert::ext_of(&path)) {
                continue;
            }
            for target in VideoTarget::ALL {
                if !only.is_empty() && !only.split(',').any(|k| k == target.key()) {
                    continue;
                }
                let dest = rf_convert::video::reserve_new(&out, &format!("{}.{}", path.file_name().unwrap().to_string_lossy(), target.ext())).unwrap();
                let opts = VideoOptions { at_secs: 1.0, ..VideoOptions::default() };
                let t0 = std::time::Instant::now();
                let r = run(&VideoJob { source: path.clone(), dest: dest.clone(), target, options: opts }, &mut Print);
                match r {
                    Ok(()) => println!("OK   {} -> {} ({} bytes, {:?})", path.display(), dest.display(), std::fs::metadata(&dest).map_or(0, |m| m.len()), t0.elapsed()),
                    Err(e) => {
                        failures += 1;
                        println!("FAIL {} as {:?}: {e:#}", path.display(), target);
                        let _ = std::fs::remove_file(&dest);
                    }
                }
            }
        }
        println!("{failures} failures");
    }

    /// A file that is no video gives an error and never a panic or a hang.
    #[test]
    fn a_file_that_is_no_video_is_an_error() {
        let dir = std::env::temp_dir().join(format!("rf-convert-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, dst) = (dir.join("broken.mp4"), dir.join("out.mp4"));
        std::fs::write(&src, b"this is not a movie").unwrap();
        std::fs::write(&dst, b"").unwrap();
        struct Quiet;
        impl Reporter for Quiet {
            fn progress(&mut self, _: f64) -> bool {
                true
            }
        }
        let job = VideoJob { source: src, dest: dst, target: VideoTarget::Mp4H264, options: VideoOptions::default() };
        assert!(run(&job, &mut Quiet).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_optional_decoder_gives_codec_error_instead_of_size_and_colours() {
        let hevc = decode_error_context(Some(&MFVideoFormat_HEVC), "fallback");
        assert!(hevc.contains("HEVC"), "{hevc}");
        assert!(hevc.contains("Video Extensions"), "{hevc}");
        let av1 = decode_error_context(Some(&MFVideoFormat_AV1), "fallback");
        assert!(av1.contains("AV1"), "{av1}");
        let vp9 = decode_error_context(Some(&MFVideoFormat_VP90), "fallback");
        assert!(vp9.contains("VP9"), "{vp9}");
        assert_eq!(decode_error_context(Some(&MFVideoFormat_H264), "fallback"), "fallback");
        assert_eq!(decode_error_context(None, "fallback"), "fallback");
    }

    /// Windows' reader and writer were given a plain path: past 260 characters nothing in Convert could open a video or make one.
    #[test]
    fn a_source_past_260_characters_is_read_and_written() {
        use rf_convert::audio::{AudioReader, WavSink};
        let dir = std::env::temp_dir().join(format!("rf-convert-video-long-{}", std::process::id()));
        let deep = dir.join("a".repeat(120)).join("b".repeat(120));
        std::fs::create_dir_all(&deep).unwrap();
        // (a sound is enough: it goes through the same reader and, to M4A, the same writer)
        let src = deep.join("tone.wav");
        let mut s = WavSink::new(std::fs::File::create(&src).unwrap(), 44_100, 2, 16).unwrap();
        s.write(&vec![0.1; 44_100 * 2]).unwrap();
        Box::new(s).finish().unwrap();
        struct Quiet;
        impl Reporter for Quiet {
            fn progress(&mut self, _: f64) -> bool {
                true
            }
        }
        let made = [VideoTarget::Wav, VideoTarget::M4a].map(|target| {
            let dest = deep.join(format!("out.{}", target.ext()));
            std::fs::write(&dest, b"").unwrap();
            let job = VideoJob { source: src.clone(), dest: dest.clone(), target, options: VideoOptions::default() };
            run(&job, &mut Quiet).map_err(|e| format!("{e:#}")).map(|()| AudioReader::open(&dest).ok().map(|r| r.channels))
        });
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(made, [Ok(Some(2)), Ok(Some(2))]);
    }
}
