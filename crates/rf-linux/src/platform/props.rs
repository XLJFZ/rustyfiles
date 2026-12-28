//! A picture's or a recording's details on Linux (the hover card, the preview pane, DirectLook's player), under the same labels
//! rf-win fills from the Windows property system. There is no such system here, so they are read from the file's own header:
//! a picture's size, bit depth, camera and the time it was taken (EXIF); the length of MP4/MOV, MKV/WebM, MP3, FLAC and WAV, and
//! the sample rate and channels of the last three. Only the start of a file is read (a hover asks for it). Blocking: off the
//! interface thread.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use image::ImageDecoder;

/// The descriptive fields a user may write (Explorer's Details tab: Description). Not offered on Linux: `editable` gives none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Editable {
    pub title: String,
    pub subject: String,
    pub tags: String,
    pub comment: String,
    pub authors: String,
}

pub fn editable(_path: &Path) -> Option<Editable> {
    None
}

pub fn set_editable(_path: &Path, _old: &Editable, _new: &Editable) -> anyhow::Result<()> {
    Ok(())
}

/// Structured picture metadata read from image headers + EXIF (shared between hover/preview and Details property columns).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PictureInfo {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u16,
    pub make: Option<String>,
    pub model: Option<String>,
    pub taken_text: Option<String>,
    pub taken_ms: Option<i64>,
}

/// Structured audio header metadata (shared between hover/preview and Details property columns).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AudioInfo {
    pub secs: Option<f64>,
    pub rate: u32,
    pub channels: u32,
}

pub(crate) fn picture_info(path: &Path) -> Option<PictureInfo> {
    let (f, _) = open_file(path)?;
    read_picture(f)
}

pub(crate) fn audio_info(path: &Path) -> Option<(AudioInfo, u64)> {
    let (mut f, len) = open_file(path)?;
    audio(&mut f, len, path).map(|a| (a, len))
}

/// Returns non-empty properties as (label, value), in rf-win's order.
pub fn media_props(path: &Path) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let Some((mut f, len)) = open_file(path) else { return out };
    if let Some(a) = audio(&mut f, len, path) {
        if let Some(secs) = a.secs {
            out.push(("Süre", clock(secs)));
        }
        out.push(("Örnekleme", khz(a.rate)));
        out.push(("Kanal", a.channels.to_string()));
    } else if let Some(ticks) = rf_core::media_duration::duration_100ns_reader(&mut f, len) {
        out.push(("Süre", clock(ticks as f64 / 10_000_000.0)));
    } else if f.seek(SeekFrom::Start(0)).is_ok()
        && let Some(pic) = read_picture(f)
    {
        out.push(("Boyutlar", format!("{} × {}", pic.width, pic.height)));
        out.push(("Bit derinliği", pic.bit_depth.to_string()));
        if let Some(c) = pic.model {
            out.push(("Kamera", c));
        }
        if let Some(t) = pic.taken_text {
            out.push(("Çekim tarihi", t));
        }
    }
    out
}

/// The file, if it is a regular one, and its size. Opened without waiting: a named pipe (or a device) that bears a picture's or a
/// song's name would block a plain open until something writes to it, and the preview's thread with it. O_NONBLOCK changes
/// nothing for the reads of a regular file.
fn open_file(path: &Path) -> Option<(File, u64)> {
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    let md = f.metadata().ok()?;
    md.is_file().then_some((f, md.len()))
}

/// A length as Explorer shows it: `00:03:25`.
fn clock(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// `44100` → `44.1 kHz`, `48000` → `48 kHz`.
fn khz(rate: u32) -> String {
    format!("{} kHz", rate as f64 / 1000.0)
}

// ---------------------------------------------------------------- pictures

fn read_picture(f: File) -> Option<PictureInfo> {
    let reader = image::ImageReader::new(BufReader::new(f)).with_guessed_format().ok()?;
    reader.format()?;
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    // (as stored: an 8-bit palette PNG is 8, not the 24 it opens as)
    let bit_depth = decoder.original_color_type().bits_per_pixel();
    let (make, model, taken_text, taken_ms) = decoder
        .exif_metadata()
        .ok()
        .flatten()
        .map(|raw| exif_all(&raw))
        .unwrap_or((None, None, None, None));
    Some(PictureInfo { width, height, bit_depth, make, model, taken_text, taken_ms })
}

/// An EXIF note (the bytes of a TIFF structure) read in its own byte order.
struct Tiff<'a> {
    d: &'a [u8],
    little: bool,
}

impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.d.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.d.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }
    /// The position of the entry for `tag` in the directory at `ifd`.
    fn find(&self, ifd: usize, tag: u16) -> Option<usize> {
        let n = self.u16(ifd)? as usize;
        (0..n).map(|i| ifd + 2 + i * 12).find(|&e| self.u16(e) == Some(tag))
    }
    /// The text of an ASCII entry, without its closing NULs and spaces.
    fn text(&self, ifd: usize, tag: u16) -> Option<String> {
        let e = self.find(ifd, tag)?;
        if self.u16(e + 2)? != 2 {
            return None;
        }
        let n = self.u32(e + 4)? as usize;
        let at = if n <= 4 { e + 8 } else { self.u32(e + 8)? as usize };
        let b = self.d.get(at..at.checked_add(n)?)?;
        let s = String::from_utf8_lossy(b).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
        (!s.is_empty()).then_some(s)
    }
}

/// The moment (Unix ms) a camera's clock showed `at`: a photo says the time of the place, and it is read as this computer's own, as the
/// other dates are when they are grouped by month. (An hour that comes twice when the clocks go back is the first one.)
fn clock_ms(at: chrono::NaiveDateTime, zone: &impl chrono::TimeZone) -> Option<i64> {
    zone.from_local_datetime(&at).earliest().map(|t| t.timestamp_millis())
}

/// Make, model, and DateTimeOriginal (formatted text + Unix ms) of an EXIF note.
fn exif_all(raw: &[u8]) -> (Option<String>, Option<String>, Option<String>, Option<i64>) {
    let little = match raw.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return (None, None, None, None),
    };
    let t = Tiff { d: raw, little };
    let Some(ifd0) = t.u32(4).map(|v| v as usize) else { return (None, None, None, None) };
    let make = t.text(ifd0, 0x010f);
    let model = t.text(ifd0, 0x0110);
    let taken_dt = t
        .find(ifd0, 0x8769)
        .and_then(|e| t.u32(e + 8))
        .and_then(|exif| t.text(exif as usize, 0x9003))
        .and_then(|s| chrono::NaiveDateTime::parse_from_str(&s, "%Y:%m:%d %H:%M:%S").ok());
    let taken_text = taken_dt.map(|d| d.format("%Y-%m-%d %H:%M").to_string());
    let taken_ms = taken_dt.and_then(|d| clock_ms(d, &chrono::Local));
    (make, model, taken_text, taken_ms)
}

#[cfg(test)]
fn exif_fields(raw: &[u8]) -> (Option<String>, Option<String>) {
    let (_, model, taken, _) = exif_all(raw);
    (model, taken)
}

// ---------------------------------------------------------------- sound

fn audio(f: &mut File, len: u64, path: &Path) -> Option<AudioInfo> {
    f.seek(SeekFrom::Start(0)).ok()?;
    let mut head = [0u8; 12];
    f.read_exact(&mut head).ok()?;
    if &head[..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        return wav(f, len);
    }
    // (a FLAC or an MP3 may start with an ID3v2 tag)
    let start = id3_end(&head);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).ok()?;
    if &magic == b"fLaC" {
        return flac(f);
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "mp3" | "mp2") {
        return mp3(f, start, len);
    }
    None
}

/// Where the audio starts after an ID3v2 tag at the head of the file (0 when there is none).
fn id3_end(head: &[u8]) -> u64 {
    if head.len() < 10 || &head[..3] != b"ID3" || head[6..10].iter().any(|b| b & 0x80 != 0) {
        return 0;
    }
    let size = head[6..10].iter().fold(0u64, |v, &b| (v << 7) | b as u64);
    let footer = if head[5] & 0x10 != 0 { 10 } else { 0 };
    10 + size + footer
}

/// WAV: the `fmt ` chunk gives the rate, the channels and the bytes per second; the `data` chunk's size gives the length.
fn wav(f: &mut File, len: u64) -> Option<AudioInfo> {
    let mut at = 12u64;
    let mut fmt: Option<(u32, u32, u32)> = None;
    let mut data: Option<u64> = None;
    // (a file with a long list of chunks before its sound is damaged or not a WAV: stop looking)
    for _ in 0..64 {
        let mut h = [0u8; 8];
        f.seek(SeekFrom::Start(at)).ok()?;
        if f.read_exact(&mut h).is_err() {
            break;
        }
        let size = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as u64;
        match &h[..4] {
            b"fmt " => {
                let mut b = [0u8; 12];
                f.read_exact(&mut b).ok()?;
                let channels = u16::from_le_bytes([b[2], b[3]]) as u32;
                let rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                let per_sec = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
                fmt = Some((rate, channels, per_sec));
            }
            // (a size past the end, as a recording cut short or one over 4 GB writes it: the sound runs to the end of the file)
            b"data" => data = Some(size.min(len.saturating_sub(at + 8))),
            _ => {}
        }
        if fmt.is_some() && data.is_some() {
            break;
        }
        at += 8 + size + (size & 1);
    }
    let (rate, channels, per_sec) = fmt?;
    if rate == 0 || channels == 0 {
        return None;
    }
    let secs = data.filter(|_| per_sec > 0).map(|d| d as f64 / per_sec as f64);
    Some(AudioInfo { secs, rate, channels })
}

/// FLAC: the STREAMINFO block, always the first, holds the rate, the channels and the number of samples.
fn flac(f: &mut File) -> Option<AudioInfo> {
    let mut b = [0u8; 4 + 18];
    f.read_exact(&mut b).ok()?;
    if b[0] & 0x7f != 0 {
        return None;
    }
    let si = &b[4..];
    let rate = (si[10] as u32) << 12 | (si[11] as u32) << 4 | (si[12] as u32) >> 4;
    let channels = ((si[12] >> 1) & 7) as u32 + 1;
    let total = ((si[13] & 0x0f) as u64) << 32 | u32::from_be_bytes([si[14], si[15], si[16], si[17]]) as u64;
    if rate == 0 {
        return None;
    }
    // (0 samples: the encoder did not know the length)
    let secs = (total > 0).then(|| total as f64 / rate as f64);
    Some(AudioInfo { secs, rate, channels })
}

/// One MPEG audio frame header.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
    mpeg1: bool,
    /// 1, 2 or 3
    layer: u8,
    bitrate: u32,
    rate: u32,
    mono: bool,
    len: usize,
    samples: u32,
}

fn frame(b: &[u8]) -> Option<Frame> {
    let h = u32::from_be_bytes(b.get(..4)?.try_into().ok()?);
    if h >> 21 != 0x7ff {
        return None;
    }
    let version = (h >> 19) & 3; // 0 = 2.5, 2 = 2, 3 = 1
    let layer = match (h >> 17) & 3 {
        3 => 1,
        2 => 2,
        1 => 3,
        _ => return None,
    };
    let bi = ((h >> 12) & 15) as usize;
    let ri = ((h >> 10) & 3) as usize;
    if version == 1 || bi == 0 || bi == 15 || ri == 3 {
        return None;
    }
    let mpeg1 = version == 3;
    const V1: [[u32; 15]; 3] = [
        [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
        [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
    ];
    const V2: [[u32; 15]; 2] = [
        [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
        [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ];
    let kbps = if mpeg1 { V1[layer as usize - 1][bi] } else { V2[(layer != 1) as usize][bi] };
    let rate = [44100, 48000, 32000][ri] >> match version {
        3 => 0,
        2 => 1,
        _ => 2,
    };
    let samples = match layer {
        1 => 384,
        3 if !mpeg1 => 576,
        _ => 1152,
    };
    let pad = ((h >> 9) & 1) as usize * if layer == 1 { 4 } else { 1 };
    let len = (samples as usize / 8) * kbps as usize * 1000 / rate as usize + pad;
    Some(Frame { mpeg1, layer, bitrate: kbps * 1000, rate, mono: (h >> 6) & 3 == 3, len, samples })
}

/// MP3: the first frame gives the rate and the channels; the length comes from its Xing/Info or VBRI note (a variable bit rate
/// file has one), or else from the bit rate and the size (a constant one).
fn mp3(f: &mut File, start: u64, len: u64) -> Option<AudioInfo> {
    let mut buf = Vec::with_capacity(64 << 10);
    f.seek(SeekFrom::Start(start)).ok()?;
    f.take(64 << 10).read_to_end(&mut buf).ok()?;
    // the first header whose next frame starts where it says (a lone 0xFFE in a tag's picture is not a frame)
    let (at, fr) = (0..buf.len().saturating_sub(4)).find_map(|i| {
        let fr = frame(&buf[i..])?;
        let next = buf.get(i + fr.len..).and_then(frame);
        (next.is_some_and(|n| n.rate == fr.rate && n.layer == fr.layer) || i + fr.len >= buf.len()).then_some((i, fr))
    })?;
    let side = match (fr.mpeg1, fr.mono) {
        (true, false) => 32,
        (true, true) | (false, false) => 17,
        (false, true) => 9,
    };
    let note = |o: usize| buf.get(at + o..at + o + 4);
    let frames = if fr.layer == 3 && matches!(note(4 + side), Some(b"Xing" | b"Info")) {
        let x = at + 4 + side;
        let flags = u32::from_be_bytes(buf.get(x + 4..x + 8)?.try_into().ok()?);
        // (bit 0: the note counts the frames)
        if flags & 1 != 0 { buf.get(x + 8..x + 12).map(|b| u32::from_be_bytes(b.try_into().unwrap_or_default())) } else { None }
    } else if note(4 + 32) == Some(b"VBRI") {
        let x = at + 4 + 32;
        buf.get(x + 14..x + 18).map(|b| u32::from_be_bytes(b.try_into().unwrap_or_default()))
    } else {
        None
    };
    let secs = match frames {
        Some(n) => n as f64 * fr.samples as f64 / fr.rate as f64,
        None => len.saturating_sub(start + at as u64) as f64 * 8.0 / fr.bitrate as f64,
    };
    Some(AudioInfo { secs: Some(secs), rate: fr.rate, channels: if fr.mono { 1 } else { 2 } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rf-props-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn props(name: &str, bytes: &[u8]) -> Vec<(&'static str, String)> {
        let p = temp(name, bytes);
        let out = media_props(&p);
        let _ = std::fs::remove_file(&p);
        out
    }

    #[test]
    fn lengths_and_rates_read_as_explorer_writes_them() {
        assert_eq!(clock(0.0), "00:00:00");
        assert_eq!(clock(3724.6), "01:02:05");
        assert_eq!(khz(44100), "44.1 kHz");
        assert_eq!(khz(48000), "48 kHz");
        assert_eq!(khz(22050), "22.05 kHz");
    }

    #[test]
    fn a_picture_gives_its_size_and_bit_depth() {
        let mut png = Vec::new();
        image::RgbaImage::new(3, 2).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert_eq!(props("a.png", &png), vec![("Boyutlar", "3 × 2".to_string()), ("Bit derinliği", "32".to_string())]);
    }

    /// A TIFF structure with the camera in the first directory and the time taken in the EXIF one, in either byte order.
    fn exif(little: bool) -> Vec<u8> {
        let w16 = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let w32 = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let model = b"Pixel 8\0";
        let date = b"2024:05:01 14:32:10\0";
        let mut d = Vec::new();
        d.extend_from_slice(if little { b"II*\0" } else { b"MM\0*" });
        d.extend_from_slice(&w32(8));
        // IFD0 at 8: two entries, then the next-directory link
        let ifd0_end = 8 + 2 + 2 * 12 + 4;
        let exif_at = ifd0_end + model.len();
        d.extend_from_slice(&w16(2));
        d.extend_from_slice(&w16(0x0110));
        d.extend_from_slice(&w16(2));
        d.extend_from_slice(&w32(model.len() as u32));
        d.extend_from_slice(&w32(ifd0_end as u32));
        d.extend_from_slice(&w16(0x8769));
        d.extend_from_slice(&w16(4));
        d.extend_from_slice(&w32(1));
        d.extend_from_slice(&w32(exif_at as u32));
        d.extend_from_slice(&w32(0));
        d.extend_from_slice(model);
        // the EXIF directory: one entry
        let date_at = exif_at + 2 + 12 + 4;
        d.extend_from_slice(&w16(1));
        d.extend_from_slice(&w16(0x9003));
        d.extend_from_slice(&w16(2));
        d.extend_from_slice(&w32(date.len() as u32));
        d.extend_from_slice(&w32(date_at as u32));
        d.extend_from_slice(&w32(0));
        d.extend_from_slice(date);
        d
    }

    #[test]
    fn the_camera_and_the_time_taken_come_from_the_exif_note() {
        for little in [true, false] {
            assert_eq!(exif_fields(&exif(little)), (Some("Pixel 8".into()), Some("2024-05-01 14:32".into())), "little = {little}");
        }
        // cut short anywhere, or not a TIFF at all: nothing, and no panic
        let full = exif(true);
        for n in 0..full.len() {
            let _ = exif_fields(&full[..n]);
        }
        assert_eq!(exif_fields(b"JFIF"), (None, None));
    }

    #[test]
    fn a_photo_of_the_last_evening_of_a_month_stays_in_it() {
        use chrono::Datelike;
        let zone = chrono::FixedOffset::east_opt(3 * 3600).unwrap();
        let at = chrono::NaiveDate::from_ymd_opt(2024, 1, 31).unwrap().and_hms_opt(23, 30, 0).unwrap();
        let ms = clock_ms(at, &zone).unwrap();
        let back = chrono::DateTime::from_timestamp_millis(ms).unwrap().with_timezone(&zone);
        assert_eq!((back.month(), back.day()), (1, 31));
    }

    #[test]
    fn a_wav_gives_its_length_rate_and_channels() {
        // 8 kHz, 16-bit stereo: 32,000 bytes a second; a LIST chunk before the sound is stepped over
        let mut w = b"RIFF\0\0\0\0WAVE".to_vec();
        w.extend_from_slice(b"fmt \x10\0\0\0\x01\0\x02\0");
        w.extend_from_slice(&8000u32.to_le_bytes());
        w.extend_from_slice(&32000u32.to_le_bytes());
        w.extend_from_slice(b"\x04\0\x10\0");
        w.extend_from_slice(b"LIST\x03\0\0\0abc\0");
        w.extend_from_slice(b"data");
        w.extend_from_slice(&64000u32.to_le_bytes());
        w.resize(w.len() + 64000, 0);
        assert_eq!(props("a.wav", &w), vec![("Süre", "00:00:02".into()), ("Örnekleme", "8 kHz".into()), ("Kanal", "2".into())]);
    }

    #[test]
    fn a_flac_gives_its_length_rate_and_channels_after_an_id3_tag() {
        let mut b = b"ID3\x04\0\0\0\0\0\x05hello".to_vec();
        b.extend_from_slice(b"fLaC");
        // last-block flag, STREAMINFO, 34 bytes
        b.extend_from_slice(&[0x80, 0, 0, 34]);
        let mut si = [0u8; 34];
        let rate = 44100u32;
        let total = 44100u64 * 65;
        si[10] = (rate >> 12) as u8;
        si[11] = (rate >> 4) as u8;
        si[12] = ((rate & 15) << 4) as u8 | (1 << 1); // 2 channels
        si[13] = 0xf0 | ((total >> 32) & 15) as u8;
        si[14..18].copy_from_slice(&(total as u32).to_be_bytes());
        b.extend_from_slice(&si);
        assert_eq!(props("a.flac", &b), vec![("Süre", "00:01:05".into()), ("Örnekleme", "44.1 kHz".into()), ("Kanal", "2".into())]);
    }

    /// MPEG-1 Layer III, 128 kbit/s, 44.1 kHz, stereo: 417-byte frames.
    fn mp3_frames(n: usize, first: Option<&[u8]>) -> Vec<u8> {
        let mut out = b"ID3\x03\0\0\0\0\0\x0a0123456789".to_vec();
        for i in 0..n {
            let mut f = vec![0u8; 417];
            f[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
            if i == 0
                && let Some(note) = first
            {
                f[4 + 32..4 + 32 + note.len()].copy_from_slice(note);
            }
            out.extend_from_slice(&f);
        }
        out
    }

    #[test]
    fn an_mp3_of_a_constant_rate_takes_its_length_from_its_size() {
        assert_eq!(frame(&[0xff, 0xfb, 0x90, 0x00]).map(|f| f.len), Some(417));
        // 300 frames of 417 bytes at 128 kbit/s: 7.8 s
        let b = mp3_frames(300, None);
        assert_eq!(props("a.mp3", &b), vec![("Süre", "00:00:08".into()), ("Örnekleme", "44.1 kHz".into()), ("Kanal", "2".into())]);
    }

    #[test]
    fn an_mp3_with_a_xing_note_takes_its_length_from_the_frame_count() {
        // 2,000 frames of 1,152 samples at 44.1 kHz: 52.2 s, whatever the size says
        let mut note = b"Xing".to_vec();
        note.extend_from_slice(&1u32.to_be_bytes());
        note.extend_from_slice(&2000u32.to_be_bytes());
        let b = mp3_frames(3, Some(&note));
        assert_eq!(props("v.mp3", &b)[0], ("Süre", "00:00:52".into()));
    }

    #[test]
    fn a_file_that_is_neither_gives_nothing() {
        assert!(props("notes.txt", b"just some words, not a picture or a sound").is_empty());
        assert!(props("empty.mp3", b"").is_empty());
        assert!(props("noise.mp3", &[0xffu8; 5000]).is_empty());
    }

    #[test]
    fn a_named_pipe_is_never_waited_on() {
        let dir = std::env::temp_dir().join(format!("rf-props-fifo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("song.mp3");
        let c = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(p.as_os_str())).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        // (a plain open would wait here for a writer that never comes)
        let out = media_props(&p);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(out.is_empty());
    }
}
