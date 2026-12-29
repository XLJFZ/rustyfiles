use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rf_player::{AudioSink, Clock, NullSink, Player, open};

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn wait_until(mut f: impl FnMut() -> bool, ms: u64) {
    let t = Instant::now();
    while !f() && t.elapsed() < Duration::from_millis(ms) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn clock_follows_audio_sink() {
    let mut s = NullSink::new(48000, 2);
    s.advance_frames(24000);
    assert!((Clock::audio(&s).now() - 0.5).abs() < 1e-6);
}

#[test]
fn null_sink_does_not_play_ahead_of_what_was_written() {
    let mut s = NullSink::new(48000, 2);
    s.pause(false);
    let n = s.write(&vec![0.0; 480 * 2]);
    assert_eq!(n, 480);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(s.played_frames(), 480);
}

#[test]
fn plays_to_end_and_reports() {
    let mut p = Player::new(open(&data("h264.mp4")).unwrap(), Box::new(NullSink::new(48000, 2)));
    p.play();
    wait_until(|| p.state().ended, 3000);
    assert!(p.state().ended);
    assert!(p.state().position >= 0.95);
}

#[test]
fn audio_file_plays_on_audio_clock() {
    let mut p = Player::new(open(&data("silent.mp3")).unwrap(), Box::new(NullSink::new(48000, 2)));
    p.play();
    std::thread::sleep(Duration::from_millis(300));
    let pos = p.state().position;
    assert!(pos > 0.1 && pos < 0.6, "position {pos}");
}

/// Keeps the loudest sample of the left and the right.
struct Peaks(NullSink, Arc<Mutex<[f32; 2]>>);

impl AudioSink for Peaks {
    fn sample_rate(&self) -> u32 {
        self.0.sample_rate()
    }
    fn channels(&self) -> u16 {
        self.0.channels()
    }
    fn write(&mut self, interleaved: &[f32]) -> usize {
        let n = self.0.write(interleaved);
        let mut peaks = self.1.lock().unwrap();
        for (i, v) in interleaved[..n * 2].iter().enumerate() {
            peaks[i % 2] = peaks[i % 2].max(v.abs());
        }
        n
    }
    fn played_frames(&self) -> u64 {
        self.0.played_frames()
    }
    fn pause(&mut self, on: bool) {
        self.0.pause(on)
    }
    fn set_volume(&mut self, v: f32) {
        self.0.set_volume(v)
    }
}

/// 3.0 and 5.0 have a centre and no LFE: on two speakers their centre was silent, and a film's voices are there.
#[test]
fn the_centre_of_sound_without_an_lfe_is_heard_on_two_speakers() {
    let dir = std::env::temp_dir().join(format!("rf-player-centre-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for channels in [3u16, 5, 6] {
        // a second of 16-bit sound that is in the third channel only
        let pcm: Vec<u8> = (0..48000 * channels as usize).flat_map(|i| (if i % channels as usize == 2 { 16384i16 } else { 0 }).to_le_bytes()).collect();
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + pcm.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, channels].iter().flat_map(|v| v.to_le_bytes()));
        wav.extend([48000, 48000 * channels as u32 * 2].iter().flat_map(|v: &u32| v.to_le_bytes()));
        wav.extend([channels * 2, 16].iter().flat_map(|v| v.to_le_bytes()));
        wav.extend(b"data");
        wav.extend((pcm.len() as u32).to_le_bytes());
        wav.extend(pcm);
        let path = dir.join(format!("{channels}.wav"));
        std::fs::write(&path, wav).unwrap();
        let peaks = Arc::new(Mutex::new([0.0; 2]));
        let mut p = Player::new(open(&path).unwrap(), Box::new(Peaks(NullSink::new(48000, 2), peaks.clone())));
        p.play();
        wait_until(|| peaks.lock().unwrap()[1] > 0.05, 1500);
        drop(p);
        let [left, right] = *peaks.lock().unwrap();
        assert!(left > 0.05 && (left - right).abs() < 1e-6, "{channels} channels: {left} {right}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn seek_shows_right_frame() {
    let mut p = Player::new(open(&data("h264.mp4")).unwrap(), Box::new(NullSink::new(48000, 2)));
    p.seek(0.5);
    wait_until(|| p.current_frame().is_some_and(|f| (f.pts - 0.5).abs() < 0.05), 1000);
    assert!((p.current_frame().unwrap().pts - 0.5).abs() < 0.05);
}

#[test]
fn looping_restarts() {
    let mut p = Player::new(open(&data("h264.mp4")).unwrap(), Box::new(NullSink::new(48000, 2)));
    p.set_loop(true);
    p.seek(0.9);
    p.play();
    std::thread::sleep(Duration::from_millis(400));
    let s = p.state();
    assert!(!s.ended && s.playing && s.position < 0.5, "{s:?}");
}
