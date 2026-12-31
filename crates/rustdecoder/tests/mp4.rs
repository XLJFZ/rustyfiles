//! The MP4 reader against ffprobe's view of the same files (tests/data, made with ffmpeg).

mod common;

use std::fs::File;
use std::path::Path;

use rustdecoder::mp4::{self, Codec, Kind};

fn open(name: &str) -> mp4::Movie {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name);
    mp4::read(&mut File::open(p).unwrap()).unwrap()
}

/// (pts, dts, size, offset, key) per video packet, from
/// `ffprobe -select_streams v:0 -show_entries packet=pts,dts,size,pos,flags`.
const H264: &[(i64, i64, u32, u64, bool)] = &[
    (0, -1024, 1593, 2155, true),
    (1536, -512, 59, 3748, false),
    (512, 0, 13, 3949, false),
    (1024, 512, 13, 4178, false),
    (3072, 1024, 36, 4313, false),
    (2048, 1536, 13, 4490, false),
    (2560, 2048, 14, 4665, false),
    (4608, 2560, 46, 4841, false),
    (3584, 3072, 13, 5050, false),
    (4096, 3584, 13, 5238, false),
    (5120, 4096, 970, 5344, true),
    (6656, 4608, 25, 6486, false),
    (5632, 5120, 12, 6677, false),
    (6144, 5632, 13, 6859, false),
    (8192, 6144, 46, 7042, false),
    (7168, 6656, 14, 7253, false),
    (7680, 7168, 18, 7451, false),
    (9728, 7680, 69, 7639, false),
    (8704, 8192, 15, 7791, false),
    (9216, 8704, 16, 7996, false),
    (10240, 9216, 949, 8176, true),
    (11776, 9728, 53, 9281, false),
    (10752, 10240, 14, 9507, false),
    (11264, 10752, 15, 9704, false),
    (12288, 11264, 18, 9896, false),
];

#[test]
fn h264_with_b_frames_and_aac() {
    let m = open("h264_aac.mp4");
    let v = m.video().unwrap();
    assert_eq!(v.kind, Kind::Video);
    assert_eq!(&v.fourcc, b"avc1");
    assert!(matches!(&v.codec, Codec::H264 { config } if config[0] == 1));
    assert_eq!((v.width, v.height, v.timescale, v.rotation), (64, 48, 12800, 0));
    assert_eq!(v.samples.len(), H264.len());
    for (s, &(pts, dts, size, offset, key)) in v.samples.iter().zip(H264) {
        assert_eq!((s.pts, s.dts, s.size, s.offset, s.key), (pts, dts, size, offset, key));
    }
    assert!((v.frame_rate() - 25.0).abs() < 1e-9);

    let a = m.audio().unwrap();
    assert_eq!(&a.fourcc, b"mp4a");
    // AAC LC, 48 kHz (index 3), mono
    assert!(matches!(&a.codec, Codec::Aac { config } if config[..2] == [0x11, 0x88]));
    assert_eq!((a.channels, a.sample_rate, a.timescale), (1, 48000, 48000));
    assert_eq!(a.samples.len(), 48);
    assert_eq!(a.samples.iter().map(|s| s.size as u64).sum::<u64>(), 4126);
    assert_eq!((a.samples[0].pts, a.samples[0].size, a.samples[0].offset), (-1024, 142, 3807));
    assert_eq!((a.samples[1].pts, a.samples[1].size, a.samples[1].offset), (0, 159, 3962));
    assert!((m.duration_secs() - 1.0).abs() < 0.05);
}

/// Dolby Vision video is HEVC under a name of its own.
#[test]
fn hevc_named_as_dolby_vision() {
    let plain = open("hevc10_rot.mov");
    let mut bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hevc10_rot.mov")).unwrap();
    let at = bytes.windows(4).position(|w| w == b"hvc1").unwrap();
    for name in [b"dvh1", b"dvhe"] {
        bytes[at..at + 4].copy_from_slice(name);
        let m = rustdecoder::mp4::read(&mut std::io::Cursor::new(&bytes)).unwrap();
        let v = m.video().unwrap();
        assert_eq!(&v.fourcc, name);
        assert!(matches!(&v.codec, Codec::Hevc { config } if config[0] == 1));
        assert_eq!(v.samples.len(), plain.video().unwrap().samples.len());
    }
}

#[test]
fn hevc_10_bit_rotated_mov() {
    let m = open("hevc10_rot.mov");
    let v = m.video().unwrap();
    assert_eq!(&v.fourcc, b"hvc1");
    assert!(matches!(&v.codec, Codec::Hevc { config } if config[0] == 1));
    assert_eq!((v.width, v.height, v.timescale), (64, 48, 30000));
    // ffmpeg's -display_rotation 90 turns the picture counter-clockwise: 270 clockwise
    assert_eq!(v.rotation, 270);
    let pts: Vec<i64> = v.samples.iter().map(|s| s.pts).collect();
    assert_eq!(pts, [0, 3003, 2002, 1001, 5005, 4004, 8008, 7007, 6006, 10010, 9009, 14014, 12012, 11011, 13013]);
    assert_eq!(v.samples[0].dts, -2002);
    assert_eq!((v.samples[0].size, v.samples[0].offset), (719, 36));
    assert_eq!(v.samples.iter().filter(|s| s.key).count(), 2);
    assert!(v.samples[6].key);
    assert!((v.frame_rate() - 30000.0 / 1001.0).abs() < 1e-6);
}

#[test]
fn samples_read_back() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/hevc10.mp4");
    let mut f = File::open(&p).unwrap();
    let m = mp4::read(&mut f).unwrap();
    let v = m.video().unwrap();
    let mut buf = Vec::new();
    v.read_sample(&mut f, 0, &mut buf).unwrap();
    assert_eq!(buf.len(), v.samples[0].size as usize);
    // length-prefixed NAL units: the first length fits in the sample
    let n = u32::from_be_bytes(buf[..4].try_into().unwrap()) as usize;
    assert!(n + 4 <= buf.len());
}

/// MP4 calls MP2 and MP3 sound the same: the frames tell them apart.
#[test]
fn mp2_and_mp3_sound_are_told_apart() {
    if !common::have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    for (name, codec, fourcc) in [("s_mp2.mp4", "mp2", b"mp2 "), ("s_mp3.mp4", "libmp3lame", b"mp4a")] {
        let clip = common::temp_dir().join(name);
        let made = std::process::Command::new("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=1", "-c:a", codec, "-b:a", "128k"]).arg(&clip).status().unwrap();
        assert!(made.success(), "{name}");
        let m = mp4::read(&mut File::open(&clip).unwrap()).unwrap();
        let a = m.tracks.iter().find(|t| t.kind == Kind::Audio).unwrap();
        assert_eq!((&a.fourcc, a.codec == Codec::Mp3), (fourcc, codec != "mp2"), "{name}");
        assert!(!a.samples.is_empty(), "{name}");
    }
}

/// An MP4 says 16 bits for uncompressed sound of any size; the real size is in its `pcmC` box.
#[test]
fn uncompressed_mp4_sound_of_any_size_plays_as_in_ffmpeg() {
    if !common::have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    for codec in ["pcm_s16le", "pcm_s24le", "pcm_s24be", "pcm_s32le", "pcm_f32le", "pcm_f64le"] {
        let clip = common::temp_dir().join(format!("s_{codec}.mp4"));
        let made = std::process::Command::new("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=440:r=48000:d=1", "-ac", "2", "-c:a", codec]).arg(&clip).status().unwrap();
        assert!(made.success(), "{codec}");
        let mut dec = rustdecoder::audio::AudioDecoder::open(&clip).unwrap_or_else(|e| panic!("{codec}: {e}")).expect("a sound track");
        assert!((dec.info().duration - 1.0).abs() < 0.001, "{codec}: {} s", dec.info().duration);
        let (ours, theirs) = (dec.decode_all().unwrap().1, common::av::ffmpeg_audio(&clip));
        assert_eq!(ours.len(), theirs.len(), "{codec}: length");
        assert!(ours == theirs, "{codec}: samples");
    }
}

/// QuickTime writes 1 as the sample size of uncompressed sound and says the frame's size in the sample description only.
#[test]
fn quicktime_uncompressed_sound_is_read_whole() {
    fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        [&(payload.len() as u32 + 8).to_be_bytes()[..], kind, payload].concat()
    }
    fn be(vals: &[u32]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    // stereo, 48 kHz, two chunks of 100 frames
    for (fourcc, version, frame) in [(b"sowt", 0u16, 4usize), (b"twos", 0, 4), (b"in24", 1, 6), (b"fl32", 1, 8)] {
        let pcm: Vec<u8> = (0..200 * frame).map(|i| i as u8).collect();
        let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1];
        entry.extend([version, 0, 0, 0, 2, 16, 0, 0].iter().flat_map(|v: &u16| v.to_be_bytes()));
        entry.extend(be(&[48000 << 16]));
        if version == 1 {
            entry.extend(be(&[1, frame as u32 / 2, frame as u32, 2]));
        }
        let stbl = [
            bx(b"stsd", &[be(&[0, 1]), bx(fourcc, &entry)].concat()),
            bx(b"stts", &be(&[0, 1, 200, 1])),
            bx(b"stsc", &be(&[0, 1, 1, 100, 1])),
            bx(b"stsz", &be(&[0, 1, 200])),
            bx(b"stco", &be(&[0, 2, 8, 8 + 100 * frame as u32])),
        ]
        .concat();
        let hdlr = bx(b"hdlr", &[&be(&[0])[..], b"mhlrsoun", &be(&[0, 0, 0])].concat());
        let mdia = bx(b"mdia", &[bx(b"mdhd", &be(&[0, 0, 0, 48000, 200, 0])), hdlr, bx(b"minf", &bx(b"stbl", &stbl))].concat());
        let tkhd = bx(b"tkhd", &be(&[1, 0, 0, 1, 0, 200, 0, 0, 0, 0, 0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000, 0, 0]));
        let moov = bx(b"moov", &[bx(b"mvhd", &be(&[0, 0, 0, 48000, 200])), bx(b"trak", &[tkhd, mdia].concat())].concat());
        let mut file = std::io::Cursor::new([bx(b"mdat", &pcm), moov].concat());

        let name = String::from_utf8_lossy(fourcc);
        let m = mp4::read(&mut file).unwrap();
        let a = &m.tracks[0];
        let got: Vec<(i64, u32)> = a.samples.iter().map(|s| (s.pts, s.size)).collect();
        assert_eq!(got, [(0, 100 * frame as u32), (100, 100 * frame as u32)], "{name}");
        let (mut buf, mut all) = (Vec::new(), Vec::new());
        for i in 0..a.samples.len() {
            a.read_sample(&mut file, i, &mut buf).unwrap();
            all.extend_from_slice(&buf);
        }
        assert_eq!(all, pcm, "{name}");
    }
}

/// The field for the rate in an MP4 ends at 65535 Hz.
#[test]
fn mp4_sound_of_96_khz_plays_as_in_ffmpeg() {
    if !common::have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let clip = common::temp_dir().join("s_96khz.mp4");
    let made = std::process::Command::new("ffmpeg").args(["-y", "-v", "error", "-f", "lavfi", "-i", "sine=f=440:r=96000:d=1", "-c:a", "pcm_s16le"]).arg(&clip).status().unwrap();
    assert!(made.success());
    let mut dec = rustdecoder::audio::AudioDecoder::open(&clip).unwrap().expect("a sound track");
    assert_eq!((dec.info().sample_rate, dec.info().channels), (96000, 1));
    assert!((dec.info().duration - 1.0).abs() < 0.001, "{} s", dec.info().duration);
    assert!(dec.decode_all().unwrap().1 == common::av::ffmpeg_audio(&clip), "samples");
}

#[test]
fn not_an_mp4() {
    let mut c = std::io::Cursor::new(b"this is plain text, not a movie".to_vec());
    assert!(mp4::read(&mut c).is_err());
    let mut c = std::io::Cursor::new(Vec::new());
    assert!(mp4::read(&mut c).is_err());
}

/// A real camera file, when one is named: `RUSTDECODER_SAMPLE=<file> cargo test -- --ignored`.
#[test]
#[ignore]
fn camera_file() {
    let Some(p) = std::env::var_os("RUSTDECODER_SAMPLE") else { return };
    let t = std::time::Instant::now();
    let m = mp4::read(&mut File::open(&p).unwrap()).unwrap();
    let el = t.elapsed();
    for t in &m.tracks {
        let codec = match &t.codec {
            Codec::H264 { .. } => "h264".to_string(),
            Codec::Hevc { .. } => "hevc".to_string(),
            Codec::Aac { .. } => "aac".to_string(),
            Codec::Pcm { bits, float, big_endian } => format!("pcm {bits}{} {}", if *float { "f" } else { "" }, if *big_endian { "be" } else { "le" }),
            Codec::Vp9 { .. } => "vp9".to_string(),
            Codec::Av1 { .. } => "av1".to_string(),
            Codec::Opus { .. } => "opus".to_string(),
            Codec::Vorbis { .. } => "vorbis".to_string(),
            Codec::Flac { .. } => "flac".to_string(),
            Codec::Mp3 => "mp3".to_string(),
            Codec::Ac3 { .. } => "ac3".to_string(),
            Codec::Eac3 { .. } => "eac3".to_string(),
            Codec::Other => "other".to_string(),
        };
        eprintln!(
            "track {} {:?} {} {codec} {}x{} rot {} {} ch {} Hz, {} samples ({} key), {:.3} fps",
            t.id,
            t.kind,
            String::from_utf8_lossy(&t.fourcc),
            t.width,
            t.height,
            t.rotation,
            t.channels,
            t.sample_rate,
            t.samples.len(),
            t.samples.iter().filter(|s| s.key).count(),
            t.frame_rate()
        );
    }
    for t in &m.tracks {
        eprintln!("track {} bytes {}", t.id, t.samples.iter().map(|s| s.size as u64).sum::<u64>());
    }
    eprintln!("read in {el:?}, {:.3} s", m.duration_secs());
}
